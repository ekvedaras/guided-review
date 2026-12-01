use std::time::Instant;

use crate::support::FixtureRepo;
use crate::support::fake_ports::{FakeHost, HostCall, SentLog};
use crate::support::work::drive_without_agents;
use guided_review::local_git::LocalGit;
use guided_review::pull_request::PullRequestUrl;
use guided_review::review_subject::ReviewSubject;
use guided_review::tour::{GuidedTour, Tour};
use guided_review::viewer::{
    DiskStamp, KeptReviews, Reaction, ReactionChange, Review, ReviewStateFile,
};
use serde_json::json;

const SHOP: &str = "https://github.com/acme/shop/pull/7";
const CART: &str = "https://github.com/acme/shop/pull/8";

fn subject(url: &str) -> ReviewSubject {
    url.parse().unwrap()
}

fn subjects() -> Vec<ReviewSubject> {
    (1..=5)
        .map(|number| subject(&format!("https://github.com/acme/shop/pull/{number}")))
        .collect()
}

#[test]
fn a_kept_review_is_handed_back_once_when_nothing_it_was_built_from_changed() {
    let repo = FixtureRepo::cloned_from("acme/shop");
    let folders = repo.folders();
    let shop = subject(SHOP);
    ReviewStateFile::for_subject(&folders, &shop)
        .remember_folder(repo.path())
        .unwrap();
    let mut kept = KeptReviews::default();

    kept.keep(shop.clone(), DiskStamp::of_review(&folders, &shop), "shop");

    let now = DiskStamp::of_review(&folders, &shop);
    assert_eq!(kept.take(&shop, &now), Some("shop"));
    assert_eq!(kept.take(&shop, &now), None);
}

#[test]
fn a_kept_review_whose_state_file_another_writer_changed_is_let_go() {
    let repo = FixtureRepo::cloned_from("acme/shop");
    let folders = repo.folders();
    let shop = subject(SHOP);
    let state = ReviewStateFile::for_subject(&folders, &shop);
    state.remember_folder(repo.path()).unwrap();
    let mut kept = KeptReviews::default();
    kept.keep(shop.clone(), DiskStamp::of_review(&folders, &shop), "shop");

    state
        .remember_folder(&repo.path().join("a-longer-folder-name"))
        .unwrap();

    assert_eq!(
        kept.take(&shop, &DiskStamp::of_review(&folders, &shop)),
        None
    );
    assert!(!kept.holds(&shop));
}

#[test]
fn a_kept_basic_review_is_let_go_when_its_guided_tour_is_written() {
    let repo = FixtureRepo::cloned_from("acme/shop");
    let folders = repo.folders();
    let shop = subject(SHOP);
    let basic = Tour::basic_path_for(&folders, &shop);
    std::fs::create_dir_all(basic.parent().unwrap()).unwrap();
    std::fs::write(&basic, "{}").unwrap();
    let mut kept = KeptReviews::default();
    kept.keep(shop.clone(), DiskStamp::of_review(&folders, &shop), "shop");

    std::fs::write(Tour::path_for(&folders, &shop), "{}").unwrap();

    assert_eq!(
        kept.take(&shop, &DiskStamp::of_review(&folders, &shop)),
        None
    );
}

#[test]
fn keeping_a_fifth_review_lets_the_one_left_longest_ago_go() {
    let repo = FixtureRepo::cloned_from("acme/shop");
    let folders = repo.folders();
    let mut kept = KeptReviews::default();

    for pr in subjects() {
        kept.keep(
            pr.clone(),
            DiskStamp::of_review(&folders, &pr),
            pr.to_string(),
        );
    }

    let held: Vec<bool> = subjects().iter().map(|pr| kept.holds(pr)).collect();
    assert_eq!(held, [false, true, true, true, true]);
}

#[test]
fn keeping_a_review_again_replaces_what_was_kept_of_it() {
    let repo = FixtureRepo::cloned_from("acme/shop");
    let folders = repo.folders();
    let (shop, cart) = (subject(SHOP), subject(CART));
    let mut kept = KeptReviews::default();

    kept.keep(shop.clone(), DiskStamp::of_review(&folders, &shop), "first");
    kept.keep(cart.clone(), DiskStamp::of_review(&folders, &cart), "cart");
    kept.keep(
        shop.clone(),
        DiskStamp::of_review(&folders, &shop),
        "second",
    );

    let now = DiskStamp::of_review(&folders, &shop);
    assert_eq!(kept.take(&shop, &now), Some("second"));
    assert_eq!(kept.take(&shop, &now), None);
}

struct Pull {
    repo: FixtureRepo,
    base: String,
    head: String,
    sent: SentLog,
}

impl Pull {
    fn new() -> Self {
        let repo = FixtureRepo::cloned_from("acme/shop");
        repo.write("a.txt", "one\n");
        let base = repo.commit("base");
        repo.write("a.txt", "two\n");
        let head = repo.commit("head");
        Self {
            repo,
            base,
            head,
            sent: SentLog::default(),
        }
    }

    fn host(&self) -> FakeHost {
        FakeHost::with_pull("main-tip", &self.head, &self.sent)
    }

    fn source(&self) -> LocalGit {
        LocalGit::find(&crate::support::shop_on_github(), self.repo.path())
            .unwrap()
            .unwrap()
    }

    fn open(&self) -> Review {
        let tour: GuidedTour = serde_json::from_value(json!({
            "pr": SHOP,
            "base": self.base,
            "head": self.head,
            "title": "Letters",
            "summary": [],
            "steps": [
                {"id": "a", "title": "A", "why": "because", "pieces": [{"file": "a.txt"}], "children": []},
            ],
        }))
        .unwrap();
        let pr: PullRequestUrl = SHOP.parse().unwrap();
        Review::open(
            tour,
            &self.source(),
            ReviewStateFile::for_subject(&self.repo.folders(), &ReviewSubject::from(pr)),
            crate::support::fake_ports::every_capability(),
        )
        .unwrap()
    }

    fn come_to_front(&self, review: &mut Review, host: &FakeHost) -> usize {
        review.pull_from_host();
        drive_without_agents(review, host, &self.source(), Instant::now()).len()
    }

    fn eyes_changes(&self) -> Vec<ReactionChange> {
        self.sent
            .host_calls()
            .into_iter()
            .filter_map(|call| match call {
                HostCall::SetPullRequestReaction {
                    reaction: Reaction::Eyes,
                    change,
                    ..
                } => Some(change),
                _ => None,
            })
            .collect()
    }
}

#[test]
fn a_review_set_aside_takes_its_eyes_off_and_starts_no_work() {
    let pull = Pull::new();
    let host = pull.host();
    let mut review = pull.open();
    pull.come_to_front(&mut review, &host);

    if let Some(removal) = review.set_aside() {
        removal.run(&host).unwrap();
    }
    let ran = pull.come_to_front(&mut review, &host);

    assert_eq!(
        pull.eyes_changes(),
        vec![ReactionChange::Add, ReactionChange::Remove]
    );
    assert_eq!(ran, 0);
}

#[test]
fn a_review_back_on_screen_reads_the_host_again_and_puts_its_eyes_back_on() {
    let pull = Pull::new();
    let host = pull.host();
    let mut review = pull.open();
    pull.come_to_front(&mut review, &host);
    if let Some(removal) = review.set_aside() {
        removal.run(&host).unwrap();
    }

    review.back_on_screen();
    drive_without_agents(&mut review, &host, &pull.source(), Instant::now());

    assert_eq!(
        pull.eyes_changes(),
        vec![
            ReactionChange::Add,
            ReactionChange::Remove,
            ReactionChange::Add
        ]
    );
}
