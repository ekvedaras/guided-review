//! The Code page: the editor code opens in, more lines, the language servers and the clones.

use crate::app::components::palette::WithTextSize;
use gpui::prelude::FluentBuilder;
use gpui::{
    Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};

use super::super::button::{ButtonKind, ButtonSize, icon_button, icon_label_button, switch};
use super::super::icon::{Icon, sized_icon};
use super::super::motion::pop_when_shown;
use super::super::palette::{Colors, OnOffLook, Theme};
use super::super::segmented::{Segment, SegmentLayout, Segmented};
use super::{ClonePart, Editing, SettingsPanel, Slot, rising, setting_row};
use crate::code_theme::CodeTheme;
use crate::diff_layout::DiffLayout;
use crate::ide::{IdeChoice, IdeTemplate};
use crate::navigation::ServerAnswer;
use crate::viewer::{SampleKind, code_sample};

impl SettingsPanel {
    pub(super) fn ide(
        &self,
        editing: &Editing,
        colors: &Colors,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let current = editing.settings.ide();
        let is_custom = editing.ide.is_open;
        let preset = |id: &'static str, name: &'static str, glyph: Glyph, choice: IdeChoice| {
            let is_on = !is_custom && current == choice;
            ide_tile(colors, id, name, glyph, is_on).on_click(cx.listener(move |this, _, _, cx| {
                let choice = choice.clone();
                this.edit(cx, |editing| {
                    editing.ide.is_open = false;
                    editing.settings.set_ide(&choice);
                });
            }))
        };
        let custom = ide_tile(
            colors,
            "ide-custom",
            "Custom",
            Glyph::Icon(Icon::Terminal),
            is_custom,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.edit(cx, |editing| {
                if !editing.ide.is_open {
                    editing.ide.is_open = true;
                    editing.ide.text = editing.settings.ide_custom_text().to_owned();
                    editing
                        .settings
                        .set_ide(&IdeChoice::Custom(IdeTemplate::new(
                            editing.ide.text.clone(),
                        )));
                }
            });
        }));
        let tiles = div()
            .flex()
            .flex_wrap()
            .gap(colors.sizes.space.s3)
            .child(preset(
                "ide-jetbrains",
                "JetBrains",
                Glyph::Monogram("JB"),
                IdeChoice::JetBrains,
            ))
            .child(preset(
                "ide-vscode",
                "VS Code",
                Glyph::Monogram("VS"),
                IdeChoice::VsCode,
            ))
            .child(preset(
                "ide-zed",
                "Zed",
                Glyph::Monogram("Z"),
                IdeChoice::Zed,
            ))
            .child(preset(
                "ide-none",
                "None",
                Glyph::Icon(Icon::Globe),
                IdeChoice::None,
            ))
            .child(custom);
        let detail = if is_custom {
            editing.ide.focus.as_ref().map(|focus| {
                rising(
                    div()
                        .flex()
                        .flex_col()
                        .gap(colors.sizes.space.s2)
                        .child(
                            self.text_box(
                                "ide-template",
                                focus,
                                &editing.ide.text,
                                editing.has_problem_under(Slot::Ide),
                                cx,
                                |editing, text| {
                                    editing
                                        .settings
                                        .set_ide(&IdeChoice::Custom(IdeTemplate::new(text.clone())));
                                    editing.ide.text = text;
                                },
                            )
                            .font_family(colors.fonts.code),
                        )
                        .child(div().with_text_size(colors.sizes.text.caption).text_color(colors.muted_text).child(
                            "A link or a shell command. {path} and {line} become the file and the line.",
                        )),
                    "ide-custom-rise",
                )
                .into_any_element()
            })
        } else {
            Some(match current.shown_template() {
                Some(template) => note_row(colors, Icon::ExternalLink)
                    .child(Self::shown_text(colors, template))
                    .into_any_element(),
                None => note_row(colors, Icon::Globe)
                    .child("Code links open the file on its code host.")
                    .into_any_element(),
            })
        };
        div()
            .flex()
            .flex_col()
            .gap(colors.sizes.space.s3)
            .child(tiles)
            .children(detail)
            .child(Self::problem_lines(editing, Slot::Ide, colors))
    }

    /// The repos the reviewer was asked about, each with its answer.
    pub(super) fn language_servers(
        editing: &Editing,
        colors: &Colors,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let rows = editing.settings.language_servers();
        if rows.is_empty() {
            return div()
                .with_text_size(colors.sizes.text.body)
                .text_color(colors.muted_text)
                .child("No repo yet. The Definition card asks on the first hover in a repo.")
                .into_any_element();
        }
        div()
            .flex()
            .flex_col()
            .gap(colors.sizes.space.s3)
            .children(rows.iter().enumerate().map(|(index, row)| {
                let repo = SharedString::from(row.codebase.to_string());
                let is_yes = row.answer.is_yes();
                let answer = match colors.on_off_look() {
                    OnOffLook::Segmented => {
                        Self::use_or_not_segments(index, row.answer, cx).into_any_element()
                    }
                    OnOffLook::Switch => switch(
                        colors,
                        SharedString::from(format!("language-servers-{index}")),
                        is_yes,
                        format!("Use language servers for {repo}"),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.edit(cx, |editing| {
                            editing
                                .settings
                                .change_language_servers(index, ServerAnswer::of(!is_yes));
                        });
                    }))
                    .into_any_element(),
                };
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_x(colors.sizes.space.s6)
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(colors.fonts.code)
                            .with_text_size(colors.sizes.text.body)
                            .child(repo),
                    )
                    .child(answer)
            }))
            .into_any_element()
    }

    fn use_or_not_segments(index: usize, answer: ServerAnswer, cx: &Context<Self>) -> Segmented {
        let segments = [ServerAnswer::Yes, ServerAnswer::No]
            .into_iter()
            .map(|choice| {
                Segment::new(
                    if choice.is_yes() { "yes" } else { "no" },
                    if choice.is_yes() { "Use" } else { "Do not use" },
                    cx.listener(move |this, _, _, cx| {
                        this.edit(cx, |editing| {
                            editing.settings.change_language_servers(index, choice);
                        });
                    }),
                )
            })
            .collect();
        Segmented::new(
            SharedString::from(format!("language-servers-{index}")),
            SegmentLayout::Row {
                segment_width: px(110.),
            },
            segments,
        )
        .picked(Some(usize::from(!answer.is_yes())))
    }

    pub(super) fn code_theme(
        editing: &Editing,
        colors: &Colors,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let chosen = editing.settings.code_theme();
        let window_theme = Theme::active(cx);
        // Rows of equal columns: a last row with fewer cards leaves its columns empty, so every card is as
        // wide as the others and the rows fill the column.
        let mut rows = div().flex().flex_col().gap(colors.sizes.space.s3);
        let mut cards = CodeTheme::ALL.into_iter().map(|theme| {
            let drawn = window_theme.colors_coded(theme);
            theme_card(colors, &drawn, theme, theme == chosen).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.edit(cx, |editing| editing.settings.set_code_theme(theme));
                },
            ))
        });
        loop {
            let row: Vec<_> = cards.by_ref().take(THEME_COLUMNS).collect();
            if row.is_empty() {
                break;
            }
            let empty = THEME_COLUMNS - row.len();
            rows = rows.child(
                div()
                    .flex()
                    .gap(colors.sizes.space.s3)
                    .children(row)
                    .children((0..empty).map(|_| div().flex_1().min_w_0())),
            );
        }
        rows
    }

    pub(super) fn diff_layout(
        editing: &Editing,
        colors: &Colors,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let chosen = editing.settings.diff_layout();
        let segments = DiffLayout::ALL
            .into_iter()
            .map(|layout| {
                Segment::new(
                    layout.config_text(),
                    layout.label(),
                    cx.listener(move |this, _, _, cx| {
                        this.edit(cx, |editing| editing.settings.set_diff_layout(layout));
                    }),
                )
            })
            .collect();
        setting_row(
            colors,
            "Layout",
            div(),
            Segmented::new(
                "diff-layout",
                SegmentLayout::Row {
                    segment_width: px(110.),
                },
                segments,
            )
            .picked(DiffLayout::ALL.iter().position(|layout| *layout == chosen)),
        )
    }

    pub(super) fn more_lines(
        &self,
        editing: &Editing,
        colors: &Colors,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let focus = editing.more_lines.focus.clone();
        let note = div()
            .with_text_size(colors.sizes.text.caption)
            .text_color(colors.muted_text)
            .child(editing.default_more_lines_note.clone());
        let input = focus.map(|focus| {
            div().w(px(120.)).child(self.text_box(
                "more-lines-count",
                &focus,
                &editing.more_lines.text,
                editing.has_problem_under(Slot::MoreLines),
                cx,
                |editing, text| {
                    editing.settings.set_more_lines_text(&text);
                    editing.more_lines.text = text;
                },
            ))
        });
        div()
            .flex()
            .flex_col()
            .gap(colors.sizes.space.s3)
            .child(setting_row(
                colors,
                "Lines per step",
                note,
                div().children(input),
            ))
            .child(Self::problem_lines(editing, Slot::MoreLines, colors))
    }

    pub(super) fn clones(
        &self,
        editing: &Editing,
        colors: &Colors,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let add_clone = |kind: ButtonKind, size: ButtonSize| {
            icon_label_button(colors, "clone-add", kind, size, Icon::Plus, "Add clone").on_click(
                cx.listener(|this, _, _, cx| {
                    this.edit(cx, |editing| {
                        editing.settings.add_clone();
                    });
                }),
            )
        };
        if editing.settings.clones().is_empty() {
            return div()
                .py(colors.sizes.space.s4)
                .flex()
                .flex_col()
                .items_center()
                .gap(colors.sizes.space.s3)
                .rounded(px(colors.radii.control))
                .border_1()
                .border_dashed()
                .border_color(colors.border)
                .child(
                    div()
                        .size(px(40.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(colors.inset)
                        .child(sized_icon(Icon::FolderGit, colors.muted_text, px(20.))),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(colors.sizes.space.s1)
                        .child(div().font_weight(FontWeight::MEDIUM).child("No clones yet"))
                        .child(
                            div()
                                .with_text_size(colors.sizes.text.body)
                                .text_color(colors.muted_text)
                                .child("Add one so code links open files from your own checkout."),
                        ),
                )
                .child(add_clone(ButtonKind::Tinted, ButtonSize::Regular))
                .into_any_element();
        }
        let rows = editing
            .settings
            .clones()
            .iter()
            .enumerate()
            .filter_map(|(row, clone)| {
                let focus = self.clone_focus.get(row)?;
                let label = editing.folder_labels.get(row)?.clone();
                let has_folder = !clone.folder.as_os_str().is_empty();
                let is_folder_wrong = editing.has_clone_problem(row, ClonePart::Folder);
                let folder_color = if is_folder_wrong {
                    colors.danger
                } else if has_folder {
                    colors.text
                } else {
                    colors.muted_text
                };
                Some(
                    div()
                        .px(colors.sizes.space.s3)
                        .py(colors.sizes.space.s2p5)
                        .flex()
                        .flex_col()
                        .gap(colors.sizes.space.s1p5)
                        .when(row > 0, |line| {
                            line.border_t_1()
                                .border_color(colors.row_divider(colors.subtle_border))
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(colors.sizes.space.s3)
                                .child(
                                    self.text_box(
                                        SharedString::from(format!("clone-repo-{row}")),
                                        focus,
                                        &clone.repo,
                                        editing.has_clone_problem(row, ClonePart::Repo),
                                        cx,
                                        move |editing, text| {
                                            editing.settings.set_clone_repo(row, text);
                                        },
                                    )
                                    .w(px(210.))
                                    .flex_none(),
                                )
                                .child(sized_icon(Icon::ArrowRight, colors.muted_text, px(14.)))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap(colors.sizes.space.s2)
                                        .child(sized_icon(Icon::FolderOpen, folder_color, px(14.)))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis_middle()
                                                .with_text_size(colors.sizes.text.caption)
                                                .when(has_folder, |path| {
                                                    path.font_family(colors.fonts.code)
                                                })
                                                .text_color(folder_color)
                                                .child(label),
                                        ),
                                )
                                .child(
                                    icon_button(
                                        colors,
                                        SharedString::from(format!("clone-folder-{row}")),
                                        ButtonKind::Secondary,
                                        ButtonSize::Regular,
                                        Icon::FolderOpen,
                                        "Choose folder",
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.pick_clone_folder(row, cx);
                                        },
                                    )),
                                )
                                .child(
                                    icon_button(
                                        colors,
                                        SharedString::from(format!("clone-remove-{row}")),
                                        ButtonKind::Danger,
                                        ButtonSize::Regular,
                                        Icon::Trash,
                                        "Remove clone",
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.edit(cx, |editing| {
                                                editing.settings.remove_clone(row);
                                            });
                                        },
                                    )),
                                ),
                        )
                        .child(Self::problem_lines(editing, Slot::Clone(row), colors)),
                )
            });
        div()
            .flex()
            .flex_col()
            .gap(colors.sizes.space.s3)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .rounded(px(colors.radii.control))
                    .border_1()
                    .border_color(colors.card_outline(colors.subtle_border))
                    .bg(colors.well_fill())
                    .children(rows),
            )
            .child(
                div()
                    .flex()
                    .child(add_clone(ButtonKind::Ghost, ButtonSize::Small)),
            )
            .into_any_element()
    }
}

