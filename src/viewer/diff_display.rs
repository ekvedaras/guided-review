use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::RangeInclusive;
use std::sync::Arc;

use crate::code_source::{CodeSource, FileAt, FileStatus, Hunk, Line};
use crate::file_path::FilePath;
use crate::innermost_span::InnermostSpans;
use crate::language::Language;
use crate::line_number::LineNumber;
use crate::pieces::{ChangedFile, PieceId};
use crate::pull_request::Sha;
use crate::symbols::Symbols;

use super::code_link::CodeLinks;
use super::diff_line::{DiffLine, LineKind, RowView};
use super::highlight::Highlights;
use super::line_location::{LineLocation, Side};
use super::word_diff::changed_words;

/// GitHub's diff shows this many unchanged lines around a change; only those take comments.
const DIFF_CONTEXT_LINES: usize = 3;

/// Whether GitHub shows this head line in the diff of `hunks`: in a hunk or in the context around it.
pub(super) fn is_in_pr_diff(hunks: &[Hunk], head_line: usize) -> bool {
    let nearest =
        hunks.partition_point(|hunk| hunk.head_line_below() + DIFF_CONTEXT_LINES <= head_line);
    hunks
        .get(nearest)
        .is_some_and(|hunk| head_line + DIFF_CONTEXT_LINES > hunk.head_line_above())
}

/// What to read at head for context lines, owned so it can move to a background thread.
#[derive(Debug, Clone)]
pub struct FilesAtHeadRequest {
    head: Sha,
    paths: Vec<FilePath>,
}

impl FilesAtHeadRequest {
    pub(super) fn for_files(files: &[ChangedFile], head: &Sha) -> Self {
        Self {
            head: head.clone(),
            paths: files
                .iter()
                .filter(|file| file.status != FileStatus::Deleted)
                .map(|file| file.path.clone())
                .collect(),
        }
    }

    /// A file that cannot be read shows its changes without context.
    pub fn read(&self, source: &dyn CodeSource) -> FilesAtHead {
        source.read_ahead(
            &self
                .paths
                .iter()
                .map(|path| FileAt {
                    sha: self.head.clone(),
                    path: path.clone(),
                })
                .collect::<Vec<_>>(),
        );
        let files = self
            .paths
            .iter()
            .filter_map(|path| {
                let text = source.file_at(&self.head, path).ok()?;
                Some((path.clone(), FileText::of(path, text)))
            })
            .collect();
        FilesAtHead {
            head: self.head.clone(),
            files,
        }
    }
}

#[derive(Debug, Default)]
pub struct FilesAtHead {
    head: Sha,
    files: HashMap<FilePath, FileText>,
}

/// A file's text and where each of its lines is, so the lines of every changed file are not each a `String`.
#[derive(Debug, Default)]
struct FileText {
    text: String,
    /// Byte ranges of the lines, without their line breaks, as `str::lines` cuts them.
    lines: Box<[(u32, u32)]>,
    declarations: Box<[Declaration]>,
    innermost_declarations: InnermostSpans,
}

/// A class, method or function of a file at head, which a change can sit in.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Declaration {
    /// The declaration as one line: `public function total(): int`.
    signature: Arc<str>,
    /// Its docblock's first line, else its own.
    first_line: usize,
    declaration_line: usize,
    last_line: usize,
}

impl Declaration {
    fn declarations_of(path: &FilePath, text: &str) -> Box<[Self]> {
        let Some(language) = Language::for_path(path.as_str()) else {
            return Box::default();
        };
        Symbols::scopes(text, language)
            .into_iter()
            .map(|symbol| Self {
                signature: symbol.signature.into(),
                first_line: symbol.first_line,
                declaration_line: symbol.declaration_line,
                last_line: symbol.last_line,
            })
            .collect()
    }
}

