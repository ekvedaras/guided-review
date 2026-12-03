use std::sync::Arc;

use crate::support::FixtureRepo;
use crate::support::fake_tour_agent::{FakeTourAgent, TRIAL_BUILD, TourAgentCall};
use guided_review::opened_subject::writer_folder;
use guided_review::review_subject::ReviewSubject;
use guided_review::viewer::{
    ActivePr, AgentStatus, Finished, OpenDecision, OpenOrigin, ReviewStateFile, TerminalId,
    TourAgentPort, TourAgents, WriteDecision, WriterHandOver, WritingFact, WritingStage,
};

const SHOWN: &str = "https://github.com/acme/shop/pull/7";
const NO_TOUR: &str = "https://github.com/acme/shop/pull/9";
const ELSEWHERE: &str = "https://github.com/acme/shop/pull/10";

fn pr(url: &str) -> ReviewSubject {
    url.parse().unwrap()
}

fn showing_a_pr() -> ActivePr {
    let mut active = ActivePr::default();
    let OpenDecision::Build(ticket) = active.request(pr(SHOWN), OpenOrigin::Reviewer) else {
        panic!("the first open builds");
    };
    let Finished::Switch(()) = active.finished(ticket, Ok(())) else {
        panic!("the first build shows");
    };
    active
}

fn agents(fake: &Arc<FakeTourAgent>) -> TourAgents {
    TourAgents::new(Arc::clone(fake) as Arc<dyn TourAgentPort>).starting_in("/clones/shop".into())
}

/// Picks the PR with no tour, as the switcher does, and starts its writer through the fake herdr.
fn pick_no_tour(active: &mut ActivePr, fake: &Arc<FakeTourAgent>) -> TerminalId {
    assert_eq!(active.write(pr(NO_TOUR)), WriteDecision::StartWriter);
    let started = agents(fake)
        .write_tour(&pr(NO_TOUR), &pr(SHOWN))
        .map(WriterHandOver::into_terminal);
    let terminal = started.as_ref().unwrap().clone();
    active.writer_started(&pr(NO_TOUR), started);
    terminal
}

fn loading_stage(active: &ActivePr) -> WritingStage {
    let (writing_for, writing) = active.loading().expect("the loading screen shows");
    assert_eq!(writing_for, &pr(NO_TOUR));
    writing.stage.clone()
}

#[test]
fn a_writer_works_in_the_clone_the_pr_was_opened_from_else_in_the_guided_review_home() {
    let repo = FixtureRepo::cloned_from("acme/shop");
    let elsewhere = FixtureRepo::cloned_from("acme/blog");

    assert_eq!(
        writer_folder(&pr(NO_TOUR), &repo.folders()),
        repo.home(),
        "nothing remembered"
    );
    ReviewStateFile::for_subject(&repo.folders(), &pr(NO_TOUR))
        .remember_folder(elsewhere.path())
        .unwrap();
    assert_eq!(
        writer_folder(&pr(NO_TOUR), &repo.folders()),
        repo.home(),
        "a folder that is no clone of the repo"
    );
    ReviewStateFile::for_subject(&repo.folders(), &pr(NO_TOUR))
        .remember_folder(repo.path())
        .unwrap();
    assert_eq!(writer_folder(&pr(NO_TOUR), &repo.folders()), repo.path());
}

#[test]
fn a_writer_without_a_clone_of_its_own_pr_tries_one_another_pr_of_the_repo_was_opened_from() {
    let repo = FixtureRepo::cloned_from("acme/shop");
    let elsewhere = FixtureRepo::cloned_from("acme/blog");
    ReviewStateFile::for_subject(&repo.folders(), &pr(ELSEWHERE))
        .remember_folder(elsewhere.path())
        .unwrap();
    assert_eq!(
        writer_folder(&pr(NO_TOUR), &repo.folders()),
        repo.home(),
        "no clone of the repo"
    );

    ReviewStateFile::for_subject(&repo.folders(), &pr(SHOWN))
        .remember_folder(repo.path())
        .unwrap();

    assert_eq!(writer_folder(&pr(NO_TOUR), &repo.folders()), repo.path());
}

#[test]
fn picking_a_pr_with_no_tour_shows_its_writer_on_the_loading_screen() {
    let fake = Arc::new(FakeTourAgent::new());
    let mut active = showing_a_pr();
    assert!(active.loading().is_none());

    let terminal = pick_no_tour(&mut active, &fake);

    assert_eq!(fake.agents_of(NO_TOUR), [terminal.to_string()]);
    let (_, writing) = active.loading().unwrap();
    assert_eq!(writing.stage, WritingStage::Writing);
    assert_eq!(writing.terminal.as_ref(), Some(&terminal));
    assert_eq!(
        active.shown(),
        Some(&pr(SHOWN)),
        "the old PR stays behind it"
    );
}

