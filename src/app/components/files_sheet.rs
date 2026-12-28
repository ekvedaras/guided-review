//! The files list: every changed file as a folder tree with its line counts and read tick, and on the
//! right the screens that show the picked file. The window does the going, since only it scrolls.

use crate::app::components::palette::WithTextSize;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, AppContext, Context, EventEmitter, FocusHandle, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::app::keymap::{chord_of, keymap};
use crate::code_source::CodeSource;
use crate::viewer::{
    Command, FileCode, FileCodeRequest, FilePlace, FilesList, FilesListRow, FilesListRowKind,
    JumpTarget, ListedFile, Presence, ScrolledLine, ScrolledList,
};

use super::button::{ButtonKind, ButtonSize, icon_button};
use super::code_pane::{CodePaneScroll, PaneOwner};
use super::icon::{Icon, sized_icon};
use super::key_cap::{KeyLabel, key_hint};
use super::line_counts::{line_counts, line_counts_in_columns};
use super::motion::OVERLAY;
use super::overlay::{
    close_presence, modal_layer_for, overlay_panel, picker_footer, picker_row_at, rise_for,
    touching_places,
};
use super::palette::Colors;
use super::scrollbar::drag_listener;
use super::scrolled_list::ScrolledRows;
use super::search_row::search_row;
use super::selectable_text::SelectableText;
use super::sidebar_row::RowPlace;
use super::text_box::TextBox;
use super::text_input::Lines;
use super::tree_row::{file_contents, folder_contents};

/// What the reviewer asked of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilesEvent {
    /// Closes the list and shows the file on that screen.
    Go(JumpTarget),
}

pub struct FilesSheet {
    presence: Presence,
    focus: FocusHandle,
    owner_focus: FocusHandle,
    list: FilesList,
    /// What the search box holds; `?` gives it the keys.
    query: String,
    search_focus: FocusHandle,
    /// The list's rows as drawn, taken again whenever it changes.
    rows: Vec<FilesListRow>,
    scrolled: ScrolledRows,
    /// Where the code pane reads from; the one of the review that opened the list.
    source: Option<Arc<dyn CodeSource>>,
    /// The file last read for the code pane, and its code; shown while it is the picked file.
    code: Option<(FileCodeRequest, FileCode)>,
    /// The file being read off the main thread, so a cursor resting on it does not read it twice.
    reading: Option<FileCodeRequest>,
    code_scroll: CodePaneScroll,
}

impl EventEmitter<FilesEvent> for FilesSheet {}

/// Indent per level: a file's read mark then sits under its folder's icon, past the chevron and the gap.
const INDENT: f32 = 20.;
const DETAIL_WIDTH: f32 = 560.;
/// The screens list scrolls past this, so the code under it keeps its room.
const PLACES_HEIGHT: f32 = 150.;
/// The rows' part of the sheet, as tall as the screens beside them.
const BODY_HEIGHT: f32 = 460.;
/// The room above and below the rows.
const ROWS_GAP: f32 = 8.;

impl FilesSheet {
    pub const KEY_CONTEXT: &str = "FilesSheet";

    pub fn new(owner_focus: FocusHandle, cx: &mut Context<Self>) -> Self {
        Self {
            presence: Presence::lasting(OVERLAY),
            focus: cx.focus_handle(),
            owner_focus,
            list: FilesList::default(),
            query: String::new(),
            search_focus: cx.focus_handle(),
            rows: Vec::new(),
            scrolled: ScrolledRows::default(),
            source: None,
            code: None,
            reading: None,
            code_scroll: CodePaneScroll::default(),
        }
    }

