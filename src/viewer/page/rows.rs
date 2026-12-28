//! What each row of a page is. Rows are stored one per line of a page, so a payload much bigger than
//! a pointer goes behind an `Arc`.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use crate::file_path::FilePath;
use crate::findings::{FindingId, Severity};
use crate::local_facts::LocalChange;
use crate::pieces::PieceId;
use crate::tour::Step;
use crate::viewer::SearchQuery;
use crate::viewer::finding_threads::WhyMessage;
use crate::viewer::{
    Capture, CodeLink, CommentPlace, CommentProblem, DiffLayout, DiffLine, EntryView, HiddenLines,
    LabelSwitch, LineKind, LineLocation, Markdown, NextScreen, NotesButton, OverviewPage,
    QueuedComment, ReadSubject, RenderedBlock, Screen, Side, StepId, SummaryStats, ThreadView,
    TourLead, ViewSwitch,
};

#[derive(Clone)]
pub enum PageRow {
    /// A basic tour's first screen, all of it.
    Overview(Arc<OverviewPage>),
    SummaryTitle(Arc<str>),
    SummaryStats(Arc<SummaryStatsRow>),
    SummaryBullet(Arc<str>),
    RouteHeading,
    RouteStop(Arc<RouteStopRow>),
    TourLead(Arc<TourLead>),
    /// The summary's rows down to the reviewer summary, with the PR description as a column of its own,
    /// so a wide window puts the description beside them.
    SummaryColumns(Arc<SummaryColumns>),
    StepHeading(Arc<StepHeading>),
    StepIntro(Arc<StepIntro>),
    /// Its height follows the drawing; the layout re-measures it when the drawing changes.
    RepinNotes {
        gone_pieces: usize,
        text_may_be_old: bool,
    },
    Toolbar(Arc<Toolbar>),
    SafetyNetIntro,
    PieceHeader(Arc<PieceHeading>),
    /// Inside a file block of several pieces: where the next piece starts.
    PieceMarker(Arc<PieceHeading>),
    /// In the change since the read, a piece without lines was not touched since.
    NoChangeSinceRead,
    BinaryFile(Arc<BinaryFileRow>),
    /// The pictures of an image file; comments on the whole file hang under it.
    Image {
        path: FilePath,
        is_loaded: bool,
    },
    OnlyWhitespace,
    /// A top-level block of a Markdown file in its rendered view.
    RenderedBlock(Arc<RenderedBlock>),
    /// A Markdown file in its rendered view whose text is not read yet.
    RenderedFileWaiting,
    HunkGap(Arc<HunkGapRow>),
    Line(Arc<ShownLine>),
    /// A line of the side-by-side diff: base on the left, head on the right.
    LinePair(Arc<ShownPair>),
    /// Under its line inside the piece box, or after the code.
    Thread {
        view: Arc<ThreadView>,
        place: ThreadRowPlace,
        /// Of the reply box, if open; its text is read from the review when drawn.
        reply_lines: Option<usize>,
    },
    QueuedComment(Arc<QueuedComment>),
    /// A finding of the AI review, under its line inside the piece box, or after the code.
    Finding(Arc<FindingRow>),
    /// A comment box; its text is read from the review when drawn, so only its line count is a part of the row.
    Composer {
        place: Arc<CommentPlace>,
        text_lines: usize,
        problem: Option<CommentProblem>,
        is_sending: bool,
    },
    /// The space under a piece box; the box's last row draws its bottom edge.
    PieceEnd,
    /// The PR's conversation, under the summary or the overview: its heading with the number of
    /// entries, each entry, then the box to say something in it, closed or with its lines.
    ConversationHeading(usize),
    ConversationEntry(Arc<EntryView>),
    ConversationComposer {
        text_lines: Option<usize>,
    },
    ScreenFooter(Arc<ScreenFooter>),
}

/// Where a thread's row sits on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThreadRowPlace {
    /// Hangs under the line it is about.
    UnderLine,
    /// Has no line to hang under: follows the step's code, or for a file comment heads its file's box.
    AfterCode,
}

