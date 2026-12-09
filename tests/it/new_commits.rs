use std::fmt::Write;
use std::path::PathBuf;
use std::sync::Arc;

use crate::support::app_path::AppPath;
use crate::support::fake_ports::{FakeHost, SentLog};
use crate::support::{FixtureRepo, drafts, file_path, on_github};
use guided_review::local_git::LocalGit;
use guided_review::opened_subject::TourRepinner;
use guided_review::pull_request::{PullRequestUrl, Sha};
use guided_review::repin::RepinStatus;
use guided_review::review_subject::ReviewSubject;
use guided_review::tour::{GuidedTour, Tour};
use guided_review::viewer::{
    CommentGesture, CommentPlace, CommentRefusal, CommentResult, Effect, Intent, PageRow,
    PieceDiff, Problem, Review, ReviewStateFile, Screen, SendMode, Side, StepId, TextBox, ThreadId,
    ViewedState, WindowMoment, repin_tour,
};
use guided_review::viewer::{JobOutcome, ReplacingJob};
use serde_json::json;

const PR: &str = "https://github.com/acme/shop/pull/7";

fn order_php(total: u32, tax: u32, keep: u32) -> String {
    format!(
        "<?php\n\nclass Order\n{{\n    public function total(): int\n    {{\n        return {total};\n    }}\n\n    public function tax(): int\n    {{\n        return {tax};\n    }}\n\n    public function keep(): int\n    {{\n        return {keep};\n    }}\n}}\n"
    )
}

fn yaml(lines: &[(usize, &str)]) -> String {
    (1..=30).fold(String::new(), |mut yaml, number| {
        let text = lines
            .iter()
            .find(|(at, _)| *at == number)
            .map_or("same", |(_, text)| text);
        writeln!(yaml, "key{number}: {text}").ok();
        yaml
    })
}

const PRICING_PHP: &str = "<?php\n\nclass Pricing\n{\n    public function discount(): int\n    {\n        return 0;\n    }\n}\n";

/// A tour pinned to the first head. The second head changes `total`, takes `tax` back to what
/// base had (so its piece is gone), keeps `keep`, adds a hunk to config.yaml and a new class.
struct Shop {
    repo: FixtureRepo,
    base: String,
    first_head: String,
}

impl Shop {
    fn with_tour_at_first_head() -> Self {
        let repo = FixtureRepo::cloned_from("acme/shop");
        repo.write("app/Order.php", &order_php(1, 1, 1));
        repo.write("config.yaml", &yaml(&[]));
        repo.write("readme.txt", "old\n");
        repo.write("old.txt", "old\n");
        let base = repo.commit("base");
        repo.write("app/Order.php", &order_php(2, 5, 9));
        repo.write("config.yaml", &yaml(&[(15, "first")]));
        repo.write("readme.txt", "new\n");
        repo.write("old.txt", "new\n");
        let first_head = repo.commit("first head");
        let shop = Self {
            repo,
            base,
            first_head,
        };
        shop.write_steps(&json!([
            {"id": "total", "title": "Total", "pieces": [{"file": "app/Order.php", "symbol": "Order::total"}]},
            {"id": "tax", "title": "Tax", "pieces": [{"file": "app/Order.php", "symbol": "Order::tax"}]},
            {"id": "keep", "title": "Keep", "pieces": [{"file": "app/Order.php", "symbol": "Order::keep"}]},
            {"id": "config", "title": "Config", "pieces": [{"file": "config.yaml"}]},
            {"id": "readme", "title": "Readme", "pieces": [{"file": "readme.txt"}]},
            {"id": "old", "title": "Old", "pieces": [{"file": "old.txt"}]},
        ]));
        shop
    }

