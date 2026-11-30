use crate::app::components::palette::WithTextSize;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div, img,
    px,
};

use crate::app::avatar_pictures::AvatarPictures;
use crate::app::code_links::open_link;
use crate::app::components::overlay::popover;
use crate::viewer::{
    Audience, Command, CommentId, HandOffButton, Keymap, PlannedSend, Reaction, ReactionChange,
    ReactionCount, SendAction, SendMode, SendRole, Sending, ThreadAction, ThreadActionResult,
    ThreadComment, ThreadId, ThreadView,
};

use super::button::{ButtonKind, ButtonSize, button, chord_keys, icon_button, icon_label_button};
use super::card::card;
use super::chip::chip;
use super::comment_composer::task_button;
use super::finding_view::{finding_chips, talk};
use super::hidden_text_notice::hidden_text_notice;
use super::icon::{Icon, sized_icon};
use super::markdown_view::{MarkdownView, parsed_markdown};
use super::motion::{BOX_RISE, Edge, STATE, busy_dot, shimmer_text, slide_in, turn_to};
use super::outdated_lines::before_block;
use super::palette::{Colors, Tone};
use super::selectable_text::SelectableText;
use super::text_box::{Field, TextBox};
use super::text_input::Lines;
use super::tooltip::tooltip;

pub type OnToggle = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// Runs a thread action and calls back with how it went. The layout owns the review and the network.
pub type OnThreadAction =
    Rc<dyn Fn(ThreadAction, Box<dyn FnOnce(&ThreadActionResult, &mut App)>, &mut App)>;

/// What happened to the reply being written; the core saves it, so it survives scrolling away.
pub enum ReplyDraftChange {
    Open,
    Edit(String),
    Discard,
}

pub type OnReplyDraft = Rc<dyn Fn(ReplyDraftChange, &mut App)>;

/// Queues a failed hand-off again.
pub type OnHandOffButton = Rc<dyn Fn(HandOffButton, &mut App)>;

/// Hands one comment of someone else to the tour agent.
pub type OnHandToAgent = Rc<dyn Fn(&CommentId, &mut App)>;

/// What happened to the edit of one comment; the core keeps its text, so it survives scrolling away.
pub type OnCommentEdit = Rc<dyn Fn(&CommentId, ReplyDraftChange, &mut App)>;

/// The question before a comment is deleted; the core keeps it, so the buttons come back as they were.
pub enum DeleteQuestion {
    Ask,
    Withdraw,
}

pub type OnDeleteQuestion = Rc<dyn Fn(&CommentId, DeleteQuestion, &mut App)>;

/// What the reviewer is doing in one thread: the action under way. The reply text is the core's.
struct ThreadUi {
    /// The comment whose reaction picker is open.
    picking_reaction: Option<CommentId>,
    is_busy: bool,
    /// The comment whose new text is on its way to the host.
    saving_edit: Option<CommentId>,
    problem: Option<String>,
    focus: FocusHandle,
}

impl ThreadUi {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            picking_reaction: None,
            is_busy: false,
            saving_edit: None,
            problem: None,
            focus: cx.focus_handle(),
        }
    }
}

type OnSend = Rc<dyn Fn(SendAction, &mut App)>;

struct ReplyBox<'a> {
    colors: Colors,
    thread_id: &'a ThreadId,
    can_reply_now: bool,
    can_ask_agent: bool,
    sending: Sending,
    /// A private thread of a PR: a reply goes to the agent alone, whatever key sends it.
    is_private: bool,
    keymap: Arc<Keymap>,
    on_action: &'a OnThreadAction,
    on_reply_draft: &'a OnReplyDraft,
    ui: &'a Entity<ThreadUi>,
    focus: &'a FocusHandle,
    is_busy: bool,
}

/// One review thread as the reviewer sees it under a line, or after the code of a step.
/// Folded threads (resolved, outdated, by a bot) show one line and a toggle.
#[derive(IntoElement)]
pub struct ThreadElement {
    view: Arc<ThreadView>,
    can_reply_now: bool,
    can_ask_agent: bool,
    can_react: bool,
    sending: Sending,
    reply: Option<String>,
    /// The text of each comment being edited, as typed so far.
    edits: BTreeMap<CommentId, String>,
    on_reply_draft: OnReplyDraft,
    on_comment_edit: OnCommentEdit,
    on_delete_question: OnDeleteQuestion,
    on_toggle: OnToggle,
    on_action: OnThreadAction,
    on_hand_off_button: OnHandOffButton,
    on_hand_to_agent: OnHandToAgent,
}

/// What the review holds about one thread: what the reviewer may do and what they have typed.
pub struct ThreadDrafts {
    pub can_reply_now: bool,
    pub can_ask_agent: bool,
    /// The PR's host has reactions on comments.
    pub can_react: bool,
    /// A local review's thread: a reply is a follow-up task, and nothing of it is on a host.
    pub sending: Sending,
    pub reply: Option<String>,
    /// The text of each comment being edited, as typed so far.
    pub edits: BTreeMap<CommentId, String>,
}

/// What the reviewer's clicks and typing in a thread change.
pub struct ThreadChanges {
    pub on_reply_draft: OnReplyDraft,
    pub on_comment_edit: OnCommentEdit,
    pub on_delete_question: OnDeleteQuestion,
    pub on_toggle: OnToggle,
    pub on_action: OnThreadAction,
    pub on_hand_off_button: OnHandOffButton,
    pub on_hand_to_agent: OnHandToAgent,
}

