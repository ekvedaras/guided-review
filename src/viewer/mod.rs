//! The viewer core: everything the app does, with no GPUI in it.
//! Views read its state and send it user actions; tests drive it the same way.

mod active_pr;
mod agent_refresh;
mod ai_review;
mod ai_review_run;
mod app_state;
mod app_window;
mod avatars;
mod branch_link;
mod cancel;
mod capability;
mod carried;
mod clone_offer;
mod code_link;
mod code_sample;
mod comment_desk;
mod comment_send;
mod comments;
mod comments_list;
mod conversation;
mod diff_display;
mod diff_fence;
mod diff_layout;
mod diff_line;
mod disk_news;
mod display_options;
mod draft_follow;
mod file_block;
mod file_code;
mod file_kind;
mod file_tree;
mod files_list;
mod finding_decisions;
mod finding_follow;
mod finding_placement;
mod finding_threads;
mod findings_list;
mod finish_review;
mod fix_requests;
mod focused_change;
mod fuzzy;
mod guided_tour;
mod hand_offs;
mod hidden_text;
mod highlight;
mod host_outage;
mod host_pictures;
mod image_preview;
mod intent;
mod jump;
mod kept_reviews;
mod kept_values;
mod line_location;
mod local_row;
#[cfg(feature = "snapshots")]
mod local_task_staging;
mod local_thread_store;
mod local_threads;
mod markdown;
mod merging;
mod move_offer;
mod move_to_pr;
mod name_card;
mod name_code;
mod name_desk;
mod name_highlights;
mod name_hover;
mod new_commits;
mod no_host;
mod outdated_lines;
mod overview;
mod page;
mod piece_diff;
mod piece_labels;
mod ports;
mod pr_controls;
mod pr_notes;
mod pr_origin;
mod pr_reviewers;
mod pr_status;
mod pr_switcher;
mod presence;
mod press_again;
mod problems;
mod reactions;
mod refresh;
mod refresh_brief;
mod related_issues;
mod relevant_prs;
mod remembered_prs;
mod rendered_view;
mod reopen_after_save;
mod replacing_jobs;
mod review;
mod review_agents;
mod review_builder;
mod review_place;
mod review_state;
mod review_thread;
mod reviewing_mark;
mod row_selection;
mod saved_settings;
mod saved_state;
mod screen;
mod screen_fold;
mod screen_travel;
mod scrolled_list;
mod settings;
mod settings_page;
mod stations;
mod step_page;
mod suggestion;
mod switch_to_guided;
mod thread_actions;
mod threads;
mod toasts;
mod toolbar_fit;
mod tour_agent;
mod tour_writing;
mod typing_save;
mod used_findings;
mod viewed_sync;
mod visits;
mod word_diff;
mod work_agenda;
mod written_on;