impl FileText {
    fn of(path: &FilePath, text: String) -> Self {
        let mut lines = Vec::new();
        let mut at = 0;
        for piece in text.split_inclusive('\n') {
            let line = piece
                .strip_suffix('\n')
                .map_or(piece, |line| line.trim_suffix('\r'));
            let (Ok(start), Ok(end)) = (u32::try_from(at), u32::try_from(at + line.len())) else {
                break;
            };
            lines.push((start, end));
            at += piece.len();
        }
        let declarations = Declaration::declarations_of(path, &text);
        let mut outer_first: Vec<(usize, RangeInclusive<usize>)> = declarations
            .iter()
            .map(|declaration| declaration.first_line..=declaration.last_line)
            .enumerate()
            .collect();
        outer_first.sort_by_key(|(_, lines)| *lines.start());
        Self {
            innermost_declarations: InnermostSpans::of(outer_first),
            declarations,
            text,
            lines: lines.into(),
        }
    }

    /// The innermost declaration whose lines, docblock included, hold `line`.
    fn declaration_around(&self, line: usize) -> Option<&Declaration> {
        self.declarations.get(self.innermost_declarations.at(line)?)
    }

    fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// `number` counts from 1.
    fn line(&self, number: usize) -> Option<&str> {
        let &(start, end) = self.lines.get(number.checked_sub(1)?)?;
        self.text
            .get(usize::try_from(start).ok()?..usize::try_from(end).ok()?)
    }
}

impl FilesAtHead {
    pub(super) fn is_at(&self, head: &Sha) -> bool {
        self.head == *head
    }

    /// The whole text of a file at head; `None` when it was not read.
    pub(super) fn text(&self, path: &FilePath) -> Option<&str> {
        self.files.get(path).map(|file| file.text.as_str())
    }

    /// Lines `first` to `last` (1-based, both included) of a file at head; none when the file was not read.
    pub(super) fn lines(&self, path: &str, first: usize, last: usize) -> Vec<String> {
        self.files.get(path).map_or_else(Vec::new, |file| {
            (first.max(1)..=last)
                .map_while(|number| file.line(number))
                .map(str::to_owned)
                .collect()
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Edge {
    Above,
    Below,
}

/// The full diff of a piece and the change since read are shown apart, so asking for more lines in one leaves the other alone.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PieceView {
    Full(PieceId),
    SinceRead(PieceId),
}

/// Which change of which piece: the n-th changed hunk of the piece's file, as the host cuts them.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ChangeId {
    piece: PieceView,
    change: usize,
}

/// The reviewer's ask for more unchanged lines on one edge of one change of a piece.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MoreContext {
    change: ChangeId,
    pub edge: Edge,
}

/// The shown lines: removed and added lines of each change, with unchanged lines around them.
#[derive(Debug, Clone)]
pub struct DiffHunk {
    pub rows: Vec<DiffLine>,
    /// Every change these lines hold, first to last. More lines shown between two changes join
    /// them into one hunk, which keeps the identity of each. A change cut in two, by lines of
    /// another step in a box of several pieces, is held by both parts.
    pub changes: Vec<ChangeId>,
    /// `None` at the top of the file or next to another change.
    pub more_above: Option<MoreContext>,
    pub more_below: Option<MoreContext>,
    /// The innermost declaration its first change sits in.
    pub enclosing: Option<Declaration>,
}

/// The unchanged lines a file box does not show, between two of its changes or at either end, and the
/// asks that bring them in from each side.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HiddenLines {
    /// Shows the lines right under the change above: the gap's down arrow.
    pub after_above: Option<MoreContext>,
    /// Shows the lines right over the change below: the gap's up arrow.
    pub before_below: Option<MoreContext>,
    /// How many lines are hidden, when the shown lines tell.
    pub count: Option<usize>,
    /// The declaration the change below sits in, when the gap hides where it starts.
    pub scope: Option<HiddenScope>,
}