    pub fn toggle(
        &mut self,
        list: FilesList,
        source: Arc<dyn CodeSource>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.presence.is_open() {
            self.close(window, cx);
        } else {
            self.list = list;
            self.source = Some(source);
            self.code = None;
            self.query.clear();
            self.rows_changed(cx);
            self.scrolled.scroll_to_top();
            self.reveal_cursor();
            self.presence.open(Instant::now());
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    /// The list as it is after typing `query` in its search box, for a picture.
    #[cfg(feature = "snapshots")]
    pub fn stage_query(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        query.clone_into(&mut self.query);
        self.list.set_query(query);
        self.rows_changed(cx);
        self.reveal_cursor();
        window.focus(&self.search_focus, cx);
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_open()
    }

    /// The files were read again while the list is open: it shows them, its folds and cursor kept.
    pub fn refresh(
        &mut self,
        list: &FilesList,
        source: Arc<dyn CodeSource>,
        cx: &mut Context<Self>,
    ) {
        if !self.presence.is_open() {
            return;
        }
        self.list = self.list.refreshed_to(list);
        self.source = Some(source);
        self.rows_changed(cx);
        cx.notify();
    }

    /// Every row is a line of the same height: a file and a folder alike.
    fn rows_changed(&mut self, cx: &mut Context<Self>) {
        self.rows = self.list.rows();
        let row = f32::from(Colors::active(cx).sizes.control.row);
        self.scrolled.set_lines(ScrolledList::new(
            self.rows.iter().map(|_| ScrolledLine::Row(row)),
            BODY_HEIGHT - 2. * ROWS_GAP,
        ));
        self.code_changed(cx);
    }

    /// The code pane follows the file under the cursor, read again only when it is another file or
    /// head. The read runs off the main thread, so moving over a long file does not stall the keys.
    fn code_changed(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.list.code_request() else {
            return;
        };
        let is_shown = self
            .code
            .as_ref()
            .is_some_and(|(shown, _)| *shown == request);
        if is_shown || self.reading.as_ref() == Some(&request) {
            return;
        }
        let Some(source) = self.source.clone() else {
            return;
        };
        self.reading = Some(request.clone());
        cx.spawn(async move |sheet, cx| {
            let read = request.clone();
            let code = cx
                .background_spawn(async move { read.compute(source.as_ref()) })
                .await;
            sheet
                .update(cx, |sheet, cx| {
                    if sheet.reading.as_ref() == Some(&request) {
                        sheet.reading = None;
                    }
                    sheet.code_scroll.to_top_left();
                    sheet.code = Some((request, code));
                    cx.notify();
                })
                .ok();
        })
        .detach();
    }

    /// The code of the picked file, once read; none while it is being read.
    fn picked_code(&self) -> Option<&FileCode> {
        let picked = self.list.code_request()?;
        self.code
            .as_ref()
            .filter(|(shown, _)| *shown == picked)
            .map(|(_, code)| code)
    }

    fn cursor_row(&self) -> Option<usize> {
        self.rows.iter().position(|row| row.is_under_cursor)
    }

    fn reveal_cursor(&self) {
        if let Some(row) = self.cursor_row() {
            self.scrolled.reveal(row);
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

    fn go(&mut self, nth: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(target) = self.list.target_of_picked(nth) {
            self.close(window, cx);
            cx.emit(FilesEvent::Go(target));
        }
    }

    /// While the search box has the keys, only Up and Down are the list's; the box takes the rest.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.search_focus.is_focused(window) {
            match event.keystroke.key.as_str() {
                "down" => self.list.cursor_down(),
                "up" => self.list.cursor_up(),
                _ => return,
            }
            self.rows_changed(cx);
            self.reveal_cursor();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let opens_the_sheet = chord_of(&event.keystroke)
            .is_some_and(|chord| keymap(cx).chords(Command::FilesList).contains(&chord));
        cx.stop_propagation();
        let key = event.keystroke.key.as_str();
        match key {
            "escape" => self.close(window, cx),
            _ if opens_the_sheet => self.close(window, cx),
            _ if event.keystroke.key_char.as_deref() == Some("?") || key == "?" => {
                window.focus(&self.search_focus, cx);
            }
            "down" | "j" => self.list.cursor_down(),
            "up" | "k" => self.list.cursor_up(),
            "right" | "l" => self.list.unfold_under_cursor(),
            "left" | "h" => self.list.fold_under_cursor(),
            "enter" if self.list.is_on_folder() => self.list.toggle_fold_under_cursor(),
            "enter" => self.go(0, window, cx),
            _ => {
                if let Some(nth) = key
                    .parse::<usize>()
                    .ok()
                    .and_then(|number| number.checked_sub(1))
                {
                    self.go(nth, window, cx);
                }
            }
        }
        self.rows_changed(cx);
        self.reveal_cursor();
        cx.notify();
    }

    fn search_box(&self, colors: &Colors, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let (on_edit, on_submit, on_cancel) = (cx.entity(), cx.entity(), cx.entity());
        let is_searching = self.search_focus.is_focused(window);
        let query_box = TextBox::new(
            "files-search",
            &self.search_focus,
            &self.query,
            Lines::Single,
        )
        .label("Search changed files")
        .on_edit(move |query, _, cx| {
            on_edit.update(cx, |this, cx| {
                this.list.set_query(&query);
                this.query = query;
                this.rows_changed(cx);
                this.reveal_cursor();
                cx.notify();
            });
        })
        .on_submit(move |window, cx| {
            on_submit.update(cx, |this, cx| this.go(0, window, cx));
        })
        .on_cancel(move |window, cx| {
            on_cancel.update(cx, |this, cx| {
                this.query.clear();
                this.list.set_query("");
                this.rows_changed(cx);
                this.reveal_cursor();
                window.focus(&this.focus, cx);
                cx.notify();
            });
        });
        search_row(
            colors,
            query_box,
            "Search files",
            self.query.is_empty() && !is_searching,
            (!is_searching).then_some(KeyLabel::Text("?")),
        )
    }

    /// The row on line `position` of the list.
    fn line(&self, position: usize, cx: &mut Context<Self>) -> AnyElement {
        let colors = Colors::active(cx);
        let Some(row) = self.rows.get(position) else {
            return div().into_any_element();
        };
        let above = position.checked_sub(1);
        let below = (position + 1 < self.rows.len()).then_some(position + 1);
        let place = touching_places(
            position,
            above,
            below,
            self.cursor_row().unwrap_or(usize::MAX),
            self.scrolled.hovered_line(),
        );
        Self::row(&colors, position, row, place, cx).into_any_element()
    }

    fn row(
        colors: &Colors,
        position: usize,
        row: &FilesListRow,
        place: (RowPlace, Option<RowPlace>),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let base = picker_row_at(colors, ("files-row", position), place.0, place.1)
            .flex_none()
            .h(colors.sizes.control.row)
            .gap(colors.sizes.space.s2)
            .pl(px(8. + INDENT * row.depth as f32))
            .aria_label(match &row.kind {
                FilesListRowKind::Folder { label, .. } | FilesListRowKind::File { label, .. } => {
                    label.clone()
                }
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.list.put_cursor_on(position);
                this.list.toggle_fold_under_cursor();
                this.rows_changed(cx);
                cx.notify();
            }));
        match &row.kind {
            FilesListRowKind::Folder {
                path,
                label,
                is_folded,
                added,
                removed,
                matched,
                ..
            } => base
                .text_color(colors.sidebar_text)
                .child(folder_contents(
                    colors,
                    SharedString::from(format!("files-chevron-{path}")),
                    label,
                    matched,
                    *is_folded,
                ))
                .child(line_counts_in_columns(
                    colors,
                    *added,
                    *removed,
                    colors.sizes.text.caption,
                )),
            FilesListRowKind::File {
                label,
                added,
                removed,
                is_read,
                kind,
                status,
                place_count,
                matched,
                ..
            } => base
                .text_color(if *is_read {
                    colors.muted_text
                } else {
                    colors.text
                })
                .child(file_contents(
                    colors, *kind, *status, *is_read, label, matched,
                ))
                .children((*place_count > 1).then(|| {
                    div()
                        .flex_none()
                        .with_text_size(colors.sizes.text.caption)
                        .text_color(colors.muted_text)
                        .child(format!("{place_count} steps"))
                }))
                .child(line_counts_in_columns(
                    colors,
                    *added,
                    *removed,
                    colors.sizes.text.caption,
                )),
        }
    }

    /// The picked file's path and the screens that show it, each a way to go there.
    fn detail(
        colors: &Colors,
        picked: Option<&ListedFile>,
        code: Option<&FileCode>,
        code_scroll: &CodePaneScroll,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let panel = div()
            .w(px(DETAIL_WIDTH))
            .flex_none()
            .border_l_1()
            .border_color(colors.subtle_border)
            .flex()
            .flex_col();
        let Some(file) = picked else {
            return panel
                .p(colors.sizes.space.s4)
                .text_color(colors.muted_text)
                .child("A folder: Return or a click folds it.")
                .into_any_element();
        };
        let code_names_the_file = matches!(code, Some(FileCode::Lines(_)));
        let places = div()
            .id("files-places")
            .flex_none()
            .max_h(px(PLACES_HEIGHT))
            .overflow_y_scroll()
            .p(colors.sizes.space.s4)
            .flex()
            .flex_col()
            .gap(colors.sizes.space.s2)
            .when(!code_names_the_file, |places| {
                places.child(
                    div()
                        .font_family(colors.fonts.code)
                        .with_text_size(colors.sizes.text.caption)
                        .text_color(colors.muted_text)
                        .child(SelectableText::new(
                            "files-detail-path",
                            file.path.to_string(),
                        )),
                )
            })
            .child(
                div()
                    .pt(colors.sizes.space.s2)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(shown_in(file)),
            )
            .children(
                file.places
                    .iter()
                    .enumerate()
                    .map(|(nth, place)| Self::place_row(colors, nth, place, cx)),
            );
        let code = match code {
            Some(FileCode::Lines(pane)) => {
                let scrollbars = code_scroll.scrollbars(
                    colors,
                    "files-code",
                    &PaneOwner {
                        pane_of: |this: &mut Self| &mut this.code_scroll,
                        on_grab: |_| {},
                    },
                    cx,
                );
                code_scroll.code_pane(
                    colors,
                    pane,
                    px(0.),
                    scrollbars,
                    &(Rc::new(|_: &mut Window, _: &mut App| {}) as _),
                    cx,
                )
            }
            .w_full()
            .flex_1()
            .min_h_0()
            .border_l_0()
            .border_t_1()
            .into_any_element(),
            Some(FileCode::Unavailable(says)) => div()
                .p(colors.sizes.space.s4)
                .border_t_1()
                .border_color(colors.subtle_border)
                .text_color(colors.muted_text)
                .child(SelectableText::new(
                    "files-detail-unavailable",
                    says.clone(),
                ))
                .into_any_element(),
            None => div().into_any_element(),
        };
        panel.child(places).child(code).into_any_element()
    }

    fn place_row(
        colors: &Colors,
        nth: usize,
        place: &FilePlace,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .id(("files-place", nth))
            .px(colors.sizes.space.s2)
            .py(colors.sizes.space.s1p5)
            .flex()
            .items_center()
            .gap(colors.sizes.space.s2)
            .rounded(colors.capsule_or(colors.radii.inner, colors.sizes.control.row))
            .cursor_pointer()
            .hover(|row| row.bg(colors.hover))
            .when(place.is_current, |row| row.bg(colors.current))
            .role(gpui::Role::Button)
            .aria_label(place.heading.clone())
            .on_click(cx.listener(move |this, _, window, cx| this.go(nth, window, cx)))
            .child(read_mark(colors, place.is_read))
            .child(
                div()
                    .flex_none()
                    .w(px(14.))
                    .with_text_size(colors.sizes.text.caption)
                    .text_color(colors.muted_text)
                    .children((nth < 9).then(|| (nth + 1).to_string())),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(place.heading.clone()),
            )
    }
}

fn shown_in(file: &ListedFile) -> String {
    match file.places.len() {
        0 => "No screen shows it".to_owned(),
        1 => "Shown on 1 screen".to_owned(),
        count => format!("Shown on {count} screens"),
    }
}

fn read_mark(colors: &Colors, is_read: bool) -> impl IntoElement {
    div()
        .flex_none()
        .size(px(14.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(if is_read {
            colors.success
        } else {
            colors.border
        })
        .when(is_read, |mark| {
            mark.bg(colors.success_background).child(sized_icon(
                Icon::Check,
                colors.success,
                px(10.),
            ))
        })
}

impl Render for FilesSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.presence.shown().is_none() {
            return div().into_any_element();
        }
        let colors = Colors::active(cx);
        let close_keys: Vec<KeyLabel> = std::iter::once(KeyLabel::Text("esc"))
            .chain(
                keymap(cx)
                    .first_chord(Command::FilesList)
                    .into_iter()
                    .flat_map(|chord| chord.caps().map(KeyLabel::of)),
            )
            .collect();
        let (added, removed) = self.list.line_counts();
        // Two parts as wide as the panes below, so the search box ends at the line between them.
        let header = div()
            .flex()
            .items_center()
            .border_b_1()
            .border_color(colors.subtle_border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pl(colors.sizes.space.s5)
                    .pr(colors.sizes.space.s4)
                    .pt(colors.sizes.space.s4)
                    .pb(colors.sizes.space.s3)
                    .flex()
                    .items_center()
                    .gap(colors.sizes.space.s3)
                    .child(sized_icon(Icon::FolderOpen, colors.accent, px(18.)))
                    .child(
                        div()
                            .flex_1()
                            .with_text_size(colors.sizes.text.heading)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("Files ({})", self.list.file_count())),
                    ),
            )
            .child(
                div()
                    .w(px(DETAIL_WIDTH))
                    .flex_none()
                    .pr(colors.sizes.space.s5)
                    .pt(colors.sizes.space.s4)
                    .pb(colors.sizes.space.s3)
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(colors.sizes.space.s3)
                    .child(line_counts(
                        &colors,
                        added,
                        removed,
                        colors.sizes.text.caption,
                    ))
                    .child(
                        icon_button(
                            &colors,
                            "files-close",
                            ButtonKind::Ghost,
                            ButtonSize::Small,
                            Icon::Close,
                            "Close",
                        )
                        .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
                    ),
            );
        let picked = self.list.picked().cloned();
        let rows = if self.rows.is_empty() {
            div()
                .px(colors.sizes.space.s4)
                .py(colors.sizes.space.s3)
                .text_color(colors.muted_text)
                .child("No file path holds every word.")
                .into_any_element()
        } else {
            self.scrolled
                .element(
                    "files-rows",
                    &colors,
                    |this: &mut Self| &mut this.scrolled,
                    |this, line, _, cx| this.line(line, cx),
                    None,
                    cx,
                )
                .into_any_element()
        };
        let body = div()
            .flex()
            .h(px(BODY_HEIGHT))
            .child(div().flex_1().min_w_0().py(px(ROWS_GAP)).child(rows))
            .child(Self::detail(
                &colors,
                picked.as_ref(),
                self.picked_code(),
                &self.code_scroll,
                cx,
            ));
        modal_layer_for(&colors, "files-scrim", &self.presence)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close(window, cx)),
            )
            .when(self.code_scroll.is_dragging(), |layer| {
                layer.child(drag_listener(
                    cx.weak_entity(),
                    |this: &mut Self, pointer, cx| {
                        this.code_scroll.drag_to(pointer);
                        cx.notify();
                    },
                    |this, _, cx| {
                        this.code_scroll.release();
                        cx.notify();
                    },
                ))
            })
            .child(rise_for(
                overlay_panel(&colors)
                    .id("files-sheet")
                    .key_context(Self::KEY_CONTEXT)
                    .track_focus(&self.focus)
                    .on_key_down(cx.listener(Self::on_key_down))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .mt(px(80.))
                    .w(px(1180.))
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
                            .child(key_hint(
                                &colors,
                                &[
                                    KeyLabel::Icon(Icon::ArrowLeft),
                                    KeyLabel::Icon(Icon::ArrowRight),
                                ],
                                "fold",
                            ))
                            .child(key_hint(
                                &colors,
                                &[KeyLabel::Text("return")],
                                "first screen",
                            ))
                            .child(key_hint(&colors, &[KeyLabel::Text("1-9")], "that screen"))
                            .child(key_hint(&colors, &[KeyLabel::Text("?")], "search")),
                    ),
                "files-sheet-rise",
                &self.presence,
            ))
            .into_any_element()
    }
}
