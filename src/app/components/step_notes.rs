use crate::app::components::palette::WithTextSize;
use gpui::{App, FontWeight, IntoElement, ParentElement, RenderOnce, Styled, Window, div, px};

use crate::viewer::StepNotes;

use super::chip::callout;
use super::icon::{Icon, sized_icon};
use super::markdown_view::{InlineMarkdown, bullet};
use super::palette::{Colors, Tone};

/// The check hint and the TLDR the tour writer put on a step.
#[derive(IntoElement)]
pub struct StepNotesCard(pub StepNotes);

/// A small label over a note, a section or a screen's heading: one style for every such label.
pub fn note_label(colors: &Colors, text: impl Into<gpui::SharedString>) -> gpui::Div {
    div()
        .with_text_size(colors.sizes.text.caption)
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

/// The heading over a list of rows: semibold and at least as large as the rows, so weight, not size, sets it apart.
pub fn list_heading(colors: &Colors, text: impl Into<gpui::SharedString>) -> gpui::Div {
    div()
        .with_text_size(colors.sizes.text.list_heading)
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

impl RenderOnce for StepNotesCard {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = Colors::active(cx);
        let Self(notes) = self;
        let check = notes.check.map(|check| {
            callout(&colors, Tone::Accent)
                .flex()
                .flex_col()
                .gap(colors.sizes.space.s1p5)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(colors.sizes.space.s1p5)
                        .text_color(colors.accent)
                        .child(sized_icon(Icon::ListChecks, colors.accent, px(14.)))
                        .child(note_label(&colors, "WHAT TO CHECK")),
                )
                .child(
                    InlineMarkdown::new("step-check", &check)
                        .on(Tone::Accent)
                        .selectable(),
                )
        });
        let tldr = (!notes.tldr.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap(colors.sizes.space.s1)
                .child(
                    note_label(&colors, "TLDR")
                        .pb(colors.sizes.space.s0p5)
                        .text_color(colors.muted_text),
                )
                .children(notes.tldr.into_iter().enumerate().map(|(index, line)| {
                    div()
                        .flex()
                        .items_start()
                        .gap(colors.sizes.space.s3)
                        .child(bullet(&colors, colors.sizes.line.prose))
                        .child(div().flex_1().min_w_0().child(
                            InlineMarkdown::new(format!("step-tldr-{index}"), &line).selectable(),
                        ))
                }))
        });
        div()
            .max_w(px(760.))
            .flex()
            .flex_col()
            .gap(colors.sizes.space.s5)
            .children(check)
            .children(tldr)
    }
}
