use crate::app::components::palette::WithTextSize;
use gpui::Image;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Div, FontStyle, FontWeight, HighlightStyle, InteractiveElement,
    InteractiveText, IntoElement, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement, StrikethroughStyle, Styled, StyledText, TextLayout, UnderlineStyle,
    Window, canvas, div, fill, img, point, px,
};
use std::path::Path;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use crate::app::active_session::{details_are_open, toggle_details};
use crate::app::code_links::open_link;
use crate::app::prose_selection::ProseSelections;
use crate::app::web_pictures::{WebPicture, WebPictures};
use crate::image_facts::{PixelSize, is_svg_path};
use crate::viewer::{
    AlertKind, Block, Capture, CellPart, ColumnAlignment, FenceLine, Markdown, Run, Span, Table,
    TableCell, byte_runs, fence_lines,
};

use super::diagram::{DiagramSet, DiagramView};
use super::diff_view::{laid_over, with_selection};
use super::icon::{Icon, icon, sized_icon};
use super::matched_text::match_style;
use super::motion::turn_to;
use super::palette::{Colors, Tone, inside_edge};
use super::picture_zoom::{ZoomedPicture, zoom_picture};
use super::selectable_text::selectable_text;
use super::svg_picture;

/// The mark before an item of a list without numbers: a small dot, centred on the item's first line.
pub fn bullet(colors: &Colors, line_height: gpui::Pixels) -> Div {
    div()
        .flex_none()
        .h(line_height)
        .flex()
        .items_center()
        .child(div().size(px(5.)).rounded_full().bg(colors.muted_text))
}

/// The `<details>` the reader opened, by the key of the body they are in. Kept in one place, not in each
/// body, so the layout can see them: an open one makes its row taller.
#[derive(Default)]
pub struct OpenDetails(HashSet<String>);

impl OpenDetails {
    pub fn is_open(&self, key: &str) -> bool {
        self.0.contains(key)
    }

    pub fn toggle(&mut self, key: &str) {
        if !self.0.remove(key) {
            self.0.insert(key.to_owned());
        }
    }

    /// The open ones whose key starts with `prefix`, in a fixed order.
    pub fn open_under(&self, prefix: &str) -> Vec<String> {
        let mut open: Vec<String> = self
            .0
            .iter()
            .filter(|key| key.starts_with(prefix))
            .cloned()
            .collect();
        open.sort();
        open
    }
}

/// Texts parsed once and shared by every frame that draws them. Keyed by the source text itself, so a
/// changed text is a new key and is parsed again; nothing is served stale.
struct ParsedTexts<T> {
    by_source: HashMap<Box<str>, Rc<T>>,
}

impl<T> ParsedTexts<T> {
    /// More distinct texts than a review shows at once; past it the memo starts over instead of growing.
    const MOST: usize = 4096;

    fn new() -> Self {
        Self {
            by_source: HashMap::new(),
        }
    }

    fn get_or_parse(&mut self, source: &str, parse: impl FnOnce(&str) -> T) -> Rc<T> {
        if let Some(parsed) = self.by_source.get(source) {
            return Rc::clone(parsed);
        }
        if self.by_source.len() >= Self::MOST {
            self.by_source.clear();
        }
        let parsed = Rc::new(parse(source));
        self.by_source.insert(source.into(), Rc::clone(&parsed));
        parsed
    }
}

thread_local! {
    static PARSED_MARKDOWN: RefCell<ParsedTexts<PreparedMarkdown>> = RefCell::new(ParsedTexts::new());
    static PARSED_INLINE: RefCell<ParsedTexts<InlineText>> = RefCell::new(ParsedTexts::new());
}

/// Keeps prose at a readable line length in a wide window, in comments and findings as on the page;
/// code, diagrams and tables still take the full width.
pub const READING_WIDTH: gpui::Pixels = px(760.);

/// The markdown of `source`, parsed on its first draw and shared after that.
pub fn parsed_markdown(source: &str) -> Rc<PreparedMarkdown> {
    PARSED_MARKDOWN.with_borrow_mut(|parsed| {
        parsed.get_or_parse(source, |source| {
            PreparedMarkdown::of(Markdown::parse(source))
        })
    })
}

/// A parsed body with everything drawing it needs made once: text joined, headings made bold, code lines
/// cut and their colours checked, a suggestion's added lines split. Drawing only borrows it.
#[derive(Debug, PartialEq)]
pub struct PreparedMarkdown {
    pub(super) markdown: Markdown,
    blocks: Vec<PreparedBlock>,
}

impl PreparedMarkdown {
    pub fn of(markdown: Markdown) -> Self {
        let blocks = prepare(&markdown.blocks);
        Self { markdown, blocks }
    }

    pub fn diagrams(&self) -> Vec<&str> {
        self.markdown.diagrams()
    }

    #[cfg(feature = "snapshots")]
    /// The keys `MarkdownView` gives its top-level `<details>` folds when drawn under `key`.
    pub fn fold_keys(&self, key: &str) -> Vec<String> {
        self.blocks
            .iter()
            .enumerate()
            .filter(|(_, block)| matches!(block, PreparedBlock::Details { .. }))
            .map(|(index, _)| format!("{key}-{index}"))
            .collect()
    }

    #[cfg(feature = "snapshots")]
    /// Its first picture outside any list, quote or fold.
    pub fn first_picture(&self) -> Option<ZoomedPicture> {
        self.blocks.iter().find_map(PreparedBlock::zoomed)
    }
}

impl std::hash::Hash for PreparedMarkdown {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.markdown.hash(state);
    }
}

#[derive(Debug, PartialEq)]
enum PreparedBlock {
    Text {
        text: Rc<InlineText>,
        scale: f32,
    },
    List {
        first_number: Option<u64>,
        items: Vec<Vec<Self>>,
    },
    Code {
        lines: Vec<CodeLine>,
    },
    /// Drawn as code where the view has no diagram for it.
    Diagram {
        source: Arc<str>,
        lines: Vec<CodeLine>,
    },
    /// Drawn as a diff against the commented lines when there are some, as plain code when not.
    Suggestion {
        added: Vec<SharedString>,
        lines: Vec<CodeLine>,
    },
    Quote(Vec<Self>),
    Alert {
        kind: AlertKind,
        body: Vec<Self>,
    },
    Details {
        summary: Rc<InlineText>,
        body: Vec<Self>,
    },
    Rule,
    Table(PreparedTable),
    /// Drawn while it is fetched, and once fetched; else its alt text links to it.
    WebPicture {
        url: SharedString,
        alt: Rc<InlineText>,
    },
    Picture {
        path: Arc<Path>,
        /// An SVG drawn by the app, since gpui draws the emoji in it as boxes. `None` for any
        /// other picture, and for an SVG that did not draw: gpui then reads the file.
        drawn: Option<Arc<Image>>,
        /// Width over height, so the picture's room is kept before it loads.
        ratio: f32,
        /// Its width at the screen's two pixels to a point, the widest it is drawn.
        widest: f32,
    },
}

