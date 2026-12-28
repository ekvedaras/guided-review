use crate::support::folders_in;
use guided_review::review_subject::ReviewSubject;
use std::fs;
use std::path::Path;
use std::str::FromStr;

use crate::support::fake_ports::{FakeHost, HostFault, SentLog};
use guided_review::tour::{BasicTour, Tour, ToursOnDisk};
use guided_review::viewer::{
    ActivePr, NotPickable, OpenDecision, OpenOrigin, Pick, PrAuthor, PrSwitcher,
    RelevantPullRequest, RelevantPullRequests, RelevantPullRequestsPort, WhyListed, WritingFact,
};
use tempfile::TempDir;

const SHOP_7: &str = "https://github.com/acme/shop/pull/7";
const BLOG_7: &str = "https://github.com/acme/blog/pull/7";
const API_31: &str = "https://github.com/acme/api/pull/31";

/// A PR for GitHub's rows, or its review subject for what the switcher hands on.
fn pr<Read: FromStr<Err = anyhow::Error>>(url: &str) -> Read {
    url.parse().unwrap()
}

fn relevant(url: &str, title: &str, author: &str, why: WhyListed) -> RelevantPullRequest {
    RelevantPullRequest {
        url: pr(url),
        title: title.to_owned(),
        author: PrAuthor {
            login: author.into(),
            avatar_url: None,
        },
        is_draft: false,
        state: guided_review::viewer::PrState::Open,
        updated_at: "2026-11-06T07:00:00Z".to_owned(),
        why_listed: why,
    }
}

fn three_pull_requests() -> FakeHost {
    let mut draft = relevant(BLOG_7, "Fix feed", "ekvedaras", WhyListed::Mine);
    draft.is_draft = true;
    FakeHost::with_pull("a", "b", &SentLog::default()).with_relevant_pull_requests(
        RelevantPullRequests {
            pull_requests: vec![
                draft,
                relevant(API_31, "Rate limits", "dave", WhyListed::ReviewRequested),
                relevant(SHOP_7, "Add checkout", "alice", WhyListed::Involved),
            ],
            teams_left_out: Vec::new(),
        },
    )
}

fn write_tour(home: &Path, url: &str) {
    let path = Tour::path_for(&folders_in(home), &pr::<ReviewSubject>(url));
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "{}").unwrap();
}

fn home_with_tour_of(url: &str) -> TempDir {
    let home = TempDir::new().unwrap();
    write_tour(home.path(), url);
    home
}

fn loaded(host: &FakeHost, home: &Path) -> PrSwitcher {
    let mut switcher = PrSwitcher::default();
    switcher.loaded(host.relevant_pull_requests(), &folders_in(home));
    switcher
}

fn visible_urls(switcher: &PrSwitcher) -> Vec<String> {
    switcher
        .visible()
        .map(|row| row.pull_request().unwrap().url.to_string())
        .collect()
}

const SHOP_40: &str = "https://github.com/acme/shop/pull/40";

fn found(switcher: &mut PrSwitcher, words: &str, home: &Path) {
    let found = vec![
        relevant(SHOP_7, "Add checkout", "alice", WhyListed::Found),
        relevant(SHOP_40, "Add payments", "carol", WhyListed::Found),
    ];
    switcher.searching(words);
    switcher.found(words, Ok(found), &folders_in(home));
}

#[test]
fn words_none_of_your_rows_match_turn_on_the_search_of_everyones_prs() {
    let home = TempDir::new().unwrap();
    let mut switcher = loaded(&three_pull_requests(), home.path());

    switcher.filter("checkout");
    assert!(!switcher.searches_everyone());
    assert_eq!(switcher.search_wanted(), None);

    switcher.filter("payments");
    assert!(switcher.searches_everyone());
    assert_eq!(switcher.search_wanted().as_deref(), Some("payments"));
}

#[test]
fn a_pr_number_that_only_starts_one_of_yours_turns_on_the_search_of_everyones_prs() {
    let home = TempDir::new().unwrap();
    let mut switcher = loaded(&three_pull_requests(), home.path());

    switcher.filter("#31");
    assert!(!switcher.searches_everyone());

    switcher.filter("#3");
    assert!(switcher.searches_everyone());
    assert_eq!(switcher.search_wanted().as_deref(), Some("#3"));
}

#[test]
fn the_link_of_a_pr_of_yours_shows_it() {
    let home = TempDir::new().unwrap();
    let mut switcher = loaded(&three_pull_requests(), home.path());

    switcher.filter(SHOP_7);

    assert_eq!(visible_urls(&switcher), [SHOP_7]);
    assert!(!switcher.searches_everyone());
}

