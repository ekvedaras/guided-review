//! The Definition card: what a name hovered in a diff line means at its commit. The model is the
//! viewer's `DefinitionCard`, built once; this only draws it.

use crate::app::components::palette::WithTextSize;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Div, FontWeight, HighlightStyle, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, ScrollHandle, SharedString, Size, StatefulInteractiveElement, Styled,
    StyledText, Window, div, px,
};

use crate::navigation::ServerAnswer;
use crate::viewer::{
    CardRow, CodePane, CodeRun, DefinitionCard, DefinitionRow, FoundNames, NameTarget, PaneLine,
    ServerQuestion, UsageFile, UsageLine,
};

use crate::app::prose_selection::ProseSelections;

use super::button::{ButtonKind, ButtonSize, button};
use super::chip::chip;
use super::diff_view::with_selection;
use super::overlay::{overlay_panel, picker_row_at};
use super::palette::{Colors, Tone};
use super::scrollbar::TRACK_WIDTH;
use super::selectable_text::selectable_text;
use super::sidebar_row::RowPlace;

const NAME_CARD_WIDTH: f32 = 640.;
/// The code pane's width, added to the card's when it has code to show.
const CODE_PANE_WIDTH: f32 = 520.;
/// How tall the lists are before they scroll, where the window has the room.
const NAME_CARD_LISTS_HEIGHT: Pixels = px(400.);
/// What the card holds besides the lists: its header, a question, a few notes and the gap to the name.
const ROUND_THE_LISTS: Pixels = px(110.);
const LEAST_LISTS_HEIGHT: Pixels = px(120.);
/// The room in which the card has its lists at their tallest.
pub const NAME_CARD_TALLEST: Pixels = px(510.);
const CODE_LINE_HEIGHT: f32 = 19.;
const CODE_TOP: f32 = 8.;
const DOC_LINES: usize = 2;
/// Wide enough for five digits of a line number in the code font at `text_xs`.
const LINE_GUTTER: f32 = 40.;

/// What a click on a row of the card does: jumps in the tour or opens the code.
pub type OnNameTarget = Rc<dyn Fn(&NameTarget, &mut Window, &mut App)>;

/// What the pointer coming onto a row of the card does: the code pane follows it.
pub type OnCardRow = Rc<dyn Fn(CardRow, &mut Window, &mut App)>;

/// What a click on Yes or No under the card's question does.
pub type OnServerAnswer = Rc<dyn Fn(ServerAnswer, &mut Window, &mut App)>;

/// What a press on the code does: the card stays while the press drags a selection over it.
pub type OnCodePress = Rc<dyn Fn(&mut Window, &mut App)>;

/// What a click and the pointer on its rows do, the row the code pane follows, and how far the
/// pane is scrolled.
pub struct CardActions<'a> {
    pub on_open: &'a OnNameTarget,
    pub on_answer: &'a OnServerAnswer,
    pub on_row: &'a OnCardRow,
    pub followed: Option<CardRow>,
    pub code_scroll: &'a ScrollHandle,
    /// Drawn over the pane's edges.
    pub code_scrollbars: Vec<AnyElement>,
    pub on_code_press: &'a OnCodePress,
}

