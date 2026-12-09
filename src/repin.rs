use std::collections::{HashMap, HashSet};
use std::fmt;

use anyhow::bail;
use serde::{Deserialize, Serialize};

use crate::code_source::{CodeSource, Line};
use crate::coverage;
use crate::pieces::{self, ChangedFile, Piece, PieceId, PieceKind};
use crate::pull_request::Sha;
use crate::tour::{GuidedTour, PieceRef, Step, StepId, Tour};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepinStatus {
    Same,
    Changed,
    Gone,
    New,
}

impl fmt::Display for RepinStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Same => "same",
            Self::Changed => "changed",
            Self::Gone => "gone",
            Self::New => "new",
        })
    }
}

/// What happened to one piece between the previous head and the new one.
/// `id` is the new id, except for gone pieces, which only have an old one.
#[derive(Debug, Clone)]
pub struct PieceRepin {
    pub id: PieceId,
    pub status: RepinStatus,
}

impl PieceRepin {
    fn gone(id: PieceId) -> Self {
        Self {
            id,
            status: RepinStatus::Gone,
        }
    }
}

/// The pieces one step showed before that are gone now, and the ones it shows at the new head.
#[derive(Debug, Clone)]
pub struct StepRepin {
    pub step: StepId,
    pub pieces: Vec<PieceRepin>,
}

impl StepRepin {
    pub fn has_changed_or_new_piece(&self) -> bool {
        self.pieces
            .iter()
            .any(|piece| matches!(piece.status, RepinStatus::Changed | RepinStatus::New))
    }
}

#[derive(Debug, Default)]
pub struct Repin {
    pub pieces: Vec<PieceRepin>,
    pub steps: Vec<StepRepin>,
    pub moved_line_ranges: Vec<String>,
}

impl Repin {
    pub fn count(&self, status: RepinStatus) -> usize {
        self.pieces
            .iter()
            .filter(|piece| piece.status == status)
            .count()
    }
}

impl fmt::Display for Repin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for piece in &self.pieces {
            writeln!(f, "{} {}", piece.status, piece.id)?;
        }
        writeln!(
            f,
            "{} same, {} changed, {} gone, {} new",
            self.count(RepinStatus::Same),
            self.count(RepinStatus::Changed),
            self.count(RepinStatus::Gone),
            self.count(RepinStatus::New),
        )?;
        for range in &self.moved_line_ranges {
            writeln!(f, "warning: {range} may have moved; check the range")?;
        }
        Ok(())
    }
}

/// Moves the tour to the new commits and says what became of each piece.
/// The old pieces are cut again at the tour's own base and head, because the tour file keeps no hashes.
pub fn repin(
    tour: &mut Tour,
    source: &dyn CodeSource,
    new_base: &Sha,
    new_head: &Sha,
) -> anyhow::Result<Repin> {
    if !tour.pin().is_pinned() {
        bail!("the tour is not pinned to commits yet; run `guided-review check` first");
    }
    let old_files = tour.pin().cut(source)?;
    let new_files = pieces::cut(source, new_base, new_head)?;
    let old: Vec<&Piece> = old_files.iter().flat_map(|file| &file.pieces).collect();
    let new: Vec<&Piece> = new_files.iter().flat_map(|file| &file.pieces).collect();

    let matching = Matching::between(&old, &new);
    // A basic tour has no steps, so it has no step part: only its pieces are reported.
    let gone_by_step: Vec<Vec<PieceRepin>> = tour.guided().map_or_default(|guided| {
        guided
            .steps()
            .iter()
            .map(|step| {
                shown_ids(step, guided, &old_files)
                    .into_iter()
                    .filter(|id| matching.gone_ids.contains(id))
                    .map(PieceRepin::gone)
                    .collect()
            })
            .collect()
    });

    let moved_line_ranges = tour
        .guided()
        .map_or_default(|guided| line_ranges_in_changed_files(guided, &matching, &old, &new));
    let moves = PointerMoves {
        new_id_of_old_hunk: &matching.new_id_of_old_hunk,
        gone_hunks: &matching.gone_hunks,
        line_ranges: tour
            .guided()
            .map_or_default(|guided| followed_line_ranges(guided, &old_files, &new, &matching)),
    };

    tour.pin_mut().move_to(new_base, new_head);
    if let Tour::Guided(guided) = tour {
        retarget(&mut guided.steps, &moves);
    }

    let status_of_new = |id: &PieceId| {
        matching
            .status_of_new
            .get(id)
            .copied()
            .unwrap_or(RepinStatus::New)
    };
    let steps =
        tour.guided().map_or_default(|guided| {
            guided
                .steps()
                .iter()
                .zip(gone_by_step)
                .map(|(step, gone)| StepRepin {
                    step: step.id.clone(),
                    pieces: gone
                        .into_iter()
                        .chain(shown_ids(step, guided, &new_files).into_iter().map(|id| {
                            PieceRepin {
                                status: status_of_new(&id),
                                id,
                            }
                        }))
                        .collect(),
                })
                .collect()
        });

    let mut pieces: Vec<PieceRepin> = new
        .iter()
        .map(|piece| PieceRepin {
            id: piece.id.clone(),
            status: status_of_new(&piece.id),
        })
        .collect();
    pieces.extend(
        old.iter()
            .filter(|piece| matching.gone_ids.contains(&piece.id))
            .map(|piece| PieceRepin::gone(piece.id.clone())),
    );
    Ok(Repin {
        pieces,
        steps,
        moved_line_ranges,
    })
}

