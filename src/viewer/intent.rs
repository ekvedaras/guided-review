//! What the reader asks of the review's window, by key, button or palette, and what that does.
//!
//! The window reports what it alone knows (an overlay open, a reopen under way, the end of the
//! screen on show) and carries out the `Effect`; the rules that pick the effect are here, once.

use super::ai_review_run::AiReviewRefusal;
use super::file_tree::FolderPath;
use super::guided_tour::GuidedTourRefusal;
use super::jump::PaletteAction;
use super::review::ReviewCore;
use super::review::SidebarStep;
use super::screen::{ReadSubject, Screen};
use crate::findings::FindingId;
use crate::issue::IssueLink;
use crate::pull_request::PullRequestUrl;
use crate::review_subject::ReviewSubject;
use crate::tour::StepId;

/// One thing the reader asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    /// The forward key: on, ticking the step it leaves only once its end was seen.
    NextScreen,
    /// The footer's main button: ticks the step it leaves, then goes on.
    MarkReadAndGoOn,
    PreviousScreen,
    /// `Alt+Down` and `Alt+Up`: the screen below or above in the sidebar, read or not, coming round
    /// at its ends.
    WalkSidebar(SidebarStep),
    /// Back, like a browser's: to the screen and place the reviewer came from.
    HistoryBack,
    /// Forward, like a browser's: undoes a Back.
    HistoryForward,
    NextUnreadStep,
    /// From the sidebar's AI review row and the palette: to the next finding, most severe first.
    NextFinding,
    /// From the sidebar's AI review row, its key and the palette: the list of findings, or closes it.
    ToggleFindingsList,
    /// Its key and the palette: the list of the review's threads, or closes it.
    ToggleCommentsList,
    /// Its key and the palette: the changed files as a tree, or closes it.
    ToggleFilesList,
    /// Ticks or unticks the step on screen.
    ToggleRead,
    /// `X`, on the focused change's file box.
    ToggleBoxRead,
    ToggleWrapLines,
    ToggleWhitespace,
    /// `V`, and the palette: the diff side by side, or in one column.
    ToggleDiffLayout,
    /// `R`, on the focused change's file.
    ToggleRenderedView,
    /// `L`, on the focused change's file.
    TogglePieceLabels,
    /// `O`, on the open screen's boxes.
    ToggleFold,
    /// `Shift+O`, on the focused change's file box.
    ToggleBoxFold,
    ToggleJump,
    TogglePrSwitcher,
    /// The PR switcher asked for from outside the window, by a launch from the Desktop entry.
    ShowPrSwitcher,
    ToggleSettings,
    /// Settings asked for from outside the window, by `guided-review settings`.
    ShowSettings,
    ToggleShortcuts,
    /// Write guided tour, from the overview, the sidebar or the palette.
    WriteGuidedTour,
    SwitchToGuidedTour,
    /// Run AI review, Run again and Try again, from the overview, the sidebar or the palette.
    RunAiReview,
    /// `U`, the new-commits banner's button and a local review's Update: the tour moves to the new commits.
    UpdateTour,
    /// `Shift+U` and the refresh banner's button: the tour agent rewrites what an update left stale.
    RefreshTour,
    /// `Shift+X`: accepts the tour agent's fix of the finding the reviewer went to, else of the first
    /// fixed one on the screen.
    MarkFixed,
    FinishReview,
    /// A re-review with nothing new to send is done, from the sidebar, the finish card or the palette.
    MarkDone,
    /// A local review's finish, from the sidebar, the finish card or the palette.
    SendTasks,
    /// A local review's ask to its agent to open the PR of its branch.
    OpenPr,
    /// A PR its base conflicts with: asks its tour agent to rebase the branch.
    AskToRebase,
    OpenOnHost,
    CopyPrLink,
    /// Its key and the palette: reads the PR again from its host, or a local review's folder, as a window
    /// coming to the front does.
    FetchLatest,
    /// The host's checks page of the PR.
    OpenChecksOnHost,
    /// A row of the title bar's check list, by its place in the list; the row past the last is the
    /// "and more" one. Opens the check's run, else the checks page.
    OpenCheck(usize),
    /// `I`: opens the review's issue, or lists them when there are several.
    OpenIssue,
    /// A row of the issue list, by its place in it.
    OpenIssueAt(usize),
    /// `D`: asks, and on the same press again soon after, converts the PR to a draft or marks it ready.
    ToggleDraft,
    /// `Shift+M`: asks, and on the same press again soon after, turns auto-merge on or off, or
    /// merges now when nothing blocks the PR.
    ToggleAutoMerge,
    CheckForUpdates,
    RestartApp,
}

