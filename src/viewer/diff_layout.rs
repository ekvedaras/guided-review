//! The rows of a file box in each `DiffLayout`.

use super::diff_line::{DiffLine, LineKind};
use crate::diff_layout::DiffLayout;

/// What one row of a file box shows.
pub(super) enum RowUnit<'a> {
    Single(&'a DiffLine),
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
            Self::Pair { left, right } => (*left, *right),
        };
        first.into_iter().chain(second)
    }
}

pub(super) fn row_units(rows: &[DiffLine], layout: DiffLayout) -> Vec<RowUnit<'_>> {
    match layout {
        DiffLayout::Unified => rows.iter().map(RowUnit::Single).collect(),
        DiffLayout::SideBySide => paired(rows),
    }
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
        let removed_count = rest
            .iter()
            .take_while(|line| line.kind == LineKind::Removed)
            .count();
        let (removed, after_removed) = rest.split_at(removed_count);
        let added_count = after_removed
            .iter()
            .take_while(|line| line.kind == LineKind::Added)
            .count();
        let (added, after_added) = after_removed.split_at(added_count);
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