/// `room` is what the window leaves for the card beside the name, so a small window shrinks it.
pub fn name_card(
    colors: &Colors,
    card: &DefinitionCard,
    actions: CardActions,
    room: Size<Pixels>,
    cx: &mut App,
) -> Div {
    let CardActions {
        on_open,
        on_answer,
        on_row,
        followed,
        code_scroll,
        code_scrollbars,
        on_code_press,
    } = actions;
    let panel = overlay_panel(colors)
        .w(px(NAME_CARD_WIDTH))
        .max_w(room.width);
    match card {
        DefinitionCard::Loading { says, .. } | DefinitionCard::Waiting { says, .. } => {
            panel.child(line(
                colors,
                colors.muted_text,
                SharedString::from(Arc::clone(says)),
            ))
        }
        DefinitionCard::Failed { says, .. } => panel.child(line(
            colors,
            colors.danger,
            SharedString::from(Arc::clone(says)),
        )),
        DefinitionCard::Found(found) => {
            let lists_height =
                (room.height - ROUND_THE_LISTS).clamp(LEAST_LISTS_HEIGHT, NAME_CARD_LISTS_HEIGHT);
            let lists = div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(header(colors, found))
                .children(
                    found
                        .question
                        .as_ref()
                        .map(|question| question_band(colors, question, on_answer)),
                )
                .child(found_lists(colors, found, lists_height, (on_open, on_row)));
            match found.code_pane(followed).filter(|_| found.shows_code()) {
                Some(pane) => panel
                    .w(px(NAME_CARD_WIDTH + CODE_PANE_WIDTH))
                    .flex_row()
                    .child(lists)
                    .child(code_pane(
                        colors,
                        pane,
                        code_height(found).min(lists_height),
                        (code_scroll, code_scrollbars),
                        on_code_press,
                        cx,
                    )),
                None => panel.child(lists),
            }
        }
    }
}

fn line(colors: &Colors, color: gpui::Rgba, text: SharedString) -> Div {
    div()
        .px(colors.sizes.space.s4)
        .py(colors.sizes.space.s3)
        .with_text_size(colors.sizes.text.body)
        .text_color(color)
        .child(text)
}

fn header(colors: &Colors, found: &FoundNames) -> Div {
    div()
        .flex_none()
        .px(colors.sizes.space.s4)
        .py(colors.sizes.space.s2)
        .flex()
        .items_baseline()
        .justify_between()
        .gap(colors.sizes.space.s4)
        .border_b_1()
        .border_color(colors.subtle_border)
        .child(
            div()
                .min_w_0()
                .truncate()
                .line_height(colors.sizes.line.body)
                .font_family(colors.fonts.code)
                .with_text_size(colors.sizes.text.body)
                .font_weight(FontWeight::SEMIBOLD)
                .child(SharedString::from(found.word.shared_text())),
        )
        .child(
            div()
                .flex_none()
                .whitespace_nowrap()
                .with_text_size(colors.sizes.text.caption)
                .text_color(colors.muted_text)
                .child(SharedString::from(Arc::clone(&found.counts))),
        )
}

fn question_band(colors: &Colors, question: &ServerQuestion, on_answer: &OnServerAnswer) -> Div {
    let answer_button = |id: &'static str, label: &'static str, answer: ServerAnswer| {
        let on_answer = Rc::clone(on_answer);
        button(colors, id, ButtonKind::Secondary, ButtonSize::Small)
            .aria_label(label)
            .on_click(move |_, window, cx| on_answer(answer, window, cx))
            .child(label)
    };
    div()
        .flex_none()
        .px(colors.sizes.space.s4)
        .py(colors.sizes.space.s2)
        .flex()
        .items_center()
        .justify_between()
        .gap(colors.sizes.space.s4)
        .border_b_1()
        .border_color(colors.subtle_border)
        .bg(colors.header_band())
        .with_text_size(colors.sizes.text.caption)
        .child(
            div()
                .min_w_0()
                .child(SharedString::from(Arc::clone(&question.says))),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .gap(colors.sizes.space.s2)
                .child(answer_button(
                    "name-card-servers-yes",
                    "Yes",
                    ServerAnswer::Yes,
                ))
                .child(answer_button(
                    "name-card-servers-no",
                    "No",
                    ServerAnswer::No,
                )),
        )
}

