use std::sync::Arc;

use crate::support::FixtureRepo;
use guided_review::open_review::{OpenedReview, open_review};
use guided_review::review_subject::ReviewSubject;
use guided_review::tour::Tour;
use serde_json::json;

const PR: &str = "https://github.com/acme/shop/pull/7";

fn pr() -> ReviewSubject {
    PR.parse().unwrap()
}

fn shop_with_a_tour() -> FixtureRepo {
    let repo = FixtureRepo::cloned_from("acme/shop");
    repo.write("README.md", "hello\n");
    let base = repo.commit("base");
    repo.write("README.md", "hello\nworld\n");
    let head = repo.commit("head");
    let tour = json!({
        "pr": PR,
        "base": base,
        "head": head,
        "title": "Hello world",
        "summary": [],
        "steps": [{"id": "readme", "title": "Readme", "why": "w", "pieces": [{"file": "README.md"}]}],
    });
    let path = Tour::path_for(&repo.folders(), &pr());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, tour.to_string()).unwrap();
    repo
}

#[test]
fn a_dropped_review_frees_its_code_source() {
    let repo = shop_with_a_tour();
    let opened = open_review(&pr(), repo.path(), &repo.folders()).unwrap();
    let source = Arc::downgrade(&opened.source);

    drop(opened);

    assert!(source.upgrade().is_none());
}

/// What a push moves the tour to when the clone cannot give the new commits at once.
fn move_the_tour_to_a_head_the_clone_lacks(repo: &FixtureRepo) {
    repo.git(&[
        "config",
        "url./nowhere/shop.insteadOf",
        "git@github.com:acme/shop.git",
    ]);
    let path = Tour::path_for(&repo.folders(), &pr());
    let moved = std::fs::read_to_string(&path).unwrap().replace(
        &repo.git(&["rev-parse", "HEAD"]),
        "0123456789012345678901234567890123456789",
    );
    std::fs::write(path, moved).unwrap();
}

#[test]
fn a_clone_that_lacks_the_tours_commits_opens_the_tour_as_it_was_last_shown() {
    let repo = shop_with_a_tour();
    let shown_head = open_review(&pr(), repo.path(), &repo.folders())
        .unwrap()
        .review
        .head()
        .clone();
    move_the_tour_to_a_head_the_clone_lacks(&repo);

    let opened = open_review(&pr(), repo.path(), &repo.folders()).unwrap();

    assert_eq!(opened.review.head(), &shown_head);
    assert!(opened.catching_up);
}

#[test]
fn a_re_pin_to_the_head_the_clone_lacks_labels_nothing_on_the_tour_last_shown() {
    let repo = shop_with_a_tour();
    let mut first = open_review(&pr(), repo.path(), &repo.folders())
        .unwrap()
        .review;
    first.go_to(&"readme".into());
    let piece = first.current_step().unwrap().pieces[0].id.to_string();
    let shown_head = first.head().to_string();
    drop(first);
    move_the_tour_to_a_head_the_clone_lacks(&repo);
    let state_path = repo
        .home()
        .join(".local/state/guided-review/state/acme/shop/7.json");
    let mut state: serde_json::Value = std::fs::read_to_string(&state_path)
        .map_or_else(|_| json!({}), |text| serde_json::from_str(&text).unwrap());
    state["last_repin"] = json!({
        "from_base": shown_head,
        "from_head": shown_head,
        "to_base": shown_head,
        "to_head": "0123456789012345678901234567890123456789",
        "pieces": {piece: "changed"},
        "gone_by_step": {},
    });
    std::fs::create_dir_all(state_path.parent().unwrap()).unwrap();
    std::fs::write(&state_path, state.to_string()).unwrap();

    let mut review = open_review(&pr(), repo.path(), &repo.folders())
        .unwrap()
        .review;

    review.go_to(&"readme".into());
    let page = review.current_step().unwrap();
    assert_eq!(page.pieces[0].repin_status, None);
    assert!(!page.text_may_be_old);
}

#[test]
fn a_clone_that_has_the_tours_commits_opens_the_tour_as_it_is() {
    let repo = shop_with_a_tour();

    let opened = open_review(&pr(), repo.path(), &repo.folders()).unwrap();

    assert!(!opened.catching_up);
}

#[test]
fn the_reloader_reads_the_tour_file_again() {
    let repo = shop_with_a_tour();
    let opened = open_review(&pr(), repo.path(), &repo.folders()).unwrap();
    assert_eq!(opened.review.title(), "Hello world");
    let path = Tour::path_for(&repo.folders(), &pr());
    let rewritten = std::fs::read_to_string(&path)
        .unwrap()
        .replace("Hello world", "Hello again");
    std::fs::write(path, rewritten).unwrap();

    let reloaded = opened.reloader.run().unwrap();

    assert_eq!(reloaded.review.title(), "Hello again");
}

#[test]
fn an_opened_review_can_be_built_off_the_ui_thread() {
    fn is_send<T: Send>() {}
    is_send::<OpenedReview>();
}

#[test]
fn the_review_shows_as_many_more_lines_as_the_config_says() {
    let repo = shop_with_a_tour();
    let config = repo.home().join(".config/guided-review/config.toml");
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    std::fs::write(config, "more_lines = 5\n").unwrap();

    let opened = open_review(&pr(), repo.path(), &repo.folders()).unwrap();

    assert_eq!(opened.review.display_options().more_lines().get(), 5);
}
