//! The one scrollbar look: a thumb on the edge of what scrolls, that shows where the view is. The page,
//! every list with a selection (`scrolled_list`), the issue card and the Definition card all draw it
//! here, so they look the same.

use gpui::prelude::FluentBuilder;
use std::rc::Rc;

use gpui::{
    Along, Axis, Bounds, Context, DispatchPhase, Div, ElementId, InteractiveElement, IntoElement,
    ListState, MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point,
    ScrollHandle, Stateful, Styled, WeakEntity, canvas, div, point, px,
};

use super::palette::Colors;

/// The track's width at the right edge; the thumb sits in its middle.
pub const TRACK_WIDTH: Pixels = px(12.);
const THUMB_WIDTH: Pixels = px(6.);

/// The track of `source` and its thumb, quiet at rest and brighter under the pointer or while dragged,
/// at the right edge or, for what scrolls sideways, at the bottom; none when there is nothing to scroll.
/// The caller places where the track starts and adds the press that begins a drag.
pub fn scrollbar(
    colors: &Colors,
    id: impl Into<ElementId>,
    source: &impl ScrollSource,
    drag: &ScrollbarDrag,
) -> Option<Stateful<Div>> {
    let thumb = ScrollbarDrag::thumb(source)?;
    let track = source.track().length;
    let id = id.into();
    let group = gpui::SharedString::from(format!("{id}"));
    let bar = div().id(id).group(group.clone()).absolute();
    let mark = div()
        .absolute()
        .rounded_full()
        .bg(colors.muted_text.opacity(0.3))
        .when(drag.is_dragging(), |mark| {
            mark.bg(colors.muted_text.opacity(0.6))
        })
        .group_hover(group, |mark| mark.bg(colors.muted_text.opacity(0.6)));
    let aside = (TRACK_WIDTH - THUMB_WIDTH) / 2.;
    Some(match source.axis() {
        Axis::Vertical => bar.right_0().w(TRACK_WIDTH).h(track).child(
            mark.top(thumb.start)
                .right(aside)
                .w(THUMB_WIDTH)
                .h(thumb.length),
        ),
        Axis::Horizontal => bar.bottom_0().h(TRACK_WIDTH).w(track).child(
            mark.left(thumb.start)
                .bottom(aside)
                .h(THUMB_WIDTH)
                .w(thumb.length),
        ),
    })
}

const MIN_THUMB_LENGTH: Pixels = px(24.);

/// While a scrollbar is dragged: every pointer move and the let-go, wherever in the window the pointer
/// is. An element hears a move only while the pointer is over it, and a card floating above its owner
/// (the issue card over the page) hides the owner from the pointer. The owner adds it while it drags.
pub fn drag_listener<V: 'static>(
    owner: WeakEntity<V>,
    on_move: impl Fn(&mut V, Point<Pixels>, &mut Context<V>) + 'static,
    on_release: impl Fn(&mut V, Point<Pixels>, &mut Context<V>) + 'static,
) -> impl IntoElement {
    let (on_move, on_release) = (Rc::new(on_move), Rc::new(on_release));
    canvas(
        |_, _, _| {},
        move |_, (), window, _| {
            let (moved, released) = (owner.clone(), owner);
            let release_on_move = Rc::clone(&on_release);
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let is_held = event.pressed_button == Some(MouseButton::Left);
                moved
                    .update(cx, |owner, cx| {
                        if is_held {
                            on_move(owner, event.position, cx);
                        } else {
                            release_on_move(owner, event.position, cx);
                        }
                    })
                    .ok();
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                    released
                        .update(cx, |owner, cx| on_release(owner, event.position, cx))
                        .ok();
                }
            });
        },
    )
    .absolute()
    .size_full()
}

/// Where a scrollbar lies in the window along the way it scrolls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Track {
    pub start: Pixels,
    pub length: Pixels,
}

impl Track {
    /// Beside `viewport`, short of the corner where the bar of the other way ends when there is one.
    fn beside(viewport: Bounds<Pixels>, axis: Axis, crossed: bool) -> Self {
        let corner = if crossed { TRACK_WIDTH } else { Pixels::ZERO };
        Self {
            start: viewport.origin.along(axis),
            length: viewport.size.along(axis) - corner,
        }
    }
}

