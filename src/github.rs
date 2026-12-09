use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::code_source::{BlobInfo, CodeSource, FileDiff, parse_unified_diff};
use crate::file_path::FilePath;
use crate::github_web::{self, PictureAccess};
use crate::image_facts;
use crate::issue::{IssueLink, IssueUrl};
use crate::json::at;
use crate::line_number::LineNumber;
use crate::pull_request::{ChangeTips, HostSite, HostedRepo, PullRequestUrl, RepoName, Sha};
use crate::review_subject::BranchName;
use crate::update::{PublishedRelease, ReleaseAsset, ReleasesPort};
use crate::url_path;
use crate::viewer::HostPicturePort;
use crate::viewer::{
    AutoMerge, MergeChange, MergeMethod, MergeMethods, Merging, OpenPrStatus, PrStatus, Readiness,
};
use crate::viewer::{
    ChangeRequestsPort, ChangeTipsPort, CheckRun, ClonePort, CodeHost, CommentId, CommentPlace,
    CommentReactionsPort, HeadBranch, HostError, HostedCodePort, IssueDetails, IssueDetailsPort,
    MergeRoute, MergingPort, NoAccess, OutageCause, PictureUploadPort, PrAuthor, PullOfBranch,
    PullRequestDescriptionPort, PullRequestIssues, PullRequestOrigin, PullRequestOriginPort,
    PullRequestReactionsPort, PullRequestReviews, PullRequestStatusPort, PullsOfBranchPort,
    Reaction, ReactionChange, ReactionCount, RelatedIssue, Resolution, ReviewRecord, ReviewThread,
    ReviewThreadsPort, ReviewWritesPort, Reviewer, ReviewersOnHost, SendMode, Side,
    SubmittedReview, ThreadComment, ThreadId, Viewed, ViewedFile, ViewedFilesPort, ViewedState,
};

#[derive(Clone)]
pub struct GitHub {
    api: String,
    /// Where pictures go up, a server of its own on github.com.
    uploads: String,
    token: Option<String>,
    /// The `gh` program, which clones.
    gh: PathBuf,
    /// GraphQL mutations address a PR by node id, so it is looked up once per PR.
    pull_request_ids: Arc<Mutex<HashMap<String, String>>>,
    /// The viewer's teams change rarely, so they are read once per app run.
    viewer_teams: Arc<Mutex<Option<Vec<String>>>>,
}

pub mod names;
mod relevant_prs;

impl From<anyhow::Error> for HostError {
    /// Every failure of a call to GitHub passes through here, so an outage is told from the rest
    /// in one place, by what the HTTP client reported and not by its text.
    fn from(error: anyhow::Error) -> Self {
        match error.downcast_ref::<ureq::Error>().and_then(outage_cause) {
            Some(cause) => Self::NotAnswering(HostSite::GitHub, cause),
            None => Self::Other(error),
        }
    }
}

fn outage_cause(error: &ureq::Error) -> Option<OutageCause> {
    match error {
        ureq::Error::StatusCode(status @ 500..=599) => Some(OutageCause::ServerError(*status)),
        ureq::Error::Timeout(_) => Some(OutageCause::TimedOut),
        ureq::Error::Io(io) if io.kind() == std::io::ErrorKind::TimedOut => {
            Some(OutageCause::TimedOut)
        }
        ureq::Error::Io(_) | ureq::Error::HostNotFound | ureq::Error::ConnectionFailed => {
            Some(OutageCause::NoConnection)
        }
        _ => None,
    }
}

#[derive(Deserialize)]
struct PullJson {
    base: CommitRefJson,
    head: CommitRefJson,
}

#[derive(Deserialize)]
struct PullTitleJson {
    title: String,
}

#[derive(Deserialize)]
struct PullBodyJson {
    body: Option<String>,
}

#[derive(Deserialize)]
struct CommitRefJson {
    sha: String,
}

#[derive(Deserialize)]
struct FilesPageJson {
    #[serde(rename = "pageInfo")]
    page_info: PageInfoJson,
    nodes: Vec<FileNodeJson>,
}

#[derive(Deserialize)]
struct PageInfoJson {
    #[serde(rename = "hasNextPage")]
    has_next_page: bool,
    #[serde(rename = "endCursor")]
    end_cursor: String,
}

#[derive(Deserialize)]
struct FileNodeJson {
    path: FilePath,
    #[serde(rename = "viewerViewedState")]
    viewer_viewed_state: String,
}

fn pull_request_variables(pr: &PullRequestUrl, after: &serde_json::Value) -> serde_json::Value {
    let (owner, name) = (pr.repo.namespace(), pr.repo.name());
    serde_json::json!({"owner": owner, "name": name, "number": pr.number, "after": after})
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map_or_default(|first| first.to_uppercase().collect::<String>() + chars.as_str())
}

impl GitHub {
    pub fn from_env() -> Self {
        let token = token_from_gh_cli().or_else(|| std::env::var("GITHUB_TOKEN").ok());
        match std::env::var("GUIDED_REVIEW_GITHUB_API") {
            Ok(api) => Self {
                token,
                ..Self::without_token_at(&api)
            },
            Err(_) => Self {
                api: "https://api.github.com".to_owned(),
                uploads: "https://uploads.github.com".to_owned(),
                token,
                gh: PathBuf::from("gh"),
                pull_request_ids: Arc::default(),
                viewer_teams: Arc::default(),
            },
        }
    }

    /// For a GitHub-like server at another address. GraphQL needs a token, so it gets a placeholder.
    pub fn at(api: &str) -> Self {
        Self {
            token: Some("placeholder".to_owned()),
            ..Self::without_token_at(api)
        }
    }

    pub fn without_token_at(api: &str) -> Self {
        Self {
            api: api.to_owned(),
            uploads: api.to_owned(),
            token: None,
            gh: PathBuf::from("gh"),
            pull_request_ids: Arc::default(),
            viewer_teams: Arc::default(),
        }
    }

    /// Clones with `gh` at `program`, not the one on `PATH`.
    #[must_use]
    pub fn cloning_with(self, program: &Path) -> Self {
        Self {
            gh: program.to_owned(),
            ..self
        }
    }

    /// An id is only ever inserted whole, so a poisoned lock is still safe to use.
    fn known_ids(&self) -> MutexGuard<'_, HashMap<String, String>> {
        self.pull_request_ids
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// `subject_id` is the GitHub node id of what is reacted to: a comment or a PR.
    fn change_reaction(
        &self,
        subject_id: &str,
        reaction: Reaction,
        change: ReactionChange,
    ) -> Result<(), HostError> {
        let mutation = match change {
            ReactionChange::Add => "addReaction",
            ReactionChange::Remove => "removeReaction",
        };
        self.graphql(
            &format!(
                "mutation($input: {}Input!) {{ {mutation}(input: $input) {{ clientMutationId }} }}",
                capitalized(mutation)
            ),
            &serde_json::json!({"input": {"subjectId": subject_id, "content": names::reaction_name(reaction)}}),
        )?;
        Ok(())
    }