fn shown_ids(step: &Step, tour: &GuidedTour, files: &[ChangedFile]) -> Vec<PieceId> {
    let mut ids: Vec<PieceId> = Vec::new();
    for part in step
        .pieces
        .iter()
        .flat_map(|pointer| coverage::shown_parts(pointer, tour, files))
    {
        if !ids.contains(&part.piece.id) {
            ids.push(part.piece.id.clone());
        }
    }
    ids
}

/// A range is moved by as far as its pieces moved, which is exact only while they came through
/// unchanged, so a range in a file whose pieces changed, went away or appeared may need a look.
fn line_ranges_in_changed_files(
    tour: &GuidedTour,
    matching: &Matching,
    old: &[&Piece],
    new: &[&Piece],
) -> Vec<String> {
    let touched: HashSet<&str> = old
        .iter()
        .filter(|piece| matching.gone_ids.contains(&piece.id))
        .chain(
            new.iter()
                .filter(|piece| matching.status_of_new.get(&piece.id) != Some(&RepinStatus::Same)),
        )
        .map(|piece| piece.id.path().as_str())
        .collect();
    tour.steps()
        .iter()
        .flat_map(|step| &step.pieces)
        .filter_map(|pointer| match pointer {
            PieceRef::Lines { file, lines } if touched.contains(file.as_str()) => {
                Some(format!("{file} lines {}-{}", lines[0], lines[1]))
            }
            _ => None,
        })
        .collect()
}

struct Matching<'a> {
    status_of_new: HashMap<&'a PieceId, RepinStatus>,
    gone_ids: HashSet<&'a PieceId>,
    new_id_of_old_hunk: HashMap<PieceId, PieceId>,
    gone_hunks: HashSet<PieceId>,
}

impl<'a> Matching<'a> {
    fn between(old: &[&'a Piece], new: &[&'a Piece]) -> Self {
        let mut matching = Self {
            status_of_new: HashMap::new(),
            gone_ids: HashSet::new(),
            new_id_of_old_hunk: HashMap::new(),
            gone_hunks: HashSet::new(),
        };
        let is_hunk = |piece: &&Piece| piece.kind == PieceKind::Hunk;

        let new_by_id: HashMap<&PieceId, &Piece> = new
            .iter()
            .filter(|piece| !is_hunk(piece))
            .map(|piece| (&piece.id, *piece))
            .collect();
        for piece in old.iter().filter(|piece| !is_hunk(piece)) {
            let id = &piece.id;
            match new_by_id.get(id) {
                Some(now) => {
                    let status = if now.diff_hash == piece.diff_hash {
                        RepinStatus::Same
                    } else {
                        RepinStatus::Changed
                    };
                    matching.status_of_new.insert(id, status);
                }
                None => {
                    matching.gone_ids.insert(id);
                }
            }
        }

        // Hunk ids are ordinals that shift when a hunk is added above, so hunks are matched
        // by their diff hash first, and only then by position among what is left in the file.
        let mut unmatched_old: Vec<&Piece> = old.iter().copied().filter(is_hunk).collect();
        let mut unmatched_new: Vec<&Piece> = new.iter().copied().filter(is_hunk).collect();
        for pair in [HunkPairing::SameHash, HunkPairing::SamePositionInFile] {
            unmatched_new.retain(|now| {
                let found = unmatched_old
                    .iter()
                    .position(|before| pair.matches(before, now));
                let Some(index) = found else { return true };
                let before = unmatched_old.remove(index);
                matching
                    .new_id_of_old_hunk
                    .insert(before.id.clone(), now.id.clone());
                matching.status_of_new.insert(
                    &now.id,
                    if before.diff_hash == now.diff_hash {
                        RepinStatus::Same
                    } else {
                        RepinStatus::Changed
                    },
                );
                false
            });
        }
        for before in unmatched_old {
            matching.gone_ids.insert(&before.id);
            matching.gone_hunks.insert(before.id.clone());
        }
        matching
    }

    /// The piece an old one became at the new head; `None` for one that is gone.
    fn new_piece_of<'p>(
        &self,
        before: &Piece,
        new_by_id: &HashMap<&PieceId, &'p Piece>,
    ) -> Option<&'p Piece> {
        if self.gone_ids.contains(&before.id) {
            return None;
        }
        let id = self
            .new_id_of_old_hunk
            .get(&before.id)
            .unwrap_or(&before.id);
        new_by_id.get(id).copied()
    }
}

