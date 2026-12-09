//! Comment drafts after new commits: a draft whose lines the commits left alone moves with them to the new
//! head, so it can still be sent; one on lines they changed keeps its old head and is placed again.

use crate::code_source::CodeSource;
use crate::file_path::FilePath;
use crate::line_range::LineRange;
use crate::pull_request::Sha;

use super::comments::CommentPlace;
use super::line_location::{LineLocation, Side};
use super::outdated_lines::LineFollower;

/// The base and head a tour is pinned to.
#[derive(Debug, Clone, Copy)]
pub(super) struct Pinned<'a> {
    pub base: &'a Sha,
    pub head: &'a Sha,
}

impl<'a> Pinned<'a> {
    fn commit_of(self, side: Side) -> &'a Sha {
        match side {
            Side::Base => self.base,
            Side::Head => self.head,
        }
    }
}

/// Follows draft places from one pin to the next, reading each pair of commits' diff once.
pub(super) struct DraftFollower<'a, S: CodeSource + ?Sized> {
    source: &'a S,
    lines: LineFollower<'a, S>,
    from: Pinned<'a>,
    to: Pinned<'a>,
}

impl<'a, S: CodeSource + ?Sized> DraftFollower<'a, S> {
    pub(super) fn new(source: &'a S, from: Pinned<'a>, to: Pinned<'a>) -> Self {
        Self {
            source,
            lines: LineFollower::new(source),
            from,
            to,
        }
    }

    /// Where the place is at the new pin, while every line it covers reads as it did. A comment on a
    /// whole file has no lines to change.
    pub(super) fn follow(&mut self, place: &CommentPlace) -> Option<CommentPlace> {
        let CommentPlace::Lines { start, end } = place else {
            return Some(place.clone());
        };
        let (start_line, end_line) = if start.side == end.side {
            let range = LineRange::new(start.line, end.line);
            let followed = self.unchanged(&start.path, start.side, range)?;
            (followed.start, followed.end)
        } else {
            let at = |location: &LineLocation| LineRange::new(location.line, location.line);
            (
                self.unchanged(&start.path, start.side, at(start))?.start,
                self.unchanged(&end.path, end.side, at(end))?.end,
            )
        };
        Some(CommentPlace::Lines {
            start: LineLocation {
                line: start_line,
                ..start.clone()
            },
            end: LineLocation {
                line: end_line,
                ..end.clone()
            },
        })
    }

    fn unchanged(&mut self, path: &FilePath, side: Side, lines: LineRange) -> Option<LineRange> {
        let (from, to) = (self.from.commit_of(side), self.to.commit_of(side));
        let followed = self.lines.follow(path, lines, from, to)?;
        let now = self.source.file_at(to, path).ok()?;
        let first = usize::from(followed.start) - 1;
        let count = usize::from(followed.end) - first;
        let reads_the_same = followed
            .before
            .iter()
            .map(String::as_str)
            .eq(now.lines().skip(first).take(count));
        (!followed.were_changed && reads_the_same)
            .then(|| LineRange::new(followed.start, followed.end))
    }
}
