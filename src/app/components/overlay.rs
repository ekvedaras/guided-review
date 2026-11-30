use crate::app::components::palette::WithTextSize;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder;
use gpui::{
    Anchor, AnimationElement, Bounds, Context, Deferred, Div, ElementId, InteractiveElement,
    IntoElement, ParentElement, Pixels, Point, Role, Stateful, StatefulInteractiveElement, Styled,
    anchored, deferred, div, px,
};

use crate::viewer::{Closing, Motion, Presence, Shown};

use super::motion::{OVERLAY_RISE, STATE, along, fade_in, fade_out, panel_level, scrim_level};
use super::palette::{Colors, ListKind, inside_edge};
use super::sidebar_row::RowPlace;

/// The layer a modal overlay sits in: it covers the window, takes every click, and fades its
/// scrim in under the panel. The caller adds the close on a click outside and the panel.
pub fn modal_layer(colors: &Colors, scrim_id: impl Into<ElementId>) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_start()
        .justify_center()
        .occlude()
        .child(fade_in(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .bg(colors.scrim),
            scrim_id,
            STATE,
        ))
}

/// A modal layer on its way out: its scrim fades away and the layer still takes every click, so
/// nothing under it reacts until it is gone.
pub fn leaving_modal_layer(
    colors: &Colors,
    scrim_id: impl Into<ElementId>,
    duration: Duration,
) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .occlude()
        .child(fade_out(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .bg(colors.scrim),
            scrim_id,
            duration,
        ))
}

/// An overlay's scrim, fading in or out along the presence's timeline.
pub fn scrim_fade<E: IntoElement + Styled + 'static>(
    scrim: E,
    name: &'static str,
    presence: &Presence,
) -> AnimationElement<E> {
    along(
        scrim,
        (name, presence.turn()),
        presence.travel(),
        |scrim, position| scrim.opacity(scrim_level(position)),
    )
}

/// The layer of an overlay in whatever stage its `presence` is in. It takes every click while
/// entering and leaving, so nothing under the overlay reacts until it is gone. Name each overlay
/// once; the turn of the presence makes the ids of its moves new.
pub fn modal_layer_for(colors: &Colors, name: &'static str, presence: &Presence) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_start()
        .justify_center()
        .occlude()
        .child(scrim_fade(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .bg(colors.scrim),
            name,
            presence,
        ))
}

/// An overlay's panel rising in, or sinking out while it leaves. A leaving panel is covered by a
/// layer that takes the mouse, so a button on it cannot be pressed on its way out.
pub fn rise_for<E: IntoElement + Styled + ParentElement + 'static>(
    panel: E,
    name: &'static str,
    presence: &Presence,
) -> AnimationElement<E> {
    let panel = match presence.shown() {
        Some(Shown::Leaving) => panel.child(input_blocker()),
        Some(Shown::Entering) | None => panel,
    };
    along(
        panel,
        (name, presence.turn()),
        presence.travel(),
        |panel, position| {
            let level = panel_level(position);
            panel
                .relative()
                .opacity(level)
                .top(OVERLAY_RISE * (1. - level))
        },
    )
}

/// A panel that floats over the page beside what opens it: a list, a card or a picker. It is
/// drawn on top, kept inside the window, and takes the mouse, so the page under it neither lights
/// up nor scrolls while the mouse is on it. The one way to build one: `gpui::deferred` is
/// disallowed elsewhere (`clippy.toml`), since a bare one lets hover and scroll through (#133).
#[expect(
    clippy::disallowed_methods,
    reason = "the one place a floating panel is built, so every one occludes"
)]
pub fn popover(panel: impl IntoElement) -> Deferred {
    deferred(
        anchored()
            .snap_to_window_with_margin(WINDOW_MARGIN)
            .child(div().occlude().child(panel)),
    )
}

/// A `popover` whose top left corner is at `position` in the window, for a panel that belongs to
/// a spot inside a drawn text rather than to the element it is built in.
#[expect(
    clippy::disallowed_methods,
    reason = "a floating panel is built here, so it occludes like every other"
)]
pub fn popover_at(position: Point<Pixels>, panel: impl IntoElement) -> Deferred {
    deferred(
        anchored()
            .position(position)
            .snap_to_window_with_margin(WINDOW_MARGIN)
            .child(div().occlude().child(panel)),
    )
}

/// The space the window keeps clear of a floating panel on each side.
pub const WINDOW_MARGIN: Pixels = px(8.);

