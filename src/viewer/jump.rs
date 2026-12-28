use std::borrow::Cow;
use std::collections::HashSet;

use crate::pull_request::HostSite;

use crate::file_path::FilePath;
use crate::keys::Command;
use crate::pieces::{ChangedFile, PieceId};
use crate::tour::GuidedTour;

use super::fuzzy::{Rank, SearchQuery};
use super::line_location::LineLocation;
use super::piece_diff::pieces_of;
use super::screen::Screen;

/// Where on its screen a jump lands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JumpPlace {
    StepTop,
    /// A basic tour's overview.
    Overview,
    File(FilePath),
    Piece(PieceId),
    /// A line a Definition card points at, as the page shows it: a row's own location.
    Line(LineLocation),
}

/// One row of the cmd+k list: a place the reviewer can jump to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpTarget {
    pub screen: Screen,
    pub place: JumpPlace,
    /// The step's title, or "Safety net" for files only it shows.
    screen_title: String,
}

impl JumpTarget {
    /// A file's box on a screen that shows it, `screen_title` naming that screen.
    pub(super) fn file_on(screen: Screen, path: FilePath, screen_title: String) -> Self {
        Self {
            screen,
            place: JumpPlace::File(path),
            screen_title,
        }
    }

    /// What the query is matched against: the step's title, the file's path or the piece's id.
    pub fn label(&self) -> Cow<'_, str> {
        match &self.place {
            JumpPlace::StepTop | JumpPlace::Overview => Cow::Borrowed(&self.screen_title),
            JumpPlace::File(path) => Cow::Borrowed(path.as_str()),
            JumpPlace::Line(line) => Cow::Borrowed(line.path.as_str()),
            JumpPlace::Piece(id) => Cow::Owned(id.to_string()),
        }
    }

    /// The same screen, landing on `line`.
    pub(super) fn at_line(&self, line: LineLocation) -> Self {
        Self {
            place: JumpPlace::Line(line),
            ..self.clone()
        }
    }

    /// Where a file or symbol is shown; a step needs none, nor does a file that has a screen of its own.
    pub fn detail(&self) -> Option<&str> {
        match (&self.place, &self.screen) {
            (JumpPlace::StepTop | JumpPlace::Overview, _) | (_, Screen::File(_)) => None,
            (JumpPlace::File(_) | JumpPlace::Line(_) | JumpPlace::Piece(_), _) => {
                Some(&self.screen_title)
            }
        }
    }
}

/// The overview, then a file screen for each changed file in `files_in_reading_order`.
pub(super) fn basic_targets(files_in_reading_order: &[FilePath]) -> Vec<JumpTarget> {
    let overview = JumpTarget {
        screen: Screen::Overview,
        place: JumpPlace::Overview,
        screen_title: "Overview".to_owned(),
    };
    let files = files_in_reading_order.iter().map(|path| JumpTarget {
        screen: Screen::File(path.clone()),
        place: JumpPlace::File(path.clone()),
        screen_title: path.to_string(),
    });
    std::iter::once(overview).chain(files).collect()
}

/// Steps, then the files and symbols each step shows, in reading order, then the files only the safety net shows.
pub(super) fn all_targets(
    tour: &GuidedTour,
    files: &[ChangedFile],
    safety_net_files: &[&FilePath],
) -> Vec<JumpTarget> {
    let mut targets = Vec::new();
    let mut shown_files: HashSet<&FilePath> = HashSet::new();
    for step in tour.steps() {
        let id = Screen::Step(step.id.clone());
        targets.push(JumpTarget {
            screen: id.clone(),
            place: JumpPlace::StepTop,
            screen_title: step.title.clone(),
        });
        for piece in pieces_of(step, tour, files) {
            let path = piece.id.path();
            if shown_files.insert(path) {
                targets.push(JumpTarget {
                    screen: id.clone(),
                    place: JumpPlace::File(path.clone()),
                    screen_title: step.title.clone(),
                });
            }
            // A `hunk-N` piece only exists because the file could not be cut into symbols; the file row stands for it.
            if piece.id.symbol_path().is_some() && !piece.id.is_hunk() {
                targets.push(JumpTarget {
                    screen: id.clone(),
                    place: JumpPlace::Piece(piece.id.clone()),
                    screen_title: step.title.clone(),
                });
            }
        }
    }
    for path in safety_net_files {
        if shown_files.insert(path) {
            targets.push(JumpTarget {
                screen: Screen::SafetyNet,
                place: JumpPlace::File((*path).clone()),
                screen_title: "Safety net".to_owned(),
            });
        }
    }
    targets
}

/// Best matches first; targets the query does not match are dropped. An empty query keeps reading order.
pub(super) fn rank(targets: Vec<JumpTarget>, query: &str) -> Vec<JumpTarget> {
    ranked_places(targets, query)
        .into_iter()
        .map(|(_, target)| target)
        .collect()
}

