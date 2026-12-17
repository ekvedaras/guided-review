//! The PR's conversation under the summary or the overview: each thing said, drawn as a thread's
//! comments are, and the box to say something in it.

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{
    App, IntoElement, ParentElement, RenderOnce, SharedString, StatefulInteractiveElement, Styled,
    Window, div,
};

use crate::app::code_links::open_link;
use crate::pull_request::HostSite;
use crate::viewer::{Conversation, EntryKind, EntryView, ReviewOutcome, Sending};

use super::button::{ButtonKind, ButtonSize, icon_button, icon_label_button};
use super::card::card;
use super::chip::chip;
use super::icon::Icon;
use super::palette::{Colors, Tone, WithTextSize};
use super::selectable_text::SelectableText;
use super::thread_view::{
    CommentBlock, CommentCallbacks, OnCommentEdit, OnDeleteQuestion, OnHandToAgent, OnReplyDraft,
    OnThreadAction, ReplyBox, ReplyDraftChange, ThreadElement, ThreadUi, busy_line, comment_block,
};

/// What the reviewer's clicks and typing in the conversation change.
pub struct ConversationChanges {
    pub on_reply_draft: OnReplyDraft,
    pub on_comment_edit: OnCommentEdit,
    pub on_delete_question: OnDeleteQuestion,
    pub on_action: OnThreadAction,
    pub on_hand_to_agent: OnHandToAgent,
}

/// The heading over the conversation, with how many things were said in it.
pub fn conversation_heading(colors: &Colors, entries: usize) -> gpui::Div {
    div()
        .pt(colors.sizes.space.s6)
        .pb(colors.sizes.space.s2)
        .flex()
        .items_center()
        .gap(colors.sizes.space.s2)
        .with_text_size(colors.sizes.text.caption)
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(colors.muted_text)
        .child("CONVERSATION")
        .child(if entries == 0 {
            "· nothing said yet".to_owned()
        } else {
            format!("· {entries}")
        })
}

/// One thing said in the conversation, on a card of its own.
#[derive(IntoElement)]
pub struct ConversationEntryElement {
    view: Arc<EntryView>,
    host: Option<HostSite>,
    can_react: bool,
    changes: ConversationChanges,
}

impl ConversationEntryElement {
    pub fn new(
        view: Arc<EntryView>,
        sending: Sending,
        can_react: bool,
        changes: ConversationChanges,
    ) -> Self {
        Self {
            view,
            host: sending.host(),
            can_react,
            changes,
        }
    }
}

fn kind_chip(colors: &Colors, kind: EntryKind) -> Option<gpui::Div> {
    let (tone, label) = match kind {
        EntryKind::Comment => return None,
        EntryKind::Review(ReviewOutcome::Approved) => (Tone::Success, "Approved"),
        EntryKind::Review(ReviewOutcome::ChangesRequested) => (Tone::Danger, "Changes requested"),
        EntryKind::Review(ReviewOutcome::Commented) => (Tone::Neutral, "Reviewed"),
        EntryKind::Review(ReviewOutcome::Dismissed) => (Tone::Neutral, "Dismissed"),
    };
    Some(
        chip(colors, tone)
            .with_text_size(colors.sizes.text.caption)
            .child(label),
    )
}

