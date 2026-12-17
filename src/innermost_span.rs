//! Which of many nested line spans (symbols, declarations, pieces) is the innermost at a line, worked
//! out for every line once. Looking through all spans for each line froze the app on a file of tens of
//! thousands of lines, which has thousands of both.

use std::ops::RangeInclusive;

#[derive(Debug, Default)]
pub struct InnermostSpans {
    /// For each line, from line 1, the span's index plus one; 0 where there is none.
    by_line: Box<[u32]>,
}

impl InnermostSpans {
    /// Each span with the index `at` answers with, the outer ones before those inside them: where
    /// spans overlap, the later one is the innermost. Lines count from 1.
    pub fn of(outer_first: impl IntoIterator<Item = (usize, RangeInclusive<usize>)>) -> Self {
        let mut by_line: Vec<u32> = Vec::new();
        for (index, lines) in outer_first {
            let Ok(mark) = u32::try_from(index + 1) else {
                continue;
            };
            let (start, end) = (lines.start().saturating_sub(1), *lines.end());
            if by_line.len() < end {
                by_line.resize(end, 0);
            }
            if let Some(span) = by_line.get_mut(start..end) {
                span.fill(mark);
            }
        }
        Self {
            by_line: by_line.into(),
        }
    }

    pub fn at(&self, line: usize) -> Option<usize> {
        let mark = *self.by_line.get(line.checked_sub(1)?)?;
        usize::try_from(mark.checked_sub(1)?).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::InnermostSpans;

    #[test]
    fn the_later_span_is_the_innermost_where_spans_overlap() {
        let spans = InnermostSpans::of([(4, 2..=8), (1, 3..=4), (2, 6..=6)]);

        let at: Vec<Option<usize>> = (0..=9).map(|line| spans.at(line)).collect();

        assert_eq!(
            at,
            [
                None,
                None,
                Some(4),
                Some(1),
                Some(1),
                Some(4),
                Some(2),
                Some(4),
                Some(4),
                None
            ]
        );
    }
}
