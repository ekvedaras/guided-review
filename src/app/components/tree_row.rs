//! What a file tree row shows, for the Files list sheet and the basic sidebar alike: the sheet's
//! look, which the sidebar shares, so the two trees do not drift apart. The caller owns the row's
//! box (its hover, click and counts).

use gpui::prelude::FluentBuilder as _;
use gpui::{Div, ElementId, FontWeight, ParentElement, Rgba, SharedString, Styled, div, px};

use super::icon::{Icon, sized_icon};
use super::matched_text::matched_text;
use super::motion::turn_to;
use super::palette::{Colors, WithTextSize};
use crate::code_source::FileStatus;
use crate::viewer::FileKind;

/// A folder's chevron: a file takes this room as well, so its icon sits under the icons of the
/// folders beside it.
const CHEVRON_SIZE: f32 = 12.;
const ICON_SIZE: f32 = 14.;
const BADGE_SIZE: f32 = 9.;

fn row_contents(colors: &Colors) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(colors.sizes.space.s2)
}

/// A folder row's chevron, folder icon and name; `matched` marks the chars a search matched.
pub fn folder_contents(
    colors: &Colors,
    chevron_id: impl Into<ElementId>,
    label: &str,
    matched: &[usize],
    is_folded: bool,
) -> Div {
    row_contents(colors)
        .child(turn_to(
            sized_icon(Icon::ChevronRight, colors.muted_text, px(CHEVRON_SIZE)),
            chevron_id,
            !is_folded,
            1.,
        ))
        .child(sized_icon(
            if is_folded {
                Icon::Folder
            } else {
                Icon::FolderOpen
            },
            colors.accent,
            px(ICON_SIZE),
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(matched_text(
                    colors,
                    SharedString::from(label.to_owned()),
                    matched,
                )),
        )
}

/// A file row's icon for its kind, in the colour of what the change did to it, with the read badge,
/// its name and its status letter.
pub fn file_contents(
    colors: &Colors,
    kind: FileKind,
    status: FileStatus,
    is_read: bool,
    label: &str,
    matched: &[usize],
) -> Div {
    row_contents(colors)
        .child(div().flex_none().w(px(CHEVRON_SIZE)))
        .child(file_icon(colors, kind, status, is_read))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .when(status == FileStatus::Deleted, Styled::line_through)
                .child(matched_text(
                    colors,
                    SharedString::from(label.to_owned()),
                    matched,
                )),
        )
        .child(status_letter(colors, status))
}

/// The diff's own colours; amber for a rename, which the diff has no colour for.
const fn status_color(colors: &Colors, status: FileStatus) -> Rgba {
    match status {
        FileStatus::Added => colors.success,
        FileStatus::Modified => colors.updated,
        FileStatus::Renamed => colors.warning,
        FileStatus::Deleted => colors.danger,
    }
}

/// The letter git gives the status, in a room of its own so the letters of a list stand in a column.
pub fn status_letter(colors: &Colors, status: FileStatus) -> Div {
    div()
        .flex_none()
        .w(px(12.))
        .flex()
        .justify_center()
        .font_family(colors.fonts.code)
        .with_text_size(colors.sizes.text.caption)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(status_color(colors, status))
        .child(match status {
            FileStatus::Added => "A",
            FileStatus::Modified => "M",
            FileStatus::Renamed => "R",
            FileStatus::Deleted => "D",
        })
}

fn icon_of(kind: FileKind) -> Icon {
    match kind {
        FileKind::Code => Icon::FileCode,
        FileKind::Markdown => Icon::FileText,
        FileKind::Config => Icon::FileSliders,
        FileKind::Lock => Icon::FileLock,
        FileKind::Image => Icon::FileImage,
        FileKind::Test => Icon::FileCheck,
        FileKind::Other => Icon::File,
    }
}

/// Read is a check in a green disc at the icon's corner; unread is an accent dot there, like the
/// Dock's badge on an app that wants a look.
fn file_icon(colors: &Colors, kind: FileKind, status: FileStatus, is_read: bool) -> Div {
    let badge = div()
        .absolute()
        .right(px(-3.))
        .bottom(px(-3.))
        .size(px(BADGE_SIZE))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center();
    div()
        .relative()
        .flex_none()
        .size(px(ICON_SIZE))
        .child(sized_icon(
            icon_of(kind),
            status_color(colors, status),
            px(ICON_SIZE),
        ))
        .child(if is_read {
            badge
                .bg(colors.success_background)
                .border_1()
                .border_color(colors.success)
                .child(sized_icon(Icon::Check, colors.success, px(6.)))
        } else {
            badge.bg(colors.accent)
        })
}
