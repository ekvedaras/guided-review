//! The app's colour roles from the few colours an Omarchy theme names. A theme is made for a terminal, so
//! each text colour is moved away from its grounds until it reads.

use std::ops::RangeInclusive;

use gpui::{Hsla, Rgba};

use super::ladder::{BLACK, WHITE};
use super::mixing::{BODY_TEXT, contrast, gradient, luminance, mix, moved, over};
use super::{Appearance, CodeColors, Colors};
use crate::oklch::rgb;
use crate::platform::OmarchyPalette;

pub(super) fn appearance_of(palette: OmarchyPalette) -> Appearance {
    if luminance(palette.background.rgba()) < luminance(palette.foreground.rgba()) {
        Appearance::Dark
    } else {
        Appearance::Light
    }
}

pub(super) fn colors_of(palette: OmarchyPalette) -> Colors {
    let appearance = appearance_of(palette);
    let own = Colors::of(appearance);
    let page = palette.background.rgba();
    let ink = palette.foreground.rgba();
    let (far_end, near_end) = match appearance {
        Appearance::Dark => (rgb(WHITE), rgb(BLACK)),
        Appearance::Light => (rgb(BLACK), rgb(WHITE)),
    };
    let raised_by = |amount| mix(page, ink, amount);
    let reading = |color, grounds: &[Rgba]| {
        moved(color, far_end, |color| {
            grounds
                .iter()
                .all(|ground| contrast(color, *ground) >= BODY_TEXT)
        })
    };

    let surface = raised_by(0.04);
    let surface_sheen = raised_by(0.02);
    // The theme's ink laid over whatever is under it, so a hovered row shows as well on a panel, which
    // is raised from the page, as on the page.
    let hover = ink.opacity(0.08);
    let pressed = raised_by(0.12);
    let (sidebar, overlay, raised, inset) = match appearance {
        Appearance::Dark => (
            gradient(mix(page, near_end, 0.1), mix(page, near_end, 0.3)),
            raised_by(0.05),
            gradient(raised_by(0.1), raised_by(0.07)),
            mix(page, near_end, 0.2),
        ),
        Appearance::Light => (
            gradient(raised_by(0.02), raised_by(0.05)),
            page,
            gradient(page, raised_by(0.04)),
            raised_by(0.06),
        ),
    };
    let grounds = [
        page,
        surface,
        surface_sheen,
        over(hover, page),
        over(hover, overlay),
        over(hover, sidebar.start),
        pressed,
        overlay,
        sidebar.start,
        sidebar.end,
        raised.start,
        raised.end,
        inset,
    ];
    let text = reading(ink, &grounds);
    // As much of `color` as leaves `text` readable on it.
    let tinted = |color, amount| {
        moved(mix(page, color, amount), page, |ground| {
            contrast(text, ground) >= BODY_TEXT
        })
    };

    let accent = palette.accent.rgba();
    let cyan = palette.cyan.rgba();
    let (danger, success) = red_and_green(palette).unwrap_or((own.danger, own.success));
    let warning = in_hues(palette.yellow.rgba(), AMBERS).unwrap_or(own.warning);

    let blue = in_hues(palette.blue.rgba(), BLUES).unwrap_or(own.updated);

    let current = tinted(accent, 0.18);
    let page_wash = gradient(tinted(accent, 0.06), page);
    let icon_tile = gradient(tinted(accent, 0.18), tinted(cyan, 0.18));
    let success_fill = gradient(tinted(success, 0.18), tinted(success, 0.12));
    let removed_line = tinted(danger, 0.2);
    let added_line = tinted(success, 0.2);
    let removed_gutter = tinted(danger, 0.3);
    let added_gutter = tinted(success, 0.3);
    let updated_line = tinted(blue, 0.2);
    let updated_gutter = tinted(blue, 0.3);
    let state_grounds = |color| [tinted(color, 0.1), tinted(color, 0.4)];
    let [success_background, success_border] = state_grounds(success);
    let [warning_background, warning_border] = state_grounds(warning);
    let [danger_background, danger_border] = state_grounds(danger);

    let on_page = |more: &[Rgba]| [&grounds, more].concat();
    let muted_text = reading(
        mix(ink, page, 0.3),
        &on_page(&[
            current,
            page_wash.start,
            removed_gutter,
            added_gutter,
            updated_gutter,
        ]),
    );
    let accent = reading(
        accent,
        &on_page(&[current, page_wash.start, icon_tile.start, icon_tile.end]),
    );
    let success = reading(
        success,
        &on_page(&[
            current,
            success_background,
            success_fill.start,
            success_fill.end,
        ]),
    );
    let warning = reading(warning, &on_page(&[current, warning_background]));
    let danger = reading(danger, &on_page(&[current, danger_background]));
    let updated = reading(blue, &on_page(&[current]));
    // `near_end` is past the page, so what reads on the page reads under it too.
    let fill_moved = |amount| mix(accent, far_end, amount);

    let code_text = |color: Rgba| {
        reading(
            color,
            &[page, surface, added_line, removed_line, updated_line],
        )
    };
    let (function, property) = (code_text(palette.blue.rgba()), code_text(cyan));
    let (type_name, constant) = (
        code_text(palette.yellow.rgba()),
        code_text(palette.orange.rgba()),
    );

    Colors {
        background: page,
        code_ground: page,
        code_line_number: muted_text,
        sidebar,
        surface,
        surface_sheen,
        overlay,
        raised,
        inset,
        accent_border: mix(page, accent, 0.6),
        icon_tile,
        success_fill,
        hover,
        pressed,
        border: raised_by(0.2),
        subtle_border: raised_by(0.1),
        inline_code: moved(raised_by(0.14), far_end, |ground| {
            [page, surface]
                .iter()
                .all(|under| contrast(ground, *under) >= contrast(own.inline_code, own.surface))
        }),
        text,
        sidebar_text: reading(mix(ink, page, 0.08), &grounds),
        muted_text,
        text_selection: tinted(accent, 0.35),
        search_match: accent,
        vivid_marks: None,
        current,
        current_border: tinted(accent, 0.4),
        removed_line,
        added_line,
        removed_gutter,
        added_gutter,
        updated_line,
        updated_gutter,
        updated,
        removed_word: tinted(danger, 0.42),
        added_word: tinted(success, 0.42),
        accent,
        accent_fill: gradient(accent, fill_moved(0.08)),
        accent_fill_hover: gradient(fill_moved(0.1), fill_moved(0.18)),
        accent_fill_pressed: fill_moved(0.24),
        on_accent_fill: near_end,
        merged_fill: accent,
        closed_fill: danger,
        warning,
        warning_background,
        warning_border,
        success,
        success_background,
        success_border,
        danger,
        danger_background,
        danger_border,
        trail: gradient(accent, reading(cyan, &[page])),
        trail_done: gradient(success, mix(success, far_end, 0.15)),
        accent_shadow: own.shadow,
        page_wash,
        code: CodeColors {
            keyword: code_text(palette.magenta.rgba()),
            string: code_text(palette.green.rgba()),
            comment: code_text(muted_text),
            function,
            type_name,
            number: constant,
            constant,
            tag: code_text(palette.red.rgba()),
            attribute: property,
            property,
            variable: code_text(text),
            parameter: type_name,
            punctuation: code_text(muted_text),
        },
        ..own
    }
}

const REDS: RangeInclusive<f32> = -30.0..=25.0;
const AMBERS: RangeInclusive<f32> = 15.0..=75.0;
const BLUES: RangeInclusive<f32> = 190.0..=250.0;
const GREENS: RangeInclusive<f32> = 60.0..=165.0;

/// A theme may call blue, amber or grey its red or green. Then neither is taken, since added must be told
/// from removed and the two must look like a pair.
fn red_and_green(palette: OmarchyPalette) -> Option<(Rgba, Rgba)> {
    Some((
        in_hues(palette.red.rgba(), REDS)?,
        in_hues(palette.green.rgba(), GREENS)?,
    ))
}

/// The colour when its hue, in degrees, is one of `hues`; a grey has none.
fn in_hues(color: Rgba, hues: RangeInclusive<f32>) -> Option<Rgba> {
    const LEAST_SATURATION: f32 = 0.15;
    let Hsla { h, s, .. } = color.into();
    let degrees = h * 360.;
    (s >= LEAST_SATURATION && (hues.contains(&degrees) || hues.contains(&(degrees - 360.))))
        .then_some(color)
}