impl PreparedBlock {
    fn zoomed(&self) -> Option<ZoomedPicture> {
        match self {
            Self::Picture {
                path,
                drawn,
                ratio,
                widest,
            } => Some(ZoomedPicture {
                path: Arc::clone(path),
                drawn: drawn.clone(),
                ratio: *ratio,
                pixel_width: if is_svg_path(&path.to_string_lossy()) {
                    f32::INFINITY
                } else {
                    widest * 2.
                },
            }),
            _ => None,
        }
    }
}

/// A table with its cells made into text once and its columns weighed by what they hold.
#[derive(Debug, PartialEq)]
struct PreparedTable {
    columns: Vec<TableColumn>,
    header: Vec<PreparedCell>,
    rows: Vec<Vec<PreparedCell>>,
    /// About what the cells take on one line each, so a small table is not stretched across the
    /// column, and a large one wraps inside its cells.
    natural_width: f32,
}

#[derive(Debug, PartialEq)]
struct PreparedCell {
    parts: Vec<PreparedCellPart>,
}

#[derive(Debug, PartialEq)]
enum PreparedCellPart {
    Text(Rc<InlineText>),
    WebPicture {
        url: SharedString,
        alt: Rc<InlineText>,
    },
}

impl PreparedCell {
    fn of(cell: Option<&TableCell>, bold: bool) -> Self {
        let parts = cell.map_or_default(|cell| {
            cell.parts
                .iter()
                .map(|part| match part {
                    CellPart::Text(runs) => {
                        let runs: Vec<Run> = runs
                            .iter()
                            .map(|run| Run {
                                bold: run.bold || bold,
                                ..run.clone()
                            })
                            .collect();
                        PreparedCellPart::Text(Rc::new(InlineText::of(&runs)))
                    }
                    CellPart::WebPicture { url, alt } => PreparedCellPart::WebPicture {
                        url: SharedString::from(url.clone()),
                        alt: picture_alt(url, alt),
                    },
                })
                .collect()
        });
        Self { parts }
    }

    /// In `text_units`; a picture weighs as text half the picture room wide, so a before and after
    /// pair of screenshots shares the room.
    fn width_units(&self) -> f32 {
        self.parts
            .iter()
            .map(|part| match part {
                PreparedCellPart::Text(text) => text.width_units(),
                PreparedCellPart::WebPicture { .. } => PreparedTable::PICTURE_WEIGHT,
            })
            .fold(0., f32::max)
    }

    fn widest_word_units(&self) -> f32 {
        self.parts
            .iter()
            .map(|part| match part {
                PreparedCellPart::Text(text) => text.widest_word_units(),
                PreparedCellPart::WebPicture { .. } => 0.,
            })
            .fold(0., f32::max)
    }
}

#[derive(Debug, PartialEq)]
struct TableColumn {
    alignment: ColumnAlignment,
    /// Its widest cell in characters (wide ones count double): the column's share of the width.
    weight: f32,
    /// Its longest word, which the column never narrows past, so a header is not broken mid-word.
    least_width: f32,
}

impl TableColumn {
    fn least_width(&self) -> f32 {
        self.least_width * PreparedTable::CHARACTER_WIDTH * 1.1 + PreparedTable::CELL_FRAME
    }

    fn natural_width(&self) -> f32 {
        self.weight * PreparedTable::CHARACTER_WIDTH + PreparedTable::CELL_FRAME
    }
}

impl PreparedTable {
    /// Points one character of the longest cell takes at `text_sm`; a guess, as text is not measured here.
    const CHARACTER_WIDTH: f32 = 7.5;
    /// Padding on both sides of a cell plus its divider.
    const CELL_FRAME: f32 = 25.;
    /// Even an empty column keeps this much of the width.
    const LEAST_WEIGHT: f32 = 5.;
    const PICTURE_WEIGHT: f32 = PICTURE_ROOM / 2. / Self::CHARACTER_WIDTH;

    fn of(table: &Table) -> Self {
        let columns = table.alignments.len().max(table.header.len());
        let cells = |row: &[TableCell], bold: bool| -> Vec<PreparedCell> {
            (0..columns)
                .map(|column| PreparedCell::of(row.get(column), bold))
                .collect()
        };
        let header = cells(&table.header, true);
        let rows: Vec<_> = table.rows.iter().map(|row| cells(row, false)).collect();
        let cells_of = |column: usize| {
            std::iter::once(&header)
                .chain(&rows)
                .filter_map(move |row| row.get(column))
        };
        let columns: Vec<_> = (0..columns)
            .map(|column| TableColumn {
                alignment: table.alignments.get(column).copied().unwrap_or_default(),
                weight: cells_of(column)
                    .map(PreparedCell::width_units)
                    .fold(Self::LEAST_WEIGHT, f32::max),
                least_width: cells_of(column)
                    .map(PreparedCell::widest_word_units)
                    .fold(0., f32::max),
            })
            .collect();
        let natural_width = columns.iter().map(TableColumn::natural_width).sum();
        Self {
            columns,
            header,
            rows,
            natural_width,
        }
    }
}

/// Characters of `text`, those outside Latin counting double, as emoji and CJK are about twice as wide.
fn text_units(text: &str) -> f32 {
    text.chars()
        .map(|c| if u32::from(c) > 0x2000 { 2. } else { 1. })
        .sum()
}

#[derive(Debug, PartialEq)]
struct CodeLine {
    text: SharedString,
    /// Only the colours that cut the line on char boundaries.
    highlights: Vec<(Range<usize>, Capture)>,
    kind: FenceLine,
}

fn prepare(blocks: &[Block]) -> Vec<PreparedBlock> {
    blocks.iter().map(prepare_block).collect()
}

