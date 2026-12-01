use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use crate::support::fake_app::{CliEnded, answering_one_request};
use crate::support::fake_ports::{FakeHost, SentLog};
use crate::support::fake_tour_agent::{FakeTourAgent, TRIAL_BUILD, TourAgentCall};
use crate::support::work::drive_until_idle;
use crate::support::{FakeGitHub, FixtureRepo, GuidedReview, Run, file_path};
use guided_review::build::Build;
use guided_review::findings::{Finding, FindingsFile};
use guided_review::local_work_tree::LocalWorkTree;
use guided_review::open_review::{OpenedReview, open_review};
use guided_review::prompt_safety::OUTSIDE_TEXT_IS_DATA;
use guided_review::review_subject::ReviewSubject;
use guided_review::tour::Tour;
use guided_review::viewer::{
    AgentLinkOff, AgentStatus, Audience, CommentGesture, CommentPlace, CommentProblem,
    CommentRefusal, CommentResult, Effect, FinishRefusal, HandOffButton, HandOffState,
    HandToAgentRefused, Intent, LineLocation, PieceDiff, ReviewStateFile, ReviewVerdict, SendMode,
    Side, TerminalId, TextBox, ThreadAction, ThreadActionResult, ThreadHomes, ThreadMessage,
    ThreadView, TourAgentPort, TourAgentState, TourAgents, WindowMoment, WorkPorts,
};

/// `feature` one commit past `main` that adds the cart, with the README's second line written and not
/// committed: a local review of it, with the change set's agent idle in its terminal.
struct Feature {
    repo: FixtureRepo,
    subject: ReviewSubject,
    agent: Arc<FakeTourAgent>,
    sent: SentLog,
}

impl Feature {
    fn with_work_in_progress() -> Self {
        Self::in_repo(FixtureRepo::cloned_from("acme/shop"))
    }

    fn in_repo(repo: FixtureRepo) -> Self {
        repo.write("README.md", "hello\n");
        repo.commit("Start the shop");
        repo.git(&["checkout", "-q", "-b", "feature"]);
        repo.write("src/cart.rs", "pub fn total() {}\n");
        repo.commit("Add the cart");
        repo.write("README.md", "hello\nworld\n");
        let work_tree = LocalWorkTree::containing(repo.path()).unwrap();
        let subject = ReviewSubject::from(work_tree.change_set().unwrap());
        let agent = Arc::new(FakeTourAgent::new().with_terminal(
            "t1",
            Some(&subject.to_string()),
            AgentStatus::Idle,
        ));
        Self {
            repo,
            subject,
            agent,
            sent: SentLog::default(),
        }
    }

    fn key(&self) -> String {
        self.subject.to_string()
    }

    /// The app is a trial build, so the change set's agent runs guided-review by its full path.
    fn of_a_trial_build(mut self) -> Self {
        self.agent = Arc::new(
            FakeTourAgent::new()
                .with_terminal("t1", Some(&self.key()), AgentStatus::Idle)
                .of_a_trial_build(),
        );
        self
    }

    fn folder(&self) -> String {
        self.subject
            .local()
            .unwrap()
            .folder()
            .as_path()
            .display()
            .to_string()
    }

    fn open(&self) -> OpenedReview {
        let mut opened =
            open_review(&self.subject, self.repo.path(), &self.repo.folders()).unwrap();
        opened.review.go_to_file(&file_path("README.md"));
        opened.review.pull_from_host();
        self.run_work(&mut opened);
        opened
    }

    fn host(&self) -> FakeHost {
        FakeHost::with_pull("main-tip", "snapshot", &self.sent)
    }

    /// Runs what the review wants done, as the app does after every change: reads, and hand-offs
    /// typed into the agent.
    fn run_work(&self, opened: &mut OpenedReview) {
        self.run_work_with(opened, &self.host());
    }

    fn run_work_with(&self, opened: &mut OpenedReview, host: &FakeHost) {
        let agents = TourAgents::new(Arc::clone(&self.agent) as Arc<dyn TourAgentPort>);
        let ports = WorkPorts {
            host,
            source: opened.source.as_ref(),
            agents: &agents,
        };
        drive_until_idle(&mut opened.review, &ports, Instant::now());
    }

    fn typed_into_agent(&self) -> Vec<String> {
        self.agent
            .calls()
            .into_iter()
            .filter_map(|call| match call {
                TourAgentCall::Send { text, .. } => Some(text),
                _ => None,
            })
            .collect()
    }
}

fn row(opened: &OpenedReview, text: &str) -> LineLocation {
    opened
        .review
        .file_page()
        .unwrap()
        .pieces
        .iter()
        .flat_map(PieceDiff::lines)
        .find(|row| row.text == text)
        .unwrap_or_else(|| panic!("no row shows {text:?}"))
        .location
        .clone()
}

