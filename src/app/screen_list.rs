//! The `gpui::list` of the open screen's rows, with the scrollbar of a page whose rows gpui has not
//! all drawn.
//!
//! gpui can lay out every row of a page before its first frame, which makes the scrollbar exact. A
//! file of tens of thousands of lines froze the app that way, so only a page of up to
//! `MOST_ROWS_MEASURED` rows is measured whole. In a longer one each row not drawn yet counts as high
//! as the usual row in view, nearly all of them being lines of code, and gpui puts the real height in
//! as it draws them.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use gpui::{IntoElement, ListAlignment, ListOffset, ListState, Pixels, Styled, canvas, px};

/// Rows laid out beyond the visible part, so a fast scroll does not show a blank edge.
const OVERDRAW: Pixels = px(300.);
const MOST_ROWS_MEASURED: usize = 1_000;
/// For a list that has drawn no row yet.
const CODE_LINE_HEIGHT: Pixels = px(23.);

/// A handle: every clone is the same list.
#[derive(Clone)]
pub struct ScreenList(Rc<Inner>);

struct Inner {
    state: RefCell<ListState>,
    measures_all: Cell<bool>,
    /// The width the heights were estimated at. gpui drops every height when the width changes.
    estimated_at: Cell<Option<Pixels>>,
}

impl ScreenList {
    pub fn new(rows: usize) -> Self {
        Self(Rc::new(Inner {
            state: RefCell::new(list_of(rows)),
            measures_all: Cell::new(measures_all(rows)),
            estimated_at: Cell::new(None),
        }))
    }

    pub fn state(&self) -> ListState {
        self.0.state.borrow().clone()
    }

    /// Another screen's rows, from their top.
    pub fn reset(&self, rows: usize) {
        if measures_all(rows) == self.0.measures_all.get() {
            self.state().reset(rows);
        } else {
            self.start_over(rows);
        }
        self.0.estimated_at.set(None);
    }

    /// The same screen with other rows in place of `old`. gpui's splice moves the view to the top of a
    /// replaced row; a reply box opening on a long thread would throw the reader to the thread's start.
    /// The view stays where it was in that row instead.
    pub fn splice_keeping_place(&self, old: Range<usize>, new_count: usize) {
        let before = self.state();
        let top = before.logical_scroll_top();
        let rows = before.item_count() - old.len() + new_count;
        if measures_all(rows) != self.0.measures_all.get() {
            self.start_over(rows);
            self.state().scroll_to(ListOffset {
                item_ix: if top.item_ix >= old.end {
                    top.item_ix - old.len() + new_count
                } else {
                    top.item_ix.min((old.start + new_count).saturating_sub(1))
                },
                offset_in_item: top.offset_in_item,
            });
            return;
        }
        before.splice(old.clone(), new_count);
        if self.0.measures_all.get() {
            // gpui measures every row only after a reset; spliced rows would count as 0 px until
            // drawn, so the scrollbar thumb shrank while the reader scrolled down past them. Rows
            // already measured are not measured again.
            before.clone().measure_all();
        } else {
            self.0.estimated_at.set(None);
        }
        if old.contains(&top.item_ix) && new_count > 0 {
            before.scroll_to(ListOffset {
                item_ix: top.item_ix.min(old.start + new_count - 1),
                offset_in_item: top.offset_in_item,
            });
        }
    }

    /// Put before the list in the tree, as wide as it: gives the rows not drawn yet their estimated
    /// height. It must come before the list, which then draws the rows in view in the same frame;
    /// estimating makes gpui forget where they are. After a width change gpui drops the heights as it
    /// lays the list out, so the estimate waits a frame.
    pub fn estimator(&self) -> impl IntoElement + use<> {
        let list = self.clone();
        canvas(
            move |bounds, window, _| {
                let width = bounds.size.width;
                if list.0.measures_all.get() || list.0.estimated_at.get() == Some(width) {
                    return;
                }
                if list.state().viewport_bounds().size.width == width {
                    list.estimate_heights();
                    list.0.estimated_at.set(Some(width));
                } else {
                    window.request_animation_frame();
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
    }

    fn estimate_heights(&self) {
        let state = self.state();
        let height = usual_height(&state).unwrap_or(CODE_LINE_HEIGHT);
        // A builder method on the shared state: the list changes in place.
        let _same_list = state.with_uniform_item_height(height);
    }

    fn start_over(&self, rows: usize) {
        self.0.state.replace(list_of(rows));
        self.0.measures_all.set(measures_all(rows));
        self.0.estimated_at.set(None);
    }
}

const fn measures_all(rows: usize) -> bool {
    rows <= MOST_ROWS_MEASURED
}

fn list_of(rows: usize) -> ListState {
    let state = ListState::new(rows, ListAlignment::Top, OVERDRAW);
    if measures_all(rows) {
        state.measure_all()
    } else {
        state.with_uniform_item_height(CODE_LINE_HEIGHT)
    }
}

/// The middle height of the rows in view.
fn usual_height(state: &ListState) -> Option<Pixels> {
    let mut heights: Vec<Pixels> = (state.logical_scroll_top().item_ix..state.item_count())
        .map_while(|row| state.bounds_for_item(row))
        .map(|bounds| bounds.size.height)
        .collect();
    heights.sort();
    heights.get(heights.len() / 2).copied()
}