fn prepare_block(block: &Block) -> PreparedBlock {
    if let (Some(source), Block::Code { text, spans, .. }) = (block.diagram(), block) {
        return PreparedBlock::Diagram {
            source: source.into(),
            lines: code_lines(None, text, spans),
        };
    }
    match block {
        Block::Paragraph(runs) => PreparedBlock::Text {
            text: Rc::new(InlineText::of(runs)),
            scale: 1.0,
        },
        Block::Heading { level, text } => {
            let scale = [1.5, 1.3, 1.15, 1.05, 1.0, 1.0]
                .get(usize::from(level.saturating_sub(1)))
                .copied()
                .unwrap_or(1.0);
            let bold: Vec<Run> = text
                .iter()
                .map(|run| Run {
                    bold: true,
                    ..run.clone()
                })
                .collect();
            PreparedBlock::Text {
                text: Rc::new(InlineText::of(&bold)),
                scale,
            }
        }
        Block::List {
            first_number,
            items,
        } => PreparedBlock::List {
            first_number: *first_number,
            items: items.iter().map(|item| prepare(item)).collect(),
        },
        Block::Code {
            language,
            text,
            spans,
        } => {
            let lines = code_lines(language.as_deref(), text, spans);
            if language.as_deref() == Some("suggestion") {
                PreparedBlock::Suggestion {
                    added: text
                        .lines()
                        .map(|line| SharedString::from(line.to_owned()))
                        .collect(),
                    lines,
                }
            } else {
                PreparedBlock::Code { lines }
            }
        }
        Block::Quote(inner) => PreparedBlock::Quote(prepare(inner)),
        Block::Alert { kind, body } => PreparedBlock::Alert {
            kind: *kind,
            body: prepare(body),
        },
        Block::Details { summary, body } => PreparedBlock::Details {
            summary: Rc::new(InlineText::of(&details_title(summary))),
            body: prepare(body),
        },
        Block::Rule => PreparedBlock::Rule,
        Block::Table(table) => PreparedBlock::Table(PreparedTable::of(table)),
        Block::Picture {
            path,
            width,
            height,
            ..
        } => PreparedBlock::Picture {
            path: Arc::from(path.as_path()),
            drawn: drawn_svg(
                path,
                PixelSize {
                    width: *width,
                    height: *height,
                },
            ),
            ratio: *width as f32 / (*height).max(1) as f32,
            widest: *width as f32 / 2.,
        },
        Block::WebPicture { url, alt } => PreparedBlock::WebPicture {
            url: SharedString::from(url.clone()),
            alt: picture_alt(url, alt),
        },
    }
}

/// What a web picture shows while it is not drawn: its alt text, linked to it.
fn picture_alt(url: &str, alt: &str) -> Rc<InlineText> {
    Rc::new(InlineText::of(&[Run {
        text: if alt.is_empty() {
            "image".to_owned()
        } else {
            alt.to_owned()
        },
        link: Some(url.to_owned()),
        ..Run::default()
    }]))
}

/// Read here, once per summary text, not by gpui, which would draw some emoji of the SVG as boxes.
fn drawn_svg(path: &Path, natural_size: PixelSize) -> Option<Arc<Image>> {
    if !is_svg_path(&path.to_string_lossy()) {
        return None;
    }
    svg_picture::image(&std::fs::read(path).ok()?, natural_size)
}

fn details_title(summary: &[Run]) -> Vec<Run> {
    if summary.is_empty() {
        vec![Run {
            text: "Details".into(),
            ..Run::default()
        }]
    } else {
        summary.to_vec()
    }
}

fn code_lines(language: Option<&str>, text: &str, spans: &[Vec<Span>]) -> Vec<CodeLine> {
    text.lines()
        .zip(spans)
        .zip(fence_lines(language, text))
        .map(|((line, spans), kind)| CodeLine {
            kind,
            text: SharedString::from(line.to_owned()),
            highlights: spans
                .iter()
                .filter(|span| {
                    let range = span.range();
                    line.is_char_boundary(range.start) && line.is_char_boundary(range.end)
                })
                .map(|span| (span.range(), span.capture))
                .collect(),
        })
        .collect()
}

fn parsed_inline(source: &str) -> Rc<InlineText> {
    PARSED_INLINE.with_borrow_mut(|parsed| {
        parsed.get_or_parse(source, |source| {
            InlineText::of(&runs_of(&Markdown::parse(source).blocks))
        })
    })
}

/// A comment body: the one component every place that shows GitHub markdown uses.
/// `key` tells this body's `<details>` folds apart from the folds of other bodies.
#[derive(IntoElement)]
pub struct MarkdownView {
    key: SharedString,
    markdown: Rc<PreparedMarkdown>,
    /// The lines the comment is on, so a suggestion block shows as a diff against them.
    commented_lines: Arc<[Arc<str>]>,
    embeds: Embeds,
}

/// What a body shows in place of its own text: drawn diagrams, and something under each picture.
#[derive(Default)]
struct Embeds {
    diagrams: DiagramSet,
    under_picture: Option<UnderPicture>,
    /// The body's key, so its texts take part in the prose selection.
    selectable_as: Option<SharedString>,
}

/// Drawn under a picture of the tour's folder, by its path; `None` draws nothing.
pub type UnderPicture = Rc<dyn Fn(&Path, &mut App) -> Option<AnyElement>>;

impl MarkdownView {
    pub fn new(key: impl Into<SharedString>, markdown: Rc<PreparedMarkdown>) -> Self {
        Self {
            key: key.into(),
            markdown,
            commented_lines: Arc::new([]),
            embeds: Embeds::default(),
        }
    }

    /// Mermaid fences show as these diagrams; a fence with none in the set shows as code.
    pub fn with_diagrams(mut self, diagrams: DiagramSet) -> Self {
        self.embeds.diagrams = diagrams;
        self
    }

    pub fn under_each_picture(mut self, under_picture: UnderPicture) -> Self {
        self.embeds.under_picture = Some(under_picture);
        self
    }

    pub fn on_lines(mut self, commented_lines: Arc<[Arc<str>]>) -> Self {
        self.commented_lines = commented_lines;
        self
    }
}

impl RenderOnce for MarkdownView {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        ProseSelections::body_drawn(&self.key, cx);
        self.embeds.selectable_as = Some(self.key.clone());
        blocks(
            &self.markdown.blocks,
            &self.key,
            &self.commented_lines,
            &self.embeds,
            window,
            cx,
        )
    }
}

fn suggestion_view(colors: &Colors, removed: &[Arc<str>], added: &[SharedString]) -> AnyElement {
    let row = |line: SharedString, sign: &'static str, background: gpui::Rgba| {
        div()
            .flex()
            .gap(colors.sizes.space.s2)
            .bg(background)
            .whitespace_nowrap()
            .min_h(px(14.))
            .child(div().flex_none().w(px(12.)).child(sign))
            .child(line)
    };
    div()
        .flex()
        .flex_col()
        .rounded(px(colors.radii.control))
        .border_1()
        .border_color(colors.subtle_border)
        .bg(colors.code_ground)
        .font_family(colors.fonts.code)
        .with_text_size(colors.sizes.text.code)
        .overflow_hidden()
        .child(
            div()
                .px(colors.sizes.space.s2)
                .py(colors.sizes.space.s1)
                .rounded_t(px(inside_edge(colors.radii.control)))
                .bg(colors.header_band())
                .border_b_1()
                .border_color(colors.subtle_border)
                .text_color(colors.muted_text)
                .child("Suggested change"),
        )
        .children(removed.iter().map(|line| {
            row(
                SharedString::from(Arc::clone(line)),
                "-",
                colors.removed_line,
            )
        }))
        .children(
            added
                .iter()
                .map(|line| row(line.clone(), "+", colors.added_line)),
        )
        .into_any_element()
}

