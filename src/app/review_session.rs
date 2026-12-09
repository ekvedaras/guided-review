//! The open review on the GPUI side: it owns the `Review`, the rows built from it, and every round trip
//! to the host, the code source and the tour tools. Layouts draw from it and forward the reader's input to it.

use crate::file_path::FilePath;
use crate::findings::FindingId;
use crate::navigation::ServerAnswer;
use crate::open_clock::OpenClock;
use crate::opened_subject::TourRepinner;
use crate::viewer::{FixNote, FixReply, FixTiming, Settings, WhyReply, catch_up_findings};
use std::collections::{HashMap, HashSet};
use std::ops::{ControlFlow, Range};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, Context, EventEmitter, ListAlignment, ListOffset, ListState, Subscription, Task, Window,
    px,
};

use crate::app::components::image_row::ImagePictures;
use crate::app::components::markdown_view::OpenDetails;
use crate::app::components::pr_switcher::PrSwitching;
use crate::app::components::toast_stack::post_toast;
use crate::app::frame_stats::FrameStatsHook;
use crate::app::language_servers::use_language_servers;
use crate::app::page_rows::{PageRows, RowsChange};
use crate::app::review_agent;
use crate::app::sidebar_rows::SidebarRows;
use crate::app::updater::release_install_in_the_way;
use crate::app_folders::AppFolders;
use crate::code_source::CodeSource;
use crate::opened_subject::{OpenedChangeSet, writer_folder};
use crate::viewer::{
    AfterJob, AfterLanding, AgentReplied, AiReviewRefusal, Audience, CloneOffer, CodeHost,
    CommentId, CommentOutcome, CommentPlace, CommentRequest, CommentResult, FindingRefusal,
    FinishResult, HandOffButton, HandOffId, HoveredName, ImageCache, JobOutcome, JobProgress,
    LineLocation, NoteSubject, OldHead, Problem, RefreshBrief, RepinnedTour, ReplacingJob, Review,
    ReviewChange, ReviewToasts, ReviewVerdict, Screen, SendMode, StartedJob, TerminalId, TextBox,
    ThreadAction, ThreadActionResult, ToastTone, TourAgentState, TourAgents, TourRefresher,
    TourReloader, TourSwitcher, WhyAsked, WorkPorts, announcements, land_elsewhere, line_count,
};

const TYPING_SAVE_DEBOUNCE: Duration = Duration::from_millis(500);
/// Rows laid out beyond the visible part, so a fast scroll does not show a blank edge.
const LIST_OVERDRAW: f32 = 300.;
/// The file the Changed on disk scene writes into the staged local review's folder.
#[cfg(feature = "snapshots")]
const CHANGED_ON_DISK_FILE: &str = "later.txt";

/// The two buttons that move a tour on: Re-pin (no AI) and Refresh (the local `claude`).
pub struct TourWork {
    pub repinner: Arc<TourRepinner>,
    pub refresher: Arc<TourRefresher>,
    pub reloader: Arc<TourReloader>,
    pub switcher: Arc<TourSwitcher>,
    pub tour_agents: TourAgents,
}

/// Which re-review the snapshot run draws in the sidebar.
#[cfg(feature = "snapshots")]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StagedReReview {
    Open,
    MarkedDone,
}

/// How long a quitting app waits for the reviewing mark to come off. A thread still running then
/// dies with the process, so the mark may stay on.
const REVIEWING_MARK_OFF_WAIT: Duration = Duration::from_secs(2);

/// Whether closing waits for the reviewing mark to come off: a quit must, as its threads die with it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OnClose {
    WaitForIt,
    LeaveItRunning,
}

pub enum SessionEvent {
    /// A re-pin or a Refresh replaced the review: what the layout keeps about the old one is stale.
    Reopened,
    /// A comment did not go, and its box takes the keys again.
    CommentBoxTakesKeysAgain,
}

/// Every change of the review goes through `change`, which rebuilds the rows and the sidebar and tells the
/// screen's list which rows changed. Frames only draw from those. A change notifies the session's observers.
pub struct ReviewSession {
    review: Review,
    toasts: ReviewToasts,
    rows: PageRows,
    sidebar: SidebarRows,
    tour_agent: TourAgentState,
    /// What the sidebar said before a snapshot scene staged another line.
    #[cfg(feature = "snapshots")]
    tour_agent_before_staging: Option<TourAgentState>,
    /// The guided review a snapshot scene put aside to show the PR in Basic mode.
    #[cfg(feature = "snapshots")]
    guided_before_staging: Option<Review>,
    /// The code source of the PR a snapshot scene put aside to show a local review.
    #[cfg(feature = "snapshots")]
    source_before_staging: Option<Arc<dyn CodeSource>>,
    /// What the host said of the PR, and of how it would merge, before a snapshot scene staged
    /// another title bar.
    #[cfg(feature = "snapshots")]
    pr_status_before_staging: Option<(crate::viewer::PrStatus, Option<crate::viewer::Merging>)>,
    /// The status a title bar scene shows, held over a host read that lands while it is on screen.
    #[cfg(feature = "snapshots")]
    staged_pr_status: Option<(crate::viewer::PrStatus, crate::viewer::Merging)>,
    /// The issues a title bar scene shows, held over a host read that lands while it is on screen.
    #[cfg(feature = "snapshots")]
    staged_related_issues: Vec<(
        crate::viewer::RelatedIssue,
        Option<crate::viewer::IssueDetails>,
    )>,
    /// The author and branches a title bar scene shows, held over a host read that lands while it is on screen.
    #[cfg(feature = "snapshots")]
    staged_pr_origin: Option<crate::viewer::PullRequestOrigin>,
    /// The Refresh a banner scene shows under way.
    #[cfg(feature = "snapshots")]
    staged_refresh: Option<JobProgress>,
    #[cfg(feature = "snapshots")]
    staged_re_review: Option<StagedReReview>,
    #[cfg(feature = "snapshots")]
    is_viewed_wait_staged: bool,
    #[cfg(feature = "snapshots")]
    staged_station: Option<crate::viewer::Station>,
    #[cfg(feature = "snapshots")]
    is_unread_end_staged: bool,
    tour_agent_follow: Option<Task<()>>,
    show_agent: Option<Task<()>>,
    /// The review agent's start, or the look for one an earlier app left running.
    ai_review_start: Option<Task<()>>,
    /// Follows the review agent's status for as long as its run lasts.
    ai_review_follow: Option<Task<()>>,
    /// Ask why questions being typed into the review agent; one message at a time.
    questions_delivery: Option<Task<()>>,
    is_delivering_questions: bool,
    /// Wakes the session when the review's earliest work wanted later falls due.
    work_timer: Option<Task<()>>,
    old_head: Option<OldHead>,
    refresh_brief: RefreshBrief,
    screen_list: ListState,
    host: Arc<dyn CodeHost>,
    source: Arc<dyn CodeSource>,
    tour_work: TourWork,
    image_cache: ImageCache,
    image_pictures: HashMap<FilePath, Rc<ImagePictures>>,
    loading_images: HashSet<FilePath>,
    clone_offer: Option<CloneOffer>,
    typing_save: Option<Task<()>>,
    frame_stats: FrameStatsHook,
    /// Reads the host again when the window comes to the front; `None` while the session is kept
    /// off screen.
    focus_follow: Option<Subscription>,
    open_details: OpenDetails,
    /// The open that showed this session, until its code is coloured.
    open_clock: OpenClock,
    is_coloured: bool,
}

/// Typing only changes a box's height when its line count changes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BoxHeight {
    Same,
    Changed,
}

impl BoxHeight {
    /// The finish body is in the finish dialog, not in the rows.
    fn of(text_box: &TextBox, lines_before: Option<usize>, text: &str) -> Self {
        if *text_box == TextBox::FinishBody || lines_before == Some(line_count(text)) {
            Self::Same
        } else {
            Self::Changed
        }
    }
}

/// What a session works with and reports to, all owned by whoever opens the review.
pub struct SessionWiring {
    pub source: Arc<dyn CodeSource>,
    pub host: Arc<dyn CodeHost>,
    pub tour_work: TourWork,
    pub frame_stats: FrameStatsHook,
}

impl EventEmitter<SessionEvent> for ReviewSession {}

impl ReviewSession {
    pub fn new(
        mut review: Review,
        wiring: SessionWiring,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        if let Some(in_the_way) = release_install_in_the_way() {
            review.raise_problem(Problem::ReleaseInstallInTheWay(in_the_way));
        }
        let folders = cx.global::<PrSwitching>().folders.clone();
        use_language_servers(&mut review, &folders, cx);
        let not_read = AppFolders::xdg().map_or_default(|xdg| folders.files_not_read(&xdg));
        if !not_read.is_empty() {
            review.raise_problem(Problem::FilesNotRead(not_read));
        }
        let SessionWiring {
            source,
            host,
            tour_work,
            frame_stats,
        } = wiring;
        let focus_subscription = Self::follow_window_focus(window, cx);
        let open_details = OpenDetails::default();
        cx.on_app_quit(|this, _| {
            this.save_typing_now();
            this.take_reviewing_mark_off(OnClose::WaitForIt);
            async {}
        })
        .detach();
        cx.on_release(|this, _| this.take_reviewing_mark_off(OnClose::LeaveItRunning))
            .detach();
        let rows = PageRows::of(&review, &open_details);
        let clone_offer = review
            .subject()
            .pull_request()
            .and_then(|pr| CloneOffer::for_source(pr.hosted_repo(), source.as_ref(), &folders));
        let mut session = Self {
            sidebar: SidebarRows::of(&review, &TourAgentState::Unknown),
            tour_agent: TourAgentState::Unknown,
            #[cfg(feature = "snapshots")]
            tour_agent_before_staging: None,
            #[cfg(feature = "snapshots")]
            guided_before_staging: None,
            #[cfg(feature = "snapshots")]
            source_before_staging: None,
            #[cfg(feature = "snapshots")]
            pr_status_before_staging: None,
            #[cfg(feature = "snapshots")]
            staged_pr_status: None,
            #[cfg(feature = "snapshots")]
            staged_related_issues: Vec::new(),
            #[cfg(feature = "snapshots")]
            staged_pr_origin: None,
            #[cfg(feature = "snapshots")]
            staged_refresh: None,
            #[cfg(feature = "snapshots")]
            staged_re_review: None,
            #[cfg(feature = "snapshots")]
            is_viewed_wait_staged: false,
            #[cfg(feature = "snapshots")]
            staged_station: None,
            #[cfg(feature = "snapshots")]
            is_unread_end_staged: false,
            tour_agent_follow: None,
            show_agent: None,
            ai_review_start: None,
            ai_review_follow: None,
            questions_delivery: None,
            is_delivering_questions: false,
            work_timer: None,
            old_head: review.old_head(),
            refresh_brief: review.refresh_brief(),
            screen_list: ListState::new(rows.len(), ListAlignment::Top, px(LIST_OVERDRAW))
                .measure_all(),
            rows,
            review,
            host,
            source,
            tour_work,
            image_cache: ImageCache::in_folders(&folders),
            image_pictures: HashMap::new(),
            loading_images: HashSet::new(),
            clone_offer,
            typing_save: None,
            frame_stats,
            focus_follow: Some(focus_subscription),
            toasts: ReviewToasts::default(),
            open_details,
            open_clock: OpenClock::silent(),
            is_coloured: false,
        };
        session.start_background_work(cx);
        session
    }

