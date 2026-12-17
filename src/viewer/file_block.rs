use std::collections::HashMap;
use std::ops::RangeInclusive;

use super::diff_display::{ChangeId, Declaration, DiffHunk, MoreContext};
use super::diff_line::{DiffLine, LineKind};
use super::line_location::{LineLocation, Side};
use super::piece_diff::PieceDiff;
use crate::file_path::FilePath;
use crate::innermost_span::InnermostSpans;
use crate::line_number::LineNumber;

/// The pieces of one file that a page shows, in one box, in line order. The rows of all pieces
/// are joined, so a row two pieces both show appears once. A label marks where each piece starts:
/// at the first row that belongs to it.
#[derive(Debug, Clone)]
pub struct FileBlock {
    pub path: FilePath,
    /// In the order the page names them.
    pub pieces: Vec<PieceDiff>,
    /// `None` for a block of one piece, which shows that piece's own hunks.
    joined: Option<Vec<DiffHunk>>,
    starts: Starts,
}

/// Where the rows of a piece begin in the block. A piece starts again after the rows of a piece
/// inside it, like a class after one of its methods.
#[derive(Debug, Clone, Copy)]
struct PieceStart {
    piece: usize,
    is_resumed: bool,
}

#[derive(Debug, Clone, Default)]
struct Starts {
    by_row: HashMap<LineLocation, PieceStart>,
    /// Which pieces start in the rows, each with its place among them.
    order: HashMap<usize, usize>,
}

impl FileBlock {
    /// One block per file, in the order the files first appear among `pieces`.
    pub fn group(pieces: Vec<PieceDiff>) -> Vec<Self> {
        let mut files: Vec<(FilePath, Vec<PieceDiff>)> = Vec::new();
        for piece in pieces {
            match files.iter_mut().find(|(path, _)| path == piece.id.path()) {
                Some((_, of_file)) => of_file.push(piece),
                None => files.push((piece.id.path().clone(), vec![piece])),
            }
        }
        files
            .into_iter()
            .map(|(path, pieces)| Self::of(path, pieces))
            .collect()
    }

    fn of(path: FilePath, pieces: Vec<PieceDiff>) -> Self {
        if pieces.len() == 1 {
            return Self {
                path,
                pieces,
                joined: None,
                starts: Starts::default(),
            };
        }
        let (hunks, owners) = joined(&pieces);
        let starts = starts(&hunks, &owners);
        Self {
            path,
            pieces,
            joined: Some(hunks),
            starts,
        }
    }

    pub fn hunks(&self) -> &[DiffHunk] {
        match &self.joined {
            Some(hunks) => hunks,
            None => self.pieces.first().map_or(&[], |piece| &piece.hunks),
        }
    }

    pub fn has_one_piece(&self) -> bool {
        self.pieces.len() == 1
    }

    pub fn lines(&self) -> impl Iterator<Item = &DiffLine> + Clone {
        self.hunks().iter().flat_map(|hunk| hunk.rows.iter())
    }

    /// The piece whose rows begin at this row, and whether it began once before.
    pub fn piece_starting_at(&self, location: &LineLocation) -> Option<(&PieceDiff, bool)> {
        let start = self.starts.by_row.get(location)?;
        Some((self.pieces.get(start.piece)?, start.is_resumed))
    }

    /// Pieces as the box shows them: those without rows first, then by where they first start.
    pub fn pieces_in_order(&self) -> Vec<&PieceDiff> {
        let mut order: Vec<(usize, &PieceDiff)> = self.pieces.iter().enumerate().collect();
        order.sort_by_key(|(index, _)| self.starts.order.get(index));
        order.into_iter().map(|(_, piece)| piece).collect()
    }

    /// Pieces that own no row with code on it: their label goes above the rows.
    pub fn without_rows(&self) -> impl Iterator<Item = &PieceDiff> {
        self.pieces
            .iter()
            .enumerate()
            .filter(|(index, _)| !self.starts.order.contains_key(index))
            .map(|(_, piece)| piece)
    }
}

/// Blank lines and lines of only closing brackets never move a label: they read as the end of
/// whatever is above them.
fn starts(hunks: &[DiffHunk], owners: &[Option<usize>]) -> Starts {
    let mut starts = Starts::default();
    let mut current = None;
    for (row, owner) in hunks.iter().flat_map(|hunk| &hunk.rows).zip(owners) {
        let Some(owner) = *owner else { continue };
        if current == Some(owner) || !has_code(&row.text) {
            continue;
        }
        let place = starts.order.len();
        let is_resumed = starts.order.contains_key(&owner);
        starts.order.entry(owner).or_insert(place);
        starts
            .by_row
            .entry(row.location.clone())
            .or_insert(PieceStart {
                piece: owner,
                is_resumed,
            });
        current = Some(owner);
    }
    starts
}

fn has_code(text: &str) -> bool {
    text.chars()
        .any(|c| !c.is_whitespace() && !matches!(c, '}' | ')' | ']' | ';' | ','))
}

/// Where a row sits in the file as the diff shows it: a head line, or a removed line right after
/// the head line it was removed below. Rows one place apart have no hidden line between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Place {
    head_line: usize,
    row: RowAtPlace,
}

