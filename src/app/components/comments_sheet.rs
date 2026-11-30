//! The comments list: every review thread as one compact row, to find a thread among the changes and
//! go to it. The window does the going, since only it knows the screens.

use crate::app::components::palette::WithTextSize;
use std::time::Instant;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Context, EventEmitter, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::app::keymap::{chord_of, keymap};
use crate::viewer::{
    Command, CommentsList, CommentsListRow, CommentsSection, Presence, ScrolledLine, ScrolledList,
    ThreadId,
};

use super::button::{ButtonKind, ButtonSize, icon_button};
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
use super::sidebar_row::RowPlace;
use super::text_box::TextBox;
use super::text_input::Lines;
use super::thread_view::author_avatar;

/// What the reviewer asked of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentsEvent {
    /// Closes the list and shows the thread.
    Open(ThreadId),
}

pub struct CommentsSheet {
    presence: Presence,
    focus: FocusHandle,
    owner_focus: FocusHandle,
    list: CommentsList,
    /// The list's lines as drawn, taken again whenever it changes.
    lines: Vec<CommentsLine>,
    scrolled: ScrolledRows,
    /// What the search box holds; `?` gives it the keys.
    query: String,
    search_focus: FocusHandle,
}

/// A line of the drawn list.
enum CommentsLine {
    /// The open threads' title, which the cursor does not stop on.
    Title(SharedString),
    /// The resolved threads' title, a stop of the cursor that folds them.
    ResolvedHeader {
        title: SharedString,
        is_shown: bool,
        is_under_cursor: bool,
    },
    /// The screen that shows the rows under it.
    ScreenHeading(SharedString),
    /// A thread, with its place among the rows the cursor walks and the places of the rows it touches.
    Row {
        row: Box<CommentsListRow>,
        position: usize,
        above: Option<usize>,
        below: Option<usize>,
    },
}

impl CommentsLine {
    fn is_under_cursor(&self) -> bool {
        match self {
            Self::ResolvedHeader {
                is_under_cursor, ..
            } => *is_under_cursor,
            Self::Row { row, .. } => row.is_under_cursor,
            Self::Title(_) | Self::ScreenHeading(_) => false,
        }
    }

    const fn position(&self) -> Option<usize> {
        match self {
            Self::Row { position, .. } => Some(*position),
            _ => None,
        }
    }

    fn scrolled(&self, colors: &Colors) -> ScrolledLine {
        let heights = &colors.sizes.control;
        match self {
            Self::Title(_) => ScrolledLine::Heading(f32::from(heights.large)),
            Self::ScreenHeading(_) => ScrolledLine::Heading(f32::from(heights.field)),
            Self::ResolvedHeader { .. } => {
                ScrolledLine::Row(f32::from(heights.large) + SECTION_GAP)
            }
            Self::Row { .. } => ScrolledLine::Row(f32::from(heights.large)),
        }
    }
}

/// The lines of `sections`, top to bottom.
fn lines_of(sections: Vec<CommentsSection>) -> Vec<CommentsLine> {
    let mut lines = Vec::new();
    let mut next_position = 0;
    for section in sections {
        lines.push(if section.is_resolved {
            CommentsLine::ResolvedHeader {
                title: section.title.into(),
                is_shown: section.is_shown,
                is_under_cursor: section.is_header_under_cursor,
            }
        } else {
            CommentsLine::Title(section.title.into())
        });
        if !section.is_shown {
            continue;
        }
        for group in section.groups {
            lines.push(CommentsLine::ScreenHeading(group.heading.into()));
            let (first, count) = (next_position, group.rows.len());
            next_position += count;
            for (nth, row) in group.rows.into_iter().enumerate() {
                let position = first + nth;
                lines.push(CommentsLine::Row {
                    row: Box::new(row),
                    position,
                    above: (nth > 0).then(|| position - 1),
                    below: (nth + 1 < count).then_some(position + 1),
                });
            }
        }
    }
    lines
}

/// The room above the resolved threads' title, which parts them from the open ones.
const SECTION_GAP: f32 = 8.;
/// The list's height at most, and the room above and below it.
const BODY_HEIGHT: f32 = 440.;
const ROWS_GAP: f32 = 8.;

impl EventEmitter<CommentsEvent> for CommentsSheet {}

impl CommentsSheet {
    pub const KEY_CONTEXT: &str = "CommentsSheet";

    pub fn new(owner_focus: FocusHandle, cx: &mut Context<Self>) -> Self {
        Self {
            presence: Presence::lasting(OVERLAY),
            focus: cx.focus_handle(),
            owner_focus,
            list: CommentsList::default(),
            lines: Vec::new(),
            scrolled: ScrolledRows::default(),
            query: String::new(),
            search_focus: cx.focus_handle(),
        }
    }

