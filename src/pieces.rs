use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use sha2::{Digest, Sha256};

use anyhow::Context as _;

use crate::code_source::{CodeSource, FileAt, FileDiff, FileStatus, Hunk, Line};
use crate::file_path::FilePath;
use crate::file_rules::{GeneratedFiles, is_cut_per_hunk};
use crate::hex;
use crate::image_facts::{self, ImageChange};
use crate::language::Language;
use crate::pull_request::Sha;
use crate::symbols::{Slot, Symbol, Symbols};

pub use crate::piece_id::PieceId;
pub use crate::piece_kind::PieceKind;

const PARALLEL_CUTS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PieceStatus {
    Added,
    Modified,
    Deleted,
}

impl fmt::Display for PieceStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Added => "added",
            Self::Modified => "modified",
            Self::Deleted => "deleted",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PieceMark {
    Generated,
    Format,
    Moved,
}

impl fmt::Display for PieceMark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Generated => "generated",
            Self::Format => "format",
            Self::Moved => "moved",
        })
    }
}

/// Hash of the piece's old-side and new-side text. Re-pin compares it to tell same from changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffHash(String);

impl DiffHash {
    fn of(removed: &[&Line], added: &[&Line]) -> Self {
        let mut hasher = Sha256::new();
        for line in removed {
            hasher.update(format!("-{}\n", line.text));
        }
        for line in added {
            hasher.update(format!("+{}\n", line.text));
        }
        Self(hex::lower(hasher.finalize().iter()))
    }
}

#[derive(Debug)]
pub struct Piece {
    pub id: PieceId,
    pub kind: PieceKind,
    pub status: PieceStatus,
    pub added: usize,
    pub removed: usize,
    pub signature: Option<String>,
    pub marks: Vec<PieceMark>,
    pub diff_hash: DiffHash,
    pub removed_lines: Vec<Line>,
    pub added_lines: Vec<Line>,
    /// Set on image pieces; the sizes are unknown when the bytes are not a readable image.
    pub image: Option<ImageChange>,
    /// The lines its symbol spans at head, docblock included; `None` for other pieces.
    pub head_lines: Option<RangeInclusive<usize>>,
    moved_body: Option<String>,
}

impl Piece {
    fn new(
        id: PieceId,
        kind: PieceKind,
        status: PieceStatus,
        removed: &[&Line],
        added: &[&Line],
    ) -> Self {
        Self {
            id,
            kind,
            status,
            added: added.len(),
            removed: removed.len(),
            signature: None,
            marks: Vec::new(),
            diff_hash: DiffHash::of(removed, added),
            removed_lines: removed.iter().copied().cloned().collect(),
            added_lines: added.iter().copied().cloned().collect(),
            image: None,
            head_lines: None,
            moved_body: None,
        }
    }

    fn with_signature(self, signature: Option<String>) -> Self {
        Self { signature, ..self }
    }

    fn with_marks(self, marks: Vec<PieceMark>) -> Self {
        Self { marks, ..self }
    }

    fn with_head_lines(self, head_lines: Option<RangeInclusive<usize>>) -> Self {
        Self { head_lines, ..self }
    }

    fn with_moved_body(self, moved_body: Option<String>) -> Self {
        Self { moved_body, ..self }
    }
}

#[derive(Debug)]
pub struct ChangedFile {
    pub path: FilePath,
    /// Where the file lived at base when it was renamed.
    pub old_path: Option<FilePath>,
    pub binary: bool,
    pub status: FileStatus,
    pub added: usize,
    pub removed: usize,
    pub pieces: Vec<Piece>,
    /// Every change of the file, whichever piece holds it.
    pub hunks: Vec<Hunk>,
    /// Ids of changed symbols no piece could hold: their lines show on no page, so the
    /// reviewer is told to look at them on the host.
    pub not_shown: Vec<String>,
}

pub fn cut(source: &dyn CodeSource, base: &Sha, head: &Sha) -> anyhow::Result<Vec<ChangedFile>> {
    let diffs = source.diff(base, head)?;
    cut_diffs(source, base, head, &diffs)
}

