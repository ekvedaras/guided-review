use std::collections::HashMap;

use anyhow::Context;
use serde::Deserialize;

use super::GitHub;
use crate::json::at;
use crate::pr_reference::PrReference;
use crate::pull_request::PullRequestUrl;
use crate::viewer::{
    HostError, PrAuthor, PrState, RelevantPullRequest, RelevantPullRequests,
    RelevantPullRequestsPort, WhyListed,
};

const TEAM_SEARCH_LIMIT: usize = 10;
const SEARCH_SIZE: u32 = 100;
/// A search of everyone's PRs is read a screen at a time; more words narrow it.
const FOUND_SIZE: u32 = 30;
const OPEN_PRS: &str = "is:open is:pr archived:false";
const CLOSED_PRS: &str = "is:closed is:pr archived:false";

const TEAMS_QUERY: &str = "query {
    viewer {
        login
        organizations(first: 10) {
            nodes { teams(first: 50, role: MEMBER) { nodes { combinedSlug } } }
        }
    }
}";

const OWNERS_QUERY: &str = "query {
    viewer { login organizations(first: 100) { nodes { login } } }
}";

const PULL_REQUEST_FIELDS: &str = "fragment pr on PullRequest {
    number
    url
    title
    isDraft
    state
    updatedAt
    author { login avatarUrl(size: 64) }
    reviewRequests(first: 20) {
        nodes { requestedReviewer { ... on User { login } ... on Team { combinedSlug } } }
    }
}";

#[derive(Deserialize)]
struct PullRequestJson {
    url: String,
    title: String,
    #[serde(rename = "isDraft")]
    is_draft: bool,
    #[serde(default)]
    state: StateJson,
    #[serde(rename = "updatedAt")]
    updated_at: String,
    author: Option<AuthorJson>,
    #[serde(rename = "reviewRequests")]
    review_requests: ReviewRequestsJson,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
enum StateJson {
    #[default]
    Open,
    Closed,
    Merged,
}

#[derive(Deserialize)]
struct AuthorJson {
    login: String,
    #[serde(rename = "avatarUrl")]
    avatar_url: Option<String>,
}

#[derive(Deserialize)]
struct ReviewRequestsJson {
    nodes: Vec<ReviewRequestJson>,
}

#[derive(Deserialize)]
struct ReviewRequestJson {
    #[serde(rename = "requestedReviewer")]
    requested_reviewer: Option<ReviewerJson>,
}

#[derive(Deserialize)]
struct ReviewerJson {
    login: Option<String>,
    #[serde(rename = "combinedSlug")]
    combined_slug: Option<String>,
}

impl RelevantPullRequestsPort for GitHub {
    fn relevant_pull_requests(&self) -> Result<RelevantPullRequests, HostError> {
        let teams = self.teams_of_viewer()?;
        let (searched, left_out) = teams.split_at(teams.len().min(TEAM_SEARCH_LIMIT));

        let mut searches = vec![format!("involves:@me {OPEN_PRS}")];
        searches.extend(
            searched
                .iter()
                .map(|team| format!("team-review-requested:{team} {OPEN_PRS}")),
        );
        let declarations: Vec<String> = (0..searches.len())
            .map(|index| format!("$s{index}: String!"))
            .collect();
        let aliases: Vec<String> = (0..searches.len())
            .map(|index| {
                format!(
                    "s{index}: search(query: $s{index}, type: ISSUE, first: {SEARCH_SIZE}) {{ nodes {{ ...pr }} }}"
                )
            })
            .collect();
        let query = format!(
            "query({}) {{ viewer {{ login }} {} }} {PULL_REQUEST_FIELDS}",
            declarations.join(", "),
            aliases.join(" ")
        );
        let variables: serde_json::Map<String, serde_json::Value> = searches
            .into_iter()
            .enumerate()
            .map(|(index, search)| (format!("s{index}"), search.into()))
            .collect();

        let data = self
            .graphql(&query, &variables.into())
            .map_err(|error| error.context("could not list the relevant pull requests"))?;

        let me = at(&data, "/viewer/login").as_str().unwrap_or_default();
        let mut by_url: HashMap<String, RelevantPullRequest> = HashMap::new();
        for search in 0..=searched.len() {
            let nodes = at(&data, &format!("/s{search}/nodes"));
            for node in nodes.as_array().into_iter().flatten() {
                // A search that is not about a PR answers `{}` for the fragment.
                let Ok(json) = PullRequestJson::deserialize(node) else {
                    continue;
                };
                if by_url.contains_key(&json.url) {
                    continue;
                }
                by_url.insert(json.url.clone(), json.relevant_to(me, teams.as_slice())?);
            }
        }
        let mut pull_requests: Vec<_> = by_url.into_values().collect();
        pull_requests.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.url.to_string().cmp(&b.url.to_string()))
        });
        Ok(RelevantPullRequests {
            pull_requests,
            teams_left_out: left_out.to_vec(),
        })
    }

    fn search_pull_requests(&self, words: &str) -> Result<Vec<RelevantPullRequest>, HostError> {
        let owners = self.owners_of_viewer()?;
        let me = owners.first().cloned().unwrap_or_default();
        let reference = PrReference::parse(words);
        let wanted = match &reference {
            Some(PrReference::InRepo { repo, number }) => format!("{number} repo:{repo}"),
            Some(PrReference::Number(number)) => format!("{number} {}", scope_of(&owners)),
            None => format!("{} {}", words.trim(), scope_of(&owners)),
        };
        // Two searches, so the many closed PRs never crowd out the open ones.
        let query = format!(
            "query($open: String!, $closed: String!) {{
                open: search(query: $open, type: ISSUE, first: {FOUND_SIZE}) {{ nodes {{ ...pr }} }}
                closed: search(query: $closed, type: ISSUE, first: {FOUND_SIZE}) {{ nodes {{ ...pr }} }}
            }} {PULL_REQUEST_FIELDS}"
        );
        let variables = serde_json::json!({
            "open": format!("{wanted} {OPEN_PRS}"),
            "closed": format!("{wanted} {CLOSED_PRS}"),
        });
        let data = self
            .graphql(&query, &variables)
            .map_err(|error| error.context("could not search the pull requests"))?;
        let mut found = Vec::new();
        for node in ["/open/nodes", "/closed/nodes"]
            .into_iter()
            .filter_map(|nodes| at(&data, nodes).as_array())
            .flatten()
        {
            let Ok(json) = PullRequestJson::deserialize(node) else {
                continue;
            };
            found.push(json.found_by(&me)?);
        }
        // GitHub also finds the number in titles and texts.
        if let Some(reference) = reference {
            found.sort_by_key(|pr| !reference.names(&pr.url));
        }
        Ok(found)
    }
}