fn write_comment(opened: &mut OpenedReview, on: &str, text: &str) -> CommentPlace {
    let at = row(opened, on);
    opened.review.begin_selection(at.clone());
    opened.review.extend_selection(at);
    let place = opened
        .review
        .open_comment_box(CommentGesture::DragEnded)
        .unwrap()
        .unwrap();
    opened
        .review
        .type_in(&TextBox::Draft(place.clone()), text)
        .unwrap();
    place
}

/// The comment box's Send now, as the app runs it.
fn send_now(feature: &Feature, opened: &mut OpenedReview, on: &str, text: &str) -> CommentResult {
    let place = write_comment(opened, on, text);
    let request = opened
        .review
        .start_sending(&place, SendMode::SendNow, Audience::Agent)
        .unwrap();
    let result = opened
        .review
        .apply_comment(request.run(&feature.host()))
        .unwrap();
    feature.run_work(opened);
    result
}

fn threads(opened: &OpenedReview) -> Vec<ThreadView> {
    opened.review.file_page().unwrap().threads
}

fn said(thread: &ThreadView) -> Vec<(String, String)> {
    thread
        .thread
        .comments
        .iter()
        .map(|comment| (comment.shown_author(), comment.body.clone()))
        .collect()
}

#[test]
fn send_now_keeps_a_local_thread_and_hands_the_task_to_the_change_sets_agent_with_nothing_on_github()
 {
    let feature = Feature::with_work_in_progress();
    let mut opened = feature.open();

    let result = send_now(&feature, &mut opened, "world", "Say who the world is");

    assert_eq!(result, CommentResult::Sent);
    let shown = threads(&opened);
    let [thread] = shown.as_slice() else {
        panic!("{shown:?}");
    };
    assert_eq!(
        said(thread),
        [("You".to_owned(), "Say who the world is".to_owned())]
    );
    assert_eq!(
        thread.anchor.as_ref().map(|at| at.line),
        Some(row(&opened, "world").line)
    );
    assert_eq!(
        thread.hand_off_line.as_deref(),
        Some("Delivered to the agent")
    );
    let typed = feature.typed_into_agent();
    let [task] = typed.as_slice() else {
        panic!("{typed:?}");
    };
    let key = feature.key();
    for part in [
        "local review",
        "no PR",
        &feature.folder(),
        "feature",
        "README.md line 2",
        "Say who the world is",
        &format!("guided-review agent-reply {key} h0 --body -"),
        &format!("guided-review agent-reply {key} h0 --working"),
        &format!("guided-review outline {key}"),
    ] {
        assert!(task.contains(part), "{part:?} missing from {task}");
    }
    for gone in ["GitHub", "push to", "PR's branch", "tour file"] {
        assert!(!task.contains(gone), "{gone:?} is in {task}");
    }
    assert_eq!(
        opened.review.hand_offs().all()[0].state(),
        &HandOffState::Delivered
    );
    assert_eq!(feature.sent.host_calls(), []);
}

#[test]
fn the_reviewers_task_in_a_local_review_shows_their_picture_from_the_host_of_the_branchs_origin() {
    let feature = Feature::with_work_in_progress();
    let mut opened = open_review(
        &feature.subject,
        feature.repo.path(),
        &feature.repo.folders(),
    )
    .unwrap();
    opened.review.go_to_file(&file_path("README.md"));
    opened.review.pull_from_host();
    let host = feature
        .host()
        .with_viewer_avatar("https://avatars.example/me");
    feature.run_work_with(&mut opened, &host);

    send_now(&feature, &mut opened, "world", "Say who the world is");

    let shown = threads(&opened);
    let pictures: Vec<_> = shown[0]
        .thread
        .comments
        .iter()
        .map(|comment| comment.avatar_url.as_deref())
        .collect();
    assert_eq!(pictures, [Some("https://avatars.example/me")]);
}

const BUILD: &str = "test-build";

impl Feature {
    /// `guided-review agent-reply <local key> h0 …`, as the agent runs it in its terminal.
    fn agent_reply(&self, args: &[&str]) -> Run {
        self.agent_reply_to("h0", args)
    }

    fn agent_reply_to(&self, hand_off: &str, args: &[&str]) -> Run {
        let github = FakeGitHub::serving_pull("acme/shop", 7, "aaa", "bbb");
        let key = self.key();
        let run = GuidedReview::new(&self.repo, &github)
            .with_env("GUIDED_REVIEW_BUILD", Path::new(BUILD))
            .run(&[&["agent-reply", key.as_str(), hand_off], args].concat());
        assert!(run.success, "stderr: {}", run.stderr);
        run
    }

    /// The review as the app reads it after a restart.
    fn reopened(&self) -> OpenedReview {
        self.open()
    }

    fn hand_off_state_on_disk(&self) -> HandOffState {
        ReviewStateFile::for_subject(&self.repo.folders(), &self.subject)
            .load()
            .unwrap()
            .hand_offs()
            .all()[0]
            .state()
            .clone()
    }
}