/// `cut` of only the files at `paths`, by their path at `head`. A review asks what changed in its own
/// files since an older head the reviewer read; from a head before a merge of the default branch the
/// whole diff holds every file that merge brought, often hundreds, which this leaves uncut.
pub fn cut_only(
    source: &dyn CodeSource,
    base: &Sha,
    head: &Sha,
    paths: &BTreeSet<&FilePath>,
) -> anyhow::Result<Vec<ChangedFile>> {
    let mut diffs = source.diff_of_files(base, head, paths)?;
    diffs.retain(|diff| diff.file_path().is_some_and(|path| paths.contains(path)));
    cut_diffs(source, base, head, &diffs)
}

fn cut_diffs(
    source: &dyn CodeSource,
    base: &Sha,
    head: &Sha,
    diffs: &[FileDiff],
) -> anyhow::Result<Vec<ChangedFile>> {
    source.read_ahead(&files_cut_reads(base, head, diffs));
    let generated = generated_files(source, head);
    let mut files = cut_each(diffs, |diff| {
        let path = diff.file_path().context("a changed file has no path")?;
        let context = CutContext {
            source,
            base,
            head,
            diff,
            path,
        };
        let PlacedChanges { pieces, not_shown } = match context.cut_by_file_rules(&generated) {
            Some(pieces) => PlacedChanges {
                pieces,
                not_shown: Vec::new(),
            },
            None => context.cut_by_symbols()?,
        };
        Ok(ChangedFile {
            path: path.clone(),
            old_path: diff
                .old_path
                .clone()
                .filter(|old| old.as_str() != diff.path()),
            binary: diff.binary,
            status: diff.status(),
            added: diff.added.len(),
            removed: diff.removed.len(),
            pieces,
            hunks: diff.hunks.clone(),
            not_shown,
        })
    })
    .into_iter()
    .collect::<anyhow::Result<Vec<ChangedFile>>>()?;
    mark_moved_symbols(&mut files);
    Ok(files)
}

/// Files are cut on several threads: finding a big PR's symbols is most of what an open does before its
/// first screen. The results keep the order of `diffs`.
fn cut_each<T: Send>(diffs: &[FileDiff], cut: impl Fn(&FileDiff) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let mut cut_files: Vec<(usize, T)> = thread::scope(|scope| {
        let workers: Vec<_> = (0..PARALLEL_CUTS.min(diffs.len()))
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(diff) = diffs.get(index) else {
                            break done;
                        };
                        done.push((index, cut(diff)));
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| {
                worker
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    });
    cut_files.sort_unstable_by_key(|(index, _)| *index);
    cut_files.into_iter().map(|(_, file)| file).collect()
}

/// Generated files are read too, since `.gitattributes` is not known yet.
fn files_cut_reads(base: &Sha, head: &Sha, diffs: &[FileDiff]) -> Vec<FileAt> {
    let cut_by_symbols = diffs.iter().filter(|diff| {
        !diff.binary
            && diff.status() != FileStatus::Deleted
            && (!is_cut_per_hunk(diff.path()) || diff.hunks.is_empty())
            && Language::for_pieces(diff.path()).is_some()
    });
    let both_sides = cut_by_symbols.flat_map(|diff| {
        let at_base = diff.old_path.as_ref().map(|path| (base, path));
        let at_head = diff.new_path.as_ref().map(|path| (head, path));
        at_base.into_iter().chain(at_head)
    });
    git_attributes()
        .iter()
        .map(|path| (head, path))
        .chain(both_sides)
        .map(|(sha, path)| FileAt {
            sha: sha.clone(),
            path: path.clone(),
        })
        .collect()
}

const GIT_ATTRIBUTES: &str = ".gitattributes";

fn git_attributes() -> Option<FilePath> {
    FilePath::new(GIT_ATTRIBUTES).ok()
}

fn generated_files(source: &dyn CodeSource, head: &Sha) -> GeneratedFiles {
    let attributes_at_head = git_attributes()
        .and_then(|path| source.file_at(head, &path).ok())
        .unwrap_or_default();
    GeneratedFiles::new(&attributes_at_head)
}

/// What cutting one changed file into pieces needs to know.
struct CutContext<'a> {
    source: &'a dyn CodeSource,
    base: &'a Sha,
    head: &'a Sha,
    diff: &'a FileDiff,
    path: &'a FilePath,
}

