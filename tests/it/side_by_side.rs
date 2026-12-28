//! The side-by-side diff: base on the left, head on the right, removed lines paired with the added
//! lines that replace them.

use crate::support::{FixtureRepo, file_path, folders_in, line};
use guided_review::build::Build;
use guided_review::config::Config;
use guided_review::local_git::LocalGit;
use guided_review::open_review::open_review;
use guided_review::review_subject::ReviewSubject;
use guided_review::tour::GuidedTour;
use guided_review::tour::Tour;
use guided_review::viewer::{
    DiffLayout, Effect, Intent, LineKind, LineLocation, Page, PageRow, PaletteAction, Review,
    ReviewStateFile, SavedChanges, Setting, Settings, ShownLine, Side, WindowMoment,
};
use serde_json::json;
use std::fmt::Write;

const PR: &str = "https://github.com/acme/shop/pull/7";

fn numbered(change: impl Fn(usize) -> Option<&'static str>) -> String {
    (1..=24).fold(String::new(), |mut text, number| {
        if let Some(changed) = change(number) {
            writeln!(text, "{changed}").ok();
        } else {
            writeln!(text, "notes {number}").ok();
        }
        text
    })
}

/// Line 5 is replaced by "five" and a line "extra" is added after line 15, too far apart to share a hunk.
fn open_on_the_code() -> Review {
    let head_text = numbered(|number| (number == 5).then_some("five"))
        .replace("notes 15\n", "notes 15\nextra\n");
    open_changing(&numbered(|_| None), &head_text)
}

fn open_changing(base_text: &str, head_text: &str) -> Review {
    let repo = FixtureRepo::cloned_from("acme/shop");
    repo.write("notes.txt", base_text);
    let base = repo.commit("base");
    repo.write("notes.txt", head_text);
    let head = repo.commit("head");
    let tour: GuidedTour = serde_json::from_value(json!({
        "pr": PR, "base": base, "head": head, "title": "Notes", "summary": [],
        "steps": [{
            "id": "notes", "title": "Notes", "why": "because", "children": [],
            "pieces": [{"file": "notes.txt"}],
        }],
    }))
    .unwrap();
    let source = LocalGit::find(&crate::support::shop_on_github(), repo.path())
        .unwrap()
        .unwrap();
    let state_file = ReviewStateFile::for_subject(&repo.folders(), &PR.parse().unwrap());
    let mut review = Review::open(
        tour,
        &source,
        state_file,
        crate::support::fake_ports::every_capability(),
    )
    .unwrap();
    let files_at_head = review.files_at_head_request().read(&source);
    review.set_files_at_head(files_at_head);
    review.go_forward();
    review
}

fn act(review: &mut Review, intent: Intent) {
    match review.decide(intent, WindowMoment::default()) {
        Effect::Change(change) => review.apply(change).unwrap(),
        other => panic!("{intent:?} changed nothing: {other:?}"),
    }
}

fn side(shown: Option<&ShownLine>) -> String {
    shown.map_or_default(|shown| {
        let sign = match shown.kind {
            LineKind::Removed => '-',
            LineKind::Added => '+',
            LineKind::Context { .. } => ' ',
        };
        format!("{sign}{}", shown.location.line)
    })
}