/// The declaration a change sits in, named on the gap that hides its first line, and the ask that
/// shows it from its docblock down.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HiddenScope {
    pub signature: Arc<str>,
    pub(super) more: MoreContext,
    /// Up to the change's first shown line.
    pub(super) lines: usize,
}

impl HiddenScope {
    /// `None` unless the declaration starts below `shown_above`, the last line shown over the gap.
    fn over(below: &DiffHunk, shown_above: usize) -> Option<Self> {
        let declaration = below.enclosing.as_ref()?;
        let first_shown = below.first_head_line()?;
        let hides_declaration =
            (shown_above + 1..first_shown).contains(&declaration.declaration_line);
        if !hides_declaration {
            return None;
        }
        Some(Self {
            signature: Arc::clone(&declaration.signature),
            more: below.more_above.clone()?,
            lines: first_shown - declaration.first_line.max(shown_above + 1),
        })
    }
}

/// The gap over `hunks[index]`; none over a change at the top of its file.
pub fn hidden_lines_before(hunks: &[DiffHunk], index: usize) -> Option<HiddenLines> {
    let below = hunks.get(index)?;
    let Some(above) = index.checked_sub(1).and_then(|above| hunks.get(above)) else {
        return below.more_above.clone().map(|more| HiddenLines {
            after_above: None,
            before_below: Some(more),
            count: below
                .first_head_line()
                .and_then(|first| first.checked_sub(1)),
            scope: HiddenScope::over(below, 0),
        });
    };
    let count = match (above.last_head_line(), below.first_head_line()) {
        (Some(last), Some(first)) => first.checked_sub(last + 1).filter(|count| *count > 0),
        _ => None,
    };
    Some(HiddenLines {
        after_above: above.more_below.clone(),
        before_below: below.more_above.clone(),
        count,
        scope: above
            .last_head_line()
            .and_then(|shown_above| HiddenScope::over(below, shown_above)),
    })
}

/// The gap under the last change; none when it reaches the end of its file. How long the file
/// runs on is not known from its shown lines.
pub fn hidden_lines_after(hunks: &[DiffHunk]) -> Option<HiddenLines> {
    hunks.last()?.more_below.clone().map(|more| HiddenLines {
        after_above: Some(more),
        before_below: None,
        count: None,
        scope: None,
    })
}

impl DiffHunk {
    fn head_lines(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        self.rows
            .iter()
            .filter(|row| row.location.side == Side::Head)
            .map(|row| usize::from(row.location.line))
    }

    /// The head line of its first change; a removed line counts as the head line under it.
    fn first_changed_head_line(&self) -> Option<usize> {
        let first_change = self.rows.iter().position(DiffLine::is_change)?;
        self.rows
            .iter()
            .skip(first_change)
            .find(|row| row.location.side == Side::Head)
            .map(|row| usize::from(row.location.line))
    }

    fn first_head_line(&self) -> Option<usize> {
        self.head_lines().next()
    }

    fn last_head_line(&self) -> Option<usize> {
        self.head_lines().next_back()
    }
}

/// Everything that decides how a piece's lines are shown. None of it changes pieces, coverage or ticks.
pub(super) struct DiffDisplay<'a> {
    pub highlights: &'a Highlights,
    pub files_at_head: &'a FilesAtHead,
    pub more_context: &'a HashMap<MoreContext, usize>,
    pub ignores_whitespace: bool,
    pub links: &'a CodeLinks<'a>,
}