fn found_lists(
    colors: &Colors,
    found: &FoundNames,
    height: Pixels,
    (on_open, on_row): (&OnNameTarget, &OnCardRow),
) -> Div {
    let nothing_found = found.definitions.is_empty() && found.usages.is_empty();
    let both = !found.definitions.is_empty() && !found.usages.is_empty();
    let notes = (!found.note_lines.is_empty()).then(|| {
        div()
            .flex_none()
            .px(colors.sizes.space.s4)
            .py(colors.sizes.space.s2)
            .flex()
            .flex_col()
            .gap(colors.sizes.space.s0p5)
            .border_t_1()
            .border_color(colors.subtle_border)
            .bg(colors.header_band())
            .with_text_size(colors.sizes.text.caption)
            .text_color(colors.muted_text)
            .children(
                found
                    .note_lines
                    .iter()
                    .map(|line| div().child(SharedString::from(Arc::clone(line)))),
            )
    });
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .id("name-card-lists")
                .max_h(height)
                .overflow_y_scroll()
                .py(colors.sizes.space.s2)
                .flex()
                .flex_col()
                .when(found.definitions.is_empty(), |lists| {
                    lists.child(
                        div()
                            .flex_none()
                            .px(colors.sizes.space.s4)
                            .py(colors.sizes.space.s1)
                            .with_text_size(colors.sizes.text.caption)
                            .text_color(colors.muted_text)
                            .child(if nothing_found {
                                "Not found in the files searched"
                            } else {
                                "No definition found in the files searched"
                            }),
                    )
                })
                .children(
                    found
                        .definitions
                        .iter()
                        .enumerate()
                        .map(|(index, row)| definition_row(colors, index, row, (on_open, on_row))),
                )
                .when(both, |lists| {
                    lists.child(
                        div()
                            .flex_none()
                            .h(px(1.))
                            .mx(colors.sizes.space.s4)
                            .my(colors.sizes.space.s2)
                            .bg(colors.subtle_border),
                    )
                })
                .children(
                    found
                        .usages
                        .iter()
                        .enumerate()
                        .map(|(index, file)| usage_file(colors, index, file, (on_open, on_row))),
                )
                .children(found.more_usages.as_ref().map(|label| {
                    div()
                        .flex_none()
                        .px(colors.sizes.space.s4)
                        .pt(colors.sizes.space.s2)
                        .pb(colors.sizes.space.s1)
                        .with_text_size(colors.sizes.text.caption)
                        .text_color(colors.muted_text)
                        .child(SharedString::from(Arc::clone(label)))
                })),
        )
        .children(notes)
}

fn definition_row(
    colors: &Colors,
    index: usize,
    row: &DefinitionRow,
    (on_open, on_row): (&OnNameTarget, &OnCardRow),
) -> impl IntoElement {
    let (target, on_open) = (row.target.clone(), Rc::clone(on_open));
    let on_row = Rc::clone(on_row);
    picker_row_at(colors, ("name-definition", index), RowPlace::Apart, None)
        .flex_none()
        .py(colors.sizes.space.s1p5)
        .flex_col()
        .items_stretch()
        .gap(colors.sizes.space.s0p5)
        .aria_label(format!("Open definition in {}", row.place))
        .on_click(move |_, window, cx| on_open(&target, window, cx))
        .on_hover(move |hovered, window, cx| {
            if *hovered {
                on_row(CardRow::Definition(index), window, cx);
            }
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(colors.sizes.space.s2)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family(colors.fonts.code)
                        .with_text_size(colors.sizes.text.body)
                        .child(code_text(colors, &row.signature, &row.signature_runs)),
                )
                .when(row.in_pr, |top| {
                    top.child(chip(colors, Tone::Accent).child("in this PR"))
                }),
        )
        .children(row.doc.clone().map(|doc| {
            div()
                .with_text_size(colors.sizes.text.caption)
                .text_color(colors.muted_text)
                .line_clamp(DOC_LINES)
                .child(SharedString::from(doc))
        }))
        .child(
            div()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis_start()
                .font_family(colors.fonts.code)
                .with_text_size(colors.sizes.text.caption)
                .text_color(colors.muted_text)
                .child(SharedString::from(Arc::clone(&row.place))),
        )
}

