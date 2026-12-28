//! Every command the app answers to a key, in one table: what it does, its default keys, where the
//! keys work and where the shortcuts sheet lists it. The reviewer's `[keys]` change only the keys
//! (`Keymap`); the app binds from the keymap and the sheet reads it, so the two cannot drift apart.

use super::chord::{Chord, Key, Modifier};
use super::send_action::{SendAction, SendChoice, SendRole};

const fn key(face: char) -> Chord {
    Chord::key(Key::Printed(face))
}

const fn primary(face: char) -> Chord {
    key(face).with(Modifier::Primary)
}

const S: Chord = key('s');
const J: Chord = key('j');
const K: Chord = key('k');
const N: Chord = key('n');
const M: Chord = key('m');
/// Shift as a merge is weightier than marking a step read.
const SHIFT_M: Chord = M.with(Modifier::Shift);
const X: Chord = key('x');
const SHIFT_O: Chord = O.with(Modifier::Shift);
/// Shift for the buttons that start an agent or end a fix: heavier than a look or a read mark.
const U: Chord = key('u');
const SHIFT_U: Chord = U.with(Modifier::Shift);
const SHIFT_W: Chord = W.with(Modifier::Shift);
const SHIFT_R: Chord = R.with(Modifier::Shift);
const SHIFT_F: Chord = F.with(Modifier::Shift);
const SHIFT_X: Chord = X.with(Modifier::Shift);
/// Shift as it copies the link of what `G` opens.
const SHIFT_G: Chord = G.with(Modifier::Shift);
const W: Chord = key('w');
const V: Chord = key('v');
const R: Chord = key('r');
const L: Chord = key('l');
const O: Chord = key('o');
const D: Chord = key('d');
const F: Chord = key('f');
const C: Chord = key('c');
const T: Chord = key('t');
const G: Chord = key('g');
const I: Chord = key('i');
const P: Chord = key('p');
const QUESTION: Chord = key('?');
const OPEN_BRACKET: Chord = key('[');
const CLOSE_BRACKET: Chord = key(']');
const TAB: Chord = Chord::key(Key::Tab);
const SHIFT_TAB: Chord = TAB.with(Modifier::Shift);
const UP: Chord = Chord::key(Key::Up);
const DOWN: Chord = Chord::key(Key::Down);
const LEFT: Chord = Chord::key(Key::Left);
const RIGHT: Chord = Chord::key(Key::Right);
/// Alt, as the bare up and down arrows read through the focused change.
const ALT_UP: Chord = UP.with(Modifier::Alt);
const ALT_DOWN: Chord = DOWN.with(Modifier::Alt);
const A: Chord = key('a');
const PRIMARY_ENTER: Chord = Chord::key(Key::Enter).with(Modifier::Primary);
const PRIMARY_SHIFT_ENTER: Chord = PRIMARY_ENTER.with(Modifier::Shift);
const PRIMARY_ALT_ENTER: Chord = PRIMARY_ENTER.with(Modifier::Alt);
const PRIMARY_ALT_SHIFT_ENTER: Chord = PRIMARY_ALT_ENTER.with(Modifier::Shift);
const PRIMARY_ALT_A: Chord = primary('a').with(Modifier::Alt);
const PRIMARY_ALT_S: Chord = primary('s').with(Modifier::Alt);
const PRIMARY_ALT_G: Chord = primary('g').with(Modifier::Alt);
const PRIMARY_ALT_P: Chord = primary('p').with(Modifier::Alt);
const ESCAPE: Chord = Chord::key(Key::Escape);
const PRIMARY_R: Chord = primary('r');
const PRIMARY_K: Chord = primary('k');
const PRIMARY_OPEN_BRACKET: Chord = primary('[');
const PRIMARY_CLOSE_BRACKET: Chord = primary(']');
const PRIMARY_P: Chord = primary('p');
const PRIMARY_C: Chord = primary('c');
const PRIMARY_COMMA: Chord = primary(',');
const PRIMARY_W: Chord = primary('w');
const PRIMARY_Q: Chord = primary('q');
const PRIMARY_1: Chord = primary('1');
const PRIMARY_2: Chord = primary('2');
const PRIMARY_3: Chord = primary('3');