impl<'a> CutContext<'a> {
    /// With no symbol piece the whole file is one piece, which shows every change.
    fn cut_by_symbols(&self) -> anyhow::Result<PlacedChanges> {
        let placed = match Language::for_pieces(self.diff.path()) {
            Some(language) => self.cut_symbols(language)?,
            None => PlacedChanges::default(),
        };
        Ok(if placed.pieces.is_empty() {
            PlacedChanges {
                pieces: vec![self.whole_file_piece()],
                not_shown: Vec::new(),
            }
        } else {
            placed
        })
    }

    /// Every file-level decision, made before any symbol is looked for.
    /// `None` means the file is a normal source file and symbols decide its pieces.
    fn cut_by_file_rules(&self, generated: &GeneratedFiles) -> Option<Vec<Piece>> {
        let diff = self.diff;
        if generated.contains(diff.path()) {
            let piece = self.whole_file_piece();
            return Some(vec![piece.with_marks(vec![PieceMark::Generated])]);
        }
        if image_facts::is_image_path(diff.path())
            && (diff.binary || image_facts::is_svg_path(diff.path()))
        {
            return Some(vec![self.image_piece()]);
        }
        if diff.binary || diff.status() == FileStatus::Deleted {
            return Some(vec![self.whole_file_piece()]);
        }
        if is_cut_per_hunk(diff.path()) && !diff.hunks.is_empty() {
            return Some(self.hunk_pieces());
        }
        None
    }

    fn hunk_pieces(&self) -> Vec<Piece> {
        self.diff
            .hunks
            .iter()
            .enumerate()
            .map(|(index, hunk)| {
                let removed: Vec<&Line> = hunk.removed.iter().collect();
                let added: Vec<&Line> = hunk.added.iter().collect();
                Piece::new(
                    PieceId::hunk(self.path.clone(), index + 1),
                    PieceKind::Hunk,
                    self.diff.status().into(),
                    &removed,
                    &added,
                )
                .with_signature(Some(hunk.header.clone()))
            })
            .collect()
    }

    fn whole_file_piece(&self) -> Piece {
        let removed: Vec<&Line> = self.diff.removed.iter().collect();
        let added: Vec<&Line> = self.diff.added.iter().collect();
        Piece::new(
            PieceId::whole_file(self.path.clone()),
            PieceKind::File,
            self.diff.status().into(),
            &removed,
            &added,
        )
    }

    fn image_piece(&self) -> Piece {
        let size_at = |sha: &Sha, path: Option<&FilePath>| {
            let path = path?;
            if self.source.blob_info_at(sha, path).ok()?.size > image_facts::MAX_PREVIEW_BYTES {
                return None;
            }
            let bytes = self.source.blob_at(sha, path).ok()?;
            image_facts::measure(path.as_str(), &bytes)
        };
        let mut piece = self.whole_file_piece();
        piece.kind = PieceKind::Image;
        piece.image = Some(ImageChange {
            base: size_at(self.base, self.diff.old_path.as_ref()),
            head: size_at(self.head, self.diff.new_path.as_ref()),
        });
        piece
    }

    fn symbols_at(
        &self,
        sha: &Sha,
        path: Option<&FilePath>,
        language: Language,
    ) -> anyhow::Result<Symbols> {
        Ok(match path {
            Some(path) => Symbols::find(&self.source.file_at(sha, path)?, language),
            None => Symbols::find("", language),
        })
    }

    fn cut_symbols(&self, language: Language) -> anyhow::Result<PlacedChanges> {
        let base_symbols = self.symbols_at(self.base, self.diff.old_path.as_ref(), language)?;
        let head_symbols = self.symbols_at(self.head, self.diff.new_path.as_ref(), language)?;
        let pairing = SymbolPairing::new(&base_symbols, &head_symbols);
        let changes = join_blank_line_changes(self.changes_by_slot(&pairing));
        Ok(place_changes(&pairing, changes, self.diff.status().into()))
    }

