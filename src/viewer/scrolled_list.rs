//! A list scrolled by pixels whose lines have heights known before they are drawn, so where a line
//! sits, and how far to scroll to bring one into sight, is arithmetic.

/// A line of a scrolled list and its height in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ScrolledLine {
    /// Names the rows under it, so it comes into sight with the first of them.
    Heading(f32),
    Row(f32),
}

impl ScrolledLine {
    const fn height(self) -> f32 {
        match self {
            Self::Heading(height) | Self::Row(height) => height,
        }
    }
}

/// The lines of a list seen through a view that is as tall as the list, up to a most.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScrolledList {
    lines: Vec<ScrolledLine>,
    /// Where each line starts from the top of the list, then where the last one ends.
    edges: Vec<f32>,
    most_in_view: f32,
}

impl ScrolledList {
    pub fn new(lines: impl IntoIterator<Item = ScrolledLine>, most_in_view: f32) -> Self {
        let lines: Vec<ScrolledLine> = lines.into_iter().collect();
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
        }
    }

    pub fn view_height(&self) -> f32 {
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
        let leads_group = line
            .checked_sub(1)
            .and_then(|above| self.lines.get(above))
            .is_some_and(|above| matches!(above, ScrolledLine::Heading(_)));
        let first = if leads_group { line - 1 } else { line };
        let (top, bottom) = (self.top_of(first), self.top_of(line + 1));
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

    fn top_of(&self, line: usize) -> f32 {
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