fn task_sent(feature: &Feature) -> OpenedReview {
    let mut opened = feature.open();
    send_now(feature, &mut opened, "world", "Say who the world is");
    opened
}

#[test]
fn agent_reply_with_the_local_key_says_working_on_it_then_answers_in_its_place_on_the_local_thread()
{
    let feature = Feature::with_work_in_progress();
    drop(task_sent(&feature));

    let working = feature.agent_reply(&["--working"]);
    let working_shown = threads(&feature.reopened()).remove(0);
    let answered = feature.agent_reply(&["--body", "It is the cart's world now."]);

    assert!(
        working.stdout.contains("on its thread in the local review"),
        "{}",
        working.stdout
    );
    assert_eq!(
        working_shown.hand_off_line.as_deref(),
        Some("The agent said it is working on it"),
        "the line under the thread says it, in place of the reply"
    );
    assert!(working_shown.agent_is_working);
    assert!(
        answered.stdout.contains("in place of"),
        "{}",
        answered.stdout
    );
    let reopened = feature.reopened();
    let shown = threads(&reopened);
    assert_eq!(
        said(&shown[0]),
        [
            ("You".to_owned(), "Say who the world is".to_owned()),
            (
                "Your agent".to_owned(),
                "It is the cart's world now.".to_owned()
            ),
        ]
    );
    assert!(shown[0].thread.comments[1].is_by_agent());
    assert_eq!(feature.hand_off_state_on_disk(), HandOffState::Answered);
    assert_eq!(
        shown[0].hand_off_line.as_deref(),
        Some("The agent answered")
    );
}