impl ThreadElement {
    pub fn new(view: Arc<ThreadView>, drafts: ThreadDrafts, changes: ThreadChanges) -> Self {
        let ThreadDrafts {
            can_reply_now,
            can_ask_agent,
            can_react,
            sending,
            reply,
            edits,
        } = drafts;
        let ThreadChanges {
            on_reply_draft,
            on_comment_edit,
            on_delete_question,
            on_toggle,
            on_action,
            on_hand_off_button,
            on_hand_to_agent,
        } = changes;
        Self {
            view,
            can_reply_now,
            can_ask_agent,
            can_react,
            sending,
            reply,
            edits,
            on_reply_draft,
            on_comment_edit,
            on_delete_question,
            on_toggle,
            on_action,
            on_hand_off_button,
            on_hand_to_agent,
        }
    }

    /// What sets the thread apart, each in its state's tone: the AI findings it was made from, outdated,
    /// resolved, by a bot.
    fn marks(&self, colors: &Colors) -> Vec<gpui::Div> {
        let thread = &self.view.thread;
        let is_bot = thread
            .comments
            .first()
            .is_some_and(|comment| comment.is_bot);
        let from_findings = self
            .view
            .from_findings
            .iter()
            .flat_map(|used| finding_chips(colors, used.severity));
        from_findings
            .chain(
                [
                    (thread.is_outdated, Tone::Warning, "Outdated"),
                    (thread.is_resolved, Tone::Success, "Resolved"),
                    (is_bot, Tone::Neutral, "Bot"),
                    (
                        thread.is_private() && self.sending.to_host(),
                        Tone::Neutral,
                        "Not on GitHub",
                    ),
                ]
                .into_iter()
                .filter(|(is_on, _, _)| *is_on)
                .map(|(_, tone, label)| chip(colors, tone).child(label)),
            )
            .collect()
    }

    /// What was said about each finding the thread was made from before it was used: the fix asked for
    /// and the Ask why talk.
    fn finding_history(&self, colors: &Colors) -> Option<gpui::Div> {
        let told: Vec<_> = self
            .view
            .from_findings
            .iter()
            .filter(|used| used.fix.is_some() || !used.talk.is_empty())
            .collect();
        if self.view.is_folded || told.is_empty() {
            return None;
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap(colors.sizes.space.s1p5)
                .child(
                    div()
                        .with_text_size(colors.sizes.text.caption)
                        .text_color(colors.muted_text)
                        .child("Before it was used, on the AI finding:"),
                )
                .children(told.into_iter().flat_map(|used| {
                    used.fix
                        .as_ref()
                        .map(|line| {
                            div()
                                .with_text_size(colors.sizes.text.body)
                                .text_color(colors.muted_text)
                                .child(line.to_string())
                        })
                        .into_iter()
                        .chain(talk(colors, &used.id, &used.talk))
                })),
        )
    }

    fn where_it_is(&self) -> String {
        let thread = &self.view.thread;
        let lines = match (thread.is_outdated, thread.start_line, thread.line) {
            (true, _, _) => thread
                .original_line
                .map(|end| match thread.original_start_line {
                    Some(start) if start != end => format!("lines {start}-{end}"),
                    _ => format!("line {end}"),
                }),
            (false, Some(start), Some(end)) if start != end => Some(format!("lines {start}-{end}")),
            (false, _, Some(line)) if !thread.is_file_comment => Some(format!("line {line}")),
            _ => None,
        };
        match (self.view.anchor.is_some(), lines) {
            (true, _) | (false, None) => thread.path.to_string(),
            (false, Some(lines)) => format!("{}, {lines}", thread.path),
        }
    }
}

fn small_button(
    colors: &Colors,
    id: SharedString,
    kind: ButtonKind,
    icon: Icon,
    label: &'static str,
) -> gpui::Stateful<gpui::Div> {
    icon_label_button(colors, id, kind, ButtonSize::Small, icon, label)
}

fn plain_button(
    colors: &Colors,
    id: SharedString,
    kind: ButtonKind,
    label: &'static str,
) -> gpui::Stateful<gpui::Div> {
    button(colors, id, kind, ButtonSize::Small)
        .aria_label(label)
        .child(label)
}

/// A reaction: just the emoji until someone reacts, then a pill with the count, on `current`
/// when the reviewer is one of them.
fn reaction_pill(
    colors: &Colors,
    id: SharedString,
    label: String,
    count: usize,
    viewer_has_reacted: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .role(gpui::Role::Button)
        .aria_label(label.clone())
        .aria_toggled(if viewer_has_reacted {
            gpui::Toggled::True
        } else {
            gpui::Toggled::False
        })
        .flex()
        .flex_none()
        .items_center()
        .gap(colors.sizes.space.s1)
        .h(colors.sizes.control.compact)
        .min_w(px(28.))
        .px(colors.sizes.space.s1p5)
        .justify_center()
        .rounded(px(colors.radii.pill))
        .border_1()
        .cursor_pointer()
        .with_text_size(colors.sizes.text.caption)
        .font_weight(gpui::FontWeight::MEDIUM)
        .map(|pill| {
            if viewer_has_reacted {
                pill.bg(colors.current)
                    .border_color(colors.current_border)
                    .text_color(colors.accent)
                    .hover(|pill| pill.border_color(colors.accent_border))
            } else if count > 0 {
                pill.bg(colors.surface)
                    .border_color(colors.subtle_border)
                    .text_color(colors.muted_text)
                    .hover(|pill| pill.bg(colors.hover).border_color(colors.border))
            } else {
                pill.border_color(gpui::transparent_black())
                    .hover(|pill| pill.bg(colors.hover))
            }
        })
        .active(|pill| pill.bg(colors.pressed))
        .child(label)
}