/// A suggestion shows as a diff only among the top-level blocks of a body, where `commented_lines` belong.
fn blocks(
    items: &[PreparedBlock],
    key: &str,
    commented_lines: &[Arc<str>],
    embeds: &Embeds,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let colors = Colors::active(cx);
    div()
        .flex()
        .flex_col()
        .gap(colors.sizes.space.s2)
        .children(items.iter().enumerate().map(|(index, block)| {
            block_element(
                block,
                &format!("{key}-{index}"),
                commented_lines,
                embeds,
                window,
                cx,
            )
        }))
        .into_any_element()
}

/// The width of a reviewer summary's text, the widest a picture in it is drawn.
const PICTURE_ROOM: f32 = 700.;

fn block_element(
    block: &PreparedBlock,
    key: &str,
    commented_lines: &[Arc<str>],
    embeds: &Embeds,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let colors = Colors::active(cx);
    match block {
        PreparedBlock::Text { text, scale } => div()
            .max_w(READING_WIDTH)
            .child(inline_text(
                &colors,
                text,
                key,
                *scale,
                embeds.selectable_as.as_ref(),
                cx,
            ))
            .into_any_element(),
        PreparedBlock::List {
            first_number,
            items,
        } => div()
            .flex()
            .flex_col()
            .gap(colors.sizes.space.s1)
            .children(items.iter().enumerate().map(|(index, item)| {
                let marker = match first_number {
                    Some(first) => div()
                        .text_right()
                        .child(format!("{}.", first + index as u64)),
                    None => div()
                        .flex()
                        .justify_end()
                        .child(bullet(&colors, colors.sizes.line.body)),
                };
                div()
                    .flex()
                    .gap(colors.sizes.space.s2)
                    .child(marker.flex_none().w(px(20.)))
                    .child(div().flex_1().min_w_0().child(blocks(
                        item,
                        &format!("{key}-{index}"),
                        &[],
                        embeds,
                        window,
                        cx,
                    )))
            }))
            .into_any_element(),
        PreparedBlock::Code { lines } => code_block(&colors, key, lines),
        PreparedBlock::Diagram { source, lines } => match embeds.diagrams.get(source) {
            Some(diagram) => DiagramView::new(diagram.clone()).into_any_element(),
            None => code_block(&colors, key, lines),
        },
        PreparedBlock::Suggestion { added, lines } => {
            if commented_lines.is_empty() {
                code_block(&colors, key, lines)
            } else {
                suggestion_view(&colors, commented_lines, added)
            }
        }
        PreparedBlock::Quote(inner) => div()
            .pl(colors.sizes.space.s3)
            .border_l_1()
            .border_color(colors.border)
            .text_color(colors.muted_text)
            .child(blocks(inner, key, &[], embeds, window, cx))
            .into_any_element(),
        PreparedBlock::Alert { kind, body } => {
            let (sign, tone) = alert_look(*kind);
            let mark = colors.mark(tone);
            div()
                .pl(colors.sizes.space.s3)
                .border_l_2()
                .border_color(mark)
                .flex()
                .flex_col()
                .gap(colors.sizes.space.s1p5)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(colors.sizes.space.s2)
                        .text_color(colors.tone(tone).text)
                        .font_weight(FontWeight::MEDIUM)
                        .child(icon(sign, mark))
                        .child(kind.title()),
                )
                .child(blocks(body, key, &[], embeds, window, cx))
                .into_any_element()
        }
        PreparedBlock::Details { summary, body } => details(summary, body, key, embeds, window, cx),
        PreparedBlock::Rule => div().h(px(1.)).bg(colors.subtle_border).into_any_element(),
        PreparedBlock::WebPicture { url, alt } => web_picture(&colors, url, alt, key, embeds, cx),
        PreparedBlock::Table(table) => table_view(&colors, table, key, embeds, cx),
        PreparedBlock::Picture {
            path,
            drawn,
            ratio,
            widest,
        } => {
            // A size of its own: one taken from the box's width is measured before that width is
            // known, and the room kept is then that of the widest picture.
            let width = widest.min(PICTURE_ROOM);
            let zoomed = block.zoomed();
            let on_page = Rc::new(Cell::new(None));
            let measured = Rc::clone(&on_page);
            let picture = div()
                .id(SharedString::from(format!("picture-{key}")))
                .relative()
                .self_start()
                .max_w_full()
                .cursor_pointer()
                .role(gpui::Role::Button)
                .aria_label("Zoom picture")
                .on_click(move |_, window, cx| {
                    if let Some(zoomed) = &zoomed {
                        zoom_picture(zoomed.clone(), on_page.get(), window, cx);
                    }
                })
                .child(
                    canvas(
                        move |bounds, _, _| measured.set(Some(bounds)),
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
                .child(
                    match drawn {
                        Some(drawn) => img(Arc::clone(drawn)),
                        None => img(Arc::clone(path)),
                    }
                    .w(px(width))
                    .h(px(width / ratio))
                    .max_w_full()
                    .rounded(px(colors.radii.inner)),
                );
            div()
                .flex()
                .flex_col()
                .gap(colors.sizes.space.s1)
                .child(picture)
                .children(
                    embeds
                        .under_picture
                        .as_ref()
                        .and_then(|under| under(path, cx)),
                )
                .into_any_element()
        }
    }
}

/// A picture of the code host's store at its own size, as GitHub draws it, up to the picture room;
/// a click opens it on the host. Until it is fetched, room for it says so.
fn web_picture(
    colors: &Colors,
    url: &SharedString,
    alt: &Rc<InlineText>,
    key: &str,
    embeds: &Embeds,
    cx: &mut App,
) -> AnyElement {
    match WebPictures::picture(url, cx) {
        WebPicture::Link => inline_text(colors, alt, key, 1.0, embeds.selectable_as.as_ref(), cx),
        WebPicture::Fetching => div()
            .w(px(PICTURE_ROOM / 2.))
            .h(px(PICTURE_ROOM / 4.))
            .max_w_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(colors.radii.inner))
            .border_1()
            .border_color(colors.subtle_border)
            .bg(colors.surface)
            .text_color(colors.muted_text)
            .child("Loading picture…")
            .into_any_element(),
        WebPicture::Shown(shown) => {
            // GitHub keeps screenshots at the screen's pixels, twice the points of a Retina screen.
            let width = (shown.width as f32 / 2.).min(PICTURE_ROOM);
            let ratio = shown.width as f32 / shown.height.max(1) as f32;
            let zoomed = ZoomedPicture {
                path: Arc::from(Path::new(url.as_ref())),
                drawn: Some(Arc::clone(&shown.image)),
                ratio,
                pixel_width: shown.width as f32,
            };
            let on_page = Rc::new(Cell::new(None));
            let measured = Rc::clone(&on_page);
            div()
                .id(SharedString::from(format!("web-picture-{key}")))
                .relative()
                .self_start()
                .max_w_full()
                .cursor_pointer()
                .role(gpui::Role::Button)
                .aria_label("Zoom picture")
                .on_click(move |_, window, cx| {
                    zoom_picture(zoomed.clone(), on_page.get(), window, cx);
                })
                .child(
                    canvas(
                        move |bounds, _, _| measured.set(Some(bounds)),
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
                .child(
                    img(shown.image)
                        .w(px(width))
                        .h(px(width / ratio))
                        .max_w_full()
                        .rounded(px(colors.radii.inner)),
                )
                .into_any_element()
        }
    }
}

/// Wraps inside its cells rather than scrolling: a summary's table is prose, and a column scrolled
/// out of sight hides what the reviewer is meant to read. Columns share the width by their longest cell.
fn table_view(
    colors: &Colors,
    table: &PreparedTable,
    key: &str,
    embeds: &Embeds,
    cx: &mut App,
) -> AnyElement {
    let mut row =
        |cells: &[PreparedCell], row_key: String, ground: Option<gpui::Rgba>, first: bool| {
            let row = div().flex().w_full().when_some(ground, Styled::bg);
            let row = if first {
                row.rounded_t(px(inside_edge(colors.radii.control)))
            } else {
                row.border_t_1().border_color(colors.subtle_border)
            };
            row.children(cells.iter().zip(&table.columns).enumerate().map(
                |(index, (cell, column))| {
                    let mut cell_view = div()
                        .flex_basis(px(column.natural_width()))
                        .min_w(px(column.least_width()))
                        .px(colors.sizes.space.s3)
                        .py(colors.sizes.space.s1)
                        .when(index > 0, |cell| {
                            cell.border_l_1().border_color(colors.subtle_border)
                        })
                        .flex()
                        .flex_col()
                        .gap(colors.sizes.space.s1)
                        .children(cell.parts.iter().enumerate().map(|(part, shown)| {
                            let part_key = format!("{row_key}-{index}-{part}");
                            match shown {
                                PreparedCellPart::Text(text) => styled_text(
                                    colors,
                                    text,
                                    &part_key,
                                    embeds.selectable_as.as_ref(),
                                    Tone::Neutral,
                                    &[],
                                    cx,
                                ),
                                PreparedCellPart::WebPicture { url, alt } => {
                                    web_picture(colors, url, alt, &part_key, embeds, cx)
                                }
                            }
                        }));
                    cell_view.style().flex_grow = Some(column.weight);
                    match column.alignment {
                        ColumnAlignment::Left => cell_view,
                        ColumnAlignment::Center => cell_view.text_center(),
                        ColumnAlignment::Right => cell_view.text_right(),
                    }
                },
            ))
        };
    div()
        .id(SharedString::from(format!("table-{key}")))
        .flex()
        .flex_col()
        .w_full()
        .max_w(px(table.natural_width))
        .rounded(px(colors.radii.control))
        .border_1()
        .border_color(colors.subtle_border)
        .with_text_size(colors.sizes.text.body)
        .child(row(
            &table.header,
            format!("{key}-head"),
            Some(colors.inset),
            true,
        ))
        .children(
            table
                .rows
                .iter()
                .enumerate()
                .map(|(index, cells)| row(cells, format!("{key}-{index}"), None, false)),
        )
        .into_any_element()
}

fn details(
    summary: &Rc<InlineText>,
    body: &[PreparedBlock],
    key: &str,
    embeds: &Embeds,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let colors = Colors::active(cx);
    let open = details_are_open(key, cx);
    let toggled_key = key.to_owned();
    let header = div()
        .id(SharedString::from(format!("details-toggle-{key}")))
        .flex()
        .gap(colors.sizes.space.s2)
        .cursor_pointer()
        .role(gpui::Role::Button)
        .aria_label("Show or hide details")
        .aria_expanded(open)
        .on_click(move |_, _, cx| {
            toggle_details(&toggled_key, cx);
        })
        .child(
            div()
                .flex_none()
                .h(colors.sizes.line.body)
                .flex()
                .items_center()
                .child(turn_to(
                    sized_icon(Icon::ChevronRight, colors.muted_text, px(12.)),
                    "details-chevron",
                    open,
                    1.,
                )),
        )
        .child(div().flex_1().min_w_0().child(inline_text(
            &colors,
            summary,
            &format!("{key}-summary"),
            1.0,
            None,
            cx,
        )));
    div()
        .flex()
        .flex_col()
        .gap(colors.sizes.space.s2)
        .child(header)
        .when_open(&colors, open, blocks(body, key, &[], embeds, window, cx))
        .into_any_element()
}

trait WhenOpen: ParentElement + Sized {
    fn when_open(self, colors: &Colors, open: bool, content: AnyElement) -> Self {
        if open {
            self.child(div().pl(colors.sizes.space.s4).child(content))
        } else {
            self
        }
    }
}

impl<E: ParentElement> WhenOpen for E {}

fn alert_look(kind: AlertKind) -> (Icon, Tone) {
    match kind {
        AlertKind::Note => (Icon::Info, Tone::Accent),
        AlertKind::Tip => (Icon::Lightbulb, Tone::Success),
        AlertKind::Important => (Icon::MessageSquare, Tone::Accent),
        AlertKind::Warning => (Icon::TriangleAlert, Tone::Warning),
        AlertKind::Caution => (Icon::CircleAlert, Tone::Danger),
    }
}

/// Long lines scroll sideways, as on GitHub; the "Wrap lines" setting does not reach markdown.
fn code_block(colors: &Colors, key: &str, lines: &[CodeLine]) -> AnyElement {
    div()
        .id(SharedString::from(format!("code-block-{key}")))
        .flex()
        .py(colors.sizes.space.s1p5)
        .rounded(px(colors.radii.control))
        .bg(colors.code_ground)
        .border_1()
        .border_color(colors.subtle_border)
        .font_family(colors.fonts.code)
        .with_text_size(colors.sizes.text.code)
        .overflow_x_scroll()
        // Without it gpui turns a plain vertical wheel into a sideways scroll of the block.
        .restrict_scroll_to_axis()
        .child(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .min_w_full()
                .children(lines.iter().map(|line| code_line(colors, line))),
        )
        .into_any_element()
}

fn code_line(colors: &Colors, line: &CodeLine) -> Div {
    let highlights: Vec<_> = line
        .highlights
        .iter()
        .map(|(range, capture)| (range.clone(), colors.code_style(*capture)))
        .collect();
    let row = div()
        .px(colors.sizes.space.s2)
        .whitespace_nowrap()
        .min_h(px(14.))
        .child(StyledText::new(line.text.clone()).with_highlights(highlights));
    match line.kind {
        FenceLine::Added => row.bg(colors.added_line).text_color(colors.success),
        FenceLine::Removed => row.bg(colors.removed_line).text_color(colors.danger),
        FenceLine::Plain => row,
    }
}

/// Tour text the writer wrote: a title, a bullet, a note. One line of runs that takes its size and colour
/// from the element around it.
#[derive(IntoElement)]
pub struct InlineMarkdown {
    key: SharedString,
    text: Rc<InlineText>,
    ground: Tone,
    selectable: bool,
    /// The chars of the shown text (`plain_text`) a search matched.
    matched: Vec<usize>,
}

impl InlineMarkdown {
    pub fn new(key: impl Into<SharedString>, source: &str) -> Self {
        Self {
            key: key.into(),
            text: parsed_inline(source),
            ground: Tone::Neutral,
            selectable: false,
            matched: Vec::new(),
        }
    }

    /// What `source` shows as text, with its markup gone: the text a search's matches count in.
    pub fn plain_text(source: &str) -> SharedString {
        parsed_inline(source).text.clone()
    }

    /// The letters at `marks` of the plain text drawn in the theme's match colour.
    pub fn matching(mut self, marks: &[usize]) -> Self {
        self.matched = marks.to_vec();
        self
    }

    /// The reader can drag over it and copy it, as a body of its own under its key. Not for text
    /// in a row that acts on a click, where a press must not start a selection.
    pub const fn selectable(self) -> Self {
        self.when_selectable(true)
    }

    pub const fn when_selectable(mut self, selectable: bool) -> Self {
        self.selectable = selectable;
        self
    }

    /// Drawn on a callout of `tone`, so its inline code takes that tone's ground.
    pub const fn on(mut self, tone: Tone) -> Self {
        self.ground = tone;
        self
    }
}

impl RenderOnce for InlineMarkdown {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.selectable {
            ProseSelections::body_drawn(&self.key, cx);
        }
        styled_text(
            &Colors::active(cx),
            &self.text,
            &self.key,
            self.selectable.then_some(&self.key),
            self.ground,
            &self.matched,
            cx,
        )
    }
}

fn runs_of(blocks: &[Block]) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for block in blocks {
        let block_runs = match block {
            Block::Paragraph(runs) | Block::Heading { text: runs, .. } => runs.clone(),
            Block::Details { summary, .. } => summary.clone(),
            Block::Quote(inner) | Block::Alert { body: inner, .. } => runs_of(inner),
            Block::List { items, .. } => items.iter().flat_map(|item| runs_of(item)).collect(),
            Block::Code { text, .. } => vec![Run {
                text: text.clone(),
                code: true,
                ..Run::default()
            }],
            Block::Rule => Vec::new(),
            Block::Table(table) => table
                .header
                .iter()
                .chain(table.rows.iter().flatten())
                .flat_map(|cell| {
                    cell.runs().cloned().chain([Run {
                        text: " ".into(),
                        ..Run::default()
                    }])
                })
                .collect(),
            Block::Picture { alt, .. } | Block::WebPicture { alt, .. } => vec![Run {
                text: alt.clone(),
                ..Run::default()
            }],
        };
        if !runs.is_empty() && !block_runs.is_empty() {
            runs.push(Run {
                text: " ".into(),
                ..Run::default()
            });
        }
        runs.extend(block_runs);
    }
    runs
}