    /// Changed lines grouped by head slot: a removed line of a renamed symbol counts for its head name.
    fn changes_by_slot(&self, pairing: &SymbolPairing) -> Vec<SymbolChange<'a>> {
        let diff = self.diff;
        let mut changes = ChangesBySlot::new(self.path);
        for line in &diff.removed {
            let slot = pairing.head_slot_of_removed_line(line.number.into());
            changes.entry(slot).removed.push(line);
        }
        for line in &diff.added {
            let slot = pairing.head_slot_of_added_line(line.number.into());
            changes.entry(slot).added.push(line);
        }
        changes.in_order
    }
}

/// The symbols of a file at base and at head, and which base symbol continues as which head symbol.
struct SymbolPairing<'a> {
    base: &'a Symbols,
    head: &'a Symbols,
    head_path_of_base: HashMap<String, String>,
    base_path_of_head: HashMap<String, String>,
}

impl<'a> SymbolPairing<'a> {
    fn new(base: &'a Symbols, head: &'a Symbols) -> Self {
        let head_path_of_base = base.pair_with_head(head);
        let base_path_of_head = head_path_of_base
            .iter()
            .map(|(base, head)| (head.clone(), base.clone()))
            .collect();
        Self {
            base,
            head,
            head_path_of_base,
            base_path_of_head,
        }
    }

    fn head_slot_of_removed_line(&self, base_line: usize) -> Slot {
        match self.base.slot_at(base_line) {
            Slot::Symbol(path) => {
                Slot::Symbol(self.head_path_of_base.get(&path).cloned().unwrap_or(path))
            }
            other => other,
        }
    }

    fn head_slot_of_added_line(&self, head_line: usize) -> Slot {
        self.head.slot_at(head_line)
    }

    /// The symbol a slot pair names at base and at head, `None` on a side that lacks it.
    fn symbols_in(&self, slots: &SlotPair) -> (Option<&'a Symbol>, Option<&'a Symbol>) {
        (
            symbol_in(self.base, &slots.base),
            symbol_in(self.head, &slots.head),
        )
    }

    fn tokens_in(&self, slots: &SlotPair) -> (Vec<&'a str>, Vec<&'a str>) {
        (
            self.base.tokens_in(&slots.base),
            self.head.tokens_in(&slots.head),
        )
    }

    fn has_same_text_in(&self, slots: &SlotPair) -> bool {
        self.base.text_in(&slots.base) == self.head.text_in(&slots.head)
    }

    fn slots_of(&self, head_slot: &Slot) -> SlotPair {
        let base = match head_slot {
            Slot::Symbol(path) => {
                Slot::Symbol(self.base_path_of_head.get(path).unwrap_or(path).clone())
            }
            other => other.clone(),
        };
        SlotPair {
            base,
            head: head_slot.clone(),
        }
    }
}

/// The same part of a file as it is named at base and at head.
struct SlotPair {
    base: Slot,
    head: Slot,
}

#[derive(Default)]
struct PlacedChanges {
    pieces: Vec<Piece>,
    not_shown: Vec<String>,
}

/// Pieces in file order. A change on a symbol found on neither side cannot become a piece;
/// it is named, not dropped.
fn place_changes(
    pairing: &SymbolPairing,
    changes: Vec<SymbolChange>,
    file_status: PieceStatus,
) -> PlacedChanges {
    let mut pieces: Vec<(usize, Piece)> = Vec::new();
    let mut not_shown = Vec::new();
    for change in changes {
        match symbol_piece(pairing, &change, file_status) {
            Some(placed) => pieces.push(placed),
            None => not_shown.push(format!("{}#{}", change.path, change.slot.id())),
        }
    }
    pieces.sort_by_key(|(position, _)| *position);
    PlacedChanges {
        pieces: pieces.into_iter().map(|(_, piece)| piece).collect(),
        not_shown,
    }
}