impl DiffDisplay<'_> {
    pub(super) fn hunks(
        &self,
        view: &PieceView,
        file: &ChangedFile,
        removed: &[&Line],
        added: &[&Line],
        within: Option<RangeInclusive<usize>>,
    ) -> Vec<DiffHunk> {
        let file_lines = FileLines {
            file,
            at_head: self.files_at_head.files.get(&file.path),
            highlights: self.highlights,
            links: self.links,
            within,
        };
        let segments = lines_by_hunk(file, removed, added)
            .into_iter()
            .filter_map(|(hunk, (removed, added))| {
                let hunk = file.hunks.get(hunk)?;
                let (line_above, line_below) = match (added.first(), added.last()) {
                    (Some(first), Some(last)) => {
                        (usize::from(first.number) - 1, usize::from(last.number) + 1)
                    }
                    _ => (hunk.head_line_above(), hunk.head_line_below()),
                };
                Some((removed, added, line_above, line_below))
            })
            .enumerate()
            .filter_map(|(change, (removed, added, line_above, line_below))| {
                let rows = self.change_rows(&file_lines, &removed, &added);
                if !rows.iter().any(DiffLine::is_change) {
                    return None;
                }
                let id = ChangeId {
                    piece: view.clone(),
                    change,
                };
                let more = |edge| MoreContext {
                    change: id.clone(),
                    edge,
                };
                let wanted = |edge| {
                    DIFF_CONTEXT_LINES + self.more_context.get(&more(edge)).copied().unwrap_or(0)
                };
                let above = file_lines.unchanged_above(line_above, wanted(Edge::Above));
                let below = file_lines.unchanged_below(line_below, wanted(Edge::Below));
                Some(Segment {
                    id: id.clone(),
                    more_above: file_lines
                        .is_unchanged(above.first().copied().unwrap_or(line_above + 1) - 1)
                        .then(|| more(Edge::Above)),
                    more_below: file_lines
                        .is_unchanged(below.last().copied().unwrap_or(line_below - 1) + 1)
                        .then(|| more(Edge::Below)),
                    first_line: above.first().copied().unwrap_or(line_above + 1),
                    last_line: below.last().copied().unwrap_or(line_below - 1),
                    line_above,
                    line_below,
                    above,
                    rows,
                    below,
                })
            });

        let mut hunks: Vec<(DiffHunk, Segment)> = Vec::new();
        for segment in segments {
            match hunks.last_mut() {
                Some((hunk, previous)) if segment.first_line <= previous.last_line + 1 => {
                    hunk.rows.extend(
                        (previous.line_below..=segment.line_above)
                            .filter_map(|line| file_lines.context_row(line)),
                    );
                    hunk.rows.extend(segment.rows.iter().cloned());
                    hunk.more_below.clone_from(&segment.more_below);
                    hunk.changes.push(segment.id.clone());
                    *previous = segment;
                }
                _ => {
                    let rows = segment
                        .above
                        .iter()
                        .filter_map(|&line| file_lines.context_row(line))
                        .chain(segment.rows.iter().cloned())
                        .collect();
                    let hunk = DiffHunk {
                        rows,
                        changes: vec![segment.id.clone()],
                        more_above: segment.more_above.clone(),
                        more_below: segment.more_below.clone(),
                        enclosing: None,
                    };
                    hunks.push((hunk, segment));
                }
            }
        }
        hunks
            .into_iter()
            .map(|(mut hunk, last)| {
                hunk.rows.extend(
                    last.below
                        .iter()
                        .filter_map(|&line| file_lines.context_row(line)),
                );
                hunk.enclosing = hunk
                    .first_changed_head_line()
                    .and_then(|line| file_lines.at_head?.declaration_around(line))
                    .cloned();
                hunk
            })
            .collect()
    }

    /// Whether ignoring whitespace is what hides every one of these lines. A line that no hunk of
    /// the file holds is not shown either, but whitespace did not hide it.
    pub(super) fn hides_as_whitespace(
        &self,
        file: &ChangedFile,
        removed: &[&Line],
        added: &[&Line],
    ) -> bool {
        if !self.ignores_whitespace || (removed.is_empty() && added.is_empty()) {
            return false;
        }
        let hidden: usize = lines_by_hunk(file, removed, added)
            .values()
            .map(|(removed, added)| same_but_for_whitespace(removed, added).len())
            .sum();
        hidden == removed.len() && hidden == added.len()
    }

    /// With whitespace ignored, a removed and an added line that differ only in whitespace
    /// show as one unchanged line, like GitHub's "hide whitespace".
    fn change_rows(
        &self,
        file_lines: &FileLines,
        removed: &[&Line],
        added: &[&Line],
    ) -> Vec<DiffLine> {
        let same_as_removed = if self.ignores_whitespace {
            same_but_for_whitespace(removed, added)
        } else {
            HashMap::new()
        };
        let hidden_removed: BTreeSet<LineNumber> = same_as_removed.values().copied().collect();
        let removed_rows = removed
            .iter()
            .filter(|line| !hidden_removed.contains(&line.number))
            .map(|line| file_lines.changed_row(Side::Base, LineKind::Removed, line));
        let added_rows = added.iter().map(|line| {
            let kind = match same_as_removed.get(&line.number) {
                Some(&base_line) => LineKind::Context {
                    base_line: Some(base_line),
                    is_expanded: false,
                },
                None => LineKind::Added,
            };
            file_lines.changed_row(Side::Head, kind, line)
        });
        let mut removed_rows: Vec<DiffLine> = removed_rows.collect();
        let mut added_rows: Vec<DiffLine> = added_rows.collect();
        mark_changed_words(&mut removed_rows, &mut added_rows);
        removed_rows.into_iter().chain(added_rows).collect()
    }
}

