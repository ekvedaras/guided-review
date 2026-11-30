//! The card a hover of the title bar's issue button shows: what the host says of the issue, or for a
//! ticket, its link.

use crate::app::components::palette::WithTextSize;
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Div, InteractiveElement, ParentElement, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};

use crate::app::components::markdown_view::{InlineMarkdown, MarkdownView, PreparedMarkdown};
use crate::app::components::palette::{Colors, Tone};
use crate::issue::IssueLink;
use crate::viewer::{IssueDetails, IssueState};

const ISSUE_CARD_WIDTH: f32 = 560.;
/// How tall the issue's description is before it scrolls.
const ISSUE_BODY_HEIGHT: f32 = 420.;

/// Which of the issue button, or the rows of its list, and which card the mouse is on; the card
/// shows while it is on either, so the mouse can cross the gap between them.
#[derive(Default)]
pub struct IssueHover {
    pub target: Option<usize>,
    pub card: Option<usize>,
}

impl IssueHover {
    pub fn shown(&self) -> Option<usize> {
        self.target.or(self.card)
    }
}

/// Which side of what opens it a card sits on.
#[derive(Clone, Copy)]
pub enum CardSide {
    Below,
    Right,
}

fn state_tone(state: IssueState) -> Tone {
    match state {
        IssueState::Open => Tone::Success,
        IssueState::ClosedAsCompleted | IssueState::Merged => Tone::Accent,
        IssueState::ClosedAsNotPlanned | IssueState::Closed => Tone::Neutral,
    }
}

fn pill(colors: &Colors, text: &str) -> Div {
    div()
        .px(colors.sizes.space.s2)
        .rounded(px(colors.radii.pill))
        .border_1()
        .border_color(colors.border)
        .with_text_size(colors.sizes.text.caption)
        .text_color(colors.muted_text)
        .child(SharedString::from(text.to_owned()))
}

/// `details` and `body` are `None` for a ticket, and for an issue the host has not been read for yet.
pub fn issue_card(
    colors: &Colors,
    link: &IssueLink,
    details: Option<&IssueDetails>,
    body: Option<Rc<PreparedMarkdown>>,
    scroll: &ScrollHandle,
    scrollbar: Option<AnyElement>,
) -> Div {
    let card = div()
        .w(px(ISSUE_CARD_WIDTH))
        .p(colors.sizes.space.s3)
        .flex()
        .flex_col()
        .gap(colors.sizes.space.s2)
        .with_text_size(colors.sizes.text.body)
        .bg(colors.overlay)
        .border_1()
        .border_color(colors.border)
        .rounded(px(colors.radii.panel))
        .shadow(colors.overlay_shadow());
    let Some(details) = details else {
        return card.child(
            div()
                .truncate()
                .text_color(colors.muted_text)
                .child(SharedString::from(link.to_string())),
        );
    };
    let tone = colors.tone(state_tone(details.state));
    let state = div()
        .px(colors.sizes.space.s2)
        .rounded(px(colors.radii.pill))
        .border_1()
        .border_color(tone.border)
        .bg(tone.background)
        .text_color(tone.text)
        .with_text_size(colors.sizes.text.caption)
        .child(details.state.label());
    let author = details.author.as_deref().map(|author| {
        div()
            .with_text_size(colors.sizes.text.caption)
            .text_color(colors.muted_text)
            .child(SharedString::from(format!("by {author}")))
    });
    let assignees = (!details.assignees.is_empty()).then(|| {
        div()
            .with_text_size(colors.sizes.text.caption)
            .text_color(colors.muted_text)
            .child(SharedString::from(format!(
                "Assigned to {}",
                details.assignees.join(", ")
            )))
    });
    card.child(
        div()
            .flex()
            .gap(colors.sizes.space.s2)
            .child(
                div()
                    .flex_none()
                    .text_color(colors.muted_text)
                    .child(link.label()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(
                        InlineMarkdown::new(format!("issue-card-title-{link}"), &details.title)
                            .selectable(),
                    ),
            ),
    )
    .child(
        div()
            .flex()
            .items_center()
            .gap(colors.sizes.space.s2)
            .child(state)
            .children(author),
    )
    .when(!details.labels.is_empty(), |card| {
        card.child(
            div()
                .flex()
                .flex_wrap()
                .gap(colors.sizes.space.s1)
                .children(details.labels.iter().map(|label| pill(colors, label))),
        )
    })
    .children(assignees)
    .children(body.map(|body| {
        div()
            .relative()
            .pt(colors.sizes.space.s2)
            .border_t_1()
            .border_color(colors.border)
            .child(
                div()
                    .id("issue-card-body")
                    .max_h(px(ISSUE_BODY_HEIGHT))
                    .pr(colors.sizes.space.s3)
                    .overflow_y_scroll()
                    .track_scroll(scroll)
                    .child(MarkdownView::new(format!("issue-card-{link}"), body)),
            )
            .children(scrollbar)
    }))
}