pub use crate::code_theme::{CodeScheme, CodeTheme};
pub use crate::diff_layout::DiffLayout;
pub use crate::keys::{Chord, Key, KeyCap, Modifier, Modifiers};
pub use crate::keys::{Command, KeyScope, ShortcutGroup, in_group};
pub use crate::keys::{KeyChanges, KeyProblem, Keymap, PlannedSend, ResolvedKeymap, WrittenKeys};
pub use crate::keys::{SendAction, SendChoice, SendRole};
pub use crate::merge_method::MergeMethod;
pub use crate::more_lines::{MoreLines, MoreLinesEntry};
pub use active_pr::WritingFact;
pub use active_pr::{ActivePr, BuildTicket, Finished, OpenDecision, OpenOutcome, WriteDecision};
pub use agent_refresh::{Pace, TourAgentRefresh};
pub use ai_review::AiReview;
pub use ai_review_run::{
    AiReviewAction, AiReviewRefusal, AiReviewRun, AiReviewStage, RunningReview,
};
pub use app_state::AppStateFile;
pub use app_window::{
    AfterClose, AppWindow, FailedBuild, Relaunched, ShowBuilding, ShowReview, ShowSettings,
    ShowSwitcher, ShowWriting,
};
pub use avatars::{AvatarOutcome, AvatarPort, AvatarRequest, Avatars};
pub use branch_link::{BranchOffer, local_reviews_of_repo};
pub use cancel::{Cancel, RefreshCancelled};
pub use capability::{Capability, HostCapabilities};
pub use clone_offer::{CloneJob, CloneOffer, CloneOfferState};
pub use code_link::{
    CodeLink, CodeOnWeb, CodeOpener, Destination, IdeCaveat, NotInIde, Opened, WorkingCopy,
};
pub use code_sample::{SampleKind, SampleLine, code_sample};
pub use comment_desk::{BoxState, CommentBox, CommentGesture, TextBox, land_elsewhere};
pub use comment_send::{CommentOutcome, CommentRequest};
pub use comments::Audience;
pub use comments::{
    CommentDraft, CommentPlace, CommentProblem, CommentRefusal, CommentResult, QueuedComment,
    SendMode, Sending,
};
pub use comments_list::{
    CommentsList, CommentsListRow, CommentsRowMarks, CommentsSection, ScreenGroup, ThreadVisit,
};
pub use conversation::{Conversation, ConversationEntry, EntryKind, EntryView};
pub use diff_display::{
    ChangeId, Declaration, DiffHunk, Edge, FilesAtHead, FilesAtHeadRequest, HiddenLines,
    HiddenScope, MoreContext, hidden_lines_after, hidden_lines_before,
};
pub use diff_fence::{FenceLine, fence_lines};
pub use diff_line::{DiffLine, LineKind, RowView};
pub use disk_news::{DiskNews, DiskOffer};
pub use display_options::DisplayOptions;
pub use display_options::Focus;
pub use file_block::FileBlock;
pub use file_code::{FILE_LINES_AT_MOST, FileCode, FileCodeRequest};
pub use file_kind::FileKind;
pub use file_tree::{FileTree, FolderPath, TreeRow, TreeRowKind};
pub use files_list::{FilePlace, FilesList, FilesListRow, FilesListRowKind, ListedFile};
pub use finding_decisions::{Fate, FindingDecision, FindingDecisions};
pub use finding_threads::{
    FindingThread, FindingThreads, NoQuestion, WhyAuthor, WhyDeliveryOutcome, WhyDeliveryRequest,
    WhyMessage, WhyReply, WhyState,
};
pub use findings_list::{Batch, FindingLine, FindingsList, FindingsListRow};
pub use finish_review::{
    ApproveWarning, FinishAction, FinishOutcome, FinishRefusal, FinishRequest, FinishResult,
    ReviewVerdict,
};
pub use fix_requests::{
    FixNote, FixReply, FixRequest, FixRequests, FixState, FixTiming, NoFixRequest,
};
pub use focused_change::{ChangeInView, PageChange, ReadStep};
pub use fuzzy::{Found, MatchKind, Rank, SearchQuery, byte_runs};
pub use guided_tour::{GuidedTourBanner, GuidedTourProgress, GuidedTourRefusal, GuidedTourStage};
pub use hand_offs::{
    AgentReplied, AgentReplyDone, AgentReplyRefused, AgentReplyRequest, HandOff, HandOffButton,
    HandOffId, HandOffState, HandOffs, HandToAgentRefused, NotAHandOffId, ReplyPlacement, Reviewed,
    SeenMark, ThreadMessage,
};
pub use hidden_text::{HiddenPart, HiddenText};
pub use highlight::{
    Capture, HighlightRequest, Highlights, Span, highlight_file_lines, highlight_snippet,
};
pub use host_outage::Read;
pub use host_outage::{Affected, Outage, OutageCause, backoff};
pub use host_pictures::{
    FetchedHostPicture, HostPicture, HostPictureFetch, HostPicturePort, HostPictures,
};
pub use image_preview::{
    ImageCache, ImageMark, ImagePreview, ImagePreviewRequest, ImageSide, LoadedImage,
};
pub use intent::{
    Effect, FileToggle, Intent, Overlay, Refusal, Reopening, RestartArgs, ReviewChange,
    SettingsSheet, WindowMoment,
};
pub use jump::{
    JumpPlace, JumpTarget, PaletteAction, PaletteEntry, PaletteGroup, PaletteGroupKind,
};
pub use kept_reviews::{DiskStamp, KeptReviews, REVIEWS_KEPT};
pub use line_location::{LineLocation, Side};
pub use local_row::LocalRow;
#[cfg(feature = "snapshots")]
pub use local_task_staging::{stage_answered_task, stage_held_back_task, stage_queued_task};
pub use local_thread_store::{LocalThreadStore, ThreadHome, ThreadHomes};
pub use local_threads::{LocalAuthor, LocalThreads};
pub use markdown::{AlertKind, Block, CellPart, ColumnAlignment, Markdown, Run, Table, TableCell};
pub use merging::{
    AutoMerge, MergeChange, MergeMethods, MergeOffer, MergeRefusal, Mergeability, Merging,
};
pub use move_offer::{MoveFrom, MoveHereOffer, MoveOffer, StartedMove};
pub use move_to_pr::{DropLocalReview, PickPullCodeSource, PrMover, let_go_of_unread_snapshots};
pub use name_card::{
    CardNote, CardRow, DefinitionCard, DefinitionRow, FoundNames, NameTarget, ServerQuestion,
    Snippet, UsageFile, UsageLine,
};
pub use name_code::{BODY_LINES_AT_MOST, CodePane, CodeRun, PaneLine, USAGE_CONTEXT_LINES};
pub use name_desk::{HoveredName, NameOutcome, NameUnderPointer, NameWaiting, NameWork};
pub use name_highlights::NameHighlights;
pub use name_highlights::USAGES_SHOWN;
pub use name_hover::{HoverTicket, NameHover};
pub use new_commits::{PickCodeSource, catch_up_findings, repin_tour};
pub use no_host::NoHost;
pub use outdated_lines::{FollowedLines, follow_outdated};
pub use overview::{OverviewFile, OverviewPage, OverviewStats};
pub use page::{
    BinaryFileRow, BoxEdges, BoxFold, DiagramRow, FindingRow, FixesOffer, FoldControl,
    FullDiffControl, HunkGapRow, Page, PageRow, PieceHeading, PieceLabel, PieceMarks, PinnedHeader,
    ReviewerSummaryRow, RouteStopRow, ScreenFooter, SelectedRows, ShownLine, ShownPair,
    StepHeading, StepIntro, StepNotes, SummaryColumns, SummaryStatsRow, ThreadRowPlace, Toolbar,
    line_count, pluralised, signed_count,
};
pub use piece_diff::PieceDiff;
pub use piece_labels::{LabelSwitch, PieceLabels, TINY_PIECE_LINES};
pub use ports::{
    ChangeRequestsPort, ChangeTipsPort, ClonePort, CodeHost, CommentReactionsPort,
    ConversationPort, HostError, HostedCodePort, IssueDetailsPort, MergingPort, NoAccess,
    PictureUploadPort, PullOfBranch, PullRequestDescriptionPort, PullRequestOriginPort,
    PullRequestReactionsPort, PullRequestStatusPort, PullsOfBranchPort, RefreshWriter,
    RelevantPullRequestsPort, Resolution, ReviewThreadsPort, ReviewWritesPort, Viewed, ViewedFile,
    ViewedFilesPort, ViewedState,
};
pub use pr_notes::{NoteSubject, NotesButton, ToNotes, ToNotesOutcome, with_diagram_in_notes};
pub use pr_origin::{HeadBranch, MergeRoute, PrAuthor, PullRequestOrigin};
pub use pr_reviewers::{
    CLAMPED_BODY_LINES, PullRequestReviews, ReviewOutcome, ReviewRecord, Reviewer, ReviewerKind,
    ReviewerLine, ReviewerStatus, ReviewersOnHost, Stance, StanceAge, Standing, SubmittedReview,
    Whose, YourReview,
};
pub use pr_status::{
    CHECKS_SHOWN, CheckList, CheckRun, CheckState, Checks, OpenPrStatus, PrStatus, Readiness,
};
pub use pr_switcher::{
    LineAnchor, ListLine, NotPickable, Pick, PrSwitcher, RowKind, SwitcherRow, TourFact,
};
pub use presence::{Closing, Motion, Presence, Shown, Stretch, Ticket};
pub use press_again::{CONFIRM_WITHIN, PressStep};
pub use problems::{Announcement, Problem, ProblemKind, Problems, announcements};
pub use reactions::{Reaction, ReactionChange, ReactionCount};
pub use refresh::TourRefresher;
pub use refresh_brief::{RefreshBrief, StaleStep};
pub use related_issues::{IssueDetails, IssueState, PullRequestIssues, RelatedIssue};
pub use relevant_prs::{PrState, RelevantPullRequest, RelevantPullRequests, WhyListed};
pub use remembered_prs::RememberedPullRequestsFile;
pub use rendered_view::{BlockChange, FileView, RenderedBlock, Rendering, ViewSwitch};
pub use reopen_after_save::{
    Departure, InFlight, Reopen, ReopenAfterSave, RestartGuard, RestartStep,
};
pub use replacing_jobs::RepinnedTour;
pub use replacing_jobs::{
    AfterJob, JobOutcome, JobProgress, ReplacingJob, ReplacingJobs, StartedJob,
};
pub use review::{
    DEFAULT_WHY_QUESTION, FindingRefusal, FindingsBatch, OldHead, ReadProgress, ReadUnit,
    ReadingPlace, Review, RouteStop, SafetyNetSize, SidebarEntry, SidebarStep, StepId,
    SummaryStats, TourLead, UnreadFile, UnreadStep, WhyAsked,
};
pub use review_agents::ReviewAgents;
pub use review_builder::ReviewBuilder;
pub use review_builder::TourReloader;
pub use review_place::{CheckoutPort, ReviewPlace};
pub use review_state::{ReadTick, RepinRecord, ReviewState, ReviewStateFile};
pub use review_thread::{CommentId, ReviewThread, ThreadComment, ThreadId};
pub use reviewing_mark::ReviewingMarkRemoval;
pub use row_selection::{RowSelection, SelectedLines};
pub use saved_settings::{Applies, SavedChanges, Setting};
pub use saved_state::RepinRunning;
pub use screen::{NextScreen, ReadSubject, Screen};
pub use screen_fold::ScreenFold;
pub use screen_travel::{Arrival, ScreenTravel, Travel};
pub use scrolled_list::{HoveredLine, ListCursor, ScrolledLine, ScrolledList};
pub use settings::{
    CloneRow, CloneRowProblem, LanguageServersRow, SaveOutcome, SettingProblem, Settings,
};
pub use settings_page::{SettingsPage, SettingsPlace};
pub use stations::{Station, StationHealth, StationKind, Stations, waited};
pub use step_page::{FilePage, SafetyNetPage, SinceRead, StepPage};
pub use switch_to_guided::TourSwitcher;
pub use thread_actions::TourFreshness;
pub use thread_actions::{
    ThreadAction, ThreadActionOutcome, ThreadActionRequest, ThreadActionResult,
};
pub use threads::ThreadView;
pub use toasts::{Note, ReviewToasts, Toast, ToastId, ToastTone, Toasts};
pub use toolbar_fit::{ActionForm, ActionWidths, fit_actions};
pub use tour_agent::OpenOrigin;
pub use tour_agent::{
    AgentChoice, AgentLinkOff, AgentRole, AgentStatus, AppAgent, ChoiceMarks, HerdrRefused,
    LiveTerminal, OwnAgentHandOff, ReviewAgentStart, SendOutcome, TerminalId, TourAgentPort,
    TourAgentStart, TourAgentState, TourAgents, TourKind, WriterHandOver,
};
pub use tour_writing::{TourWriting, WritingPhase, WritingStage};
pub use typing_save::TypingSave;
pub use used_findings::UsedFinding;
pub use viewed_sync::{SyncOutcome, SyncRequest};
pub use visits::ReadingSpot;
pub use work_agenda::{
    AGENT_LINK_RECHECK, AGENT_START_RETRY, AGENT_TURN_READ_DELAY, AfterLanding, HOST_RECHECK,
    PULL_OF_BRANCH_RETRY, PUSH_DEBOUNCE, WORKING_TREE_RECHECK, Work, WorkKind, WorkOutcome,
    WorkPorts,
};
