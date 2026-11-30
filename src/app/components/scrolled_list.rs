//! The one way to draw a list that scrolls: gpui's list of lines whose heights are known before they
//! are drawn (`viewer::ScrolledList`), the app's one scrollbar with its drag, the wheel, and the line
//! under the pointer. Every list whose selection the keys move is drawn here, so they all scroll and
//! look alike; clippy refuses `gpui::list` and `gpui::uniform_list` elsewhere (docs/wiki/review-ux.md,
//! "Every list follows one set of rules").

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, Div, InteractiveElement, IntoElement, ListAlignment, ListOffset,
    ListState, MouseButton, MouseDownEvent, ParentElement, Stateful, StatefulInteractiveElement,
    Styled, Window, div, list, px,
};

use crate::viewer::{HoveredLine, ScrolledLine, ScrolledList};

use super::palette::Colors;
use super::scrollbar::{ScrollbarDrag, TRACK_WIDTH, drag_listener, scrollbar};

/// A scrolled list as its owner keeps it: its lines, how far it is scrolled, its scrollbar's drag and
/// the line under the pointer.
pub struct ScrolledRows {
    layout: ScrolledList,
    state: ListState,
    drag: ScrollbarDrag,
    hovered: HoveredLine,
}

impl Default for ScrolledRows {
    fn default() -> Self {
        Self {
            layout: ScrolledList::default(),
            state: ListState::new(0, ListAlignment::Top, px(200.)).measure_all(),
            drag: ScrollbarDrag::default(),
            hovered: HoveredLine::default(),
        }
    }
}

impl ScrolledRows {
    /// Takes the lines as they are now. The list stays scrolled as far as it was, as far as the new
    /// lines allow.
    pub fn set_lines(&mut self, layout: ScrolledList) {
        if layout == self.layout {
            return;
        }
        let scrolled = self.scrolled();
        self.layout = layout;
        self.hovered.clear();
        self.state.reset(self.layout.line_count());
        self.scroll_to(scrolled);
    }

    pub const fn hovered_line(&self) -> Option<usize> {
        self.hovered.line()
    }

    /// The line at the view's top edge.
    pub fn top_line(&self) -> usize {
        self.state.logical_scroll_top().item_ix
    }

    /// How far the list is scrolled, from its lines' heights, so it is right before gpui has measured them.
    pub fn scrolled(&self) -> f32 {
        let top = self.state.logical_scroll_top();
        self.layout
            .scrolled_at(top.item_ix, f32::from(top.offset_in_item))
    }

    pub fn scroll_to(&self, scrolled: f32) {
        let (item_ix, into_line) = self.layout.line_at(scrolled);
        self.state.scroll_to(ListOffset {
            item_ix,
            offset_in_item: px(into_line),
        });
    }

    pub fn overflows(&self) -> bool {
        self.layout.overflows()
    }

    /// How far below the view's top edge `line` starts: less than nothing when it starts above it.
    pub fn below_top(&self, line: usize) -> f32 {
        self.layout.top_of(line) - self.scrolled()
    }

    pub fn starts_in_view(&self, line: usize) -> bool {
        (0. ..self.layout.view_height()).contains(&self.below_top(line))
    }

    /// Scrolls so `line` starts `below_top` under the view's top edge, as far as the list allows.
    pub fn keep_on_screen(&self, line: usize, below_top: f32) {
        self.scroll_to(self.layout.top_of(line) - below_top);
    }

    pub fn scroll_to_top(&self) {
        self.state.scroll_to(ListOffset::default());
    }

    /// Scrolls only as far as `line` needs to be in full sight (`ScrolledList::revealing`), with the
    /// heights gpui drew where it has drawn them.
    pub fn reveal(&self, line: usize) {
        let drawn = self.layout.with_heights_measured(|at| {
            self.state
                .bounds_for_item(at)
                .map(|bounds| f32::from(bounds.size.height))
        });
        let top = self.state.logical_scroll_top();
        let scrolled = drawn.scrolled_at(top.item_ix, f32::from(top.offset_in_item));
        let (item_ix, into_line) = drawn.line_at(drawn.revealing(line, scrolled));
        self.state.scroll_to(ListOffset {
            item_ix,
            offset_in_item: px(into_line),
        });
    }

    /// The list in a view as tall as its lines, up to its most, `line` drawing each line at the height
    /// it said. `pinned` lies over the rows at the view's top, under the scrollbar.
    pub fn element<V: 'static>(
        &self,
        id: &'static str,
        colors: &Colors,
        rows_of: fn(&mut V) -> &mut Self,
        line: impl Fn(&mut V, usize, &mut Window, &mut Context<V>) -> AnyElement + 'static,
        pinned: Option<AnyElement>,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let bar = scrollbar(colors, "scrollbar", &self.state, &self.drag).map(|bar| {
            bar.top_0().on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let rows = rows_of(this);
                    rows.drag.press(&rows.state, event.position);
                    cx.notify();
                }),
            )
        });
        let overflows = self.layout.overflows() || bar.is_some();
        let draw_line = move |this: &mut V, at: usize, window: &mut Window, cx: &mut Context<V>| {
            let said = rows_of(this).layout.line(at);
            let drawn = line(this, at, window, cx);
            div()
                .id(("line", at))
                .w_full()
                .map(|wrap| match said {
                    Some(ScrolledLine::Open(least)) => wrap.min_h(px(least)),
                    Some(said) => wrap.h(px(said.height())).overflow_hidden(),
                    None => wrap,
                })
                .on_hover(cx.listener(move |this, is_hovered: &bool, _, cx| {
                    let hovered = &mut rows_of(this).hovered;
                    if *is_hovered {
                        hovered.enter(at);
                    } else {
                        hovered.leave(at);
                    }
                    cx.notify();
                }))
                .child(drawn)
                .into_any_element()
        };
        #[expect(
            clippy::disallowed_methods,
            reason = "the one place a list with a selection is drawn"
        )]
        let lines = list(self.state.clone(), cx.processor(draw_line)).size_full();
        div()
            .id(id)
            .relative()
            .w_full()
            .h(px(self.layout.view_height()))
            .overflow_hidden()
            .when(overflows, |view| view.pr(TRACK_WIDTH - px(8.)))
            .child(lines)
            .children(pinned)
            .children(bar)
            .when(self.drag.is_dragging(), |view| {
                view.child(drag_listener(
                    cx.weak_entity(),
                    move |this: &mut V, pointer, cx| {
                        let rows = rows_of(this);
                        rows.drag.drag_to(&rows.state, pointer);
                        cx.notify();
                    },
                    move |this: &mut V, _, cx| {
                        let rows = rows_of(this);
                        rows.drag.release(&rows.state);
                        cx.notify();
                    },
                ))
            })
    }
}