/// A palette action does what its button or key does.
impl From<PaletteAction> for Intent {
    fn from(action: PaletteAction) -> Self {
        match action {
            PaletteAction::NextUnreadStep => Self::NextUnreadStep,
            PaletteAction::NextFinding => Self::NextFinding,
            PaletteAction::FindingsList => Self::ToggleFindingsList,
            PaletteAction::CommentsList => Self::ToggleCommentsList,
            PaletteAction::FilesList => Self::ToggleFilesList,
            PaletteAction::MarkStepRead
            | PaletteAction::MarkStepUnread
            | PaletteAction::MarkFileRead
            | PaletteAction::MarkFileUnread => Self::ToggleRead,
            PaletteAction::WrapLines | PaletteAction::StopWrappingLines => Self::ToggleWrapLines,
            PaletteAction::HideWhitespace | PaletteAction::ShowWhitespace => Self::ToggleWhitespace,
            PaletteAction::SideBySide | PaletteAction::UnifiedDiff => Self::ToggleDiffLayout,
            PaletteAction::ShowPieceLabels | PaletteAction::HidePieceLabels => {
                Self::TogglePieceLabels
            }
            PaletteAction::ShowRendered | PaletteAction::ShowCode => Self::ToggleRenderedView,
            PaletteAction::OpenAllPieces | PaletteAction::FoldAllPieces => Self::ToggleFold,
            PaletteAction::WriteGuidedTour => Self::WriteGuidedTour,
            PaletteAction::SwitchToGuidedTour => Self::SwitchToGuidedTour,
            PaletteAction::RunAiReview => Self::RunAiReview,
            PaletteAction::FinishReview => Self::FinishReview,
            PaletteAction::MarkDone => Self::MarkDone,
            PaletteAction::SendTasks => Self::SendTasks,
            PaletteAction::OpenPr => Self::OpenPr,
            PaletteAction::Rebase => Self::AskToRebase,
            PaletteAction::OpenOnHost(_) => Self::OpenOnHost,
            PaletteAction::CopyPrLink => Self::CopyPrLink,
            PaletteAction::OpenIssue => Self::OpenIssue,
            PaletteAction::OpenChecksOnHost(_) => Self::OpenChecksOnHost,
            PaletteAction::ConvertToDraft | PaletteAction::MarkReadyForReview => Self::ToggleDraft,
            PaletteAction::EnableAutoMerge
            | PaletteAction::DisableAutoMerge
            | PaletteAction::MergeNow => Self::ToggleAutoMerge,
            PaletteAction::FetchLatest => Self::FetchLatest,
            PaletteAction::SwitchPr => Self::TogglePrSwitcher,
            PaletteAction::Settings => Self::ToggleSettings,
            PaletteAction::Shortcuts => Self::ToggleShortcuts,
            PaletteAction::CheckForUpdates => Self::CheckForUpdates,
            PaletteAction::RestartApp => Self::RestartApp,
        }
    }
}