#[test]
fn a_trial_build_names_itself_in_the_writers_first_task() {
    let fake = Arc::new(FakeTourAgent::new().of_a_trial_build());
    let mut active = showing_a_pr();

    pick_no_tour(&mut active, &fake);

    let calls = fake.calls();
    let [TourAgentCall::Start { first_task, .. }] = calls.as_slice() else {
        panic!("{calls:?}");
    };
    assert!(
        first_task.contains(&format!("`{TRIAL_BUILD} open {NO_TOUR}`")),
        "{first_task}"
    );
    assert!(!first_task.contains("`guided-review "), "{first_task}");
}

#[test]
fn the_loading_screen_follows_the_writers_status_and_screen_lines() {
    let fake = Arc::new(FakeTourAgent::new());
    let mut active = showing_a_pr();
    pick_no_tour(&mut active, &fake);

    active.writer_status(&pr(NO_TOUR), AgentStatus::Working);
    active.writer_screen(&pr(NO_TOUR), vec!["Reading the outline".to_owned()]);

    let (_, writing) = active.loading().unwrap();
    assert_eq!(writing.status, Some(AgentStatus::Working));
    assert_eq!(writing.screen, ["Reading the outline"]);
    assert_eq!(writing.stage, WritingStage::Writing);
}

#[test]
fn a_writer_that_goes_idle_after_working_without_opening_failed_and_keeps_its_last_lines() {
    let fake = Arc::new(FakeTourAgent::new());
    let mut active = showing_a_pr();
    pick_no_tour(&mut active, &fake);
    active.writer_status(&pr(NO_TOUR), AgentStatus::Idle);
    assert_eq!(
        loading_stage(&active),
        WritingStage::Writing,
        "idle before its first turn is the agent starting up"
    );

    active.writer_status(&pr(NO_TOUR), AgentStatus::Working);
    active.writer_screen(&pr(NO_TOUR), vec!["Permission denied: mkdir".to_owned()]);
    active.writer_status(&pr(NO_TOUR), AgentStatus::Idle);

    let WritingStage::Failed(reason) = loading_stage(&active) else {
        panic!("failed");
    };
    assert!(reason.contains("without a tour"), "{reason}");
    assert_eq!(
        active.loading().unwrap().1.screen,
        ["Permission denied: mkdir"]
    );
    assert_eq!(active.writing_fact_of(&pr(NO_TOUR)), WritingFact::Failed);
}

#[test]
fn a_writer_whose_terminal_ended_failed() {
    let fake = Arc::new(FakeTourAgent::new());
    let mut active = showing_a_pr();
    pick_no_tour(&mut active, &fake);

    active.writer_gone(&pr(NO_TOUR));

    assert!(matches!(loading_stage(&active), WritingStage::Failed(_)));
}

#[test]
fn a_writer_that_could_not_start_failed_with_the_reason() {
    let fake = Arc::new(
        FakeTourAgent::new()
            .app_started("t1", SHOWN, AgentStatus::Working, 1)
            .app_started("t2", ELSEWHERE, AgentStatus::Working, 2)
            .app_started(
                "t3",
                "https://github.com/acme/shop/pull/11",
                AgentStatus::Working,
                3,
            )
            .app_started(
                "t4",
                "https://github.com/acme/shop/pull/12",
                AgentStatus::Working,
                4,
            )
            .app_started(
                "t5",
                "https://github.com/acme/shop/pull/13",
                AgentStatus::Working,
                5,
            ),
    );
    let mut active = showing_a_pr();
    active.write(pr(NO_TOUR));

    let started = agents(&fake)
        .write_tour(&pr(NO_TOUR), &pr(SHOWN))
        .map(WriterHandOver::into_terminal);
    active.writer_started(&pr(NO_TOUR), started);

    let WritingStage::Failed(reason) = loading_stage(&active) else {
        panic!("failed");
    };
    assert!(reason.contains("already running"), "{reason}");
}

#[test]
fn trying_again_starts_a_new_writer_and_picking_a_writing_pr_only_shows_it() {
    let fake = Arc::new(FakeTourAgent::new());
    let mut active = showing_a_pr();
    pick_no_tour(&mut active, &fake);
    assert_eq!(active.write(pr(NO_TOUR)), WriteDecision::Watch);
    active.writer_gone(&pr(NO_TOUR));
    assert_eq!(active.write(pr(NO_TOUR)), WriteDecision::Watch);

    active.try_again(&pr(NO_TOUR));

    assert_eq!(loading_stage(&active), WritingStage::Starting);
}