/// The viewer's own repos and those of their organisations.
fn scope_of(owners: &[String]) -> String {
    let scope: Vec<String> = owners
        .iter()
        .enumerate()
        .map(|(index, owner)| {
            let qualifier = if index == 0 { "user" } else { "org" };
            format!("{qualifier}:{owner}")
        })
        .collect();
    scope.join(" ")
}

impl PullRequestJson {
    /// A PR of the viewer's own list, and why it is on it.
    fn relevant_to(self, me: &str, my_teams: &[String]) -> anyhow::Result<RelevantPullRequest> {
        let why_listed = if self.is_by(me) {
            WhyListed::Mine
        } else if self.asks_for_review_of(me, my_teams) {
            WhyListed::ReviewRequested
        } else {
            WhyListed::Involved
        };
        self.listed_as(why_listed)
    }

    /// A PR a search of everyone's found: the viewer's own, or someone else's.
    fn found_by(self, me: &str) -> anyhow::Result<RelevantPullRequest> {
        let why_listed = if self.is_by(me) {
            WhyListed::Mine
        } else {
            WhyListed::Found
        };
        self.listed_as(why_listed)
    }

    fn is_by(&self, login: &str) -> bool {
        self.author
            .as_ref()
            .is_some_and(|author| author.login == login)
    }

    fn asks_for_review_of(&self, me: &str, my_teams: &[String]) -> bool {
        self.review_requests
            .nodes
            .iter()
            .filter_map(|request| request.requested_reviewer.as_ref())
            .any(|reviewer| {
                reviewer.login.as_deref() == Some(me)
                    || reviewer
                        .combined_slug
                        .as_ref()
                        .is_some_and(|slug| my_teams.contains(slug))
            })
    }

    fn listed_as(self, why_listed: WhyListed) -> anyhow::Result<RelevantPullRequest> {
        let url = self
            .url
            .parse::<PullRequestUrl>()
            .with_context(|| format!("GitHub listed {}", self.url))?;
        Ok(RelevantPullRequest {
            url,
            title: self.title,
            author: self.author.map_or_else(
                || PrAuthor {
                    login: "ghost".into(),
                    avatar_url: None,
                },
                |author| PrAuthor {
                    login: author.login.into(),
                    avatar_url: author.avatar_url.map(Into::into),
                },
            ),
            is_draft: self.is_draft,
            state: match self.state {
                StateJson::Open => PrState::Open,
                StateJson::Closed => PrState::Closed,
                StateJson::Merged => PrState::Merged,
            },
            updated_at: self.updated_at,
            why_listed,
        })
    }
}

impl GitHub {
    /// The viewer's login, then the logins of their organisations, read from GitHub once per app run.
    fn owners_of_viewer(&self) -> Result<Vec<String>, HostError> {
        let mut known = self
            .viewer_owners
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(owners) = known.as_ref() {
            return Ok(owners.clone());
        }
        let data = self
            .graphql(OWNERS_QUERY, &serde_json::Value::Null)
            .map_err(|error| error.context("could not read your organisations from GitHub"))?;
        let owners: Vec<String> = at(&data, "/viewer/login")
            .as_str()
            .into_iter()
            .chain(
                at(&data, "/viewer/organizations/nodes")
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|organization| at(organization, "/login").as_str()),
            )
            .map(str::to_owned)
            .collect();
        *known = Some(owners.clone());
        Ok(owners)
    }

    /// The teams the viewer is a member of, read from GitHub once per app run.
    fn teams_of_viewer(&self) -> Result<Vec<String>, HostError> {
        let mut known = self
            .viewer_teams
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(teams) = known.as_ref() {
            return Ok(teams.clone());
        }
        let data = self
            .graphql(TEAMS_QUERY, &serde_json::Value::Null)
            .map_err(|error| error.context("could not read your teams from GitHub"))?;
        let teams: Vec<String> = at(&data, "/viewer/organizations/nodes")
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|organization| {
                at(organization, "/teams/nodes")
                    .as_array()
                    .into_iter()
                    .flatten()
            })
            .filter_map(|team| at(team, "/combinedSlug").as_str().map(str::to_owned))
            .collect();
        *known = Some(teams.clone());
        Ok(teams)
    }
}