/// What the window does for an intent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Change(ReviewChange),
    /// Switches the focused change's file; does nothing when there is none or it has no such switch.
    ToggleFocusedFile(FileToggle),
    /// Opens or folds every box of the screen; does nothing where the screen has no fold toggle.
    ToggleScreenFold,
    /// Opens the overlay, or closes it when open.
    Toggle(Overlay),
    /// Opens Settings, which is closed.
    OpenSettings,
    /// Opens the PR switcher, or leaves it open.
    OpenPrSwitcher,
    /// Starts the guided tour's writing: the review took it and the app hands the task to the agent.
    WriteGuidedTour,
    /// The reviewer asked to switch to a ready guided tour.
    SwitchToGuidedTour,
    /// Goes to the next finding and scrolls to it; the window does the scrolling.
    NextFinding,
    /// Starts the AI review's run: the review took it and the app starts the agent.
    RunAiReview,
    /// Moves the tour to the PR's new commits, or a local review's to what its folder holds now.
    UpdateTour,
    /// Starts the tour agent's refresh, once an agent is picked where one must be.
    RefreshTour,
    MarkFixed(FindingId),
    OpenFinishForm,
    /// Hands a local review's queued tasks to its agent.
    SendTasks,
    /// Asks the local review's agent to open the PR of its branch.
    OpenPr,
    /// Asks the PR's tour agent to rebase its branch.
    AskToRebase,
    OpenOnHost(PullRequestUrl),
    CopyPrLink(PullRequestUrl),
    FetchLatest,
    OpenChecksOnHost(PullRequestUrl),
    OpenIssue(IssueLink),
    /// The review is about several issues: the window lists them to pick one.
    ListIssues,
    /// A check's run, on the page the host gave.
    OpenCheck(String),
    /// The window asks the review to change the PR between draft and ready, and says what it answers.
    ChangeReadiness,
    /// The window asks the review to turn auto-merge on or off or merge now, and says what it answers.
    ChangeMerging,
    Restart(RestartArgs),
    /// Asks GitHub for a newer release now.
    CheckForUpdates,
    Nothing,
    Refused(Refusal),
}

/// A change of the review an intent makes, applied with `ReviewCore::apply`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewChange {
    GoOn {
        ticking: Option<ReadSubject>,
    },
    GoBack,
    WalkSidebar(SidebarStep),
    HistoryBack,
    HistoryForward,
    GoToNextUnread,
    ToggleTick(ReadSubject),
    /// A folder of a basic tour's sidebar tree folds or unfolds.
    ToggleFolder(FolderPath),
    ToggleWrapLines,
    ToggleWhitespace,
    ToggleDiffLayout,
    MarkDone,
}

/// What `R`, `L`, `Shift+O` and `X` do to the focused change's file or box, which only the page can say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileToggle {
    RenderedView,
    PieceLabels,
    BoxFold,
    BoxRead,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlay {
    Jump,
    PrSwitcher,
    Settings,
    Shortcuts,
    /// The AI review's findings, as a list to go through and act on in a batch.
    Findings,
    /// The review's threads, to find one and go to it.
    Comments,
    /// The changed files as a tree, to see the shape of the change and go to a file.
    Files,
}

/// Why an intent does nothing now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The review is about to be opened again; nothing may reach the state file its build reads.
    Reopening,
    /// Settings is a modal sheet: while it is open, the other overlays wait.
    SettingsOpen,
    /// A guided-tour action that does not apply now.
    GuidedTour(GuidedTourRefusal),
    /// Run AI review does not apply now.
    AiReview(AiReviewRefusal),
}

/// What only the window knows when an intent comes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowMoment {
    pub reopening: Reopening,
    pub settings: SettingsSheet,
}

/// Whether the PR on show is being opened again, as after Save in Settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Reopening {
    Underway,
    #[default]
    NotUnderway,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SettingsSheet {
    Open,
    #[default]
    Closed,
}

/// The arguments of `guided-review restart`, which opens this review subject on this screen in a new app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestartArgs {
    subject: ReviewSubject,
    at: Option<StepId>,
}

impl RestartArgs {
    /// `app_build` names the app restarting, which the restart may quit though its binary, reinstalled
    /// or updated, is another build: only a restart the reviewer asked for ends an app of another build.
    pub fn args(&self, app_build: &str) -> Vec<String> {
        let mut args = vec!["restart".to_owned(), self.subject.to_string()];
        if let Some(step) = &self.at {
            args.extend(["--at".to_owned(), step.to_string()]);
        }
        args.extend(["--replacing".to_owned(), app_build.to_owned()]);
        args
    }
}

