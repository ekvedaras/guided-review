//! The rows of a file box in each `DiffLayout`.

use super::diff_line::{DiffLine, LineKind};
use crate::diff_layout::DiffLayout;

/// What one row of a file box shows.
pub(super) enum RowUnit<'a> {
    Single(&'a DiffLine),
    /// A removed line and the added one that only adds words to it, drawn as the added one: the marked
    /// words are the whole change, so the old text would only repeat the rest.
    Extended {
        old: &'a DiffLine,
        new: &'a DiffLine,
    },
    /// An unchanged line shows on both sides; a run of removed lines is paired, in order, with the
    /// run of added lines right after it, and the longer run's extra lines have an empty other side.
    Pair {
        left: Option<&'a DiffLine>,
        right: Option<&'a DiffLine>,
    },
}

impl<'a> RowUnit<'a> {
    pub(super) fn lines(&self) -> impl Iterator<Item = &'a DiffLine> {
        let (first, second) = match self {
            Self::Single(line) => (Some(*line), None),
            Self::Extended { old, new } => (Some(*old), Some(*new)),
            Self::Pair { left, right } => (*left, *right),
        };
        first.into_iter().chain(second)
    }
}

pub(super) fn row_units(rows: &[DiffLine], layout: DiffLayout) -> Vec<RowUnit<'_>> {
    match layout {
        DiffLayout::Unified => in_one_column(rows),
        DiffLayout::SideBySide => paired(rows),
    }
}

/// A run of removed lines and the run of added lines right after it, then what follows them.
fn split_run(rows: &[DiffLine]) -> (&[DiffLine], &[DiffLine], &[DiffLine]) {
    let run_of = |rows: &[DiffLine], kind: LineKind| {
        rows.iter().take_while(|line| line.kind == kind).count()
    };
    let (removed, after_removed) = rows.split_at(run_of(rows, LineKind::Removed));
    let (added, after_added) = after_removed.split_at(run_of(after_removed, LineKind::Added));
    (removed, added, after_added)
}

fn in_one_column(rows: &[DiffLine]) -> Vec<RowUnit<'_>> {
    let mut units = Vec::with_capacity(rows.len());
    let mut rest = rows;
    while let Some((first, after)) = rest.split_first() {
        if matches!(first.kind, LineKind::Context { .. }) {
            units.push(RowUnit::Single(first));
            rest = after;
            continue;
        }
        let (mut removed, added, after_run) = split_run(rest);
        // The added lines wait for the removed ones above the next extended line, so both stay in file order.
        let mut waiting = Vec::new();
        for new in added {
            let extended = new.extends.and_then(|base_line| {
                removed
                    .iter()
                    .position(|old| old.location.line == base_line)
            });
            let Some((above, [old, below @ ..])) =
                extended.and_then(|index| removed.split_at_checked(index))
            else {
                waiting.push(RowUnit::Single(new));
                continue;
            };
            units.extend(above.iter().map(RowUnit::Single));
            units.append(&mut waiting);
            units.push(RowUnit::Extended { old, new });
            removed = below;
        }
        units.extend(removed.iter().map(RowUnit::Single));
        units.append(&mut waiting);
        rest = after_run;
    }
    units
}

fn paired(rows: &[DiffLine]) -> Vec<RowUnit<'_>> {
    let mut units = Vec::with_capacity(rows.len());
    let mut rest = rows;
    while let Some((first, after)) = rest.split_first() {
        if matches!(first.kind, LineKind::Context { .. }) {
            units.push(RowUnit::Pair {
                left: Some(first),
                right: Some(first),
            });
            rest = after;
            continue;
        }
        let (removed, added, after_added) = split_run(rest);
        for index in 0..removed.len().max(added.len()) {
            units.push(RowUnit::Pair {
                left: removed.get(index),
                right: added.get(index),
            });
        }
        rest = after_added;
    }
    units
}