fn usage_file(
    colors: &Colors,
    index: usize,
    file: &UsageFile,
    (on_open, on_row): (&OnNameTarget, &OnCardRow),
) -> Div {
    let (target, open_file) = (file.target.clone(), Rc::clone(on_open));
    div()
        .flex_none()
        .flex()
        .flex_col()
        .when(index > 0, Styled::mt_1)
        .child(
            picker_row_at(colors, ("name-usage-file", index), RowPlace::Apart, None)
                .py(colors.sizes.space.s1)
                .gap(colors.sizes.space.s2)
                .font_family(colors.fonts.code)
                .with_text_size(colors.sizes.text.caption)
                .aria_label(format!("Open {}", file.name))
                .on_click(move |_, window, cx| open_file(&target, window, cx))
                .child(
                    div()
                        .flex_none()
                        .max_w(px(280.))
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(SharedString::from(Arc::clone(&file.name))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis_start()
                        .text_color(colors.muted_text)
                        .child(SharedString::from(Arc::clone(&file.folder))),
                )
                .child(
                    div()
                        .flex_none()
                        .text_color(colors.muted_text)
                        .child(SharedString::from(Arc::clone(&file.count))),
                ),
        )
        .children(
            file.lines
                .iter()
                .enumerate()
                .map(|(line, row)| usage_line(colors, (index, line), row, (on_open, on_row))),
        )
}

fn usage_line(
    colors: &Colors,
    (file, line): (usize, usize),
    row: &UsageLine,
    (on_open, on_row): (&OnNameTarget, &OnCardRow),
) -> impl IntoElement {
    let (target, on_open) = (row.target.clone(), Rc::clone(on_open));
    let on_row = Rc::clone(on_row);
    picker_row_at(
        colors,
        ("name-usage-line", file * 1000 + line),
        RowPlace::Apart,
        None,
    )
    .flex_none()
    .py(colors.sizes.space.s0p5)
    .gap(colors.sizes.space.s3)
    .font_family(colors.fonts.code)
    .with_text_size(colors.sizes.text.caption)
    .aria_label(format!("Open line {}", row.number))
    .on_click(move |_, window, cx| on_open(&target, window, cx))
    .on_hover(move |hovered, window, cx| {
        if *hovered {
            on_row(CardRow::Usage { file, line }, window, cx);
        }
    })
    .child(
        div()
            .flex_none()
            .w(px(LINE_GUTTER))
            .text_right()
            .text_color(colors.muted_text)
            .child(SharedString::from(Arc::clone(&row.number))),
    )
    .child(div().flex_1().min_w_0().truncate().child(code_text(
        colors,
        &row.snippet.text,
        &row.snippet.runs,
    )))
}

/// The code beside the lists: lines coloured like the diff, scrolling both ways inside the card;
/// a long line runs on past the pane instead of being cut.
///
/// The scroll area is a flex row that does not stretch its child, so the lines' block is as wide
/// as its longest line: gpui scrolls only as far as its children's bounds reach past its own
/// (`content_size` in gpui's `div.rs`), and a block child is only as wide as the pane.
///
/// It lies absolute in a box that is at least `least_height` and grows with the card: code shorter than the lists scrolls under the pointer anywhere in the pane.
pub fn code_pane(
    colors: &Colors,
    pane: &CodePane,
    least_height: Pixels,
    (scroll, scrollbars): (&ScrollHandle, Vec<AnyElement>),
    on_press: &OnCodePress,
    cx: &mut App,
) -> Div {
    let body = SharedString::from(Arc::clone(&pane.place));
    ProseSelections::body_drawn(&body, cx);
    let on_press = Rc::clone(on_press);
    div()
        .w(px(CODE_PANE_WIDTH))
        .flex_none()
        .flex()
        .flex_col()
        .border_l_1()
        .border_color(colors.subtle_border)
        .child(
            div()
                .flex_none()
                .px(colors.sizes.space.s4)
                .py(colors.sizes.space.s2)
                .border_b_1()
                .border_color(colors.subtle_border)
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis_start()
                .line_height(colors.sizes.line.body)
                .font_family(colors.fonts.code)
                .with_text_size(colors.sizes.text.caption)
                .text_color(colors.muted_text)
                .child(SharedString::from(Arc::clone(&pane.place))),
        )
        .child(
            div()
                .relative()
                .flex_1()
                .min_h(least_height)
                .child(
                    div()
                        .id(body.clone())
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| on_press(window, cx))
                        .track_scroll(scroll)
                        .absolute()
                        .size_full()
                        .flex()
                        .items_start()
                        .overflow_scroll()
                        .pt(px(CODE_TOP))
                        .pb(TRACK_WIDTH)
                        .font_family(colors.fonts.code)
                        .with_text_size(colors.sizes.text.caption)
                        .line_height(px(CODE_LINE_HEIGHT))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_none()
                                .min_w_full()
                                .children(pane.lines.iter().enumerate().map(|(index, line)| {
                                    let marked = pane.marked == Some(index);
                                    pane_line(colors, &body, line, marked, cx)
                                }))
                                .when(pane.cut, |lines| {
                                    lines.child(
                                        div()
                                            .flex_none()
                                            .pl(px(LINE_GUTTER + 24.))
                                            .text_color(colors.muted_text)
                                            .child("…"),
                                    )
                                }),
                        ),
                )
                .children(scrollbars),
        )
}

