use crate::support::FixtureRepo;
use crate::support::fake_ports::{FakeHost, HostFault, SentLog};
use crate::support::fake_tour_agent::FakeTourAgent;
use crate::support::work::drive_without_agents;
use guided_review::local_git::LocalGit;
use guided_review::tour::GuidedTour;
use guided_review::viewer::{
    AGENT_TURN_READ_DELAY, AgentStatus, HOST_RECHECK, Problem, Review, ReviewStateFile, TerminalId,
    TourAgentState, TourAgents, Work, WorkKind, WorkPorts,
};
use serde_json::json;
use std::sync::Arc;
use std::time::Instant;

const PR: &str = "https://github.com/acme/shop/pull/7";

struct Pull {
    repo: FixtureRepo,
    base: String,
    head: String,
    sent: SentLog,
}

impl Pull {
    fn new() -> Self {
        let repo = FixtureRepo::cloned_from("acme/shop");
        repo.write("a.txt", "old\n");
        let base = repo.commit("base");
        repo.write("a.txt", "new\n");
        let head = repo.commit("head");
        Self {
            repo,
            base,
            head,
            sent: SentLog::default(),
        }
    }

    fn source(&self) -> LocalGit {
        LocalGit::find(&crate::support::shop_on_github(), self.repo.path())
            .unwrap()
            .unwrap()
    }

    fn open(&self) -> Review {
        let tour: GuidedTour = serde_json::from_value(json!({
            "pr": PR,
            "base": self.base,
            "head": self.head,
            "title": "A change",
            "steps": [{"id": "a", "title": "A", "pieces": [{"file": "a.txt"}]}],
        }))
        .unwrap();
        let state_file = ReviewStateFile::for_subject(&self.repo.folders(), &PR.parse().unwrap());
        Review::open(
            tour,
            &self.source(),
            state_file,
            crate::support::fake_ports::every_capability(),
        )
        .unwrap()
    }

    fn host(&self) -> FakeHost {
        FakeHost::with_pull("main-tip", &self.head, &self.sent)
    }

    fn land(&self, review: &mut Review, work: Work, host: &FakeHost) {
        let (source, agents) = (
            self.source(),
            TourAgents::new(Arc::new(FakeTourAgent::new())),
        );
        let ports = WorkPorts {
            host,
            source: &source,
            agents: &agents,
        };
        review.land(work.run(&ports));
    }
}

fn kinds_of(due: &[Work]) -> Vec<WorkKind> {
    due.iter().map(Work::kind).collect()
}

#[test]
fn a_window_coming_to_the_front_reads_github_and_the_clone_and_sends_what_waits_in_this_order() {
    let pull = Pull::new();
    let mut review = pull.open();

    review.pull_from_host();

    assert_eq!(
        kinds_of(&review.due_work(Instant::now())),
        [
            WorkKind::CheckPrHead,
            WorkKind::CheckWorkingCopy,
            WorkKind::PullPrDescription,
            WorkKind::PullRelatedIssues,
            WorkKind::PullPrOrigin,
            WorkKind::SyncViewed,
            WorkKind::PullThreads,
            WorkKind::PullConversation,
            WorkKind::PullPendingReview,
            WorkKind::PullReviews,
            WorkKind::PullPrStatus,
        ],
        "an empty queue sends nothing"
    );
}

#[test]
fn nothing_is_due_until_something_asks_for_it() {
    let pull = Pull::new();
    let mut review = pull.open();

    assert!(review.due_work(Instant::now()).is_empty());
    assert_eq!(review.next_due(), None);
}

#[test]
fn a_read_asked_again_while_one_runs_starts_and_the_older_answer_is_dropped() {
    let pull = Pull::new();
    let mut review = pull.open();
    let now = Instant::now();
    review.pull_from_host();
    let older = review
        .due_work(now)
        .into_iter()
        .find(|work| work.kind() == WorkKind::CheckPrHead)
        .unwrap();
    let offline = pull.host();
    offline.inject(HostFault::ReadsAnswerAnError);

    review.pull_from_host();
    let newer = review
        .due_work(now)
        .into_iter()
        .find(|work| work.kind() == WorkKind::CheckPrHead)
        .unwrap();
    pull.land(&mut review, newer, &pull.host());
    pull.land(&mut review, older, &offline);

    assert_eq!(
        review.old_head(),
        None,
        "the newer read found the tour's head"
    );
    assert!(
        !review
            .problems()
            .iter()
            .any(|problem| matches!(problem, Problem::NotRead(..))),
        "{:?}",
        review.problems()
    );
}

