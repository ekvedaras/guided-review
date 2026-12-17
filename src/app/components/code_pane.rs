//! A code pane: a file's lines coloured like the diff, beside a list, scrolling down and sideways
//! with the app's scrollbar each way and its drag. The Definition card's pane and the Files list's.

use crate::app::components::palette::WithTextSize;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Context, Div, FontWeight, HighlightStyle, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, ParentElement, Pixels, Point, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, StyledText, Window, canvas, div, px,
};

use crate::app::prose_selection::ProseSelections;
use crate::viewer::{CodePane, CodeRun, PaneLine};

use super::diff_view::with_selection;
use super::palette::Colors;
use super::scrollbar::{ScrollbarDrag, Sideways, TRACK_WIDTH, scrollbar};
use super::selectable_text::selectable_text;

/// The Definition card's pane width, added to the card's when it has code to show.
pub const CODE_PANE_WIDTH: f32 = 520.;
pub const CODE_LINE_HEIGHT: f32 = 19.;
pub const CODE_TOP: f32 = 8.;
/// Wide enough for five digits of a line number in the code font at `text_xs`.
pub const LINE_GUTTER: f32 = 40.;

/// What a press on the code does: the Definition card stays while the press drags a selection over it.
pub type OnCodePress = Rc<dyn Fn(&mut Window, &mut App)>;

/// How a scrollbar's press reaches the pane in its owner `V`, and what else the owner does then.
pub struct PaneOwner<V> {
    pub pane_of: fn(&mut V) -> &mut CodePaneScroll,
    pub on_grab: fn(&mut V),
}

#[derive(Default)]
pub struct CodePaneScroll {
    handle: ScrollHandle,
    down: ScrollbarDrag,
    sideways: ScrollbarDrag,
}

impl CodePaneScroll {
    pub const fn handle(&self) -> &ScrollHandle {
        &self.handle
    }

    /// For other code: from its first line, at its left edge.
    pub fn to_top_left(&self) {
        self.handle.set_offset(Point::default());
    }

    pub const fn is_dragging(&self) -> bool {
        self.down.is_dragging() || self.sideways.is_dragging()
    }

    /// `pointer` is in window pixels.
    pub fn drag_to(&self, pointer: Point<Pixels>) {
        self.down.drag_to(&self.handle, pointer);
        self.sideways.drag_to(&Sideways(&self.handle), pointer);
    }

    /// Whether a drag was under way.
    pub fn release(&mut self) -> bool {
        let down = self.down.release(&self.handle);
        let sideways = self.sideways.release(&Sideways(&self.handle));
        down || sideways
    }