fn ranked_places(targets: Vec<JumpTarget>, query: &str) -> Vec<(Rank, JumpTarget)> {
    SearchQuery::new(query).scored(targets, |target| vec![target.label().into_owned()])
}

/// Something the palette can do rather than a place it can go to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaletteAction {
    NextUnreadStep,
    /// To the next finding of the AI review, most severe first.
    NextFinding,
    /// Opens the list of the AI review's findings.
    FindingsList,
    /// Opens the list of the review's threads.
    CommentsList,
    /// Opens the changed files as a tree.
    FilesList,
    MarkStepRead,
    MarkStepUnread,
    /// A basic tour's read tick is per file.
    MarkFileRead,
    MarkFileUnread,
    WrapLines,
    StopWrappingLines,
    HideWhitespace,
    ShowWhitespace,
    SideBySide,
    UnifiedDiff,
    /// On the focused change's file.
    ShowPieceLabels,
    HidePieceLabels,
    ShowRendered,
    ShowCode,
    /// On the open screen's boxes, where the toolbar has the fold toggle.
    OpenAllPieces,
    FoldAllPieces,
    /// Asks the PR's tour agent to write the guided tour of a basic review.
    WriteGuidedTour,
    SwitchToGuidedTour,
    /// Starts the review agent: the AI review of the subject.
    RunAiReview,
    FinishReview,
    /// A re-review with nothing new to send: done, with no review on the host.
    MarkDone,
    /// A local review's finish: its queued tasks go to the change set's agent.
    SendTasks,
    /// A local review's ask to its agent to open the PR of its branch.
    OpenPr,
    /// Offered only where the PR conflicts with its base: asks its tour agent to rebase it.
    Rebase,
    /// The PR's page on its host, named after the host.
    OpenOnHost(HostSite),
    CopyPrLink,
    /// The PR's checks page on its host.
    OpenChecksOnHost(HostSite),
    /// Offered only where the review knows its issue; lists them when there are several.
    OpenIssue,
    /// Offered only where the PR is ready and the viewer may change it.
    ConvertToDraft,
    /// Offered only where the PR is a draft and the viewer may change it.
    MarkReadyForReview,
    /// Offered only where the host lets the viewer turn it on and something blocks the merge.
    EnableAutoMerge,
    /// Offered only while auto-merge is on and the host lets the viewer turn it off.
    DisableAutoMerge,
    /// Offered only where nothing blocks the merge and the viewer may merge.
    MergeNow,
    /// Reads the PR again from its host, or a local review's folder.
    FetchLatest,
    SwitchPr,
    Settings,
    Shortcuts,
    /// Asks GitHub for a newer release now, not when the next timed check comes.
    CheckForUpdates,
    /// Quits and opens this PR on this screen in a new app, as after an install.
    RestartApp,
}