/// A head row sorts before the rows removed below its line, which sort by their base line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum RowAtPlace {
    Head,
    Removed { base_line: LineNumber },
}

struct PlacedRow<'a> {
    place: Place,
    row: &'a DiffLine,
    piece: usize,
}

struct Edges<'a> {
    first: Place,
    last: Place,
    changes: &'a [ChangeId],
    more_above: &'a Option<MoreContext>,
    more_below: &'a Option<MoreContext>,
    enclosing: &'a Option<Declaration>,
}

/// Rows with no hidden line between them, and the edges of the pieces' hunks they came from.
struct JoinedHunk<'a> {
    first: Place,
    last: Place,
    rows: Vec<DiffLine>,
    edges: Vec<&'a Edges<'a>>,
}

/// The joined hunks, and for each of their rows the piece it belongs to: a changed row to the
/// piece that changed it, an unchanged row to the innermost piece whose symbol spans it.
fn joined(pieces: &[PieceDiff]) -> (Vec<DiffHunk>, Vec<Option<usize>>) {
    let mut rows: Vec<PlacedRow> = Vec::new();
    let mut edges: Vec<Edges> = Vec::new();
    for (piece, hunk) in pieces
        .iter()
        .enumerate()
        .flat_map(|(index, piece)| piece.hunks.iter().map(move |hunk| (index, hunk)))
    {
        let placed = placed_rows(hunk, piece);
        if let (Some(first), Some(last)) = (placed.first(), placed.last()) {
            edges.push(Edges {
                first: first.place,
                last: last.place,
                changes: &hunk.changes,
                more_above: &hunk.more_above,
                more_below: &hunk.more_below,
                enclosing: &hunk.enclosing,
            });
        }
        rows.extend(placed);
    }
    rows.sort_by_key(|placed| placed.place);
    rows.dedup_by(|later, earlier| later.row.location == earlier.row.location);

    let innermost = innermost_pieces(pieces);
    let owners = rows
        .iter()
        .map(|placed| match placed.row.kind {
            LineKind::Context { .. } => innermost.at(placed.row.location.line.into()),
            LineKind::Added | LineKind::Removed => Some(placed.piece),
        })
        .collect();

    let mut hunks: Vec<JoinedHunk> = Vec::new();
    for placed in rows {
        match hunks.last_mut() {
            Some(hunk) if placed.place.head_line <= hunk.last.head_line + 1 => {
                hunk.last = placed.place;
                hunk.rows.push(placed.row.clone());
            }
            _ => hunks.push(JoinedHunk {
                first: placed.place,
                last: placed.place,
                rows: vec![placed.row.clone()],
                edges: Vec::new(),
            }),
        }
    }
    for edge in &edges {
        let from = hunks.partition_point(|hunk| hunk.last < edge.first);
        for hunk in hunks
            .iter_mut()
            .skip(from)
            .take_while(|hunk| hunk.first <= edge.last)
        {
            hunk.edges.push(edge);
        }
    }
    let hunks = hunks
        .into_iter()
        .map(
            |JoinedHunk {
                 first,
                 last,
                 rows,
                 edges,
             }| DiffHunk {
                rows,
                changes: edges
                    .iter()
                    .flat_map(|edge| edge.changes.iter().cloned())
                    .collect(),
                more_above: edges
                    .iter()
                    .find(|edge| edge.first == first)
                    .and_then(|edge| edge.more_above.clone()),
                more_below: edges
                    .iter()
                    .find(|edge| edge.last == last)
                    .and_then(|edge| edge.more_below.clone()),
                enclosing: edges
                    .iter()
                    .find(|edge| edge.first == first)
                    .and_then(|edge| edge.enclosing.clone()),
            },
        )
        .collect();
    (hunks, owners)
}

/// The shortest symbol over a line is the innermost; of two as long, the first piece.
fn innermost_pieces(pieces: &[PieceDiff]) -> InnermostSpans {
    let mut spans: Vec<(usize, RangeInclusive<usize>)> = pieces
        .iter()
        .enumerate()
        .filter_map(|(index, piece)| Some((index, piece.head_lines.clone()?)))
        .collect();
    spans.sort_by_key(|(index, lines)| std::cmp::Reverse((lines.end() - lines.start(), *index)));
    InnermostSpans::of(spans)
}

/// A removed row takes its place from the head rows around it in its own hunk.
fn placed_rows(hunk: &DiffHunk, piece: usize) -> Vec<PlacedRow<'_>> {
    let head_line = |row: &DiffLine| {
        (row.location.side == Side::Head).then_some(usize::from(row.location.line))
    };
    let above_first = hunk.rows.iter().find_map(head_line).map(|line| line - 1);
    let mut head_line_above = None;
    hunk.rows
        .iter()
        .map(|row| {
            head_line_above = head_line(row).or(head_line_above);
            let place = match row.kind {
                LineKind::Removed => Place {
                    head_line: head_line_above
                        .or(above_first)
                        .unwrap_or_else(|| row.location.line.into()),
                    row: RowAtPlace::Removed {
                        base_line: row.location.line,
                    },
                },
                LineKind::Added | LineKind::Context { .. } => Place {
                    head_line: row.location.line.into(),
                    row: RowAtPlace::Head,
                },
            };
            PlacedRow { place, row, piece }
        })
        .collect()
}
