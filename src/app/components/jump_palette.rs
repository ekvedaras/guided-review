use crate::app::components::palette::WithTextSize;
use std::time::Instant;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Context, EventEmitter, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, ListAlignment, ListOffset, ListState, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, div, list, px,
};

use crate::pieces::PieceId;
use crate::viewer::{
    JumpPlace, JumpTarget, PaletteAction, PaletteEntry, PaletteGroup, PaletteGroupKind, PieceLabel,
    Presence, ScrolledLine, ScrolledList,
};

use super::icon::{Icon, sized_icon};
use super::key_cap::{CapGround, KeyLabel, chord_caps, key_hint};
use super::markdown_view::InlineMarkdown;
use super::motion::OVERLAY;
use super::overlay::{
    close_presence, modal_layer_for, overlay_panel, picker_footer, picker_row_at, rise_for,
    touching_places,
};
use super::palette::Colors;
use super::scrollbar::{ScrollbarDrag, TRACK_WIDTH, drag_listener, scrollbar};
use super::search_row::search_row;
use super::sidebar_row::RowPlace;
use super::text_box::TextBox;
use super::text_input::Lines;
use crate::app::keymap::keymap;

/// How many rows tall the list is at most.
const VISIBLE_ROWS: f32 = 13.;

pub enum JumpEvent {
    /// The list must be asked again for this text.
    QueryChanged(String),
    Picked(JumpTarget),
    Act(PaletteAction),
}

/// The cmd+k overlay: a query box over the places the reviewer can jump to and the actions the app
/// can take, under their headings. It knows nothing of the review; its owner answers `QueryChanged`
/// with new groups.
pub struct JumpPalette {
    presence: Presence,
    query: String,
    rows: Vec<ShownRow>,
    /// Where each row sits, so the keys scroll only as far as the selected row needs.
    layout: ScrolledList,
    list_state: ListState,
    drag: ScrollbarDrag,
    /// Of the entries, headings not counted.
    entry_count: usize,
    selected: usize,
    /// The entry under the mouse, so the selected row squares the corner it shares with it.
    hovered: Option<usize>,
    focus: FocusHandle,
    owner_focus: FocusHandle,
}

/// A row of the list with the text it shows, cut when the list changes rather than every frame.
enum ShownRow {
    Heading(PaletteGroupKind),
    Entry {
        index: usize,
        entry: Box<ShownEntry>,
    },
}

struct ShownEntry {
    entry: PaletteEntry,
    label: ShownLabel,
    detail: Option<SharedString>,
}

enum ShownLabel {
    Step(SharedString),
    Piece(PieceLabel),
    Action(&'static str),
}

impl ShownEntry {
    fn of(entry: PaletteEntry) -> Self {
        let (label, detail) = match &entry {
            PaletteEntry::Place(target) => (
                match &target.place {
                    JumpPlace::StepTop | JumpPlace::Overview => {
                        ShownLabel::Step(target.label().into_owned().into())
                    }
                    JumpPlace::File(path) => {
                        ShownLabel::Piece(PieceLabel::of(&PieceId::whole_file(path.clone())))
                    }
                    JumpPlace::Line(line) => {
                        ShownLabel::Piece(PieceLabel::of(&PieceId::whole_file(line.path.clone())))
                    }
                    JumpPlace::Piece(id) => ShownLabel::Piece(PieceLabel::of(id)),
                },
                target.detail().map(|detail| detail.to_owned().into()),
            ),
            PaletteEntry::Action(action) => (ShownLabel::Action(action.label()), None),
        };
        Self {
            entry,
            label,
            detail,
        }
    }