    fn pull_request_id(&self, pr: &PullRequestUrl) -> Result<String, HostError> {
        if let Some(id) = self.known_ids().get(&pr.to_string()) {
            return Ok(id.clone());
        }
        let data = self.graphql(
            "query($owner: String!, $name: String!, $number: Int!) {
                repository(owner: $owner, name: $name) { pullRequest(number: $number) { id } }
            }",
            &pull_request_variables(pr, &serde_json::Value::Null),
        )?;
        let id = at(&data, "/repository/pullRequest/id")
            .as_str()
            .with_context(|| format!("GitHub did not know {pr}"))?
            .to_owned();
        self.remember_pull_request_id(pr, &id);
        Ok(id)
    }

    fn remember_pull_request_id(&self, pr: &PullRequestUrl, id: &str) {
        self.known_ids().insert(pr.to_string(), id.to_owned());
    }

    /// Returns the `data` of the answer. Every GitHub failure a caller tells apart is named here.
    fn graphql(
        &self,
        query: &str,
        variables: &serde_json::Value,
    ) -> Result<serde_json::Value, HostError> {
        let token = self.token.as_ref().ok_or_else(|| {
            HostError::NoAccess(NoAccess::new(
                "no GitHub token: run `gh auth login` or set GITHUB_TOKEN",
            ))
        })?;
        let response = ureq::post(format!("{}/graphql", self.api))
            .header("Authorization", format!("Bearer {token}"))
            .header("User-Agent", "guided-review")
            .send_json(serde_json::json!({"query": query, "variables": variables}));
        let mut answer: serde_json::Value = match response {
            Ok(mut response) => response
                .body_mut()
                .read_json()
                .map_err(anyhow::Error::from)?,
            Err(ureq::Error::StatusCode(status @ (401 | 403))) => {
                return Err(HostError::NoAccess(NoAccess::new(format!(
                    "GitHub refused the token (HTTP {status})"
                ))));
            }
            Err(error) => return Err(anyhow::Error::from(error).into()),
        };
        if let Some(errors) = answer.get("errors") {
            let listed = errors.as_array().map_or_default(Vec::as_slice);
            let error_of_type = |wanted: &str| {
                listed
                    .iter()
                    .find(|error| error["type"].as_str() == Some(wanted))
            };
            if error_of_type("INSUFFICIENT_SCOPES").is_some() {
                return Err(HostError::NoAccess(NoAccess::new(
                    "GitHub refused the token: it needs the `repo` scope",
                )));
            }
            if let Some(refused) = error_of_type("UNPROCESSABLE") {
                let message = refused["message"].as_str().unwrap_or("no reason given");
                return Err(HostError::Refused(sentences_of(message)));
            }
            if let Some(forbidden) = error_of_type("FORBIDDEN") {
                let message = forbidden["message"].as_str().unwrap_or("no reason given");
                return Err(HostError::NoAccess(NoAccess::new(format!(
                    "GitHub refused: {message}"
                ))));
            }
            return Err(anyhow::anyhow!("GitHub answered with errors: {errors}").into());
        }
        Ok(answer
            .get_mut("data")
            .map_or_default(serde_json::Value::take))
    }

    /// Returns the id of the pending review the thread went into, when GitHub says it.
    pub fn add_thread_to_pending_review(
        &self,
        pr: &PullRequestUrl,
        place: &CommentPlace,
        body: &str,
    ) -> Result<Option<String>, HostError> {
        let pull_request_id = self.pull_request_id(pr)?;
        let input = match place {
            CommentPlace::File(path) => ReviewThreadInput {
                subject_type: "FILE",
                ..ReviewThreadInput::new(&pull_request_id, path.as_str(), body)
            },
            CommentPlace::Lines { start, end } => {
                let is_range = start != end;
                ReviewThreadInput {
                    subject_type: "LINE",
                    line: Some(end.line),
                    side: Some(graphql_side(end.side)),
                    start_line: is_range.then_some(start.line),
                    start_side: is_range.then(|| graphql_side(start.side)),
                    ..ReviewThreadInput::new(&pull_request_id, end.path.as_str(), body)
                }
            }
        };
        let data = self
            .graphql(
                "mutation($input: AddPullRequestReviewThreadInput!) {
                addPullRequestReviewThread(input: $input) {
                    thread { id comments(first: 1) { nodes { pullRequestReview { id } } } }
                }
            }",
                &serde_json::json!({"input": input}),
            )
            .map_err(one_pending_review)?;
        let thread = at(&data, "/addPullRequestReviewThread/thread");
        if thread.is_null() {
            let line = match place {
                CommentPlace::File(_) => String::new(),
                CommentPlace::Lines { end, .. } => format!(" line {}", end.line),
            };
            return Err(HostError::ThreadNotCreated(format!(
                "GitHub took no comment on {}{line}",
                place.path()
            )));
        }
        Ok(non_empty_id(at(
            thread,
            "/comments/nodes/0/pullRequestReview/id",
        )))
    }

    /// The review a new comment went into. When GitHub did not say which, it is the viewer's
    /// pending one, as GitHub allows only one. When there is none either, the comment may already
    /// be posted, so the reviewer looks before sending it again.
    fn review_holding_new_comment(
        &self,
        pr: &PullRequestUrl,
        reported: Option<String>,
    ) -> Result<String, HostError> {
        if let Some(review_id) = reported {
            return Ok(review_id);
        }
        Ok(self.pending_review_id(pr)?.context(
            "GitHub took the comment but did not say into which review; look for it on GitHub before sending it again",
        )?)
    }

    fn pending_review_id(&self, pr: &PullRequestUrl) -> Result<Option<String>, HostError> {
        let data = self
            .graphql(
                "query($owner: String!, $name: String!, $number: Int!) {
                    repository(owner: $owner, name: $name) { pullRequest(number: $number) {
                        reviews(states: PENDING, first: 10) { nodes { id viewerDidAuthor } }
                    } }
                }",
                &pull_request_variables(pr, &serde_json::Value::Null),
            )
            .map_err(|error| {
                error.context(format!("could not look for a pending review on {pr}"))
            })?;
        Ok(at(&data, "/repository/pullRequest/reviews/nodes")
            .as_array()
            .into_iter()
            .flatten()
            .find(|review| at(review, "/viewerDidAuthor").as_bool() == Some(true))
            .and_then(|review| non_empty_id(at(review, "/id"))))
    }

    fn submit_pending_review(
        &self,
        review_id: &str,
        verdict: ReviewEvent,
        body: &str,
    ) -> Result<(), HostError> {
        self.graphql(
            "mutation($input: SubmitPullRequestReviewInput!) {
                submitPullRequestReview(input: $input) { clientMutationId }
            }",
            &serde_json::json!({"input": {
                "pullRequestReviewId": review_id,
                "event": verdict.name(),
                "body": body,
            }}),
        )?;
        Ok(())
    }

    /// Sends the viewer's pending review, or a new review with just the verdict and body when there is none.
    fn send_review(
        &self,
        pr: &PullRequestUrl,
        verdict: ReviewEvent,
        body: &str,
    ) -> Result<(), HostError> {
        if let Some(review_id) = self.pending_review_id(pr)? {
            return self
                .submit_pending_review(&review_id, verdict, body)
                .map_err(|error| error.context("could not send the review"));
        }
        self.graphql(
            "mutation($input: AddPullRequestReviewInput!) {
                addPullRequestReview(input: $input) { clientMutationId }
            }",
            &serde_json::json!({"input": {
                "pullRequestId": self.pull_request_id(pr)?,
                "event": verdict.name(),
                "body": body,
            }}),
        )
        .map_err(|error| error.context("could not send the review"))?;
        Ok(())
    }

    fn get(&self, path: &str, accept: &str) -> anyhow::Result<ureq::http::Response<ureq::Body>> {
        let mut request = ureq::get(format!("{}/{path}", self.api))
            .header("Accept", accept)
            .header("User-Agent", "guided-review");
        if let Some(token) = &self.token {
            request = request.header("Authorization", format!("Bearer {token}"));
        }
        Ok(request.call()?)
    }
}

/// A release archive is about 15 MB; the cap only stops a runaway download.
const RELEASE_FILE_LIMIT: u64 = 500 * 1024 * 1024;

#[derive(Deserialize)]
struct ReleaseJson {
    tag_name: String,
    assets: Vec<ReleaseAssetJson>,
}

#[derive(Deserialize)]
struct ReleaseAssetJson {
    name: String,
    browser_download_url: String,
}

impl ReleasesPort for GitHub {
    fn latest_release(&self) -> anyhow::Result<PublishedRelease> {
        let repository = env!("CARGO_PKG_REPOSITORY").trim_start_matches("https://github.com/");
        let release: ReleaseJson = self
            .get(
                &format!("repos/{repository}/releases/latest"),
                "application/vnd.github+json",
            )
            .and_then(|mut response| Ok(response.body_mut().read_json()?))
            .with_context(|| format!("could not read the latest release of {repository}"))?;
        Ok(PublishedRelease {
            tag: release.tag_name,
            assets: release
                .assets
                .into_iter()
                .map(|asset| ReleaseAsset {
                    name: asset.name,
                    url: asset.browser_download_url,
                })
                .collect(),
        })
    }