/// Starts an action and shows it as under way until the host answers.
fn run_action(
    action: ThreadAction,
    ui: &Entity<ThreadUi>,
    on_action: &OnThreadAction,
    cx: &mut App,
) {
    let saving_edit = match &action {
        ThreadAction::EditComment { comment_id } => Some(comment_id.clone()),
        _ => None,
    };
    ui.update(cx, |ui, cx| {
        ui.is_busy = true;
        ui.saving_edit = saving_edit;
        ui.problem = None;
        cx.notify();
    });
    let done_ui = ui.clone();
    on_action(
        action,
        Box::new(move |result, cx| {
            done_ui.update(cx, |ui, cx| {
                ui.is_busy = false;
                ui.saving_edit = None;
                match result {
                    ThreadActionResult::Done => {}
                    ThreadActionResult::Refused(refusal) => ui.problem = Some(refusal.to_string()),
                    ThreadActionResult::Failed(reason) => ui.problem = Some(reason.clone()),
                }
                cx.notify();
            });
        }),
        cx,
    );
}

impl ThreadElement {
    /// The reactions someone gave, each with its count, then one button that opens the picker of all
    /// eight.
    fn reactions(
        colors: &Colors,
        comment: &ThreadComment,
        ui: &Entity<ThreadUi>,
        on_action: &OnThreadAction,
        cx: &App,
    ) -> AnyElement {
        let summary = comment.reaction_summary();
        let react = |reaction: Reaction, viewer_has_reacted: bool| {
            let (ui, on_action, comment_id) =
                (ui.clone(), Rc::clone(on_action), comment.id.clone());
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                ui.update(cx, |ui, cx| {
                    ui.picking_reaction = None;
                    cx.notify();
                });
                let action = ThreadAction::SetReaction {
                    comment_id: comment_id.clone(),
                    reaction,
                    change: if viewer_has_reacted {
                        ReactionChange::Remove
                    } else {
                        ReactionChange::Add
                    },
                };
                run_action(action, &ui, &on_action, cx);
            }
        };
        let counted = summary.iter().filter(|count| count.count > 0).map(
            |&ReactionCount {
                 reaction,
                 count,
                 viewer_has_reacted,
             }| {
                reaction_pill(
                    colors,
                    SharedString::from(format!("react-{}-{reaction:?}", comment.id)),
                    format!("{} {count}", reaction.emoji()),
                    count,
                    viewer_has_reacted,
                )
                .on_click(react(reaction, viewer_has_reacted))
            },
        );
        let is_picking = ui.read(cx).picking_reaction.as_ref() == Some(&comment.id);
        let toggle_picker = {
            let (ui, comment_id) = (ui.clone(), comment.id.clone());
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                ui.update(cx, |ui, cx| {
                    ui.picking_reaction = if ui.picking_reaction.as_ref() == Some(&comment_id) {
                        None
                    } else {
                        Some(comment_id.clone())
                    };
                    cx.notify();
                });
            }
        };
        let add = icon_button(
            colors,
            SharedString::from(format!("react-add-{}", comment.id)),
            if is_picking {
                ButtonKind::Pressed
            } else {
                ButtonKind::Ghost
            },
            ButtonSize::Small,
            Icon::SmilePlus,
            "Add a reaction",
        )
        .h(colors.sizes.control.compact)
        .w(px(28.))
        .on_click(toggle_picker);
        let picker = is_picking.then(|| {
            let close_ui = ui.clone();
            popover(
                div()
                    .id(SharedString::from(format!("react-picker-{}", comment.id)))
                    .mt(px(28.))
                    .p(colors.sizes.space.s1)
                    .flex()
                    .gap(colors.sizes.space.s0p5)
                    .bg(colors.overlay)
                    .border_1()
                    .border_color(colors.border)
                    .rounded(px(colors.radii.card))
                    .shadow(colors.overlay_shadow())
                    .on_mouse_down_out(move |_, _, cx| {
                        close_ui.update(cx, |ui, cx| {
                            ui.picking_reaction = None;
                            cx.notify();
                        });
                    })
                    .children(summary.iter().map(|count| {
                        reaction_pill(
                            colors,
                            SharedString::from(format!(
                                "react-pick-{}-{:?}",
                                comment.id, count.reaction
                            )),
                            count.reaction.emoji().to_owned(),
                            0,
                            count.viewer_has_reacted,
                        )
                        .h(colors.sizes.control.row)
                        .min_w(px(32.))
                        .on_click(react(count.reaction, count.viewer_has_reacted))
                    })),
            )
            .with_priority(1)
        });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(colors.sizes.space.s0p5)
            .children(counted)
            .child(div().relative().child(add).children(picker))
            .into_any_element()
    }

    fn reply_box(
        ReplyBox {
            colors,
            thread_id,
            can_reply_now,
            can_ask_agent,
            sending,
            is_private,
            keymap,
            on_action,
            on_reply_draft,
            ui,
            focus,
            is_busy,
        }: ReplyBox,
        reply: &str,
    ) -> AnyElement {
        let thread_id = thread_id.clone();
        let mut offered = vec![SendAction::AddToReview];
        if sending.to_host() {
            if can_reply_now {
                offered.push(SendAction::CommentNow);
            }
            if can_ask_agent {
                offered.push(SendAction::CommentAndAskAgent);
                if can_reply_now {
                    offered.push(SendAction::CommentAndAskAgentNow);
                }
            }
        } else if sending.tasks().len() > 1 {
            offered.push(SendAction::CommentNow);
        }
        let act: OnSend = {
            let (ui, on_action, thread_id) = (ui.clone(), Rc::clone(on_action), thread_id.clone());
            Rc::new(move |action, cx| {
                let (mode, audience) = match action {
                    _ if is_private => (SendMode::SendNow, Audience::Agent),
                    SendAction::AddToReview | SendAction::SuggestChange => {
                        match sending.tasks().first() {
                            Some(&task) => (task, Audience::Agent),
                            None => (SendMode::AddToReview, Audience::Author),
                        }
                    }
                    SendAction::CommentNow => match sending.tasks().get(1) {
                        Some(&task) => (task, Audience::Agent),
                        None => (SendMode::CommentNow, Audience::Author),
                    },
                    SendAction::CommentAndAskAgent => (SendMode::AddToReview, Audience::Agent),
                    SendAction::CommentAndAskAgentNow => (SendMode::CommentNow, Audience::Agent),
                    SendAction::AskAgent => (SendMode::SendNow, Audience::Agent),
                };
                send_reply(&ui, &on_action, &thread_id, mode, audience, cx);
            })
        };
        let text = if is_busy {
            div().child(reply.to_owned()).into_any_element()
        } else {
            let on_edit = Rc::clone(on_reply_draft);
            let on_cancel = Rc::clone(on_reply_draft);
            let typed = |pressed: SendAction| {
                let runs = keymap.send_key_runs(pressed, &offered);
                let act = Rc::clone(&act);
                (runs.is_some(), move |_: &mut Window, cx: &mut App| {
                    act(runs.unwrap_or(pressed), cx);
                })
            };
            let (submits, on_submit) = typed(SendAction::AddToReview);
            let (asks, on_ask) = typed(SendAction::CommentAndAskAgent);
            let (posts, on_post) = typed(SendAction::CommentNow);
            let (asks_now, on_ask_now) = typed(SendAction::CommentAndAskAgentNow);
            TextBox::new(
                SharedString::from(format!("reply-text-{thread_id}")),
                focus,
                reply,
                Lines::Multi,
            )
            .label("Reply")
            .on_edit(move |text, _, cx| on_edit(ReplyDraftChange::Edit(text), cx))
            .on_submit(move |window, cx| {
                if submits {
                    on_submit(window, cx);
                }
            })
            .on_submit_and_ask_agent(asks, on_ask)
            .on_submit_now(posts, on_post)
            .on_submit_and_ask_agent_now(asks_now, on_ask_now)
            .on_cancel(move |_, cx| on_cancel(ReplyDraftChange::Discard, cx))
            .into_any_element()
        };
        let id = thread_id;
        let cancel = (!is_busy).then(|| {
            icon_button(
                &colors,
                SharedString::from(format!("reply-cancel-{id}")),
                ButtonKind::Ghost,
                ButtonSize::Small,
                Icon::Close,
                "Cancel the reply",
            )
            .on_click({
                let on_reply_draft = Rc::clone(on_reply_draft);
                move |_, _, cx| on_reply_draft(ReplyDraftChange::Discard, cx)
            })
        });
        let send_buttons = (!is_busy).then(|| {
            let plan = if is_private {
                vec![PlannedSend {
                    action: SendAction::AskAgent,
                    role: SendRole::Primary,
                    chord: keymap.first_chord(Command::from(keymap.send_choice().primary())),
                }]
            } else {
                keymap.send_plan(&offered)
            };
            let buttons = plan.into_iter().map(|planned| {
                let kind = match planned.role {
                    SendRole::Primary => ButtonKind::Primary,
                    SendRole::Secondary | SendRole::Other => ButtonKind::Secondary,
                };
                let action = planned.action;
                let act = Rc::clone(&act);
                let task = |index: usize| sending.tasks().get(index).copied().map(task_button);
                let (name, icon, label) = match (action, sending.to_host()) {
                    (SendAction::AddToReview | SendAction::SuggestChange, false) => {
                        let (icon, label) = task(0).unzip();
                        ("task-0", icon, label.unwrap_or("Add"))
                    }
                    (SendAction::CommentNow, false) => {
                        let (icon, label) = task(1).unzip();
                        ("task-1", icon, label.unwrap_or("Send"))
                    }
                    (SendAction::AddToReview | SendAction::SuggestChange, true) => {
                        ("add", None, "Add to review")
                    }
                    (SendAction::CommentNow, true) => ("now", None, "Reply now"),
                    (SendAction::CommentAndAskAgent, _) => ("ask", Some(Icon::Sparkles), "Comment and ask agent"),
                    (SendAction::CommentAndAskAgentNow, _) => ("ask-now", Some(Icon::Zap), "Comment and ask agent now"),
                    (SendAction::AskAgent, _) => ("ask-agent", Some(Icon::Terminal), "Ask agent"),
                };
                let id = SharedString::from(format!("reply-{name}-{id}"));
                let base = match icon {
                    Some(icon) => small_button(&colors, id, kind, icon, label),
                    None => plain_button(&colors, id, kind, label),
                };
                base.child(chord_keys(&colors, kind, planned.chord))
                    .when(action == SendAction::CommentAndAskAgent, |button| {
                        button.tooltip(tooltip(|_| {
                            "Comment and ask agent: adds the reply to the review and hands it to your agent".into()
                        }))
                    })
                    .when(action == SendAction::CommentAndAskAgentNow, |button| {
                        button.tooltip(tooltip(|_| "Comment and ask agent now: posts the reply at once and hands it to your agent".into()))
                    })
                    .when(action == SendAction::AskAgent, |button| {
                        button.tooltip(tooltip(|_| {
                            "Ask agent: only your agent sees this, nothing goes to GitHub".into()
                        }))
                    })
                    .on_click(move |_, _, cx| act(action, cx))
            });
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(colors.sizes.space.s2)
                .children(buttons)
        });
        slide_in(
            div()
                .flex()
                .flex_col()
                .gap(colors.sizes.space.s2)
                .child(
                    div()
                        .relative()
                        .child(
                            Field::new(focus)
                                .pl(colors.sizes.space.s2)
                                .pr(colors.sizes.space.s8)
                                .py(colors.sizes.space.s1p5)
                                .min_h(px(56.))
                                .child(text),
                        )
                        .children(cancel.map(|cancel| {
                            div().absolute().top(px(4.)).right(px(4.)).child(cancel)
                        })),
                )
                .children(send_buttons),
            SharedString::from(format!("reply-box-{id}")),
            STATE,
            Edge::Bottom,
            BOX_RISE,
        )
        .into_any_element()
    }
}