    pub fn toggle(&mut self, list: CommentsList, window: &mut Window, cx: &mut Context<Self>) {
        if self.presence.is_open() {
            self.close(window, cx);
        } else {
            self.list = list;
            self.query.clear();
            self.lines_changed(cx);
            self.scrolled.scroll_to_top();
            self.reveal_cursor();
            self.presence.open(Instant::now());
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_open()
    }

    /// The threads changed while the list is open: it shows them, the cursor kept on its thread.
    pub fn refresh(&mut self, list: &CommentsList, cx: &mut Context<Self>) {
        if !self.presence.is_open() {
            return;
        }
        self.list = self.list.refreshed_to(list);
        self.list.set_query(&self.query);
        self.lines_changed(cx);
        cx.notify();
    }

    fn lines_changed(&mut self, cx: &App) {
        let colors = Colors::active(cx);
        self.lines = lines_of(self.list.sections());
        self.scrolled.set_lines(ScrolledList::new(
            self.lines.iter().map(|line| line.scrolled(&colors)),
            BODY_HEIGHT - 2. * ROWS_GAP,
        ));
    }

    fn reveal_cursor(&self) {
        if let Some(line) = self.lines.iter().position(CommentsLine::is_under_cursor) {
            self.scrolled.reveal(line);
        }
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.presence.is_open() {
            return;
        }
        close_presence(self, cx, |this| &mut this.presence);
        window.focus(&self.owner_focus, cx);
        cx.notify();
    }

    fn open_thread(&mut self, id: ThreadId, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        cx.emit(CommentsEvent::Open(id));
    }

    /// While the search box has the keys, only Up and Down are the list's; the box takes the rest.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.search_focus.is_focused(window) {
            match event.keystroke.key.as_str() {
                "down" => self.list.cursor_down(),
                "up" => self.list.cursor_up(),
                _ => return,
            }
            self.lines_changed(cx);
            self.reveal_cursor();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if event.keystroke.key_char.as_deref() == Some("?") || event.keystroke.key == "?" {
            cx.stop_propagation();
            window.focus(&self.search_focus, cx);
            cx.notify();
            return;
        }
        let opens_the_sheet = chord_of(&event.keystroke)
            .is_some_and(|chord| keymap(cx).chords(Command::CommentsList).contains(&chord));
        cx.stop_propagation();
        match event.keystroke.key.as_str() {
            "escape" => self.close(window, cx),
            _ if opens_the_sheet => self.close(window, cx),
            "down" | "j" => self.list.cursor_down(),
            "up" | "k" => self.list.cursor_up(),
            "right" => self.list.unfold_under_cursor(),
            "left" => self.list.fold_under_cursor(),
            "enter" => {
                if self.list.is_on_resolved_header() {
                    self.list.toggle_resolved_shown();
                } else if let Some(id) = self.list.thread_under_cursor().cloned() {
                    self.open_thread(id, window, cx);
                }
            }
            _ => {}
        }
        self.lines_changed(cx);
        self.reveal_cursor();
        cx.notify();
    }