    /// Release files are public and GitHub sends them from another host, so no token goes along.
    fn download(&self, url: &str) -> anyhow::Result<Vec<u8>> {
        let mut response = ureq::get(url)
            .header("User-Agent", "guided-review")
            .call()
            .with_context(|| format!("could not download {url}"))?;
        response
            .body_mut()
            .with_config()
            .limit(RELEASE_FILE_LIMIT)
            .read_to_vec()
            .with_context(|| format!("could not download {url}"))
    }
}

impl ChangeTipsPort for GitHub {
    fn pull_request_tips(&self, pr: &PullRequestUrl) -> Result<ChangeTips, HostError> {
        let pull: PullJson = self
            .get(
                &format!("repos/{}/pulls/{}", pr.repo, pr.number),
                "application/vnd.github+json",
            )
            .and_then(|mut response| Ok(response.body_mut().read_json()?))
            .with_context(|| format!("could not read {pr} from GitHub"))?;
        Ok(ChangeTips {
            base_branch_tip: Sha::new(&pull.base.sha),
            head: Sha::new(&pull.head.sha),
        })
    }
}

#[derive(Deserialize)]
struct PullListedJson {
    number: u64,
    title: String,
}

impl PullsOfBranchPort for GitHub {
    fn open_pull_of_branch(
        &self,
        hosted: &HostedRepo,
        branch: &BranchName,
    ) -> Result<Option<PullOfBranch>, HostError> {
        let repo = &hosted.repo;
        let head = url_path::encode(&format!("{}:{}", repo.namespace(), branch.as_str()));
        let pulls: Vec<PullListedJson> = self
            .get(
                &format!("repos/{repo}/pulls?head={head}&state=open"),
                "application/vnd.github+json",
            )
            .and_then(|mut response| Ok(response.body_mut().read_json()?))
            .with_context(|| format!("could not look for a PR of {} in {repo}", branch.as_str()))?;
        Ok(pulls.into_iter().next().map(|pull| PullOfBranch {
            pr: PullRequestUrl {
                host: hosted.host,
                repo: repo.clone(),
                number: pull.number,
            },
            title: pull.title,
        }))
    }

    fn pull_request_head_branch(
        &self,
        pr: &PullRequestUrl,
    ) -> Result<Option<BranchName>, HostError> {
        let pull: PullHeadJson = self
            .get(
                &format!("repos/{}/pulls/{}", pr.repo, pr.number),
                "application/vnd.github+json",
            )
            .and_then(|mut response| Ok(response.body_mut().read_json()?))
            .with_context(|| format!("could not read the branch of {pr} from GitHub"))?;
        let from_the_repo_itself = pull.head.repo.is_some_and(|repo| {
            repo.full_name
                .parse::<RepoName>()
                .is_ok_and(|head_repo| head_repo == pr.repo)
        });
        Ok(if from_the_repo_itself {
            Some(BranchName::new(&pull.head.branch)?)
        } else {
            None
        })
    }

    /// GitHub has one signed-in user whatever the repo.
    fn viewer_avatar_url(&self, _repo: &HostedRepo) -> Result<Option<Arc<str>>, HostError> {
        let user: SignedInUserJson = self
            .get("user", "application/vnd.github+json")
            .and_then(|mut response| Ok(response.body_mut().read_json()?))
            .context("could not read who is signed in to GitHub")?;
        Ok(user.avatar_url.map(Arc::from))
    }
}

#[derive(Deserialize)]
struct SignedInUserJson {
    avatar_url: Option<String>,
}

#[derive(Deserialize)]
struct PullHeadJson {
    head: HeadJson,
}

#[derive(Deserialize)]
struct HeadJson {
    #[serde(rename = "ref")]
    branch: String,
    repo: Option<HeadRepoJson>,
}

#[derive(Deserialize)]
struct HeadRepoJson {
    full_name: String,
}

impl PullRequestDescriptionPort for GitHub {
    fn pull_request_title(&self, pr: &PullRequestUrl) -> Result<String, HostError> {
        let pull: PullTitleJson = self
            .get(
                &format!("repos/{}/pulls/{}", pr.repo, pr.number),
                "application/vnd.github+json",
            )
            .and_then(|mut response| Ok(response.body_mut().read_json()?))
            .with_context(|| format!("could not read the title of {pr} from GitHub"))?;
        Ok(pull.title)
    }

    fn pull_request_description(&self, pr: &PullRequestUrl) -> Result<String, HostError> {
        let pull: PullBodyJson = self
            .get(
                &format!("repos/{}/pulls/{}", pr.repo, pr.number),
                "application/vnd.github+json",
            )
            .and_then(|mut response| Ok(response.body_mut().read_json()?))
            .with_context(|| format!("could not read the description of {pr} from GitHub"))?;
        Ok(pull.body.unwrap_or_default())
    }

    fn set_pull_request_description(&self, pr: &PullRequestUrl, body: &str) -> anyhow::Result<()> {
        let id = self.pull_request_id(pr)?;
        self.graphql(
            "mutation($input: UpdatePullRequestInput!) {
                updatePullRequest(input: $input) { pullRequest { id } }
            }",
            &serde_json::json!({"input": {"pullRequestId": id, "body": body}}),
        )
        .with_context(|| format!("could not change the description of {pr} on GitHub"))?;
        Ok(())
    }

    fn pull_request_issues(&self, pr: &PullRequestUrl) -> Result<PullRequestIssues, HostError> {
        let data = self
            .graphql(
                "query($owner: String!, $name: String!, $number: Int!) {
                    repository(owner: $owner, name: $name) {
                        pullRequest(number: $number) {
                            headRefName
                            closingIssuesReferences(first: 20) {
                                nodes { number title repository { nameWithOwner } }
                            }
                        }
                    }
                }",
                &pull_request_variables(pr, &serde_json::Value::Null),
            )
            .map_err(|error| error.context(format!("could not read the issues of {pr}")))?;
        let pull = at(&data, "/repository/pullRequest");
        let linked = at(pull, "/closingIssuesReferences/nodes")
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|node| {
                let repo: RepoName = at(node, "/repository/nameWithOwner")
                    .as_str()?
                    .parse()
                    .ok()?;
                Some(RelatedIssue {
                    link: IssueLink::GitHub(IssueUrl::new(repo, at(node, "/number").as_u64()?)),
                    title: at(node, "/title").as_str().map(Arc::from),
                })
            })
            .collect();
        let head_branch = at(pull, "/headRefName")
            .as_str()
            .and_then(|name| BranchName::new(name).ok());
        Ok(PullRequestIssues {
            linked,
            head_branch,
        })
    }
}

impl PullRequestOriginPort for GitHub {
    fn pull_request_origin(&self, pr: &PullRequestUrl) -> Result<PullRequestOrigin, HostError> {
        let data = self
            .graphql(
                "query($owner: String!, $name: String!, $number: Int!) {
                    repository(owner: $owner, name: $name) {
                        pullRequest(number: $number) {
                            author { login avatarUrl(size: 64) }
                            baseRefName
                            headRefName
                            headRepositoryOwner { login }
                            isCrossRepository
                        }
                    }
                }",
                &pull_request_variables(pr, &serde_json::Value::Null),
            )
            .map_err(|error| error.context(format!("could not read the branches of {pr}")))?;
        let pull = at(&data, "/repository/pullRequest");
        let branch_at = |pointer: &str| {
            at(pull, pointer)
                .as_str()
                .and_then(|name| BranchName::new(name).ok())
        };
        let (Some(base), Some(head)) = (branch_at("/baseRefName"), branch_at("/headRefName"))
        else {
            return Err(anyhow::anyhow!("GitHub named no branches for {pr}").into());
        };
        let fork_owner = at(pull, "/isCrossRepository")
            .as_bool()
            .filter(|is_fork| *is_fork)
            .and_then(|_| at(pull, "/headRepositoryOwner/login").as_str());
        let author = at(pull, "/author/login").as_str().map(|login| PrAuthor {
            login: login.into(),
            avatar_url: at(pull, "/author/avatarUrl").as_str().map(Arc::from),
        });
        Ok(PullRequestOrigin {
            author,
            route: MergeRoute {
                base,
                head: fork_owner.map_or_else(
                    || HeadBranch::of_repo(head.clone()),
                    |owner| HeadBranch::of_fork(owner, head.clone()),
                ),
            },
        })
    }
}