#[test]
fn the_writers_open_completes_the_loading_screen_with_the_new_tour() {
    let fake = Arc::new(FakeTourAgent::new());
    let mut active = showing_a_pr();
    pick_no_tour(&mut active, &fake);

    let OpenDecision::Build(ticket) = active.request(pr(NO_TOUR), OpenOrigin::AppStartedAgent)
    else {
        panic!("the PR the reviewer waits for is built");
    };
    let Finished::Switch(()) = active.finished(ticket, Ok(())) else {
        panic!("and shown");
    };

    assert!(active.loading().is_none());
    assert_eq!(active.shown(), Some(&pr(NO_TOUR)));
    assert_eq!(
        active.writing_fact_of(&pr(NO_TOUR)),
        WritingFact::None,
        "no longer writing"
    );
}

#[test]
fn a_tour_finished_for_a_pr_the_reviewer_left_does_not_switch() {
    let fake = Arc::new(FakeTourAgent::new());
    let mut active = showing_a_pr();
    pick_no_tour(&mut active, &fake);
    active.stop_waiting();
    assert_eq!(active.writing_fact_of(&pr(NO_TOUR)), WritingFact::Writing);

    let decision = active.request(pr(NO_TOUR), OpenOrigin::AppStartedAgent);

    assert!(matches!(decision, OpenDecision::KeepInBackground));
    assert_eq!(active.shown(), Some(&pr(SHOWN)));
    assert_eq!(
        active.writing_fact_of(&pr(NO_TOUR)),
        WritingFact::None,
        "the disk says ready"
    );
}

#[test]
fn picking_a_pr_whose_writing_failed_in_the_switcher_opens_it() {
    let mut active = showing_a_pr();
    assert_eq!(active.write(pr(NO_TOUR)), WriteDecision::StartWriter);
    active.writer_started(&pr(NO_TOUR), Err(anyhow::anyhow!("no herdr")));
    active.stop_waiting();

    active.picked(pr(NO_TOUR));
    let decision = active.request(pr(NO_TOUR), OpenOrigin::Reviewer);

    assert!(matches!(decision, OpenDecision::Build(_)));
}

#[test]
fn switching_to_another_pr_leaves_the_loading_screen_and_the_writing_goes_on() {
    let fake = Arc::new(FakeTourAgent::new());
    let mut active = showing_a_pr();
    pick_no_tour(&mut active, &fake);

    let decision = active.request(pr(ELSEWHERE), OpenOrigin::Reviewer);

    assert!(matches!(decision, OpenDecision::Build(_)));
    assert!(active.loading().is_none());
    assert_eq!(active.writing_fact_of(&pr(NO_TOUR)), WritingFact::Writing);
}

#[test]
fn an_open_from_an_app_started_agent_of_another_pr_does_not_switch_but_the_reviewers_does() {
    let mut active = showing_a_pr();

    let from_agent = active.request(pr(ELSEWHERE), OpenOrigin::AppStartedAgent);
    let from_reviewer = active.request(pr(ELSEWHERE), OpenOrigin::Reviewer);

    assert!(matches!(from_agent, OpenDecision::KeepInBackground));
    assert!(matches!(from_reviewer, OpenDecision::Build(_)));
}

#[test]
fn an_open_from_an_app_started_agent_of_the_shown_pr_reloads_it() {
    let mut active = showing_a_pr();

    let decision = active.request(pr(SHOWN), OpenOrigin::AppStartedAgent);

    assert!(matches!(decision, OpenDecision::Reload));
}

#[test]
fn an_agent_reply_to_a_pr_not_shown_is_unseen_until_the_pr_is_shown() {
    let mut active = showing_a_pr();
    active.agent_replied(&pr(SHOWN));
    active.agent_replied(&pr(ELSEWHERE));
    assert!(!active.has_unseen_reply(&pr(SHOWN)));
    assert!(active.has_unseen_reply(&pr(ELSEWHERE)));

    let OpenDecision::Build(ticket) = active.request(pr(ELSEWHERE), OpenOrigin::Reviewer) else {
        panic!("builds");
    };
    let Finished::Switch(()) = active.finished(ticket, Ok(())) else {
        panic!("shows");
    };

    assert!(!active.has_unseen_reply(&pr(ELSEWHERE)));
}
