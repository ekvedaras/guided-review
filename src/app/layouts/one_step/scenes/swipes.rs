//! Sideways swipes as the trackpad or a shift wheel gives them, through the window's own events.

use gpui::{
    App, AsyncWindowContext, Modifiers, MouseMoveEvent, Pixels, PlatformInput, ScrollDelta,
    ScrollEvent, ScrollHandle, SharedString, TextRun, TouchPhase, WeakEntity, Window, point, px,
};

use super::super::{CodeScrollX, OneStepLayout};
use super::Scene;
use crate::app::components::palette::Colors;
use crate::app::snapshots::Camera;

/// The open card's code pane scrolled by one sideways scroll event, as the window gets it from the
/// trackpad or the mouse wheel; fails when the pane did not move, so the run checks the scroll.
pub(super) async fn swipe_the_code_pane(
    camera: &Camera,
    pane: &ScrollHandle,
    (name, modifiers): (&str, Modifiers),
    delta: ScrollDelta,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    })?;
    let spot = pane.bounds().center();
    cx.update(|window, cx| {
        window.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position: spot,
                pressed_button: None,
                modifiers,
            }),
            cx,
        );
        window.refresh();
        window.draw(cx).clear(cx);
        window.dispatch_event(
            PlatformInput::Scroll(ScrollEvent {
                position: spot,
                delta,
                modifiers,
                touch_phase: TouchPhase::Moved,
                ..ScrollEvent::default()
            }),
            cx,
        );
        window.refresh();
        window.draw(cx).clear(cx);
    })?;
    let (offset, most) = (pane.offset(), pane.max_offset());
    eprintln!(
        "{name}: the code pane scrolled to x {} of {}",
        offset.x, most.x
    );
    anyhow::ensure!(
        offset.x < px(0.),
        "{name}: the code pane did not scroll sideways (x {}, at most {})",
        offset.x,
        most.x
    );
    camera.take(name, cx).await
}

impl OneStepLayout {
    /// A side-by-side line swiped far past its end, as the trackpad gives it: its file box stops where
    /// the end of its widest line shows in a half. Fails when the box did not scroll.
    pub(super) async fn swipe_a_side_by_side_line_to_its_end(
        camera: &Camera,
        layout: &WeakEntity<Self>,
        cx: &mut AsyncWindowContext,
    ) -> anyhow::Result<()> {
        let name = "110-side-by-side-swiped-to-end";
        layout.update_in(cx, |layout, window, cx| {
            layout.stage(Scene::SideBySide, window, cx);
        })?;
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })?;
        let (row, line, bounds) =
            layout
                .update(cx, |layout, cx| {
                    let rows = layout.session.read(cx).rows();
                    (0..rows.len())
                        .filter_map(|index| {
                            let line = rows.line_on(index, None)?;
                            let bounds = layout.screen_list.state().bounds_for_item(index).filter(
                                |bounds| {
                                    layout
                                        .screen_list
                                        .state()
                                        .viewport_bounds()
                                        .contains(&bounds.center())
                                },
                            )?;
                            Some((
                                line.code.len(),
                                (
                                    index,
                                    (
                                        line.location.path.clone(),
                                        std::sync::Arc::clone(&line.code),
                                        std::sync::Arc::clone(&line.gutter),
                                    ),
                                    bounds,
                                ),
                            ))
                        })
                        .max_by_key(|(length, _)| *length)
                        .map(|(_, found)| found)
                })?
                .ok_or_else(|| anyhow::anyhow!("{name}: no line on screen"))?;
        let spot = point(bounds.left() + bounds.size.width / 4., bounds.center().y);
        cx.update(|window, cx| {
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: spot,
                    pressed_button: None,
                    modifiers: Modifiers::default(),
                }),
                cx,
            );
            window.dispatch_event(
                PlatformInput::Scroll(ScrollEvent {
                    position: spot,
                    delta: ScrollDelta::Pixels(point(px(-100_000.), px(0.))),
                    modifiers: Modifiers::default(),
                    touch_phase: TouchPhase::Moved,
                    ..ScrollEvent::default()
                }),
                cx,
            );
            window.refresh();
            window.draw(cx).clear(cx);
        })?;
        let (path, code, gutter) = &line;
        let scrolled = layout.update(cx, |layout, cx| {
            layout
                .code_scroll_x
                .of(layout.session.read(cx).review().screen(), path)
        })?;
        // Measured here from the half's drawn row, not from the code box the app reports, so a wrong
        // room in the app fails the scene.
        let (code_width, gutter_width) = cx.update(|window, cx| {
            (
                drawn_width(code, window, cx),
                drawn_width(gutter, window, cx),
            )
        })?;
        let comment_button = px(16.);
        let borders = px(2.);
        let room = bounds.size.width / 2. - gutter_width - comment_button - borders;
        let hidden = (code_width - room).max(px(0.));
        eprintln!(
            "{name}: row {row} of {path} scrolled to x {scrolled}; its end is {hidden} past its half"
        );
        anyhow::ensure!(
            scrolled >= hidden,
            "{name}: the line stopped {} short of its end (scrolled {scrolled}, its end {hidden} past its half)",
            hidden - scrolled
        );
        camera.take(name, cx).await?;
        layout.update_in(cx, |layout, window, cx| {
            layout.code_scroll_x = CodeScrollX::default();
            layout.unstage(Scene::SideBySide, window, cx);
        })
    }
}

/// How wide `text` is drawn in the code font.
fn drawn_width(text: &str, window: &Window, cx: &App) -> Pixels {
    let colors = Colors::active(cx);
    let run = TextRun {
        len: text.len(),
        font: gpui::font(colors.fonts.code),
        color: colors.text.into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(
            SharedString::from(text.to_owned()),
            colors.code_text_pixels(window.rem_size()),
            &[run],
            None,
        )
        .width
}