/// A finding of the AI review as a page shows it.
#[derive(Debug, Clone)]
pub struct FindingRow {
    pub id: FindingId,
    pub severity: Severity,
    /// Markdown, as the review agent wrote it.
    pub body: Arc<str>,
    pub place: ThreadRowPlace,
    /// Where the fix the reviewer asked for is, when one was asked for.
    pub fix: Option<Arc<str>>,
    /// False while a fix is asked for or under way.
    pub can_fix: bool,
    /// Use, Use as is and Dismiss: false while a fix is asked for or under way.
    pub can_decide: bool,
    pub fixes_offer: FixesOffer,
    /// The tour agent fixed it: the reviewer accepts the fix, or asks for more.
    pub can_mark_fixed: bool,
    /// The tour agent asked something before fixing and waits for the reviewer's answer.
    pub can_answer_fix: bool,
    /// Ask why: the questions and the review agent's answers, oldest first.
    pub thread: Arc<[WhyMessage]>,
    /// The reviewer's picture on the host, beside their own words in `thread`.
    pub viewer_picture: Option<Arc<str>>,
    /// Where the latest question is, once one was asked.
    pub asked: Option<Arc<str>>,
    /// False while a question waits for its answer.
    pub can_ask_why: bool,
    /// Set when new commits changed its lines: what they said when the review agent wrote it.
    pub outdated: Option<Arc<[String]>>,
}

/// Add to fixes or Remove from fixes on a finding; neither once its fix was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FixesOffer {
    Add,
    Remove,
    None,
}

pub struct StepHeading {
    pub id: StepId,
    pub title: Arc<str>,
    /// "Step 3 of 10"; `None` when the step is not in the reading order.
    pub number: Option<(usize, usize)>,
    pub is_ticked: bool,
    /// A step whose pieces all went away in a re-pin.
    pub is_gone: bool,
    /// Skim and ticked steps fold by a click on their title.
    pub folds_on_title_click: bool,
}

/// The controls over a screen's pieces, in one row.
pub struct Toolbar {
    /// The file a basic tour's screen shows, which the reviewer can comment on as a whole.
    pub comment_on_file: Option<FilePath>,
    pub fold: Option<FoldControl>,
    pub full_diff: Option<FullDiffControl>,
    /// `None` where no code is shown.
    pub ignores_whitespace: Option<bool>,
    /// `None` where no code is shown.
    pub wraps_lines: Option<bool>,
    /// `None` where no code is shown.
    pub diff_layout: Option<DiffLayout>,
    /// Where a local review's change to the shown file comes from; `None` for a PR and off a file screen.
    pub change: Option<LocalChange>,
}

#[derive(Hash)]
pub struct FoldControl {
    pub step: StepId,
    pub is_folded: bool,
    pub piece_count: usize,
}

#[derive(Hash)]
pub struct FullDiffControl {
    pub subject: ReadSubject,
    pub is_showing_full_diff: bool,
}

/// The way on at the end of a screen.
#[derive(Hash)]
pub struct ScreenFooter {
    /// The step that is ticked on the way on: the open step, if not read yet.
    pub ticks: Option<ReadSubject>,
    pub has_previous: bool,
    pub next: Option<NextScreen>,
    /// A basic tour's file screen: its number among the files, and how many files there are.
    pub file_place: Option<(usize, usize)>,
    /// On the last screen: the end of the tour once every step is read, else the way back to the
    /// first step left unread.
    pub lead: Option<TourLead>,
    /// Steps, or a basic tour's files, not read yet.
    pub unread_left: usize,
}

/// The summary's strip of counts, each cut when the page is built.
#[derive(Hash)]
pub struct SummaryStatsRow {
    pub steps: Arc<str>,
    pub files: Arc<str>,
    pub added: Arc<str>,
    pub removed: Arc<str>,
    /// `None` when no thread is open.
    pub open_threads: Option<Arc<str>>,
    /// After a switch from a basic tour: how many steps start read.
    pub started_read: Option<Arc<str>>,
}

/// A count of lines after its sign; nothing added or removed is a plain `0`.
pub fn signed_count(sign: char, count: usize) -> String {
    if count == 0 {
        "0".to_owned()
    } else {
        format!("{sign}{count}")
    }
}

impl SummaryStatsRow {
    pub(super) fn of(stats: SummaryStats, started_read: Option<usize>) -> Self {
        Self {
            steps: pluralised(stats.steps, "step", "steps").into(),
            files: pluralised(stats.files, "file changed", "files changed").into(),
            added: signed_count('+', stats.added_lines).into(),
            removed: signed_count('\u{2212}', stats.removed_lines).into(),
            open_threads: (stats.open_threads > 0)
                .then(|| pluralised(stats.open_threads, "open thread", "open threads").into()),
            started_read: started_read
                .filter(|steps| *steps > 0)
                .map(|steps| pluralised(steps, "step starts read", "steps start read").into()),
        }
    }
}

