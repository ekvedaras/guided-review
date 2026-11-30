use crate::app::components::palette::WithTextSize;
use std::time::Instant;

use gpui::prelude::FluentBuilder;
use gpui::{
    Context, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::app::keymap::{chord_of, keymap, shared_keymap};
use crate::viewer::{Command, Keymap, Presence, ShortcutGroup, in_group};

use super::button::{ButtonKind, ButtonSize, icon_button};
use super::icon::{Icon, sized_icon};
use super::key_cap::{CapGround, KeyLabel, chord_caps, key_hint};
use super::motion::OVERLAY;
use super::overlay::{close_presence, modal_layer_for, overlay_panel, picker_footer, rise_for};
use super::palette::Colors;
use super::step_notes::list_heading;

/// Every shortcut the app has, under its heading, read from the one table the keys are bound from.
pub struct ShortcutsSheet {
    presence: Presence,
    focus: FocusHandle,
    owner_focus: FocusHandle,
}

impl ShortcutsSheet {
    pub const KEY_CONTEXT: &str = "ShortcutsSheet";

    pub fn new(owner_focus: FocusHandle, cx: &mut Context<Self>) -> Self {
        Self {
            presence: Presence::lasting(OVERLAY),
            focus: cx.focus_handle(),
            owner_focus,
        }
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_open()
    }

    pub fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.presence.is_open() {
            self.close(window, cx);
        } else {
            self.presence.open(Instant::now());
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.presence.is_open() {
            return;
        }
        close_presence(self, cx, |this| &mut this.presence);
        window.focus(&self.owner_focus, cx);
        cx.notify();
    }

    /// Esc closes it, and so does the key that opened it.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let opens_the_sheet = chord_of(&event.keystroke)
            .is_some_and(|chord| keymap(cx).chords(Command::Shortcuts).contains(&chord));
        if event.keystroke.key == "escape" || opens_the_sheet {
            cx.stop_propagation();
            self.close(window, cx);
        }
    }
}

fn shortcut_row<'a>(
    colors: &'a Colors,
    keymap: &Keymap,
    command: Command,
) -> impl IntoElement + 'a {
    let chords = keymap.chords(command).to_vec();
    let last = chords.len().saturating_sub(1);
    div()
        .min_h(colors.sizes.control.row)
        .flex()
        .items_center()
        .gap(colors.sizes.space.s3)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(colors.text)
                .child(command.label()),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(colors.sizes.space.s1p5)
                .children(chords.into_iter().enumerate().map(move |(index, chord)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(colors.sizes.space.s1p5)
                        .child(chord_caps(colors, chord, CapGround::Page))
                        .when(index < last, |chord| {
                            chord.child(
                                div()
                                    .with_text_size(colors.sizes.text.caption)
                                    .text_color(colors.muted_text)
                                    .child("or"),
                            )
                        })
                })),
        )
}

fn group_block<'a>(
    colors: &'a Colors,
    keymap: &'a Keymap,
    group: ShortcutGroup,
) -> impl IntoElement + 'a {
    div()
        .flex()
        .flex_col()
        .gap(colors.sizes.space.s1)
        .with_text_size(colors.sizes.text.body)
        .child(
            list_heading(colors, group.title())
                .pb(colors.sizes.space.s1)
                .text_color(colors.muted_text),
        )
        .children(in_group(group).map(|command| shortcut_row(colors, keymap, command)))
}

impl Render for ShortcutsSheet {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.presence.shown().is_none() {
            return div().into_any_element();
        }
        let colors = Colors::active(cx);
        let keymap = shared_keymap(cx);
        let column = |groups: &[ShortcutGroup]| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(colors.sizes.space.s5)
                .children(
                    groups
                        .iter()
                        .map(|group| group_block(&colors, &keymap, *group)),
                )
        };
        let header = div()
            .px(colors.sizes.space.s5)
            .pt(colors.sizes.space.s4)
            .pb(colors.sizes.space.s3)
            .flex()
            .items_center()
            .gap(colors.sizes.space.s3)
            .border_b_1()
            .border_color(colors.subtle_border)
            .child(sized_icon(Icon::Keyboard, colors.accent, px(18.)))
            .child(
                div()
                    .flex_1()
                    .with_text_size(colors.sizes.text.heading)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Keyboard shortcuts"),
            )
            .child(
                icon_button(
                    &colors,
                    "shortcuts-close",
                    ButtonKind::Ghost,
                    ButtonSize::Small,
                    Icon::Close,
                    "Close",
                )
                .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            );
        modal_layer_for(&colors, "shortcuts-scrim", &self.presence)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close(window, cx)),
            )
            .child(rise_for(
                overlay_panel(&colors)
                    .id("shortcuts-sheet")
                    .key_context(Self::KEY_CONTEXT)
                    .track_focus(&self.focus)
                    .on_key_down(cx.listener(Self::on_key_down))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .mt(px(80.))
                    .w(px(760.))
                    .child(header)
                    .child(
                        div()
                            .px(colors.sizes.space.s5)
                            .py(colors.sizes.space.s4)
                            .flex()
                            .gap(colors.sizes.space.s8)
                            .child(column(&[ShortcutGroup::Navigate, ShortcutGroup::Read]))
                            .child(column(&[
                                ShortcutGroup::Comment,
                                ShortcutGroup::View,
                                ShortcutGroup::App,
                            ])),
                    )
                    .child(
                        picker_footer(&colors)
                            .child(key_hint(&colors, &[KeyLabel::Text("esc")], "close"))
                            .child(div().flex_1())
                            .child(SharedString::from(
                                "In a palette: arrows move, return opens",
                            )),
                    ),
                "shortcuts-sheet-rise",
                &self.presence,
            ))
            .into_any_element()
    }
}