fn symbol_piece(
    pairing: &SymbolPairing,
    change: &SymbolChange,
    file_status: PieceStatus,
) -> Option<(usize, Piece)> {
    let slots = pairing.slots_of(&change.slot);
    let (in_base, in_head) = pairing.symbols_in(&slots);
    let (kind, status) = kind_and_status(&change.slot, in_base, in_head, file_status)?;
    let position = in_head
        .or(in_base)
        .map_or_else(|| change.first_line(), |symbol| symbol.first_line);
    let (base_tokens, head_tokens) = pairing.tokens_in(&slots);
    let mark = mark_for(change, &slots, pairing, base_tokens == head_tokens);
    let moved_body = match (&change.slot, status) {
        (Slot::Symbol(_), PieceStatus::Added) => Some(head_tokens.join(TOKEN_SEPARATOR)),
        (Slot::Symbol(_), PieceStatus::Deleted) => Some(base_tokens.join(TOKEN_SEPARATOR)),
        _ => None,
    };
    let id = PieceId::symbol(change.path.clone(), change.slot.id()).ok()?;
    let piece = Piece::new(id, kind, status, &change.removed, &change.added)
        .with_marks(mark.into_iter().collect())
        .with_signature(in_head.or(in_base).map(|symbol| symbol.signature.clone()))
        .with_moved_body(moved_body)
        .with_head_lines(in_head.map(|symbol| symbol.first_line..=symbol.last_line));
    Some((position, piece))
}

/// None for a symbol slot found on neither base nor head, which pairing never produces.
fn kind_and_status(
    slot: &Slot,
    in_base: Option<&Symbol>,
    in_head: Option<&Symbol>,
    file_status: PieceStatus,
) -> Option<(PieceKind, PieceStatus)> {
    Some(match (slot, in_base, in_head) {
        (Slot::Imports, ..) => (PieceKind::Imports, file_status),
        (Slot::Top, ..) => (PieceKind::Top, file_status),
        (_, None, Some(symbol)) => (symbol.kind, PieceStatus::Added),
        (_, Some(symbol), None) => (symbol.kind, PieceStatus::Deleted),
        (_, Some(_), Some(symbol)) => (symbol.kind, PieceStatus::Modified),
        (_, None, None) => return None,
    })
}

/// Same tokens on both sides means only formatting changed, or the symbol only moved inside the file.
fn mark_for(
    change: &SymbolChange,
    slots: &SlotPair,
    pairing: &SymbolPairing,
    same_tokens: bool,
) -> Option<PieceMark> {
    if !same_tokens {
        return None;
    }
    let moved = matches!(change.slot, Slot::Symbol(_))
        && change.moves_code()
        && pairing.has_same_text_in(slots);
    Some(if moved {
        PieceMark::Moved
    } else {
        PieceMark::Format
    })
}

/// A blank changed line rides along with the piece of the nearest real changed line: its own piece
/// on a tie, else the first. So a class piece does not show blank lines from all over the file,
/// as each one between two new methods sits nearer to one of them. Blank lines stay a piece of their
/// own only when nothing else changed.
fn join_blank_line_changes(changes: Vec<SymbolChange>) -> Vec<SymbolChange> {
    if !changes.iter().any(SymbolChange::moves_code) {
        return changes;
    }
    let mut blank_lines = Vec::new();
    let mut changes: Vec<SymbolChange> = changes
        .into_iter()
        .filter_map(|mut change| {
            for (is_added, lines) in [(false, &mut change.removed), (true, &mut change.added)] {
                let (blank, code): (Vec<_>, Vec<_>) = lines
                    .drain(..)
                    .partition(|line| line.text.trim().is_empty());
                *lines = code;
                blank_lines.extend(
                    blank
                        .into_iter()
                        .map(|line| (change.slot.clone(), is_added, line)),
                );
            }
            change.moves_code().then_some(change)
        })
        .collect();
    for (own_slot, is_added, line) in blank_lines {
        let number = usize::from(line.number);
        let Some(nearest) = changes.iter_mut().min_by_key(|change| {
            (
                change.distance_to(number, is_added),
                change.slot != own_slot,
            )
        }) else {
            continue;
        };
        if is_added {
            nearest.added.push(line);
        } else {
            nearest.removed.push(line);
        }
    }
    for change in &mut changes {
        change.added.sort_by_key(|line| line.number);
        change.removed.sort_by_key(|line| line.number);
    }
    changes
}

fn symbol_in<'s>(symbols: &'s Symbols, slot: &Slot) -> Option<&'s Symbol> {
    match slot {
        Slot::Symbol(path) => symbols.named(path),
        Slot::Imports | Slot::Top => None,
    }
}

