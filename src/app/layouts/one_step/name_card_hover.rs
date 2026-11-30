//! The Definition card over a name in a diff line: the pointer's rest opens it, the pointer on the
//! name or the card keeps it, Escape, a press on the code or the page moving close it. When it
//! opens is the viewer's `NameHover`; this draws it and runs its timers.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, Bounds, Context, HoverListenerMode, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, Pixels, Point, ScrollHandle, StatefulInteractiveElement, Styled,
    Window, canvas, div, size,
};

use crate::app::code_links::{open_code, open_disk_file};
use crate::app::components::diff_view::NamePointer;
use crate::app::components::name_card::{
    CardActions, NAME_CARD_TALLEST, OnCardRow, OnCodePress, OnNameTarget, OnServerAnswer, name_card,
};
use crate::app::components::overlay::{RoomByWord, WINDOW_MARGIN, popover_by};
use crate::app::components::palette::Colors;
use crate::app::components::scrollbar::{ScrollbarDrag, Sideways, scrollbar};
use crate::viewer::{HoverTicket, NameTarget, Screen};

use super::OneStepLayout;

/// How long the pointer rests on a name before its card opens, as a tooltip waits.
const REST: Duration = Duration::from_millis(500);
/// Between the pointer leaving the name and the card closing, long enough to cross to the card.
const GRACE: Duration = Duration::from_millis(150);

/// The drags of the code pane's two scrollbars.
#[derive(Default)]
pub(super) struct CodePaneDrags {
    down: ScrollbarDrag,
    sideways: ScrollbarDrag,
}

impl CodePaneDrags {
    pub(super) fn is_dragging(&self) -> bool {
        self.down.is_dragging() || self.sideways.is_dragging()
    }

    pub(super) fn drag_to(&self, pane: &ScrollHandle, pointer: Point<Pixels>) {
        self.down.drag_to(pane, pointer);
        self.sideways.drag_to(&Sideways(pane), pointer);
    }

    /// Whether a drag was under way.
    pub(super) fn release(&mut self, pane: &ScrollHandle) -> bool {
        let down = self.down.release(pane);
        let sideways = self.sideways.release(&Sideways(pane));
        down || sideways
    }
}

/// Where the open card is, and what the page looked like then: a card does not follow a page that
/// moved under it.
pub(super) struct NameCardPlace {
    /// The name's bounds in the window.
    word: Bounds<Pixels>,
    screen: Screen,
    scrolled_to: (usize, Pixels),
}

impl OneStepLayout {
    pub(super) fn on_name_pointer(&mut self, pointer: NamePointer, cx: &mut Context<Self>) {
        match pointer {
            NamePointer::On { under, word } => {
                let shown_before = self.name_hover.shown().cloned();
                if let Some(ticket) = self.name_hover.pointer_on(under) {
                    self.name_card_waits_at = word;
                    self.wait(REST, ticket, Self::name_rested, cx);
                }
                if shown_before.as_ref() != self.name_hover.shown() {
                    cx.notify();
                }
            }
            NamePointer::Off => {
                if let Some(ticket) = self.name_hover.pointer_off() {
                    self.wait(GRACE, ticket, Self::name_grace_over, cx);
                }
            }
        }
    }

    /// Opens the card at once by `word`, for a snapshot scene.
    #[cfg(feature = "snapshots")]
    pub(super) fn show_staged_name_card(
        &mut self,
        under: crate::viewer::NameUnderPointer,
        word: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if let Some(ticket) = self.name_hover.pointer_on(under) {
            self.name_hover.rested(ticket);
        }
        self.name_card_place = Some(NameCardPlace {
            word,
            screen: self.session.read(cx).review().screen().clone(),
            scrolled_to: self.scrolled_to(),
        });
    }

    pub(super) fn dismiss_name_card(&mut self, cx: &mut Context<Self>) {
        if self.name_hover.shown().is_some() {
            cx.notify();
        }
        self.name_hover.dismiss();
        self.name_card_code_drags
            .release(&self.name_card_code_scroll);
        self.name_card_place = None;
        self.follow_card_row(None);
    }

    /// The code pane follows `row`, from its top left.
    pub(super) fn follow_card_row(&mut self, row: Option<crate::viewer::CardRow>) {
        self.name_card_row = row;
        self.name_card_code_scroll.set_offset(Point::default());
    }

    /// The pointer let go of one of the code pane's scrollbars or of its code.
    pub(super) fn name_card_let_go(&mut self, cx: &mut Context<Self>) {
        if let Some(ticket) = self.name_hover.card_let_go() {
            self.wait(GRACE, ticket, Self::name_grace_over, cx);
        }
    }