/// The longest code any row shows, with the space above and below it, where the sideways scrollbar lies:
/// the card is as tall whichever row the pane follows, so no row moves from under the pointer.
fn code_height(found: &FoundNames) -> Pixels {
    let lines = found.most_code_lines() as f32;
    px(CODE_TOP + lines * CODE_LINE_HEIGHT) + TRACK_WIDTH
}

/// The code takes all the width right of its number, so a drag past a line's end still selects on it.
fn pane_line(
    colors: &Colors,
    body: &SharedString,
    line: &PaneLine,
    marked: bool,
    cx: &mut App,
) -> Div {
    let text = SharedString::from(Arc::clone(&line.text));
    let row = ProseSelections::text_drawn(body, text.clone(), cx);
    let runs = code_highlights(colors, &line.runs);
    let highlights = match ProseSelections::range_on(body, row, text.len(), cx) {
        Some(selected) => with_selection(&runs, selected, colors.text_selection),
        None => runs,
    };
    let code = StyledText::new(text).with_highlights(highlights);
    let layout = code.layout().clone();
    div()
        .flex_none()
        .flex()
        .gap(colors.sizes.space.s3)
        .px(colors.sizes.space.s4)
        .when(marked, |row| row.bg(colors.current))
        .child(
            div()
                .flex_none()
                .w(px(LINE_GUTTER))
                .text_right()
                .text_color(colors.muted_text)
                .child(SharedString::from(Arc::clone(&line.number))),
        )
        .child(
            div()
                .flex_grow(1.)
                .flex_shrink_0()
                .whitespace_nowrap()
                .child(selectable_text(
                    code.into_any_element(),
                    Some((body.clone(), row)),
                    layout,
                )),
        )
}

/// The text coloured like the diff's code; the hovered name is semibold in its own colour.
fn code_text(colors: &Colors, text: &Arc<str>, runs: &[CodeRun]) -> StyledText {
    StyledText::new(SharedString::from(Arc::clone(text)))
        .with_highlights(code_highlights(colors, runs))
}

fn code_highlights(colors: &Colors, runs: &[CodeRun]) -> Vec<(Range<usize>, HighlightStyle)> {
    runs.iter()
        .map(|run| {
            let color = run
                .capture
                .map_or(colors.text, |capture| colors.code(capture));
            let style = HighlightStyle {
                color: Some(color.into()),
                font_weight: run.is_name.then_some(FontWeight::SEMIBOLD),
                ..HighlightStyle::default()
            };
            (run.range.clone(), style)
        })
        .collect()
}
