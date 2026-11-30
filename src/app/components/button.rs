use crate::app::components::palette::WithTextSize;
use gpui::prelude::FluentBuilder;
use gpui::{
    App, Div, ElementId, FontWeight, InteractiveElement, ParentElement, Pixels, Rgba, Role,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Svg, Toggled, div, px,
};

use super::icon::{Icon, sized_icon};
use super::key_cap::{CapGround, chord_caps};
use super::palette::{Colors, inside_edge};
use super::tooltip::tooltip;
use crate::app::keymap::keymap;
use crate::viewer::{ActionForm, Chord, Command};

/// How loud a button is. A screen has one `Primary`: the step the reader takes next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    /// A raised key: the ordinary action of a form or a card.
    Secondary,
    /// The accent action beside content that is not the screen's way on, such as Ask.
    Tinted,
    /// For actions next to content, which should not pull the eye: open on the host, fold, cancel.
    Ghost,
    /// A toggle whose option is on.
    Pressed,
    /// Something the reader finished, like a step marked as read; a click undoes it.
    Done,
    /// Takes something away: remove a clone, discard a draft.
    Danger,
    /// A control of the window's title bar: quiet as `Ghost` where controls are outlined, on the raised
    /// fill of a macOS toolbar's items where they are filled.
    Toolbar,
    /// One part of a `joined` group, which draws the edge and the ground for all its parts.
    Joined,
    /// A part of a `joined` group whose option is on.
    JoinedOn,
}

impl ButtonKind {
    fn is_joined(self) -> bool {
        matches!(self, Self::Joined | Self::JoinedOn)
    }

    /// An icon's colour at rest, and under the mouse: it follows the label.
    fn icon_colors(self, colors: &Colors) -> (Rgba, Rgba) {
        match self {
            Self::Primary => (colors.on_accent_fill, colors.on_accent_fill),
            Self::Secondary | Self::Joined => (colors.muted_text, colors.accent),
            Self::Tinted | Self::Pressed | Self::JoinedOn => (colors.accent, colors.accent),
            Self::Ghost | Self::Toolbar => (colors.muted_text, colors.text),
            Self::Done => (colors.success, colors.success),
            Self::Danger => (colors.danger, colors.danger),
        }
    }
}

pub use super::palette::ButtonSize;

impl ButtonSize {
    fn padding(self) -> Pixels {
        match self {
            Self::Large => px(20.),
            Self::Regular => px(14.),
            Self::Small => px(10.),
            Self::Toolbar => px(8.),
        }
    }

    fn gap(self) -> Pixels {
        match self {
            Self::Large => px(8.),
            Self::Regular | Self::Small | Self::Toolbar => px(6.),
        }
    }

    pub fn icon_size(self) -> Pixels {
        match self {
            Self::Large => px(16.),
            Self::Regular | Self::Toolbar => px(14.),
            Self::Small => px(13.),
        }
    }
}

/// Buttons name their group, so a drawn icon inside can follow the button's hover.
const BUTTON_GROUP: &str = "button";