/// Where a command's keys work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyScope {
    /// On the page, while no box takes the typing and no overlay is open.
    Page,
    /// Anywhere in the review's window.
    Window,
    /// In a comment, reply or edit box.
    TextBox,
    /// Anywhere in the app, whichever of its windows has the focus.
    App,
    /// Anywhere in the review's window but a box that takes typing, which has its own: a comment
    /// box left open elsewhere on the page does not stop it.
    NotTyping,
}

impl KeyScope {
    /// Whether one key press can reach both, so one key cannot do two things there.
    pub fn overlaps(self, other: Self) -> bool {
        use KeyScope::{App, NotTyping, Page, TextBox, Window};
        match (self, other) {
            (App | Window, _)
            | (_, App | Window)
            | (TextBox, TextBox)
            | (Page | NotTyping, Page | NotTyping) => true,
            (TextBox, Page | NotTyping) | (Page | NotTyping, TextBox) => false,
        }
    }
}

/// The sheet's headings, in the order it shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ShortcutGroup {
    Navigate,
    Read,
    Comment,
    View,
    App,
}

impl ShortcutGroup {
    pub const ALL: [Self; 5] = [
        Self::Navigate,
        Self::Read,
        Self::Comment,
        Self::View,
        Self::App,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Navigate => "Navigate",
            Self::Read => "Read",
            Self::Comment => "Comment",
            Self::View => "View",
            Self::App => "App",
        }
    }
}

/// What a shortcut does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Command {
    NextScreen,
    PreviousScreen,
    /// The screen below in the sidebar, the first after the last, whether read or not.
    NextInSidebar,
    /// The screen above in the sidebar, the last before the first.
    PreviousInSidebar,
    HistoryBack,
    HistoryForward,
    NextUnreadStep,
    NextFinding,
    FindingsList,
    CommentsList,
    FilesList,
    NextChange,
    PreviousChange,
    ReadDown,
    ReadUp,
    Jump,
    ToggleRead,
    ToggleBoxRead,
    MarkFixed,
    CopyCode,
    AddToReview,
    CommentAndAskAgent,
    CommentNow,
    CommentAndAskAgentNow,
    AskAgent,
    SuggestChange,
    CloseBox,
    VerdictComment,
    VerdictApprove,
    VerdictRequestChanges,
    WrapLines,
    HideWhitespace,
    DiffLayout,
    MoreAbove,
    MoreBelow,
    ToggleRenderedView,
    TogglePieceLabels,
    ToggleFold,
    ToggleBoxFold,
    Settings,
    Shortcuts,
    OpenOnHost,
    CopyPrLink,
    /// What a window coming to the front reads, without leaving it.
    FetchLatest,
    OpenIssue,
    OpenPr,
    ShowTourAgent,
    UpdateTour,
    RefreshTour,
    WriteGuidedTour,
    RunAiReview,
    SwitchPr,
    ToggleDraft,
    ToggleAutoMerge,
    CloseWindow,
    Quit,
}

impl From<SendAction> for Command {
    fn from(action: SendAction) -> Self {
        match action {
            SendAction::AddToReview => Self::AddToReview,
            SendAction::CommentNow => Self::CommentNow,
            SendAction::SuggestChange => Self::SuggestChange,
            SendAction::CommentAndAskAgent => Self::CommentAndAskAgent,
            SendAction::CommentAndAskAgentNow => Self::CommentAndAskAgentNow,
            SendAction::AskAgent => Self::AskAgent,
        }
    }
}

impl Command {
    /// The send action a command runs in a comment or reply box.
    pub fn send_action(self) -> Option<SendAction> {
        match self {
            Self::AddToReview => Some(SendAction::AddToReview),
            Self::CommentNow => Some(SendAction::CommentNow),
            Self::SuggestChange => Some(SendAction::SuggestChange),
            Self::CommentAndAskAgent => Some(SendAction::CommentAndAskAgent),
            Self::CommentAndAskAgentNow => Some(SendAction::CommentAndAskAgentNow),
            Self::AskAgent => Some(SendAction::AskAgent),
            _ => None,
        }
    }

