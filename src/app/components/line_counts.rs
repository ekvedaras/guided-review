use gpui::{Div, IntoElement, ParentElement, Rgba, Styled, div};

use super::palette::{Colors, TextSize, WithTextSize};
use crate::viewer::signed_count;

/// Counts up to this many digits fit their column; a larger one widens only its own row.
const DIGITS: f32 = 5.;
/// The width of a character of the code font, in ems.
const CODE_ADVANCE: f32 = 0.62;

/// How strongly a count of nothing shows: it is no news, so it is dimmer than any text beside it.
const NOTHING_OPACITY: f32 = 0.45;

fn count_color(colors: &Colors, count: usize, tone: Rgba) -> Rgba {
    if count == 0 {
        Rgba {
            a: colors.muted_text.a * NOTHING_OPACITY,
            ..colors.muted_text
        }
    } else {
        tone
    }
}

/// Added lines in green, removed in red, one after the other.
pub fn line_counts(colors: &Colors, added: usize, removed: usize, size: TextSize) -> Div {
    div()
        .flex_none()
        .flex()
        .gap(colors.sizes.space.s2)
        .with_text_size(size)
        .font_family(colors.fonts.code)
        .child(
            div()
                .text_color(count_color(colors, added, colors.success))
                .child(signed_count('+', added)),
        )
        .child(
            div()
                .text_color(count_color(colors, removed, colors.danger))
                .child(signed_count('\u{2212}', removed)),
        )
}

/// The counts of a list row: each in a column of its own width, right-aligned, so the signs and the
/// digits of every row of the list stand under each other.
pub fn line_counts_in_columns(
    colors: &Colors,
    added: usize,
    removed: usize,
    size: TextSize,
) -> impl IntoElement {
    let column = |color, text: String| {
        div()
            .flex_none()
            .w(gpui::DefiniteLength::from(
                size.times((DIGITS + 1.) * CODE_ADVANCE),
            ))
            .flex()
            .justify_end()
            .text_color(color)
            .child(text)
    };
    div()
        .flex_none()
        .flex()
        .gap(colors.sizes.space.s2)
        .with_text_size(size)
        .font_family(colors.fonts.code)
        .child(column(
            count_color(colors, added, colors.success),
            signed_count('+', added),
        ))
        .child(column(
            count_color(colors, removed, colors.danger),
            signed_count('\u{2212}', removed),
        ))
}
