//! Picking an agent by hand, for when the one the app found is not the right one: every Claude
//! terminal with where it works and which agent it is now, a button that shows it and one that makes
//! it the tour agent or the review agent.

use crate::app::components::palette::WithTextSize;
use std::time::Instant;

use gpui::{
    AnyElement, Context, EventEmitter, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, ParentElement, Render, Rgba, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::viewer::{
    AgentChoice, AgentRole, AgentStatus, ChoiceMarks, ListCursor, Presence, ScrolledLine,
    ScrolledList, SearchQuery, TerminalId,
};

use super::button::{ButtonKind, ButtonSize, icon_button, icon_label_button};
use super::chip::chip;
use super::icon::{Icon, sized_icon};
use super::key_cap::{KeyLabel, key_hint};
use super::matched_text::matched_text;
use super::motion::OVERLAY;
use super::overlay::{
    close_presence, modal_layer_for, overlay_panel, picker_footer, picker_row_at, rise_for,
    touching_places,
};
use super::palette::{Colors, Tone};
use super::scrolled_list::ScrolledRows;
use super::search_row::search_row;
use super::selectable_text::SelectableText;
use super::sidebar_row::RowPlace;
use super::text_box::TextBox;
use super::text_input::Lines;

pub enum AgentPickerEvent {
    Use {
        terminal: TerminalId,
        role: AgentRole,
    },
    Show(TerminalId),
}

/// The terminals as herdr listed them when the picker opened.
enum Listed {
    Looking,
    Found(Vec<AgentChoice>),
    Failed(String),
}

pub struct AgentPicker {
    presence: Presence,
    focus: FocusHandle,
    owner_focus: FocusHandle,
    listed: Listed,
    /// The agent the picked terminal becomes.
    role: AgentRole,
    /// Says what that agent is for: "this PR's tour agent", "this review's AI review agent".
    of_what: SharedString,
    query: String,
    /// The terminals the query keeps, one row each.
    shown: Vec<AgentChoice>,
    /// What the query matched in each of `shown`, in the same order.
    marks: Vec<ChoiceMarks>,
    selected: usize,
    scrolled: ScrolledRows,
}

/// A row holds three lines: the agent and its marks, where it works, its folder.
const ROW_HEIGHT: f32 = 76.;
/// How many rows tall the list is at most.
const VISIBLE_ROWS: f32 = 6.;

impl EventEmitter<AgentPickerEvent> for AgentPicker {}

impl AgentPicker {
    pub const KEY_CONTEXT: &str = "AgentPicker";

    pub fn new(owner_focus: FocusHandle, cx: &mut Context<Self>) -> Self {
        Self {
            presence: Presence::lasting(OVERLAY),
            focus: cx.focus_handle(),
            owner_focus,
            listed: Listed::Looking,
            role: AgentRole::Tour,
            of_what: SharedString::default(),
            query: String::new(),
            shown: Vec::new(),
            marks: Vec::new(),
            selected: 0,
            scrolled: ScrolledRows::default(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_open()
    }

    /// Opens on "looking", with the search box taking the keys; `listed` gives the terminals once
    /// herdr answers.
    pub fn open(
        &mut self,
        role: AgentRole,
        of_what: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.role = role;
        self.of_what = of_what;
        self.listed = Listed::Looking;
        self.query.clear();
        self.choices_changed();
        self.presence.open(Instant::now());
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub fn listed(&mut self, choices: Result<Vec<AgentChoice>, String>, cx: &mut Context<Self>) {
        self.listed = match choices {
            Ok(choices) => Listed::Found(choices),
            Err(reason) => Listed::Failed(reason),
        };
        self.choices_changed();
        cx.notify();
    }

    /// The terminals the query keeps, the first selected.
    fn choices_changed(&mut self) {
        self.shown = match &self.listed {
            Listed::Found(choices) => AgentChoice::ranked(choices.clone(), &self.query),
            Listed::Looking | Listed::Failed(_) => Vec::new(),
        };
        let query = SearchQuery::new(&self.query);
        self.marks = self
            .shown
            .iter()
            .map(|choice| choice.matched_by(&query))
            .collect();
        self.selected = 0;
        self.scrolled.set_lines(ScrolledList::new(
            self.shown.iter().map(|_| ScrolledLine::Row(ROW_HEIGHT)),
            ROW_HEIGHT * VISIBLE_ROWS,
        ));
        self.scrolled.scroll_to_top();
    }

    fn select(&mut self, cursor: ListCursor) {
        self.selected = cursor.at();
        self.scrolled.reveal(self.selected);
    }

    fn cursor(&self) -> ListCursor {
        ListCursor::on(self.selected, self.shown.len())
    }

    /// Makes the selected terminal the agent, unless it is already.
    fn use_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(choice) = self.shown.get(self.selected) else {
            return;
        };
        if choice.is_agent_as(self.role) {
            return;
        }
        cx.emit(AgentPickerEvent::Use {
            terminal: choice.terminal.clone(),
            role: self.role,
        });
        self.close(window, cx);
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.presence.is_open() {
            return;
        }
        close_presence(self, cx, |this| &mut this.presence);
        window.focus(&self.owner_focus, cx);
        cx.notify();
    }

    /// Three terminals as herdr might list them while the reviewer's agent is in another clone.
    #[cfg(feature = "snapshots")]
    pub fn stage_sample(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::review_subject::BranchName;
        let choice =
            |terminal: &str, space: &str, branch: &str, status, marks: (bool, bool, bool)| {
                AgentChoice {
                    terminal: TerminalId::new(terminal),
                    space: space.to_owned(),
                    folder: format!("/Users/you/Code/{space}").into(),
                    repo: "ekvedaras/guided-review".parse().ok(),
                    branch: BranchName::new(branch).ok(),
                    status,
                    is_tour_agent: marks.0,
                    is_review_agent: marks.1,
                    works_on_the_code: marks.2,
                    started_by_app: false,
                }
            };
        self.open(AgentRole::Tour, "this PR's tour agent".into(), window, cx);
        self.listed(
            Ok(vec![
                choice(
                    "t3",
                    "guided-review",
                    "main",
                    AgentStatus::Working,
                    (true, false, false),
                ),
                choice(
                    "t7",
                    "claude-a",
                    "files-list",
                    AgentStatus::Idle,
                    (false, true, true),
                ),
                choice(
                    "t9",
                    "claude-b",
                    "settings-pages",
                    AgentStatus::WaitingForYou,
                    (false, false, false),
                ),
            ]),
            cx,
        );
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => self.close(window, cx),
            "down" => self.select(self.cursor().down()),
            "up" => self.select(self.cursor().up()),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn query_box(&self, cx: &mut Context<Self>) -> TextBox {
        let (on_edit, on_submit, on_cancel) = (cx.entity(), cx.entity(), cx.entity());
        TextBox::new(
            "agent-picker-query",
            &self.focus,
            &self.query,
            Lines::Single,
        )
        .label("Search the agents")
        .on_edit(move |query, _, cx| {
            on_edit.update(cx, |this, cx| {
                this.query = query;
                this.choices_changed();
                cx.notify();
            });
        })
        .on_submit(move |window, cx| {
            on_submit.update(cx, |this, cx| this.use_selected(window, cx));
        })
        .on_cancel(move |window, cx| on_cancel.update(cx, |this, cx| this.close(window, cx)))
    }

    /// What line `at` of the list draws.
    fn line(&self, at: usize, cx: &mut Context<Self>) -> AnyElement {
        let colors = Colors::active(cx);
        let Some(choice) = self.shown.get(at) else {
            return div().into_any_element();
        };
        let place = touching_places(
            at,
            at.checked_sub(1),
            (at + 1 < self.shown.len()).then_some(at + 1),
            self.selected,
            self.scrolled.hovered_line(),
        );
        self.choice_row(&colors, at, choice, place, cx)
            .into_any_element()
    }

    fn choice_row(
        &self,
        colors: &Colors,
        at: usize,
        choice: &AgentChoice,
        place: (RowPlace, Option<RowPlace>),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let terminal = choice.terminal.clone();
        let where_it_works = choice.checkout_label();
        let marks = self.marks.get(at).cloned().unwrap_or_default();
        let picked_role_tone = |role: AgentRole| {
            if role == self.role {
                Tone::Accent
            } else {
                Tone::Neutral
            }
        };
        let tags = [
            choice
                .is_tour_agent
                .then(|| ("tour agent", picked_role_tone(AgentRole::Tour))),
            choice
                .is_review_agent
                .then(|| ("review agent", picked_role_tone(AgentRole::Review))),
            choice
                .works_on_the_code
                .then_some(("on its code", Tone::Success)),
            choice
                .started_by_app
                .then_some(("started by the app", Tone::Neutral)),
        ]
        .into_iter()
        .flatten()
        .map(|(words, tone)| {
            chip(colors, tone)
                .with_text_size(colors.sizes.text.caption)
                .child(words)
        });
        let show = {
            let terminal = terminal.clone();
            icon_label_button(
                colors,
                SharedString::from(format!("agent-picker-show-{terminal}")),
                ButtonKind::Ghost,
                ButtonSize::Small,
                Icon::Terminal,
                "Show",
            )
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(AgentPickerEvent::Show(terminal.clone()));
            }))
        };
        let role = self.role;
        let pick = (!choice.is_agent_as(role)).then(|| {
            let terminal = terminal.clone();
            icon_label_button(
                colors,
                SharedString::from(format!("agent-picker-use-{terminal}")),
                ButtonKind::Secondary,
                ButtonSize::Small,
                Icon::Check,
                format!("Use {}", choice.space),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.emit(AgentPickerEvent::Use {
                    terminal: terminal.clone(),
                    role,
                });
                this.close(window, cx);
            }))
        });
        picker_row_at(
            colors,
            SharedString::from(format!("agent-picker-row-{terminal}")),
            place.0,
            place.1,
        )
        .h(px(ROW_HEIGHT))
        .px(colors.sizes.space.s3)
        .gap(colors.sizes.space.s4)
        .aria_label(choice.space.clone())
        .on_click(cx.listener(move |this, _, _, cx| {
            this.selected = at;
            cx.notify();
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(colors.sizes.space.s1)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .gap(colors.sizes.space.s2)
                        .with_text_size(colors.sizes.text.body)
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors.text)
                                .child(matched_text(colors, choice.space.clone(), &marks.space)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(colors.sizes.space.s1p5)
                                .text_color(status_color(colors, choice.status))
                                .child(
                                    div()
                                        .size(px(6.))
                                        .rounded_full()
                                        .bg(status_mark(colors, choice.status)),
                                )
                                .child(choice.status.to_string()),
                        )
                        .child(div().text_color(colors.muted_text).child(matched_text(
                            colors,
                            terminal.to_string(),
                            &marks.terminal,
                        )))
                        .children(tags),
                )
                .child(
                    div()
                        .with_text_size(colors.sizes.text.caption)
                        .text_color(colors.muted_text)
                        .child(
                            SelectableText::new(
                                format!("agent-picker-code-{terminal}"),
                                where_it_works,
                            )
                            .matching(&marks.checkout),
                        ),
                )
                .child(
                    div()
                        .with_text_size(colors.sizes.text.caption)
                        .font_family(colors.fonts.code)
                        .text_color(colors.muted_text)
                        .child(
                            SelectableText::new(
                                format!("agent-picker-folder-{terminal}"),
                                choice.folder.display().to_string(),
                            )
                            .matching(&marks.folder),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .gap(colors.sizes.space.s2)
                .child(show)
                .children(pick),
        )
    }
}

/// Working is the accent, idle a success, waiting on the reviewer a warning, failed red; a terminal
/// with no status is quiet.
fn status_color(colors: &Colors, status: AgentStatus) -> Rgba {
    match status {
        AgentStatus::Working => colors.accent,
        AgentStatus::Idle => colors.success,
        AgentStatus::WaitingForYou => colors.warning,
        AgentStatus::Failed => colors.danger,
        AgentStatus::Unreported => colors.muted_text,
    }
}

/// The dot beside the status words holds no text, so it takes the state's mark colour.
fn status_mark(colors: &Colors, status: AgentStatus) -> Rgba {
    match status {
        AgentStatus::Working => colors.mark(Tone::Accent),
        AgentStatus::Idle => colors.mark(Tone::Success),
        AgentStatus::WaitingForYou => colors.mark(Tone::Warning),
        AgentStatus::Failed => colors.mark(Tone::Danger),
        AgentStatus::Unreported => colors.muted_text,
    }
}

impl Render for AgentPicker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.presence.shown().is_none() {
            return div().into_any_element();
        }
        let colors = Colors::active(cx);
        let title = match self.role {
            AgentRole::Tour => "Pick the tour agent",
            AgentRole::Review => "Pick the review agent",
        };
        let header = div()
            .px(colors.sizes.space.s5)
            .pt(colors.sizes.space.s4)
            .pb(colors.sizes.space.s3)
            .flex()
            .items_center()
            .gap(colors.sizes.space.s3)
            .border_b_1()
            .border_color(colors.subtle_border)
            .child(sized_icon(Icon::Terminal, colors.accent, px(18.)))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .with_text_size(colors.sizes.text.heading)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .with_text_size(colors.sizes.text.caption)
                            .text_color(colors.muted_text)
                            .child(format!(
                                "Every Claude terminal in herdr. The one you use becomes {}.",
                                self.of_what
                            )),
                    ),
            )
            .child(
                icon_button(
                    &colors,
                    "agent-picker-close",
                    ButtonKind::Ghost,
                    ButtonSize::Small,
                    Icon::Close,
                    "Close",
                )
                .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            );
        let quiet = |text: String| {
            div()
                .px(colors.sizes.space.s5)
                .py(colors.sizes.space.s4)
                .with_text_size(colors.sizes.text.body)
                .text_color(colors.muted_text)
                .child(SelectableText::new("agent-picker-note", text))
                .into_any_element()
        };
        let body = match &self.listed {
            Listed::Looking => quiet("Looking at herdr's terminals...".to_owned()),
            Listed::Failed(reason) => quiet(format!("Could not list the terminals: {reason}")),
            Listed::Found(choices) if choices.is_empty() => {
                quiet("No terminal in herdr runs Claude.".to_owned())
            }
            Listed::Found(_) if self.shown.is_empty() => {
                quiet("No agent's space, folder or branch holds every word.".to_owned())
            }
            Listed::Found(_) => div()
                .py(colors.sizes.space.s2)
                .child(self.scrolled.element(
                    "agent-picker-rows",
                    &colors,
                    |this: &mut Self| &mut this.scrolled,
                    |this, line, _, cx| this.line(line, cx),
                    None,
                    cx,
                ))
                .into_any_element(),
        };
        modal_layer_for(&colors, "agent-picker-scrim", &self.presence)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close(window, cx)),
            )
            .child(rise_for(
                overlay_panel(&colors)
                    .id("agent-picker")
                    .key_context(Self::KEY_CONTEXT)
                    .on_key_down(cx.listener(Self::on_key_down))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .mt(px(80.))
                    .w(px(820.))
                    .max_h(px(600.))
                    .flex()
                    .flex_col()
                    .child(header)
                    .child(search_row(
                        &colors,
                        self.query_box(cx),
                        "Search by space, folder, repo or branch",
                        self.query.is_empty(),
                        None,
                    ))
                    .child(body)
                    .child(
                        picker_footer(&colors)
                            .child(key_hint(
                                &colors,
                                &[
                                    KeyLabel::Icon(Icon::ArrowUp),
                                    KeyLabel::Icon(Icon::ArrowDown),
                                ],
                                "move",
                            ))
                            .child(key_hint(&colors, &[KeyLabel::Icon(Icon::Enter)], "use"))
                            .child(key_hint(&colors, &[KeyLabel::Text("esc")], "close"))
                            .child(div().flex_1())
                            .child(SharedString::from("Show brings the terminal to the front")),
                    ),
                "agent-picker-rise",
                &self.presence,
            ))
            .into_any_element()
    }
}