struct DeleteControl<'a> {
    colors: Colors,
    comment_id: &'a CommentId,
    is_asked: bool,
    on_question: &'a OnDeleteQuestion,
    on_action: &'a OnThreadAction,
    ui: &'a Entity<ThreadUi>,
    is_busy: bool,
}

impl ThreadElement {
    /// The trash button, which turns into the question "Delete? Yes No" once clicked. Nothing
    /// shows while a deletion is on its way.
    fn delete_control(
        DeleteControl {
            colors,
            comment_id,
            is_asked,
            on_question,
            on_action,
            ui,
            is_busy,
        }: DeleteControl,
    ) -> Option<gpui::Div> {
        if is_busy {
            return None;
        }
        let colors = &colors;
        if !is_asked {
            let (comment_id, on_question) = (comment_id.clone(), Rc::clone(on_question));
            return Some(
                div().child(
                    icon_button(
                        colors,
                        SharedString::from(format!("delete-{comment_id}")),
                        ButtonKind::Ghost,
                        ButtonSize::Small,
                        Icon::Trash,
                        "Delete your comment",
                    )
                    .on_click(move |_, _, cx| {
                        on_question(&comment_id, DeleteQuestion::Ask, cx);
                    }),
                ),
            );
        }
        let (yes_ui, yes_on_action, yes_id) =
            (ui.clone(), Rc::clone(on_action), comment_id.clone());
        let (no_id, no_question) = (comment_id.clone(), Rc::clone(on_question));
        Some(
            div()
                .flex()
                .items_center()
                .gap(colors.sizes.space.s1)
                .child(
                    div()
                        .with_text_size(colors.sizes.text.body)
                        .text_color(colors.muted_text)
                        .child("Delete?"),
                )
                .child(
                    plain_button(
                        colors,
                        SharedString::from(format!("delete-yes-{comment_id}")),
                        ButtonKind::Danger,
                        "Yes",
                    )
                    .on_click(move |_, _, cx| {
                        let action = ThreadAction::DeleteComment {
                            comment_id: yes_id.clone(),
                        };
                        run_action(action, &yes_ui, &yes_on_action, cx);
                    }),
                )
                .child(
                    plain_button(
                        colors,
                        SharedString::from(format!("delete-no-{comment_id}")),
                        ButtonKind::Ghost,
                        "No",
                    )
                    .on_click(move |_, _, cx| no_question(&no_id, DeleteQuestion::Withdraw, cx)),
                ),
        )
    }
}