impl Intent {
    fn refusal(self, moment: WindowMoment) -> Option<Refusal> {
        let refused_while_reopening = match self {
            Self::NextScreen
            | Self::PreviousScreen
            | Self::WalkSidebar(_)
            | Self::HistoryBack
            | Self::HistoryForward
            | Self::NextUnreadStep
            | Self::NextFinding
            | Self::ToggleRead
            | Self::ToggleBoxRead
            | Self::MarkDone
            | Self::MarkFixed
            | Self::FetchLatest
            | Self::ToggleWrapLines
            | Self::ToggleDiffLayout
            | Self::ToggleRenderedView
            | Self::TogglePieceLabels
            | Self::ToggleFold
            | Self::ToggleBoxFold
            | Self::ToggleDraft
            | Self::ToggleAutoMerge
            | Self::ToggleJump
            | Self::ToggleFindingsList
            | Self::ToggleCommentsList
            | Self::ToggleFilesList
            | Self::ToggleSettings
            | Self::ShowSettings
            | Self::ToggleShortcuts => true,
            Self::MarkReadAndGoOn
            | Self::ToggleWhitespace
            | Self::TogglePrSwitcher
            | Self::ShowPrSwitcher
            | Self::WriteGuidedTour
            | Self::SwitchToGuidedTour
            | Self::RunAiReview
            | Self::UpdateTour
            | Self::RefreshTour
            | Self::FinishReview
            | Self::SendTasks
            | Self::OpenPr
            | Self::AskToRebase
            | Self::OpenOnHost
            | Self::CopyPrLink
            | Self::OpenChecksOnHost
            | Self::OpenCheck(_)
            | Self::OpenIssue
            | Self::OpenIssueAt(_)
            | Self::CheckForUpdates
            | Self::RestartApp => false,
        };
        let waits_for_settings = matches!(
            self,
            Self::ToggleJump
                | Self::ToggleFindingsList
                | Self::ToggleCommentsList
                | Self::ToggleFilesList
                | Self::TogglePrSwitcher
                | Self::ShowPrSwitcher
        );
        if refused_while_reopening && moment.reopening == Reopening::Underway {
            Some(Refusal::Reopening)
        } else if waits_for_settings && moment.settings == SettingsSheet::Open {
            Some(Refusal::SettingsOpen)
        } else {
            None
        }
    }
}