impl IssueDetailsPort for GitHub {
    fn issue_details(
        &self,
        issues: &[IssueUrl],
    ) -> Result<Vec<(IssueUrl, IssueDetails)>, HostError> {
        if issues.is_empty() {
            return Ok(Vec::new());
        }
        let declarations: String = (0..issues.len())
            .map(|place| {
                format!("$owner{place}: String!, $name{place}: String!, $number{place}: Int!")
            })
            .collect::<Vec<_>>()
            .join(", ");
        let selections = (0..issues.len())
            .map(|place| {
                format!(
                    "issue{place}: repository(owner: $owner{place}, name: $name{place}) {{
                        issue: issueOrPullRequest(number: $number{place}) {{
                            ... on Issue {{
                                title body state stateReason
                                author {{ login }}
                                labels(first: 20) {{ nodes {{ name }} }}
                                assignees(first: 10) {{ nodes {{ login }} }}
                            }}
                            ... on PullRequest {{
                                title body state
                                author {{ login }}
                                labels(first: 20) {{ nodes {{ name }} }}
                                assignees(first: 10) {{ nodes {{ login }} }}
                            }}
                        }}
                    }}"
                )
            })
            .collect::<Vec<_>>()
            .join(" ");
        let variables: serde_json::Map<String, serde_json::Value> = issues
            .iter()
            .enumerate()
            .flat_map(|(place, issue)| {
                [
                    (format!("owner{place}"), issue.repo().namespace().into()),
                    (format!("name{place}"), issue.repo().name().into()),
                    (format!("number{place}"), issue.number().into()),
                ]
            })
            .collect();
        let data = self
            .graphql(
                &format!("query({declarations}) {{ {selections} }}"),
                &serde_json::Value::Object(variables),
            )
            .map_err(|error| error.context("could not read the issues"))?;
        let names_in = |node: &serde_json::Value, pointer: &str, field: &str| -> Arc<[Arc<str>]> {
            at(node, pointer)
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|entry| at(entry, field).as_str().map(Arc::from))
                .collect()
        };
        Ok(issues
            .iter()
            .enumerate()
            .filter_map(|(place, url)| {
                let issue = at(&data, &format!("/issue{place}/issue"));
                let details = IssueDetails {
                    title: at(issue, "/title").as_str()?.into(),
                    state: names::issue_state_of(
                        at(issue, "/state").as_str()?,
                        at(issue, "/stateReason").as_str(),
                    ),
                    author: at(issue, "/author/login").as_str().map(Arc::from),
                    labels: names_in(issue, "/labels/nodes", "/name"),
                    assignees: names_in(issue, "/assignees/nodes", "/login"),
                    body: IssueDetails::markdown_of(
                        at(issue, "/body").as_str().unwrap_or_default(),
                    ),
                };
                Some((url.clone(), details))
            })
            .collect())
    }
}

#[derive(Deserialize)]
struct RepositoryJson {
    id: u64,
}

#[derive(Deserialize)]
struct UploadedJson {
    url: String,
}

/// GitHub's own drag-and-drop store, so the picture is seen only by those who can see the repository.
/// It is not in GitHub's documented API, but it takes the token `gh` holds.
/// A rollup's contexts: check runs and commit statuses, which have different fields.
fn check_runs_of(nodes: &serde_json::Value) -> Arc<[CheckRun]> {
    let text = |node: &serde_json::Value, pointer: &str| at(node, pointer).as_str().map(Arc::from);
    nodes
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|node| match at(node, "/__typename").as_str()? {
            "CheckRun" => Some(CheckRun {
                name: text(node, "/name")?,
                state: names::state_of_check_run(
                    at(node, "/status").as_str()?,
                    at(node, "/conclusion").as_str(),
                ),
                page: text(node, "/detailsUrl"),
            }),
            "StatusContext" => Some(CheckRun {
                name: text(node, "/context")?,
                state: names::state_of_status_context(at(node, "/state").as_str()?),
                page: text(node, "/targetUrl"),
            }),
            _ => None,
        })
        .collect()
}

impl PullRequestStatusPort for GitHub {
    fn pull_request_status(&self, pr: &PullRequestUrl) -> Result<PrStatus, HostError> {
        let data = self
            .graphql(
                "query($owner: String!, $name: String!, $number: Int!) {
                    repository(owner: $owner, name: $name) {
                        pullRequest(number: $number) {
                            isDraft
                            viewerCanUpdate
                            commits(last: 1) { nodes { commit { statusCheckRollup {
                                state
                                contexts(first: 100) { nodes {
                                    __typename
                                    ... on CheckRun { name status conclusion detailsUrl }
                                    ... on StatusContext { context state targetUrl }
                                } }
                            } } } }
                            state
                        }
                    }
                }",
                &pull_request_variables(pr, &serde_json::Value::Null),
            )
            .map_err(|error| error.context(format!("could not read the status of {pr}")))?;
        let pull = at(&data, "/repository/pullRequest");
        let flag = |pointer: &str| {
            at(pull, pointer)
                .as_bool()
                .with_context(|| format!("GitHub did not give the {pointer} of {pr}"))
        };
        match at(pull, "/state").as_str() {
            Some("MERGED") => return Ok(PrStatus::Merged),
            Some("CLOSED") => return Ok(PrStatus::Closed),
            Some(_) => {}
            None => {
                return Err(anyhow::anyhow!("GitHub did not give the /state of {pr}").into());
            }
        }
        let rollup = at(pull, "/commits/nodes/0/commit/statusCheckRollup/state").as_str();
        Ok(PrStatus::Open(OpenPrStatus {
            readiness: if flag("/isDraft")? {
                Readiness::Draft
            } else {
                Readiness::Ready
            },
            checks: names::checks_of_rollup(rollup),
            check_runs: check_runs_of(at(
                pull,
                "/commits/nodes/0/commit/statusCheckRollup/contexts/nodes",
            )),
            viewer_may_change_readiness: flag("/viewerCanUpdate")?,
        }))
    }

    fn set_pull_request_readiness(
        &self,
        pr: &PullRequestUrl,
        readiness: Readiness,
    ) -> Result<(), HostError> {
        let id = self.pull_request_id(pr)?;
        let (mutation, doing) = match readiness {
            Readiness::Draft => ("convertPullRequestToDraft", "convert"),
            Readiness::Ready => ("markPullRequestReadyForReview", "mark ready"),
        };
        self.graphql(
            &format!(
                "mutation($input: {}Input!) {{ {mutation}(input: $input) {{ clientMutationId }} }}",
                capitalized(mutation)
            ),
            &serde_json::json!({"input": {"pullRequestId": id}}),
        )
        .map_err(|error| error.context(format!("could not {doing} {pr}")))?;
        Ok(())
    }
}

