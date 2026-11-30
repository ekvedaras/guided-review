//! One way to draw a label whose search-matched letters stand out, for every list with a search box.

use std::ops::Range;

use gpui::{FontWeight, HighlightStyle, SharedString, StyledText};

use super::palette::Colors;
use crate::viewer::byte_runs;

/// How the letters a search matched are drawn: the theme's match colour, heavier.
pub(super) fn match_style(colors: &Colors) -> HighlightStyle {
    HighlightStyle {
        color: Some(colors.search_match.into()),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..HighlightStyle::default()
    }
}

/// The styled runs of `text` for the chars at `marks`.
pub(super) fn match_highlights(
    colors: &Colors,
    text: &str,
    marks: &[usize],
) -> Vec<(Range<usize>, HighlightStyle)> {
    let style = match_style(colors);
    byte_runs(text, marks)
        .into_iter()
        .map(|run| (run, style))
        .collect()
}

/// `text` with the letters at `marks` (chars, as the viewer's `highlights_in` gives them) in the theme's
/// match colour and heavier; with no marks it is the plain text.
pub fn matched_text(colors: &Colors, text: impl Into<SharedString>, marks: &[usize]) -> StyledText {
    let text: SharedString = text.into();
    let highlights = match_highlights(colors, &text, marks);
    StyledText::new(text).with_highlights(highlights)
}