    /// The code beside a list: lines coloured like the diff, scrolling both ways; a long line runs on
    /// past the pane instead of being cut.
    ///
    /// The scroll area is a flex row that does not stretch its child, so the lines' block is as wide
    /// as its longest line: gpui scrolls only as far as its children's bounds reach past its own
    /// (`content_size` in gpui's `div.rs`), and a block child is only as wide as the pane.
    ///
    /// It lies absolute in a box that is at least `least_height` and grows with the card: code shorter than the lists scrolls under the pointer anywhere in the pane.
    pub fn code_pane(
        &self,
        colors: &Colors,
        pane: &CodePane,
        least_height: Pixels,
        scrollbars: Vec<AnyElement>,
        on_press: &OnCodePress,
        cx: &mut App,
    ) -> Div {
        let body = SharedString::from(Arc::clone(&pane.place));
        ProseSelections::body_drawn(&body, cx);
        let on_press = Rc::clone(on_press);
        div()
            .w(px(CODE_PANE_WIDTH))
            .flex_none()
            .flex()
            .flex_col()
            .bg(colors.code_ground)
            .border_l_1()
            .border_color(colors.subtle_border)
            .child(
                div()
                    .flex_none()
                    .px(colors.sizes.space.s4)
                    .py(colors.sizes.space.s2)
                    .border_b_1()
                    .border_color(colors.subtle_border)
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis_start()
                    .line_height(colors.sizes.line.body)
                    .font_family(colors.fonts.code)
                    .with_text_size(colors.sizes.text.caption)
                    .text_color(colors.muted_text)
                    .child(SharedString::from(Arc::clone(&pane.place))),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(least_height)
                    .child(
                        div()
                            .id(body.clone())
                            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                on_press(window, cx);
                            })
                            .track_scroll(&self.handle)
                            .absolute()
                            .size_full()
                            .flex()
                            .items_start()
                            .overflow_scroll()
                            .pt(px(CODE_TOP))
                            .pb(TRACK_WIDTH)
                            .font_family(colors.fonts.code)
                            .with_text_size(colors.sizes.text.caption)
                            .line_height(px(CODE_LINE_HEIGHT))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_none()
                                    .min_w_full()
                                    .children(pane.lines.iter().enumerate().map(|(index, line)| {
                                        let marked = pane.marked == Some(index);
                                        pane_line(colors, &body, line, marked, cx)
                                    }))
                                    .when(pane.cut, |lines| {
                                        lines.child(
                                            div()
                                                .flex_none()
                                                .pl(px(LINE_GUTTER + 24.))
                                                .text_color(colors.muted_text)
                                                .child("…"),
                                        )
                                    }),
                            ),
                    )
                    .children(scrollbars),
            )
    }

    /// The pane's scrollbars, each only when there is something to scroll its way. A press on one
    /// starts its drag and then calls `on_grab`; the owner of `V` follows the drag with `drag_to`
    /// and `release`.
    pub fn scrollbars<V: 'static>(
        &self,
        colors: &Colors,
        id: &str,
        owner: &PaneOwner<V>,
        cx: &mut Context<V>,
    ) -> Vec<AnyElement> {
        let PaneOwner { pane_of, on_grab } = *owner;
        let down = scrollbar(colors, format!("{id}-down"), &self.handle, &self.down).map(|bar| {
            bar.top_0()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        let pane = pane_of(this);
                        pane.down.press(&pane.handle, event.position);
                        on_grab(this);
                        cx.notify();
                    }),
                )
                .into_any_element()
        });
        let sideways = scrollbar(
            colors,
            format!("{id}-sideways"),
            &Sideways(&self.handle),
            &self.sideways,
        )
        .map(|bar| {
            bar.left_0()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        let pane = pane_of(this);
                        pane.sideways.press(&Sideways(&pane.handle), event.position);
                        on_grab(this);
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
    fn redraw_once_the_code_is_measured<V: 'static>(&self, cx: &Context<V>) -> AnyElement {
        let measured = |pane: &ScrollHandle| (pane.bounds().size, pane.max_offset());
        let pane = self.handle.clone();
        let drawn_from = measured(&pane);
        let owner = cx.weak_entity();
        canvas(
            move |_, window, _| {
                if measured(&pane) != drawn_from {
                    window.on_next_frame(move |_, cx| {
                        owner.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
        .into_any_element()
    }
}

/// The code takes all the width right of its number, so a drag past a line's end still selects on it.
fn pane_line(
    colors: &Colors,
    body: &SharedString,
    line: &PaneLine,
    marked: bool,
    cx: &mut App,
) -> Div {
    let text = SharedString::from(Arc::clone(&line.text));
    let row = ProseSelections::text_drawn(body, text.clone(), cx);
    let runs = code_highlights(colors, &line.runs);
    let highlights = match ProseSelections::range_on(body, row, text.len(), cx) {
        Some(selected) => with_selection(&runs, selected, colors.text_selection),
        None => runs,
    };
    let code = StyledText::new(text).with_highlights(highlights);
    let layout = code.layout().clone();
    div()
        .flex_none()
        .flex()
        .gap(colors.sizes.space.s3)
        .px(colors.sizes.space.s4)
        .when(marked, |row| row.bg(colors.current))
        .child(
            div()
                .flex_none()
                .w(px(LINE_GUTTER))
                .text_right()
                .text_color(colors.muted_text)
                .child(SharedString::from(Arc::clone(&line.number))),
        )
        .child(
            div()
                .flex_grow(1.)
                .flex_shrink_0()
                .whitespace_nowrap()
                .child(selectable_text(
                    code.into_any_element(),
                    Some((body.clone(), row)),
                    layout,
                )),
        )
}

pub fn code_highlights(colors: &Colors, runs: &[CodeRun]) -> Vec<(Range<usize>, HighlightStyle)> {
    runs.iter()
        .map(|run| {
            let base = run.capture.map_or_else(
                || HighlightStyle {
                    color: Some(colors.text.into()),
                    ..HighlightStyle::default()
                },
                |capture| colors.code_style(capture),
            );
            let style = HighlightStyle {
                font_weight: run
                    .is_name
                    .then_some(FontWeight::SEMIBOLD)
                    .or(base.font_weight),
                ..base
            };
            (run.range.clone(), style)
        })
        .collect()
}
