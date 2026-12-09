use crate::app::components::palette::WithTextSize;
use gpui::{Div, IntoElement, ParentElement, Styled, div, px};

use crate::platform::Os;
use crate::viewer::{Chord, Key, KeyCap};

use super::icon::{Icon, sized_icon};
use super::palette::Colors;

/// What a key cap shows: the key's name, or a drawn arrow for the keys that have no word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyLabel {
    Text(&'static str),
    Icon(Icon),
}

impl KeyLabel {
    pub fn of(cap: KeyCap) -> Self {
        match cap {
            KeyCap::Modifier(modifier) => Self::Text(modifier.face(Os::RUNNING)),
            KeyCap::Key(Key::Left) => Self::Icon(Icon::ArrowLeft),
            KeyCap::Key(Key::Right) => Self::Icon(Icon::ArrowRight),
            KeyCap::Key(Key::Up) => Self::Icon(Icon::ArrowUp),
            KeyCap::Key(Key::Down) => Self::Icon(Icon::ArrowDown),
            KeyCap::Key(Key::Enter) => Self::Icon(Icon::Enter),
            KeyCap::Key(key) => Self::Text(key.face()),
        }
    }
}

/// What a cap stands on: the page or a raised control, or a primary button's accent fill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapGround {
    Page,
    Accent,
}

pub fn key_cap(colors: &Colors, key: KeyLabel) -> impl IntoElement {
    key_cap_on(colors, key, CapGround::Page)
}

pub fn key_cap_on(colors: &Colors, key: KeyLabel, ground: CapGround) -> impl IntoElement {
    let (cap, face) = cap_shell(colors, ground);
    cap.child(label_of(key, face))
}

fn label_of(key: KeyLabel, face: gpui::Rgba) -> gpui::AnyElement {
    match key {
        KeyLabel::Text(name) => div().child(name).into_any_element(),
        KeyLabel::Icon(icon) => sized_icon(icon, face, px(11.)).into_any_element(),
    }
}

/// An empty cap on its ground, with the colour its faces take.
fn cap_shell(colors: &Colors, ground: CapGround) -> (Div, gpui::Rgba) {
    let cap = div()
        .min_w(px(18.))
        .h(colors.sizes.control.key)
        .px(colors.sizes.space.s1)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(colors.capsule_or(colors.radii.inner, colors.sizes.control.key))
        .border_1()
        .with_text_size(colors.sizes.text.caption);
    let (cap, face) = match ground {
        CapGround::Page => (
            cap.border_color(colors.control_outline(colors.border))
                .bg(colors.key_cap_fill())
                .shadow(colors.control_lift(colors.card_shadow()))
                .text_color(colors.text),
            colors.text,
        ),
        CapGround::Accent => (
            cap.border_color(colors.control_outline(colors.on_accent_fill.opacity(0.35)))
                .bg(colors.on_accent_fill.opacity(0.16))
                .text_color(colors.on_accent_fill),
            colors.on_accent_fill,
        ),
    };
    (cap, face)
}

/// One chord as one cap, its modifiers and key joined as the OS writes them (`⌘P`, `Ctrl+P`), so it
/// reads as keys held together, not pressed one after another.
pub fn chord_caps(colors: &Colors, chord: Chord, ground: CapGround) -> Div {
    let (cap, face) = cap_shell(colors, ground);
    let joiner = Os::RUNNING.key_spelling().joiner;
    let faces = chord.caps().enumerate().flat_map(|(at, key)| {
        let join = (at > 0 && !joiner.is_empty()).then(|| div().child(joiner).into_any_element());
        join.into_iter()
            .chain(std::iter::once(label_of(KeyLabel::of(key), face)))
    });
    div()
        .flex()
        .flex_none()
        .items_center()
        .child(cap.gap(px(1.)).children(faces))
}

/// Keys, then what they do.
pub fn key_hint(colors: &Colors, keys: &[KeyLabel], what: &'static str) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(colors.sizes.space.s1)
        .children(keys.iter().map(|key| key_cap(colors, *key)))
        .child(div().pl(colors.sizes.space.s1).child(what))
}
