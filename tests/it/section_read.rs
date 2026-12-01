//! Marking one file box of a step read, and opening or folding one box, from the keyboard.

use crate::support::{FixtureRepo, file_path};
use guided_review::local_git::LocalGit;
use guided_review::tour::GuidedTour;
use guided_review::viewer::{
    Command, Effect, FileToggle, FilesListRowKind, Intent, Review, ReviewStateFile, Screen,
    WindowMoment,
};
use serde_json::json;

const PR: &str = "https://github.com/acme/shop/pull/7";

struct Pull {
    repo: FixtureRepo,
    tour: serde_json::Value,
}

impl Pull {
    /// A step "read" with a piece in each of two files, then a step with a piece of the first only.
    fn new() -> Self {
        let repo = FixtureRepo::cloned_from("acme/shop");
        repo.write("a.txt", "one\n");
        repo.write("b.txt", "one\n");
        let base = repo.commit("base");
        repo.write("a.txt", "two\n");
        repo.write("b.txt", "two\n");
        let head = repo.commit("head");
        let tour = json!({
            "pr": PR, "base": base, "head": head, "title": "Two files", "summary": [],
            "steps": [
                {"id": "read", "title": "Read", "why": "because",
                 "pieces": [{"file": "a.txt"}, {"file": "b.txt"}], "children": []},
                {"id": "other", "title": "Other", "why": "because",
                 "pieces": [{"file": "a.txt"}], "children": []},
            ],
        });
        Self { repo, tour }
    }

    fn open(&self) -> Review {
        let tour: GuidedTour = serde_json::from_value(self.tour.clone()).unwrap();
        let source = LocalGit::find(&crate::support::shop_on_github(), self.repo.path())
            .unwrap()
            .unwrap();
        let state_file = ReviewStateFile::for_subject(&self.repo.folders(), &PR.parse().unwrap());
        let mut review = Review::open(
            tour,
            &source,
            state_file,
            crate::support::fake_ports::every_capability(),
        )
        .unwrap();
        review.go_to(&"read".into());
        review
    }
}

fn focus_file(review: &mut Review, path: &str) {
    let path = file_path(path);
    for _ in 0..=review.page().changes().len() {
        if review
            .page()
            .focused_change()
            .is_some_and(|change| *change.path() == path)
        {
            return;
        }
        review.focus_next_change();
    }
    panic!("no change of {path} on the screen");
}

fn read() -> Screen {
    Screen::Step("read".into())
}

#[test]
fn shift_o_folds_the_focused_changes_box_alone_and_opens_it_again() {
    let mut review = Pull::new().open();
    focus_file(&mut review, "a.txt");

    assert!(review.toggle_focused_box_fold());
    assert!(review.is_box_folded(&read(), &file_path("a.txt")));
    assert!(!review.is_box_folded(&read(), &file_path("b.txt")));

    assert!(review.toggle_focused_box_fold());
    assert!(!review.is_box_folded(&read(), &file_path("a.txt")));
}

#[test]
fn a_box_folded_from_the_keys_keeps_the_focus_when_the_window_reports_what_it_shows() {
    let mut review = Pull::new().open();
    focus_file(&mut review, "a.txt");
    review.toggle_focused_box_fold();

    let every_row = 0..review.page().len();
    review.follow_scroll(every_row);

    let focused = review
        .page()
        .focused_change()
        .map(|change| change.path().clone());
    assert_eq!(focused, Some(file_path("a.txt")));
    assert!(review.toggle_focused_box_fold());
    assert!(!review.is_box_folded(&read(), &file_path("a.txt")));
    assert!(!review.is_box_folded(&read(), &file_path("b.txt")));
}

#[test]
fn x_marks_the_focused_changes_box_read_and_nothing_else() {
    let mut review = Pull::new().open();
    focus_file(&mut review, "b.txt");

    assert!(review.toggle_focused_box_read().unwrap());

    let step = "read".into();
    assert!(review.is_section_read(&step, &file_path("b.txt")));
    assert!(!review.is_section_read(&step, &file_path("a.txt")));
    assert!(
        !review.is_ticked(&step),
        "one box of two leaves the step unread"
    );

    focus_file(&mut review, "b.txt");
    assert!(review.toggle_focused_box_read().unwrap());
    assert!(!review.is_section_read(&step, &file_path("b.txt")));
}