impl PaletteAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::NextUnreadStep => "Next unread step",
            Self::NextFinding => "Next finding",
            Self::FindingsList => "Findings list",
            Self::CommentsList => "Comments list",
            Self::FilesList => "Files list",
            Self::MarkStepRead => "Mark step as read",
            Self::MarkStepUnread => "Mark step as unread",
            Self::MarkFileRead => "Mark file as read",
            Self::MarkFileUnread => "Mark file as unread",
            Self::WrapLines => "Wrap lines",
            Self::StopWrappingLines => "Stop wrapping lines",
            Self::HideWhitespace => "Hide whitespace",
            Self::ShowWhitespace => "Show whitespace",
            Self::SideBySide => "Show the diff side by side",
            Self::UnifiedDiff => "Show the diff in one column",
            Self::ShowPieceLabels => "Show piece labels in this file",
            Self::HidePieceLabels => "Hide piece labels in this file",
            Self::ShowRendered => "Show this file rendered",
            Self::ShowCode => "Show this file as code",
            Self::OpenAllPieces => "Open all pieces",
            Self::FoldAllPieces => "Fold all pieces",
            Self::WriteGuidedTour => "Write guided tour",
            Self::SwitchToGuidedTour => "Switch to guided tour",
            Self::RunAiReview => "Run AI review",
            Self::FinishReview => "Finish review",
            Self::MarkDone => "Mark review done",
            Self::SendTasks => "Send tasks",
            Self::OpenPr => "Open PR",
            Self::Rebase => "Ask the tour agent to rebase",
            Self::OpenOnHost(HostSite::GitHub) => "Open on GitHub",
            Self::CopyPrLink => "Copy pull request link",
            Self::OpenChecksOnHost(HostSite::GitHub) => "Open checks on GitHub",
            Self::OpenIssue => "Open related issue",
            Self::ConvertToDraft => "Convert to draft",
            Self::MarkReadyForReview => "Mark as ready for review",
            Self::EnableAutoMerge => "Enable auto-merge",
            Self::DisableAutoMerge => "Disable auto-merge",
            Self::MergeNow => "Merge now",
            Self::FetchLatest => "Fetch the latest",
            Self::SwitchPr => "Switch pull request",
            Self::Settings => "Settings",
            Self::Shortcuts => "Keyboard shortcuts",
            Self::CheckForUpdates => "Check for updates",
            Self::RestartApp => "Restart app here",
        }
    }

    /// The shortcut that does the same, for its key caps.
    pub fn command(self) -> Option<Command> {
        match self {
            Self::NextUnreadStep => Some(Command::NextUnreadStep),
            Self::NextFinding => Some(Command::NextFinding),
            Self::WriteGuidedTour => Some(Command::WriteGuidedTour),
            Self::RunAiReview => Some(Command::RunAiReview),
            Self::FindingsList => Some(Command::FindingsList),
            Self::CommentsList => Some(Command::CommentsList),
            Self::FilesList => Some(Command::FilesList),
            Self::MarkStepRead
            | Self::MarkStepUnread
            | Self::MarkFileRead
            | Self::MarkFileUnread => Some(Command::ToggleRead),
            Self::WrapLines | Self::StopWrappingLines => Some(Command::WrapLines),
            Self::ShowPieceLabels | Self::HidePieceLabels => Some(Command::TogglePieceLabels),
            Self::ShowRendered | Self::ShowCode => Some(Command::ToggleRenderedView),
            Self::OpenAllPieces | Self::FoldAllPieces => Some(Command::ToggleFold),
            Self::ConvertToDraft | Self::MarkReadyForReview => Some(Command::ToggleDraft),
            Self::EnableAutoMerge | Self::DisableAutoMerge | Self::MergeNow => {
                Some(Command::ToggleAutoMerge)
            }
            Self::Settings => Some(Command::Settings),
            Self::OpenIssue => Some(Command::OpenIssue),
            Self::CopyPrLink => Some(Command::CopyPrLink),
            Self::OpenPr => Some(Command::OpenPr),
            Self::FetchLatest => Some(Command::FetchLatest),
            Self::SwitchPr => Some(Command::SwitchPr),
            Self::Shortcuts => Some(Command::Shortcuts),
            Self::HideWhitespace | Self::ShowWhitespace => Some(Command::HideWhitespace),
            Self::SideBySide | Self::UnifiedDiff => Some(Command::DiffLayout),
            Self::SwitchToGuidedTour
            | Self::FinishReview
            | Self::MarkDone
            | Self::SendTasks
            | Self::Rebase
            | Self::OpenOnHost(_)
            | Self::OpenChecksOnHost(_)
            | Self::CheckForUpdates
            | Self::RestartApp => None,
        }
    }
}

/// The palette's headings, in the order they show when nothing is typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteGroupKind {
    Overview,
    Steps,
    Files,
    Symbols,
    Actions,
}

impl PaletteGroupKind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Steps => "Steps",
            Self::Files => "Files",
            Self::Symbols => "Symbols",
            Self::Actions => "Actions",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteEntry {
    Place(JumpTarget),
    Action(PaletteAction),
}

/// The entries under one heading, best match first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteGroup {
    pub group: PaletteGroupKind,
    pub entries: Vec<PaletteEntry>,
}

/// Places and actions grouped by kind, the group holding the best match first; groups tie in reading
/// order, the actions last. A query that starts with `>` asks for actions only.
pub(super) fn palette(
    places: Vec<JumpTarget>,
    actions: &[PaletteAction],
    query: &str,
) -> Vec<PaletteGroup> {
    let (actions_only, query) = match query.trim_start().strip_prefix('>') {
        Some(rest) => (true, rest.trim()),
        None => (false, query),
    };
    let mut groups: Vec<(Rank, PaletteGroup)> = Vec::new();
    if !actions_only {
        for (rank, target) in ranked_places(places, query) {
            let kind = match target.place {
                JumpPlace::Overview => PaletteGroupKind::Overview,
                JumpPlace::StepTop => PaletteGroupKind::Steps,
                JumpPlace::File(_) | JumpPlace::Line(_) => PaletteGroupKind::Files,
                JumpPlace::Piece(_) => PaletteGroupKind::Symbols,
            };
            let entry = PaletteEntry::Place(target);
            match groups.iter_mut().find(|(_, group)| group.group == kind) {
                Some((_, group)) => group.entries.push(entry),
                None => groups.push((
                    rank,
                    PaletteGroup {
                        group: kind,
                        entries: vec![entry],
                    },
                )),
            }
        }
    }
    let actions = ranked_actions(actions, query);
    if let Some((rank, _)) = actions.first() {
        groups.push((
            *rank,
            PaletteGroup {
                group: PaletteGroupKind::Actions,
                entries: actions
                    .into_iter()
                    .map(|(_, action)| PaletteEntry::Action(action))
                    .collect(),
            },
        ));
    }
    groups.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
    groups.into_iter().map(|(_, group)| group).collect()
}

/// Like `rank`, on the actions' names.
fn ranked_actions(actions: &[PaletteAction], query: &str) -> Vec<(Rank, PaletteAction)> {
    SearchQuery::new(query).scored(actions.to_vec(), |action| vec![action.label().to_owned()])
}