#[test]
fn words_your_rows_hold_only_as_scattered_letters_turn_on_the_search_of_everyones_prs() {
    let home = TempDir::new().unwrap();
    let mut switcher = loaded(&three_pull_requests(), home.path());

    switcher.filter("fxfd");

    assert_eq!(visible_urls(&switcher), [BLOG_7]);
    assert!(switcher.searches_everyone());
}

#[test]
fn found_prs_join_their_repo_after_yours_and_one_you_have_shows_once() {
    let home = TempDir::new().unwrap();
    let mut switcher = loaded(&three_pull_requests(), home.path());
    switcher.toggle_everyone();
    switcher.filter("add");

    found(&mut switcher, "add", home.path());

    assert_eq!(visible_urls(&switcher), [SHOP_7, SHOP_40]);
    assert_eq!(switcher.search_wanted(), None);
}

#[test]
fn an_answer_for_words_no_longer_typed_is_dropped() {
    let home = TempDir::new().unwrap();
    let mut switcher = loaded(&three_pull_requests(), home.path());
    switcher.toggle_everyone();
    switcher.filter("pay");

    found(&mut switcher, "pa", home.path());

    assert_eq!(visible_urls(&switcher), Vec::<String>::new());
    assert_eq!(switcher.search_wanted().as_deref(), Some("pay"));
}

#[test]
fn turning_the_search_of_everyones_prs_off_leaves_only_yours() {
    let home = TempDir::new().unwrap();
    let mut switcher = loaded(&three_pull_requests(), home.path());
    switcher.filter("add");
    switcher.toggle_everyone();
    found(&mut switcher, "add", home.path());

    switcher.toggle_everyone();

    assert_eq!(visible_urls(&switcher), [SHOP_7]);
}

#[test]
fn a_row_carries_what_the_reviewer_needs_to_pick_without_opening() {
    let home = home_with_tour_of(API_31);

    let switcher = loaded(&three_pull_requests(), home.path());

    let rows: Vec<_> = switcher.visible().collect();
    let [feed, limits, _] = rows.as_slice() else {
        panic!("expected three rows");
    };
    assert_eq!(feed.pull_request().unwrap().url.short(), "acme/blog#7");
    assert_eq!(feed.pull_request().unwrap().title, "Fix feed");
    assert!(feed.pull_request().unwrap().is_draft);
    assert_eq!(feed.pull_request().unwrap().why_listed, WhyListed::Mine);
    assert_eq!(limits.pull_request().unwrap().author.login.as_ref(), "dave");
}

fn write_basic_tour(home: &Path, url: &str) {
    let path = Tour::basic_path_for(&folders_in(home), &pr::<ReviewSubject>(url));
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let pin = serde_json::from_value(serde_json::json!({})).unwrap();
    BasicTour::new(pin, "A PR".to_owned()).save(&path).unwrap();
}

#[test]
fn a_row_says_which_tours_the_pull_request_has_on_disk() {
    let home = home_with_tour_of(API_31);
    write_basic_tour(home.path(), SHOP_7);

    let switcher = loaded(&three_pull_requests(), home.path());

    let tours: Vec<_> = switcher.visible().map(|row| row.tour.on_disk).collect();
    assert_eq!(
        tours,
        [ToursOnDisk::None, ToursOnDisk::Guided, ToursOnDisk::Basic]
    );
}

#[test]
fn a_tour_written_since_the_list_loaded_shows_when_the_tours_are_checked_again() {
    let home = TempDir::new().unwrap();
    let mut switcher = loaded(&three_pull_requests(), home.path());
    write_tour(home.path(), SHOP_7);

    switcher.check_tours(&folders_in(home.path()), &ActivePr::default());

    let tours: Vec<_> = switcher.visible().map(|row| row.tour.on_disk).collect();
    assert_eq!(
        tours,
        [ToursOnDisk::None, ToursOnDisk::None, ToursOnDisk::Guided]
    );
}

#[test]
fn typing_filters_by_repo_number_title_and_author_ignoring_case() {
    let home = TempDir::new().unwrap();
    let mut switcher = loaded(&three_pull_requests(), home.path());

    switcher.filter("ALICE");
    assert_eq!(visible_urls(&switcher), [SHOP_7]);

    switcher.filter("blog 7");
    assert_eq!(visible_urls(&switcher), [BLOG_7]);

    switcher.filter("rate");
    assert_eq!(visible_urls(&switcher), [API_31]);

    switcher.filter("shp 7");
    assert_eq!(
        visible_urls(&switcher),
        [SHOP_7],
        "letters in order, with gaps"
    );

    switcher.filter("");
    assert_eq!(visible_urls(&switcher), [BLOG_7, API_31, SHOP_7]);
}