    fn icon(&self) -> Icon {
        match &self.entry {
            PaletteEntry::Place(target) => match target.place {
                JumpPlace::StepTop | JumpPlace::Overview => Icon::Milestone,
                JumpPlace::File(_) | JumpPlace::Line(_) => Icon::FileText,
                JumpPlace::Piece(_) => Icon::Braces,
            },
            PaletteEntry::Action(action) => action_icon(*action),
        }
    }
}

fn action_icon(action: PaletteAction) -> Icon {
    match action {
        PaletteAction::MarkStepRead
        | PaletteAction::MarkStepUnread
        | PaletteAction::MarkFileRead
        | PaletteAction::MarkFileUnread => Icon::Check,
        PaletteAction::WrapLines | PaletteAction::StopWrappingLines => Icon::WrapText,
        PaletteAction::HideWhitespace | PaletteAction::ShowWhitespace => Icon::Space,
        PaletteAction::ShowPieceLabels | PaletteAction::HidePieceLabels => Icon::Milestone,
        PaletteAction::ShowRendered => Icon::FileText,
        PaletteAction::ShowCode => Icon::Code,
        PaletteAction::OpenAllPieces => Icon::ChevronDown,
        PaletteAction::FoldAllPieces => Icon::ChevronRight,
        PaletteAction::WriteGuidedTour | PaletteAction::RunAiReview => Icon::Sparkles,
        PaletteAction::SwitchToGuidedTour => Icon::ArrowRight,
        PaletteAction::FinishReview | PaletteAction::FindingsList => Icon::ListChecks,
        PaletteAction::CommentsList => Icon::MessageSquare,
        PaletteAction::FilesList => Icon::FolderOpen,
        PaletteAction::MarkDone => Icon::CircleCheck,
        PaletteAction::SendTasks => Icon::Send,
        PaletteAction::OpenOnHost(_) | PaletteAction::OpenChecksOnHost(_) => Icon::ExternalLink,
        PaletteAction::NextUnreadStep | PaletteAction::NextFinding | PaletteAction::OpenIssue => {
            Icon::CircleDot
        }
        PaletteAction::OpenPr
        | PaletteAction::ConvertToDraft
        | PaletteAction::MarkReadyForReview
        | PaletteAction::SwitchPr => Icon::PullRequest,
        PaletteAction::MergeNow | PaletteAction::EnableAutoMerge => Icon::GitMerge,
        PaletteAction::DisableAutoMerge => Icon::Clock,
        PaletteAction::Settings => Icon::Settings,
        PaletteAction::Shortcuts => Icon::Keyboard,
        PaletteAction::RestartApp => Icon::RotateCcw,
        PaletteAction::CheckForUpdates => Icon::Refresh,
    }
}

impl EventEmitter<JumpEvent> for JumpPalette {}

impl JumpPalette {
    pub const KEY_CONTEXT: &str = "JumpInput";

    pub fn new(owner_focus: FocusHandle, cx: &mut Context<Self>) -> Self {
        Self {
            presence: Presence::lasting(OVERLAY),
            query: String::new(),
            rows: Vec::new(),
            layout: ScrolledList::default(),
            list_state: ListState::new(0, ListAlignment::Top, px(200.)).measure_all(),
            drag: ScrollbarDrag::default(),
            entry_count: 0,
            selected: 0,
            hovered: None,
            focus: cx.focus_handle(),
            owner_focus,
        }
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_open()
    }

    pub fn open(&mut self, groups: Vec<PaletteGroup>, window: &mut Window, cx: &mut Context<Self>) {
        self.presence.open(Instant::now());
        self.query.clear();
        self.set_groups(groups, cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The palette as it is after typing `query`, for a picture.
    #[cfg(feature = "snapshots")]
    pub fn stage_query(&mut self, query: &str, groups: Vec<PaletteGroup>, cx: &App) {
        query.clone_into(&mut self.query);
        self.set_groups(groups, cx);
    }

    /// The palette after the down arrow, then the up arrow, were pressed this many times, for a picture.
    #[cfg(feature = "snapshots")]
    pub fn stage_moves(&mut self, downs: usize, ups: usize) {
        for _ in 0..downs {
            self.select(self.selected + 1);
        }
        for _ in 0..ups {
            self.select(self.selected.saturating_sub(1));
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

    pub fn set_groups(&mut self, groups: Vec<PaletteGroup>, cx: &App) {
        let colors = Colors::active(cx);
        self.rows.clear();
        let mut index = 0;
        for group in groups {
            self.rows.push(ShownRow::Heading(group.group));
            for entry in group.entries {
                self.rows.push(ShownRow::Entry {
                    index,
                    entry: Box::new(ShownEntry::of(entry)),
                });
                index += 1;
            }
        }
        self.entry_count = index;
        self.selected = 0;
        self.hovered = None;
        let (heading, row) = (
            f32::from(colors.sizes.control.row),
            f32::from(colors.sizes.control.regular),
        );
        self.layout = ScrolledList::new(
            self.rows.iter().map(|shown| match shown {
                ShownRow::Heading(_) => ScrolledLine::Heading(heading),
                ShownRow::Entry { .. } => ScrolledLine::Row(row),
            }),
            row * VISIBLE_ROWS,
        );
        self.list_state.reset(self.rows.len());
        self.list_state.scroll_to(ListOffset::default());
    }

    /// Selects the entry `selected`, or the last, and scrolls only as far as it needs to be in sight.
    fn select(&mut self, selected: usize) {
        self.selected = selected.min(self.entry_count.saturating_sub(1));
        let Some(line) = self.line_of_entry(self.selected) else {
            return;
        };
        let top = self.list_state.logical_scroll_top();
        let scrolled = self
            .layout
            .scrolled_at(top.item_ix, f32::from(top.offset_in_item));
        let (item_ix, into_line) = self.layout.line_at(self.layout.revealing(line, scrolled));
        self.list_state.scroll_to(ListOffset {
            item_ix,
            offset_in_item: px(into_line),
        });
    }

    fn line_of_entry(&self, entry: usize) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| matches!(row, ShownRow::Entry { index, .. } if *index == entry))
    }

    fn entry_at(&self, line: Option<usize>) -> Option<usize> {
        match line.and_then(|at| self.rows.get(at)) {
            Some(ShownRow::Entry { index, .. }) => Some(*index),
            _ => None,
        }
    }

    fn line_element(&self, line: usize, cx: &mut Context<Self>) -> AnyElement {
        let colors = Colors::active(cx);
        match self.rows.get(line) {
            Some(ShownRow::Heading(group)) => heading_row(&colors, *group).into_any_element(),
            Some(ShownRow::Entry { index, entry }) => {
                let place = touching_places(
                    *index,
                    self.entry_at(line.checked_sub(1)),
                    self.entry_at(Some(line + 1)),
                    self.selected,
                    self.hovered,
                );
                self.row(*index, entry, place, cx).into_any_element()
            }
            None => div().into_any_element(),
        }
    }

    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = self.rows.iter().find_map(|row| match row {
            ShownRow::Entry { index, entry } if *index == self.selected => {
                Some(entry.entry.clone())
            }
            _ => None,
        });
        let Some(picked) = picked else {
            return;
        };
        self.close(window, cx);
        cx.emit(match picked {
            PaletteEntry::Place(target) => JumpEvent::Picked(target),
            PaletteEntry::Action(action) => JumpEvent::Act(action),
        });
    }

    /// Up and down pick a target; the query box takes every other key.
    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "down" => self.select(self.selected + 1),
            "up" => self.select(self.selected.saturating_sub(1)),
            _ => return,
        }
        cx.notify();
    }