/// What a scrollbar scrolls one way: gpui's list (the page, the PR switcher), a scrolling box down
/// (the issue card, the code pane) or the same box `Sideways`.
pub trait ScrollSource {
    fn axis(&self) -> Axis {
        Axis::Vertical
    }
    fn track(&self) -> Track;
    /// How far it is scrolled.
    fn scrolled(&self) -> Pixels;
    /// How far it can scroll.
    fn scrollable(&self) -> Pixels;
    fn scroll_to(&self, scrolled: Pixels);
    fn drag_started(&self) {}
    fn drag_ended(&self) {}
}

impl ScrollSource for ListState {
    fn track(&self) -> Track {
        Track::beside(self.viewport_bounds(), Axis::Vertical, false)
    }

    fn scrolled(&self) -> Pixels {
        -self.scroll_px_offset_for_scrollbar().y
    }

    fn scrollable(&self) -> Pixels {
        self.max_offset_for_scrollbar().y
    }

    fn scroll_to(&self, scrolled: Pixels) {
        self.set_offset_from_scrollbar(point(Pixels::ZERO, -scrolled));
    }

    fn drag_started(&self) {
        self.scrollbar_drag_started();
    }

    fn drag_ended(&self) {
        self.scrollbar_drag_ended();
    }
}

impl ScrollSource for ScrollHandle {
    fn track(&self) -> Track {
        let crossed = self.max_offset().x > Pixels::ZERO;
        Track::beside(self.bounds(), Axis::Vertical, crossed)
    }

    fn scrolled(&self) -> Pixels {
        -self.offset().y
    }

    fn scrollable(&self) -> Pixels {
        self.max_offset().y
    }

    fn scroll_to(&self, scrolled: Pixels) {
        self.set_offset(point(self.offset().x, -scrolled));
    }
}

/// A scrolling box the way its long lines run.
pub struct Sideways<'a>(pub &'a ScrollHandle);

impl ScrollSource for Sideways<'_> {
    fn axis(&self) -> Axis {
        Axis::Horizontal
    }

    fn track(&self) -> Track {
        let crossed = self.0.max_offset().y > Pixels::ZERO;
        Track::beside(self.0.bounds(), Axis::Horizontal, crossed)
    }

    fn scrolled(&self) -> Pixels {
        -self.0.offset().x
    }

    fn scrollable(&self) -> Pixels {
        self.0.max_offset().x
    }

    fn scroll_to(&self, scrolled: Pixels) {
        self.0.set_offset(point(-scrolled, self.0.offset().y));
    }
}

/// A drag of a scrollbar's thumb: where on the thumb the pointer holds it. A press on the track off
/// the thumb takes the thumb's middle there. The owner calls `drag_to` on every pointer move until
/// `release`, wherever the pointer is.
#[derive(Debug, Default)]
pub struct ScrollbarDrag {
    grab: Option<Pixels>,
}

impl ScrollbarDrag {
    pub fn thumb(source: &impl ScrollSource) -> Option<ScrollThumb> {
        ScrollThumb::of(
            source.track().length,
            source.scrolled(),
            source.scrollable(),
        )
    }

    pub const fn is_dragging(&self) -> bool {
        self.grab.is_some()
    }

    /// `pointer` is in window pixels.
    pub fn press(&mut self, source: &impl ScrollSource, pointer: Point<Pixels>) {
        let Some(thumb) = Self::thumb(source) else {
            return;
        };
        let on_track = pointer.along(source.axis()) - source.track().start;
        let is_on_thumb = on_track >= thumb.start && on_track <= thumb.start + thumb.length;
        self.grab = Some(if is_on_thumb {
            on_track - thumb.start
        } else {
            thumb.length / 2.
        });
        source.drag_started();
        self.drag_to(source, pointer);
    }

    pub fn drag_to(&self, source: &impl ScrollSource, pointer: Point<Pixels>) {
        let (Some(grab), Some(thumb)) = (self.grab, Self::thumb(source)) else {
            return;
        };
        let track = source.track();
        source.scroll_to(thumb.scrolled_at(
            pointer.along(source.axis()) - track.start - grab,
            track.length,
            source.scrollable(),
        ));
    }

    /// Whether a drag was under way.
    pub fn release(&mut self, source: &impl ScrollSource) -> bool {
        let was_dragging = self.grab.take().is_some();
        if was_dragging {
            source.drag_ended();
        }
        was_dragging
    }
}

/// Where the thumb sits on its track, in pixels from the track's start.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollThumb {
    pub start: Pixels,
    pub length: Pixels,
}