#[derive(Clone, Copy)]
enum HunkPairing {
    SameHash,
    SamePositionInFile,
}

impl HunkPairing {
    fn matches(self, before: &Piece, now: &Piece) -> bool {
        before.id.path() == now.id.path()
            && match self {
                Self::SameHash => before.diff_hash == now.diff_hash,
                Self::SamePositionInFile => true,
            }
    }
}

/// What becomes of each pointer of the steps at the new head.
struct PointerMoves<'a> {
    new_id_of_old_hunk: &'a HashMap<PieceId, PieceId>,
    gone_hunks: &'a HashSet<PieceId>,
    /// Each line range of the tour and the ranges that show its lines at the new head.
    line_ranges: Vec<(PieceRef, Vec<PieceRef>)>,
}

impl PointerMoves<'_> {
    /// A hunk pointer takes the ordinal its hunk has now; one to a vanished hunk is dropped, because
    /// that ordinal may now belong to another hunk. A line range goes where its lines went.
    fn of(&self, mut pointer: PieceRef) -> Vec<PieceRef> {
        if let Some((_, moved)) = self
            .line_ranges
            .iter()
            .find(|(before, _)| *before == pointer)
        {
            return moved.clone();
        }
        let Some(old_id) = pointer.piece_id() else {
            return vec![pointer];
        };
        if self.gone_hunks.contains(&old_id) {
            return Vec::new();
        }
        if let (PieceRef::Symbol { symbol, .. }, Some(new_symbol)) = (
            &mut pointer,
            self.new_id_of_old_hunk
                .get(&old_id)
                .and_then(PieceId::symbol_path),
        ) {
            new_symbol.clone_into(symbol);
        }
        vec![pointer]
    }
}

fn retarget(steps: &mut [Step], moves: &PointerMoves) {
    for step in steps {
        let pointers = std::mem::take(&mut step.pieces);
        step.pieces = pointers
            .into_iter()
            .flat_map(|pointer| moves.of(pointer))
            .collect();
        retarget(&mut step.children, moves);
    }
}

/// Line numbers shift when commits add or remove lines above a range, or when the base moves under a
/// rebase or a merge of the base branch, so a range left in place would show other lines and drop
/// the ones it showed into the safety net. Each range moves by as far as the pieces it shows moved.
/// Where they moved apart, or added lines moved by other than removed ones, it stretches to keep them
/// all: one range, so a piece is never split over two parts of the step. A range whose pieces are
/// all gone is dropped, like a pointer to a vanished hunk.
fn followed_line_ranges(
    tour: &GuidedTour,
    old_files: &[ChangedFile],
    new: &[&Piece],
    matching: &Matching,
) -> Vec<(PieceRef, Vec<PieceRef>)> {
    let new_by_id: HashMap<&PieceId, &Piece> =
        new.iter().map(|piece| (&piece.id, *piece)).collect();
    let mut followed: Vec<(PieceRef, Vec<PieceRef>)> = Vec::new();
    for pointer in tour.steps().into_iter().flat_map(|step| &step.pieces) {
        let PieceRef::Lines {
            file,
            lines: [first, last],
        } = pointer
        else {
            continue;
        };
        if followed.iter().any(|(known, _)| known == pointer) {
            continue;
        }
        let parts = coverage::shown_parts(pointer, tour, old_files);
        if parts.is_empty() {
            continue;
        }
        let kept: Vec<(&Piece, &Piece)> = parts
            .iter()
            .filter_map(|part| Some((part.piece, matching.new_piece_of(part.piece, &new_by_id)?)))
            .collect();
        let distances: Vec<i64> = kept
            .iter()
            .flat_map(|(before, now)| shifts(before, now))
            .collect();
        let moved = match (distances.iter().min(), distances.iter().max()) {
            (Some(least), Some(most)) => vec![PieceRef::Lines {
                file: file.clone(),
                lines: [shifted(*first, *least), shifted(*last, *most)],
            }],
            _ if kept.is_empty() => Vec::new(),
            _ => continue,
        };
        followed.push((pointer.clone(), moved));
    }
    followed
}

/// How far a piece's lines moved: added lines by their head numbers, removed lines by their base
/// numbers, which move apart when the base moved by other lines than the head did.
fn shifts(before: &Piece, now: &Piece) -> Vec<i64> {
    let distance = |old: &[Line], new: &[Line]| {
        Some(i64::from(new.first()?.number.get()) - i64::from(old.first()?.number.get()))
    };
    [
        distance(&before.added_lines, &now.added_lines),
        distance(&before.removed_lines, &now.removed_lines),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn shifted(line: u32, shift: i64) -> u32 {
    u32::try_from((i64::from(line) + shift).max(1)).unwrap_or(line)
}