impl MergingPort for GitHub {
    fn pull_request_merging(&self, pr: &PullRequestUrl) -> Result<Merging, HostError> {
        let data = self
            .graphql(
                "query($owner: String!, $name: String!, $number: Int!) {
                    repository(owner: $owner, name: $name) {
                        autoMergeAllowed mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed
                        viewerPermission
                        pullRequest(number: $number) {
                            mergeStateStatus
                            viewerCanEnableAutoMerge
                            viewerCanDisableAutoMerge
                            autoMergeRequest { mergeMethod }
                        }
                    }
                }",
                &pull_request_variables(pr, &serde_json::Value::Null),
            )
            .map_err(|error| error.context(format!("could not read how {pr} would merge")))?;
        let repository = at(&data, "/repository");
        let pull = at(repository, "/pullRequest");
        let flag_of = |node: &serde_json::Value, pointer: &str| {
            at(node, pointer)
                .as_bool()
                .with_context(|| format!("GitHub did not give the {pointer} of {pr}"))
        };
        let flag = |pointer: &str| flag_of(pull, pointer);
        let allowed: Vec<MergeMethod> = [
            ("/mergeCommitAllowed", MergeMethod::Merge),
            ("/squashMergeAllowed", MergeMethod::Squash),
            ("/rebaseMergeAllowed", MergeMethod::Rebase),
        ]
        .into_iter()
        .filter(|(pointer, _)| at(repository, pointer).as_bool() == Some(true))
        .map(|(_, method)| method)
        .collect();
        let auto_merge = match at(pull, "/autoMergeRequest/mergeMethod").as_str() {
            None => AutoMerge::Off,
            Some(name) => AutoMerge::On(
                names::merge_method_named(name)
                    .with_context(|| format!("GitHub gave an unknown merge method {name}"))?,
            ),
        };
        let merge_state = at(pull, "/mergeStateStatus")
            .as_str()
            .with_context(|| format!("GitHub did not give the /mergeStateStatus of {pr}"))?;
        Ok(Merging {
            mergeability: names::mergeability_of(merge_state),
            auto_merge,
            methods: MergeMethods::only(&allowed),
            repo_allows_auto_merge: flag_of(repository, "/autoMergeAllowed")?,
            viewer_may_enable_auto_merge: flag("/viewerCanEnableAutoMerge")?,
            viewer_may_disable_auto_merge: flag("/viewerCanDisableAutoMerge")?,
            viewer_may_merge: matches!(
                at(repository, "/viewerPermission").as_str(),
                Some("ADMIN" | "MAINTAIN" | "WRITE")
            ),
        })
    }

    fn change_merging(&self, pr: &PullRequestUrl, change: MergeChange) -> Result<(), HostError> {
        let id = self.pull_request_id(pr)?;
        let (mutation, method, doing) = match change {
            MergeChange::EnableAutoMerge(method) => (
                "enablePullRequestAutoMerge",
                Some(method),
                "turn on auto-merge for",
            ),
            MergeChange::DisableAutoMerge => (
                "disablePullRequestAutoMerge",
                None,
                "turn off auto-merge for",
            ),
            MergeChange::MergeNow(method) => ("mergePullRequest", Some(method), "merge"),
        };
        let input = match method {
            Some(method) => {
                serde_json::json!({"pullRequestId": id, "mergeMethod": names::merge_method_name(method)})
            }
            None => serde_json::json!({"pullRequestId": id}),
        };
        self.graphql(
            &format!(
                "mutation($input: {}Input!) {{ {mutation}(input: $input) {{ clientMutationId }} }}",
                capitalized(mutation)
            ),
            &serde_json::json!({ "input": input }),
        )
        .map_err(|error| error.context(format!("could not {doing} {pr}")))?;
        Ok(())
    }
}

impl CodeHost for GitHub {
    fn viewed_marks(&self) -> Option<&dyn ViewedFilesPort> {
        Some(self)
    }

    fn merging(&self) -> Option<&dyn MergingPort> {
        Some(self)
    }

    fn pull_request_reactions(&self) -> Option<&dyn PullRequestReactionsPort> {
        Some(self)
    }

    fn picture_uploads(&self) -> Option<&dyn PictureUploadPort> {
        Some(self)
    }

    fn issue_tracker(&self) -> Option<&dyn IssueDetailsPort> {
        Some(self)
    }

    fn change_requests(&self) -> Option<&dyn ChangeRequestsPort> {
        Some(self)
    }

    fn comment_reactions(&self) -> Option<&dyn CommentReactionsPort> {
        Some(self)
    }
}

impl CommentReactionsPort for GitHub {
    fn set_comment_reaction(
        &self,
        comment_id: &CommentId,
        reaction: Reaction,
        change: ReactionChange,
    ) -> Result<(), HostError> {
        self.change_reaction(comment_id.as_str(), reaction, change)
            .map_err(|error| error.context("could not change the reaction"))
    }
}

impl PullRequestReactionsPort for GitHub {
    fn set_pull_request_reaction(
        &self,
        pr: &PullRequestUrl,
        reaction: Reaction,
        change: ReactionChange,
    ) -> Result<(), HostError> {
        let id = self.pull_request_id(pr)?;
        self.change_reaction(&id, reaction, change)
            .map_err(|error| error.context(format!("could not change the reaction on {pr}")))
    }
}

impl PictureUploadPort for GitHub {
    fn upload_picture(&self, pr: &PullRequestUrl, picture: &Path) -> anyhow::Result<String> {
        let name = picture
            .file_name()
            .context("a picture needs a file name")?
            .to_string_lossy()
            .into_owned();
        let media_type = image_facts::media_type(&name)
            .with_context(|| format!("{name} is no picture GitHub takes"))?;
        let bytes = std::fs::read(picture).with_context(|| format!("could not read {name}"))?;
        let token = self
            .token
            .as_ref()
            .context("no GitHub token: run `gh auth login` or set GITHUB_TOKEN")?;
        let repository: RepositoryJson = self
            .get(&format!("repos/{}", pr.repo), "application/vnd.github+json")?
            .body_mut()
            .read_json()?;
        let uploaded: UploadedJson =
            ureq::post(format!("{}/user-attachments/assets", self.uploads))
                .query("name", &name)
                .query("content_type", media_type)
                .query("repository_id", repository.id.to_string())
                .header("Authorization", format!("Bearer {token}"))
                .header("Accept", "application/json")
                .header("Content-Type", media_type)
                .header("User-Agent", "guided-review")
                .send(bytes.as_slice())
                .map_err(|error| match error {
                    ureq::Error::StatusCode(404) => anyhow::anyhow!(
                        "GitHub refused the upload of {name}: the token needs push access to {}",
                        pr.repo
                    ),
                    error => anyhow::Error::from(error).context(format!("could not upload {name}")),
                })?
                .body_mut()
                .read_json()?;
        Ok(uploaded.url)
    }
}

/// Far above a screenshot; a bigger answer is no picture worth holding in memory.
const PICTURE_LIMIT: u64 = 32 * 1024 * 1024;

impl HostPicturePort for GitHub {
    fn stores(&self, url: &str) -> bool {
        github_web::picture_access(url).is_some()
    }

    fn picture(&self, url: &str) -> anyhow::Result<Vec<u8>> {
        let access = github_web::picture_access(url)
            .with_context(|| format!("not a GitHub picture: {url}"))?;
        let request = ureq::get(url)
            .config()
            // The redirect goes to GitHub's file store, which must not see the reader's token.
            .redirect_auth_headers(ureq::config::RedirectAuthHeaders::Never)
            .build()
            .header("User-Agent", "guided-review");
        let request = match access {
            PictureAccess::SignedIn => {
                let token = self
                    .token
                    .as_ref()
                    .context("no GitHub token: run `gh auth login` or set GITHUB_TOKEN")?;
                request.header("Authorization", format!("token {token}"))
            }
            PictureAccess::Open => request,
        };
        request
            .call()
            .with_context(|| format!("could not fetch {url}"))?
            .body_mut()
            .with_config()
            .limit(PICTURE_LIMIT)
            .read_to_vec()
            .with_context(|| format!("could not fetch {url}"))
    }
}

impl ViewedFilesPort for GitHub {
    fn viewed_files(&self, pr: &PullRequestUrl) -> Result<Vec<ViewedFile>, HostError> {
        let mut files = Vec::new();
        let mut after = serde_json::Value::Null;
        loop {
            let data = self.graphql(
                "query($owner: String!, $name: String!, $number: Int!, $after: String) {
                    repository(owner: $owner, name: $name) { pullRequest(number: $number) {
                        id
                        files(first: 100, after: $after) {
                            pageInfo { hasNextPage endCursor }
                            nodes { path viewerViewedState }
                        }
                    } }
                }",
                &pull_request_variables(pr, &after),
            )?;
            let pull = at(&data, "/repository/pullRequest");
            if let Some(id) = at(pull, "/id").as_str() {
                self.remember_pull_request_id(pr, id);
            }
            let page: FilesPageJson = serde_json::from_value(at(pull, "/files").clone())
                .with_context(|| format!("could not read the files of {pr} from GitHub"))?;
            files.extend(page.nodes.into_iter().map(|file| ViewedFile {
                path: file.path,
                state: match file.viewer_viewed_state.as_str() {
                    "VIEWED" => ViewedState::Viewed,
                    "DISMISSED" => ViewedState::Dismissed,
                    _ => ViewedState::Unviewed,
                },
            }));
            if !page.page_info.has_next_page {
                return Ok(files);
            }
            after = page.page_info.end_cursor.into();
        }
    }

    fn set_file_viewed(
        &self,
        pr: &PullRequestUrl,
        path: &FilePath,
        viewed: Viewed,
    ) -> Result<(), HostError> {
        let mutation = match viewed {
            Viewed::Yes => "markFileAsViewed",
            Viewed::No => "unmarkFileAsViewed",
        };
        let pull_request_id = self.pull_request_id(pr)?;
        self.graphql(
            &format!(
                "mutation($input: {}Input!) {{ {mutation}(input: $input) {{ clientMutationId }} }}",
                capitalized(mutation)
            ),
            &serde_json::json!({"input": {"pullRequestId": pull_request_id, "path": path}}),
        )
        .map_err(|error| {
            error.context(format!(
                "could not change the viewed state of {path} in {pr}"
            ))
        })?;
        Ok(())
    }
}

