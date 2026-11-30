use crate::app::components::palette::WithTextSize;
use gpui::{Div, ParentElement, SharedString, Styled, div, px};

use super::palette::{CODE_FONT, Colors};

/// What outdated lines were when they were written about, since the code under them shows what they are now.
pub fn before_block(colors: &Colors, label: &'static str, before: &[String]) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(colors.sizes.space.s1)
        .child(
            div()
                .with_text_size(colors.sizes.text.caption)
                .text_color(colors.muted_text)
                .child(label),
        )
        .child(
            div()
                .py(colors.sizes.space.s1)
                .px(colors.sizes.space.s2)
                .rounded(px(colors.radii.control))
                .bg(colors.removed_line)
                .font_family(*CODE_FONT)
                .with_text_size(colors.sizes.text.body)
                .overflow_hidden()
                .children(before.iter().map(|line| {
                    div()
                        .whitespace_nowrap()
                        .child(SharedString::from(line.clone()))
                })),
        )
}