impl RenderOnce for ConversationEntryElement {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = Colors::active(cx);
        let entry = &self.view.entry;
        let comment = &entry.comment;
        let ui = window.use_keyed_state(
            SharedString::from(format!("conversation-ui-{}", comment.id)),
            cx,
            |_, cx| ThreadUi::new(cx),
        );
        let (is_busy, saving_edit, problem) = {
            let state = ui.read(cx);
            (
                state.is_busy,
                state.saving_edit.clone(),
                state.problem.clone(),
            )
        };
        let link = self.host.map(|host| {
            let url = comment.url.clone();
            icon_button(
                &colors,
                SharedString::from(format!("conversation-link-{}", comment.id)),
                ButtonKind::Ghost,
                ButtonSize::Small,
                Icon::ExternalLink,
                host.open_on(),
            )
            .on_click(move |_, _, cx| open_link(&url, cx))
        });
        let block = comment_block(
            CommentBlock {
                colors,
                comment,
                kind_chip: kind_chip(&colors, entry.kind),
                being_edited: self.view.edit_draft.as_deref(),
                may_delete: entry.can_be_deleted(),
                is_delete_asked: self.view.delete_asked,
                may_hand_to_agent: false,
                may_react: self.host.is_some() && self.can_react,
                body_key: format!("conversation-{}-", comment.id),
                commented_lines: Arc::from([]),
                hidden: None,
                is_busy,
                is_saving: saving_edit.as_ref() == Some(&comment.id),
                ui: &ui,
                on: CommentCallbacks {
                    comment_edit: &self.changes.on_comment_edit,
                    delete_question: &self.changes.on_delete_question,
                    action: &self.changes.on_action,
                    hand_to_agent: &self.changes.on_hand_to_agent,
                },
            },
            window,
            cx,
        );
        card(&colors)
            .flex()
            .flex_col()
            .gap(colors.sizes.space.s2)
            .my(colors.sizes.space.s1)
            .px(colors.sizes.space.s3)
            .py(colors.sizes.space.s2)
            .font_family(colors.fonts.text)
            .child(
                div()
                    .flex()
                    .items_start()
                    .child(div().flex_1().min_w_0().child(block))
                    .children(link),
            )
            .children(is_busy.then(|| busy_line(&colors, "Working...")))
            .children(problem.map(|problem| problem_line(&colors, problem)))
    }
}

fn problem_line(colors: &Colors, problem: String) -> gpui::Div {
    div()
        .with_text_size(colors.sizes.text.body)
        .text_color(colors.danger)
        .child(SelectableText::new(
            format!("conversation-problem-{problem}"),
            problem,
        ))
}

/// The box to say something in the conversation: a Comment button until it opens.
#[derive(IntoElement)]
pub struct ConversationComposer {
    text: Option<String>,
    sending: Sending,
    on_reply_draft: OnReplyDraft,
    on_action: OnThreadAction,
}

impl ConversationComposer {
    pub fn new(
        text: Option<String>,
        sending: Sending,
        on_reply_draft: OnReplyDraft,
        on_action: OnThreadAction,
    ) -> Self {
        Self {
            text,
            sending,
            on_reply_draft,
            on_action,
        }
    }
}

impl RenderOnce for ConversationComposer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = Colors::active(cx);
        let ui = window.use_keyed_state("conversation-composer-ui", cx, |_, cx| ThreadUi::new(cx));
        let (is_busy, problem, focus) = {
            let state = ui.read(cx);
            (state.is_busy, state.problem.clone(), state.focus.clone())
        };
        let thread_id = Conversation::thread_id();
        let content = if let Some(text) = self.text.as_deref() {
            ThreadElement::reply_box(
                ReplyBox {
                    colors,
                    thread_id: &thread_id,
                    in_conversation: true,
                    can_reply_now: true,
                    can_ask_agent: false,
                    sending: self.sending,
                    is_private: false,
                    keymap: crate::app::keymap::shared_keymap(cx),
                    on_action: &self.on_action,
                    on_reply_draft: &self.on_reply_draft,
                    ui: &ui,
                    focus: &focus,
                    is_busy,
                },
                text,
            )
        } else {
            let open = Rc::clone(&self.on_reply_draft);
            div()
                .flex()
                .child(
                    icon_label_button(
                        &colors,
                        "conversation-comment",
                        ButtonKind::Secondary,
                        ButtonSize::Small,
                        Icon::Reply,
                        "Comment",
                    )
                    .on_click(move |_, window, cx| {
                        open(ReplyDraftChange::Open, cx);
                        window.focus(&focus, cx);
                    }),
                )
                .into_any_element()
        };
        div()
            .pt(colors.sizes.space.s1)
            .pb(colors.sizes.space.s6)
            .flex()
            .flex_col()
            .gap(colors.sizes.space.s2)
            .font_family(colors.fonts.text)
            .child(content)
            .when(is_busy, |column| {
                column.child(busy_line(&colors, "Posting..."))
            })
            .children(problem.map(|problem| problem_line(&colors, problem)))
    }
}