impl ReviewThreadsPort for GitHub {
    /// Every review thread of the PR, over GraphQL (REST shows no resolved or outdated state).
    fn review_threads(&self, pr: &PullRequestUrl) -> Result<Vec<ReviewThread>, HostError> {
        let mut threads = Vec::new();
        let mut after = serde_json::Value::Null;
        loop {
            let data = self
                .graphql(REVIEW_THREADS_QUERY, &pull_request_variables(pr, &after))
                .map_err(|error| {
                    error.context(format!(
                        "could not read the review threads of {pr} from GitHub"
                    ))
                })?;
            let page = parse_review_threads(&serde_json::json!({"data": data}))?;
            threads.extend(page.threads);
            match page.next_cursor {
                Some(next) => after = next.into(),
                None => return Ok(threads),
            }
        }
    }

    /// A reply joins the viewer's pending review. With `CommentNow` the review it ended up in is sent at once.
    /// GitHub starts a pending review when there is none; that case has not run against real GitHub.
    fn reply_to_thread(
        &self,
        pr: &PullRequestUrl,
        thread_id: &ThreadId,
        body: &str,
        mode: SendMode,
    ) -> Result<CommentId, HostError> {
        let input = ReplyInput {
            pull_request_review_thread_id: thread_id.as_str(),
            body,
            pull_request_review_id: self.pending_review_id(pr)?,
        };
        let data = self
            .graphql(
                "mutation($input: AddPullRequestReviewThreadReplyInput!) {
                    addPullRequestReviewThreadReply(input: $input) {
                        comment { id pullRequestReview { id state } }
                    }
                }",
                &serde_json::json!({"input": input}),
            )
            .map_err(|error| one_pending_review(error).context("could not reply"))?;
        let comment = at(&data, "/addPullRequestReviewThreadReply/comment");
        let reply = non_empty_id(at(comment, "/id"))
            .map(|id| CommentId::new(&id))
            .context("GitHub did not say which comment the reply is")?;
        let review = at(comment, "/pullRequestReview");
        if mode == SendMode::CommentNow && at(review, "/state") == "PENDING" {
            let review_id = self
                .review_holding_new_comment(pr, non_empty_id(at(review, "/id")))
                .map_err(|error| error.context("could not post the reply"))?;
            self.submit_pending_review(&review_id, ReviewEvent::Comment, "")
                .map_err(|error| error.context("could not post the reply"))?;
        }
        Ok(reply)
    }

    fn set_thread_resolved(
        &self,
        thread_id: &ThreadId,
        resolution: Resolution,
    ) -> Result<(), HostError> {
        let mutation = match resolution {
            Resolution::Resolved => "resolveReviewThread",
            Resolution::Unresolved => "unresolveReviewThread",
        };
        self.graphql(
            &format!(
                "mutation($input: {}Input!) {{ {mutation}(input: $input) {{ clientMutationId }} }}",
                capitalized(mutation)
            ),
            &serde_json::json!({"input": {"threadId": thread_id}}),
        )
        .map_err(|error| error.context(format!("could not change the thread {thread_id}")))?;
        Ok(())
    }

    fn edit_comment(&self, comment_id: &CommentId, body: &str) -> Result<(), HostError> {
        self.graphql(
            "mutation($input: UpdatePullRequestReviewCommentInput!) {
                updatePullRequestReviewComment(input: $input) { pullRequestReviewComment { id } }
            }",
            &serde_json::json!({"input": {"pullRequestReviewCommentId": comment_id, "body": body}}),
        )
        .map_err(|error| error.context("could not edit the comment"))?;
        Ok(())
    }

    fn delete_comment(&self, comment_id: &CommentId) -> Result<(), HostError> {
        self.graphql(
            "mutation($input: DeletePullRequestReviewCommentInput!) {
                deletePullRequestReviewComment(input: $input) { clientMutationId }
            }",
            &serde_json::json!({"input": {"id": comment_id}}),
        )
        .map_err(|error| error.context("could not delete the comment"))?;
        Ok(())
    }
}

/// `None` for no review, or for one still pending: it is not sent.
fn viewer_latest_review(
    pr: &PullRequestUrl,
    review: &serde_json::Value,
) -> Result<Option<SubmittedReview>, HostError> {
    if review.is_null() {
        return Ok(None);
    }
    let text = |pointer: &str| at(review, pointer).as_str().map(str::to_owned);
    let state = text("/state")
        .with_context(|| format!("GitHub did not say how your last review of {pr} ended"))?;
    let Some(outcome) = names::review_outcome_of(&state) else {
        return Ok(None);
    };
    let missing =
        |what: &str| format!("GitHub did not give the {what} of your last review of {pr}");
    Ok(Some(SubmittedReview {
        outcome,
        body: text("/body").unwrap_or_default(),
        submitted_at: text("/submittedAt").with_context(|| missing("time"))?,
        commit: Sha::new(&text("/commit/oid").with_context(|| missing("commit"))?),
    }))
}

/// A review GitHub lists among a PR's latest. A pending one, or one whose author's account is gone,
/// says nothing about where anyone stands.
fn review_record(review: &serde_json::Value) -> Option<ReviewRecord> {
    let outcome = names::review_outcome_of(at(review, "/state").as_str()?)?;
    Some(ReviewRecord {
        reviewer: Reviewer::person(
            at(review, "/author/login").as_str()?,
            at(review, "/author/avatarUrl").as_str(),
        ),
        outcome,
        commit: Sha::new(at(review, "/commit/oid").as_str()?),
    })
}

fn requested_reviewer(requested: &serde_json::Value) -> Option<Reviewer> {
    let avatar_url = at(requested, "/avatarUrl").as_str();
    match at(requested, "/__typename").as_str()? {
        "Team" => Some(Reviewer::team(at(requested, "/name").as_str()?, avatar_url)),
        _ => Some(Reviewer::person(
            at(requested, "/login").as_str()?,
            avatar_url,
        )),
    }
}