fn inline_text(
    colors: &Colors,
    text: &Rc<InlineText>,
    key: &str,
    scale: f32,
    selectable_as: Option<&SharedString>,
    cx: &mut App,
) -> AnyElement {
    div()
        .with_text_size(colors.prose_size(scale))
        .child(styled_text(
            colors,
            text,
            key,
            selectable_as,
            Tone::Neutral,
            &[],
            cx,
        ))
        .into_any_element()
}

/// Inline code gets a space on each side inside its background, as padding. A no-break space, since gpui
/// keeps it with the code word when wrapping, where it would wrap before a closing U+2004 and leave it alone
/// in a box on the next line.
const CODE_PADDING: &str = "\u{00A0}";

/// Runs joined into one line of text, with no colours in it, so one parse serves every theme.
#[derive(Debug, PartialEq)]
struct InlineText {
    text: SharedString,
    styled: Vec<(Range<usize>, Run)>,
    links: Vec<(Range<usize>, String)>,
    code_ranges: Vec<Range<usize>>,
}

impl InlineText {
    fn of(runs: &[Run]) -> Self {
        let mut text = String::new();
        let mut styled = Vec::new();
        let mut links = Vec::new();
        let mut code_ranges = Vec::new();
        for run in runs {
            if run.code && !run.text.is_empty() {
                text.push_str(CODE_PADDING);
            }
            let range = text.len()..text.len() + run.text.len();
            text.push_str(&run.text);
            if run.code && !run.text.is_empty() {
                text.push_str(CODE_PADDING);
                code_ranges.push(range.start - CODE_PADDING.len()..text.len());
            }
            let is_styled =
                run.bold || run.italic || run.strikethrough || run.code || run.link.is_some();
            if is_styled && !range.is_empty() {
                styled.push((
                    range.clone(),
                    Run {
                        text: String::new(),
                        ..run.clone()
                    },
                ));
            }
            if let Some(url) = &run.link {
                links.push((range, url.clone()));
            }
        }
        Self {
            text: text.into(),
            styled,
            links,
            code_ranges,
        }
    }

