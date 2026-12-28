//! How a file's name and folder give way in a room too narrow for them: the name in the middle, so its
//! start and its extension stay, and the folder before the name, from its start.

use gpui::{Div, IntoElement, ParentElement, Styled, div};

pub fn name_text(name: impl IntoElement) -> Div {
    div()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis_middle()
        .child(name)
}

/// `style_folder` and `style_name` add the look; the name shrinks only once the folder has no room left.
pub fn path_text(
    folder: impl IntoElement,
    name: impl IntoElement,
    style_folder: impl FnOnce(Div) -> Div,
    style_name: impl FnOnce(Div) -> Div,
) -> Div {
    div()
        .flex()
        .min_w_0()
        .overflow_hidden()
        .child(style_folder(
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis_start()
                .child(folder),
        ))
        .child(style_name(name_text(name).flex_none().max_w_full()))
}