/// One stop of the summary's route list.
#[derive(Hash)]
pub struct RouteStopRow {
    pub id: StepId,
    pub number: Arc<str>,
    pub title: Arc<str>,
    pub why: Arc<str>,
    /// "+2 details"; `None` with none.
    pub details: Option<Arc<str>>,
    pub is_read: bool,
    pub has_check: bool,
    pub is_first: bool,
    pub is_last: bool,
}

/// The fold of one file box of a step or of a file screen.
#[derive(Clone, Hash)]
pub struct BoxFold {
    pub screen: Screen,
    pub path: FilePath,
    pub is_folded: bool,
    /// The reviewer marked this box read (a step's box, or the file of a file screen).
    pub is_read: bool,
}

pub struct PieceHeading {
    /// Set on the header of a file box in a step; the safety net does not fold.
    pub fold: Option<BoxFold>,
    pub piece: PieceId,
    pub label: PieceLabel,
    pub path: FilePath,
    /// "changed" or "new" after a re-pin.
    pub repin_label: Option<&'static str>,
    pub code_link: Option<CodeLink>,
    /// Set on the header of a box whose file can be rendered.
    pub view: Option<ViewSwitch>,
    /// Set on the header of a code box of several pieces.
    pub labels: Option<LabelSwitch>,
}

/// A piece's name cut into what is shown, once, so drawing shares the text instead of copying it.
#[derive(Debug, Clone)]
pub struct PieceLabel {
    /// With its trailing slash, or empty at the repo root.
    pub folder: Arc<str>,
    pub file_name: Arc<str>,
    pub symbol: Option<Arc<str>>,
    /// The last part of the symbol: `total` of `Order::total`.
    pub symbol_name: Option<Arc<str>>,
    /// A part the tour numbers (`hunk-1`) where the file has no symbol to name it by; the number
    /// means nothing to the reader, so it is not shown.
    pub is_part: bool,
    /// What names a numbered part where the page can tell: the section a Markdown part sits in,
    /// else its first line. Set only on the markers of a folded box, which have no code to name them.
    pub part_name: Option<Arc<str>>,
}

/// Chars of a piece label's parts that a search matched.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PieceMarks {
    pub symbol_name: Vec<usize>,
    pub folder: Vec<usize>,
    pub file_name: Vec<usize>,
}

impl PieceLabel {
    pub fn of(id: &PieceId) -> Self {
        Self {
            folder: id.folder().into(),
            file_name: id.file_name().into(),
            symbol: id.symbol_path().filter(|_| !id.is_hunk()).map(Arc::from),
            symbol_name: id.symbol_name().filter(|_| !id.is_hunk()).map(Arc::from),
            is_part: id.is_hunk(),
            part_name: None,
        }
    }

    /// The letters of what is shown (the symbol's name, the folder, the file name) that the query's
    /// words match, each word in the part it matches best.
    pub fn matched_by(&self, query: &SearchQuery) -> PieceMarks {
        let mut marks = query
            .highlights_in(&[
                self.symbol_name.as_deref().unwrap_or_default(),
                &self.folder,
                &self.file_name,
            ])
            .into_iter();
        PieceMarks {
            symbol_name: marks.next().unwrap_or_default(),
            folder: marks.next().unwrap_or_default(),
            file_name: marks.next().unwrap_or_default(),
        }
    }

    pub(super) fn named_as_part(mut self, name: Option<Arc<str>>) -> Self {
        self.part_name = name;
        self
    }

    /// What a marker inside a box of several pieces names: the symbol, the file for a whole-file
    /// piece, and for a numbered part only its `part_name`, as the gap above it already sets it apart.
    pub fn shown_name(&self) -> Option<Arc<str>> {
        self.symbol
            .clone()
            .or_else(|| self.part_name.clone())
            .or_else(|| (!self.is_part).then(|| Arc::clone(&self.file_name)))
    }
}

pub struct BinaryFileRow {
    pub piece: Arc<str>,
    pub link: CodeLink,
}