#[test]
fn a_box_mark_is_saved_with_the_review() {
    let pull = Pull::new();
    let mut review = pull.open();
    focus_file(&mut review, "b.txt");
    review.toggle_focused_box_read().unwrap();
    drop(review);

    let again = pull.open();
    assert!(again.is_section_read(&"read".into(), &file_path("b.txt")));
}

#[test]
fn a_step_whose_boxes_are_all_marked_counts_as_read() {
    let mut review = Pull::new().open();
    let step = "read".into();
    focus_file(&mut review, "a.txt");
    review.toggle_focused_box_read().unwrap();
    assert!(!review.is_ticked(&step));
    focus_file(&mut review, "b.txt");
    review.toggle_focused_box_read().unwrap();
    assert!(review.is_ticked(&step));
}

#[test]
fn unmarking_a_box_of_a_read_step_makes_the_step_unread_and_keeps_the_other_marks() {
    let mut review = Pull::new().open();
    let step = "read".into();
    for path in ["a.txt", "b.txt"] {
        focus_file(&mut review, path);
        review.toggle_focused_box_read().unwrap();
    }
    assert!(review.is_ticked(&step));

    // The read step is folded, so no change is in focus: the box at the top of the view is acted on.
    assert!(review.page().focused_change().is_none());
    review.toggle_focused_box_read().unwrap();

    assert!(!review.is_ticked(&step));
    assert!(!review.is_section_read(&step, &file_path("a.txt")));
    assert!(review.is_section_read(&step, &file_path("b.txt")));
}

#[test]
fn a_file_is_read_in_the_files_list_when_every_screen_showing_it_is_read_or_has_its_box_marked() {
    let mut review = Pull::new().open();
    let is_read = |review: &Review, path: &str| {
        review
            .files_list()
            .rows()
            .into_iter()
            .find_map(|row| match row.kind {
                FilesListRowKind::File {
                    path: shown,
                    is_read,
                    ..
                } if shown == file_path(path) => Some(is_read),
                _ => None,
            })
            .unwrap()
    };

    focus_file(&mut review, "b.txt");
    review.toggle_focused_box_read().unwrap();
    focus_file(&mut review, "a.txt");
    review.toggle_focused_box_read().unwrap();

    assert!(is_read(&review, "b.txt"), "b.txt is shown by the one step");
    assert!(
        !is_read(&review, "a.txt"),
        "a.txt is also on the other step, which is unread"
    );
}

#[test]
fn box_keys_do_nothing_with_no_focused_change() {
    let mut review = Pull::new().open();
    review.go_to_summary();
    assert!(review.page().focused_change().is_none());
    assert!(!review.toggle_focused_box_fold());
    assert!(!review.toggle_focused_box_read().unwrap());
}

#[test]
fn the_keys_are_x_and_shift_o_page_keys_under_their_own_config_names() {
    let written = |command: Command| -> Vec<String> {
        command
            .default_chords()
            .iter()
            .map(|chord| chord.written())
            .collect()
    };
    assert_eq!(written(Command::ToggleBoxRead), ["x"]);
    assert_eq!(written(Command::ToggleBoxFold), ["shift-o"]);
    assert_eq!(Command::ToggleBoxRead.config_name(), "toggle_box_read");
    assert_eq!(Command::ToggleBoxFold.config_name(), "toggle_box_fold");
}

#[test]
fn the_intents_ask_for_the_focused_changes_box() {
    let review = Pull::new().open();
    assert_eq!(
        review.decide(Intent::ToggleBoxFold, WindowMoment::default()),
        Effect::ToggleFocusedFile(FileToggle::BoxFold)
    );
    assert_eq!(
        review.decide(Intent::ToggleBoxRead, WindowMoment::default()),
        Effect::ToggleFocusedFile(FileToggle::BoxRead)
    );
}