    fn open_under_cursor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.list.thread_under_cursor().cloned() {
            self.open_thread(id, window, cx);
        }
    }

    fn search_box(&self, colors: &Colors, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let (on_edit, on_submit, on_cancel) = (cx.entity(), cx.entity(), cx.entity());
        let is_searching = self.search_focus.is_focused(window);
        let query_box = TextBox::new(
            "comments-search",
            &self.search_focus,
            &self.query,
            Lines::Single,
        )
        .label("Search comments")
        .on_edit(move |query, _, cx| {
            on_edit.update(cx, |this, cx| {
                this.list.set_query(&query);
                this.query = query;
                this.lines_changed(cx);
                this.reveal_cursor();
                cx.notify();
            });
        })
        .on_submit(move |window, cx| {
            on_submit.update(cx, |this, cx| this.open_under_cursor(window, cx));
        })
        .on_cancel(move |window, cx| {
            on_cancel.update(cx, |this, cx| {
                this.query.clear();
                this.list.set_query("");
                this.lines_changed(cx);
                this.reveal_cursor();
                window.focus(&this.focus, cx);
                cx.notify();
            });
        });
        search_row(
            colors,
            query_box,
            "Search comments by file, author or words",
            self.query.is_empty() && !is_searching,
            (!is_searching).then_some(KeyLabel::Text("?")),
        )
    }

    /// What line `at` of the list draws.
    fn line(&self, at: usize, cx: &mut Context<Self>) -> AnyElement {
        let colors = Colors::active(cx);
        let Some(line) = self.lines.get(at) else {
            return div().into_any_element();
        };
        let height = line.scrolled(&colors).height();
        match line {
            CommentsLine::Title(title) => div()
                .h(px(height))
                .mx(colors.sizes.space.s2)
                .px(colors.sizes.space.s2)
                .pb(colors.sizes.space.s1)
                .flex()
                .items_end()
                .with_text_size(colors.sizes.text.body)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.text)
                .child(title.clone())
                .into_any_element(),
            CommentsLine::ScreenHeading(heading) => div()
                .h(px(height))
                .mx(colors.sizes.space.s2)
                .px(colors.sizes.space.s2)
                .pb(colors.sizes.space.s1p5)
                .flex()
                .items_end()
                .with_text_size(colors.sizes.text.list_heading)
                .text_color(colors.muted_text)
                .child(div().min_w_0().truncate().child(heading.clone()))
                .into_any_element(),
            CommentsLine::ResolvedHeader {
                title,
                is_shown,
                is_under_cursor,
            } => div()
                .h(px(height))
                .pt(px(SECTION_GAP))
                .child(Self::resolved_header(
                    &colors,
                    title,
                    *is_shown,
                    *is_under_cursor,
                    cx,
                ))
                .into_any_element(),
            CommentsLine::Row {
                row,
                position,
                above,
                below,
            } => {
                let selected = self
                    .lines
                    .iter()
                    .find(|line| line.is_under_cursor())
                    .and_then(CommentsLine::position);
                let hovered = self
                    .scrolled
                    .hovered_line()
                    .and_then(|line| self.lines.get(line))
                    .and_then(CommentsLine::position);
                let place = touching_places(
                    *position,
                    *above,
                    *below,
                    selected.unwrap_or(usize::MAX),
                    hovered,
                );
                Self::row(&colors, row, place, cx).into_any_element()
            }
        }
    }

    /// The fold of the resolved threads: a stop of the cursor, with a chevron that shows whether they show.
    fn resolved_header(
        colors: &Colors,
        title: &SharedString,
        is_shown: bool,
        is_under_cursor: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let place = if is_under_cursor {
            RowPlace::Current
        } else {
            RowPlace::Apart
        };
        picker_row_at(colors, "comments-resolved-header", place, None)
            .h(colors.sizes.control.large)
            .gap(colors.sizes.space.s2)
            .aria_label("Show or hide resolved comments")
            .on_click(cx.listener(|this, _, _, cx| {
                this.list.toggle_resolved_shown();
                this.lines_changed(cx);
                cx.notify();
            }))
            .child(sized_icon(
                if is_shown {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                },
                colors.muted_text,
                px(14.),
            ))
            .child(
                div()
                    .flex_1()
                    .with_text_size(colors.sizes.text.body)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.muted_text)
                    .child(title.clone()),
            )
    }

    /// Every row has the same slots, so the columns line up: who, what they said, where, replies, Outdated.
    fn row(
        colors: &Colors,
        row: &CommentsListRow,
        place: (RowPlace, Option<RowPlace>),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = row.id.clone();
        let text = if row.is_resolved {
            colors.muted_text
        } else {
            colors.text
        };
        let first_line = div().flex_1().min_w_0().truncate().child(matched_text(
            colors,
            row.first_line.clone(),
            &row.matched.first_line,
        ));
        let first_line = if row.is_suggestion {
            first_line.italic().text_color(colors.muted_text)
        } else {
            first_line.text_color(text)
        };
        picker_row_at(
            colors,
            SharedString::from(format!("comments-row-{}", row.id)),
            place.0,
            place.1,
        )
        .h(colors.sizes.control.large)
        .aria_label(row.first_line.clone())
        .on_click(cx.listener(move |this, _, window, cx| {
            this.open_thread(id.clone(), window, cx);
        }))
        .child(
            div()
                .flex_none()
                .size(px(AVATAR_SLOT))
                .flex()
                .items_center()
                .justify_center()
                .child(author_avatar(
                    colors,
                    &row.author,
                    row.avatar_url.as_deref(),
                    row.is_by_agent,
                    cx,
                )),
        )
        .child(
            div()
                .flex_none()
                .w(px(AUTHOR_WIDTH))
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .text_color(text)
                .child(matched_text(
                    colors,
                    row.author.clone(),
                    &row.matched.author,
                )),
        )
        .child(first_line)
        .child(
            div()
                .flex_none()
                .w(px(PLACE_WIDTH))
                .truncate()
                .font_family(colors.fonts.code)
                .with_text_size(colors.sizes.text.caption)
                .text_color(colors.muted_text)
                .child(matched_text(colors, row.place.clone(), &row.matched.place)),
        )
        .child(
            div()
                .flex_none()
                .w(px(REPLIES_WIDTH))
                .flex()
                .justify_end()
                .children((row.replies > 0).then(|| {
                    chip(colors, Tone::Neutral)
                        .child(sized_icon(Icon::MessageSquare, colors.muted_text, px(11.)))
                        .child(row.replies.to_string())
                })),
        )
        .child(
            div()
                .flex_none()
                .w(px(OUTDATED_WIDTH))
                .flex()
                .justify_end()
                .children(
                    row.is_outdated
                        .then(|| chip(colors, Tone::Warning).child("Outdated")),
                ),
        )
    }
}