    /// The code words themselves, without the padding around them, which stays in the text's font.
    fn code_words(&self) -> Vec<Range<usize>> {
        self.styled
            .iter()
            .filter(|(_, run)| run.code)
            .map(|(range, _)| range.clone())
            .collect()
    }

    fn highlights(&self, colors: &Colors) -> Vec<(Range<usize>, HighlightStyle)> {
        self.styled
            .iter()
            .map(|(range, run)| (range.clone(), style_of(colors, run)))
            .collect()
    }

    /// The rounded grounds of its inline code; `None` when it has none.
    fn code_backgrounds(&self, layout: &TextLayout, ground: Tone) -> Option<AnyElement> {
        (!self.code_ranges.is_empty())
            .then(|| code_backgrounds(layout.clone(), self.code_ranges.clone(), ground))
    }

    /// How wide the text is in a table column, in `text_units`.
    fn width_units(&self) -> f32 {
        text_units(&self.text)
    }

    /// The least a table column can be without breaking a word.
    fn widest_word_units(&self) -> f32 {
        self.text
            .split_whitespace()
            .map(text_units)
            .fold(0., f32::max)
    }
}

/// With `selectable_as`, the text is the next row of that body's prose selection: it draws its
/// part of it and a drag over it carries it on.
fn styled_text(
    colors: &Colors,
    inline: &Rc<InlineText>,
    key: &str,
    selectable_as: Option<&SharedString>,
    ground: Tone,
    matched: &[usize],
    cx: &mut App,
) -> AnyElement {
    let row = selectable_as.map(|body| {
        (
            body.clone(),
            ProseSelections::text_drawn(body, inline.text.clone(), cx),
        )
    });
    let highlights = inline.highlights(colors);
    let highlights = matched_over(colors, &inline.text, highlights, matched);
    let highlights = match row
        .as_ref()
        .and_then(|(body, row)| ProseSelections::range_on(body, *row, inline.text.len(), cx))
    {
        Some(selected) => with_selection(&highlights, selected, colors.text_selection),
        None => highlights,
    };
    let code_font = SharedString::from(colors.fonts.code);
    let styled = StyledText::new(inline.text.clone())
        .with_highlights(highlights)
        .with_font_family_overrides(
            inline
                .code_words()
                .into_iter()
                .map(|range| (range, code_font.clone())),
        );
    let layout = styled.layout().clone();
    let backgrounds = inline.code_backgrounds(&layout, ground);
    let text = selectable_text(styled_links(styled, inline, key), row, layout);
    match backgrounds {
        Some(backgrounds) => div()
            .relative()
            .child(backgrounds)
            .child(text)
            .into_any_element(),
        None => text,
    }
}