#[test]
fn a_running_app_showing_the_local_review_is_told_and_marks_the_hand_off_while_the_answer_is_on_the_thread()
 {
    let feature = Feature::with_work_in_progress();
    drop(task_sent(&feature));
    let cli_ended = CliEnded::default();
    let key = feature.key();
    let (app, seen) = answering_one_request(
        feature.repo.home(),
        &cli_ended,
        BUILD,
        &format!(r#"{{"hand_off_answered":{{"pr":"{key}"}}}}"#),
    );

    feature.agent_reply(&["--body", "Done."]);

    cli_ended.mark();
    app.join().unwrap();
    let request: serde_json::Value = serde_json::from_str(&seen.lock().unwrap()[0]).unwrap();
    assert_eq!(request["request"]["agent_replied"]["pr"], key.as_str());
    assert_eq!(
        feature.hand_off_state_on_disk(),
        HandOffState::Delivered,
        "the app holds the hand-offs and marks them itself"
    );
    assert_eq!(
        said(&threads(&feature.reopened())[0]).last().unwrap().1,
        "Done."
    );
}

/// The app's copy of the review and `agent-reply` both write the state file. Each writes only the
/// newest thread, so neither loses the other's words, whatever order they come in.
#[test]
fn the_app_and_agent_reply_never_write_a_stale_thread_over_each_others_words() {
    let feature = Feature::with_work_in_progress();
    let mut app = task_sent(&feature);

    // The app shows the review, so the command writes the thread and the app takes the hand-off.
    let home = ThreadHomes::of(&feature.subject, &app.review.state_file());
    let state = app.review.state_file().load().unwrap();
    let first = app.review.hand_offs().all()[0].id();
    let request = home.agent_working_on_it(state.hand_offs(), first).unwrap();
    let done = request.run(&feature.host()).unwrap();
    app.review.hand_off_replied(first, done.replied()).unwrap();
    feature.run_work(&mut app);
    // The app saves its own copy of the review after the command wrote.
    app.review.tick_file(&file_path("README.md")).unwrap();
    let thread_id = threads(&app)[0].thread.id.clone();
    app.review
        .open_box(&TextBox::Reply(thread_id.clone()))
        .unwrap();
    app.review
        .type_in(&TextBox::Reply(thread_id.clone()), "And the cart?")
        .unwrap();
    let reply = app.review.thread_action_request(ThreadAction::Reply {
        thread_id,
        mode: SendMode::SendNow,
        audience: Audience::Agent,
    });
    app.review.apply_thread_action(reply.run(&feature.host()));
    // The command answers once more, the app not showing the review now.
    feature.agent_reply(&["--body", "The world is fine."]);

    let shown = threads(&feature.reopened());
    assert_eq!(
        said(&shown[0]),
        [
            ("You".to_owned(), "Say who the world is".to_owned()),
            ("Your agent".to_owned(), "The world is fine.".to_owned()),
            ("You".to_owned(), "And the cart?".to_owned()),
        ]
    );
    assert_eq!(threads(&app)[0].thread.comments.len(), 3);
    assert_eq!(feature.sent.host_calls(), []);
}

/// A thread action, as the app runs it.
fn act(feature: &Feature, opened: &mut OpenedReview, action: ThreadAction) -> ThreadActionResult {
    let request = opened.review.thread_action_request(action);
    let result = opened
        .review
        .apply_thread_action(request.run(&feature.host()));
    feature.run_work(opened);
    result
}

#[test]
fn a_reply_is_a_follow_up_task_and_replies_edits_deletes_and_resolve_last_across_a_restart() {
    let feature = Feature::with_work_in_progress();
    let mut opened = task_sent(&feature);
    let thread_id = threads(&opened)[0].thread.id.clone();
    let task = threads(&opened)[0].thread.comments[0].id.clone();
    let reply_box = TextBox::Reply(thread_id.clone());
    opened.review.open_box(&reply_box).unwrap();
    opened.review.type_in(&reply_box, "And the cart?").unwrap();

    let replied = act(
        &feature,
        &mut opened,
        ThreadAction::Reply {
            thread_id: thread_id.clone(),
            mode: SendMode::SendNow,
            audience: Audience::Author,
        },
    );
    let follow_up = opened.review.hand_offs().all()[1].clone();
    let reply = threads(&opened)[0].thread.comments[1].id.clone();
    opened
        .review
        .open_box(&TextBox::Edit(task.clone()))
        .unwrap();
    opened
        .review
        .type_in(&TextBox::Edit(task.clone()), "Say who the world is, please")
        .unwrap();
    let edited = act(
        &feature,
        &mut opened,
        ThreadAction::EditComment { comment_id: task },
    );
    opened.review.ask_to_delete(&reply);
    let deleted = act(
        &feature,
        &mut opened,
        ThreadAction::DeleteComment { comment_id: reply },
    );
    let resolved = act(
        &feature,
        &mut opened,
        ThreadAction::Resolve {
            thread_id: thread_id.clone(),
        },
    );

    assert_eq!(
        [replied, edited, deleted, resolved],
        [
            ThreadActionResult::Done,
            ThreadActionResult::Done,
            ThreadActionResult::Done,
            ThreadActionResult::Done
        ]
    );
    assert_eq!(follow_up.thread(), Some(&thread_id));
    assert_eq!(follow_up.comment(), "And the cart?");
    assert_eq!(
        follow_up.thread_so_far(),
        [ThreadMessage {
            author: "You".to_owned(),
            body: "Say who the world is".to_owned(),
        }]
    );
    let reopened = feature.reopened();
    let shown = threads(&reopened);
    assert_eq!(
        said(&shown[0]),
        [("You".to_owned(), "Say who the world is, please".to_owned())]
    );
    assert!(shown[0].thread.is_resolved);
    assert!(shown[0].is_folded);
    assert_eq!(reopened.review.hand_offs().all().len(), 2);
    assert_eq!(feature.sent.host_calls(), []);
}

/// Update, as the sidebar's button runs it, then the reads the re-pinned review wants.
fn update(feature: &Feature, opened: &mut OpenedReview) {
    let updated = opened.repinner.run(&feature.host()).unwrap();
    let replaced = std::mem::replace(&mut opened.review, updated.review);
    opened.review.carry_on_from(replaced);
    opened.source = updated.source;
    opened.review.go_to_file(&file_path("README.md"));
    opened.review.pull_from_host();
    feature.run_work(opened);
}

#[test]
fn after_update_a_local_thread_follows_its_line_and_one_whose_line_changed_shows_as_outdated_with_what_it_was()
 {
    let feature = Feature::with_work_in_progress();
    let mut opened = task_sent(&feature);
    feature.repo.write("README.md", "intro\nhello\nworld\n");

    update(&feature, &mut opened);

    let moved = threads(&opened).remove(0);
    assert!(moved.thread.is_outdated);
    assert_eq!(
        moved.anchor.as_ref().map(|at| (at.side, at.line)),
        Some((Side::Head, row(&opened, "world").line))
    );
    assert_eq!(row(&opened, "world").line, crate::support::line(3));

    feature.repo.write("README.md", "hello\nthere\n");
    update(&feature, &mut opened);

    let changed = threads(&opened).remove(0);
    assert!(changed.thread.is_outdated);
    let followed = changed.followed.clone().unwrap();
    assert!(followed.were_changed);
    assert_eq!(followed.before, ["world"]);
    assert_eq!(said(&changed)[0].1, "Say who the world is");
    assert_eq!(feature.sent.host_calls(), []);
}

#[test]
fn after_update_a_local_reviews_finding_follows_its_line() {
    let feature = Feature::with_work_in_progress();
    let mut opened = feature.open();
    let folders = feature.repo.folders();
    let tour = Tour::load_of(
        &Tour::shown_path_for(&folders, &feature.subject),
        &feature.subject,
    )
    .unwrap();
    let finding: Finding = serde_json::from_value(serde_json::json!({
        "id": "world", "severity": "nit", "body": "Who is the world?",
        "anchor": {"kind": "lines", "file": "README.md", "side": "head", "lines": [2, 2]},
    }))
    .unwrap();
    FindingsFile {
        pin: tour.pin().clone(),
        findings: vec![finding],
    }
    .save(&Tour::findings_path_for(&folders, &feature.subject))
    .unwrap();
    feature.repo.write("README.md", "intro\nhello\nworld\n");

    update(&feature, &mut opened);

    let file = FindingsFile::read_of(&folders, &feature.subject)
        .unwrap()
        .unwrap();
    assert_eq!(file.pin.head, *opened.review.head());
    assert_eq!(
        serde_json::to_value(&file.findings[0].anchor).unwrap(),
        serde_json::json!({"kind": "lines", "file": "README.md", "side": "head", "lines": [3, 3]})
    );
    assert_eq!(file.findings[0].outdated, None);
}

#[test]
fn while_the_agent_link_is_off_a_comment_says_why_and_stays_a_draft_until_it_is_back() {
    let feature = Feature::with_work_in_progress();
    let mut opened = feature.open();
    let place = write_comment(&mut opened, "world", "Say who the world is");

    opened
        .review
        .tour_agent_is(&TourAgentState::LinkOff(AgentLinkOff::ServerNotRunning));

    assert_eq!(
        opened.review.comment_box(&place).unwrap().problem,
        Some(CommentProblem::Refused(CommentRefusal::AgentLinkOff))
    );
    assert!(
        opened
            .review
            .start_sending(&place, SendMode::SendNow, Audience::Agent)
            .is_none()
    );
    assert_eq!(
        opened.review.text_of(&TextBox::Draft(place.clone())),
        Some("Say who the world is")
    );

    opened.review.tour_agent_is(&TourAgentState::Agent {
        terminal: TerminalId::new("t1"),
        status: AgentStatus::Idle,
    });

    assert_eq!(opened.review.comment_box(&place).unwrap().problem, None);
    assert!(
        opened
            .review
            .start_sending(&place, SendMode::SendNow, Audience::Agent)
            .is_some()
    );
}

#[test]
fn a_local_review_offers_only_the_task_send_actions_and_a_pr_comment_cannot_be_sent_as_a_task() {
    let feature = Feature::with_work_in_progress();
    let mut opened = feature.open();
    let place = write_comment(&mut opened, "world", "Say who the world is");

    assert_eq!(
        opened.review.send_modes(),
        [SendMode::AddToTasks, SendMode::SendNow]
    );
    for github_mode in [SendMode::AddToReview, SendMode::CommentNow] {
        assert!(
            opened
                .review
                .start_sending(&place, github_mode, Audience::Author)
                .is_none(),
            "{github_mode:?}"
        );
    }
}

#[test]
fn suggest_change_puts_the_lines_in_the_task_the_agent_gets() {
    let feature = Feature::with_work_in_progress();
    let mut opened = feature.open();
    let place = write_comment(&mut opened, "world", "Say it like this:");

    let suggested = opened.review.suggest_change(&place).unwrap();
    let request = opened
        .review
        .start_sending(&place, SendMode::SendNow, Audience::Agent)
        .unwrap();
    opened
        .review
        .apply_comment(request.run(&feature.host()))
        .unwrap();
    feature.run_work(&mut opened);

    assert!(suggested.is_some());
    let typed = feature.typed_into_agent();
    assert!(
        typed[0].contains("```suggestion\nworld\n```"),
        "{}",
        typed[0]
    );
}

#[test]
fn the_task_carries_the_code_the_comment_is_on() {
    let feature = Feature::with_work_in_progress();
    let mut opened = feature.open();

    send_now(&feature, &mut opened, "world", "Say who the world is");

    let typed = feature.typed_into_agent();
    assert!(
        typed[0].contains("Code:\n> + README.md:head:2: world"),
        "{}",
        typed[0]
    );
    assert!(
        typed[0].contains("\nTask: Say who the world is"),
        "{}",
        typed[0]
    );
    assert_eq!(typed[0].matches(OUTSIDE_TEXT_IS_DATA).count(), 1);
}

#[test]
fn the_review_key_in_the_task_commands_is_quoted_when_the_folder_name_needs_it() {
    let feature = Feature::in_repo(FixtureRepo::cloned_into_folder_with_a_space("acme/shop"));
    let mut opened = feature.open();

    send_now(&feature, &mut opened, "world", "Say who the world is");

    let typed = feature.typed_into_agent();
    let key = feature.key();
    assert!(
        typed[0].contains(&format!("guided-review agent-reply '{key}' h0 --body -")),
        "{}",
        typed[0]
    );
    assert!(
        typed[0].contains(&format!("guided-review outline '{key}'")),
        "{}",
        typed[0]
    );
}

#[test]
fn agent_reply_to_an_unknown_hand_off_of_a_local_review_names_the_local_review() {
    let feature = Feature::with_work_in_progress();
    drop(task_sent(&feature));
    let github = FakeGitHub::serving_pull("acme/shop", 7, "aaa", "bbb");
    let key = feature.key();

    let run = GuidedReview::new(&feature.repo, &github)
        .with_env("GUIDED_REVIEW_BUILD", Path::new(BUILD))
        .run(&["agent-reply", key.as_str(), "h9", "--working"]);

    assert!(!run.success);
    assert!(
        run.stderr
            .contains("no hand-off h9 in this local review; the known ones are h0"),
        "stderr: {}",
        run.stderr
    );
}

#[test]
fn update_moves_every_open_local_thread_to_the_new_snapshot_so_none_needs_the_old_one() {
    let feature = Feature::with_work_in_progress();
    let mut opened = task_sent(&feature);
    feature.repo.write("README.md", "intro\nhello\nworld\n");

    update(&feature, &mut opened);

    let moved = threads(&opened).remove(0);
    assert_eq!(
        moved.thread.original_commit.as_deref(),
        Some(opened.review.head().to_string().as_str())
    );
    assert!(moved.thread.is_outdated, "it still says it was moved");
    assert_eq!(
        moved.followed.map(|followed| followed.were_changed),
        Some(false)
    );
}

#[test]
fn a_reviewers_local_comment_that_starts_with_the_robot_is_still_the_reviewers() {
    let feature = Feature::with_work_in_progress();
    let mut opened = feature.open();

    send_now(&feature, &mut opened, "world", "🤖 is what the label says");

    let shown = threads(&opened);
    let comment = &shown[0].thread.comments[0];
    assert!(!comment.is_by_agent());
    assert_eq!(comment.shown_author(), "You");
    assert_eq!(comment.shown_body(), "🤖 is what the label says");
}

/// The comment box's Add to tasks, as the app runs it.
fn add_to_tasks(
    feature: &Feature,
    opened: &mut OpenedReview,
    on: &str,
    text: &str,
) -> CommentResult {
    let place = write_comment(opened, on, text);
    let request = opened
        .review
        .start_sending(&place, SendMode::AddToTasks, Audience::Agent)
        .unwrap();
    let result = opened
        .review
        .apply_comment(request.run(&feature.host()))
        .unwrap();
    feature.run_work(opened);
    result
}

const QUEUED_LINE: &str = "Queued task: goes to the agent with Send tasks";

#[test]
fn add_to_tasks_shows_the_task_under_its_lines_as_queued_and_hands_nothing_to_the_agent() {
    let feature = Feature::with_work_in_progress();
    let mut opened = feature.open();

    let result = add_to_tasks(&feature, &mut opened, "world", "Say who the world is");

    assert_eq!(result, CommentResult::Sent);
    assert_eq!(
        opened.review.send_modes(),
        [SendMode::AddToTasks, SendMode::SendNow]
    );
    let shown = threads(&opened);
    let [thread] = shown.as_slice() else {
        panic!("{shown:?}");
    };
    assert_eq!(
        said(thread),
        [("You".to_owned(), "Say who the world is".to_owned())]
    );
    assert_eq!(
        thread.anchor.as_ref().map(|at| at.line),
        Some(row(&opened, "world").line)
    );
    assert_eq!(thread.hand_off_line.as_deref(), Some(QUEUED_LINE));
    assert_eq!(feature.typed_into_agent(), Vec::<String>::new());
    assert_eq!(opened.review.queued_tasks(), 1);
    assert_eq!(feature.sent.host_calls(), []);
}

#[test]
fn a_queued_task_is_edited_and_deleted_in_place_and_waits_across_a_restart() {
    let feature = Feature::with_work_in_progress();
    let mut opened = feature.open();
    add_to_tasks(&feature, &mut opened, "world", "Say who the world is");
    let kept = threads(&opened)[0].thread.comments[0].id.clone();
    opened.review.go_to_file(&file_path("src/cart.rs"));
    add_to_tasks(
        &feature,
        &mut opened,
        "pub fn total() {}",
        "Return the total",
    );
    let dropped = threads(&opened)[0].thread.comments[0].id.clone();
    opened.review.go_to_file(&file_path("README.md"));
    let edit = TextBox::Edit(kept.clone());
    opened.review.open_box(&edit).unwrap();
    opened
        .review
        .type_in(&edit, "Say who the world is, please")
        .unwrap();

    let edited = act(
        &feature,
        &mut opened,
        ThreadAction::EditComment { comment_id: kept },
    );
    opened.review.ask_to_delete(&dropped);
    let deleted = act(
        &feature,
        &mut opened,
        ThreadAction::DeleteComment {
            comment_id: dropped,
        },
    );
    drop(opened);
    let reopened = feature.reopened();

    assert_eq!(
        [edited, deleted],
        [ThreadActionResult::Done, ThreadActionResult::Done]
    );
    let shown = threads(&reopened);
    let [thread] = shown.as_slice() else {
        panic!("{shown:?}");
    };
    assert_eq!(
        said(thread),
        [("You".to_owned(), "Say who the world is, please".to_owned())]
    );
    assert_eq!(thread.hand_off_line.as_deref(), Some(QUEUED_LINE));
    assert_eq!(reopened.review.queued_tasks(), 1);
    assert_eq!(feature.typed_into_agent(), Vec::<String>::new());
}

/// The finish's Send tasks, as the app runs it.
fn send_tasks(feature: &Feature, opened: &mut OpenedReview) {
    opened.review.send_tasks().unwrap();
    feature.run_work(opened);
}

#[test]
fn send_tasks_hands_every_queued_task_to_the_agent_as_one_message_in_reading_order() {
    let feature = Feature::with_work_in_progress();
    let mut opened = feature.open();
    add_to_tasks(&feature, &mut opened, "world", "Say who the world is");
    let readme_task = threads(&opened)[0].thread.comments[0].id.clone();
    let edit = TextBox::Edit(readme_task.clone());
    opened.review.open_box(&edit).unwrap();
    opened
        .review
        .type_in(&edit, "Say who the world is, please")
        .unwrap();
    act(
        &feature,
        &mut opened,
        ThreadAction::EditComment {
            comment_id: readme_task,
        },
    );
    opened.review.go_to_file(&file_path("src/cart.rs"));
    add_to_tasks(
        &feature,
        &mut opened,
        "pub fn total() {}",
        "Return the total",
    );

    send_tasks(&feature, &mut opened);

    let typed = feature.typed_into_agent();
    let [message] = typed.as_slice() else {
        panic!("{typed:?}");
    };
    let key = feature.key();
    let cart = message.find("Return the total").unwrap();
    let readme = message.find("Say who the world is, please").unwrap();
    assert!(cart < readme, "src/ is read before README.md: {message}");
    for part in [
        "local review",
        "no PR",
        &feature.folder(),
        "src/cart.rs line 1",
        "README.md line 2",
        &format!("guided-review agent-reply {key} h1 --body -"),
        &format!("guided-review agent-reply {key} h0 --body -"),
        &format!("guided-review outline {key}"),
    ] {
        assert!(message.contains(part), "{part:?} missing from {message}");
    }
    assert!(!message.contains("GitHub"), "{message}");
    assert_eq!(
        message.matches(OUTSIDE_TEXT_IS_DATA).count(),
        1,
        "{message}"
    );
    let states: Vec<_> = opened
        .review
        .hand_offs()
        .all()
        .iter()
        .map(|hand_off| hand_off.state().clone())
        .collect();
    assert_eq!(states, [HandOffState::Delivered, HandOffState::Delivered]);
    assert_eq!(
        threads(&opened)[0].hand_off_line.as_deref(),
        Some("Delivered to the agent")
    );
    assert_eq!(opened.review.queued_tasks(), 0);
    assert_eq!(feature.sent.host_calls(), []);
}

#[test]
fn a_trial_build_names_itself_in_every_command_of_the_tasks_it_sends() {
    let feature = Feature::with_work_in_progress().of_a_trial_build();
    let mut opened = feature.open();
    add_to_tasks(&feature, &mut opened, "world", "Say who the world is");

    send_tasks(&feature, &mut opened);

    let typed = feature.typed_into_agent();
    let [message] = typed.as_slice() else {
        panic!("{typed:?}");
    };
    let key = feature.key();
    assert!(
        message.contains(&format!("`{TRIAL_BUILD} agent-reply {key} h0 --body -`")),
        "{message}"
    );
    assert!(!message.contains("`guided-review "), "{message}");
}

/// A Claude herdr has no status from may be waiting on a question the task text would answer, so the
/// reviewer looks at it first; no second agent is started beside it.
#[test]
fn tasks_for_an_agent_that_does_not_report_its_state_wait_until_the_reviewer_sends_them_anyway() {
    let feature = Feature::with_work_in_progress();
    feature.agent.set_status("t1", AgentStatus::Unreported);
    let mut opened = feature.open();
    add_to_tasks(&feature, &mut opened, "world", "Say who the world is");

    send_tasks(&feature, &mut opened);

    assert_eq!(feature.typed_into_agent(), Vec::<String>::new());
    assert!(
        !feature
            .agent
            .calls()
            .iter()
            .any(|call| matches!(call, TourAgentCall::Start { .. })),
        "{:?}",
        feature.agent.calls()
    );
    let thread = &threads(&opened)[0];
    assert_eq!(
        thread.hand_off_line.as_deref(),
        Some(
            "The agent does not report its state: look at it first, it may be waiting on a question this task answers"
        )
    );
    let first = opened.review.hand_offs().all()[0].id();
    assert_eq!(
        thread.hand_off_button,
        Some(HandOffButton::SendAnyway(first))
    );

    opened
        .review
        .press_hand_off_button(HandOffButton::SendAnyway(first))
        .unwrap();
    feature.run_work(&mut opened);

    let typed = feature.typed_into_agent();
    let [message] = typed.as_slice() else {
        panic!("{typed:?}");
    };
    assert!(message.contains("Say who the world is"), "{message}");
    assert_eq!(
        opened.review.hand_offs().all()[0].state(),
        &HandOffState::Delivered
    );
    assert_eq!(threads(&opened)[0].hand_off_button, None);
}

/// The app's review saves its own copy while `agent-reply` writes the threads; Send tasks turns
/// queued tasks into hand-offs while the agent answers another task. Nothing is lost either way.
#[test]
fn sending_tasks_while_the_agent_answers_another_loses_no_task_thread_or_answer() {
    let feature = Feature::with_work_in_progress();
    let mut app = task_sent(&feature);
    opened_on_cart(&mut app);
    add_to_tasks(&feature, &mut app, "pub fn total() {}", "Return the total");

    answered_while_the_app_shows(&feature, &mut app, 0, "It is the cart's world now.");
    app.review.tick_file(&file_path("src/cart.rs")).unwrap();
    send_tasks(&feature, &mut app);
    answered_while_the_app_shows(&feature, &mut app, 1, "It returns the sum.");
    app.review.tick_file(&file_path("README.md")).unwrap();

    let mut reopened = feature.reopened();
    assert_eq!(
        said(&threads(&reopened)[0]),
        [
            ("You".to_owned(), "Say who the world is".to_owned()),
            (
                "Your agent".to_owned(),
                "It is the cart's world now.".to_owned()
            ),
        ]
    );
    opened_on_cart(&mut reopened);
    assert_eq!(
        said(&threads(&reopened)[0]),
        [
            ("You".to_owned(), "Return the total".to_owned()),
            ("Your agent".to_owned(), "It returns the sum.".to_owned()),
        ]
    );
    let typed = feature.typed_into_agent();
    assert_eq!(typed.len(), 2, "{typed:?}");
    assert!(typed[1].contains("Task h1"), "{}", typed[1]);
    assert_eq!(reopened.review.queued_tasks(), 0);
    assert_eq!(reopened.review.hand_offs().all().len(), 2);
}

/// `agent-reply` writes the answer on the thread, the running app marks the hand-off, and the
/// agent is idle again.
fn answered_while_the_app_shows(feature: &Feature, app: &mut OpenedReview, nth: usize, body: &str) {
    let home = ThreadHomes::of(&feature.subject, &app.review.state_file());
    let hand_off = app.review.hand_offs().all()[nth].id();
    let state = app.review.state_file().load().unwrap();
    let request = home.agent_reply(state.hand_offs(), hand_off, body).unwrap();
    let done = request.run(&feature.host()).unwrap();
    app.review
        .hand_off_replied(hand_off, done.replied())
        .unwrap();
    feature.agent.set_status("t1", AgentStatus::Idle);
    feature.run_work(app);
}

fn opened_on_cart(opened: &mut OpenedReview) {
    opened.review.go_to_file(&file_path("src/cart.rs"));
}

fn palette(opened: &OpenedReview) -> Vec<&'static str> {
    opened
        .review
        .palette_actions(Build::Local)
        .iter()
        .map(|action| action.label())
        .collect()
}