/// The look every button of the app shares, with its hover and pressed states; the caller adds the
/// label and the click.
pub fn button(
    colors: &Colors,
    id: impl Into<ElementId>,
    kind: ButtonKind,
    size: ButtonSize,
) -> Stateful<Div> {
    let height = if kind.is_joined() {
        colors.button_height(size) - px(2.)
    } else {
        colors.button_height(size)
    };
    let base = div()
        .id(id)
        .role(Role::Button)
        .group(BUTTON_GROUP)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(size.gap())
        .h(height)
        .px(size.padding())
        .whitespace_nowrap()
        .cursor_pointer()
        .font_weight(FontWeight::MEDIUM)
        .map(|button| match size {
            ButtonSize::Large | ButtonSize::Regular | ButtonSize::Toolbar => {
                button.with_text_size(colors.sizes.text.body)
            }
            ButtonSize::Small => button.with_text_size(colors.sizes.text.caption),
        })
        .when(!kind.is_joined(), |button| {
            button.rounded(colors.control_corner(height)).border_1()
        });
    match kind {
        ButtonKind::Primary => base
            .bg(colors.primary_fill())
            .border_color(colors.accent_fill.end)
            .shadow(colors.control_lift(colors.primary_shadow()))
            .text_color(colors.on_accent_fill)
            .hover(|button| {
                button
                    .bg(colors.primary_fill_hover())
                    .border_color(colors.accent_fill_hover.end)
            })
            .active(|button| {
                button
                    .bg(colors.accent_fill_pressed)
                    .border_color(colors.accent_fill_pressed)
                    .shadow_none()
            }),
        ButtonKind::Secondary => base
            .bg(colors.raised_fill())
            .border_color(colors.control_outline(colors.border))
            .shadow(colors.control_lift(colors.control_shadow()))
            .text_color(colors.text)
            .hover(|button| {
                button
                    .bg(colors.raised_hover_fill())
                    .border_color(colors.control_outline(colors.accent_border))
                    .text_color(colors.accent)
            })
            .active(|button| {
                button
                    .bg(colors.pressed)
                    .border_color(colors.control_outline(colors.border))
                    .shadow_none()
            }),
        ButtonKind::Tinted => base
            .bg(colors.tinted_fill())
            .border_color(colors.control_outline(colors.current_border))
            .shadow(colors.control_lift(colors.control_shadow()))
            .text_color(colors.accent)
            .hover(|button| {
                button
                    .bg(colors.current)
                    .border_color(colors.control_outline(colors.accent_border))
            })
            .active(|button| button.bg(colors.pressed).shadow_none()),
        ButtonKind::Ghost => base
            .border_color(gpui::transparent_black())
            .text_color(colors.muted_text)
            .hover(|button| button.bg(colors.hover).text_color(colors.text))
            .active(|button| button.bg(colors.pressed).text_color(colors.text)),
        ButtonKind::Toolbar => base
            .bg(colors.toolbar_fill())
            .border_color(gpui::transparent_black())
            .text_color(colors.muted_text)
            .hover(|button| {
                button
                    .bg(colors.toolbar_hover_fill())
                    .text_color(colors.text)
            })
            .active(|button| button.bg(colors.pressed).text_color(colors.text)),
        ButtonKind::Pressed => base
            .bg(colors.current)
            .border_color(colors.control_outline(colors.current_border))
            .text_color(colors.accent)
            .hover(|button| button.border_color(colors.control_outline(colors.accent_border)))
            .active(|button| button.bg(colors.pressed)),
        ButtonKind::Done => base
            .bg(colors.success_fill.top_down())
            .border_color(colors.control_outline(colors.success_border))
            .shadow(colors.control_lift(colors.control_shadow()))
            .text_color(colors.success)
            .hover(|button| button.border_color(colors.control_outline(colors.success)))
            .active(|button| button.bg(colors.success_background).shadow_none()),
        ButtonKind::Danger => base
            .border_color(gpui::transparent_black())
            .text_color(colors.danger)
            .hover(|button| {
                button
                    .bg(colors.danger_background)
                    .border_color(colors.control_outline(colors.danger_border))
            })
            .active(|button| {
                button
                    .bg(colors.danger_background)
                    .border_color(colors.control_outline(colors.danger))
            }),
        ButtonKind::Joined => base
            .text_color(colors.text)
            .hover(|button| button.bg(colors.hover).text_color(colors.accent))
            .active(|button| button.bg(colors.pressed)),
        ButtonKind::JoinedOn => base
            .bg(colors.current)
            .text_color(colors.accent)
            .active(|button| button.bg(colors.pressed)),
    }
}

/// A drawn icon in a button, in the colour of its label, following the button's hover.
pub fn button_icon(colors: &Colors, kind: ButtonKind, size: ButtonSize, icon: Icon) -> Svg {
    let (at_rest, under_mouse) = kind.icon_colors(colors);
    sized_icon(icon, at_rest, size.icon_size())
        .group_hover(BUTTON_GROUP, move |icon| icon.text_color(under_mouse))
}

/// A button that leads with an icon of what it does.
pub fn icon_label_button(
    colors: &Colors,
    id: impl Into<ElementId>,
    kind: ButtonKind,
    size: ButtonSize,
    icon: Icon,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    let label = label.into();
    button(colors, id, kind, size)
        .aria_label(label.clone())
        .child(button_icon(colors, kind, size, icon))
        .child(label)
}

/// A square button that is only an icon; the tooltip names what it does.
pub fn icon_button(
    colors: &Colors,
    id: impl Into<ElementId>,
    kind: ButtonKind,
    size: ButtonSize,
    icon: Icon,
    name: &'static str,
) -> Stateful<Div> {
    button(colors, id, kind, size)
        .aria_label(name)
        .w(colors.button_height(size))
        .px_0()
        .child(button_icon(colors, kind, size, icon))
        .tooltip(tooltip(move |_| name.into()))
}