    /// The tour at the first head, with these steps.
    fn write_steps(&self, steps: &serde_json::Value) {
        let tour = json!({
            "pr": PR,
            "base": self.base,
            "head": self.first_head,
            "title": "Orders",
            "steps": steps,
        });
        let path = self.tour_path();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, tour.to_string()).unwrap();
    }

    /// A tour of one step, "orders", that shows `Order::total`, which the second head changes,
    /// and `readme.txt`, which it leaves alone.
    fn with_orders_step() -> Self {
        let shop = Self::with_tour_at_first_head();
        shop.write_steps(&json!([
            {"id": "orders", "title": "Orders", "pieces": [
                {"file": "app/Order.php", "symbol": "Order::total"},
                {"file": "readme.txt"},
            ]},
        ]));
        shop
    }

    fn commit_second_head(&self) -> String {
        self.repo.write("app/Order.php", &order_php(3, 1, 9));
        self.repo
            .write("config.yaml", &yaml(&[(3, "added above"), (15, "first")]));
        self.repo.write("app/Pricing.php", PRICING_PHP);
        self.repo.commit("second head")
    }

    fn pr(&self) -> PullRequestUrl {
        PR.parse().unwrap()
    }

    fn tour_path(&self) -> PathBuf {
        Tour::path_for(&self.repo.folders(), &ReviewSubject::from(self.pr()))
    }

    fn state_file(&self) -> ReviewStateFile {
        ReviewStateFile::for_subject(&self.repo.folders(), &ReviewSubject::from(self.pr()))
    }

    fn source(&self) -> LocalGit {
        LocalGit::find(&crate::support::shop_on_github(), self.repo.path())
            .unwrap()
            .unwrap()
    }

    fn open(&self) -> Review {
        let tour = GuidedTour::load(&self.tour_path()).unwrap();
        Review::open(
            tour,
            &self.source(),
            self.state_file(),
            crate::support::fake_ports::every_capability(),
        )
        .unwrap()
    }

    fn tick(&self, steps: &[&str]) {
        let mut review = self.open();
        for step in steps {
            review.tick(&(*step).into()).unwrap();
        }
    }

    fn repin_onto(&self, head: &str) {
        repin_tour(
            &self.repo.folders(),
            &ReviewSubject::from(self.pr()),
            &self.tour_path(),
            &self.state_file(),
            &self.source(),
            &Sha::new(&self.base),
            &Sha::new(head),
        )
        .unwrap();
    }
}

#[test]
fn u_updates_the_tour_once_the_pr_has_new_commits() {
    let shop = Shop::with_tour_at_first_head();
    let mut review = shop.open();
    assert_eq!(
        review.decide(Intent::UpdateTour, WindowMoment::default()),
        Effect::Nothing
    );

    review.pr_head_is(Sha::new(&shop.commit_second_head()));

    assert_eq!(
        review.decide(Intent::UpdateTour, WindowMoment::default()),
        Effect::UpdateTour
    );
}

#[test]
fn a_box_read_before_new_commits_that_did_not_change_it_stays_read_and_starts_folded() {
    let shop = Shop::with_orders_step();
    let (orders, readme) = (StepId::from("orders"), file_path("readme.txt"));
    let screen = Screen::Step(orders.clone());
    let mut review = shop.open();
    review.toggle_section_read(&orders, &readme).unwrap();
    assert!(
        !review.is_box_folded(&screen, &readme),
        "a box marked now stays open under the reader"
    );
    drop(review);

    let second_head = shop.commit_second_head();
    shop.repin_onto(&second_head);
    let review = shop.open();

    assert!(review.is_section_read(&orders, &readme));
    assert!(review.is_box_folded(&screen, &readme));
    assert!(!review.is_box_folded(&screen, &file_path("app/Order.php")));
}

#[test]
fn a_box_read_before_new_commits_that_changed_it_is_unread_and_open() {
    let shop = Shop::with_orders_step();
    let (orders, order) = (StepId::from("orders"), file_path("app/Order.php"));
    shop.open().toggle_section_read(&orders, &order).unwrap();

    let second_head = shop.commit_second_head();
    shop.repin_onto(&second_head);
    let review = shop.open();

    assert!(!review.is_section_read(&orders, &order));
    assert!(!review.is_box_folded(&Screen::Step(orders), &order));
}