const TOKEN_SEPARATOR: &str = "\u{1f}";

/// A symbol deleted in one place and added in another with the same tokens did not change.
fn mark_moved_symbols(files: &mut [ChangedFile]) {
    let mut deleted: Vec<&mut Piece> = Vec::new();
    let mut added: Vec<&mut Piece> = Vec::new();
    for piece in files.iter_mut().flat_map(|file| file.pieces.iter_mut()) {
        match (piece.status, piece.moved_body.is_some()) {
            (PieceStatus::Deleted, true) => deleted.push(piece),
            (PieceStatus::Added, true) => added.push(piece),
            _ => {}
        }
    }
    for deleted_piece in &mut deleted {
        let counterpart = added.iter_mut().find(|candidate| {
            candidate.marks.is_empty()
                && candidate.kind == deleted_piece.kind
                && candidate.moved_body == deleted_piece.moved_body
        });
        if let Some(counterpart) = counterpart {
            counterpart.marks.push(PieceMark::Moved);
            deleted_piece.marks.push(PieceMark::Moved);
        }
    }
}

struct SymbolChange<'a> {
    path: &'a FilePath,
    slot: Slot,
    removed: Vec<&'a Line>,
    added: Vec<&'a Line>,
}

/// The changes of a file, in the order their slots are first changed.
struct ChangesBySlot<'a> {
    path: &'a FilePath,
    in_order: Vec<SymbolChange<'a>>,
    places: HashMap<Slot, usize>,
}

impl<'a> ChangesBySlot<'a> {
    fn new(path: &'a FilePath) -> Self {
        Self {
            path,
            in_order: Vec::new(),
            places: HashMap::new(),
        }
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "the index is the place just found or of the entry just pushed"
    )]
    fn entry(&mut self, slot: Slot) -> &mut SymbolChange<'a> {
        let next = self.in_order.len();
        let place = *self.places.entry(slot.clone()).or_insert(next);
        if place == next {
            self.in_order.push(SymbolChange {
                path: self.path,
                slot,
                removed: Vec::new(),
                added: Vec::new(),
            });
        }
        &mut self.in_order[place]
    }
}

impl SymbolChange<'_> {
    fn moves_code(&self) -> bool {
        self.added
            .iter()
            .chain(&self.removed)
            .any(|line| !line.text.trim().is_empty())
    }

    /// To the nearest line on the same side, as added and removed lines count from different files.
    fn distance_to(&self, line: usize, is_added: bool) -> usize {
        let side = if is_added { &self.added } else { &self.removed };
        let other_side = if is_added { &self.removed } else { &self.added };
        let lines = if side.is_empty() { other_side } else { side };
        lines
            .iter()
            .map(|other| usize::from(other.number).abs_diff(line))
            .min()
            .unwrap_or(usize::MAX)
    }

    fn first_line(&self) -> usize {
        self.added
            .iter()
            .chain(&self.removed)
            .map(|line| usize::from(line.number))
            .min()
            .unwrap_or_default()
    }
}

impl From<FileStatus> for PieceStatus {
    fn from(file: FileStatus) -> Self {
        match file {
            FileStatus::Added => Self::Added,
            FileStatus::Deleted => Self::Deleted,
            FileStatus::Modified | FileStatus::Renamed => Self::Modified,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::line_number::LineNumber;

    #[test]
    fn a_change_on_a_symbol_found_on_neither_side_is_named_as_not_shown() {
        let none = Symbols::find("", Language::Php);
        let pairing = SymbolPairing::new(&none, &none);
        let line = Line {
            number: LineNumber::try_from(3_usize).unwrap(),
            text: "ghost();".to_owned(),
        };
        let ghost = FilePath::new("app/Ghost.php").unwrap();
        let change = SymbolChange {
            path: &ghost,
            slot: Slot::Symbol("Ghost::run".to_owned()),
            removed: Vec::new(),
            added: vec![&line],
        };

        let placed = place_changes(&pairing, vec![change], PieceStatus::Modified);

        assert!(placed.pieces.is_empty());
        assert_eq!(placed.not_shown, ["app/Ghost.php#Ghost::run"]);
    }
}