/// Small buttons that belong together drawn as one raised control, split by hairlines: the toggles of
/// a toolbar, or one action with a variant ("Comment and ask agent" and "now"). Each part is a `Joined` or
/// `JoinedOn` button.
pub fn joined(colors: &Colors, parts: Vec<Stateful<Div>>) -> Div {
    let last = parts.len().saturating_sub(1);
    let corner = colors.control_corner(colors.button_height(ButtonSize::Small));
    let inner = px(inside_edge(f32::from(corner)));
    div()
        .flex()
        .flex_none()
        .items_center()
        .rounded(corner)
        .border_1()
        .border_color(colors.control_outline(colors.border))
        .bg(colors.raised_fill())
        .shadow(colors.control_lift(colors.control_shadow()))
        .children(parts.into_iter().enumerate().map(move |(index, part)| {
            part.when(index == 0, |part| part.rounded_l(inner))
                .when(index == last, |part| part.rounded_r(inner))
                .when(index > 0, |part| {
                    part.border_l_1()
                        .border_color(colors.control_outline(colors.border))
                })
        }))
}

/// A macOS 26 switch: an accent capsule with a white capsule knob at the end when on, a grey capsule when
/// off. The caller adds the click.
pub fn switch(
    colors: &Colors,
    id: impl Into<ElementId>,
    is_on: bool,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Switch)
        .aria_label(label)
        .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
        .flex_none()
        .w(px(SWITCH_WIDTH))
        .h(px(SWITCH_HEIGHT))
        .p(px(SWITCH_PADDING))
        .rounded_full()
        .flex()
        .cursor_pointer()
        .when(is_on, |track| track.justify_end().bg(colors.primary_fill()))
        .when(!is_on, |track| track.bg(colors.key_cap_fill()))
        .child(
            div()
                .h_full()
                .w(px(SWITCH_KNOB_WIDTH))
                .rounded_full()
                .bg(colors.on_accent_fill)
                .shadow(colors.card_shadow()),
        )
}

/// The size of macOS 26's regular switch, whose knob is a capsule wider than it is tall.
const SWITCH_WIDTH: f32 = 38.;
const SWITCH_HEIGHT: f32 = 22.;
const SWITCH_PADDING: f32 = 2.;
const SWITCH_KNOB_WIDTH: f32 = 26.;

/// An action of the window's title bar: the icon, the name and the key, or only the icon in a circle with the
/// name and the key in its tooltip, as `form` says. `tip` says more than the name where the action has more
/// to say; the labelled form always shows the name.
pub fn toolbar_action(
    id: impl Into<ElementId>,
    icon: Icon,
    name: impl Into<SharedString>,
    tip: Option<SharedString>,
    command: Command,
    form: ActionForm,
    cx: &App,
) -> Stateful<Div> {
    let colors = &Colors::active(cx);
    let (kind, size) = (ButtonKind::Toolbar, colors.sizes.toolbar);
    let name = name.into();
    match form {
        ActionForm::Labelled => icon_label_button(colors, id, kind, size, icon, name)
            .child(button_keys(colors, kind, command, cx))
            .when_some(tip, |button, tip| {
                button.tooltip(tooltip(move |_| tip.clone()))
            }),
        ActionForm::IconOnly => {
            let key = keymap(cx).first_chord(command).map(Chord::spelled);
            let tip = tip.unwrap_or_else(|| name.clone());
            button(colors, id, kind, size)
                .aria_label(name)
                .w(colors.button_height(size))
                .px_0()
                .child(button_icon(colors, kind, size, icon))
                .tooltip(tooltip(move |_| match &key {
                    Some(key) => format!("{tip}  {key}").into(),
                    None => tip.clone(),
                }))
        }
    }
}

/// A button that stays pressed while its option is on.
pub fn toggle_button(
    colors: &Colors,
    id: impl Into<ElementId>,
    is_on: bool,
    size: ButtonSize,
) -> Stateful<Div> {
    let kind = if is_on {
        ButtonKind::Pressed
    } else {
        ButtonKind::Secondary
    };
    button(colors, id, kind, size).aria_toggled(if is_on { Toggled::True } else { Toggled::False })
}

/// The keys that do what the button does, at its trailing end, on the button's own ground.
pub fn button_keys(colors: &Colors, kind: ButtonKind, command: Command, cx: &App) -> Div {
    chord_keys(colors, kind, keymap(cx).first_chord(command))
}

/// The same for a key already looked up; no key draws nothing.
pub fn chord_keys(colors: &Colors, kind: ButtonKind, chord: Option<Chord>) -> Div {
    let caps = chord.map(|chord| chord_caps(colors, chord, cap_ground(kind)));
    div().flex_none().ml(colors.sizes.space.s1).children(caps)
}

/// A cap inside a button stands on that button's ground.
fn cap_ground(kind: ButtonKind) -> CapGround {
    match kind {
        ButtonKind::Primary => CapGround::Accent,
        _ => CapGround::Page,
    }
}