#[test]
fn picking_a_pull_request_with_a_tour_switches_to_it() {
    let home = home_with_tour_of(API_31);
    let switcher = loaded(&three_pull_requests(), home.path());

    assert_eq!(switcher.pick(1).unwrap(), Pick::Show(pr(API_31)));
}

#[test]
fn picking_a_pull_request_with_no_tour_shows_it_as_a_basic_tour() {
    let home = TempDir::new().unwrap();
    let switcher = loaded(&three_pull_requests(), home.path());

    assert_eq!(switcher.pick(0).unwrap(), Pick::Show(pr(BLOG_7)));
    assert_eq!(
        switcher.tour_label(switcher.visible().next().unwrap()),
        None,
        "a basic tour, as most rows have, is not named"
    );
}

#[test]
fn a_row_names_the_tour_it_opens_only_when_it_is_guided_or_guided_ready() {
    let home = home_with_tour_of(API_31);
    write_basic_tour(home.path(), BLOG_7);
    write_basic_tour(home.path(), SHOP_7);
    write_tour(home.path(), SHOP_7);

    let switcher = loaded(&three_pull_requests(), home.path());

    let labels: Vec<_> = switcher
        .visible()
        .map(|row| switcher.tour_label(row))
        .collect();
    assert_eq!(labels, [None, Some("guided"), Some("guided ready")]);
}

#[test]
fn rows_say_which_tours_are_being_written_failed_or_have_an_unseen_agent_reply() {
    let home = home_with_tour_of(API_31);
    let mut switcher = loaded(&three_pull_requests(), home.path());
    let mut active = ActivePr::default();
    active.write(pr(BLOG_7));
    active.write(pr(SHOP_7));
    active.writer_started(&pr(SHOP_7), Err(anyhow::anyhow!("no room")));
    active.agent_replied(&pr(API_31));

    switcher.check_tours(&folders_in(home.path()), &active);

    let rows: Vec<_> = switcher.visible().collect();
    let tours: Vec<_> = rows.iter().map(|row| row.tour).collect();
    assert_eq!(
        tours.iter().map(|tour| tour.writing).collect::<Vec<_>>(),
        [WritingFact::Writing, WritingFact::None, WritingFact::Failed]
    );
    assert_eq!(tours[1].on_disk, ToursOnDisk::Guided);
    let labels: Vec<_> = rows.iter().map(|row| switcher.tour_label(row)).collect();
    assert_eq!(
        labels,
        [Some("writing"), Some("guided"), Some("writing failed")]
    );
    let unseen: Vec<_> = rows.iter().map(|row| row.has_unseen_reply).collect();
    assert_eq!(unseen, [false, true, false]);
    assert_eq!(
        switcher.pick(0).unwrap(),
        Pick::Write(pr(BLOG_7)),
        "shows its writing"
    );
}

#[test]
fn picking_counts_rows_as_filtered() {
    let home = home_with_tour_of(SHOP_7);
    let mut switcher = loaded(&three_pull_requests(), home.path());

    switcher.filter("checkout");

    assert_eq!(switcher.pick(0).unwrap(), Pick::Show(pr(SHOP_7)));
    assert_eq!(switcher.pick(1), Err(NotPickable::NoSuchRow));
}

#[test]
fn github_that_cannot_be_reached_is_said_in_the_switcher_and_the_list_stays_empty() {
    let host = three_pull_requests();
    host.inject(HostFault::RelevantListAnswersAnError);

    let switcher = loaded(&host, TempDir::new().unwrap().path());

    assert_eq!(switcher.visible().count(), 0);
    let notice = switcher.notice().unwrap();
    assert!(
        notice.contains(crate::support::fake_ports::HOST_ERROR),
        "{notice}"
    );
}

#[test]
fn a_failed_refresh_keeps_the_rows_already_listed_and_gives_the_reason() {
    let host = three_pull_requests();
    let home = TempDir::new().unwrap();
    let mut switcher = loaded(&host, home.path());

    host.inject(HostFault::RelevantListAnswersAnError);
    switcher.refreshing();
    switcher.loaded(host.relevant_pull_requests(), &folders_in(home.path()));

    assert_eq!(visible_urls(&switcher), [BLOG_7, API_31, SHOP_7]);
    let notice = switcher.notice().unwrap();
    assert!(
        notice.contains(crate::support::fake_ports::HOST_ERROR),
        "{notice}"
    );
    assert!(!switcher.is_refreshing());
}