    fn follow_window_focus(window: &mut Window, cx: &mut Context<Self>) -> Subscription {
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.review.pull_from_host();
                this.run_due_work(cx);
            }
        })
    }

    /// The open the reviewer waits for, whose last phase is the code coloured. A kept session shown
    /// again has its colours already.
    pub fn timed_by(&mut self, clock: OpenClock) {
        if !self.is_coloured {
            self.open_clock = clock;
        }
    }

    pub fn frame_stats(&self) -> FrameStatsHook {
        self.frame_stats.clone()
    }

    /// A session is kept off screen only when nothing replaces its review or types into its agent,
    /// since those land on the session they started from.
    pub fn can_be_kept(&self) -> bool {
        !self.review.is_delivering_hand_offs()
            && ![
                ReplacingJob::Repin,
                ReplacingJob::Refresh,
                ReplacingJob::Reload,
                ReplacingJob::SwitchToGuided,
                ReplacingJob::MoveToPr,
                ReplacingJob::DropReview,
            ]
            .into_iter()
            .any(|job| self.review.job_is_running(job))
    }

    /// Another review takes the window and this one is kept: what was typed is saved, the reviewing
    /// mark comes off, and no work, timer or agent follow runs until `back_on_screen`. Work already
    /// running lands here all the same.
    pub fn set_aside(&mut self) {
        self.toasts.set_aside();
        self.save_typing_now();
        let removal = self.review.set_aside();
        self.run_reviewing_mark_removal(removal, OnClose::LeaveItRunning);
        self.work_timer = None;
        self.tour_agent_follow = None;
        self.ai_review_follow = None;
        self.show_agent = None;
        self.focus_follow = None;
    }

    /// The kept session is on screen again: it reads the host and the clone again and follows its
    /// agents, as an open does, keeping the code, colours and scroll it had.
    pub fn back_on_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_follow = Some(Self::follow_window_focus(window, cx));
        self.follow_tour_agent(cx);
        self.resume_ai_review(cx);
        self.change(cx, |review| review.back_on_screen());
        for (tone, text) in self.toasts.back_on_screen() {
            post_toast(cx, tone, text);
        }
    }

    /// A toast about this review: shown at once while the review is on screen, else when it is again.
    fn toast(&mut self, cx: &mut App, tone: ToastTone, text: impl Into<String>) {
        if let Some((tone, text)) = self.toasts.route(tone, text) {
            post_toast(cx, tone, text);
        }
    }

    pub fn is_details_open(&self, key: &str) -> bool {
        self.open_details.is_open(key)
    }

    pub fn toggle_details(&mut self, key: &str, cx: &mut Context<Self>) {
        self.open_details.toggle(key);
        self.rebuild_rows(cx);
    }

    /// What the code pane of the Files list reads files from.
    pub fn code_source(&self) -> Arc<dyn CodeSource> {
        Arc::clone(&self.source)
    }

    pub fn review(&self) -> &Review {
        &self.review
    }

    pub fn rows(&self) -> &PageRows {
        &self.rows
    }

    pub fn sidebar(&self) -> &SidebarRows {
        &self.sidebar
    }

    pub fn old_head(&self) -> Option<&OldHead> {
        self.old_head.as_ref()
    }

    pub fn refresh_brief(&self) -> &RefreshBrief {
        &self.refresh_brief
    }

    /// The scroll state of the screen's rows; it follows every rebuild of the rows.
    pub fn screen_list(&self) -> &ListState {
        &self.screen_list
    }

    pub fn is_moving(&self) -> bool {
        self.review.job_is_running(ReplacingJob::MoveToPr)
    }

    pub fn repin_progress(&self) -> JobProgress {
        self.review.job_progress(ReplacingJob::Repin)
    }

    pub fn refresh_progress(&self) -> JobProgress {
        #[cfg(feature = "snapshots")]
        if let Some(staged) = &self.staged_refresh {
            return staged.clone();
        }
        self.review.job_progress(ReplacingJob::Refresh)
    }

    pub fn image_pictures(&self, path: &FilePath) -> Option<Rc<ImagePictures>> {
        self.image_pictures.get(path).cloned()
    }

    pub fn change<T>(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Review) -> T,
    ) -> T {
        self.change_session(cx, |session| change(&mut session.review))
    }

    /// For changes of the review together with what the session keeps beside it for the rows.
    /// A change may make work due, so the due work starts after it.
    fn change_session<T>(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Self) -> T,
    ) -> T {
        self.note_where_the_reader_is();
        let result = change(self);
        self.rebuild_rows(cx);
        self.scroll_to_restored_spot();
        self.run_due_work(cx);
        result
    }

    /// Starts each piece of work the review says is due on a background thread and lands its
    /// outcome back in the review, which may make more due; then sleeps until the next is due.
    fn run_due_work(&mut self, cx: &mut Context<Self>) {
        for work in self.review.due_work(Instant::now()) {
            let (host, source, agents) = (
                Arc::clone(&self.host),
                Arc::clone(&self.source),
                self.tour_work.tour_agents.clone(),
            );
            self.run_off_thread(
                cx,
                move || {
                    work.run(&WorkPorts {
                        host: host.as_ref(),
                        source: source.as_ref(),
                        agents: &agents,
                    })
                },
                |this, outcome, cx| {
                    let after = this.change(cx, |review| review.land(outcome));
                    #[cfg(feature = "snapshots")]
                    {
                        this.keep_staged_pr_status();
                        this.keep_staged_related_issues();
                        this.keep_staged_pr_origin();
                    }
                    match after {
                        AfterLanding::Nothing => {}
                        AfterLanding::TourAgentIs(state) if state.can_retry() => {
                            this.tour_agent = state;
                            this.show_problems(cx);
                        }
                        // Herdr is back: the follow looks again, tells the sidebar what it finds and keeps it up.
                        AfterLanding::FollowNewTourAgent | AfterLanding::TourAgentIs(_) => {
                            this.follow_tour_agent(cx);
                        }
                    }
                },
            )
            .detach();
        }
        self.work_timer = self.review.next_due().map(|due| {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(due.saturating_duration_since(Instant::now()))
                    .await;
                this.update(cx, Self::run_due_work).ok();
            })
        });
    }

    /// The drag selection only changes how rows look, which is read when they are drawn.
    pub fn select_from(&mut self, at: LineLocation, cx: &mut Context<Self>) {
        self.review.begin_selection(at);
        cx.notify();
    }

    /// A click on a line focuses the change it is in.
    pub fn focus_change_of(&mut self, at: &LineLocation, cx: &mut Context<Self>) {
        let Some(row) = self.review.page().row_of_line(at) else {
            return;
        };
        if self.review.focus_change_at_row(row) {
            self.rebuild_rows(cx);
        }
    }

    /// The focus follows the scroll: these rows of the page are in view.
    pub fn follow_scroll(&mut self, visible: Range<usize>, cx: &mut Context<Self>) {
        if self.review.follow_scroll(visible) {
            self.rebuild_rows(cx);
        }
    }

    pub fn extend_selection(&mut self, at: LineLocation, cx: &mut Context<Self>) {
        if self.review.is_selecting() {
            self.review.extend_selection(at);
            cx.notify();
        }
    }

    /// Only the keys move; the rows stay as they are.
    pub fn compose(&mut self, place: CommentPlace, cx: &mut Context<Self>) {
        // Taking the keys is never refused: it changes nothing that is saved.
        self.review.open_box(&TextBox::Draft(place)).ok();
        cx.notify();
    }

    /// A refused or failed save is one of the review's problems, which the rebuilt sidebar shows.
    pub fn leave(&mut self, text_box: &TextBox, cx: &mut Context<Self>) {
        self.change(cx, |review| review.leave(text_box)).ok();
    }

    /// A refused or failed save is one of the review's problems, which the rebuilt sidebar shows.
    pub fn discard(&mut self, text_box: &TextBox, cx: &mut Context<Self>) {
        self.change(cx, |review| review.discard(text_box)).ok();
    }

    pub fn type_in(&mut self, text_box: &TextBox, text: &str, cx: &mut Context<Self>) {
        let lines_before = self.review.text_of(text_box).map(line_count);
        let kept = self.review.type_in(text_box, text);
        self.typed(&kept, BoxHeight::of(text_box, lines_before, text), cx);
    }

    pub fn apply(&mut self, change: ReviewChange, cx: &mut Context<Self>) {
        // A refused or failed tick is one of the review's problems, which the rebuilt sidebar shows.
        self.change(cx, |review| review.apply(change)).ok();
    }

    /// No change of the page, so nothing is drawn again for it.
    pub fn saw_end_of_screen(&mut self) {
        self.review.saw_end_of_screen();
    }

    pub fn dismiss_finding(
        &mut self,
        id: &FindingId,
        cx: &mut Context<Self>,
    ) -> Result<(), FindingRefusal> {
        self.change(cx, |review| review.dismiss_finding(id))
    }

    /// Dismiss in the findings list: each selected finding goes, and a refused one is told back.
    pub fn dismiss_findings(
        &mut self,
        ids: &[FindingId],
        cx: &mut Context<Self>,
    ) -> Vec<(FindingId, FindingRefusal)> {
        self.change(cx, |review| review.dismiss_findings(ids))
            .refused
    }

    /// Restore in the findings list: each dismissed finding is open again, and a refused one is told back.
    pub fn restore_findings(
        &mut self,
        ids: &[FindingId],
        cx: &mut Context<Self>,
    ) -> Vec<(FindingId, FindingRefusal)> {
        self.change(cx, |review| review.restore_findings(ids))
            .refused
    }

    /// Fix, on one finding or in the findings list: the findings go to the tour agent as one message.
    pub fn fix_findings(
        &mut self,
        ids: &[FindingId],
        cx: &mut Context<Self>,
    ) -> Vec<(FindingId, FindingRefusal)> {
        self.change(cx, |review| review.fix_findings(ids)).refused
    }

    pub fn add_to_fixes(
        &mut self,
        ids: &[FindingId],
        cx: &mut Context<Self>,
    ) -> Vec<(FindingId, FindingRefusal)> {
        self.change(cx, |review| review.add_to_fixes(ids)).refused
    }

    pub fn remove_from_fixes(
        &mut self,
        id: &FindingId,
        cx: &mut Context<Self>,
    ) -> Result<(), FindingRefusal> {
        self.change(cx, |review| review.remove_from_fixes(id))
    }

    pub fn fix_with_note(
        &mut self,
        id: &FindingId,
        note: FixNote,
        timing: FixTiming,
        cx: &mut Context<Self>,
    ) -> Result<(), FindingRefusal> {
        self.change(cx, |review| review.fix_with_note(id, note, timing))
    }

    pub fn ask_why(
        &mut self,
        id: &FindingId,
        question: &str,
        cx: &mut Context<Self>,
    ) -> Result<WhyAsked, FindingRefusal> {
        let asked = self.change(cx, |review| review.ask_why(id, question))?;
        if let WhyAsked::ToTourAgent(place) = &asked {
            self.send_comment(place, SendMode::SendNow, Audience::Agent, cx);
        }
        Ok(asked)
    }

    pub fn mark_fixed(
        &mut self,
        id: &FindingId,
        cx: &mut Context<Self>,
    ) -> Result<(), FindingRefusal> {
        self.change(cx, |review| review.mark_fixed(id))
    }

    pub fn send_fixes(&mut self, cx: &mut Context<Self>) -> Vec<(FindingId, FindingRefusal)> {
        self.change(cx, |review| review.send_fixes()).refused
    }

    /// Comment in the findings list: each selected finding goes in as is, as Use as is does.
    pub fn comment_findings(
        &mut self,
        ids: &[FindingId],
        cx: &mut Context<Self>,
    ) -> Vec<(FindingId, FindingRefusal)> {
        let mode = self.review.add_mode();
        let batch = self.change(cx, |review| review.comment_findings(ids, mode));
        for request in batch.done {
            let place = request.place().clone();
            let audience = request.audience();
            self.run_comment_request(&place, request, (mode, audience), cx);
        }
        batch.refused
    }

    pub fn send_comment(
        &mut self,
        place: &CommentPlace,
        mode: SendMode,
        audience: Audience,
        cx: &mut Context<Self>,
    ) {
        let Some(request) = self.review.start_sending(place, mode, audience) else {
            return;
        };
        self.run_comment_request(place, request, (mode, audience), cx);
    }

    /// Use as is on a finding: it goes to Add to review, or Add to tasks in a local review, unread.
    pub fn use_finding_as_is(
        &mut self,
        id: &FindingId,
        cx: &mut Context<Self>,
    ) -> Result<(), FindingRefusal> {
        let mode = self.review.add_mode();
        let request = self.change(cx, |review| review.use_finding_as_is(id, mode))?;
        let place = request.place().clone();
        let audience = request.audience();
        self.run_comment_request(&place, request, (mode, audience), cx);
        Ok(())
    }

    fn run_comment_request(
        &mut self,
        place: &CommentPlace,
        request: CommentRequest,
        (mode, audience): (SendMode, Audience),
        cx: &mut Context<Self>,
    ) {
        let host = Arc::clone(&self.host);
        let state_file = self.review.state_file();
        let place = place.clone();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move { request.run(host.as_ref()) })
                .await;
            let mut outcome = Some(outcome);
            let applied = this.update(cx, |this, cx| {
                if let Some(outcome) = outcome.take() {
                    this.comment_sent(&place, outcome, (mode, audience), cx);
                }
            });
            // The window switched to another PR while this was in flight; the comment is not lost.
            if let (Err(_), Some(outcome)) = (applied, outcome)
                && let Err(error) = land_elsewhere(outcome, &state_file)
            {
                eprintln!("could not save the result of a comment that was sending: {error:#}");
            }
        })
        .detach();
    }

    /// A sent comment says so in a toast: its box goes away, which is easy to miss. A queued one
    /// shows its own note where the box was.
    fn comment_sent(
        &mut self,
        place: &CommentPlace,
        outcome: CommentOutcome,
        (mode, audience): (SendMode, Audience),
        cx: &mut Context<Self>,
    ) {
        let result = self.change(cx, |review| review.apply_comment(outcome));
        if matches!(result, Ok(CommentResult::Sent)) {
            self.toast(cx, ToastTone::Success, sent_note("Comment", mode, audience));
        }
        if self.review.composing() == Some(place) {
            cx.emit(SessionEvent::CommentBoxTakesKeysAgain);
        }
    }

    /// Runs a thread action in the background, then shows the threads as the host has them.
    pub fn act_on_thread(
        &mut self,
        action: ThreadAction,
        on_done: impl FnOnce(&ThreadActionResult, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let note = thread_action_note(&action);
        let request = self.review.thread_action_request(action);
        let host = Arc::clone(&self.host);
        self.run_off_thread(
            cx,
            move || request.run(host.as_ref()),
            move |this, outcome, cx| {
                let result = this.change(cx, |review| review.apply_thread_action(outcome));
                if let (ThreadActionResult::Done, Some(note)) = (&result, note) {
                    this.toast(cx, ToastTone::Success, note);
                }
                on_done(&result, cx);
            },
        )
        .detach();
    }

    /// A local review's finish: the queued tasks go to the agent as the hand-offs deliver them.
    pub fn send_tasks(&mut self, cx: &mut Context<Self>) {
        let queued = self.review.queued_tasks();
        match self.change(cx, |review| review.send_tasks()) {
            Ok(()) if queued > 0 => {
                let tasks = if queued == 1 { "task" } else { "tasks" };
                self.toast(
                    cx,
                    ToastTone::Success,
                    format!("{queued} {tasks} handed to your agent"),
                );
            }
            Ok(()) => {}
            Err(error) => self.toast(
                cx,
                ToastTone::Danger,
                format!("Could not send the tasks: {error:#}"),
            ),
        }
    }

    /// Open PR of a local review: the agent is asked off the UI thread, since herdr is asked first.
    pub fn open_pr(&mut self, cx: &mut Context<Self>) {
        let agents = self.tour_work.tour_agents.clone();
        let subject = self.review.subject().clone();
        self.run_off_thread(
            cx,
            move || agents.ask_to_open_pr(&subject),
            |this, outcome, cx| {
                let (tone, line) = outcome.open_pr_toast();
                this.toast(cx, tone, line);
            },
        )
        .detach();
    }

    /// Rebase of a PR that conflicts with its base: the tour agent is asked off the UI thread, since
    /// herdr is asked first.
    pub fn ask_to_rebase(&mut self, cx: &mut Context<Self>) {
        let agents = self.tour_work.tour_agents.clone();
        let subject = self.review.subject().clone();
        self.run_off_thread(
            cx,
            move || agents.ask_to_rebase(&subject),
            |this, outcome, cx| {
                let (tone, line) = outcome.rebase_toast();
                this.toast(cx, tone, line);
            },
        )
        .detach();
    }

    /// The show-agent key: the tour agent's terminal, or a toast that says why there is none to show,
    /// since a key that does nothing reads as broken.
    pub fn show_tour_agent_by_key(&mut self, cx: &mut Context<Self>) {
        match self.tour_agent.why_none_to_show() {
            None => self.show_tour_agent(cx),
            Some(why) => self.toast(cx, ToastTone::Neutral, why),
        }
    }

    /// Sends the review in the background; `on_done` gets the answer.
    pub fn finish_review(
        &mut self,
        verdict: ReviewVerdict,
        body: &str,
        on_done: impl FnOnce(&FinishResult, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let request = match self.review.finish_review_request(verdict, body) {
            Ok(request) => request,
            Err(refusal) => return on_done(&FinishResult::Refused(refusal), cx),
        };
        let host = Arc::clone(&self.host);
        self.run_off_thread(
            cx,
            move || request.run(host.as_ref()),
            move |this, outcome, cx| {
                let result = this.change(cx, |review| review.apply_finish(outcome));
                if result == FinishResult::Sent {
                    this.toast(cx, ToastTone::Success, finish_note(verdict));
                }
                on_done(&result, cx);
            },
        )
        .detach();
    }

    /// Drop review of a local review whose branch is gone, on the button only.
    pub fn drop_review(&mut self, cx: &mut Context<Self>) {
        self.start_job(ReplacingJob::DropReview, cx);
    }

    /// The move button, in either review.
    pub fn move_to_pr(&mut self, cx: &mut Context<Self>) {
        self.start_job(ReplacingJob::MoveToPr, cx);
    }

    /// Not now: the offer goes for that PR and the local review stays.
    pub fn decline_move(&mut self, cx: &mut Context<Self>) {
        self.change(cx, |review| review.decline_the_move());
        self.show_problems(cx);
    }

    /// Runs only on the button.
    pub fn repin(&mut self, cx: &mut Context<Self>) {
        self.start_job(ReplacingJob::Repin, cx);
    }

    /// Runs only on the reviewer's click; the basic review stays on screen until the guided one is built.
    pub fn switch_to_guided_tour(&mut self, cx: &mut Context<Self>) {
        self.start_job(ReplacingJob::SwitchToGuided, cx);
    }

    pub fn clone_offer(&self) -> Option<&CloneOffer> {
        self.clone_offer.as_ref()
    }

    pub fn pick_clone_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        if let Some(offer) = self.clone_offer.as_mut() {
            offer.pick_folder(folder);
        }
        cx.notify();
    }

    pub fn decline_clone(&mut self, cx: &mut Context<Self>) {
        self.clone_offer = None;
        cx.notify();
    }

    /// Once the clone is saved, the tour is read again on it, so the screen stays where it is.
    pub fn start_clone(&mut self, cx: &mut Context<Self>) {
        let Some(job) = self.clone_offer.as_mut().and_then(CloneOffer::start) else {
            return;
        };
        cx.notify();
        let host = Arc::clone(&self.host);
        self.run_off_thread(
            cx,
            move || job.run(host.as_ref()),
            |this, cloned, cx| match cloned {
                Ok(()) => {
                    this.clone_offer = None;
                    this.reload_tour(cx);
                }
                Err(error) => {
                    if let Some(offer) = this.clone_offer.as_mut() {
                        offer.failed(format!("{error:#}"));
                    }
                    cx.notify();
                }
            },
        )
        .detach();
    }

    /// Runs when `open` names the PR already shown, and after a clone: the tour file is read again
    /// and the screen stays.
    pub fn reload_tour(&mut self, cx: &mut Context<Self>) {
        self.start_job(ReplacingJob::Reload, cx);
    }

    /// The banner's Cancel while the Refresh waits for the tour agent.
    pub fn cancel_refresh(&self) {
        self.review.cancel_refresh();
    }

    /// Runs only on the button: the PR's tour agent rewrites the marked steps.
    pub fn refresh_tour(&mut self, cx: &mut Context<Self>) {
        self.start_job(ReplacingJob::Refresh, cx);
    }

    /// The review says whether the job may start; what it is typing goes to disk first, as the job
    /// reads the state file.
    fn start_job(&mut self, job: ReplacingJob, cx: &mut Context<Self>) {
        self.save_typing_now();
        if let Some(started) = self.change(cx, |review| review.start_job(job)) {
            self.run_job(started, cx);
        }
    }

    fn run_job(&mut self, started: StartedJob, cx: &mut Context<Self>) {
        let folders = self.tour_work.repinner.folders.clone();
        let run: Box<dyn FnOnce() -> JobOutcome + Send> = match started {
            StartedJob::Repin => {
                let (repinner, host) =
                    (Arc::clone(&self.tour_work.repinner), Arc::clone(&self.host));
                Box::new(move || JobOutcome::Repin(repinner.run(host.as_ref())))
            }
            StartedJob::Refresh => self.refresh_reporting_activity(cx),
            StartedJob::Reload => {
                let reloader = Arc::clone(&self.tour_work.reloader);
                Box::new(move || JobOutcome::Reload(reloader.run()))
            }
            StartedJob::SwitchToGuided => {
                let switcher = Arc::clone(&self.tour_work.switcher);
                Box::new(move || JobOutcome::SwitchToGuided(switcher.run()))
            }
            StartedJob::MoveToPr(started) => {
                let mover = crate::open_review::mover_of(&folders, &started.change_set);
                let host = crate::opened_subject::adapter_of(started.offer.pr.host);
                Box::new(move || JobOutcome::MoveToPr(mover.run(&started.offer, host.as_ref())))
            }
            StartedJob::DropReview(change_set) => Box::new(move || {
                JobOutcome::DropReview(OpenedChangeSet::new(&change_set, &folders).drop_review())
            }),
        };
        self.run_off_thread(cx, run, Self::land_job).detach();
    }

    /// What the tour agent is waited for to do shows in the banner, so a long refresh is seen to be working.
    fn refresh_reporting_activity(
        &self,
        cx: &mut Context<Self>,
    ) -> Box<dyn FnOnce() -> JobOutcome + Send> {
        let (activities, mut arrived) = futures::channel::mpsc::unbounded();
        cx.spawn(async move |this, cx| {
            while let Some(activity) = futures::StreamExt::next(&mut arrived).await {
                let shown = this.update(cx, |this, cx| {
                    this.review.job_did(ReplacingJob::Refresh, activity);
                    cx.notify();
                });
                if shown.is_err() {
                    break;
                }
            }
        })
        .detach();
        let refresher = Arc::clone(&self.tour_work.refresher);
        let cancel = self.review.refresh_cancel();
        Box::new(move || {
            JobOutcome::Refresh(refresher.run(&cancel, &mut |activity| {
                activities.unbounded_send(activity).ok();
            }))
        })
    }

    fn land_job(&mut self, outcome: JobOutcome, cx: &mut Context<Self>) {
        let switching = cx.global::<PrSwitching>().clone();
        match self.change(cx, |review| review.land_job(outcome)) {
            AfterJob::Nothing | AfterJob::Stays { toast: None } => {}
            AfterJob::Stays { toast: Some(toast) } => self.toast(cx, ToastTone::Danger, toast),
            AfterJob::Reopen {
                replacement,
                screen,
            } => self.reopen_on(*replacement, &screen, cx),
            AfterJob::ShowPr { moved_away, pr } => {
                switching.active.update(cx, |active, cx| {
                    active.moved_away(&moved_away);
                    cx.notify();
                });
                (switching.show)(pr.into());
            }
            AfterJob::DropAndReopen(local) => {
                (switching.dropped)(local);
                (switching.reopen)();
            }
            AfterJob::Dropped(subject) => (switching.dropped)(subject),
        }
        if let Some(due) = self.review.due_job() {
            self.run_job(due, cx);
        }
    }

    /// Runs `request` on a background thread, then hands its outcome to `apply` on the UI thread.
    /// Dropping the returned task cancels the apply.
    fn run_off_thread<Outcome: Send + 'static>(
        &self,
        cx: &mut Context<Self>,
        request: impl FnOnce() -> Outcome + Send + 'static,
        apply: impl FnOnce(&mut Self, Outcome, &mut Context<Self>) + 'static,
    ) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move { request() })
                .await;
            this.update(cx, |this, cx| apply(this, outcome, cx)).ok();
        })
    }

    /// A name hovered in a diff line is read and parsed off the UI thread; its card reads
    /// `Loading` until it lands.
    pub fn look_up_name(&mut self, hovered: &HoveredName, cx: &mut Context<Self>) {
        let Some(work) = self.review.look_up_name(hovered) else {
            return;
        };
        let source = Arc::clone(&self.source);
        let (waits, mut arrived) = futures::channel::mpsc::unbounded();
        cx.spawn(async move |this, cx| {
            while let Some(waiting) = futures::StreamExt::next(&mut arrived).await {
                this.update(cx, |this, cx| {
                    this.review.name_waiting(waiting);
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
        self.run_off_thread(
            cx,
            move || {
                work.run_reporting(source.as_ref(), &|waiting| {
                    // The reader ends when the lookup does, so a send that fails has nobody to tell.
                    waits.unbounded_send(waiting).ok();
                })
            },
            |this, outcome, cx| {
                this.review.name_looked_up(outcome);
                cx.notify();
            },
        )
        .detach();
    }

    /// The reviewer's answer to the card's question: kept in `config.toml`, then the name is asked
    /// again, this time of whoever may answer it.
    pub fn answer_language_servers(
        &mut self,
        hovered: &HoveredName,
        answer: ServerAnswer,
        cx: &mut Context<Self>,
    ) {
        let Some(codebase) = self.review.answer_language_servers(answer) else {
            return;
        };
        let folders = cx.global::<PrSwitching>().folders.clone();
        if let Err(error) = Settings::remember_language_servers(&folders, &codebase, answer) {
            self.toast(
                cx,
                ToastTone::Danger,
                format!("Could not keep your answer in config.toml: {error:#}"),
            );
        }
        self.look_up_name(hovered, cx);
        cx.notify();
    }

    /// GPUI's splice moves the view to the top of a replaced row; a reply box opening on a long thread
    /// would throw the reader to the thread's start. The view stays where it was in that row instead.
    fn splice_keeping_place(&self, old: Range<usize>, new_count: usize) {
        let top = self.screen_list.logical_scroll_top();
        self.screen_list.splice(old.clone(), new_count);
        // gpui measures every row only after a reset; spliced rows would count as 0 px until drawn,
        // so the scrollbar thumb shrank while the reader scrolled down past them. Rows already
        // measured are not measured again.
        self.screen_list.clone().measure_all();
        if old.contains(&top.item_ix) && new_count > 0 {
            self.screen_list.scroll_to(ListOffset {
                item_ix: top.item_ix.min(old.start + new_count - 1),
                offset_in_item: top.offset_in_item,
            });
        }
    }

    /// The review keeps this for Back, which only the list can say.
    fn note_where_the_reader_is(&mut self) {
        let top = self.screen_list.logical_scroll_top();
        self.review.note_scroll_top(top.item_ix);
    }

    /// After Back or Forward: to the code the reader was on, which may have moved since.
    fn scroll_to_restored_spot(&mut self) {
        if let Some(row) = self.review.take_row_to_scroll_to() {
            self.screen_list.scroll_to(ListOffset {
                item_ix: row,
                offset_in_item: px(0.),
            });
        }
    }

    fn rebuild_rows(&mut self, cx: &mut Context<Self>) {
        let started = Instant::now();
        let rows = PageRows::of(&self.review, &self.open_details);
        match rows.change_from(&self.rows) {
            RowsChange::OtherScreen => self.screen_list.reset(rows.len()),
            RowsChange::Spliced { old, new_count } => self.splice_keeping_place(old, new_count),
            RowsChange::Unchanged => {}
        }
        self.rows = rows;
        #[cfg(feature = "snapshots")]
        if self.is_unread_end_staged {
            self.draw_unread_end();
        }
        self.show_sidebar(cx);
        self.old_head = self.review.old_head();
        self.refresh_brief = self.review.refresh_brief();
        if self.rows.has_pictures_waiting() {
            self.load_images(cx);
        }
        self.frame_stats
            .rows_rebuilt(self.rows.len(), started.elapsed());
        cx.notify();
    }

    /// Typing only redraws; the rows are built again when a box got a line more or less.
    /// Text the review did not keep is named by the review's problems, which the sidebar shows.
    fn typed(&mut self, kept: &anyhow::Result<()>, height: BoxHeight, cx: &mut Context<Self>) {
        self.save_typing_soon(cx);
        if height == BoxHeight::Changed {
            self.rebuild_rows(cx);
        } else if kept.is_err() {
            self.show_problems(cx);
        } else {
            cx.notify();
        }
    }

    /// A name's card as a lookup would have filled it, for a snapshot scene.
    #[cfg(feature = "snapshots")]
    pub fn stage_name_card(
        &mut self,
        hovered: &HoveredName,
        lookup: crate::navigation::Lookup,
        files: &[(FilePath, String)],
        cx: &mut Context<Self>,
    ) {
        self.review.stage_looked_up_name(hovered, lookup, files);
        cx.notify();
    }

    /// Draws one station as given, until it is staged back to `None`: nothing in the review changes.
    #[cfg(feature = "snapshots")]
    pub fn stage_station(
        &mut self,
        station: Option<crate::viewer::Station>,
        cx: &mut Context<Self>,
    ) {
        self.staged_station = station;
        self.sidebar = self.sidebar_rows();
        cx.notify();
    }

    /// Shows the open screen and the sidebar as if every step were read, without ticking anything,
    /// so no viewed mark goes to the host. The next rebuild of the rows undoes it.
    #[cfg(feature = "snapshots")]
    pub fn stage_all_read(&mut self, cx: &mut Context<Self>) {
        use crate::viewer::{Station, StationHealth, StationKind};

        let total = self.sidebar.progress.total;
        self.sidebar.progress.read = total;
        for step in &mut self.sidebar.steps {
            step.is_ticked = true;
        }
        let not_sent = self
            .sidebar
            .stations
            .get(StationKind::YourReview)
            .is_some_and(|station| station.state == "not sent yet");
        if not_sent {
            self.sidebar.stations.stage(Station::new(
                StationKind::YourReview,
                StationHealth::Waiting,
                "ready to send",
            ));
        }
        self.rows.stage_all_read(total, &self.open_details);
        self.screen_list.reset(self.rows.len());
        cx.notify();
    }

    /// The host station as it stands while viewed marks wait to go through, drawn only: nothing is
    /// ticked, so no mark goes to the host.
    #[cfg(feature = "snapshots")]
    pub fn stage_viewed_wait(&mut self, is_staged: bool, cx: &mut Context<Self>) {
        self.is_viewed_wait_staged = is_staged;
        self.sidebar = self.sidebar_rows();
        cx.notify();
    }

    /// The sidebar of a re-review of someone else's PR that others reviewed too, drawn only: nothing
    /// is asked of the host, so no 👀 goes on or off. The next rebuild of the rows undoes it.
    #[cfg(feature = "snapshots")]
    pub fn stage_re_review(&mut self, stage: StagedReReview, cx: &mut Context<Self>) {
        self.staged_re_review = Some(stage);
        self.sidebar = self.sidebar_rows();
        cx.notify();
    }

    #[cfg(feature = "snapshots")]
    fn draw_re_review(&self, stage: StagedReReview, sidebar: &mut SidebarRows) {
        use crate::app::components::finish_review::Finishing;
        use crate::app::sidebar_rows::{SidebarFinish, SidebarReviews, SidebarYourReview};
        use crate::viewer::{
            ReviewerKind, ReviewerLine, ReviewerStatus, StanceAge, Station, StationHealth,
            StationKind,
        };

        let is_marked_done = stage == StagedReReview::MarkedDone;
        let reviewer = |name: &str, kind, status, age| ReviewerLine {
            name: name.into(),
            avatar_url: None,
            kind,
            status,
            age,
            is_viewer: false,
        };
        sidebar.reviews = Arc::new(SidebarReviews {
            yours: Some(SidebarYourReview {
                title: "You approved".into(),
                since: if is_marked_done {
                    "Last review 2026-11-18 · new commits checked"
                } else {
                    "Last review 2026-11-18"
                }
                .into(),
                body: "Reads well. One naming nit inline, nothing blocking.".into(),
                is_body_long: false,
                status: ReviewerStatus::Approved,
                age: StanceAge::BeforeNewCommits,
                is_marked_done,
                avatar_url: self
                    .review
                    .pr_author()
                    .and_then(|author| author.avatar_url.as_deref())
                    .map(|url| url.to_owned().into()),
            }),
            others: vec![
                reviewer(
                    "alice",
                    ReviewerKind::Person,
                    ReviewerStatus::ChangesRequested,
                    StanceAge::Current,
                ),
                reviewer(
                    "bob",
                    ReviewerKind::Person,
                    ReviewerStatus::Approved,
                    StanceAge::BeforeNewCommits,
                ),
                reviewer(
                    "carol",
                    ReviewerKind::Person,
                    ReviewerStatus::Commented,
                    StanceAge::Current,
                ),
                reviewer(
                    "backend",
                    ReviewerKind::Team,
                    ReviewerStatus::Waiting,
                    StanceAge::Current,
                ),
            ],
        });
        sidebar.finish = SidebarFinish {
            has_last_review: true,
            can_mark_done: !is_marked_done,
            is_marked_done,
        };
        sidebar.finishing = Finishing::AnyVerdict;
        sidebar.stations.stage(if is_marked_done {
            Station::new(StationKind::YourReview, StationHealth::Done, "marked done")
        } else {
            Station::new(
                StationKind::YourReview,
                StationHealth::Waiting,
                "new commits",
            )
        });
    }

    /// The last screen as it ends when steps were passed unread, without ticking anything, so no
    /// viewed mark goes to the host. The next rebuild of the rows undoes it.
    #[cfg(feature = "snapshots")]
    pub fn stage_unread_end(&mut self, cx: &mut Context<Self>) {
        self.is_unread_end_staged = true;
        self.draw_unread_end();
        self.screen_list.reset(self.rows.len());
        cx.notify();
    }

    #[cfg(feature = "snapshots")]
    fn draw_unread_end(&mut self) {
        let progress = self.review.progress();
        self.rows.stage_unread_end(
            &self.review.tour_lead(),
            progress.total - progress.read,
            &self.open_details,
        );
    }

    /// The title bar as the host would have it say `status`; `unstage_pr_status` puts back what was read.
    #[cfg(feature = "snapshots")]
    pub fn stage_pr_status(
        &mut self,
        status: crate::viewer::PrStatus,
        merging: crate::viewer::Merging,
        cx: &mut Context<Self>,
    ) {
        if self.pr_status_before_staging.is_none() {
            self.pr_status_before_staging = self
                .review
                .pr_status()
                .map(|before| (before, self.review.merging()));
        }
        self.review.pr_status_is(status.clone());
        self.review.pr_merging_is(merging);
        self.staged_pr_status = Some((status, merging));
        cx.notify();
    }

    /// The title bar as the host would have it name `issues`; `unstage_related_issues` takes them off.
    #[cfg(feature = "snapshots")]
    pub fn stage_related_issues(
        &mut self,
        issues: Vec<(
            crate::viewer::RelatedIssue,
            Option<crate::viewer::IssueDetails>,
        )>,
        cx: &mut Context<Self>,
    ) {
        self.review.stage_related_issues(issues.clone());
        self.staged_related_issues = issues;
        cx.notify();
    }

    /// The title bar as the host would have it name `origin`; `unstage_pr_origin` takes it off.
    #[cfg(feature = "snapshots")]
    pub fn stage_pr_origin(
        &mut self,
        origin: crate::viewer::PullRequestOrigin,
        cx: &mut Context<Self>,
    ) {
        self.review.stage_pr_origin(Some(origin.clone()));
        self.staged_pr_origin = Some(origin);
        cx.notify();
    }

    #[cfg(feature = "snapshots")]
    fn keep_staged_pr_origin(&mut self) {
        if let Some(origin) = self.staged_pr_origin.clone() {
            self.review.stage_pr_origin(Some(origin));
        }
    }

    #[cfg(feature = "snapshots")]
    pub fn unstage_pr_origin(&mut self, cx: &mut Context<Self>) {
        self.staged_pr_origin = None;
        self.review.stage_pr_origin(None);
        cx.notify();
    }

    #[cfg(feature = "snapshots")]
    fn keep_staged_related_issues(&mut self) {
        if !self.staged_related_issues.is_empty() {
            self.review
                .stage_related_issues(self.staged_related_issues.clone());
        }
    }

    #[cfg(feature = "snapshots")]
    pub fn unstage_related_issues(&mut self, cx: &mut Context<Self>) {
        self.staged_related_issues.clear();
        self.review.unstage_related_issues();
        cx.notify();
    }

    #[cfg(feature = "snapshots")]
    fn keep_staged_pr_status(&mut self) {
        if let Some((status, merging)) = self.staged_pr_status.clone() {
            self.review.pr_status_is(status);
            self.review.pr_merging_is(merging);
        }
    }

    /// With no status read before, the staged one stays: the title bar scenes come last.
    #[cfg(feature = "snapshots")]
    pub fn unstage_pr_status(&mut self, cx: &mut Context<Self>) {
        self.staged_pr_status = None;
        if let Some((status, merging)) = self.pr_status_before_staging.take() {
            self.review.pr_status_is(status);
            if let Some(merging) = merging {
                self.review.pr_merging_is(merging);
            }
        }
        cx.notify();
    }

    /// The PR opened in Basic mode in place of its guided tour, which `unstage_basic` puts back.
    #[cfg(feature = "snapshots")]
    pub fn stage_basic(&mut self, cx: &mut Context<Self>) {
        let Ok(basic) = Review::open_basic(
            self.review.basic_tour_of_same_pin(),
            self.source.as_ref(),
            self.review.state_file(),
            crate::viewer::HostCapabilities::of(self.host.as_ref()),
        ) else {
            return;
        };
        let guided = std::mem::replace(&mut self.review, basic);
        self.guided_before_staging.get_or_insert(guided);
        self.swapped_review(cx);
    }

    /// The PR in Basic mode with its first two files read. The ticks go into the state file before
    /// the review opens on it, so no viewed mark is wished for and nothing reaches the host.
    #[cfg(feature = "snapshots")]
    pub fn stage_basic_read(&mut self, cx: &mut Context<Self>) {
        let Ok(probe) = Review::open_basic(
            self.review.basic_tour_of_same_pin(),
            self.source.as_ref(),
            self.review.state_file(),
            crate::viewer::HostCapabilities::of(self.host.as_ref()),
        ) else {
            return;
        };
        let head = probe.head().clone();
        let read: Vec<FilePath> = probe
            .overview_page()
            .files
            .into_iter()
            .take(2)
            .map(|file| file.path)
            .collect();
        let state_file = probe.state_file();
        if state_file
            .update(|state| {
                for path in &read {
                    state.tick_file(path, &head);
                }
            })
            .is_err()
        {
            return;
        }
        self.stage_basic(cx);
    }

    /// The PR in Basic mode with its guided tour ready: the banner in the page header and the sidebar.
    #[cfg(feature = "snapshots")]
    pub fn stage_basic_guided_ready(&mut self, cx: &mut Context<Self>) {
        self.stage_basic(cx);
        self.change(cx, |review| {
            review.guided_tour_is(crate::viewer::GuidedTourProgress::Ready);
        });
    }

    /// The PR in Basic mode while its guided tour is written: the stage, the agent's last line and one
    /// Show agent in the sidebar.
    #[cfg(feature = "snapshots")]
    pub fn stage_basic_guided_writing(&mut self, cx: &mut Context<Self>) {
        self.stage_basic_guided_writing_with(
            vec![
                String::new(),
                "⏺ Reading src/orders.rs".to_owned(),
                "⏺ Writing the tour: 4 steps, one diagram".to_owned(),
            ],
            cx,
        );
    }

    /// The same, before the agent printed a step: the Tour card is its head alone.
    #[cfg(feature = "snapshots")]
    pub fn stage_basic_guided_writing_no_step(&mut self, cx: &mut Context<Self>) {
        self.stage_basic_guided_writing_with(vec!["✶ Pondering… (3s)".to_owned()], cx);
    }

    #[cfg(feature = "snapshots")]
    fn stage_basic_guided_writing_with(&mut self, screen: Vec<String>, cx: &mut Context<Self>) {
        self.stage_basic(cx);
        let terminal = TerminalId::new("t11");
        let before = std::mem::replace(
            &mut self.tour_agent,
            TourAgentState::Agent {
                terminal,
                status: crate::viewer::AgentStatus::Working,
            },
        );
        self.tour_agent_before_staging.get_or_insert(before);
        self.change(cx, |review| {
            let mut writing = crate::viewer::TourWriting::starting();
            writing.status_is(crate::viewer::AgentStatus::Working);
            writing.screen_is(screen);
            review.guided_tour_is(crate::viewer::GuidedTourProgress::Writing(writing));
        });
    }

    /// The local review of the throwaway clone on disk, as `open <folder>` leaves it, so the switcher
    /// lists it; the review on screen stays.
    #[cfg(feature = "snapshots")]
    pub fn stage_local_review_on_disk(cx: &App) {
        let folders = cx.global::<PrSwitching>().folders.clone();
        let made = crate::app::snapshots::local_repo_in(folders.home()).and_then(|folder| {
            let change_set = OpenedChangeSet::change_set_at(&folder)?;
            let subject = crate::review_subject::ReviewSubject::from(change_set);
            crate::open_review::open_review(&subject, &folder, &folders).map(drop)
        });
        if let Err(error) = made {
            eprintln!("could not stage a local review on disk: {error:#}");
        }
    }

    /// A local review of a throwaway clone in place of the PR: one commit ahead of `main`, a changed
    /// README and cart, and a note git does not know yet. `unstage_basic` puts the PR back.
    #[cfg(feature = "snapshots")]
    pub fn stage_local(&mut self, cx: &mut Context<Self>) {
        self.stage_local_then(cx, |_| Ok(()));
    }

    /// The local review with a task on the README's new line that its agent answered, kept in the
    /// review's state file as Send now and `agent-reply` keep it, and a task on the README added to
    /// tasks, waiting for Send tasks.
    #[cfg(feature = "snapshots")]
    pub fn stage_local_with_task(&mut self, cx: &mut Context<Self>) {
        let folders = cx.global::<PrSwitching>().folders.clone();
        let staged = crate::app::snapshots::local_repo_in(folders.home()).and_then(|folder| {
            let change_set = OpenedChangeSet::change_set_at(&folder)?;
            let subject = crate::review_subject::ReviewSubject::from(change_set);
            let opened = crate::open_review::open_review(&subject, &folder, &folders)?;
            let head = opened.review.head().clone();
            let store = crate::viewer::LocalThreadStore::in_file(opened.review.state_file());
            let line = crate::line_number::LineNumber::try_from(3_u32)?;
            let at = LineLocation {
                path: FilePath::new("README.md")?,
                side: crate::viewer::Side::Head,
                line,
            };
            let place = CommentPlace::Lines {
                start: at.clone(),
                end: at,
            };
            crate::viewer::stage_answered_task(
                &store,
                &place,
                &head,
                (
                    "Say that tax is added on top, so nobody reads the total as the price.",
                    "Done: the README now says the total is before tax, and `tax` names the rate.",
                ),
            )?;
            crate::viewer::stage_queued_task(
                &store,
                &CommentPlace::File(FilePath::new("README.md")?),
                &head,
                "Add a line on how to run the shop's tests.",
            )
        });
        if let Err(error) = staged {
            eprintln!("could not stage a task in the local review: {error:#}");
        }
        self.stage_local(cx);
    }

    /// The local review with a task held back from an agent that does not report its state, which offers
    /// Send anyway.
    #[cfg(feature = "snapshots")]
    pub fn stage_local_with_held_back_task(&mut self, cx: &mut Context<Self>) {
        let folders = cx.global::<PrSwitching>().folders.clone();
        let staged = crate::app::snapshots::local_repo_in(folders.home()).and_then(|folder| {
            let change_set = OpenedChangeSet::change_set_at(&folder)?;
            let subject = crate::review_subject::ReviewSubject::from(change_set);
            let opened = crate::open_review::open_review(&subject, &folder, &folders)?;
            let head = opened.review.head().clone();
            let at = LineLocation {
                path: FilePath::new("README.md")?,
                side: crate::viewer::Side::Head,
                line: crate::line_number::LineNumber::try_from(3_u32)?,
            };
            crate::viewer::stage_held_back_task(
                &crate::viewer::LocalThreadStore::in_file(opened.review.state_file()),
                &CommentPlace::Lines {
                    start: at.clone(),
                    end: at,
                },
                &head,
                "Name the currency next to every price in the README.",
            )
        });
        if let Err(error) = staged {
            eprintln!("could not stage a held back task in the local review: {error:#}");
        }
        self.stage_local(cx);
    }

    /// The local review whose branch has an open PR, so its sidebar offers Move to the PR. Looking for
    /// the PR on the host would answer nothing for the sample repo, so the answer is given here.
    #[cfg(feature = "snapshots")]
    pub fn stage_local_move_offer(&mut self, cx: &mut Context<Self>) {
        self.stage_local(cx);
        let Ok(pr) = "https://github.com/acme/shop/pull/7".parse() else {
            return;
        };
        self.change(cx, |review| {
            review.pull_of_branch_is(Some(crate::viewer::PullOfBranch {
                pr,
                title: "Add the cart".to_owned(),
            }));
        });
    }

    /// The local review with a file written in its folder after it opened, so its look at the folder
    /// says Changed on disk. `unstage_local_changed_on_disk` takes the file away again.
    #[cfg(feature = "snapshots")]
    pub fn stage_local_changed_on_disk(&mut self, cx: &mut Context<Self>) {
        self.stage_local_then(cx, |folder| {
            Ok(std::fs::write(
                folder.join(CHANGED_ON_DISK_FILE),
                "written after the snapshot\n",
            )?)
        });
    }

    #[cfg(feature = "snapshots")]
    pub fn unstage_local_changed_on_disk(&mut self, cx: &mut Context<Self>) {
        let folders = cx.global::<PrSwitching>().folders.clone();
        if let Ok(folder) = crate::app::snapshots::local_repo_in(folders.home()) {
            // Only a later scene of the same run could see it.
            std::fs::remove_file(folder.join(CHANGED_ON_DISK_FILE)).ok();
        }
        self.unstage_basic(cx);
    }

    #[cfg(feature = "snapshots")]
    fn stage_local_then(
        &mut self,
        cx: &mut Context<Self>,
        after_open: impl FnOnce(&std::path::Path) -> anyhow::Result<()>,
    ) {
        let folders = cx.global::<PrSwitching>().folders.clone();
        let opened = crate::app::snapshots::local_repo_in(folders.home()).and_then(|folder| {
            let change_set = OpenedChangeSet::change_set_at(&folder)?;
            let subject = crate::review_subject::ReviewSubject::from(change_set);
            let opened = crate::open_review::open_review(&subject, &folder, &folders)?;
            after_open(&folder)?;
            Ok(opened)
        });
        let opened = match opened {
            Ok(opened) => opened,
            Err(error) => {
                eprintln!("could not stage a local review: {error:#}");
                return;
            }
        };
        let pr_review = std::mem::replace(&mut self.review, opened.review);
        self.guided_before_staging.get_or_insert(pr_review);
        let pr_source = std::mem::replace(&mut self.source, opened.source);
        self.source_before_staging.get_or_insert(pr_source);
        self.swapped_review(cx);
    }

    #[cfg(feature = "snapshots")]
    pub fn unstage_basic(&mut self, cx: &mut Context<Self>) {
        if let Some(before) = self.tour_agent_before_staging.take() {
            self.tour_agent = before;
        }
        if let Some(source) = self.source_before_staging.take() {
            self.source = source;
        }
        if let Some(guided) = self.guided_before_staging.take() {
            self.review = guided;
            self.swapped_review(cx);
        }
    }

    #[cfg(feature = "snapshots")]
    fn swapped_review(&mut self, cx: &mut Context<Self>) {
        self.image_pictures.clear();
        self.loading_images.clear();
        self.rows = PageRows::none();
        self.change(cx, |_| {});
        cx.emit(SessionEvent::Reopened);
        self.start_background_work(cx);
    }

    /// Three reads that fail the way a host outage fails them, through the review's own path.
    #[cfg(feature = "snapshots")]
    pub fn stage_outage(&mut self, cx: &mut Context<Self>) {
        use crate::viewer::{HostError, OutageCause, Read};

        let outage = HostError::NotAnswering(
            crate::pull_request::HostSite::GitHub,
            OutageCause::ServerError(503),
        );
        self.review.could_not_read(Read::PrHead, &outage);
        self.review.could_not_read(Read::PrDescription, &outage);
        self.review.threads_not_read(&outage);
        self.show_problems(cx);
    }

    #[cfg(feature = "snapshots")]
    pub fn unstage_outage(&mut self, cx: &mut Context<Self>) {
        self.review
            .clear_problem(crate::viewer::ProblemKind::HostNotAnswering);
        self.show_problems(cx);
    }

    #[cfg(feature = "snapshots")]
    pub fn unstage(&mut self, cx: &mut Context<Self>) {
        self.staged_re_review = None;
        self.is_unread_end_staged = false;
        self.screen_list.reset(0);
        self.rows = PageRows::none();
        self.rebuild_rows(cx);
    }

    /// A refresh under way on a tour with many new pieces, as the banner shows it mid-run.
    #[cfg(feature = "snapshots")]
    pub fn stage_refresh_running(&mut self, cx: &mut Context<Self>) {
        self.refresh_brief = RefreshBrief {
            stale_steps: vec![crate::viewer::StaleStep {
                id: "staged".into(),
                title: "Staged step".to_owned(),
            }],
            unplaced_new_pieces: Vec::new(),
            new_or_changed_pieces: 48,
            pieces: 157,
        };
        self.staged_refresh = Some(JobProgress::Running {
            activity: Some("Read app/Pricing.php".into()),
        });
        cx.notify();
    }

    #[cfg(feature = "snapshots")]
    pub fn unstage_refresh_running(&mut self, cx: &mut Context<Self>) {
        self.refresh_brief = self.review.refresh_brief();
        self.staged_refresh = None;
        cx.notify();
    }

    /// Shows herdr running but failing in the sidebar, as it did when its registry writer stopped.
    #[cfg(feature = "snapshots")]
    pub fn stage_agent_link_off(&mut self, cx: &mut Context<Self>) {
        let off = TourAgentState::LinkOff(crate::viewer::AgentLinkOff::HerdrFailed(
            "cannot save terminals: registry writer stopped".to_owned(),
        ));
        let before = std::mem::replace(&mut self.tour_agent, off);
        self.tour_agent_before_staging.get_or_insert(before);
        self.show_problems(cx);
    }

    #[cfg(feature = "snapshots")]
    pub fn unstage_agent_link_off(&mut self, cx: &mut Context<Self>) {
        if let Some(before) = self.tour_agent_before_staging.take() {
            self.tour_agent = before;
            self.show_problems(cx);
        }
    }

    pub fn switch_failed(&mut self, reason: String, cx: &mut Context<Self>) {
        self.review.switch_failed(reason);
        self.show_problems(cx);
    }

    fn show_problems(&mut self, cx: &mut Context<Self>) {
        self.show_sidebar(cx);
        cx.notify();
    }

    /// The sidebar lists what went wrong in small red lines far from where the reader acted, so a
    /// problem that was not there before is also a toast that stays until dismissed.
    fn show_sidebar(&mut self, cx: &mut Context<Self>) {
        if let Err(error) = self.review.time_viewed_wait(std::time::SystemTime::now()) {
            // A save that fails is named by the review's problems; the time is still shown.
            eprintln!("could not keep when viewed marks started to wait: {error:#}");
        }
        let sidebar = self.sidebar_rows();
        let before: Vec<Problem> = self
            .sidebar
            .problems
            .iter()
            .map(|shown| shown.problem.clone())
            .collect();
        let after: Vec<Problem> = sidebar
            .problems
            .iter()
            .map(|shown| shown.problem.clone())
            .collect();
        for announcement in announcements(&before, &after) {
            self.toast(cx, announcement.tone, announcement.text);
        }
        self.sidebar = sidebar;
    }

    /// The review a job built takes the place of the one shown, on `screen`.
    fn reopen_on(&mut self, repinned: RepinnedTour, screen: &Screen, cx: &mut Context<Self>) {
        self.save_typing_now();
        let replaced = std::mem::replace(&mut self.review, repinned.review);
        self.review.carry_on_from(replaced);
        self.source = repinned.source;
        self.image_pictures.clear();
        self.loading_images.clear();
        self.rows = PageRows::none();
        self.change(cx, |review| review.resume_on(screen));
        cx.emit(SessionEvent::Reopened);
        self.start_background_work(cx);
    }

    /// What a freshly opened review needs: the step shows plain code at once, the colours and
    /// the context lines follow from the background, then the PR head, viewed marks and threads.
    fn start_background_work(&mut self, cx: &mut Context<Self>) {
        let highlights = self.review.highlight_request();
        let files_at_head = self.review.files_at_head_request();
        let source = Arc::clone(&self.source);
        self.run_off_thread(
            cx,
            move || {
                (
                    files_at_head.read(source.as_ref()),
                    highlights.compute(source.as_ref()),
                )
            },
            |this, (files_at_head, highlights), cx| {
                this.frame_stats.code_arrived();
                this.is_coloured = true;
                std::mem::take(&mut this.open_clock).phase("code coloured");
                this.change(cx, |review| {
                    review.set_files_at_head(files_at_head);
                    review.display_options_mut().set_highlights(highlights);
                });
            },
        )
        .detach();
        self.follow_tour_agent(cx);
        self.resume_ai_review(cx);
        self.review.pull_from_host();
        self.run_due_work(cx);
    }

    /// Run AI review, Run again and Try again: the review takes the asking, and the review agent starts where
    /// `ReviewPlace` says, off the UI thread as it runs `git` and `hc`.
    pub fn run_ai_review(&mut self, cx: &mut Context<Self>) -> Result<(), AiReviewRefusal> {
        self.change(cx, |review| review.ask_to_run_ai_review())?;
        // The agent of an earlier run ends when the new one starts, which its follow must not take for
        // the end of the new run.
        self.ai_review_follow = None;
        let agents = review_agent::agents_of(cx.global::<PrSwitching>());
        let tour_agents = self.tour_work.tour_agents.clone();
        let folders = cx.global::<PrSwitching>().folders.clone();
        let (subject, head) = (self.review.subject().clone(), self.review.head().clone());
        self.ai_review_start = Some(self.run_off_thread(
            cx,
            move || {
                let repo = writer_folder(&subject, &folders);
                let tour_agent_folder = tour_agents.working_folder_of(&subject);
                agents.start(
                    &subject,
                    tour_agent_folder.as_deref(),
                    &repo,
                    &head,
                    &subject,
                )
            },
            |this, started, cx| {
                let has_started = started.is_ok();
                this.change(cx, |review| review.ai_review_agent_started(started));
                if has_started {
                    this.follow_ai_review(cx);
                }
            },
        ));
        Ok(())
    }

    /// After a restart, or a review opened again: a review agent still alive for the subject is the run.
    fn resume_ai_review(&mut self, cx: &mut Context<Self>) {
        let agents = review_agent::agents_of(cx.global::<PrSwitching>());
        let subject = self.review.subject().clone();
        self.ai_review_start = Some(self.run_off_thread(
            cx,
            move || agents.lookup(&subject),
            |this, found, cx| {
                if let TourAgentState::Agent { terminal, status } = found {
                    this.change(cx, |review| {
                        review.ai_review_agent_resumed(terminal, Some(status));
                    });
                    this.follow_ai_review(cx);
                    this.deliver_questions(cx);
                }
            },
        ));
    }

    /// Keeps the review agent's status in the run until its terminal ends. A
    /// thread of its own blocks on herdr's events, like the tour agent's follow.
    fn follow_ai_review(&mut self, cx: &mut Context<Self>) {
        let (changes, mut arrived) = futures::channel::mpsc::unbounded();
        let agents = review_agent::agents_of(cx.global::<PrSwitching>());
        let (followed, ended_by) = (agents.clone(), self.review.subject().clone());
        let subject = ended_by.clone();
        std::thread::spawn(move || {
            followed.follow(&subject, &mut |state| match state {
                TourAgentState::Agent { status, .. } => {
                    match changes.unbounded_send(Some(status)) {
                        Ok(()) => ControlFlow::Continue(()),
                        Err(_) => ControlFlow::Break(()),
                    }
                }
                _ => ControlFlow::Continue(()),
            });
            // The receiver is gone when the run ended first: nobody is left to tell the stream is over.
            changes.unbounded_send(None).ok();
        });
        self.ai_review_follow = Some(cx.spawn(async move |this, cx| {
            while let Some(status) = futures::StreamExt::next(&mut arrived).await {
                let Some(status) = status else {
                    this.update(cx, |this, cx| {
                        this.change(cx, |review| review.ai_review_agent_gone());
                    })
                    .ok();
                    cx.background_executor()
                        .spawn(async move {
                            if let Err(error) = agents.end(&ended_by) {
                                eprintln!(
                                    "could not end the review agent of {ended_by}: {error:#}"
                                );
                            }
                        })
                        .await;
                    break;
                };
                let shown = this.update(cx, |this, cx| {
                    this.change(cx, |review| review.ai_review_agent_status(status));
                    this.deliver_questions(cx);
                });
                if shown.is_err() {
                    break;
                }
            }
        }));
    }

    /// Ask why questions that wait go to the review agent once it is idle, off the UI thread as it runs `hc`.
    pub fn deliver_questions(&mut self, cx: &mut Context<Self>) {
        if self.is_delivering_questions {
            return;
        }
        let Some(delivery) = self.review.why_delivery() else {
            return;
        };
        self.is_delivering_questions = true;
        let agents = review_agent::agents_of(cx.global::<PrSwitching>());
        self.questions_delivery = Some(self.run_off_thread(
            cx,
            move || delivery.run(&agents),
            |this, outcome, cx| {
                this.is_delivering_questions = false;
                this.change(cx, |review| review.why_delivered(outcome));
            },
        ));
    }

    /// Makes the terminal the review agent, then follows it as a run found alive; a failure says why
    /// in a toast.
    pub fn use_review_agent(&mut self, terminal: TerminalId, cx: &mut Context<Self>) {
        let agents = review_agent::agents_of(cx.global::<PrSwitching>());
        let subject = self.review.subject().clone();
        self.run_off_thread(
            cx,
            move || agents.claim(&subject, &terminal),
            |this, claimed, cx| match claimed {
                Ok(()) => this.resume_ai_review(cx),
                Err(error) => this.toast(
                    cx,
                    ToastTone::Danger,
                    format!("Could not use that agent: {error:#}"),
                ),
            },
        )
        .detach();
    }

    pub fn show_review_agent(&mut self, cx: &mut Context<Self>) {
        let agents = review_agent::agents_of(cx.global::<PrSwitching>());
        let subject = self.review.subject().clone();
        self.show_agent = Some(self.run_off_thread(
            cx,
            move || agents.show(&subject),
            |this, shown, cx| {
                this.review.show_agent_result(shown.as_ref().err());
                this.show_problems(cx);
            },
        ));
    }

    /// Looks for the PR's tour agent and keeps its status. The follow is a thread of its own because it
    /// blocks on herdr's events for as long as the session lives, and ends when the session is gone;
    /// it is a stream of news for the review, not work with one outcome, so it is not on the agenda.
    fn follow_tour_agent(&mut self, cx: &mut Context<Self>) {
        let (changes, mut arrived) = futures::channel::mpsc::unbounded();
        let agents = self.tour_work.tour_agents.clone();
        let subject = self.review.subject().clone();
        std::thread::spawn(move || {
            agents.follow(&subject, &mut |state| match changes.unbounded_send(state) {
                Ok(()) => ControlFlow::Continue(()),
                Err(_) => ControlFlow::Break(()),
            });
        });
        self.tour_agent_follow = Some(cx.spawn(async move |this, cx| {
            while let Some(state) = futures::StreamExt::next(&mut arrived).await {
                let shown = this.update(cx, |this, cx| {
                    this.review.tour_agent_is(&state);
                    this.tour_agent = state;
                    this.show_problems(cx);
                    this.run_due_work(cx);
                });
                if shown.is_err() {
                    break;
                }
            }
        }));
    }

    pub fn is_delivering_hand_offs(&self) -> bool {
        self.review.is_delivering_hand_offs()
    }

    /// Retry beside the message of an off link.
    pub fn retry_agent_link(&mut self, cx: &mut Context<Self>) {
        self.change(cx, |review| review.retry_agent_link());
    }

    /// Whether the comment box offers Comment and ask agent.
    pub fn agent_link_is_on(&self) -> bool {
        !matches!(self.tour_agent, TourAgentState::LinkOff(_))
    }

    /// The button is offered only for a hand-off in a thread that can take it, so an error other than a
    /// save the sidebar names is a bug.
    pub fn press_hand_off_button(&mut self, button: HandOffButton, cx: &mut Context<Self>) {
        if let Err(error) = self.change(cx, |review| review.press_hand_off_button(button)) {
            eprintln!("could not {} for {button:?}: {error:#}", button.label());
        }
    }

    /// Someone else's comment goes to the tour agent; a refusal says why in a toast.
    pub fn hand_to_agent(&mut self, comment: &CommentId, cx: &mut Context<Self>) {
        match self.change(cx, |review| review.hand_to_agent(comment)) {
            Ok(()) => self.toast(cx, ToastTone::Success, "Handed to your agent"),
            Err(refused) => self.toast(cx, ToastTone::Danger, refused.to_string()),
        }
    }

    /// Makes the terminal the change set's agent, then looks for the agent again so the sidebar and the
    /// hand-offs follow it.
    pub fn use_tour_agent(&mut self, terminal: TerminalId, cx: &mut Context<Self>) {
        let agents = self.tour_work.tour_agents.clone();
        let subject = self.review.subject().clone();
        self.show_agent = Some(self.run_off_thread(
            cx,
            move || agents.pick(&subject, &terminal),
            |this, claimed, cx| {
                this.review.use_agent_result(claimed.as_ref().err());
                this.show_problems(cx);
                this.follow_tour_agent(cx);
            },
        ));
    }

    /// Several agents fit and none is picked, so a hand-off to the agent cannot choose.
    pub fn tour_agent_must_be_picked(&self) -> bool {
        !self.tour_agent.choices().is_empty()
    }

    pub fn tour_agents(&self) -> TourAgents {
        self.tour_work.tour_agents.clone()
    }

    /// Brings a terminal the agent picker lists to the front; a failure says why in a toast.
    pub fn show_terminal(&mut self, terminal: TerminalId, cx: &mut Context<Self>) {
        let agents = self.tour_work.tour_agents.clone();
        self.run_off_thread(
            cx,
            move || agents.show_terminal(&terminal),
            |this, shown, cx| {
                if let Err(error) = shown {
                    this.toast(
                        cx,
                        ToastTone::Danger,
                        format!("Could not show the terminal: {error:#}"),
                    );
                }
            },
        )
        .detach();
    }

    pub fn show_tour_agent(&mut self, cx: &mut Context<Self>) {
        let agents = self.tour_work.tour_agents.clone();
        let subject = self.review.subject().clone();
        self.show_agent = Some(self.run_off_thread(
            cx,
            move || agents.show(&subject),
            |this, shown, cx| {
                this.review.show_agent_result(shown.as_ref().err());
                this.show_problems(cx);
            },
        ));
    }

    fn sidebar_rows(&self) -> SidebarRows {
        #[cfg_attr(
            not(feature = "snapshots"),
            expect(unused_mut, reason = "staged below")
        )]
        let mut rows = SidebarRows::of(&self.review, &self.tour_agent);
        #[cfg(feature = "snapshots")]
        if let Some(stage) = self.staged_re_review {
            self.draw_re_review(stage, &mut rows);
        }
        #[cfg(feature = "snapshots")]
        if self.is_viewed_wait_staged {
            use crate::viewer::{Station, StationHealth};
            if let Some(pr) = self.review.subject().pull_request() {
                rows.stations.stage(Station::of_host(
                    pr.host,
                    StationHealth::Waiting,
                    "90 viewed marks waiting · 12 min",
                ));
            }
        }
        #[cfg(feature = "snapshots")]
        if let Some(station) = &self.staged_station {
            rows.stations.stage(station.clone());
        }
        rows
    }

    pub fn add_to_notes(&mut self, subject: &NoteSubject, cx: &mut Context<Self>) {
        let Some(request) = self.change(cx, |review| review.start_adding_to_notes(subject)) else {
            return;
        };
        let host = Arc::clone(&self.host);
        self.run_off_thread(
            cx,
            move || request.run(host.as_ref()),
            |this, outcome, cx| {
                // A save that is refused or fails is named by the review's problems.
                this.change(cx, |review| review.apply_to_notes(outcome))
                    .ok();
            },
        )
        .detach();
    }

    pub fn hand_off_replied(
        &mut self,
        id: HandOffId,
        replied: &AgentReplied,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        self.change(cx, |review| review.hand_off_replied(id, replied))
    }

    pub fn fix_replied(
        &mut self,
        finding: &FindingId,
        reply: &FixReply,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let taken = self.change(cx, |review| review.fix_replied(finding, reply));
        if taken.is_ok() && matches!(reply, FixReply::Question { .. }) {
            self.toast(
                cx,
                ToastTone::Neutral,
                format!("The tour agent asks you something about finding {finding}"),
            );
        }
        taken
    }

    /// The reviewer's answer to the tour agent's question on a finding; it goes to the agent when it is idle.
    pub fn answer_fix_question(
        &mut self,
        id: &FindingId,
        answer: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), FindingRefusal> {
        self.change(cx, |review| review.answer_fix_question(id, answer))
    }

    pub fn why_replied(
        &mut self,
        finding: &FindingId,
        reply: &WhyReply,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        self.change(cx, |review| review.why_replied(finding, reply))
    }

    /// What a review agent's word that it is done may first need: a findings file pinned to older
    /// commits than the review's (the agent finished after a re-pin) follows to them. Reads code, so
    /// it runs off the main thread.
    pub fn findings_catch_up(&self) -> impl FnOnce() -> anyhow::Result<()> + Send + use<> {
        let repinner = Arc::clone(&self.tour_work.repinner);
        let state_file = self.review.state_file();
        let tips = self.review.pinned_tips();
        move || {
            let source = (repinner.pick_code_source)(&tips)?;
            catch_up_findings(
                &repinner.folders,
                &repinner.subject,
                &state_file,
                source.as_ref(),
                &tips.base_branch_tip,
                &tips.head,
            )
        }
    }

    /// The review agent says its findings are on disk: how many the review shows now.
    pub fn findings_done(&mut self, cx: &mut Context<Self>) -> usize {
        let folders = self.tour_work.repinner.folders.clone();
        self.change(cx, |review| review.findings_done(&folders))
    }

    /// Loads the pictures of the screen once each, off the main thread. A load that ends after `reopen`
    /// is dropped: `loading_images` was cleared, and its picture may not match the new review.
    fn load_images(&mut self, cx: &mut Context<Self>) {
        for request in self.review.image_preview_requests() {
            if !self.loading_images.insert(request.path().clone()) {
                continue;
            }
            let (source, cache) = (Arc::clone(&self.source), self.image_cache.clone());
            self.run_off_thread(
                cx,
                move || {
                    let preview = request.load(source.as_ref(), &cache);
                    let pictures = ImagePictures::of(&preview);
                    (preview, pictures)
                },
                |this, (preview, pictures), cx| {
                    this.change_session(cx, |session| {
                        let path = preview.path.clone();
                        if session
                            .review
                            .display_options_mut()
                            .set_image_preview(preview)
                        {
                            session.loading_images.remove(&path);
                            session.image_pictures.insert(path, Rc::new(pictures));
                        }
                    });
                },
            )
            .detach();
        }
    }

    fn save_typing_soon(&mut self, cx: &mut Context<Self>) {
        self.typing_save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TYPING_SAVE_DEBOUNCE).await;
            this.update(cx, Self::save_typing).ok();
        }));
    }

    /// A failed save shows in the sidebar until one goes through.
    fn save_typing(&mut self, cx: &mut Context<Self>) {
        self.typing_save = None;
        let Some(save) = self.review.typing_save() else {
            return;
        };
        self.run_off_thread(
            cx,
            move || save.run(),
            |this, saved, cx| {
                if saved.is_err() || !this.sidebar.problems.is_empty() {
                    this.show_problems(cx);
                }
            },
        )
        .detach();
    }

    /// The review closes, so the 👀 on the PR comes off. Nobody is left to see a failure, so it is
    /// only logged.
    fn take_reviewing_mark_off(&mut self, on_close: OnClose) {
        let removal = self.review.close();
        self.run_reviewing_mark_removal(removal, on_close);
    }

    fn run_reviewing_mark_removal(
        &self,
        removal: Option<crate::viewer::ReviewingMarkRemoval>,
        on_close: OnClose,
    ) {
        let Some(removal) = removal else {
            return;
        };
        let host = Arc::clone(&self.host);
        let (landed, has_landed) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            if let Err(error) = removal.run(host.as_ref()) {
                eprintln!("could not take the reviewing mark off: {error:#}");
            }
            // The quit stopped waiting once the wait ran out, so nobody may be listening.
            landed.send(()).ok();
        });
        if on_close == OnClose::WaitForIt {
            // Past the wait the app quits anyway; the mark staying on is the price.
            has_landed.recv_timeout(REVIEWING_MARK_OFF_WAIT).ok();
        }
    }

    /// For when the file is about to be read or the app to end: what was typed goes to disk now.
    pub fn save_typing_now(&mut self) {
        self.typing_save = None;
        if let Some(save) = self.review.typing_save()
            && let Err(error) = save.run()
        {
            eprintln!("could not save the text: {error:#}");
        }
    }
}

