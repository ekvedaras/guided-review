use crate::app::components::palette::WithTextSize;
use gpui::prelude::FluentBuilder;
use gpui::{
    Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};

use super::button::{ButtonKind, ButtonSize, icon_label_button};
use super::icon::Icon;
use super::motion::{OVERLAY, busy_dot, busy_sweep, fade_in};
use super::palette::{CODE_FONT, Colors, SIDEBAR_WIDTH, TEXT_FONT};
use super::selectable_text::SelectableText;
use super::title_bar::TITLE_BAR_HEIGHT;
use crate::app::tour_writer;
use crate::review_subject::ReviewSubject;
use crate::viewer::ActivePr;

/// What the window shows while a tour agent writes the tour of the PR the reviewer picked: its status,
/// its last screen lines and, when it ended without a tour, why, with Try again and Show agent.
pub struct LoadingScreen {
    shown: Option<Shown>,
}

/// The texts, made when the writing changes, not every frame.
struct Shown {
    pr: ReviewSubject,
    title: SharedString,
    status: SharedString,
    failure: Option<SharedString>,
    lines: Vec<SharedString>,
    back_to: Option<SharedString>,
}

impl LoadingScreen {
    pub fn new(active: &Entity<ActivePr>, cx: &mut Context<Self>) -> Self {
        cx.observe(active, |this, active, cx| {
            this.shown = Shown::of(active.read(cx));
            cx.notify();
        })
        .detach();
        Self {
            shown: Shown::of(active.read(cx)),
        }
    }
}

impl Shown {
    fn of(active: &ActivePr) -> Option<Self> {
        let (pr, writing) = active.loading()?;
        Some(Self {
            pr: pr.clone(),
            title: format!("Writing the tour of {}", pr.short()).into(),
            status: writing.status_line().into(),
            failure: writing.failure().map(|reason| reason.to_owned().into()),
            lines: writing
                .last_lines()
                .map(|line| line.to_owned().into())
                .collect(),
            back_to: active
                .shown()
                .map(|shown| format!("Back to {}", shown.short()).into()),
        })
    }
}

impl Render for LoadingScreen {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(shown) = &self.shown else {
            return div().into_any_element();
        };
        let colors = Colors::active(cx);
        let (show_pr, retry_pr) = (shown.pr.clone(), shown.pr.clone());
        let actions = div()
            .flex()
            .gap(colors.sizes.space.s2)
            .when(shown.failure.is_some(), |actions| {
                actions.child(
                    icon_label_button(
                        &colors,
                        "loading-try-again",
                        ButtonKind::Primary,
                        ButtonSize::Regular,
                        Icon::Refresh,
                        "Try again",
                    )
                    .on_click(move |_, _, cx| tour_writer::try_again(retry_pr.clone(), cx)),
                )
            })
            .child(
                icon_label_button(
                    &colors,
                    "loading-show-agent",
                    ButtonKind::Secondary,
                    ButtonSize::Regular,
                    Icon::Terminal,
                    "Show agent",
                )
                .on_click(move |_, _, cx| tour_writer::show_agent(show_pr.clone(), cx)),
            )
            .children(shown.back_to.clone().map(|back_to| {
                icon_label_button(
                    &colors,
                    "loading-back",
                    ButtonKind::Ghost,
                    ButtonSize::Regular,
                    Icon::ArrowLeft,
                    back_to,
                )
                .on_click(|_, _, cx| tour_writer::stop_waiting(cx))
            }));
        let is_busy = shown.failure.is_none();
        let status = div()
            .flex()
            .items_center()
            .gap(colors.sizes.space.s2)
            .with_text_size(colors.sizes.text.body)
            .text_color(colors.muted_text)
            .when(is_busy, |status| {
                status.child(busy_dot(&colors, "loading-dot"))
            })
            .child(SelectableText::new(
                "loading-status",
                shown.status.to_string(),
            ));
        let page = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .pt(px(80.))
            .px(colors.sizes.space.s6)
            .gap(colors.sizes.space.s4)
            .bg(colors.background)
            .font_family(*TEXT_FONT)
            .text_color(colors.text)
            .child(
                div()
                    .with_text_size(colors.sizes.text.title)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(SelectableText::new(
                        "loading-title",
                        shown.title.to_string(),
                    )),
            )
            .child(status)
            .child(div().w(px(320.)).when(is_busy, |track| {
                track.child(busy_sweep(&colors, "loading-sweep"))
            }))
            .children(shown.failure.clone().map(|failure| {
                div()
                    .w_full()
                    .max_w(px(860.))
                    .px(colors.sizes.space.s4)
                    .py(colors.sizes.space.s2)
                    .rounded(px(colors.radii.card))
                    .border_1()
                    .border_color(colors.warning_border)
                    .with_text_size(colors.sizes.text.body)
                    .bg(colors.warning_background)
                    .text_color(colors.warning)
                    .child(SelectableText::new("loading-failure", failure.to_string()))
            }))
            .child(
                div()
                    .id("loading-screen-lines")
                    .w_full()
                    .max_w(px(860.))
                    .h(px(360.))
                    .overflow_y_scroll()
                    .p(colors.sizes.space.s3)
                    .rounded(px(colors.radii.card))
                    .bg(colors.surface)
                    .font_family(*CODE_FONT)
                    .with_text_size(colors.sizes.text.caption)
                    .text_color(colors.muted_text)
                    .whitespace_nowrap()
                    .child(SelectableText::new(
                        "loading-lines",
                        shown
                            .lines
                            .iter()
                            .map(ToString::to_string)
                            .collect::<Vec<_>>()
                            .join("\n"),
                    )),
            )
            .child(actions);
        let screen = div()
            .absolute()
            .top(px(TITLE_BAR_HEIGHT))
            .left_0()
            .right_0()
            .bottom_0()
            .flex()
            .occlude()
            .child(
                div()
                    .w(px(SIDEBAR_WIDTH))
                    .flex_none()
                    .h_full()
                    .bg(colors.background),
            )
            .child(page);
        fade_in(screen, "loading-screen", OVERLAY).into_any_element()
    }
}