    /// The code pane's scrollbars, each only when there is something to scroll its way.
    fn code_pane_scrollbars(&self, colors: &Colors, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let pane = &self.name_card_code_scroll;
        let drags = &self.name_card_code_drags;
        let down = scrollbar(colors, "name-card-code-down", pane, &drags.down).map(|bar| {
            bar.top_0()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.name_card_code_drags
                            .down
                            .press(&this.name_card_code_scroll, event.position);
                        this.name_hover.card_grabbed();
                        cx.notify();
                    }),
                )
                .into_any_element()
        });
        let sideways = scrollbar(
            colors,
            "name-card-code-sideways",
            &Sideways(pane),
            &drags.sideways,
        )
        .map(|bar| {
            bar.left_0()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.name_card_code_drags
                            .sideways
                            .press(&Sideways(&this.name_card_code_scroll), event.position);
                        this.name_hover.card_grabbed();
                        cx.notify();
                    }),
                )
                .into_any_element()
        });
        down.into_iter()
            .chain(sideways)
            .chain([self.redraw_once_the_code_is_measured(cx)])
            .collect()
    }

    /// The scrollbars are made from the pane's last layout, so a pane that shows other code is drawn
    /// again once its own is known.
    fn redraw_once_the_code_is_measured(&self, cx: &Context<Self>) -> AnyElement {
        let measured = |pane: &ScrollHandle| (pane.bounds().size, pane.max_offset());
        let pane = self.name_card_code_scroll.clone();
        let drawn_from = measured(&pane);
        let layout = cx.weak_entity();
        canvas(
            move |_, window, _| {
                if measured(&pane) != drawn_from {
                    window.on_next_frame(move |_, cx| {
                        layout.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
        .into_any_element()
    }

    fn wait(
        &self,
        time: Duration,
        ticket: HoverTicket,
        then: fn(&mut Self, HoverTicket, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(time).await;
            this.update(cx, |this, cx| then(this, ticket, cx)).ok();
        })
        .detach();
    }

    fn name_rested(&mut self, ticket: HoverTicket, cx: &mut Context<Self>) {
        let Some(name) = self.name_hover.rested(ticket) else {
            return;
        };
        self.name_card_place = Some(NameCardPlace {
            word: self.name_card_waits_at,
            screen: self.session.read(cx).review().screen().clone(),
            scrolled_to: self.scrolled_to(),
        });
        self.session
            .update(cx, |session, cx| session.look_up_name(&name, cx));
        cx.notify();
    }

    fn name_grace_over(&mut self, ticket: HoverTicket, cx: &mut Context<Self>) {
        self.name_hover.grace_over(ticket);
        if self.name_hover.shown().is_none() {
            self.name_card_place = None;
            cx.notify();
        }
    }

    fn scrolled_to(&self) -> (usize, Pixels) {
        let top = self.screen_list.logical_scroll_top();
        (top.item_ix, top.offset_in_item)
    }

    fn open_name_target(&mut self, target: &NameTarget, cx: &mut Context<Self>) {
        match target {
            NameTarget::Tour(target) => self.jump_to(target, cx),
            NameTarget::Code(link) => open_code(link, cx),
            NameTarget::OnDisk { path, line } => open_disk_file(path, *line, cx),
        }
        self.dismiss_name_card(cx);
        cx.notify();
    }

    pub(super) fn close_name_card_by_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key == "escape" {
            self.dismiss_name_card(cx);
            cx.stop_propagation();
        }
    }

    /// The card of the name the pointer rests on, drawn over the page.
    pub(super) fn name_card_layer(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let name = self.name_hover.shown()?.clone();
        let place = self.name_card_place.as_ref()?;
        let word = place.word;
        let page_moved = place.screen != *self.session.read(cx).review().screen()
            || place.scrolled_to != self.scrolled_to();
        if page_moved {
            self.dismiss_name_card(cx);
            return None;
        }
        let card = self.session.read(cx).review().definition_card(&name)?;
        let layout = cx.weak_entity();
        let on_open: OnNameTarget = Rc::new(move |target, _, cx| {
            let target = target.clone();
            layout
                .update(cx, |this, cx| this.open_name_target(&target, cx))
                .ok();
        });
        let on_row: OnCardRow = Rc::new({
            let layout = cx.weak_entity();
            move |row, _, cx| {
                layout
                    .update(cx, |this, cx| {
                        if this.name_card_row != Some(row) && !this.name_hover.card_is_held() {
                            this.follow_card_row(Some(row));
                            cx.notify();
                        }
                    })
                    .ok();
            }
        });
        let answered = name;
        let on_answer: OnServerAnswer = Rc::new({
            let layout = cx.weak_entity();
            move |answer, _, cx| {
                let answered = answered.clone();
                layout
                    .update(cx, |this, cx| {
                        this.session.update(cx, |session, cx| {
                            session.answer_language_servers(&answered, answer, cx);
                        });
                        cx.notify();
                    })
                    .ok();
            }
        });
        let on_code_press: OnCodePress = Rc::new({
            let layout = cx.weak_entity();
            move |_, cx| {
                layout
                    .update(cx, |this, _| this.name_hover.card_grabbed())
                    .ok();
            }
        });
        let colors = Colors::active(cx);
        let code_scrollbars = self.code_pane_scrollbars(&colors, cx);
        let actions = CardActions {
            on_open: &on_open,
            on_answer: &on_answer,
            on_row: &on_row,
            followed: self.name_card_row,
            code_scroll: &self.name_card_code_scroll,
            code_scrollbars,
            on_code_press: &on_code_press,
        };
        let viewport = window.viewport_size();
        let beside = RoomByWord::of(word, viewport.height, NAME_CARD_TALLEST);
        let room = size(viewport.width - 2. * WINDOW_MARGIN, beside.height());
        Some(
            popover_by(
                word,
                beside,
                div()
                    .id("name-card")
                    .py(colors.sizes.space.s1)
                    // Or the press of the copy key would close the card under the pointer.
                    .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
                    .on_hover(cx.listener(|this, is_hovered: &bool, _, cx| {
                        if *is_hovered {
                            this.name_hover.card_entered();
                        } else if let Some(ticket) = this.name_hover.card_left() {
                            this.wait(GRACE, ticket, Self::name_grace_over, cx);
                        }
                    }))
                    .child(name_card(&colors, &card, actions, room, cx)),
            )
            .into_any_element(),
        )
    }
}