/// What a toast says of a sent comment or reply.
fn sent_note(what: &str, mode: SendMode, audience: Audience) -> String {
    let done = match mode {
        SendMode::AddToReview => "added to your review",
        SendMode::CommentNow => "posted",
        SendMode::SendNow => return format!("{what} sent to your agent"),
        SendMode::AddToTasks => return format!("{what} queued for Send tasks"),
    };
    match audience {
        Audience::Author => format!("{what} {done}"),
        Audience::Agent => format!("{what} {done} and handed to your agent"),
    }
}

/// What a toast says once a thread action went through; an edit or a reaction shows in place,
/// a deleted comment is gone, so a toast says it was.
fn thread_action_note(action: &ThreadAction) -> Option<String> {
    match action {
        ThreadAction::Reply { mode, audience, .. } => Some(sent_note("Reply", *mode, *audience)),
        ThreadAction::Resolve { .. } => Some("Thread resolved".to_owned()),
        ThreadAction::Unresolve { .. } => Some("Thread unresolved".to_owned()),
        ThreadAction::DeleteComment { .. } => Some("Comment deleted".to_owned()),
        ThreadAction::EditComment { .. } | ThreadAction::SetReaction { .. } => None,
    }
}

fn finish_note(verdict: ReviewVerdict) -> &'static str {
    match verdict {
        ReviewVerdict::Comment => "Review sent with your comments",
        ReviewVerdict::Approve => "Review sent: approved",
        ReviewVerdict::RequestChanges => "Review sent: changes requested",
    }
}