    fn query_box(&self, cx: &mut Context<Self>) -> TextBox {
        let (on_edit, on_submit, on_cancel) = (cx.entity(), cx.entity(), cx.entity());
        TextBox::new("jump-query", &self.focus, &self.query, Lines::Single)
            .label("Jump to a step or action")
            .on_edit(move |query, _, cx| {
                on_edit.update(cx, |this, cx| {
                    this.query.clone_from(&query);
                    cx.emit(JumpEvent::QueryChanged(query));
                    cx.notify();
                });
            })
            .on_submit(move |window, cx| on_submit.update(cx, |this, cx| this.pick(window, cx)))
            .on_cancel(move |window, cx| on_cancel.update(cx, |this, cx| this.close(window, cx)))
    }

    fn row(
        &self,
        index: usize,
        shown: &ShownEntry,
        place: (RowPlace, Option<RowPlace>),
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = Colors::active(cx);
        let is_selected = index == self.selected;
        let label = match &shown.label {
            ShownLabel::Step(title) => div()
                .min_w_0()
                .truncate()
                .child(InlineMarkdown::new(format!("jump-label-{index}"), title))
                .into_any_element(),
            ShownLabel::Piece(label) => piece_label(&colors, label.clone()).into_any_element(),
            ShownLabel::Action(name) => div().min_w_0().truncate().child(*name).into_any_element(),
        };
        let detail = shown.detail.as_ref().map(|detail| {
            div()
                .flex_shrink(1.)
                .min_w(px(80.))
                .max_w(px(260.))
                .truncate()
                .with_text_size(colors.sizes.text.caption)
                .text_color(colors.muted_text)
                .child(InlineMarkdown::new(format!("jump-detail-{index}"), detail))
        });
        let keys = match &shown.entry {
            PaletteEntry::Action(action) => action
                .command()
                .and_then(|command| keymap(cx).first_chord(command))
                .map(|chord| chord_caps(&colors, chord, CapGround::Page)),
            PaletteEntry::Place(_) => None,
        };
        picker_row_at(
            &colors,
            SharedString::from(format!("jump-{index}")),
            place.0,
            place.1,
        )
        .h(colors.sizes.control.regular)
        .on_hover(cx.listener(move |this, is_hovered: &bool, _, cx| {
            if *is_hovered {
                this.hovered = Some(index);
            } else if this.hovered == Some(index) {
                this.hovered = None;
            }
            cx.notify();
        }))
        .aria_label(match &shown.label {
            ShownLabel::Action(name) => (*name).to_owned(),
            ShownLabel::Step(_) | ShownLabel::Piece(_) => format!("Jump to result {}", index + 1),
        })
        .on_click(cx.listener(move |this, _, window, cx| {
            this.selected = index;
            this.pick(window, cx);
        }))
        .child(sized_icon(
            shown.icon(),
            if is_selected {
                colors.accent
            } else {
                colors.muted_text
            },
            px(14.),
        ))
        .child(div().flex_1().min_w_0().overflow_hidden().child(label))
        .children(detail)
        .children(keys)
    }
}