/// The theme's match style laid over the runs' own, for the chars at `marks`.
fn matched_over(
    colors: &Colors,
    text: &str,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    marks: &[usize],
) -> Vec<(Range<usize>, HighlightStyle)> {
    let style = match_style(colors);
    byte_runs(text, marks)
        .into_iter()
        .fold(highlights, |highlights, run| {
            laid_over(&highlights, run, style)
        })
}

fn styled_links(styled: StyledText, inline: &Rc<InlineText>, key: &str) -> AnyElement {
    if inline.links.is_empty() {
        return styled.into_any_element();
    }
    let ranges = inline
        .links
        .iter()
        .map(|(range, _)| range.clone())
        .collect();
    let links = Rc::clone(inline);
    InteractiveText::new(SharedString::from(format!("text-{key}")), styled)
        .on_click(ranges, move |index, _, cx| {
            if let Some((_, url)) = links.links.get(index) {
                open_link(url, cx);
            }
        })
        .into_any_element()
}

/// Rounded backgrounds behind inline code, one per line a code run covers. Drawn under the text,
/// which is laid out by the time this paints.
fn code_backgrounds(layout: TextLayout, ranges: Vec<Range<usize>>, ground: Tone) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |_, (), window, cx| {
            let colors = Colors::active(cx);
            let radius = px(colors.radii.mark);
            let (color, edge) = colors.code_ground(ground);
            let line_height = layout.line_height();
            let inset = line_height * 0.1;
            let text = layout.text();
            let line_left = layout.bounds().left();
            for range in &ranges {
                let points = range
                    .clone()
                    .chain([range.end])
                    .filter(|&index| text.is_char_boundary(index))
                    .filter_map(|index| layout.position_for_index(index));
                for (start, end_x) in code_box_rows(points, line_left) {
                    paint_code_background(
                        window,
                        start,
                        end_x,
                        line_height,
                        inset,
                        (color, edge, radius),
                    );
                }
            }
        },
    )
    .absolute()
    .size_full()
    .into_any_element()
}

/// One box per line the code covers, as its top-left corner and right edge, from the positions of the
/// code's characters and its end. gpui places the index a line wraps at on the end of the line before,
/// though its character starts the next line, so a box on a wrapped line starts at the line's left.
fn code_box_rows(
    points: impl IntoIterator<Item = gpui::Point<gpui::Pixels>>,
    line_left: gpui::Pixels,
) -> Vec<(gpui::Point<gpui::Pixels>, gpui::Pixels)> {
    let mut points = points.into_iter();
    let Some(mut start) = points.next() else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    let mut end = start;
    for at in points {
        if at.y != start.y {
            rows.push((start, end.x));
            start = point(line_left, at.y);
        }
        end = at;
    }
    rows.push((start, end.x));
    rows.retain(|(start, end_x)| *end_x > start.x);
    rows
}

fn paint_code_background(
    window: &mut Window,
    start: gpui::Point<gpui::Pixels>,
    end_x: gpui::Pixels,
    line_height: gpui::Pixels,
    inset: gpui::Pixels,
    (color, edge, radius): (gpui::Rgba, gpui::Rgba, gpui::Pixels),
) {
    let bounds = gpui::Bounds::from_corners(
        point(start.x, start.y + inset),
        point(end_x, start.y + line_height - inset),
    );
    window.paint_quad(
        fill(bounds, color)
            .corner_radii(radius)
            .border_widths(px(1.))
            .border_color(edge),
    );
}