    /// The keys a command has with no `[keys]` entry. A send action holds Cmd+Enter while it is
    /// the primary one and Cmd+Shift+Enter while it is the secondary one; any other keeps a key of
    /// its own, which no main key can clash with.
    pub fn default_chords_for(self, choice: SendChoice) -> &'static [Chord] {
        let Some(action) = self.send_action() else {
            return self.default_chords();
        };
        match choice.role_of(action) {
            SendRole::Primary => &[PRIMARY_ENTER],
            SendRole::Secondary => &[PRIMARY_SHIFT_ENTER],
            SendRole::Other => match action {
                SendAction::AddToReview => &[PRIMARY_ALT_A],
                SendAction::CommentNow => &[PRIMARY_ALT_ENTER],
                SendAction::SuggestChange => &[PRIMARY_ALT_S],
                SendAction::CommentAndAskAgent => &[PRIMARY_ALT_G],
                SendAction::CommentAndAskAgentNow => &[PRIMARY_ALT_SHIFT_ENTER],
                SendAction::AskAgent => &[PRIMARY_ALT_P],
            },
        }
    }

    pub const ALL: [Self; 56] = [
        Self::NextScreen,
        Self::PreviousScreen,
        Self::NextInSidebar,
        Self::PreviousInSidebar,
        Self::HistoryBack,
        Self::HistoryForward,
        Self::NextUnreadStep,
        Self::NextFinding,
        Self::FindingsList,
        Self::CommentsList,
        Self::FilesList,
        Self::NextChange,
        Self::PreviousChange,
        Self::ReadDown,
        Self::ReadUp,
        Self::Jump,
        Self::ToggleRead,
        Self::ToggleBoxRead,
        Self::MarkFixed,
        Self::CopyCode,
        Self::AddToReview,
        Self::CommentAndAskAgent,
        Self::CommentNow,
        Self::CommentAndAskAgentNow,
        Self::AskAgent,
        Self::SuggestChange,
        Self::CloseBox,
        Self::VerdictComment,
        Self::VerdictApprove,
        Self::VerdictRequestChanges,
        Self::WrapLines,
        Self::HideWhitespace,
        Self::DiffLayout,
        Self::MoreAbove,
        Self::MoreBelow,
        Self::ToggleRenderedView,
        Self::TogglePieceLabels,
        Self::ToggleFold,
        Self::ToggleBoxFold,
        Self::Settings,
        Self::Shortcuts,
        Self::OpenOnHost,
        Self::CopyPrLink,
        Self::FetchLatest,
        Self::OpenIssue,
        Self::OpenPr,
        Self::ShowTourAgent,
        Self::UpdateTour,
        Self::RefreshTour,
        Self::WriteGuidedTour,
        Self::RunAiReview,
        Self::SwitchPr,
        Self::ToggleDraft,
        Self::ToggleAutoMerge,
        Self::CloseWindow,
        Self::Quit,
    ];

    /// Every way to press it unless the reviewer set other keys; the first is the one a button shows.
    pub fn default_chords(self) -> &'static [Chord] {
        match self {
            Self::NextScreen => &[RIGHT, J],
            Self::PreviousScreen => &[LEFT, K],
            Self::NextInSidebar => &[ALT_DOWN],
            Self::PreviousInSidebar => &[ALT_UP],
            Self::HistoryBack => &[PRIMARY_OPEN_BRACKET],
            Self::HistoryForward => &[PRIMARY_CLOSE_BRACKET],
            Self::NextUnreadStep => &[N],
            Self::NextFinding => &[SHIFT_F],
            Self::FindingsList => &[F],
            Self::CommentsList => &[C],
            Self::FilesList => &[T],
            Self::NextChange => &[TAB],
            Self::PreviousChange => &[SHIFT_TAB],
            Self::ReadDown => &[DOWN],
            Self::ReadUp => &[UP],
            Self::MoreAbove => &[OPEN_BRACKET],
            Self::MoreBelow => &[CLOSE_BRACKET],
            Self::ToggleRenderedView => &[R],
            Self::TogglePieceLabels => &[L],
            Self::ToggleFold => &[O],
            Self::ToggleBoxFold => &[SHIFT_O],
            Self::Jump => &[PRIMARY_K],
            Self::ToggleRead => &[M],
            Self::ToggleBoxRead => &[X],
            Self::MarkFixed => &[SHIFT_X],
            Self::CopyCode => &[PRIMARY_C],
            Self::AddToReview
            | Self::CommentAndAskAgent
            | Self::CommentNow
            | Self::CommentAndAskAgentNow
            | Self::AskAgent
            | Self::SuggestChange => self.default_chords_for(SendChoice::default()),
            Self::CloseBox => &[ESCAPE],
            Self::VerdictComment => &[PRIMARY_1],
            Self::VerdictApprove => &[PRIMARY_2],
            Self::VerdictRequestChanges => &[PRIMARY_3],
            Self::WrapLines => &[W],
            Self::HideWhitespace => &[S],
            Self::DiffLayout => &[V],
            Self::Settings => &[PRIMARY_COMMA],
            Self::Shortcuts => &[QUESTION],
            Self::OpenOnHost => &[G],
            Self::CopyPrLink => &[SHIFT_G],
            Self::FetchLatest => &[PRIMARY_R],
            Self::OpenIssue => &[I],
            Self::OpenPr => &[P],
            Self::ShowTourAgent => &[A],
            Self::UpdateTour => &[U],
            Self::RefreshTour => &[SHIFT_U],
            Self::WriteGuidedTour => &[SHIFT_W],
            Self::RunAiReview => &[SHIFT_R],
            Self::SwitchPr => &[PRIMARY_P],
            Self::ToggleDraft => &[D],
            Self::ToggleAutoMerge => &[SHIFT_M],
            Self::CloseWindow => &[PRIMARY_W],
            Self::Quit => &[PRIMARY_Q],
        }
    }

    /// Its key in the `[keys]` table of `config.toml`.
    pub fn config_name(self) -> &'static str {
        match self {
            Self::NextScreen => "next_screen",
            Self::PreviousScreen => "previous_screen",
            Self::NextInSidebar => "next_in_sidebar",
            Self::PreviousInSidebar => "previous_in_sidebar",
            Self::HistoryBack => "history_back",
            Self::HistoryForward => "history_forward",
            Self::NextUnreadStep => "next_unread_step",
            Self::NextFinding => "next_finding",
            Self::FindingsList => "findings_list",
            Self::CommentsList => "comments_list",
            Self::FilesList => "files_list",
            Self::NextChange => "next_change",
            Self::PreviousChange => "previous_change",
            Self::ReadDown => "read_down",
            Self::ReadUp => "read_up",
            Self::Jump => "jump",
            Self::ToggleRead => "toggle_read",
            Self::ToggleBoxRead => "toggle_box_read",
            Self::MarkFixed => "mark_fixed",
            Self::CopyCode => "copy_code",
            Self::AddToReview => "add_to_review",
            Self::CommentAndAskAgent => "comment_and_ask_agent",
            Self::CommentNow => "comment_now",
            Self::CommentAndAskAgentNow => "comment_and_ask_agent_now",
            Self::AskAgent => "ask_agent_only",
            Self::SuggestChange => "suggest_change",
            Self::CloseBox => "close_box",
            Self::VerdictComment => "verdict_comment",
            Self::VerdictApprove => "verdict_approve",
            Self::VerdictRequestChanges => "verdict_request_changes",
            Self::WrapLines => "wrap_lines",
            Self::HideWhitespace => "hide_whitespace",
            Self::DiffLayout => "diff_layout",
            Self::MoreAbove => "more_above",
            Self::MoreBelow => "more_below",
            Self::ToggleRenderedView => "toggle_rendered_view",
            Self::TogglePieceLabels => "toggle_piece_labels",
            Self::ToggleFold => "toggle_fold",
            Self::ToggleBoxFold => "toggle_box_fold",
            Self::Settings => "settings",
            Self::Shortcuts => "shortcuts",
            Self::OpenOnHost => "open_on_host",
            Self::CopyPrLink => "copy_pr_link",
            Self::FetchLatest => "fetch_latest",
            Self::OpenIssue => "open_issue",
            Self::OpenPr => "open_pr",
            Self::ShowTourAgent => "show_tour_agent",
            Self::UpdateTour => "update_tour",
            Self::RefreshTour => "refresh_tour",
            Self::WriteGuidedTour => "write_guided_tour",
            Self::RunAiReview => "run_ai_review",
            Self::SwitchPr => "switch_pr",
            Self::ToggleDraft => "toggle_draft",
            Self::ToggleAutoMerge => "toggle_auto_merge",
            Self::CloseWindow => "close_window",
            Self::Quit => "quit",
        }
    }

    /// A name the command was written under before, still read: `open_on_github`, from before the
    /// app named code hosts, and `ask_agent` and `ask_agent_now`, from before they were renamed to
    /// Comment and ask agent. Settings writes the new name in its place.
    pub fn former_config_name(self) -> Option<&'static str> {
        match self {
            Self::OpenOnHost => Some("open_on_github"),
            Self::CommentAndAskAgent => Some("ask_agent"),
            Self::CommentAndAskAgentNow => Some("ask_agent_now"),
            _ => None,
        }
    }

    pub fn of_config_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|command| {
            command.config_name() == name || command.former_config_name() == Some(name)
        })
    }

    pub fn scope(self) -> KeyScope {
        match self {
            Self::NextScreen
            | Self::PreviousScreen
            | Self::NextInSidebar
            | Self::PreviousInSidebar
            | Self::NextUnreadStep
            | Self::NextFinding
            | Self::FindingsList
            | Self::CommentsList
            | Self::FilesList
            | Self::NextChange
            | Self::PreviousChange
            | Self::ReadDown
            | Self::ReadUp
            | Self::ToggleRead
            | Self::ToggleBoxRead
            | Self::MarkFixed
            | Self::WrapLines
            | Self::HideWhitespace
            | Self::DiffLayout
            | Self::MoreAbove
            | Self::MoreBelow
            | Self::ToggleRenderedView
            | Self::TogglePieceLabels
            | Self::ToggleFold
            | Self::ToggleBoxFold
            | Self::Shortcuts
            | Self::OpenOnHost
            | Self::CopyPrLink
            | Self::OpenIssue
            | Self::OpenPr
            | Self::ShowTourAgent
            | Self::UpdateTour
            | Self::RefreshTour
            | Self::WriteGuidedTour
            | Self::RunAiReview
            | Self::ToggleDraft
            | Self::ToggleAutoMerge => KeyScope::Page,
            Self::Jump
            | Self::HistoryBack
            | Self::HistoryForward
            | Self::SwitchPr
            | Self::Settings
            | Self::FetchLatest
            | Self::CloseWindow => KeyScope::Window,
            Self::Quit => KeyScope::App,
            Self::AddToReview
            | Self::CommentAndAskAgent
            | Self::CommentNow
            | Self::CommentAndAskAgentNow
            | Self::AskAgent
            | Self::SuggestChange
            | Self::CloseBox
            | Self::VerdictComment
            | Self::VerdictApprove
            | Self::VerdictRequestChanges => KeyScope::TextBox,
            Self::CopyCode => KeyScope::NotTyping,
        }
    }

    pub fn group(self) -> ShortcutGroup {
        match self {
            Self::NextScreen
            | Self::PreviousScreen
            | Self::NextInSidebar
            | Self::PreviousInSidebar
            | Self::HistoryBack
            | Self::HistoryForward
            | Self::NextUnreadStep
            | Self::NextFinding
            | Self::FindingsList
            | Self::CommentsList
            | Self::FilesList
            | Self::NextChange
            | Self::PreviousChange
            | Self::ReadDown
            | Self::ReadUp
            | Self::Jump => ShortcutGroup::Navigate,
            Self::ToggleRead | Self::ToggleBoxRead | Self::MarkFixed | Self::CopyCode => {
                ShortcutGroup::Read
            }
            Self::AddToReview
            | Self::CommentAndAskAgent
            | Self::CommentNow
            | Self::CommentAndAskAgentNow
            | Self::AskAgent
            | Self::SuggestChange
            | Self::CloseBox
            | Self::VerdictComment
            | Self::VerdictApprove
            | Self::VerdictRequestChanges => ShortcutGroup::Comment,
            Self::WrapLines
            | Self::HideWhitespace
            | Self::DiffLayout
            | Self::MoreAbove
            | Self::MoreBelow
            | Self::ToggleRenderedView
            | Self::TogglePieceLabels
            | Self::ToggleFold
            | Self::ToggleBoxFold => ShortcutGroup::View,
            Self::Settings
            | Self::Shortcuts
            | Self::OpenOnHost
            | Self::CopyPrLink
            | Self::FetchLatest
            | Self::OpenIssue
            | Self::OpenPr
            | Self::ShowTourAgent
            | Self::UpdateTour
            | Self::RefreshTour
            | Self::WriteGuidedTour
            | Self::RunAiReview
            | Self::SwitchPr
            | Self::ToggleDraft
            | Self::ToggleAutoMerge
            | Self::CloseWindow
            | Self::Quit => ShortcutGroup::App,
        }
    }

    /// What the sheet says it does.
    pub fn label(self) -> &'static str {
        match self {
            Self::NextScreen => "Next screen; marks the step read once you saw its end",
            Self::PreviousScreen => "Previous screen",
            Self::NextInSidebar => "Next screen in the sidebar, round to the first after the last",
            Self::PreviousInSidebar => {
                "Previous screen in the sidebar, round to the last before the first"
            }
            Self::HistoryBack => "Back to where you came from, like the mouse's back button",
            Self::HistoryForward => "Forward again after Back, like the mouse's forward button",
            Self::NextUnreadStep => {
                "Next unread step; once every step is read, marks a re-review done where it may be"
            }
            Self::NextFinding => "Go to the next finding of the AI review, most severe first",
            Self::FindingsList => "List the findings of the AI review",
            Self::CommentsList => "List every comment thread, to go to one",
            Self::FilesList => "List the changed files as a tree, to go to one",
            Self::NextChange => "Focus the next change",
            Self::PreviousChange => "Focus the previous change",
            Self::ReadDown => {
                "Scroll down through the focused change, then focus the next; past the last, scroll the page"
            }
            Self::ReadUp => {
                "Scroll up through the focused change, then focus the previous; before the first, scroll the page"
            }
            Self::Jump => "Jump to a step, file, symbol or action",
            Self::ToggleRead => "Mark the step as read, or unread",
            Self::ToggleBoxRead => "Mark the focused change's file box as read, or unread",
            Self::MarkFixed => {
                "Accept the tour agent's fix of the finding you went to, or the first fixed one on screen"
            }
            Self::CopyCode => "Copy the selected code",
            Self::AddToReview => "Add the comment or reply to your review",
            Self::CommentAndAskAgent => "Add it and ask your agent",
            Self::CommentNow => "Post the comment or reply at once, without your review",
            Self::CommentAndAskAgentNow => "Post it at once and ask your agent",
            Self::AskAgent => "Ask your agent without posting anything",
            Self::SuggestChange => "Put the commented lines in the box as a suggestion",
            Self::CloseBox => "Leave the box you are typing in",
            Self::VerdictComment => "In Finish review, send the review as a comment",
            Self::VerdictApprove => "In Finish review, approve",
            Self::VerdictRequestChanges => "In Finish review, request changes",
            Self::WrapLines => "Wrap long lines",
            Self::HideWhitespace => "Hide whitespace-only changes",
            Self::DiffLayout => "Show the diff side by side, or in one column",
            Self::MoreAbove => "Show more lines above the focused change",
            Self::MoreBelow => "Show more lines below the focused change",
            Self::ToggleRenderedView => "Show the focused change's file rendered, or as code",
            Self::TogglePieceLabels => "Show or hide the piece labels in the focused change's file",
            Self::ToggleFold => "Open all the pieces of a folded step, or fold them again",
            Self::ToggleBoxFold => "Open or fold the focused change's file box",
            Self::Settings => "Settings",
            Self::Shortcuts => "This list of shortcuts",
            Self::OpenOnHost => "Open the pull request on its code host",
            Self::CopyPrLink => "Copy the pull request's link",
            Self::FetchLatest => "Fetch the latest from the code host",
            Self::OpenIssue => "Open the related issue, or list them when there are several",
            Self::SwitchPr => "Switch to another pull request or local review",
            Self::OpenPr => "Ask your agent to open a pull request for the branch",
            Self::ShowTourAgent => "Show the tour agent's terminal",
            Self::UpdateTour => "Update the tour to the new commits",
            Self::RefreshTour => "Ask the tour agent to refresh the steps an update left stale",
            Self::WriteGuidedTour => "Ask the tour agent to write a guided tour, or try again",
            Self::RunAiReview => "Run the AI review, or run it again",
            Self::ToggleDraft => {
                "Convert the pull request to a draft, or mark it ready; press again to confirm"
            }
            Self::ToggleAutoMerge => {
                "Turn auto-merge on or off, or merge now when nothing blocks it; press again to confirm"
            }
            Self::CloseWindow => "Close the window and quit",
            Self::Quit => "Quit",
        }
    }
}

/// The sheet's commands under one heading, in table order.
pub fn in_group(group: ShortcutGroup) -> impl Iterator<Item = Command> {
    Command::ALL
        .into_iter()
        .filter(move |command| command.group() == group)
}