impl ReviewCore {
    pub fn decide(&self, intent: Intent, moment: WindowMoment) -> Effect {
        if let Some(refusal) = intent.refusal(moment) {
            return Effect::Refused(refusal);
        }
        match intent {
            Intent::NextScreen if self.marks_done_on_forward() => {
                Effect::Change(ReviewChange::MarkDone)
            }
            Intent::NextUnreadStep if self.marks_done_on_next_unread() => {
                Effect::Change(ReviewChange::MarkDone)
            }
            Intent::NextScreen => Effect::Change(ReviewChange::GoOn {
                ticking: self
                    .unread_subject_on_screen()
                    .filter(|_| self.has_seen_end_of_screen()),
            }),
            Intent::MarkReadAndGoOn => Effect::Change(ReviewChange::GoOn {
                ticking: self.unread_subject_on_screen(),
            }),
            Intent::PreviousScreen => Effect::Change(ReviewChange::GoBack),
            Intent::WalkSidebar(step) => Effect::Change(ReviewChange::WalkSidebar(step)),
            Intent::HistoryBack if self.has_history_back() => {
                Effect::Change(ReviewChange::HistoryBack)
            }
            Intent::HistoryForward if self.has_history_forward() => {
                Effect::Change(ReviewChange::HistoryForward)
            }
            Intent::NextUnreadStep => Effect::Change(ReviewChange::GoToNextUnread),
            Intent::NextFinding if self.has_findings() => Effect::NextFinding,
            Intent::ToggleFindingsList if self.can_list_findings() => {
                Effect::Toggle(Overlay::Findings)
            }
            Intent::ToggleCommentsList => Effect::Toggle(Overlay::Comments),
            Intent::ToggleFilesList => Effect::Toggle(Overlay::Files),
            Intent::ToggleRead => match self.screen() {
                Screen::Step(id) => {
                    Effect::Change(ReviewChange::ToggleTick(ReadSubject::Step(id.clone())))
                }
                Screen::File(path) => {
                    Effect::Change(ReviewChange::ToggleTick(ReadSubject::File(path.clone())))
                }
                Screen::Summary | Screen::Overview | Screen::SafetyNet => Effect::Nothing,
            },
            Intent::ToggleWrapLines => Effect::Change(ReviewChange::ToggleWrapLines),
            Intent::ToggleWhitespace => Effect::Change(ReviewChange::ToggleWhitespace),
            Intent::ToggleDiffLayout => Effect::Change(ReviewChange::ToggleDiffLayout),
            Intent::ToggleRenderedView => Effect::ToggleFocusedFile(FileToggle::RenderedView),
            Intent::TogglePieceLabels => Effect::ToggleFocusedFile(FileToggle::PieceLabels),
            Intent::ToggleFold => Effect::ToggleScreenFold,
            Intent::ToggleBoxFold => Effect::ToggleFocusedFile(FileToggle::BoxFold),
            Intent::ToggleBoxRead => Effect::ToggleFocusedFile(FileToggle::BoxRead),
            Intent::ToggleJump => Effect::Toggle(Overlay::Jump),
            Intent::TogglePrSwitcher => Effect::Toggle(Overlay::PrSwitcher),
            Intent::ShowPrSwitcher => Effect::OpenPrSwitcher,
            Intent::ToggleSettings => Effect::Toggle(Overlay::Settings),
            Intent::ShowSettings => match moment.settings {
                SettingsSheet::Open => Effect::Nothing,
                SettingsSheet::Closed => Effect::OpenSettings,
            },
            Intent::ToggleShortcuts => Effect::Toggle(Overlay::Shortcuts),
            Intent::WriteGuidedTour => match self.write_guided_tour_refusal() {
                None => Effect::WriteGuidedTour,
                Some(refusal) => Effect::Refused(Refusal::GuidedTour(refusal)),
            },
            Intent::RunAiReview => match self.run_ai_review_refusal() {
                None => Effect::RunAiReview,
                Some(refusal) => Effect::Refused(Refusal::AiReview(refusal)),
            },
            Intent::SwitchToGuidedTour => match self.switch_to_guided_tour() {
                Ok(()) => Effect::SwitchToGuidedTour,
                Err(refusal) => Effect::Refused(Refusal::GuidedTour(refusal)),
            },
            Intent::MarkDone if self.can_mark_done() => Effect::Change(ReviewChange::MarkDone),
            Intent::FinishReview | Intent::SendTasks => match self.finishes_with_send_tasks() {
                Some(0) => Effect::Nothing,
                Some(_) => Effect::SendTasks,
                None => Effect::OpenFinishForm,
            },
            Intent::OpenPr if self.can_open_pr() => Effect::OpenPr,
            Intent::AskToRebase if self.can_ask_to_rebase() => Effect::AskToRebase,
            Intent::UpdateTour if self.offers_tour_update() => Effect::UpdateTour,
            Intent::RefreshTour if self.offers_tour_refresh() => Effect::RefreshTour,
            Intent::MarkFixed => self
                .mark_fixed_target()
                .map_or(Effect::Nothing, Effect::MarkFixed),
            Intent::HistoryBack
            | Intent::HistoryForward
            | Intent::NextFinding
            | Intent::ToggleFindingsList
            | Intent::OpenPr
            | Intent::AskToRebase
            | Intent::UpdateTour
            | Intent::RefreshTour
            | Intent::MarkDone => Effect::Nothing,
            Intent::OpenOnHost => self
                .subject()
                .pull_request()
                .map_or(Effect::Nothing, |pr| Effect::OpenOnHost(pr.clone())),
            Intent::CopyPrLink => self
                .subject()
                .pull_request()
                .map_or(Effect::Nothing, |pr| Effect::CopyPrLink(pr.clone())),
            Intent::OpenChecksOnHost => self
                .subject()
                .pull_request()
                .map_or(Effect::Nothing, |pr| Effect::OpenChecksOnHost(pr.clone())),
            Intent::OpenCheck(place) => {
                let status = self.pr_status();
                let page = status
                    .as_ref()
                    .and_then(|status| status.open())
                    .and_then(|status| status.check_list().shown.into_iter().nth(place))
                    .and_then(|check| check.page);
                match (page, self.subject().pull_request()) {
                    (Some(page), _) => Effect::OpenCheck(page.to_string()),
                    (None, Some(pr)) => Effect::OpenChecksOnHost(pr.clone()),
                    (None, None) => Effect::Nothing,
                }
            }
            Intent::OpenIssue => match &*self.related_issues() {
                [] => Effect::Nothing,
                [only] => Effect::OpenIssue(only.link.clone()),
                [_, _, ..] => Effect::ListIssues,
            },
            Intent::OpenIssueAt(place) => self
                .related_issues()
                .get(place)
                .map_or(Effect::Nothing, |issue| {
                    Effect::OpenIssue(issue.link.clone())
                }),
            Intent::FetchLatest => Effect::FetchLatest,
            Intent::ToggleDraft => Effect::ChangeReadiness,
            Intent::ToggleAutoMerge => Effect::ChangeMerging,
            Intent::CheckForUpdates => Effect::CheckForUpdates,
            Intent::RestartApp => Effect::Restart(self.restart_args()),
        }
    }