/// A quiet line that says what a choice does.
fn note_row(colors: &Colors, icon: Icon) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(colors.sizes.space.s2)
        .px(colors.sizes.space.s3)
        .py(colors.sizes.space.s2)
        .rounded(px(colors.radii.control))
        .bg(colors.inset)
        .with_text_size(colors.sizes.text.body)
        .text_color(colors.muted_text)
        .child(sized_icon(icon, colors.muted_text, px(14.)))
}

/// What an IDE tile shows above its name: a neutral monogram, or a drawn icon.
#[derive(Debug, Clone, Copy)]
enum Glyph {
    Monogram(&'static str),
    Icon(Icon),
}

fn ide_tile(
    colors: &Colors,
    id: &'static str,
    name: &'static str,
    glyph: Glyph,
    is_on: bool,
) -> gpui::Stateful<gpui::Div> {
    let ink = if is_on { colors.accent } else { colors.text };
    let mark = div()
        .size(px(30.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(colors.radii.inner))
        .border_1()
        .with_text_size(colors.sizes.text.caption)
        .font_weight(FontWeight::BOLD)
        .text_color(ink)
        .map(|mark| {
            if is_on {
                mark.bg(colors.icon_tile.diagonal())
                    .border_color(colors.current_border)
            } else {
                mark.bg(colors.inset).border_color(colors.subtle_border)
            }
        })
        .child(match glyph {
            Glyph::Monogram(letters) => letters.into_any_element(),
            Glyph::Icon(icon) => sized_icon(icon, ink, px(16.)).into_any_element(),
        });
    div()
        .id(id)
        .role(gpui::Role::Button)
        .aria_label(name)
        .aria_toggled(if is_on {
            gpui::Toggled::True
        } else {
            gpui::Toggled::False
        })
        .relative()
        .flex_1()
        .min_w(px(120.))
        .flex()
        .flex_col()
        .gap(colors.sizes.space.s2p5)
        .p(colors.sizes.space.s3)
        .rounded(px(colors.radii.control))
        .border_1()
        .cursor_pointer()
        .map(|tile| {
            if is_on {
                tile.bg(colors.current).border_color(colors.accent_border)
            } else {
                tile.bg(colors.raised_fill())
                    .border_color(colors.border)
                    .shadow(colors.control_shadow())
                    .hover(|tile| tile.border_color(colors.accent_border))
                    .active(|tile| tile.bg(colors.pressed).shadow_none())
            }
        })
        .child(mark)
        .child(
            div()
                .with_text_size(colors.sizes.text.body)
                .font_weight(FontWeight::MEDIUM)
                .text_color(ink)
                .child(name),
        )
        .child(pop_when_shown(
            sized_icon(Icon::CircleCheck, colors.accent, px(16.))
                .absolute()
                .top(px(10.))
                .right(px(10.)),
            "tile-check",
            is_on,
        ))
}

const THEME_COLUMNS: usize = 3;

/// One code theme: its name over a few lines of code drawn in it, on its own ground, for the
/// window's light or dark. `drawn` is the window's colours with that theme in place.
fn theme_card(
    colors: &Colors,
    drawn: &Colors,
    theme: CodeTheme,
    is_on: bool,
) -> gpui::Stateful<gpui::Div> {
    let ink = if is_on { colors.accent } else { colors.text };
    let sample = div()
        .flex()
        .flex_col()
        .py(colors.sizes.space.s1p5)
        .rounded(px(colors.radii.inner))
        .border_1()
        .border_color(colors.subtle_border)
        .overflow_hidden()
        .bg(drawn.code_ground)
        .font_family(colors.fonts.code)
        .with_text_size(colors.sizes.text.caption)
        .children(code_sample().iter().map(|line| {
            let row = div()
                .flex()
                .flex_none()
                .whitespace_nowrap()
                .px(colors.sizes.space.s2)
                .text_color(drawn.text);
            let row = match line.kind {
                SampleKind::Context => row,
                SampleKind::Added => row.bg(drawn.added_line),
                SampleKind::Removed => row.bg(drawn.removed_line),
            };
            row.children(
                line.pieces
                    .iter()
                    .map(|(text, capture)| div().text_color(drawn.code(*capture)).child(*text)),
            )
        }));
    div()
        .id(SharedString::from(format!(
            "code-theme-{}",
            theme.config_text()
        )))
        .role(gpui::Role::Button)
        .aria_label(theme.label())
        .aria_toggled(if is_on {
            gpui::Toggled::True
        } else {
            gpui::Toggled::False
        })
        .relative()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(colors.sizes.space.s2p5)
        .p(colors.sizes.space.s3)
        .rounded(px(colors.radii.control))
        .border_1()
        .cursor_pointer()
        .map(|card| {
            if is_on {
                card.bg(colors.current).border_color(colors.accent_border)
            } else {
                card.bg(colors.raised_fill())
                    .border_color(colors.border)
                    .shadow(colors.control_shadow())
                    .hover(|card| card.border_color(colors.accent_border))
                    .active(|card| card.bg(colors.pressed).shadow_none())
            }
        })
        .child(
            div()
                .with_text_size(colors.sizes.text.body)
                .font_weight(FontWeight::MEDIUM)
                .text_color(ink)
                .child(theme.label()),
        )
        .child(sample)
        .child(pop_when_shown(
            sized_icon(Icon::CircleCheck, colors.accent, px(16.))
                .absolute()
                .top(px(10.))
                .right(px(10.)),
            "tile-check",
            is_on,
        ))
}