/// The avatar's own box, so a picture still loading or the agent mark never moves the row's text.
const AVATAR_SLOT: f32 = 24.;
const AUTHOR_WIDTH: f32 = 110.;
/// Wide enough for the 34 characters the viewer cuts a place to, in the code font at its small size.
const PLACE_WIDTH: f32 = 250.;
const REPLIES_WIDTH: f32 = 48.;
const OUTDATED_WIDTH: f32 = 76.;

impl Render for CommentsSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.presence.shown().is_none() {
            return div().into_any_element();
        }
        let colors = Colors::active(cx);
        let close_keys: Vec<KeyLabel> = std::iter::once(KeyLabel::Text("esc"))
            .chain(
                keymap(cx)
                    .first_chord(Command::CommentsList)
                    .into_iter()
                    .flat_map(|chord| chord.caps().map(KeyLabel::of)),
            )
            .collect();
        let title = format!("Comments ({})", self.list.thread_count());
        let header = div()
            .px(colors.sizes.space.s5)
            .pt(colors.sizes.space.s4)
            .pb(colors.sizes.space.s3)
            .flex()
            .items_center()
            .gap(colors.sizes.space.s3)
            .border_b_1()
            .border_color(colors.subtle_border)
            .child(sized_icon(Icon::MessageSquare, colors.accent, px(18.)))
            .child(
                div()
                    .flex_1()
                    .with_text_size(colors.sizes.text.heading)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                icon_button(
                    &colors,
                    "comments-close",
                    ButtonKind::Ghost,
                    ButtonSize::Small,
                    Icon::Close,
                    "Close",
                )
                .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            );
        let body = if self.lines.is_empty() {
            div()
                .px(colors.sizes.space.s4)
                .py(colors.sizes.space.s3)
                .text_color(colors.muted_text)
                .child(if self.list.thread_count() == 0 && self.query.is_empty() {
                    "No comments yet. A comment you add, or one on the PR, shows here."
                } else {
                    "No thread holds every word."
                })
                .into_any_element()
        } else {
            div()
                .py(px(ROWS_GAP))
                .child(self.scrolled.element(
                    "comments-rows",
                    &colors,
                    |this: &mut Self| &mut this.scrolled,
                    |this, line, _, cx| this.line(line, cx),
                    None,
                    cx,
                ))
                .into_any_element()
        };
        modal_layer_for(&colors, "comments-scrim", &self.presence)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close(window, cx)),
            )
            .child(rise_for(
                overlay_panel(&colors)
                    .id("comments-sheet")
                    .key_context(Self::KEY_CONTEXT)
                    .track_focus(&self.focus)
                    .on_key_down(cx.listener(Self::on_key_down))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .mt(px(80.))
                    .w(px(1000.))
                    .child(header)
                    .child(self.search_box(&colors, window, cx))
                    .child(body)
                    .child(
                        picker_footer(&colors)
                            .child(key_hint(&colors, &close_keys, "close"))
                            .child(key_hint(
                                &colors,
                                &[
                                    KeyLabel::Icon(Icon::ArrowUp),
                                    KeyLabel::Icon(Icon::ArrowDown),
                                ],
                                "move",
                            ))
                            .when(self.list.has_resolved(), |footer| {
                                footer.child(key_hint(
                                    &colors,
                                    &[
                                        KeyLabel::Icon(Icon::ArrowLeft),
                                        KeyLabel::Icon(Icon::ArrowRight),
                                    ],
                                    "fold resolved",
                                ))
                            })
                            .child(key_hint(&colors, &[KeyLabel::Text("return")], "show"))
                            .child(key_hint(&colors, &[KeyLabel::Text("?")], "search")),
                    ),
                "comments-sheet-rise",
                &self.presence,
            ))
            .into_any_element()
    }
}