/// Where a comment's new text is written, in place of the comment.
struct EditBox<'a> {
    colors: Colors,
    comment_id: &'a CommentId,
    on_action: &'a OnThreadAction,
    on_comment_edit: &'a OnCommentEdit,
    ui: &'a Entity<ThreadUi>,
    focus: &'a FocusHandle,
    is_saving: bool,
}

impl ThreadElement {
    fn edit_box(
        EditBox {
            colors,
            comment_id,
            on_action,
            on_comment_edit,
            ui,
            focus,
            is_saving,
        }: EditBox,
        text: &str,
    ) -> AnyElement {
        let save = {
            let (ui, on_action, comment_id) =
                (ui.clone(), Rc::clone(on_action), comment_id.clone());
            move |cx: &mut App| {
                let action = ThreadAction::EditComment {
                    comment_id: comment_id.clone(),
                };
                run_action(action, &ui, &on_action, cx);
            }
        };
        let body = if is_saving {
            div().child(text.to_owned()).into_any_element()
        } else {
            let (on_edit, on_cancel, submit) = (
                Rc::clone(on_comment_edit),
                Rc::clone(on_comment_edit),
                save.clone(),
            );
            let (edited_id, cancelled_id) = (comment_id.clone(), comment_id.clone());
            TextBox::new(
                SharedString::from(format!("edit-text-{comment_id}")),
                focus,
                text,
                Lines::Multi,
            )
            .label("Edit comment")
            .on_edit(move |text, _, cx| on_edit(&edited_id, ReplyDraftChange::Edit(text), cx))
            .on_submit(move |_, cx| submit(cx))
            .on_cancel(move |_, cx| on_cancel(&cancelled_id, ReplyDraftChange::Discard, cx))
            .into_any_element()
        };
        let buttons = (!is_saving).then(|| {
            let on_comment_edit = Rc::clone(on_comment_edit);
            let cancelled_id = comment_id.clone();
            div()
                .flex()
                .flex_wrap()
                .gap(colors.sizes.space.s2)
                .child(
                    button(
                        &colors,
                        SharedString::from(format!("edit-save-{comment_id}")),
                        ButtonKind::Primary,
                        ButtonSize::Small,
                    )
                    .child("Save")
                    .aria_label("Save")
                    .on_click(move |_, _, cx| save(cx)),
                )
                .child(
                    button(
                        &colors,
                        SharedString::from(format!("edit-cancel-{comment_id}")),
                        ButtonKind::Ghost,
                        ButtonSize::Small,
                    )
                    .child("Cancel")
                    .aria_label("Cancel")
                    .on_click(move |_, _, cx| {
                        on_comment_edit(&cancelled_id, ReplyDraftChange::Discard, cx);
                    }),
                )
        });
        slide_in(
            div()
                .flex()
                .flex_col()
                .gap(colors.sizes.space.s2)
                .child(
                    Field::new(focus)
                        .px(colors.sizes.space.s2)
                        .py(colors.sizes.space.s1p5)
                        .min_h(px(56.))
                        .child(body),
                )
                .children(is_saving.then(|| busy_line(&colors, "Saving…")))
                .children(buttons),
            SharedString::from(format!("edit-box-{comment_id}")),
            STATE,
            Edge::Bottom,
            BOX_RISE,
        )
        .into_any_element()
    }
}