impl ReviewWritesPort for GitHub {
    fn has_pending_review(&self, pr: &PullRequestUrl) -> Result<bool, HostError> {
        let data = self
            .graphql(
                "query($owner: String!, $name: String!, $number: Int!) {
                    repository(owner: $owner, name: $name) { pullRequest(number: $number) {
                        reviews(states: PENDING, first: 10) { nodes { viewerDidAuthor } }
                    } }
                }",
                &pull_request_variables(pr, &serde_json::Value::Null),
            )
            .map_err(|error| {
                error.context(format!("could not look for a pending review on {pr}"))
            })?;
        let reviews = at(&data, "/repository/pullRequest/reviews/nodes")
            .as_array()
            .with_context(|| format!("could not read the reviews of {pr} from GitHub"))?;
        Ok(reviews
            .iter()
            .any(|review| at(review, "/viewerDidAuthor").as_bool() == Some(true)))
    }

    fn reviews(&self, pr: &PullRequestUrl) -> Result<PullRequestReviews, HostError> {
        let data = self
            .graphql(
                "query($owner: String!, $name: String!, $number: Int!) {
                    viewer { login avatarUrl(size: 64) }
                    repository(owner: $owner, name: $name) { pullRequest(number: $number) {
                        author { login }
                        viewerLatestReview { state body submittedAt commit { oid } }
                        latestOpinionatedReviews(first: 50) { nodes { ...listed } }
                        latestReviews(first: 50) { nodes { ...listed } }
                        reviewRequests(first: 50) { nodes { requestedReviewer {
                            __typename
                            ... on User { login avatarUrl }
                            ... on Bot { login avatarUrl }
                            ... on Mannequin { login avatarUrl }
                            ... on Team { name avatarUrl }
                        } } }
                    } }
                }
                fragment listed on PullRequestReview {
                    state commit { oid } author { login avatarUrl }
                }",
                &pull_request_variables(pr, &serde_json::Value::Null),
            )
            .map_err(|error| error.context(format!("could not read the reviews of {pr}")))?;
        let pull = at(&data, "/repository/pullRequest");
        let records = |list: &str| -> Vec<ReviewRecord> {
            at(pull, list)
                .as_array()
                .map_or_default(Vec::as_slice)
                .iter()
                .filter_map(review_record)
                .collect()
        };
        let requested = at(pull, "/reviewRequests/nodes")
            .as_array()
            .map_or_default(Vec::as_slice)
            .iter()
            .filter_map(|request| requested_reviewer(at(request, "/requestedReviewer")))
            .collect();
        let standings = ReviewersOnHost {
            viewer_login: at(&data, "/viewer/login")
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            author_login: at(pull, "/author/login").as_str().map(str::to_owned),
            latest: records("/latestReviews/nodes"),
            verdicts: records("/latestOpinionatedReviews/nodes"),
            requested,
        }
        .standings();
        Ok(PullRequestReviews {
            viewer_avatar_url: at(&data, "/viewer/avatarUrl").as_str().map(Arc::from),
            viewer_last: viewer_latest_review(pr, at(pull, "/viewerLatestReview"))?,
            standings,
        })
    }

    fn viewer_authored(&self, pr: &PullRequestUrl) -> Result<bool, HostError> {
        let data = self
            .graphql(
                "query($owner: String!, $name: String!, $number: Int!) {
                    repository(owner: $owner, name: $name) { pullRequest(number: $number) { viewerDidAuthor } }
                }",
                &pull_request_variables(pr, &serde_json::Value::Null),
            )
            .map_err(|error| error.context(format!("could not tell who wrote {pr}")))?;
        Ok(at(&data, "/repository/pullRequest/viewerDidAuthor")
            .as_bool()
            .with_context(|| format!("GitHub did not say who wrote {pr}"))?)
    }

    fn add_review_thread(
        &self,
        pr: &PullRequestUrl,
        place: &CommentPlace,
        body: &str,
    ) -> Result<(), HostError> {
        self.add_thread_to_pending_review(pr, place, body)
            .map(|_| ())
    }

    /// A thread in a new pending review, posted right away. GitHub would add the thread to the
    /// viewer's pending review and this would post all of it, so a pending review refuses it.
    fn comment_now(
        &self,
        pr: &PullRequestUrl,
        place: &CommentPlace,
        body: &str,
    ) -> Result<(), HostError> {
        if self.pending_review_id(pr)?.is_some() {
            return Err(HostError::PendingReviewExists);
        }
        let reported = self.add_thread_to_pending_review(pr, place, body)?;
        let review_id = self
            .review_holding_new_comment(pr, reported)
            .map_err(|error| error.context("could not post the comment"))?;
        let posted = self.graphql(
            "mutation($input: SubmitPullRequestReviewInput!) {
                submitPullRequestReview(input: $input) { clientMutationId }
            }",
            &serde_json::json!({"input": {"pullRequestReviewId": review_id, "event": "COMMENT"}}),
        );
        if let Err(error) = posted {
            let taken_back = self.graphql(
                "mutation($input: DeletePullRequestReviewInput!) {
                    deletePullRequestReview(input: $input) { clientMutationId }
                }",
                &serde_json::json!({"input": {"pullRequestReviewId": review_id}}),
            );
            let error = error.context("could not post the comment");
            return Err(match taken_back {
                Ok(_) => error,
                Err(cleanup) => error.context(format!(
                    "the comment is left in your pending review on GitHub, which could not be deleted ({cleanup:#})"
                )),
            });
        }
        Ok(())
    }

    fn submit_review(&self, pr: &PullRequestUrl, body: &str) -> Result<(), HostError> {
        self.send_review(pr, ReviewEvent::Comment, body)
    }

    fn approve(&self, pr: &PullRequestUrl, body: &str) -> Result<(), HostError> {
        self.send_review(pr, ReviewEvent::Approve, body)
    }
}

impl ChangeRequestsPort for GitHub {
    fn request_changes(&self, pr: &PullRequestUrl, body: &str) -> Result<(), HostError> {
        self.send_review(pr, ReviewEvent::RequestChanges, body)
    }
}

/// GitHub's `PullRequestReviewEvent`: what a review it is sent says of the PR.
#[derive(Debug, Clone, Copy)]
enum ReviewEvent {
    Comment,
    Approve,
    RequestChanges,
}

impl ReviewEvent {
    fn name(self) -> &'static str {
        match self {
            Self::Comment => "COMMENT",
            Self::Approve => "APPROVE",
            Self::RequestChanges => "REQUEST_CHANGES",
        }
    }
}

/// Reads one repo through the GitHub API, for PRs without a local clone.
struct GitHubCodeSource {
    github: GitHub,
    repo: RepoName,
}

#[derive(Deserialize)]
struct CompareJson {
    merge_base_commit: CommitRefJson,
}

impl GitHubCodeSource {
    fn compare_path(&self, base: &Sha, head: &Sha) -> String {
        format!("repos/{}/compare/{base}...{head}", self.repo)
    }
}

impl CodeSource for GitHubCodeSource {
    fn file_at(&self, sha: &Sha, path: &FilePath) -> anyhow::Result<String> {
        Ok(String::from_utf8_lossy(&self.blob_at(sha, path)?).into_owned())
    }

    fn blob_at(&self, sha: &Sha, path: &FilePath) -> anyhow::Result<Arc<[u8]>> {
        let url = format!(
            "repos/{}/contents/{}?ref={sha}",
            self.repo,
            url_path::encode(path.as_str())
        );
        let mut response = self
            .github
            .get(&url, "application/vnd.github.raw+json")
            .with_context(|| format!("could not read {path} at {sha} from GitHub"))?;
        Ok(response.body_mut().read_to_vec()?.into())
    }

    fn blob_info_at(&self, sha: &Sha, path: &FilePath) -> anyhow::Result<BlobInfo> {
        #[derive(Deserialize)]
        struct ContentsJson {
            sha: String,
            size: u64,
        }
        let url = format!(
            "repos/{}/contents/{}?ref={sha}",
            self.repo,
            url_path::encode(path.as_str())
        );
        let contents: ContentsJson = self
            .github
            .get(&url, "application/vnd.github.object+json")
            .and_then(|mut response| Ok(response.body_mut().read_json()?))
            .with_context(|| format!("could not look up {path} at {sha} on GitHub"))?;
        Ok(BlobInfo {
            id: contents.sha,
            size: contents.size,
        })
    }

    fn diff(&self, base: &Sha, head: &Sha) -> anyhow::Result<Vec<FileDiff>> {
        let patch = self
            .github
            .get(
                &self.compare_path(base, head),
                "application/vnd.github.diff",
            )
            .and_then(|mut response| Ok(response.body_mut().read_to_string()?))
            .map_err(|error| match error.downcast_ref::<ureq::Error>() {
                Some(ureq::Error::StatusCode(406 | 422)) => anyhow::anyhow!(
                    "GitHub refuses to send the diff {base}...{head} because it is too large; \
                     use a local clone of {} (run from inside it, or list it under [clones] in the config)",
                    self.repo
                ),
                _ => error.context(format!("could not read the diff {base}...{head} from GitHub")),
            })?;
        parse_unified_diff(&patch)
    }

    fn merge_base(&self, a: &Sha, b: &Sha) -> anyhow::Result<Sha> {
        let compare: CompareJson = self
            .github
            .get(&self.compare_path(a, b), "application/vnd.github+json")
            .and_then(|mut response| Ok(response.body_mut().read_json()?))
            .with_context(|| format!("could not find the merge base of {a} and {b} on GitHub"))?;
        Ok(Sha::new(&compare.merge_base_commit.sha))
    }