/// Which side of a word a panel lies on, and how tall it can be there without covering the word. It
/// does not depend on the panel, so a panel that changes keeps its side and its edge by the word.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RoomByWord {
    Under(Pixels),
    Over(Pixels),
}

impl RoomByWord {
    /// Under the word when a panel `wanted` tall fits there, else on the side with more room.
    pub fn of(word: Bounds<Pixels>, window_height: Pixels, wanted: Pixels) -> Self {
        let under = window_height - word.bottom() - WINDOW_MARGIN;
        let over = word.top() - WINDOW_MARGIN;
        if under >= wanted || under >= over {
            Self::Under(under)
        } else {
            Self::Over(over)
        }
    }

    pub fn height(self) -> Pixels {
        match self {
            Self::Under(height) | Self::Over(height) => height,
        }
    }
}

/// Beside `word`, on the side `room` is on; kept inside the window either way.
#[expect(
    clippy::disallowed_methods,
    reason = "a floating panel is built here, so it occludes like every other"
)]
pub fn popover_by(word: Bounds<Pixels>, room: RoomByWord, panel: impl IntoElement) -> Deferred {
    let (anchor, position) = match room {
        RoomByWord::Under(_) => (Anchor::TopLeft, word.bottom_left()),
        RoomByWord::Over(_) => (Anchor::BottomLeft, word.origin),
    };
    deferred(
        anchored()
            .anchor(anchor)
            .position(position)
            .snap_to_window_with_margin(WINDOW_MARGIN)
            .child(div().occlude().child(panel)),
    )
}

/// Covers what it is a child of and takes every mouse event that would reach it.
pub fn input_blocker() -> Div {
    div().absolute().top_0().left_0().size_full().occlude()
}

/// Closes the overlay whose presence `presence` picks: it leaves for `OVERLAY` with its move played
/// in reverse, or goes at once under reduced motion. Whoever owns the overlay has its `close`
/// refuse unless `Presence::is_open`, so a click or key during the leave reaches nothing.
pub fn close_presence<T: 'static>(
    this: &mut T,
    cx: &mut Context<T>,
    presence: fn(&mut T) -> &mut Presence,
) {
    let motion = if cx.reduce_motion() {
        Motion::Reduced
    } else {
        Motion::Full
    };
    if let Closing::Leaving { ticket, lasts } = presence(this).close(motion, Instant::now()) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(lasts).await;
            this.update(cx, |this, cx| {
                presence(this).end_leaving(ticket);
                cx.notify();
            })
        })
        .detach();
    }
}

/// What floats over the page: the overlay ground, its edge and its two-layer shadow.
pub fn overlay_panel(colors: &Colors) -> Div {
    div()
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(colors.overlay)
        .border_1()
        .border_color(colors.border)
        .rounded(px(colors.radii.panel))
        .shadow(colors.overlay_shadow())
        .font_family(colors.fonts.text)
        .with_text_size(colors.sizes.text.body)
        .text_color(colors.text)
}

/// Where a picker row sits against the selected row and the hovered one, from the rows directly
/// above and below it (`None` at a heading, an unfolded body or an edge: nothing touches there).
/// Every list of rows that touch builds its rows from this and `picker_row_at`, so the corners they
/// share are squared in one way.
pub fn touching_places<T: PartialEq + Copy>(
    row: T,
    above: Option<T>,
    below: Option<T>,
    selected: T,
    hovered: Option<T>,
) -> (RowPlace, Option<RowPlace>) {
    let place = if row == selected {
        RowPlace::Current
    } else if below == Some(selected) {
        RowPlace::JustAboveCurrent
    } else if above == Some(selected) {
        RowPlace::JustBelowCurrent
    } else {
        RowPlace::Apart
    };
    let hovered_touching = match hovered {
        Some(hovered) if row == selected && hovered != selected && above == Some(hovered) => {
            Some(RowPlace::JustAboveCurrent)
        }
        Some(hovered) if row == selected && hovered != selected && below == Some(hovered) => {
            Some(RowPlace::JustBelowCurrent)
        }
        _ => None,
    };
    (place, hovered_touching)
}

/// A picker row that touches its neighbours: the selected row and a hovered neighbour square the
/// corners where they meet, as sidebar rows do. Pickers list content.
pub fn picker_row_at(
    colors: &Colors,
    id: impl Into<ElementId>,
    place: RowPlace,
    hovered_touching: Option<RowPlace>,
) -> Stateful<Div> {
    list_row_at(colors, id, ListKind::Content, place, hovered_touching)
}