/// A local review has no PR description, so its buttons that add to PR notes are `None`.
pub struct ReviewerSummaryRow {
    pub markdown: Markdown,
    pub notes_button: Option<NotesButton>,
    pub picture_buttons: Arc<BTreeMap<PathBuf, NotesButton>>,
}

pub struct DiagramRow {
    pub step: StepId,
    pub notes_button: Option<NotesButton>,
}

/// What a step says before its code: its why, what to check, and its diagram. One row, so a wide
/// window can put the diagram beside the text.
pub struct StepIntro {
    pub why: Arc<str>,
    pub notes: Option<StepNotes>,
    pub diagram: Option<DiagramRow>,
}

/// The check hint and the TLDR the tour writer put on a step.
#[derive(Debug, Clone, Hash)]
pub struct StepNotes {
    pub check: Option<String>,
    pub tldr: Vec<String>,
}

impl StepNotes {
    /// `None` when the step has neither.
    pub(super) fn of(step: &Step) -> Option<Self> {
        (step.check.is_some() || !step.tldr.is_empty()).then(|| Self {
            check: step.check.clone(),
            tldr: step.tldr.clone(),
        })
    }
}

pub struct HunkGapRow {
    pub id: Arc<str>,
    pub gap: HiddenLines,
    /// "12 hidden lines", cut when the page is built.
    pub label: Arc<str>,
}

impl HunkGapRow {
    pub(super) fn new(id: String, gap: HiddenLines) -> Self {
        let label = match gap.count {
            Some(1) => "1 hidden line".to_owned(),
            Some(count) => format!("{count} hidden lines"),
            None if gap.after_above.is_some() || gap.before_below.is_some() => {
                "Show more lines".to_owned()
            }
            None => String::new(),
        };
        Self {
            id: id.into(),
            gap,
            label: label.into(),
        }
    }
}

pub struct SummaryColumns {
    pub summary: Vec<PageRow>,
    /// Above the description, in its column.
    pub reviewer_summary: Option<Arc<ReviewerSummaryRow>>,
    pub description: Option<Arc<Markdown>>,
}

/// A line as a row draws it, cut once when the page is built, so drawing copies no text.
pub struct ShownLine {
    pub location: LineLocation,
    pub kind: LineKind,
    /// Base and head numbers and the sign, padded so one monospace text fills the gutter.
    pub gutter: Arc<str>,
    pub code: Arc<str>,
    /// Cut to char boundaries already.
    pub highlights: Vec<(Range<usize>, Capture)>,
    /// The words that changed, cut to char boundaries already.
    pub changed_words: Vec<Range<usize>>,
    /// The old or new text of one line rewritten.
    pub is_updated: bool,
    /// The removed line this row stands for too, as it only adds words to it.
    pub extends: Option<LineLocation>,
    pub code_link: CodeLink,
    /// Rows outside the host's hunks show no button. Rows of the change since the read show one, to
    /// say why they take no comment.
    pub offers_comment_button: bool,
    /// A long line wraps onto more rows instead of being cut at the box's edge.
    pub wraps: bool,
}

/// The two halves of a side-by-side row. An unchanged line is on both; a line without a partner has
/// an empty other side.
pub struct ShownPair {
    pub left: Option<Arc<ShownLine>>,
    pub right: Option<Arc<ShownLine>>,
}

impl ShownPair {
    pub fn lines(&self) -> impl Iterator<Item = &Arc<ShownLine>> {
        self.left.iter().chain(&self.right)
    }

    /// The line on one half, or with no half the line a drag over the whole row would take: the
    /// head's, else the removed one.
    pub fn line_on(&self, half: Option<Side>) -> Option<&Arc<ShownLine>> {
        match half {
            Some(Side::Base) => self.left.as_ref(),
            Some(Side::Head) => self.right.as_ref(),
            None => self.right.as_ref().or(self.left.as_ref()),
        }
    }
}

impl ShownLine {
    pub(super) fn of(line: &DiffLine, wraps: bool) -> Self {
        let number = line.location.line.to_string();
        let (base_number, head_number, sign) = match line.kind {
            LineKind::Removed => (number, String::new(), '-'),
            LineKind::Added => (String::new(), number, '+'),
            LineKind::Context { base_line, .. } => (
                base_line.map_or_default(|line| line.to_string()),
                number,
                ' ',
            ),
        };
        let gutter = format!("{base_number:>5} {head_number:>5} {sign} ");
        Self::with_gutter(line, wraps, gutter)
    }