fn avatar(colors: &Colors, comment: &ThreadComment, cx: &mut App) -> AnyElement {
    author_avatar(
        colors,
        &comment.author,
        comment.avatar_url.as_deref(),
        comment.is_by_agent(),
        cx,
    )
}

/// The mark of whoever wrote a comment, as a thread draws it and as the comments list does. An agent's
/// comment shows the agent's mark with the person it works for small at its corner.
pub fn author_avatar(
    colors: &Colors,
    login: &str,
    avatar_url: Option<&str>,
    is_by_agent: bool,
    cx: &mut App,
) -> AnyElement {
    if !is_by_agent {
        return avatar_circle(colors, login, avatar_url, AVATAR_SIZE, cx);
    }
    let agent = div()
        .size_full()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(colors.primary_fill())
        .child(sized_icon(Icon::Sparkles, colors.on_accent_fill, px(12.)));
    let person = div()
        .absolute()
        .right(px(-3.))
        .bottom(px(-3.))
        .p(px(1.))
        .rounded_full()
        .bg(colors.surface)
        .child(avatar_circle(
            colors,
            login,
            avatar_url,
            AGENT_PERSON_SIZE,
            cx,
        ));
    div()
        .flex_none()
        .relative()
        .size(px(AVATAR_SIZE))
        .child(agent)
        .child(person)
        .into_any_element()
}

/// A person's picture as a circle, or their first letter in one while it downloads or when it cannot.
pub fn avatar_circle(
    colors: &Colors,
    login: &str,
    avatar_url: Option<&str>,
    size: f32,
    cx: &mut App,
) -> AnyElement {
    let circle = div()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .overflow_hidden();
    let picture = avatar_url.and_then(|url| AvatarPictures::picture(url, cx));
    match picture {
        Some(picture) => circle
            .child(img(picture).size_full().rounded_full())
            .into_any_element(),
        None => circle
            .flex()
            .items_center()
            .justify_center()
            .bg(colors.subtle_border)
            .with_text_size(colors.sizes.text.caption)
            .text_color(colors.muted_text)
            .child(
                login
                    .chars()
                    .next()
                    .map_or_default(|first| first.to_uppercase().collect::<String>()),
            )
            .into_any_element(),
    }
}

const AVATAR_SIZE: f32 = 20.;
const AGENT_PERSON_SIZE: f32 = 10.;

/// A line that says the thread is waiting on the host, with the dot that breathes while it waits.
fn busy_line(colors: &Colors, text: &'static str) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(colors.sizes.space.s2)
        .with_text_size(colors.sizes.text.body)
        .text_color(colors.muted_text)
        .child(busy_dot(colors, "thread-busy-dot"))
        .child(text)
}

fn send_reply(
    ui: &Entity<ThreadUi>,
    on_action: &OnThreadAction,
    thread_id: &ThreadId,
    mode: SendMode,
    audience: Audience,
    cx: &mut App,
) {
    let action = ThreadAction::Reply {
        thread_id: thread_id.clone(),
        mode,
        audience,
    };
    run_action(action, ui, on_action, cx);
}