    /// A tick that cannot be saved is one of the review's problems; the change goes on regardless.
    pub fn apply(&mut self, change: ReviewChange) -> anyhow::Result<()> {
        match change {
            ReviewChange::GoOn { ticking } => {
                let ticked = ticking.map_or(Ok(()), |subject| self.tick_subject(&subject));
                self.go_on();
                ticked
            }
            ReviewChange::GoBack => {
                self.go_back();
                Ok(())
            }
            ReviewChange::WalkSidebar(step) => {
                self.walk_sidebar(step);
                Ok(())
            }
            ReviewChange::HistoryBack => {
                self.go_back_in_history();
                Ok(())
            }
            ReviewChange::HistoryForward => {
                self.go_forward_in_history();
                Ok(())
            }
            ReviewChange::GoToNextUnread => {
                self.go_to_next_unread();
                Ok(())
            }
            ReviewChange::ToggleTick(subject) => {
                if self.is_read(&subject) {
                    self.untick_subject(&subject)
                } else {
                    self.tick_subject(&subject)
                }
            }
            ReviewChange::ToggleFolder(folder) => {
                self.toggle_folder(&folder);
                Ok(())
            }
            ReviewChange::ToggleWrapLines => {
                self.display_options_mut().toggle_wrap_lines();
                Ok(())
            }
            ReviewChange::ToggleWhitespace => {
                self.display_options_mut().toggle_ignore_whitespace();
                Ok(())
            }
            ReviewChange::ToggleDiffLayout => {
                self.display_options_mut().toggle_diff_layout();
                Ok(())
            }
            ReviewChange::MarkDone => self.mark_done(),
        }
    }

    /// Where a new app opens this PR: on this step, or where the PR starts.
    pub fn restart_args(&self) -> RestartArgs {
        RestartArgs {
            subject: self.subject().clone(),
            at: match self.screen() {
                Screen::Step(id) => Some(id.clone()),
                Screen::Summary | Screen::Overview | Screen::File(_) | Screen::SafetyNet => None,
            },
        }
    }

    fn tick_subject(&mut self, subject: &ReadSubject) -> anyhow::Result<()> {
        match subject {
            ReadSubject::Step(id) => self.tick(id),
            ReadSubject::File(path) => self.tick_file(path),
        }
    }

    fn untick_subject(&mut self, subject: &ReadSubject) -> anyhow::Result<()> {
        match subject {
            ReadSubject::Step(id) => self.untick(id),
            ReadSubject::File(path) => self.untick_file(path),
        }
    }

    fn unread_subject_on_screen(&self) -> Option<ReadSubject> {
        match self.screen() {
            Screen::Step(id) if !self.is_ticked(id) => Some(ReadSubject::Step(id.clone())),
            Screen::File(path) if !self.is_file_ticked(path) => {
                Some(ReadSubject::File(path.clone()))
            }
            Screen::Summary
            | Screen::Overview
            | Screen::File(_)
            | Screen::Step(_)
            | Screen::SafetyNet => None,
        }
    }
}