/// One word per code row: `-5` for a removed line 5, `-5|+5` for a pair in the side-by-side view.
fn code_rows(page: &Page) -> Vec<String> {
    page.rows()
        .iter()
        .filter_map(|row| match row {
            PageRow::Line(shown) => Some(side(Some(shown))),
            PageRow::LinePair(pair) => Some(format!(
                "{}|{}",
                side(pair.left.as_deref()),
                side(pair.right.as_deref())
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn side_by_side_pairs_a_removed_line_with_the_added_line_that_replaces_it() {
    let mut review = open_on_the_code();
    assert!(code_rows(review.page()).contains(&"-5".to_owned()));

    review.display_options_mut().toggle_diff_layout();

    let rows = code_rows(review.page());
    assert!(rows.contains(&" 4| 4".to_owned()), "{rows:?}");
    assert!(rows.contains(&"-5|+5".to_owned()), "{rows:?}");
    assert!(!rows.contains(&"-5".to_owned()), "{rows:?}");
}

#[test]
fn side_by_side_leaves_the_left_empty_beside_an_added_line() {
    let mut review = open_on_the_code();

    review.display_options_mut().toggle_diff_layout();

    let rows = code_rows(review.page());
    assert!(rows.contains(&"|+16".to_owned()), "{rows:?}");
}

#[test]
fn both_sides_of_a_pair_lead_to_the_pairs_row() {
    let mut review = open_on_the_code();
    review.display_options_mut().toggle_diff_layout();
    let page = review.page();
    let at = |side, number| LineLocation {
        path: file_path("notes.txt"),
        side,
        line: line(number),
    };

    let removed = page.row_of_line(&at(Side::Base, 5));
    let added = page.row_of_line(&at(Side::Head, 5));

    assert!(removed.is_some());
    assert_eq!(removed, added);
    assert!(matches!(
        page.row(removed.unwrap()),
        Some(PageRow::LinePair(_))
    ));
}

#[test]
fn a_drag_on_either_half_of_a_pair_copies_that_halfs_line() {
    let mut review = open_on_the_code();
    review.display_options_mut().toggle_diff_layout();
    let page = review.page();
    let at = |side, number| LineLocation {
        path: file_path("notes.txt"),
        side,
        line: line(number),
    };
    let row = page.row_of_line(&at(Side::Base, 5)).unwrap();

    assert_eq!(side(page.line_on(row, Some(Side::Base))), "-5");
    assert_eq!(side(page.line_on(row, Some(Side::Head))), "+5");
    assert_eq!(side(page.line_on(row, None)), "+5");
}

#[test]
fn the_config_names_the_layout_reviews_open_with_and_a_typo_is_unified() {
    assert_eq!(
        Config::from_text("diff_layout = \"side_by_side\"")
            .unwrap()
            .diff_layout(),
        DiffLayout::SideBySide
    );
    assert_eq!(
        Config::from_text("diff_layout = \"diagonal\"")
            .unwrap()
            .diff_layout(),
        DiffLayout::Unified
    );

    let repo = FixtureRepo::cloned_from("acme/shop");
    repo.write("notes.txt", "one\n");
    let base = repo.commit("base");
    repo.write("notes.txt", "two\n");
    let head = repo.commit("head");
    let subject: ReviewSubject = PR.parse().unwrap();
    let tour = json!({
        "pr": PR, "base": base, "head": head, "title": "Notes", "summary": [],
        "steps": [{"id": "notes", "title": "Notes", "why": "w", "pieces": [{"file": "notes.txt"}]}],
    });
    let path = Tour::path_for(&repo.folders(), &subject);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, tour.to_string()).unwrap();
    let config = repo.home().join(".config/guided-review/config.toml");
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    std::fs::write(config, "diff_layout = \"side_by_side\"\n").unwrap();

    let opened = open_review(&subject, repo.path(), &repo.folders()).unwrap();

    assert_eq!(
        opened.review.display_options().diff_layout(),
        DiffLayout::SideBySide
    );
}

#[test]
fn a_saved_layout_switches_a_review_that_is_already_open() {
    let mut review = open_on_the_code();
    assert_eq!(review.display_options().diff_layout(), DiffLayout::Unified);

    review.use_saved_settings(
        &Config::from_text("diff_layout = \"side_by_side\"").unwrap(),
        &SavedChanges::new([Setting::DiffLayout]),
    );

    assert_eq!(
        review.display_options().diff_layout(),
        DiffLayout::SideBySide
    );
    assert!(code_rows(review.page()).contains(&"-5|+5".to_owned()));
}

#[test]
fn a_saved_more_lines_count_reaches_the_review_that_is_open() {
    let mut review = open_on_the_code();
    assert_eq!(review.display_options().more_lines().get(), 20);

    review.use_saved_settings(
        &Config::from_text("more_lines = 35").unwrap(),
        &SavedChanges::new([Setting::MoreLines]),
    );

    assert_eq!(review.display_options().more_lines().get(), 35);
}

#[test]
fn a_save_that_left_more_lines_alone_keeps_the_count_the_review_has() {
    let mut review = open_on_the_code();
    review
        .display_options_mut()
        .use_more_lines(guided_review::more_lines::MoreLines::new(7).unwrap());

    review.use_saved_settings(
        &Config::from_text("more_lines = 35").unwrap(),
        &SavedChanges::new([Setting::CodeTheme]),
    );

    assert_eq!(review.display_options().more_lines().get(), 7);
}

#[test]
fn settings_save_the_layout_and_drop_the_key_for_unified() {
    let home = tempfile::TempDir::new().unwrap();
    let path = home.path().join(".config/guided-review/config.toml");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "more_lines = 30\n").unwrap();
    let mut settings = Settings::load(&folders_in(home.path())).unwrap();
    assert_eq!(settings.diff_layout(), DiffLayout::Unified);

    settings.set_diff_layout(DiffLayout::SideBySide);
    settings.save().unwrap();
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "more_lines = 30\ndiff_layout = \"side_by_side\"\n"
    );

    settings.set_diff_layout(DiffLayout::Unified);
    settings.save().unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "more_lines = 30\n");
}

#[test]
fn the_palette_and_the_key_switch_between_unified_and_side_by_side() {
    let mut review = open_on_the_code();
    assert_eq!(review.display_options().diff_layout(), DiffLayout::Unified);
    assert!(
        review
            .palette_actions(Build::Local)
            .contains(&PaletteAction::SideBySide)
    );

    act(&mut review, PaletteAction::SideBySide.into());

    assert_eq!(
        review.display_options().diff_layout(),
        DiffLayout::SideBySide
    );
    assert!(
        review
            .palette_actions(Build::Local)
            .contains(&PaletteAction::UnifiedDiff)
    );

    act(&mut review, Intent::ToggleDiffLayout);

    assert_eq!(review.display_options().diff_layout(), DiffLayout::Unified);
}

#[test]
fn in_one_column_a_line_that_only_gains_words_is_one_row_with_both_numbers() {
    let mut review = open_changing(
        "top\nThe cart holds items.\nend\n",
        "new top\ntop\nThe cart holds items. They ship today.\nend\n",
    );

    let page = review.page();
    assert_eq!(code_rows(page), ["+1", " 2", "+3", " 4"]);
    let at = |side, number| LineLocation {
        path: file_path("notes.txt"),
        side,
        line: line(number),
    };
    let row = page.row_of_line(&at(Side::Head, 3)).unwrap();
    assert_eq!(page.row_of_line(&at(Side::Base, 2)), Some(row));
    let shown = page.line(row).unwrap();
    assert_eq!(&*shown.gutter, "    2     3 + ");
    let marked: Vec<_> = shown
        .changed_words
        .iter()
        .filter_map(|words| shown.code.get(words.clone()))
        .collect();
    assert_eq!(marked, ["They ship today."]);

    review.display_options_mut().toggle_diff_layout();
    assert!(code_rows(review.page()).contains(&"-2|+3".to_owned()));
}

#[test]
fn in_one_column_a_line_that_loses_or_swaps_words_or_is_indented_keeps_both_rows() {
    for (old, new) in [
        ("The cart holds two items.", "The cart holds items."),
        ("The cart holds two items.", "The cart holds ten items."),
        ("the cart holds items", "    the cart holds items today"),
    ] {
        let review = open_changing(&format!("top\n{old}\nend\n"), &format!("top\n{new}\nend\n"));

        assert_eq!(
            code_rows(review.page()),
            [" 1", "-2", "+2", " 3"],
            "{new:?}"
        );
    }
}

#[test]
fn the_rows_around_a_line_that_only_gains_words_stay_in_file_order() {
    let review = open_changing(
        "alpha beta\nThe cart holds items.\ngamma delta\n",
        "one two\nThe cart holds items today.\nthree four\n",
    );

    assert_eq!(code_rows(review.page()), ["-1", "+1", "+2", "-3", "+3"]);
}

#[test]
fn in_one_column_an_addition_longer_than_the_line_it_joins_is_still_one_row() {
    let long =
        "Then it is packed, weighed, labelled, handed to the courier and tracked to the door.";
    for (old, new) in [
        ("The cart ships.", format!("The cart ships. {long}")),
        ("The cart ships.", format!("{long} The cart ships.")),
        ("The cart ships.", format!("The cart, {long} ships.")),
    ] {
        let review = open_changing(&format!("top\n{old}\nend\n"), &format!("top\n{new}\nend\n"));

        assert_eq!(code_rows(review.page()), [" 1", "+2", " 3"], "{new:?}");
    }
}

#[test]
fn in_one_column_a_lone_bracket_is_not_the_same_line_as_a_long_one_that_holds_it() {
    let review = open_changing("top\n}\nend\n", "top\n} else if cart.is_empty() {\nend\n");

    assert_eq!(code_rows(review.page()), [" 1", "-2", "+2", " 3"]);
}
