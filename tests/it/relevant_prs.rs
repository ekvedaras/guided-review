use crate::support::graphql::serve_graphql;
use guided_review::github::GitHub;
use guided_review::viewer::{HostError, PrState, RelevantPullRequestsPort, WhyListed};

const TEAMS: &str = include_str!("../fixtures/github/viewer_teams.json");
const RELEVANT: &str = include_str!("../fixtures/github/relevant_pull_requests.json");

fn searches_asked(asked: &str) -> Vec<String> {
    let body: serde_json::Value = serde_json::from_str(asked).unwrap();
    let variables = body.pointer("/variables").unwrap().as_object().unwrap();
    let mut names: Vec<_> = variables.keys().collect();
    names.sort();
    names
        .into_iter()
        .map(|name| variables[name].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn same_numbered_pull_requests_of_two_repos_both_show_newest_update_first() {
    let (url, _) = serve_graphql(vec![TEAMS.into(), RELEVANT.into()]);

    let relevant = GitHub::at(&url).relevant_pull_requests().unwrap();

    let listed: Vec<_> = relevant
        .pull_requests
        .iter()
        .map(|pr| pr.url.to_string())
        .collect();
    assert_eq!(
        listed,
        [
            "https://github.com/acme/blog/pull/7",
            "https://github.com/acme/api/pull/31",
            "https://github.com/acme/shop/pull/7",
            "https://github.com/acme/shop/pull/12",
        ]
    );
}

#[test]
fn a_row_says_who_wrote_it_whether_it_is_a_draft_and_why_it_is_listed() {
    let (url, _) = serve_graphql(vec![TEAMS.into(), RELEVANT.into()]);

    let relevant = GitHub::at(&url).relevant_pull_requests().unwrap();

    let [blog, api, shop, old] = relevant.pull_requests.as_slice() else {
        panic!("expected four, got {relevant:?}");
    };
    assert_eq!(
        (
            blog.title.as_str(),
            blog.author.login.as_ref(),
            blog.is_draft
        ),
        ("Fix feed", "ekvedaras", true)
    );
    assert_eq!(
        blog.author.avatar_url.as_deref(),
        Some("https://avatars.githubusercontent.com/ekvedaras?s=64")
    );
    assert_eq!(blog.why_listed, WhyListed::Mine);
    assert_eq!(blog.updated_at, "2026-11-06T07:00:00Z");
    assert_eq!(
        api.why_listed,
        WhyListed::ReviewRequested,
        "my team is asked"
    );
    assert_eq!(
        (api.author.login.as_ref(), api.author.avatar_url.as_deref()),
        ("ghost", None),
        "GitHub shows a deleted author as null"
    );
    assert_eq!(shop.why_listed, WhyListed::ReviewRequested, "I am asked");
    assert!(!shop.is_draft);
    assert_eq!(old.why_listed, WhyListed::Involved);
}

#[test]
fn one_call_has_a_search_for_involvement_and_one_per_team_without_a_date_limit() {
    let (url, asked) = serve_graphql(vec![TEAMS.into(), RELEVANT.into()]);

    GitHub::at(&url).relevant_pull_requests().unwrap();

    let asked = asked.lock().unwrap();
    assert_eq!(
        searches_asked(&asked[1]),
        [
            "involves:@me is:open is:pr archived:false",
            "team-review-requested:acme/platform is:open is:pr archived:false",
            "team-review-requested:acme/reviewers is:open is:pr archived:false",
        ]
    );
    assert!(asked[1].contains("first: 100"), "{}", asked[1]);
}

#[test]
fn teams_are_read_once_per_app_run() {
    let (url, asked) = serve_graphql(vec![TEAMS.into(), RELEVANT.into(), RELEVANT.into()]);
    let github = GitHub::at(&url);

    github.relevant_pull_requests().unwrap();
    github.relevant_pull_requests().unwrap();

    assert_eq!(asked.lock().unwrap().len(), 3);
}

#[test]
fn at_most_ten_teams_are_searched_and_the_rest_are_named_as_left_out() {
    let slugs: Vec<String> = (1..=12).map(|n| format!("acme/team{n}")).collect();
    let nodes: Vec<String> = slugs
        .iter()
        .map(|slug| format!(r#"{{"combinedSlug":"{slug}"}}"#))
        .collect();
    let teams = format!(
        r#"{{"data":{{"viewer":{{"login":"me","organizations":{{"nodes":[{{"teams":{{"nodes":[{}]}}}}]}}}}}}}}"#,
        nodes.join(",")
    );
    let (url, asked) = serve_graphql(vec![teams, r#"{"data":{"viewer":{"login":"me"}}}"#.into()]);

    let relevant = GitHub::at(&url).relevant_pull_requests().unwrap();

    assert_eq!(searches_asked(&asked.lock().unwrap()[1]).len(), 11);
    assert_eq!(relevant.teams_left_out, ["acme/team11", "acme/team12"]);
}

const OWNERS: &str = r#"{"data":{"viewer":{"login":"ana","organizations":{"nodes":[{"login":"acme"},{"login":"umbrella"}]}}}}"#;

fn found_node(url: &str, author: &str) -> String {
    format!(
        r#"{{"number":1,"url":"{url}","title":"Add the cart","isDraft":false,"updatedAt":"2026-11-06T07:00:00Z","author":{{"login":"{author}","avatarUrl":null}},"reviewRequests":{{"nodes":[]}}}}"#
    )
}

#[test]
fn a_search_of_everyones_prs_reads_the_open_then_the_closed_prs_of_the_viewers_repos_and_organisations()
 {
    let found = format!(
        r#"{{"data":{{"open":{{"nodes":[{},{{}}]}},"closed":{{"nodes":[{}]}}}}}}"#,
        found_node("https://github.com/acme/shop/pull/9", "bob"),
        found_node("https://github.com/ana/notes/pull/2", "ana")
            .replace(r#""isDraft""#, r#""state":"MERGED","isDraft""#),
    );
    let (url, asked) = serve_graphql(vec![OWNERS.into(), found]);

    let found = GitHub::at(&url).search_pull_requests(" cart ").unwrap();

    assert_eq!(
        searches_asked(&asked.lock().unwrap()[1]),
        [
            "cart user:ana org:acme org:umbrella is:closed is:pr archived:false",
            "cart user:ana org:acme org:umbrella is:open is:pr archived:false",
        ]
    );
    let listed: Vec<_> = found
        .iter()
        .map(|pr| (pr.url.to_string(), pr.why_listed, pr.state))
        .collect();
    assert_eq!(
        listed,
        [
            (
                "https://github.com/acme/shop/pull/9".to_owned(),
                WhyListed::Found,
                PrState::Open
            ),
            (
                "https://github.com/ana/notes/pull/2".to_owned(),
                WhyListed::Mine,
                PrState::Merged
            ),
        ]
    );
}

#[test]
fn a_pr_named_by_its_link_is_searched_in_its_repo_and_comes_before_what_only_mentions_its_number() {
    let answer = format!(
        r#"{{"data":{{"open":{{"nodes":[{}]}},"closed":{{"nodes":[{}]}}}}}}"#,
        found_node("https://github.com/acme/shop/pull/90", "bob"),
        found_node("https://github.com/acme/shop/pull/9", "bob"),
    );
    let (url, asked) = serve_graphql(vec![OWNERS.into(), answer]);

    let found = GitHub::at(&url)
        .search_pull_requests("https://github.com/acme/shop/pull/9")
        .unwrap();

    assert_eq!(
        searches_asked(&asked.lock().unwrap()[1]),
        [
            "9 repo:acme/shop is:closed is:pr archived:false",
            "9 repo:acme/shop is:open is:pr archived:false",
        ]
    );
    let numbers: Vec<_> = found.iter().map(|pr| pr.url.number).collect();
    assert_eq!(numbers, [9, 90]);
}

#[test]
fn a_number_typed_with_its_hash_is_searched_without_it() {
    let empty = r#"{"data":{"open":{"nodes":[]},"closed":{"nodes":[]}}}"#;
    let (url, asked) = serve_graphql(vec![OWNERS.into(), empty.into()]);

    GitHub::at(&url).search_pull_requests("#9").unwrap();

    assert_eq!(
        searches_asked(&asked.lock().unwrap()[1])[0],
        "9 user:ana org:acme org:umbrella is:closed is:pr archived:false"
    );
}

#[test]
fn without_a_token_the_list_is_refused_with_the_reason() {
    let error = GitHub::without_token_at("http://127.0.0.1:1")
        .relevant_pull_requests()
        .unwrap_err();

    assert!(matches!(error, HostError::NoAccess(_)), "{error:?}");
}

mod merged_from_every_host {
    use guided_review::viewer::{PrAuthor, RelevantPullRequest, RelevantPullRequests, WhyListed};

    fn listed(url: &str, updated_at: &str) -> RelevantPullRequest {
        RelevantPullRequest {
            url: url.parse().unwrap(),
            title: "Add the cart".to_owned(),
            author: PrAuthor {
                login: "ana".into(),
                avatar_url: None,
            },
            is_draft: false,
            state: guided_review::viewer::PrState::Open,
            updated_at: updated_at.to_owned(),
            why_listed: WhyListed::Mine,
        }
    }

    fn list(prs: Vec<RelevantPullRequest>, teams_left_out: &[&str]) -> RelevantPullRequests {
        RelevantPullRequests {
            pull_requests: prs,
            teams_left_out: teams_left_out
                .iter()
                .map(|team| (*team).to_owned())
                .collect(),
        }
    }

    fn urls(merged: &RelevantPullRequests) -> Vec<String> {
        merged
            .pull_requests
            .iter()
            .map(|pr| pr.url.to_string())
            .collect()
    }

    #[test]
    fn the_lists_of_every_host_are_one_list_newest_update_first() {
        let first = list(
            vec![
                listed(
                    "https://github.com/acme/shop/pull/3",
                    "2026-11-05T10:00:00Z",
                ),
                listed(
                    "https://github.com/acme/shop/pull/1",
                    "2026-11-01T10:00:00Z",
                ),
            ],
            &["acme/design"],
        );
        let second = list(
            vec![listed(
                "https://github.com/acme/api/pull/2",
                "2026-11-03T10:00:00Z",
            )],
            &["acme/ops"],
        );

        let merged = RelevantPullRequests::merged([Ok::<_, String>(first), Ok(second)]).unwrap();

        assert_eq!(
            urls(&merged),
            [
                "https://github.com/acme/shop/pull/3",
                "https://github.com/acme/api/pull/2",
                "https://github.com/acme/shop/pull/1",
            ]
        );
        assert_eq!(merged.teams_left_out, ["acme/design", "acme/ops"]);
    }

    #[test]
    fn a_host_that_fails_leaves_the_others_listed() {
        let answered = list(
            vec![listed(
                "https://github.com/acme/shop/pull/3",
                "2026-11-05T10:00:00Z",
            )],
            &[],
        );

        let merged =
            RelevantPullRequests::merged([Err("no token".to_owned()), Ok(answered)]).unwrap();

        assert_eq!(urls(&merged), ["https://github.com/acme/shop/pull/3"]);
    }

    #[test]
    fn the_list_fails_when_every_host_fails() {
        let merged = RelevantPullRequests::merged([
            Err::<RelevantPullRequests, _>("no token".to_owned()),
            Err("network is down".to_owned()),
        ]);

        assert_eq!(merged, Err("no token".to_owned()));
    }
}