impl ScrollThumb {
    /// `None` when the page fits its view, so there is nothing to scroll.
    pub fn of(track: Pixels, scrolled: Pixels, scrollable: Pixels) -> Option<Self> {
        if scrollable <= Pixels::ZERO || track <= Pixels::ZERO {
            return None;
        }
        let in_view = track / (track + scrollable);
        let length = (track * in_view).max(MIN_THUMB_LENGTH).min(track);
        let scrolled_share = (scrolled / scrollable).clamp(0., 1.);
        Some(Self {
            start: (track - length) * scrolled_share,
            length,
        })
    }

    /// How far the page is scrolled when the thumb's start is moved to `thumb_start`.
    pub fn scrolled_at(self, thumb_start: Pixels, track: Pixels, scrollable: Pixels) -> Pixels {
        let room = track - self.length;
        if room <= Pixels::ZERO {
            return Pixels::ZERO;
        }
        scrollable * (thumb_start / room).clamp(0., 1.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_fits_its_view_has_no_thumb() {
        assert_eq!(ScrollThumb::of(px(400.), px(0.), px(0.)), None);
    }

    #[test]
    fn the_thumb_is_the_share_of_the_page_in_view_and_sits_where_the_view_is() {
        let track = px(400.);
        let scrollable = px(1200.);

        assert_eq!(
            ScrollThumb::of(track, px(0.), scrollable),
            Some(ScrollThumb {
                start: px(0.),
                length: px(100.)
            })
        );
        assert_eq!(
            ScrollThumb::of(track, px(1200.), scrollable).map(|thumb| thumb.start),
            Some(px(300.)),
            "at the end the thumb touches the bottom"
        );
    }

    #[test]
    fn a_long_page_keeps_a_thumb_big_enough_to_grab() {
        let thumb = ScrollThumb::of(px(400.), px(100_000.), px(100_000.)).unwrap();

        assert_eq!(thumb.length, MIN_THUMB_LENGTH);
        assert_eq!(thumb.start, px(400.) - MIN_THUMB_LENGTH);
    }

    #[test]
    fn dragging_the_thumb_scrolls_the_page_by_its_share_and_stops_at_the_ends() {
        let track = px(400.);
        let scrollable = px(1200.);
        let thumb = ScrollThumb::of(track, px(0.), scrollable).unwrap();

        assert_eq!(thumb.scrolled_at(px(150.), track, scrollable), px(600.));
        assert_eq!(thumb.scrolled_at(px(-50.), track, scrollable), px(0.));
        assert_eq!(thumb.scrolled_at(px(900.), track, scrollable), px(1200.));
    }

    /// A box 100 wide and 400 tall that can scroll 300 sideways.
    struct WideBox {
        scrolled: std::cell::Cell<Pixels>,
    }

    impl ScrollSource for WideBox {
        fn axis(&self) -> Axis {
            Axis::Horizontal
        }

        fn track(&self) -> Track {
            Track {
                start: px(50.),
                length: px(100.),
            }
        }

        fn scrolled(&self) -> Pixels {
            self.scrolled.get()
        }

        fn scrollable(&self) -> Pixels {
            px(300.)
        }

        fn scroll_to(&self, scrolled: Pixels) {
            self.scrolled.set(scrolled);
        }
    }

    #[test]
    fn a_sideways_thumb_follows_the_pointer_sideways_only() {
        let wide = WideBox {
            scrolled: std::cell::Cell::new(px(0.)),
        };
        let mut drag = ScrollbarDrag::default();

        drag.press(&wide, point(px(60.), px(900.)));
        assert_eq!(wide.scrolled(), px(0.), "pressed on the thumb");
        drag.drag_to(&wide, point(px(60. + 37.5), px(10.)));

        assert_eq!(wide.scrolled(), px(150.));
    }

    #[test]
    fn two_bars_of_one_box_leave_the_corner_free() {
        let viewport = Bounds::new(point(px(10.), px(20.)), gpui::size(px(100.), px(400.)));

        assert_eq!(
            Track::beside(viewport, Axis::Vertical, false),
            Track {
                start: px(20.),
                length: px(400.)
            }
        );
        assert_eq!(
            Track::beside(viewport, Axis::Horizontal, true),
            Track {
                start: px(10.),
                length: px(100.) - TRACK_WIDTH
            }
        );
    }
}