/// A row of a list of the given kind that touches its neighbours, like `picker_row_at`; a settings list
/// selects its row as the theme selects a settings pane.
pub fn list_row_at(
    colors: &Colors,
    id: impl Into<ElementId>,
    list: ListKind,
    place: RowPlace,
    hovered_touching: Option<RowPlace>,
) -> Stateful<Div> {
    let selected = colors.selected_row(list);
    div()
        .id(id)
        .role(Role::Button)
        .mx(colors.sizes.space.s2)
        .px(colors.sizes.space.s2)
        .flex()
        .items_center()
        .gap(colors.sizes.space.s3)
        .rounded(px(colors.radii.control))
        .border_1()
        .overflow_hidden()
        .cursor_pointer()
        .map(|row| match place {
            RowPlace::Current => row
                .bg(selected.fill)
                .border_color(selected.edge)
                .when_some(selected.text, Styled::text_color)
                .map(|row| match hovered_touching {
                    Some(RowPlace::JustAboveCurrent) => row.rounded_t(px(0.)),
                    Some(RowPlace::JustBelowCurrent) => row.rounded_b(px(0.)),
                    _ => row,
                }),
            RowPlace::JustAboveCurrent => row
                .border_color(gpui::transparent_black())
                .hover(|row| row.bg(colors.hover).rounded_b(px(0.))),
            RowPlace::JustBelowCurrent => row
                .border_color(gpui::transparent_black())
                .hover(|row| row.bg(colors.hover).rounded_t(px(0.))),
            RowPlace::Apart => row
                .border_color(gpui::transparent_black())
                .hover(|row| row.bg(colors.hover)),
        })
        .active(|row| row.bg(colors.pressed))
}

/// The strip under a picker's rows that names its keys, at the foot of an `overlay_panel`.
pub fn picker_footer(colors: &Colors) -> Div {
    div()
        .rounded_b(px(inside_edge(colors.radii.panel)))
        .px(colors.sizes.space.s4)
        .py(colors.sizes.space.s2)
        .flex()
        .items_center()
        .gap(colors.sizes.space.s4)
        .border_t_1()
        .border_color(colors.subtle_border)
        .bg(colors.header_band())
        .with_text_size(colors.sizes.text.caption)
        .text_color(colors.muted_text)
}

#[cfg(test)]
mod tests {
    use gpui::{point, size};

    use super::*;

    #[test]
    fn the_selected_row_squares_the_side_a_hovered_neighbour_touches() {
        assert_eq!(
            touching_places(2, Some(1), Some(3), 2, Some(3)),
            (RowPlace::Current, Some(RowPlace::JustBelowCurrent))
        );
        assert_eq!(
            touching_places(2, Some(1), Some(3), 2, Some(1)),
            (RowPlace::Current, Some(RowPlace::JustAboveCurrent))
        );
    }

    #[test]
    fn a_neighbour_of_the_selected_row_knows_which_side_touches_it() {
        assert_eq!(
            touching_places(1, Some(0), Some(2), 2, None),
            (RowPlace::JustAboveCurrent, None)
        );
        assert_eq!(
            touching_places(3, Some(2), None, 2, None),
            (RowPlace::JustBelowCurrent, None)
        );
    }

    #[test]
    fn rows_apart_from_the_selected_one_square_nothing() {
        assert_eq!(
            touching_places(0, None, Some(1), 3, Some(1)),
            (RowPlace::Apart, None)
        );
        assert_eq!(
            touching_places(2, None, None, 2, Some(3)),
            (RowPlace::Current, None)
        );
    }

    fn room(word_top: f32) -> RoomByWord {
        let word = Bounds::new(point(px(40.), px(word_top)), size(px(60.), px(20.)));
        RoomByWord::of(word, px(800.), px(500.))
    }

    #[test]
    fn a_panel_lies_under_a_word_with_room_for_it_there() {
        assert_eq!(room(100.), RoomByWord::Under(px(680.) - WINDOW_MARGIN));
    }

    #[test]
    fn a_panel_lies_over_a_word_near_the_bottom() {
        assert_eq!(room(700.), RoomByWord::Over(px(700.) - WINDOW_MARGIN));
    }

    #[test]
    fn a_panel_that_fits_on_neither_side_lies_where_there_is_more_room() {
        assert_eq!(room(350.), RoomByWord::Under(px(430.) - WINDOW_MARGIN));
        assert_eq!(room(450.), RoomByWord::Over(px(450.) - WINDOW_MARGIN));
    }
}
