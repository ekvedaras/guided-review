//! The rules every list with a selection follows, apart from any window: where the keys put the
//! selection (`ListCursor`), and how far to scroll to bring it into sight (`ScrolledList`), a list
//! scrolled by pixels whose lines have heights known before they are drawn.

/// Where the keys have put a list's selection among the rows they stop on. Past either end it comes
/// round to the other, in every list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ListCursor {
    at: usize,
    stops: usize,
}

impl ListCursor {
    /// On the `at`th of `stops` rows, or on the last when there are fewer.
    pub const fn on(at: usize, stops: usize) -> Self {
        Self {
            at: if at < stops {
                at
            } else {
                stops.saturating_sub(1)
            },
            stops,
        }
    }

    pub const fn at(self) -> usize {
        self.at
    }

    pub const fn down(self) -> Self {
        Self {
            at: match (self.at + 1).checked_rem(self.stops) {
                Some(next) => next,
                None => 0,
            },
            stops: self.stops,
        }
    }

    pub const fn up(self) -> Self {
        Self {
            at: match self.at.checked_sub(1) {
                Some(above) => above,
                None => self.stops.saturating_sub(1),
            },
            stops: self.stops,
        }
    }
}

/// A line of a scrolled list and its height in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ScrolledLine {
    /// Names the rows under it, so it comes into sight with the first of them.
    Heading(f32),
    Row(f32),
    /// A row with its body open under it, as tall as it is drawn: at least this, the row alone.
    Open(f32),
}

impl ScrolledLine {
    pub const fn height(self) -> f32 {
        match self {
            Self::Heading(height) | Self::Row(height) | Self::Open(height) => height,
        }
    }

    const fn with_height(self, height: f32) -> Self {
        match self {
            Self::Heading(_) => Self::Heading(height),
            Self::Row(_) => Self::Row(height),
            Self::Open(_) => Self::Open(height),
        }
    }
}

/// The line under the pointer. Lines report leaving and entering in no set order, so leaving a line
/// the pointer is no longer over changes nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HoveredLine(Option<usize>);

impl HoveredLine {
    pub const fn line(self) -> Option<usize> {
        self.0
    }

    pub const fn enter(&mut self, line: usize) {
        self.0 = Some(line);
    }

    pub fn leave(&mut self, line: usize) {
        if self.0 == Some(line) {
            self.0 = None;
        }
    }

    pub const fn clear(&mut self) {
        self.0 = None;
    }
}

/// The lines of a list seen through a view that is as tall as the list, up to a most.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScrolledList {
    lines: Vec<ScrolledLine>,
    /// Where each line starts from the top of the list, then where the last one ends.
    edges: Vec<f32>,
    most_in_view: f32,
    /// The heading of the group at the view's top stays there, over its rows.
    headings_pinned: bool,
}

impl ScrolledList {
    pub fn new(lines: impl IntoIterator<Item = ScrolledLine>, most_in_view: f32) -> Self {
        Self::of(lines.into_iter().collect(), most_in_view)
    }

    fn of(lines: Vec<ScrolledLine>, most_in_view: f32) -> Self {
        let edges = std::iter::once(0.)
            .chain(lines.iter().scan(0., |end, line| {
                *end += line.height();
                Some(*end)
            }))
            .collect();
        Self {
            lines,
            edges,
            most_in_view,
            headings_pinned: false,
        }
    }

    /// The same list with the heading of the group at the view's top pinned there over its rows, so a
    /// row brought into sight from above comes to just under it.
    #[must_use]
    pub const fn with_headings_pinned(mut self) -> Self {
        self.headings_pinned = true;
        self
    }

    /// The same list with the height drawn in place of the one each line said, where `measured`
    /// knows it.
    #[must_use]
    pub fn with_heights_measured(&self, measured: impl Fn(usize) -> Option<f32>) -> Self {
        let lines = self
            .lines
            .iter()
            .enumerate()
            .map(|(at, line)| measured(at).map_or(*line, |height| line.with_height(height)))
            .collect();
        Self {
            headings_pinned: self.headings_pinned,
            ..Self::of(lines, self.most_in_view)
        }
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn line(&self, at: usize) -> Option<ScrolledLine> {
        self.lines.get(at).copied()
    }

    /// All of the list up to the most; all of the most while a row is open, as its height is not known
    /// before it is drawn.
    pub fn view_height(&self) -> f32 {
        if self
            .lines
            .iter()
            .any(|line| matches!(line, ScrolledLine::Open(_)))
        {
            return self.most_in_view;
        }
        self.content_height().min(self.most_in_view)
    }

    pub fn overflows(&self) -> bool {
        self.content_height() > self.most_in_view
    }

    /// How far the list is scrolled when `line` is at the view's top edge, `into_line` of it above it.
    pub fn scrolled_at(&self, line: usize, into_line: f32) -> f32 {
        self.top_of(line) + into_line
    }

    /// The line at the view's top edge when the list is scrolled `scrolled`, and how much of it is above.
    pub fn line_at(&self, scrolled: f32) -> (usize, f32) {
        let scrolled = scrolled.clamp(0., self.most_scrolled());
        let line = self
            .edges
            .iter()
            .skip(1)
            .position(|end| scrolled < *end)
            .unwrap_or_else(|| self.lines.len().saturating_sub(1));
        (line, scrolled - self.top_of(line))
    }

    /// How far to scroll from `scrolled` so the row `line` is in full sight, and so is the heading over
    /// it when it is its group's first row. The list moves only as far as that needs: what is in sight
    /// stays where it is, a row above the view comes to its top edge and one below to its bottom edge.
    pub fn revealing(&self, line: usize, scrolled: f32) -> f32 {
        let (top, bottom) = (
            self.top_of(line) - self.covered_over(line),
            self.top_of(line + 1),
        );
        let view = self.view_height();
        let revealed = if top < scrolled {
            top
        } else if bottom > scrolled + view {
            bottom - view
        } else {
            scrolled
        };
        revealed.clamp(0., self.most_scrolled())
    }

    /// How much of the list over `line` must be in sight with it: the heading of its group when that
    /// is pinned, or when `line` is the group's first row.
    fn covered_over(&self, line: usize) -> f32 {
        let heading_above = |lines: &[ScrolledLine]| match lines.last() {
            Some(ScrolledLine::Heading(height)) => Some(*height),
            _ => None,
        };
        let above = self.lines.get(..line).unwrap_or_default();
        if let Some(height) = heading_above(above) {
            return height;
        }
        if !self.headings_pinned {
            return 0.;
        }
        above
            .iter()
            .rev()
            .find_map(|line| match line {
                ScrolledLine::Heading(height) => Some(*height),
                ScrolledLine::Row(_) | ScrolledLine::Open(_) => None,
            })
            .unwrap_or(0.)
    }

    /// Where `line` starts from the top of the list; past the last line, where the list ends.
    pub fn top_of(&self, line: usize) -> f32 {
        self.edges
            .get(line)
            .copied()
            .unwrap_or_else(|| self.content_height())
    }

    fn content_height(&self) -> f32 {
        self.edges.last().copied().unwrap_or(0.)
    }

    fn most_scrolled(&self) -> f32 {
        (self.content_height() - self.most_in_view).max(0.)
    }
}
