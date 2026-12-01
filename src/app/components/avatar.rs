//! A person's picture as the app draws it: a circle, with their first letter while it downloads.

use crate::app::components::palette::WithTextSize;

use gpui::{AnyElement, App, IntoElement, ParentElement, Styled, div, img, px};

use crate::app::avatar_pictures::AvatarPictures;

use super::palette::Colors;

/// A person's picture as a circle, or their first letter in one while it downloads or when it cannot.
pub fn avatar_circle(
    colors: &Colors,
    login: &str,
    avatar_url: Option<&str>,
    size: f32,
    cx: &mut App,
) -> AnyElement {
    let circle = div()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .overflow_hidden();
    let picture = avatar_url.and_then(|url| AvatarPictures::picture(url, cx));
    match picture {
        Some(picture) => circle
            .child(img(picture).size_full().rounded_full())
            .into_any_element(),
        None => circle
            .flex()
            .items_center()
            .justify_center()
            .bg(colors.subtle_border)
            .with_text_size(colors.sizes.text.caption)
            .text_color(colors.muted_text)
            .child(
                login
                    .chars()
                    .next()
                    .map_or_default(|first| first.to_uppercase().collect::<String>()),
            )
            .into_any_element(),
    }
}