    /// The added line for both, with the number of each side.
    pub(super) fn extending(old: &DiffLine, new: &DiffLine, wraps: bool) -> Self {
        let gutter = format!("{:>5} {:>5} + ", old.location.line, new.location.line);
        Self {
            extends: Some(old.location.clone()),
            ..Self::with_gutter(new, wraps, gutter)
        }
    }

    /// One half of a side-by-side row, whose gutter has the number of its own side only.
    pub(super) fn on_side(line: &DiffLine, wraps: bool, side: Side) -> Self {
        let (number, sign) = match (line.kind, side) {
            (LineKind::Removed, _) => (Some(line.location.line), '-'),
            (LineKind::Added, _) => (Some(line.location.line), '+'),
            (LineKind::Context { base_line, .. }, Side::Base) => (base_line, ' '),
            (LineKind::Context { .. }, Side::Head) => (Some(line.location.line), ' '),
        };
        let number = number.map_or_default(|number| number.to_string());
        Self::with_gutter(line, wraps, format!("{number:>5} {sign} "))
    }

    fn with_gutter(line: &DiffLine, wraps: bool, gutter: String) -> Self {
        let is_cut_on_chars = |range: &Range<usize>| {
            line.text.is_char_boundary(range.start) && line.text.is_char_boundary(range.end)
        };
        Self {
            location: line.location.clone(),
            kind: line.kind,
            gutter: gutter.into(),
            code: line.text.as_str().into(),
            highlights: line
                .spans
                .iter()
                .map(|span| (span.range(), span.capture))
                .filter(|(range, _)| is_cut_on_chars(range))
                .collect(),
            changed_words: line
                .changed
                .iter()
                .filter(|range| is_cut_on_chars(range))
                .cloned()
                .collect(),
            is_updated: line.is_updated,
            extends: None,
            code_link: line.code_link.clone(),
            offers_comment_button: line.offers_comment_button(),
            wraps,
        }
    }
}

/// Where a row of a piece box meets the box's rounded edge: the box closes at its end and above what
/// hangs under a line, like a thread, and opens again below it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct BoxEdges {
    pub opens: bool,
    pub closes: bool,
}

/// What a row is to the piece box around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BoxPart {
    Outside,
    /// Between the box's sides.
    Boxed,
    /// Under a line but outside the box, like a thread: the box closes above it and opens again below.
    Hung,
    End,
}

impl PageRow {
    fn box_part(&self) -> BoxPart {
        match self {
            Self::PieceHeader(_)
            | Self::PieceMarker(_)
            | Self::NoChangeSinceRead
            | Self::BinaryFile(_)
            | Self::Image { .. }
            | Self::OnlyWhitespace
            | Self::RenderedBlock(_)
            | Self::RenderedFileWaiting
            | Self::HunkGap(_)
            | Self::Line(_)
            | Self::LinePair(_) => BoxPart::Boxed,
            Self::Thread {
                place: ThreadRowPlace::UnderLine,
                ..
            }
            | Self::QueuedComment(_)
            | Self::Composer { .. } => BoxPart::Hung,
            Self::PieceEnd => BoxPart::End,
            _ => BoxPart::Outside,
        }
    }
}

/// The edges of each row: a boxed row opens the box again under what hangs above it, and closes it
/// over what hangs under it and at the box's end.
pub(super) fn box_edges(rows: &[PageRow]) -> Vec<BoxEdges> {
    let mut before = None;
    let mut edges = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let part = row.box_part();
        let after = rows.get(index + 1).map(PageRow::box_part);
        edges.push(if part == BoxPart::Boxed {
            BoxEdges {
                opens: before == Some(BoxPart::Hung),
                closes: matches!(after, Some(BoxPart::Hung | BoxPart::End) | None),
            }
        } else {
            BoxEdges::default()
        });
        before = Some(part);
    }
    edges
}

/// "1 file" or "3 files": the count with the form that fits it.
pub fn pluralised(count: usize, one: &str, many: &str) -> String {
    match count {
        1 => format!("1 {one}"),
        count => format!("{count} {many}"),
    }
}

/// Typing only changes a box's height when its line count changes.
pub fn line_count(text: &str) -> usize {
    text.split('\n').count()
}