    fn working_tree_is_at(&self, _head: &Sha) -> bool {
        false
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReviewThreadInput<'a> {
    pull_request_id: &'a str,
    path: &'a str,
    body: &'a str,
    subject_type: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<LineNumber>,
    #[serde(skip_serializing_if = "Option::is_none")]
    side: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    start_line: Option<LineNumber>,
    #[serde(skip_serializing_if = "Option::is_none")]
    start_side: Option<&'static str>,
}

impl<'a> ReviewThreadInput<'a> {
    fn new(pull_request_id: &'a str, path: &'a str, body: &'a str) -> Self {
        Self {
            pull_request_id,
            path,
            body,
            subject_type: "LINE",
            line: None,
            side: None,
            start_line: None,
            start_side: None,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReplyInput<'a> {
    pull_request_review_thread_id: &'a str,
    body: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pull_request_review_id: Option<String>,
}

/// GitHub counts lines from 1 and answers `null` for none; a 0 is taken as none too, so the thread still shows.
/// GitHub's message on one line: "Rules found\n\nA check is expected." reads "Rules found. A check
/// is expected."
fn sentences_of(message: &str) -> String {
    message
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            if line.ends_with(['.', '!', '?', ':']) {
                line.to_owned()
            } else {
                format!("{line}.")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn thread_line(line: Option<usize>) -> Option<LineNumber> {
    line.and_then(|line| LineNumber::try_from(line).ok())
}

/// GitHub gives this refusal no error type, only the message
/// "User can only have one pending review per pull request".
const ONE_PENDING_REVIEW: &str = "one pending review";

/// Only a new thread or a reply can meet the viewer's other pending review; elsewhere the
/// same words stay a plain failure.
fn one_pending_review(error: HostError) -> HostError {
    match error {
        HostError::Other(error) if format!("{error:#}").contains(ONE_PENDING_REVIEW) => {
            HostError::PendingReviewExists
        }
        error => error,
    }
}

fn graphql_side(side: Side) -> &'static str {
    match side {
        Side::Base => "LEFT",
        Side::Head => "RIGHT",
    }
}

fn non_empty_id(id: &serde_json::Value) -> Option<String> {
    id.as_str().filter(|id| !id.is_empty()).map(str::to_owned)
}

/// `gh` holds the reviewer's GitHub login, so private repos clone too.
impl HostedCodePort for GitHub {
    fn code_of(&self, repo: &RepoName) -> anyhow::Result<Arc<dyn CodeSource>> {
        Ok(Arc::new(GitHubCodeSource {
            github: self.clone(),
            repo: repo.clone(),
        }))
    }
}

impl ClonePort for GitHub {
    fn clone_repo(&self, repo: &RepoName, folder: &Path) -> anyhow::Result<()> {
        let output = Command::new(&self.gh)
            .args(["repo", "clone", &repo.to_string()])
            .arg(folder)
            .output()
            .with_context(|| format!("could not run {}", self.gh.display()))?;
        if !output.status.success() {
            anyhow::bail!("{}", String::from_utf8_lossy(&output.stderr).trim());
        }
        Ok(())
    }
}

fn token_from_gh_cli() -> Option<String> {
    let output = Command::new("gh").args(["auth", "token"]).output().ok()?;
    let token = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    (output.status.success() && !token.is_empty()).then_some(token)
}

const REVIEW_THREADS_QUERY: &str = "query($owner: String!, $name: String!, $number: Int!, $after: String) {
  repository(owner: $owner, name: $name) { pullRequest(number: $number) {
    reviewThreads(first: 100, after: $after) {
      pageInfo { hasNextPage endCursor }
      nodes { id isResolved isOutdated path line startLine originalLine originalStartLine diffSide subjectType
        comments(first: 50) { nodes { id url body viewerDidAuthor reactionGroups { content viewerHasReacted reactors { totalCount } } originalCommit { oid } author { login __typename avatarUrl(size: 64) } } } }
    }
  } }
}";

pub(crate) struct ReviewThreadsPage {
    pub threads: Vec<ReviewThread>,
    pub next_cursor: Option<String>,
}

pub(crate) fn parse_review_threads(
    answer: &serde_json::Value,
) -> anyhow::Result<ReviewThreadsPage> {
    #[derive(Deserialize)]
    struct Answer {
        data: Option<Data>,
    }
    #[derive(Deserialize)]
    struct Data {
        repository: Repository,
    }
    #[derive(Deserialize)]
    struct Repository {
        #[serde(rename = "pullRequest")]
        pull_request: PullRequest,
    }
    #[derive(Deserialize)]
    struct PullRequest {
        #[serde(rename = "reviewThreads")]
        review_threads: Threads,
    }
    #[derive(Deserialize)]
    struct Threads {
        #[serde(rename = "pageInfo")]
        page_info: PageInfo,
        nodes: Vec<ThreadJson>,
    }
    #[derive(Deserialize)]
    struct PageInfo {
        #[serde(rename = "hasNextPage")]
        has_next_page: bool,
        #[serde(rename = "endCursor")]
        end_cursor: Option<String>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct ThreadJson {
        id: String,
        is_resolved: bool,
        is_outdated: bool,
        path: FilePath,
        line: Option<usize>,
        start_line: Option<usize>,
        original_line: Option<usize>,
        original_start_line: Option<usize>,
        diff_side: String,
        subject_type: String,
        comments: Comments,
    }
    #[derive(Deserialize)]
    struct Comments {
        nodes: Vec<CommentJson>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct CommentJson {
        id: String,
        url: String,
        #[serde(default)]
        reaction_groups: Vec<ReactionGroupJson>,
        body: String,
        #[serde(default)]
        viewer_did_author: bool,
        original_commit: Option<CommitJson>,
        /// GitHub answers `null` for a deleted account.
        author: Option<AuthorJson>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct ReactionGroupJson {
        content: String,
        viewer_has_reacted: bool,
        reactors: ReactorsJson,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct ReactorsJson {
        total_count: usize,
    }
    #[derive(Deserialize)]
    struct CommitJson {
        oid: String,
    }
    #[derive(Deserialize)]
    struct AuthorJson {
        login: String,
        #[serde(default, rename = "avatarUrl")]
        avatar_url: String,
        #[serde(rename = "__typename")]
        kind: String,
    }

    let answer: Answer = serde_json::from_value(answer.clone())?;
    let threads = answer
        .data
        .context("GitHub answered the review threads query with an error")?
        .repository
        .pull_request
        .review_threads;
    Ok(ReviewThreadsPage {
        next_cursor: threads
            .page_info
            .has_next_page
            .then_some(threads.page_info.end_cursor)
            .flatten(),
        threads: threads
            .nodes
            .into_iter()
            .map(|thread| ReviewThread {
                id: ThreadId::new(&thread.id),
                is_resolved: thread.is_resolved,
                is_outdated: thread.is_outdated,
                path: thread.path,
                line: thread_line(thread.line),
                start_line: thread_line(thread.start_line),
                side: if thread.diff_side == "LEFT" {
                    Side::Base
                } else {
                    Side::Head
                },
                is_file_comment: thread.subject_type == "FILE",
                original_line: thread_line(thread.original_line),
                original_start_line: thread_line(thread.original_start_line),
                original_commit: thread
                    .comments
                    .nodes
                    .iter()
                    .find_map(|comment| comment.original_commit.as_ref())
                    .map(|commit| commit.oid.clone()),
                comments: thread
                    .comments
                    .nodes
                    .into_iter()
                    .map(|comment| ThreadComment {
                        avatar_url: comment
                            .author
                            .as_ref()
                            .map(|author| author.avatar_url.clone())
                            .filter(|url| !url.is_empty()),
                        is_bot: comment
                            .author
                            .as_ref()
                            .is_some_and(|author| author.kind == "Bot"),
                        by_agent: None,
                        author: comment
                            .author
                            .map_or_else(|| "ghost".to_owned(), |author| author.login),
                        id: CommentId::new(&comment.id),
                        by_viewer: comment.viewer_did_author,
                        body: comment.body,
                        url: comment.url,
                        reactions: comment
                            .reaction_groups
                            .into_iter()
                            .filter(|group| group.reactors.total_count > 0)
                            .filter_map(|group| {
                                Some(ReactionCount {
                                    reaction: names::reaction_named(&group.content)?,
                                    count: group.reactors.total_count,
                                    viewer_has_reacted: group.viewer_has_reacted,
                                })
                            })
                            .collect(),
                    })
                    .collect(),
            })
            .collect(),
    })
}