fn ticked(review: &Review) -> Vec<String> {
    review
        .sidebar()
        .iter()
        .filter(|entry| entry.is_ticked)
        .map(|entry| entry.id.to_string())
        .collect()
}

#[test]
fn a_step_with_a_changed_piece_loses_its_tick_and_a_step_with_same_pieces_keeps_it() {
    let shop = Shop::with_tour_at_first_head();
    shop.tick(&["total", "keep"]);
    let second_head = shop.commit_second_head();

    shop.repin_onto(&second_head);

    assert_eq!(ticked(&shop.open()), ["keep"]);
}

#[test]
fn a_step_whose_whole_file_pointer_gained_a_new_piece_loses_its_tick() {
    let shop = Shop::with_tour_at_first_head();
    shop.tick(&["config", "readme"]);
    let second_head = shop.commit_second_head();

    shop.repin_onto(&second_head);

    assert_eq!(ticked(&shop.open()), ["readme"]);
}

fn state_on_disk(shop: &Shop) -> serde_json::Value {
    let path = shop
        .repo
        .home()
        .join(".local/state/guided-review/state/acme/shop/7.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn re_pin_stores_what_became_of_each_piece_and_where_it_started() {
    let shop = Shop::with_tour_at_first_head();
    let second_head = shop.commit_second_head();

    shop.repin_onto(&second_head);

    let record = &state_on_disk(&shop)["last_repin"];
    assert_eq!(record["from_head"], shop.first_head.as_str());
    assert_eq!(record["from_base"], shop.base.as_str());
    assert_eq!(record["to_head"], second_head.as_str());
    assert_eq!(record["pieces"]["app/Order.php#Order::total"], "changed");
    assert_eq!(record["pieces"]["app/Order.php#Order::keep"], "same");
    assert_eq!(record["pieces"]["app/Pricing.php#Pricing"], "new");
    assert_eq!(
        record["gone_by_step"],
        json!({"tax": ["app/Order.php#Order::tax"]})
    );
}

fn page_of(review: &mut Review, step: &str) -> (usize, bool, bool, bool) {
    review.go_to(&step.into());
    let page = review.current_step().unwrap();
    (
        page.gone_pieces,
        page.is_gone,
        page.is_folded,
        page.text_may_be_old,
    )
}

#[test]
fn a_step_left_with_only_gone_pieces_is_gone_folded_and_greyed_in_the_sidebar() {
    let shop = Shop::with_tour_at_first_head();
    let second_head = shop.commit_second_head();
    shop.repin_onto(&second_head);

    let mut review = shop.open();

    let (gone_pieces, is_gone, is_folded, _) = page_of(&mut review, "tax");
    assert_eq!((gone_pieces, is_gone, is_folded), (1, true, true));
    let (gone_pieces, is_gone, is_folded, _) = page_of(&mut review, "total");
    assert_eq!((gone_pieces, is_gone, is_folded), (0, false, false));
    let gone: Vec<String> = review
        .sidebar()
        .iter()
        .filter(|entry| entry.is_gone)
        .map(|entry| entry.id.to_string())
        .collect();
    assert_eq!(gone, ["tax"]);
}

#[test]
fn a_new_piece_no_step_shows_lands_in_the_safety_net_marked_new() {
    let shop = Shop::with_tour_at_first_head();
    let second_head = shop.commit_second_head();
    shop.repin_onto(&second_head);

    let review = shop.open();

    let safety_net = review.safety_net().unwrap();
    let pricing = safety_net
        .pieces
        .iter()
        .find(|piece| piece.id.to_string() == "app/Pricing.php#Pricing::discount")
        .unwrap();
    assert_eq!(pricing.repin_status, Some(RepinStatus::New));
}

#[test]
fn shown_pieces_say_whether_they_changed_and_steps_with_changed_pieces_say_text_may_be_old() {
    let shop = Shop::with_tour_at_first_head();
    let second_head = shop.commit_second_head();
    shop.repin_onto(&second_head);

    let mut review = shop.open();

    assert!(page_of(&mut review, "total").3);
    assert!(!page_of(&mut review, "keep").3);
    review.go_to(&"total".into());
    let page = review.current_step().unwrap();
    assert_eq!(page.pieces[0].repin_status, Some(RepinStatus::Changed));
}

#[test]
fn without_a_re_pin_pieces_carry_no_status() {
    let shop = Shop::with_tour_at_first_head();

    let mut review = shop.open();

    review.go_to(&"total".into());
    let page = review.current_step().unwrap();
    assert_eq!(page.pieces[0].repin_status, None);
    assert!(!page.text_may_be_old);
}

fn lines_of(review: &Review, step: &str) -> Vec<String> {
    let mut review_lines = Vec::new();
    let page = review.current_step().unwrap();
    assert_eq!(page.step.id, StepId::from(step));
    for piece in &page.pieces {
        for line in piece.lines() {
            let sign = match line.location.side {
                Side::Base => "-",
                Side::Head => "+",
            };
            review_lines.push(format!("{sign}{}", line.text.trim()));
        }
    }
    review_lines
}

#[test]
fn a_step_read_before_shows_only_what_changed_since_its_tick_and_a_toggle_shows_the_full_diff() {
    let shop = Shop::with_tour_at_first_head();
    shop.tick(&["total"]);
    let second_head = shop.commit_second_head();
    shop.repin_onto(&second_head);
    let mut review = shop.open();
    let total: StepId = "total".into();

    review.go_to(&total);
    let since_read = review.current_step().unwrap().since_read.unwrap();
    assert_eq!(since_read.read_at, Sha::new(&shop.first_head));
    assert!(!since_read.showing_full_diff);
    assert_eq!(lines_of(&review, "total"), ["-return 2;", "+return 3;"]);
    let page = review.current_step().unwrap();
    let removed = page.pieces[0].lines().next().unwrap();
    let removed_on_github = on_github(&review, &removed.code_link);
    assert!(
        removed_on_github.contains(&format!("/blob/{}/app/Order.php#L7", shop.first_head)),
        "{removed_on_github}"
    );

    review.toggle_full_diff(&total);
    assert!(
        review
            .current_step()
            .unwrap()
            .since_read
            .unwrap()
            .showing_full_diff
    );
    assert_eq!(lines_of(&review, "total"), ["-return 1;", "+return 3;"]);
}

fn drag_over(review: &mut Review, text: &str) -> Result<Option<CommentPlace>, CommentRefusal> {
    let at = review
        .current_step()
        .unwrap()
        .pieces
        .iter()
        .flat_map(PieceDiff::lines)
        .find(|line| line.text.trim() == text)
        .unwrap()
        .location
        .clone();
    review.begin_selection(at.clone());
    review.extend_selection(at);
    review.open_comment_box(CommentGesture::DragEnded)
}

#[test]
fn since_the_read_a_head_line_takes_a_comment_and_an_older_head_line_says_why_not() {
    let shop = Shop::with_tour_at_first_head();
    shop.tick(&["total"]);
    let second_head = shop.commit_second_head();
    shop.repin_onto(&second_head);
    let mut review = shop.open();
    let total: StepId = "total".into();
    review.go_to(&total);
    let full_diff_line = {
        review.toggle_full_diff(&total);
        let line = review.current_step().unwrap().pieces[0]
            .lines()
            .find(|line| line.text.trim() == "return 3;")
            .unwrap()
            .location
            .clone();
        review.toggle_full_diff(&total);
        line
    };

    assert_eq!(
        drag_over(&mut review, "return 2;"),
        Err(CommentRefusal::OlderHeadLine)
    );
    assert_eq!(drafts(&review), []);
    let place = drag_over(&mut review, "return 3;").unwrap().unwrap();

    assert_eq!(
        place,
        CommentPlace::Lines {
            start: full_diff_line.clone(),
            end: full_diff_line
        }
    );
    assert_eq!(drafts(&review).len(), 1);
}

fn draft_on(review: &mut Review, step: &str, text: &str, body: &str) -> CommentPlace {
    review.go_to(&step.into());
    let place = drag_over(review, text).unwrap().unwrap();
    review
        .type_in(&TextBox::Draft(place.clone()), body)
        .unwrap();
    place
}

fn place_of(review: &mut Review, step: &str, text: &str) -> CommentPlace {
    review.go_to(&step.into());
    let at = review
        .current_step()
        .unwrap()
        .pieces
        .iter()
        .flat_map(PieceDiff::lines)
        .find(|line| line.text.trim() == text)
        .unwrap()
        .location
        .clone();
    CommentPlace::Lines {
        start: at.clone(),
        end: at,
    }
}

#[test]
fn a_draft_on_lines_new_commits_left_alone_follows_them_to_the_new_head_and_can_be_sent() {
    let shop = Shop::with_tour_at_first_head();
    draft_on(&mut shop.open(), "keep", "return 9;", "Why nine?");
    shop.repo.write(
        "app/Order.php",
        &order_php(2, 5, 9).replacen("class Order", "// Orders\nclass Order", 1),
    );
    let second_head = shop.repo.commit("second head");
    shop.repin_onto(&second_head);
    let mut review = shop.open();
    let moved_to = place_of(&mut review, "keep", "return 9;");

    let draft = drafts(&review).remove(0);
    assert_eq!(draft.place, moved_to);
    assert_eq!(draft.written_at, Some(Sha::new(&second_head)));
    let host = FakeHost::with_pull(&shop.base, &second_head, &SentLog::default());
    assert_eq!(
        review
            .send_comment(&moved_to, SendMode::AddToReview, &host)
            .unwrap(),
        Some(CommentResult::Sent)
    );
}

#[test]
fn a_draft_on_lines_new_commits_changed_keeps_its_old_head_to_be_placed_again() {
    let shop = Shop::with_tour_at_first_head();
    let place = draft_on(&mut shop.open(), "total", "return 2;", "Why two?");
    let second_head = shop.commit_second_head();

    shop.repin_onto(&second_head);

    let draft = drafts(&shop.open()).remove(0);
    assert_eq!(draft.place, place);
    assert_eq!(draft.written_at, Some(Sha::new(&shop.first_head)));
}

#[test]
fn the_full_diff_rows_all_take_a_comment() {
    let shop = Shop::with_tour_at_first_head();
    shop.tick(&["total"]);
    let second_head = shop.commit_second_head();
    shop.repin_onto(&second_head);
    let mut review = shop.open();
    let total: StepId = "total".into();
    review.go_to(&total);

    review.toggle_full_diff(&total);

    assert!(
        review.current_step().unwrap().pieces[0]
            .lines()
            .all(guided_review::viewer::DiffLine::takes_comment)
    );
}

#[test]
fn a_ticked_step_whose_pieces_stayed_the_same_shows_no_change_since_it_was_read() {
    let shop = Shop::with_tour_at_first_head();
    shop.tick(&["keep"]);
    let second_head = shop.commit_second_head();
    shop.repin_onto(&second_head);
    let mut review = shop.open();

    review.go_to(&"keep".into());

    assert!(review.current_step().unwrap().since_read.is_some());
    assert_eq!(lines_of(&review, "keep"), Vec::<String>::new());
}

#[test]
fn a_piece_untouched_since_the_read_says_so_in_its_open_box() {
    let shop = Shop::with_tour_at_first_head();
    shop.tick(&["keep"]);
    let second_head = shop.commit_second_head();
    shop.repin_onto(&second_head);
    let mut review = shop.open();
    review.go_to(&"keep".into());

    review.toggle_fold(&"keep".into());

    let rows = review.page().rows();
    let header = rows
        .iter()
        .position(|row| matches!(row, PageRow::PieceHeader(_)))
        .unwrap();
    assert!(matches!(
        rows.get(header + 1),
        Some(PageRow::NoChangeSinceRead)
    ));
}

#[test]
fn an_unread_step_shows_the_full_diff() {
    let shop = Shop::with_tour_at_first_head();
    let second_head = shop.commit_second_head();
    shop.repin_onto(&second_head);
    let mut review = shop.open();

    review.go_to(&"total".into());

    assert!(review.current_step().unwrap().since_read.is_none());
    assert_eq!(lines_of(&review, "total"), ["-return 1;", "+return 3;"]);
}

#[test]
fn ticking_a_step_again_at_the_new_head_ends_its_since_view_even_when_unticked_after() {
    let shop = Shop::with_tour_at_first_head();
    shop.tick(&["total"]);
    let second_head = shop.commit_second_head();
    shop.repin_onto(&second_head);
    let mut review = shop.open();
    let total: StepId = "total".into();

    review.tick(&total).unwrap();
    review.untick(&total).unwrap();

    review.go_to(&total);
    assert!(review.current_step().unwrap().since_read.is_none());
    drop(review);
    let mut reopened = shop.open();
    reopened.go_to(&total);
    assert!(reopened.current_step().unwrap().since_read.is_none());
}

#[test]
fn a_hunk_read_before_shows_only_the_changes_since_that_land_inside_it() {
    let shop = Shop::with_tour_at_first_head();
    shop.tick(&["config"]);
    let second_head = shop.commit_second_head();
    shop.repin_onto(&second_head);
    let mut review = shop.open();

    review.go_to(&"config".into());

    let page = review.current_step().unwrap();
    let per_piece: Vec<(String, usize)> = page
        .pieces
        .iter()
        .map(|piece| (piece.id.to_string(), piece.lines().count()))
        .collect();
    assert_eq!(
        per_piece,
        [
            ("config.yaml#hunk-1".to_owned(), 2),
            ("config.yaml#hunk-2".to_owned(), 0)
        ]
    );
    assert_eq!(
        lines_of(&review, "config"),
        ["-key3: same", "+key3: added above"]
    );
}

#[test]
fn after_a_re_pin_github_viewed_state_is_the_new_baseline_and_still_ticked_files_are_viewed_again()
{
    let shop = Shop::with_tour_at_first_head();
    let sent = SentLog::default();
    let host_before = FakeHost::with_pull("main-tip", &shop.first_head, &sent)
        .viewing("old.txt", ViewedState::Viewed);
    let mut review = shop.open();
    review.sync(&host_before).unwrap();
    review.tick(&"readme".into()).unwrap();
    review.tick(&"config".into()).unwrap();
    review.untick(&"old".into()).unwrap();
    drop(review);
    let second_head = shop.commit_second_head();
    shop.repin_onto(&second_head);
    let host = FakeHost::with_pull("main-tip", &second_head, &sent)
        .viewing("readme.txt", ViewedState::Dismissed)
        .viewing("config.yaml", ViewedState::Dismissed)
        .viewing("old.txt", ViewedState::Viewed)
        .viewing("app/Order.php", ViewedState::Viewed)
        .viewing("app/Pricing.php", ViewedState::Unviewed);
    let mut review = shop.open();

    review.sync(&host).unwrap();

    assert_eq!(ticked(&review), ["readme"]);
    assert_eq!(host.viewed_state("readme.txt"), ViewedState::Viewed);
    assert_eq!(host.viewed_state("old.txt"), ViewedState::Unviewed);
    assert_eq!(host.viewed_state("config.yaml"), ViewedState::Dismissed);
    assert!(!review.not_synced());

    host.set_viewed("readme.txt", ViewedState::Unviewed);
    review.sync(&host).unwrap();
    assert_eq!(ticked(&review), Vec::<String>::new());
}

#[test]
fn a_step_read_between_two_re_pins_labels_only_what_changed_since_the_read() {
    let shop = Shop::with_tour_at_first_head();
    let second_head = shop.commit_second_head();
    shop.repin_onto(&second_head);
    shop.tick(&["total", "keep"]);
    shop.repo.write("app/Order.php", &order_php(3, 1, 10));
    let third_head = shop.repo.commit("third head");
    shop.repin_onto(&third_head);
    let mut review = shop.open();

    review.go_to(&"total".into());
    assert_eq!(review.current_step().unwrap().pieces[0].repin_status, None);
    review.go_to(&"keep".into());
    assert_eq!(
        review.current_step().unwrap().pieces[0].repin_status,
        Some(RepinStatus::Changed)
    );
}

#[test]
fn two_re_pins_without_a_refresh_read_as_one_from_the_first_head() {
    let shop = Shop::with_tour_at_first_head();
    let second_head = shop.commit_second_head();
    shop.repin_onto(&second_head);
    shop.repo.write("app/Order.php", &order_php(3, 1, 10));
    let third_head = shop.repo.commit("third head");

    shop.repin_onto(&third_head);

    let record = &state_on_disk(&shop)["last_repin"];
    assert_eq!(record["from_head"], shop.first_head.as_str());
    assert_eq!(record["to_head"], third_head.as_str());
    assert_eq!(record["pieces"]["app/Order.php#Order::total"], "changed");
    assert_eq!(record["pieces"]["app/Order.php#Order::keep"], "changed");
    assert_eq!(record["pieces"]["app/Pricing.php#Pricing::discount"], "new");
    assert_eq!(
        record["gone_by_step"],
        json!({"tax": ["app/Order.php#Order::tax"]})
    );
}

#[test]
fn the_change_since_read_is_built_from_hunks_with_context_around_its_changes() {
    let shop = Shop::with_tour_at_first_head();
    shop.tick(&["total"]);
    let second_head = shop.commit_second_head();
    shop.repin_onto(&second_head);
    let mut review = shop.open();
    let files_at_head = review.files_at_head_request().read(&shop.source());
    review.set_files_at_head(files_at_head);
    review.go_to(&"total".into());

    let page = review.current_step().unwrap();

    let piece = &page.pieces[0];
    assert_eq!(piece.hunks.len(), 1);
    let changed: Vec<_> = piece.lines().filter(|line| line.is_change()).collect();
    assert_eq!(changed.len(), 2);
    assert!(piece.lines().any(|line| !line.is_change()));
    assert!(
        piece
            .lines()
            .all(|line| line.location.path == "app/Order.php")
    );
    assert!(
        changed
            .iter()
            .map(|line| on_github(&review, &line.code_link))
            .all(|url| url.contains(&shop.first_head) || url.contains(&second_head))
    );
}

#[test]
fn repin_re_pins_to_the_pr_head_and_opens_the_review_on_the_new_tour() {
    let shop = Shop::with_tour_at_first_head();
    shop.tick(&["total", "keep"]);
    let second_head = shop.commit_second_head();
    let host = FakeHost::with_pull(&shop.base, &second_head, &SentLog::default());
    let clone = shop.repo.path().to_path_buf();
    let repinner = TourRepinner {
        host: crate::support::fake_ports::every_capability(),
        folders: shop.repo.folders(),
        subject: shop.pr().into(),
        pick_code_source: Arc::new(move |_| {
            Ok(Box::new(
                LocalGit::find(&crate::support::shop_on_github(), &clone)?.unwrap(),
            ))
        }),
    };

    let repinned = repinner.run(&host).unwrap();

    assert_eq!(repinned.review.head(), &Sha::new(&second_head));
    assert_eq!(
        GuidedTour::load(&shop.tour_path()).unwrap().pin.head,
        Sha::new(&second_head)
    );
    assert_eq!(ticked(&repinned.review), ["keep"]);
}

#[test]
fn ticks_on_the_open_review_are_refused_while_a_re_pin_runs_so_they_cannot_overwrite_its_record() {
    let shop = Shop::with_tour_at_first_head();
    shop.tick(&["total", "keep"]);
    let second_head = shop.commit_second_head();
    let mut review = shop.open();

    review.start_job(ReplacingJob::Repin).unwrap();
    shop.repin_onto(&second_head);
    let refused = [review.tick(&"total".into()), review.untick(&"keep".into())];

    assert!(refused.iter().all(Result::is_err));
    assert_eq!(ticked(&review), ["total", "keep"]);
    assert_eq!(ticked(&shop.open()), ["keep"]);
    assert_eq!(
        state_on_disk(&shop)["read_before"],
        json!({"total": {"head": shop.first_head}})
    );
}

#[test]
fn text_typed_while_a_re_pin_runs_is_named_as_not_kept_until_the_re_pin_ends() {
    let shop = Shop::with_tour_at_first_head();
    let mut review = shop.open();
    review
        .open_box(&TextBox::Reply(ThreadId::new("T1")))
        .unwrap();

    review.start_job(ReplacingJob::Repin).unwrap();
    assert!(
        review
            .type_in(&TextBox::Reply(ThreadId::new("T1")), "because")
            .is_err()
    );

    assert_eq!(review.problems(), [Problem::ChangeNotKeptWhileRepinning]);
    review.land_job(JobOutcome::Repin(Err(anyhow::anyhow!("offline"))));
    assert_eq!(review.problems(), []);
}

#[test]
fn ticks_count_again_once_a_re_pin_failed() {
    let shop = Shop::with_tour_at_first_head();
    let mut review = shop.open();

    review.start_job(ReplacingJob::Repin).unwrap();
    review.land_job(JobOutcome::Repin(Err(anyhow::anyhow!("offline"))));
    review.tick(&"total".into()).unwrap();

    assert_eq!(ticked(&shop.open()), ["total"]);
}

#[test]
fn colours_and_context_lines_read_before_a_re_pin_do_not_reach_the_re_pinned_review() {
    let shop = Shop::with_tour_at_first_head();
    let before = shop.open();
    let highlights = before.highlight_request().compute(&shop.source());
    let files_at_head = before.files_at_head_request().read(&shop.source());
    drop(before);
    let second_head = shop.commit_second_head();
    shop.repin_onto(&second_head);
    let mut review = shop.open();

    review.display_options_mut().set_highlights(highlights);
    review.set_files_at_head(files_at_head);

    review.go_to(&"keep".into());
    let page = review.current_step().unwrap();
    let lines: Vec<_> = page.pieces.iter().flat_map(PieceDiff::lines).collect();
    assert!(!lines.is_empty());
    assert!(lines.iter().all(|line| line.is_change()));
    assert!(lines.iter().all(|line| line.spans.is_empty()));
}

#[test]
fn a_sync_answer_for_the_head_before_a_re_pin_leaves_the_re_pinned_review_s_ticks_alone() {
    let shop = Shop::with_tour_at_first_head();
    let sent = SentLog::default();
    let host = FakeHost::with_pull("main-tip", &shop.first_head, &sent)
        .viewing("app/Order.php", ViewedState::Viewed);
    let mut before = shop.open();
    before.sync(&host).unwrap();
    host.set_viewed("app/Order.php", ViewedState::Unviewed);
    let stale = before.sync_request().unwrap().run(&host);
    drop(before);
    let second_head = shop.commit_second_head();
    shop.repin_onto(&second_head);
    let mut review = shop.open();
    let ticked_after_re_pin = ticked(&review);
    assert!(ticked_after_re_pin.contains(&"keep".to_owned()));

    review.apply_sync(stale).unwrap();

    assert_eq!(ticked(&review), ticked_after_re_pin);
}