fn style_of(colors: &Colors, run: &Run) -> HighlightStyle {
    // Inline code keeps the colour of the text around it and is marked by its outline alone: on a
    // page of diffs, green text reads as added.
    let color = run.link.is_some().then(|| colors.accent.into());
    HighlightStyle {
        color,
        font_weight: run.bold.then_some(FontWeight::BOLD),
        font_style: run.italic.then_some(FontStyle::Italic),
        underline: run.link.is_some().then(|| UnderlineStyle {
            thickness: px(1.),
            color: None,
            wavy: false,
        }),
        strikethrough: run.strikethrough.then(|| StrikethroughStyle {
            thickness: px(1.),
            color: None,
        }),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_parsed_once_and_a_changed_text_again() {
        let first = parsed_markdown("**one**");

        assert!(Rc::ptr_eq(&first, &parsed_markdown("**one**")));
        let changed = parsed_markdown("**two**");
        assert!(!Rc::ptr_eq(&first, &changed));
        assert_eq!(changed.markdown, Markdown::parse("**two**"));
    }

    fn prepared(source: &str) -> Vec<PreparedBlock> {
        PreparedMarkdown::of(Markdown::parse(source)).blocks
    }

    #[test]
    fn a_heading_is_prepared_bold_and_a_paragraph_as_it_is() {
        let [heading, paragraph] = &prepared("## Title\n\nplain *soft*")[..] else {
            panic!("expected a heading and a paragraph");
        };

        let (
            PreparedBlock::Text { text: heading, .. },
            PreparedBlock::Text {
                text: paragraph, ..
            },
        ) = (heading, paragraph)
        else {
            panic!("expected text blocks");
        };
        assert_eq!(heading.text.as_ref(), "Title");
        assert!(heading.styled.iter().all(|(_, run)| run.bold));
        assert_eq!(paragraph.text.as_ref(), "plain soft");
        assert!(paragraph.styled.iter().all(|(_, run)| !run.bold));
    }

    #[test]
    fn a_table_is_prepared_with_a_bold_header_and_columns_weighed_by_their_longest_cell() {
        let blocks = prepared("| a | long header |\n|:-:|--:|\n| wider cell | x |\n| y |");

        let [PreparedBlock::Table(table)] = &blocks[..] else {
            panic!("expected a table");
        };
        assert!(table.header.iter().flat_map(|cell| &cell.parts).all(|part| {
            matches!(part, PreparedCellPart::Text(text) if text.styled.iter().all(|(_, run)| run.bold))
        }));
        assert_eq!(table.columns[0].alignment, ColumnAlignment::Center);
        assert_eq!(table.columns[1].alignment, ColumnAlignment::Right);
        assert_eq!(table.columns[0].weight, 10.);
        assert_eq!(table.columns[1].weight, 11.);
        assert!(table.rows.iter().all(|row| row.len() == 2));
    }

    #[test]
    fn a_column_of_screenshots_weighs_as_half_the_picture_room() {
        let blocks =
            prepared("| Before | After |\n|---|---|\n| ![Before](https://img.test/a.png) | x |");

        let [PreparedBlock::Table(table)] = &blocks[..] else {
            panic!("expected a table");
        };
        assert!(matches!(
            table.rows[0][0].parts[..],
            [PreparedCellPart::WebPicture { .. }]
        ));
        assert_eq!(table.columns[0].weight, PreparedTable::PICTURE_WEIGHT);
    }

    #[test]
    fn a_suggestion_is_prepared_with_the_lines_it_adds() {
        let blocks = prepared("```suggestion\nnew a\nnew b\n```");

        let [PreparedBlock::Suggestion { added, .. }] = &blocks[..] else {
            panic!("expected a suggestion");
        };
        assert_eq!(
            added.iter().map(SharedString::as_ref).collect::<Vec<_>>(),
            ["new a", "new b"]
        );
    }

    #[test]
    fn a_code_fence_is_prepared_a_line_at_a_time() {
        let blocks = prepared("```php\n$a = 1;\n$b = 2;\n```");

        let [PreparedBlock::Code { lines }] = &blocks[..] else {
            panic!("expected a code block");
        };
        assert_eq!(
            lines
                .iter()
                .map(|line| line.text.as_ref())
                .collect::<Vec<_>>(),
            ["$a = 1;", "$b = 2;"]
        );
    }

    #[test]
    fn a_diff_fence_is_prepared_with_the_kind_of_each_line() {
        let blocks = prepared("```diff\n same\n-old\n+new\n```");

        let [PreparedBlock::Code { lines }] = &blocks[..] else {
            panic!("expected a code block");
        };
        assert_eq!(
            lines.iter().map(|line| line.kind).collect::<Vec<_>>(),
            [FenceLine::Plain, FenceLine::Removed, FenceLine::Added]
        );
    }

    #[test]
    fn code_that_starts_a_wrapped_line_has_its_box_from_the_line_left() {
        let left = px(5.);
        let at = |x: f32, y: f32| point(px(x), px(y));
        let padding_wrapped_at = at(300., 0.);
        let code_letters = [at(13., 20.), at(21., 20.), at(29., 20.)];

        let rows = code_box_rows([padding_wrapped_at].into_iter().chain(code_letters), left);

        assert_eq!(rows, vec![(at(5., 20.), px(29.))]);
    }

    #[test]
    fn code_that_wraps_mid_word_has_a_box_on_each_line() {
        let at = |x: f32, y: f32| point(px(x), px(y));
        let points = [
            at(200., 0.),
            at(208., 0.),
            at(216., 0.),
            at(13., 20.),
            at(21., 20.),
        ];

        let rows = code_box_rows(points, px(5.));

        assert_eq!(rows, vec![(at(200., 0.), px(216.)), (at(5., 20.), px(21.))]);
    }

    #[test]
    fn code_padding_is_a_character_gpui_never_wraps_at() {
        // gpui's line wrapper glues only U+00A0, U+202F and U+2011 to their word; it may break before any other space.
        assert_eq!(CODE_PADDING, "\u{00A0}");
    }

    #[test]
    fn a_changed_title_is_not_drawn_from_the_old_parse() {
        assert_eq!(
            parsed_inline("old `title`").text.as_ref(),
            "old \u{00A0}title\u{00A0}"
        );
        assert_eq!(
            parsed_inline("new `title`").text.as_ref(),
            "new \u{00A0}title\u{00A0}"
        );
    }

    #[test]
    fn a_parsed_text_takes_its_colours_from_the_theme_it_is_drawn_in() {
        use super::super::palette::Appearance;
        let text = parsed_inline("see [docs](https://x.test)");

        let light = text.highlights(&Colors::of(Appearance::Light));
        let dark = text.highlights(&Colors::of(Appearance::Dark));

        assert_eq!(
            light.first().and_then(|(_, style)| style.color),
            Some(Colors::of(Appearance::Light).accent.into())
        );
        assert_eq!(
            dark.first().and_then(|(_, style)| style.color),
            Some(Colors::of(Appearance::Dark).accent.into())
        );
    }

    #[test]
    fn inline_code_words_are_set_apart_from_their_padding() {
        let text = InlineText::of(&runs_of(&Markdown::parse("a `bc` d").blocks));

        let words: Vec<&str> = text
            .code_words()
            .into_iter()
            .filter_map(|range| text.text.get(range))
            .collect();
        assert_eq!(words, ["bc"]);
    }

    #[test]
    fn tour_text_keeps_its_bold_and_code_and_drops_the_markers() {
        let runs = runs_of(&Markdown::parse("**Too little stock** joins `Reason`").blocks);

        let text: String = runs.iter().map(|run| run.text.as_str()).collect();
        assert_eq!(text, "Too little stock joins Reason");
        assert!(runs[0].bold);
        assert!(runs.last().is_some_and(|run| run.code));
    }
}
