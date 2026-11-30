use crate::app::components::palette::WithTextSize;
use crate::build::Build;
use crate::update::running_build;
use gpui::{AnimationElement, Div, ElementId, ParentElement, Styled, div, phi, px};

use super::motion::{BANNER_DROP, Edge, STATE, slide_in};
use super::palette::{Colors, Tone};

/// A small mark of a state beside a name: "Resolved", "draft", "changed since your read".
pub fn chip(colors: &Colors, tone: Tone) -> Div {
    let tone = colors.tone(tone);
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(colors.sizes.space.s1)
        .px(colors.sizes.space.s1p5)
        .rounded(colors.capsule_or(colors.radii.inner, colors.sizes.control.compact))
        .border_1()
        .border_color(colors.control_outline(tone.border))
        .bg(tone.background)
        .text_color(tone.text)
        .with_text_size(colors.sizes.text.caption)
        .line_height(phi())
}

/// Marks a window not of the release install, `DEV` or `TEST`, so it is not taken for the app that updates.
pub fn build_chip(colors: &Colors) -> Option<Div> {
    #[cfg(feature = "snapshots")]
    if crate::app::snapshots::hides_build_badge() {
        return None;
    }
    let build = running_build();
    build.badge().map(|badge| {
        let tone = match build {
            Build::Test => Tone::Neutral,
            Build::Local | Build::Release => Tone::Warning,
        };
        chip(colors, tone)
            .font_weight(gpui::FontWeight::BOLD)
            .child(badge)
    })
}

/// A note across the page column under the title bar, in its state's ground with an edge below.
pub fn notice_band(colors: &Colors, tone: Tone) -> Div {
    let tone = colors.tone(tone);
    div()
        .flex_none()
        .px(colors.sizes.space.s6)
        .py(colors.sizes.space.s1p5)
        .flex()
        .items_center()
        .gap(colors.sizes.space.s3)
        .bg(tone.background)
        .border_b_1()
        .border_color(tone.border)
        .with_text_size(colors.sizes.text.body)
        .text_color(tone.text)
}

/// A band arrives by dropping in from the title bar.
pub fn dropping_in(band: Div, id: impl Into<ElementId>) -> AnimationElement<Div> {
    slide_in(band, id, STATE, Edge::Top, BANNER_DROP)
}

/// A note inside the page, in its state's ground with an edge all round.
pub fn callout(colors: &Colors, tone: Tone) -> Div {
    let tone = colors.tone(tone);
    div()
        .px(colors.sizes.space.s4)
        .py(colors.sizes.space.s3)
        .rounded(px(colors.radii.card))
        .border_1()
        .border_color(colors.card_outline(tone.border))
        .bg(tone.background)
}