/// The removed and added lines each hunk of the file holds, by the hunk's index.
fn lines_by_hunk<'l>(
    file: &ChangedFile,
    removed: &[&'l Line],
    added: &[&'l Line],
) -> BTreeMap<usize, (Vec<&'l Line>, Vec<&'l Line>)> {
    let mut by_hunk: BTreeMap<usize, (Vec<&Line>, Vec<&Line>)> = BTreeMap::new();
    for &line in removed {
        if let Some(hunk) = Hunk::index_of_removed(&file.hunks, line.number.into()) {
            by_hunk.entry(hunk).or_default().0.push(line);
        }
    }
    for &line in added {
        if let Some(hunk) = Hunk::index_of_added(&file.hunks, line.number.into()) {
            by_hunk.entry(hunk).or_default().1.push(line);
        }
    }
    by_hunk
}

/// Each added line that differs from a removed one only in whitespace, with that removed line.
fn same_but_for_whitespace(removed: &[&Line], added: &[&Line]) -> HashMap<LineNumber, LineNumber> {
    let mut same_as_removed = HashMap::new();
    let mut next_removed = 0;
    for line in added {
        let rest = removed.get(next_removed..).unwrap_or_default();
        if let Some((offset, old)) = rest
            .iter()
            .enumerate()
            .find(|(_, old)| without_whitespace(&old.text) == without_whitespace(&line.text))
        {
            same_as_removed.insert(line.number, old.number);
            next_removed += offset + 1;
        }
    }
    same_as_removed
}

/// The n-th removed line pairs with the n-th added one, as both stand for the same line rewritten.
fn mark_changed_words(removed: &mut [DiffLine], added: &mut [DiffLine]) {
    let added = added.iter_mut().filter(|line| line.kind == LineKind::Added);
    for (old, new) in removed.iter_mut().zip(added) {
        if let Some(changed) = changed_words(&old.text, &new.text) {
            old.changed = changed.old;
            new.changed = changed.new;
            old.is_updated = true;
            new.is_updated = true;
            new.extends = changed.only_adds.then_some(old.location.line);
        }
    }
}

fn without_whitespace(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// One change of a piece with the unchanged head lines picked around it.
struct Segment {
    id: ChangeId,
    /// The head lines right above and below the change; context grows away from them.
    line_above: usize,
    line_below: usize,
    above: Vec<usize>,
    rows: Vec<DiffLine>,
    below: Vec<usize>,
    first_line: usize,
    last_line: usize,
    more_above: Option<MoreContext>,
    more_below: Option<MoreContext>,
}

struct FileLines<'a> {
    file: &'a ChangedFile,
    at_head: Option<&'a FileText>,
    highlights: &'a Highlights,
    links: &'a CodeLinks<'a>,
    /// A line range shows no unchanged lines outside it.
    within: Option<RangeInclusive<usize>>,
}

impl FileLines<'_> {
    fn is_unchanged(&self, line: usize) -> bool {
        self.at_head
            .is_some_and(|file| line >= 1 && line <= file.line_count())
            && Hunk::index_of_added(&self.file.hunks, line).is_none()
            && self
                .within
                .as_ref()
                .is_none_or(|range| range.contains(&line))
    }

    fn unchanged_above(&self, from: usize, wanted: usize) -> Vec<usize> {
        let mut lines: Vec<usize> = (1..=from)
            .rev()
            .take_while(|&line| self.is_unchanged(line))
            .take(wanted)
            .collect();
        lines.reverse();
        lines
    }

    fn unchanged_below(&self, from: usize, wanted: usize) -> Vec<usize> {
        (from..)
            .take_while(|&line| self.is_unchanged(line))
            .take(wanted)
            .collect()
    }

    /// An unchanged head line sits lower at head by what the hunks above it added, less what they removed.
    /// `None` for line 0.
    fn base_line_of(&self, head_line: usize) -> Option<LineNumber> {
        let line = match Hunk::last_above(&self.file.hunks, head_line) {
            Some(hunk) => hunk.base_line_below() + (head_line - hunk.head_line_below()),
            None => head_line,
        };
        LineNumber::try_from(line).ok()
    }

    /// `None` for line 0, which a file does not have.
    fn context_row(&self, head_line: usize) -> Option<DiffLine> {
        let number = LineNumber::try_from(head_line).ok()?;
        let text = self
            .at_head
            .and_then(|file| file.line(head_line))
            .map_or_default(str::to_owned);
        Some(self.changed_row(
            Side::Head,
            LineKind::Context {
                base_line: self.base_line_of(head_line),
                is_expanded: !is_in_pr_diff(&self.file.hunks, head_line),
            },
            &Line { number, text },
        ))
    }

    fn changed_row(&self, side: Side, kind: LineKind, line: &Line) -> DiffLine {
        let location = LineLocation {
            path: self.file.path.clone(),
            side,
            line: line.number,
        };
        DiffLine {
            code_link: self.links.to_line(self.file, &location),
            location,
            kind,
            text: line.text.clone(),
            spans: self
                .highlights
                .spans(side, self.file.path.as_str(), line.number.into())
                .to_vec(),
            view: RowView::PrDiff,
            changed: Vec::new(),
            is_updated: false,
            extends: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FileText, is_in_pr_diff};
    use crate::code_source::parse_unified_diff;

    #[test]
    fn a_head_line_is_in_the_pr_diff_within_three_lines_of_a_hunk() {
        let patch = "diff --git a/notes.txt b/notes.txt\n@@ -9,0 +10 @@\n+ten\n";
        let files = parse_unified_diff(patch).unwrap();

        let shown: Vec<usize> = (1..=20)
            .filter(|line| is_in_pr_diff(&files[0].hunks, *line))
            .collect();

        assert_eq!(shown, (7..=13).collect::<Vec<_>>());
    }

    #[test]
    fn a_file_text_cuts_lines_as_str_lines_does() {
        for text in ["", "a", "a\n", "a\r\nb", "a\n\nb\r\n", "é\nx\r", "\n\n"] {
            let path = crate::file_path::FilePath::new("notes.txt").unwrap();
            let file = FileText::of(&path, text.to_owned());

            let lines: Vec<&str> = (1..=file.line_count())
                .filter_map(|n| file.line(n))
                .collect();
            assert_eq!(lines, text.lines().collect::<Vec<_>>(), "{text:?}");
            assert_eq!(file.line(0), None);
            assert_eq!(file.line(file.line_count() + 1), None);
        }
    }
}