/// As tall as `ScrolledLine::Heading` says, its name on the row's foot.
fn heading_row(colors: &Colors, group: PaletteGroupKind) -> impl IntoElement {
    div()
        .h(colors.sizes.control.row)
        .flex()
        .items_end()
        .px(colors.sizes.space.s4)
        .pb(colors.sizes.space.s1)
        .with_text_size(colors.sizes.text.list_heading)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colors.muted_text)
        .child(group.title())
}

/// A file or symbol target as `folder/` dim, then the file name, then the symbol, so the end of a
/// long path is what stays readable.
fn piece_label(colors: &Colors, label: PieceLabel) -> impl IntoElement {
    let PieceLabel {
        folder,
        file_name: file,
        symbol,
        symbol_name,
        is_part: _,
        part_name: _,
    } = label;
    div()
        .flex()
        .items_center()
        .gap(colors.sizes.space.s2)
        .min_w_0()
        .whitespace_nowrap()
        .children(symbol_name.map(|name| {
            div()
                .flex_none()
                .font_weight(FontWeight::MEDIUM)
                .child(SharedString::from(name))
        }))
        .child(
            div()
                .flex()
                .min_w_0()
                .overflow_hidden()
                .when(symbol.is_some(), |line| {
                    line.with_text_size(colors.sizes.text.caption)
                })
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis_start()
                        .text_color(colors.muted_text)
                        .child(SharedString::from(folder)),
                )
                .child(
                    div()
                        .flex_none()
                        .when(symbol.is_some(), |file| file.text_color(colors.muted_text))
                        .child(SharedString::from(file)),
                ),
        )
}

impl Render for JumpPalette {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Colors::active(cx);
        if self.presence.shown().is_none() {
            return div().into_any_element();
        }
        let overflows = self.layout.overflows();
        let is_dragging = self.drag.is_dragging();
        let scrollbar = scrollbar(
            &colors,
            "jump-palette-scrollbar",
            &self.list_state,
            &self.drag,
        )
        .filter(|_| overflows)
        .map(|bar| {
            bar.top_0().on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.drag.press(&this.list_state, event.position);
                    cx.notify();
                }),
            )
        });
        let rows = div()
            .id("jump-palette-list")
            .relative()
            .h(px(self.layout.view_height()))
            .overflow_hidden()
            .when(overflows, |rows| rows.pr(TRACK_WIDTH - px(8.)))
            .child(
                list(
                    self.list_state.clone(),
                    cx.processor(|this, line, _window, cx| this.line_element(line, cx)),
                )
                .size_full(),
            )
            .children(scrollbar);
        modal_layer_for(&colors, "jump-palette-scrim", &self.presence)
            .when(is_dragging, |layer| {
                layer.child(drag_listener(
                    cx.weak_entity(),
                    |this: &mut Self, pointer, cx| {
                        this.drag.drag_to(&this.list_state, pointer);
                        cx.notify();
                    },
                    |this: &mut Self, _, cx| {
                        this.drag.release(&this.list_state);
                        cx.notify();
                    },
                ))
            })
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close(window, cx)),
            )
            .child(rise_for(
                overlay_panel(&colors)
                    .id("jump-palette")
                    .key_context(Self::KEY_CONTEXT)
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_key_down(cx.listener(Self::on_key_down))
                    .mt(px(80.))
                    .w(px(720.))
                    .h_auto()
                    .child(search_row(&colors, self.query_box(cx), "", false, None))
                    .child(div().py(colors.sizes.space.s2).flex().flex_col().child(rows).when(
                        self.entry_count == 0,
                        |list| {
                            list.child(
                                div().px(colors.sizes.space.s4).py(colors.sizes.space.s3).text_color(colors.muted_text).child(
                                    "Nothing matches. Try part of a file, symbol or step name, or > for actions.",
                                ),
                            )
                        },
                    ))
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
                            .child(key_hint(&colors, &[KeyLabel::Icon(Icon::Enter)], "open"))
                            .child(key_hint(&colors, &[KeyLabel::Text("esc")], "close"))
                            .child(div().flex_1())
                            .child(key_hint(&colors, &[KeyLabel::Text(">")], "actions only")),
                    ),
                "jump-palette-rise",
                &self.presence,
            ))
            .into_any_element()
    }
}