impl RenderOnce for ThreadElement {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = Colors::active(cx);
        let id = self.view.thread.id.clone();
        let ui = window.use_keyed_state(
            SharedString::from(format!("thread-ui-{id}")),
            cx,
            |_, cx| ThreadUi::new(cx),
        );
        let reaction_on_action = Rc::clone(&self.on_action);
        let comment_count = self.view.thread.comments.len();
        let first_author = self
            .view
            .thread
            .comments
            .first()
            .map_or_default(ThreadComment::shown_author);
        let marks = self.marks(&colors);
        let finding_history = self.finding_history(&colors);
        let summary = format!(
            "{}{} · {first_author} · {comment_count} comment{}",
            if marks.is_empty() { "Thread · " } else { "" },
            self.where_it_is(),
            if comment_count == 1 { "" } else { "s" }
        );
        let toggle = div()
            .id(SharedString::from(format!("thread-toggle-{id}")))
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(colors.sizes.space.s2)
            .cursor_pointer()
            .with_text_size(colors.sizes.text.body)
            .text_color(colors.muted_text)
            .hover(|toggle| toggle.text_color(colors.text))
            .role(gpui::Role::Button)
            .aria_label("Show or hide this thread")
            .on_click(self.on_toggle)
            .child(turn_to(
                sized_icon(Icon::ChevronRight, colors.muted_text, px(12.)),
                "thread-chevron",
                !self.view.is_folded,
                1.,
            ))
            .children(marks)
            .child(div().min_w_0().truncate().child(summary));
        let host = self.sending.host();
        let on_host = host.is_some();
        let conversation_link =
            self.view
                .thread
                .comments
                .first()
                .zip(host)
                .map(|(comment, host)| {
                    let url = comment.url.clone();
                    icon_button(
                        &colors,
                        SharedString::from(format!("thread-link-{id}")),
                        ButtonKind::Ghost,
                        ButtonSize::Small,
                        Icon::ExternalLink,
                        host.open_on(),
                    )
                    .on_click(move |_, _, cx| open_link(&url, cx))
                });
        let (is_busy, saving_edit, problem, focus) = {
            let state = ui.read(cx);
            (
                state.is_busy,
                state.saving_edit.clone(),
                state.problem.clone(),
                state.focus.clone(),
            )
        };
        let comments = (!self.view.is_folded).then(|| {
            div().flex().flex_col().gap(colors.sizes.space.s3).children(
                self.view
                    .thread
                    .comments
                    .iter()
                    .enumerate()
                    .map(|(index, comment)| {
                        let being_edited = self.edits.get(&comment.id);
                        let header = div()
                            .flex()
                            .items_center()
                            .gap(colors.sizes.space.s2)
                            .child(avatar(&colors, comment, cx))
                            .child(
                                div()
                                    .with_text_size(colors.sizes.text.body)
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .when(comment.is_by_agent(), |name| {
                                        name.text_color(colors.accent)
                                    })
                                    .child(comment.shown_author()),
                            )
                            .children((comment.by_viewer && being_edited.is_none()).then(|| {
                                let (on_comment_edit, comment_id) =
                                    (Rc::clone(&self.on_comment_edit), comment.id.clone());
                                let edit_focus = window.use_keyed_state(
                                    SharedString::from(format!("edit-focus-{}", comment.id)),
                                    cx,
                                    |_, cx| cx.focus_handle(),
                                );
                                icon_button(
                                    &colors,
                                    SharedString::from(format!("edit-{}", comment.id)),
                                    ButtonKind::Ghost,
                                    ButtonSize::Small,
                                    Icon::Pencil,
                                    "Edit your comment",
                                )
                                .on_click(move |_, window, cx| {
                                    on_comment_edit(&comment_id, ReplyDraftChange::Open, cx);
                                    let handle = edit_focus.read(cx).clone();
                                    window.focus(&handle, cx);
                                })
                            }))
                            .children(
                                (comment.by_viewer && being_edited.is_none())
                                    .then(|| {
                                        Self::delete_control(DeleteControl {
                                            colors,
                                            comment_id: &comment.id,
                                            is_asked: self.view.delete_asked.as_ref()
                                                == Some(&comment.id),
                                            on_question: &self.on_delete_question,
                                            on_action: &self.on_action,
                                            ui: &ui,
                                            is_busy,
                                        })
                                    })
                                    .flatten(),
                            )
                            .children(
                                (self.can_ask_agent
                                    && self.view.can_hand_to_agent.contains(&comment.id))
                                .then(|| {
                                    let (on_hand_to_agent, comment_id) =
                                        (Rc::clone(&self.on_hand_to_agent), comment.id.clone());
                                    small_button(
                                        &colors,
                                        SharedString::from(format!("hand-to-agent-{}", comment.id)),
                                        ButtonKind::Ghost,
                                        Icon::Sparkles,
                                        "Hand to agent",
                                    )
                                    .tooltip(tooltip(|_| {
                                        "Your agent handles this comment: it makes the change or answers on the thread. Text the PR's page hides is left out."
                                            .into()
                                    }))
                                    .on_click(move |_, _, cx| on_hand_to_agent(&comment_id, cx))
                                }),
                            )
                            .when(on_host && self.can_react, |row| {
                                row.child(Self::reactions(
                                    &colors,
                                    comment,
                                    &ui,
                                    &reaction_on_action,
                                    cx,
                                ))
                            });
                        let content = match being_edited {
                            Some(text) => {
                                let edit_focus = window
                                    .use_keyed_state(
                                        SharedString::from(format!("edit-focus-{}", comment.id)),
                                        cx,
                                        |_, cx| cx.focus_handle(),
                                    )
                                    .read(cx)
                                    .clone();
                                Self::edit_box(
                                    EditBox {
                                        colors,
                                        comment_id: &comment.id,
                                        on_action: &self.on_action,
                                        on_comment_edit: &self.on_comment_edit,
                                        ui: &ui,
                                        focus: &edit_focus,
                                        is_saving: saving_edit.as_ref() == Some(&comment.id),
                                    },
                                    text,
                                )
                            }
                            None => MarkdownView::new(
                                format!("thread-{id}-{index}"),
                                parsed_markdown(comment.shown_body()),
                            )
                            .on_lines(Arc::clone(&self.view.commented_lines))
                            .into_any_element(),
                        };
                        let hidden_notice = self.view.hidden_text.get(&comment.id).and_then(|hidden| {
                            hidden_text_notice(
                                &colors,
                                SharedString::from(format!("hidden-text-{}", comment.id)),
                                hidden,
                            )
                        });
                        div()
                            .flex()
                            .flex_col()
                            .gap(colors.sizes.space.s1)
                            .child(header)
                            .children(hidden_notice.map(|notice| div().pl(colors.sizes.space.s4).child(notice)))
                            .child(div().pl(colors.sizes.space.s4).child(content))
                    }),
            )
        });
        let is_private = self.view.thread.is_private() && self.sending.to_host();
        let reply = self.reply.clone();
        let on_reply_draft = Rc::clone(&self.on_reply_draft);
        let (can_reply_now, can_ask_agent, sending, on_action) = (
            self.can_reply_now,
            self.can_ask_agent,
            self.sending,
            Rc::clone(&self.on_action),
        );
        let resolve = (!self.view.is_folded).then(|| {
            let thread = &self.view.thread;
            let resolve_action = if thread.is_resolved {
                ThreadAction::Unresolve {
                    thread_id: id.clone(),
                }
            } else {
                ThreadAction::Resolve {
                    thread_id: id.clone(),
                }
            };
            let (resolve_icon, resolve_label) = if thread.is_resolved {
                (Icon::RotateCcw, "Unresolve")
            } else {
                (Icon::CircleCheck, "Resolve")
            };
            let (resolve_ui, resolve_on_action) = (ui.clone(), Rc::clone(&on_action));
            small_button(
                &colors,
                SharedString::from(format!("resolve-{id}")),
                ButtonKind::Ghost,
                resolve_icon,
                resolve_label,
            )
            .when(is_busy, |button| button.opacity(0.5))
            .on_click(move |_, _, cx| {
                run_action(resolve_action.clone(), &resolve_ui, &resolve_on_action, cx);
            })
        });
        let actions = (!self.view.is_folded).then(|| {
            let open_reply = Rc::clone(&on_reply_draft);
            let reply_focus = focus.clone();
            let is_replying = reply.is_some();
            let reply_button = (!is_replying).then(|| {
                small_button(
                    &colors,
                    SharedString::from(format!("reply-{id}")),
                    ButtonKind::Secondary,
                    Icon::Reply,
                    "Reply",
                )
                .when(is_busy, |button| button.opacity(0.5))
                .on_click(move |_, window, cx| {
                    open_reply(ReplyDraftChange::Open, cx);
                    window.focus(&reply_focus, cx);
                })
            });
            div()
                .flex()
                .flex_col()
                .gap(colors.sizes.space.s2)
                .children(reply.as_deref().map(|text| {
                    Self::reply_box(
                        ReplyBox {
                            colors,
                            thread_id: &id,
                            can_reply_now,
                            can_ask_agent,
                            sending,
                            is_private,
                            keymap: crate::app::keymap::shared_keymap(cx),
                            on_action: &on_action,
                            on_reply_draft: &on_reply_draft,
                            ui: &ui,
                            focus: &focus,
                            is_busy,
                        },
                        text,
                    )
                }))
                .children(reply_button.map(|button| div().flex().child(button)))
                .children(is_busy.then(|| busy_line(&colors, "Working...")))
                .children(problem.map(|problem| {
                    div()
                        .with_text_size(colors.sizes.text.body)
                        .text_color(colors.danger)
                        .child(SelectableText::new(
                            format!("thread-problem-{problem}"),
                            problem,
                        ))
                }))
        });
        card(&colors)
            .flex()
            .flex_col()
            .gap(colors.sizes.space.s3)
            .m(colors.sizes.space.s2)
            .px(colors.sizes.space.s3)
            .py(colors.sizes.space.s2)
            .font_family(*super::palette::TEXT_FONT)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(colors.sizes.space.s3)
                    .child(toggle)
                    .children(resolve)
                    .children(conversation_link),
            )
            .children(
                (!self.view.is_folded)
                    .then(|| self.view.followed.as_ref())
                    .flatten()
                    .filter(|followed| followed.were_changed)
                    .map(|followed| {
                        before_block(&colors, "When commented, the lines were:", &followed.before)
                    }),
            )
            .children(finding_history)
            .children(comments)
            .children(self.view.hand_off_line.as_ref().map(|line| {
                let button = self.view.hand_off_button.map(|button| {
                    let on_press = Rc::clone(&self.on_hand_off_button);
                    let icon = match button {
                        HandOffButton::TryAgain(_) => Icon::Refresh,
                        HandOffButton::SendAnyway(_) => Icon::Send,
                    };
                    small_button(
                        &colors,
                        SharedString::from(format!("hand-off-button-{id}")),
                        ButtonKind::Secondary,
                        icon,
                        button.label(),
                    )
                    .on_click(move |_, _, cx| on_press(button, cx))
                });
                div()
                    .flex()
                    .items_center()
                    .gap(colors.sizes.space.s2)
                    .with_text_size(colors.sizes.text.body)
                    .text_color(match self.view.hand_off_button {
                        Some(HandOffButton::TryAgain(_)) => colors.danger,
                        Some(HandOffButton::SendAnyway(_)) => colors.text,
                        None => colors.muted_text,
                    })
                    .child(if self.view.agent_is_working {
                        shimmer_text(
                            SharedString::from(Arc::clone(line)),
                            colors.muted_text,
                            colors.text,
                            SharedString::from(format!("hand-off-working-{id}")),
                        )
                        .into_any_element()
                    } else {
                        SharedString::from(Arc::clone(line)).into_any_element()
                    })
                    .children(button)
            }))
            .children(actions)
    }
}