#[test]
fn while_a_refresh_runs_the_old_rows_stay_and_the_switcher_says_it_refreshes() {
    let home = TempDir::new().unwrap();
    let mut switcher = loaded(&three_pull_requests(), home.path());
    assert!(!switcher.is_refreshing());

    switcher.refreshing();

    assert!(switcher.is_refreshing());
    assert!(!switcher.is_loading(), "there is a list to show");
    assert_eq!(switcher.visible().count(), 3);
}

#[test]
fn while_the_list_loads_the_switcher_says_so() {
    let mut switcher = PrSwitcher::default();
    assert!(switcher.is_loading());

    switcher.loaded(
        Ok(RelevantPullRequests::default()),
        &folders_in(Path::new("/nowhere")),
    );

    assert!(!switcher.is_loading());
    assert_eq!(switcher.notice(), None);
}

#[test]
fn teams_that_were_not_searched_are_named() {
    let mut switcher = PrSwitcher::default();

    switcher.loaded(
        Ok(RelevantPullRequests {
            pull_requests: Vec::new(),
            teams_left_out: vec!["acme/team11".to_owned(), "acme/team12".to_owned()],
        }),
        &folders_in(Path::new("/nowhere")),
    );

    let notice = switcher.notice().unwrap();
    assert!(
        notice.contains("acme/team11") && notice.contains("acme/team12"),
        "{notice}"
    );
}

#[test]
fn a_reload_after_a_failure_clears_the_notice_and_keeps_the_filter() {
    let host = three_pull_requests();
    host.inject(HostFault::RelevantListAnswersAnError);
    let home = TempDir::new().unwrap();
    let mut switcher = loaded(&host, home.path());
    switcher.filter("alice");

    host.heal(&HostFault::RelevantListAnswersAnError);
    switcher.loaded(host.relevant_pull_requests(), &folders_in(home.path()));

    assert_eq!(switcher.notice(), None);
    assert_eq!(visible_urls(&switcher), [SHOP_7]);
}

fn show(active: &mut ActivePr, url: &str) {
    let OpenDecision::Build(ticket) = active.request(pr(url), OpenOrigin::Reviewer) else {
        panic!("builds");
    };
    active.finished(ticket, Ok::<_, anyhow::Error>(()));
}

fn twelve_pull_requests() -> PrSwitcher {
    let pull_requests = (1..=12)
        .map(|number| {
            relevant(
                &format!("https://github.com/acme/shop/pull/{number}"),
                &format!("Change {number}"),
                "alice",
                WhyListed::Mine,
            )
        })
        .collect();
    let mut switcher = PrSwitcher::default();
    switcher.loaded(
        Ok(RelevantPullRequests {
            pull_requests,
            teams_left_out: Vec::new(),
        }),
        &folders_in(Path::new("/nowhere")),
    );
    switcher
}

#[test]
fn the_selection_comes_round_at_both_ends_of_the_list() {
    let mut switcher = twelve_pull_requests();

    switcher.select_previous();
    assert_eq!(switcher.selected(), 11);
    switcher.select_next();

    assert_eq!(switcher.selected(), 0);
}

#[test]
fn typing_puts_the_selection_back_on_the_first_row() {
    let mut switcher = twelve_pull_requests();
    for _ in 0..11 {
        switcher.select_next();
    }

    switcher.filter("change");

    assert_eq!(switcher.selected(), 0);
}

#[test]
fn the_pull_request_under_review_is_marked_and_the_list_opens_with_it_selected() {
    let home = TempDir::new().unwrap();
    let mut switcher = twelve_pull_requests();
    let mut active = ActivePr::default();
    show(&mut active, "https://github.com/acme/shop/pull/11");

    switcher.check_tours(&folders_in(home.path()), &active);
    switcher.select_active();

    let marked: Vec<_> = switcher
        .visible()
        .filter(|row| row.is_active)
        .map(|row| row.pull_request().unwrap().url.short())
        .collect();
    assert_eq!(marked, ["acme/shop#11"]);
    assert_eq!(switcher.selected(), 10);
}

#[test]
fn with_no_pull_request_under_review_the_list_opens_on_its_first_row() {
    let home = TempDir::new().unwrap();
    let mut switcher = twelve_pull_requests();
    switcher.select_next();

    switcher.check_tours(&folders_in(home.path()), &ActivePr::default());
    switcher.select_active();

    assert_eq!(switcher.selected(), 0);
}
