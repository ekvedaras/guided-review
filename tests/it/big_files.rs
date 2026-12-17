//! Files of thousands of lines: opening one froze the app.

use crate::support::fake_ports::every_capability;
use crate::support::{FixtureRepo, file_path, shop_on_github};
use guided_review::local_git::LocalGit;
use guided_review::pull_request::Sha;
use guided_review::tour::{BasicTour, TourPin};
use guided_review::viewer::{Review, ReviewStateFile};
use std::fmt::Write as _;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

const PR: &str = "https://github.com/acme/shop/pull/7";
const FUNCTIONS: usize = 2_000;
/// Opening this file takes a second in a debug build. When each line looked through every symbol of
/// its file, it took minutes.
const PATIENCE: Duration = Duration::from_secs(30);

fn functions(count: usize, tax: usize) -> String {
    (0..count).fold(String::new(), |mut text, n| {
        writeln!(
            text,
            "export function total{n}(): number {{\n  const price = {n};\n  return price + {tax};\n}}"
        )
        .unwrap();
        text
    })
}

/// A review of one PR that changes `path` from `old` to `new`, on that file's screen.
fn review_of(path: &str, old: &str, new: &str) -> Review {
    let repo = FixtureRepo::cloned_from("acme/shop");
    repo.write(path, old);
    let base = repo.commit("base");
    repo.write(path, new);
    let head = repo.commit("head");
    let tour = BasicTour::new(
        TourPin {
            version: 1,
            pr: PR.to_owned(),
            local: None,
            repo: None,
            host: None,
            base: Sha::new(&base),
            head: Sha::new(&head),
            previous_head: None,
        },
        "Orders cost more".to_owned(),
    );
    let source = LocalGit::find(&shop_on_github(), repo.path())
        .unwrap()
        .unwrap();
    let state = ReviewStateFile::for_subject(&repo.folders(), &PR.parse().unwrap());
    let mut review = Review::open_basic(tour, &source, state, every_capability()).unwrap();
    review.go_forward();
    review
}

#[test]
fn a_file_of_thousands_of_changed_functions_opens_with_a_change_for_each() {
    let (opened, changes) = mpsc::channel();
    thread::spawn(move || {
        let review = review_of(
            "totals.ts",
            &functions(FUNCTIONS, 1),
            &functions(FUNCTIONS, 2),
        );
        opened.send(review.page().changes().len()).ok();
    });

    assert_eq!(changes.recv_timeout(PATIENCE), Ok(FUNCTIONS));
}

#[test]
fn a_files_widest_lines_are_the_one_of_most_characters_and_the_one_of_most_bytes() {
    let review = review_of(
        "menu.txt",
        "soup\n",
        "soup\nfish of the day\n寿司寿司寿司\nbread\n",
    );

    assert_eq!(
        review.page().widest_codes_of(&file_path("menu.txt")),
        ["fish of the day", "寿司寿司寿司"]
    );
}