#[test]
fn a_local_review_gives_no_verdict_or_approve_warning_and_finishes_with_send_tasks() {
    let feature = Feature::with_work_in_progress();
    let mut opened = feature.open();

    assert!(!opened.review.can_approve_or_request_changes());
    assert_eq!(opened.review.approve_warning(), None);
    assert_eq!(
        opened
            .review
            .finish_review_request(ReviewVerdict::Approve, "")
            .err(),
        Some(FinishRefusal::NoPullRequest)
    );
    assert!(!opened.review.can_finish_review(), "no task is queued");
    assert!(!palette(&opened).contains(&"Send tasks"));

    add_to_tasks(&feature, &mut opened, "world", "Say who the world is");

    assert!(opened.review.can_finish_review());
    let offered = palette(&opened);
    assert!(offered.contains(&"Send tasks"), "{offered:?}");
    assert!(!offered.contains(&"Finish review"), "{offered:?}");
    let moment = WindowMoment::default();
    for intent in [Intent::FinishReview, Intent::SendTasks] {
        assert_eq!(opened.review.decide(intent, moment), Effect::SendTasks);
    }
    assert_eq!(
        opened.review.progress().total,
        2,
        "read progress still shows"
    );
    assert_eq!(opened.review.approve_warning(), None);
}

#[test]
fn a_local_reviews_agent_answer_is_not_offered_to_hand_to_the_agent() {
    let feature = Feature::with_work_in_progress();
    drop(task_sent(&feature));
    feature.agent_reply(&["--body", "It is the cart's world now."]);
    let mut reopened = feature.reopened();
    let thread = threads(&reopened).remove(0);
    let answer = thread.thread.comments[1].id.clone();

    let refused = reopened.review.hand_to_agent(&answer);

    assert_eq!(thread.can_hand_to_agent, std::collections::BTreeSet::new());
    assert_eq!(refused, Err(HandToAgentRefused::NotAPullRequest));
}