#[test]
fn a_finished_review_reads_the_last_review_again() {
    let pull = Pull::new();
    let mut review = pull.open();
    review.viewer_authorship_is(false);
    let host = pull.host();
    drive_without_agents(&mut review, &host, &pull.source(), Instant::now());
    let request = review
        .finish_review_request(guided_review::viewer::ReviewVerdict::Approve, "")
        .unwrap();
    review.apply_finish(request.run(&host));

    let ran = drive_without_agents(&mut review, &host, &pull.source(), Instant::now());

    assert_eq!(ran, [WorkKind::PullReviews]);
}

#[test]
fn a_review_reopened_in_place_of_another_lands_the_work_the_other_started() {
    let pull = Pull::new();
    let mut review = pull.open();
    let now = Instant::now();
    review.tick(&"a".into()).unwrap();
    review.pull_from_host();
    let sync = review
        .due_work(now)
        .into_iter()
        .find(|work| work.kind() == WorkKind::SyncViewed)
        .unwrap();

    let mut reopened = pull.open();
    reopened.carry_on_from(review);
    reopened.pull_from_host();

    assert!(
        !kinds_of(&reopened.due_work(now)).contains(&WorkKind::SyncViewed),
        "the sync the other started still runs"
    );
    pull.land(&mut reopened, sync, &pull.host());
    assert!(kinds_of(&reopened.due_work(now)).contains(&WorkKind::SyncViewed));
}

fn agent_is(review: &mut Review, status: AgentStatus) {
    review.tour_agent_is(&TourAgentState::Agent {
        terminal: TerminalId::new("t1"),
        status,
    });
}

/// Opens the review and runs everything its open asks for, so only what follows is due.
fn opened_and_read(pull: &Pull, now: Instant) -> Review {
    let mut review = pull.open();
    review.pull_from_host();
    drive_without_agents(&mut review, &pull.host(), &pull.source(), now);
    review
}

fn due_at(review: &mut Review, at: Instant) -> Vec<WorkKind> {
    kinds_of(&review.due_work(at))
}

#[test]
fn an_open_pr_review_reads_its_head_threads_and_conversation_again_every_little_while() {
    let pull = Pull::new();
    let now = Instant::now();
    let mut review = opened_and_read(&pull, now);

    assert_eq!(due_at(&mut review, now + HOST_RECHECK / 2), []);
    assert_eq!(
        due_at(&mut review, now + HOST_RECHECK),
        [
            WorkKind::CheckPrHead,
            WorkKind::PullThreads,
            WorkKind::PullConversation
        ]
    );
}

#[test]
fn the_reads_again_keep_coming_after_the_first() {
    let pull = Pull::new();
    let now = Instant::now();
    let mut review = opened_and_read(&pull, now);
    review.due_work(now);
    let later = now + HOST_RECHECK;
    drive_without_agents(&mut review, &pull.host(), &pull.source(), later);

    review.due_work(later);

    assert_eq!(
        due_at(&mut review, later + HOST_RECHECK),
        [
            WorkKind::CheckPrHead,
            WorkKind::PullThreads,
            WorkKind::PullConversation
        ]
    );
}

#[test]
fn the_tour_agent_ending_its_turn_reads_the_head_and_threads_soon_after() {
    let pull = Pull::new();
    let now = Instant::now();
    let mut review = opened_and_read(&pull, now);
    agent_is(&mut review, AgentStatus::Working);
    drive_without_agents(&mut review, &pull.host(), &pull.source(), now);

    agent_is(&mut review, AgentStatus::Idle);
    review.due_work(now);

    assert_eq!(
        due_at(&mut review, now + AGENT_TURN_READ_DELAY),
        [WorkKind::CheckPrHead, WorkKind::PullThreads]
    );
}

#[test]
fn an_agent_seen_idle_again_without_working_reads_nothing_early() {
    let pull = Pull::new();
    let now = Instant::now();
    let mut review = opened_and_read(&pull, now);
    agent_is(&mut review, AgentStatus::Idle);
    drive_without_agents(&mut review, &pull.host(), &pull.source(), now);

    agent_is(&mut review, AgentStatus::Idle);
    review.due_work(now);

    assert_eq!(due_at(&mut review, now + AGENT_TURN_READ_DELAY), []);
}
