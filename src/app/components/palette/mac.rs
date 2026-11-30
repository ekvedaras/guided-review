//! The look of a macOS app. The grounds, labels, separators, selection and system colours are `AppKit`'s
//! named colours (`NSColor.windowBackgroundColor`, `labelColor`, `systemBlue`, ...) as macOS 27 draws
//! them in Aqua and Dark Aqua; a colour Apple gives with an alpha is laid over the ground it sits on.
//! The code colours are Xcode's Default (Light) and Default (Dark) themes. Where a colour of Apple's
//! would not read at body contrast on a ground the app draws it on (`tests/it/contrast.rs`), it is moved
//! towards black (light) or white (dark) as little as makes it read, as the Omarchy theme does.

use gpui::{Rgba, rgb};

use super::mixing::{BODY_TEXT, contrast, gradient, mix, moved};
use super::{Appearance, CodeColors, Colors, Fonts, Gradient, MAC_FONTS, Radii, Sizes};

const STRONG_FILL_AGAINST_PAGE: f32 = 3.;

/// The named colours of one appearance, as `AppKit` gives them.
struct System {
    /// `textBackgroundColor`: the page, and the ground of code.
    text_background: u32,
    /// `underPageBackgroundColor`: what a sidebar stands on.
    under_page: u32,
    /// `labelColor`, `secondaryLabelColor`, `quaternaryLabelColor` and `separatorColor`: the label
    /// colour (black or white) at these alphas.
    label: u32,
    label_alpha: f32,
    secondary_label_alpha: f32,
    quaternary_label_alpha: f32,
    separator_alpha: f32,
    /// `controlColor`'s alpha over the page; in the light it is opaque white.
    control_alpha: f32,
    /// `unemphasizedSelectedContentBackgroundColor`.
    unemphasized_selection: u32,
    /// `selectedTextBackgroundColor`.
    selected_text: u32,
    /// `selectedContentBackgroundColor`: a selected row or a default button, under white.
    selected_content: u32,
    /// `linkColor`.
    link: u32,
    blue: u32,
    green: u32,
    red: u32,
    orange: u32,
    xcode: Xcode,
}

/// Xcode's default theme for one appearance.
struct Xcode {
    keyword: u32,
    string: u32,
    comment: u32,
    function: u32,
    type_name: u32,
    number: u32,
    attribute: u32,
    property: u32,
}

const AQUA: System = System {
    text_background: 0xffffff,
    under_page: 0xf6f6f6,
    label: 0x000000,
    label_alpha: 0.847,
    secondary_label_alpha: 0.498,
    quaternary_label_alpha: 0.098,
    separator_alpha: 0.1,
    control_alpha: 0.,
    unemphasized_selection: 0xdcdcdc,
    selected_text: 0xb3d7ff,
    selected_content: 0x0064e1,
    link: 0x0068da,
    blue: 0x0088ff,
    green: 0x34c759,
    red: 0xff383c,
    orange: 0xff8d28,
    xcode: Xcode {
        keyword: 0x9b2393,
        string: 0xc41a16,
        comment: 0x5d6c79,
        function: 0x6c36a9,
        type_name: 0x0b4f79,
        number: 0x1c00cf,
        attribute: 0x815f03,
        property: 0x326d74,
    },
};

const DARK_AQUA: System = System {
    text_background: 0x1e1e1e,
    under_page: 0x282828,
    label: 0xffffff,
    label_alpha: 0.847,
    secondary_label_alpha: 0.549,
    quaternary_label_alpha: 0.098,
    separator_alpha: 0.12,
    control_alpha: 0.247,
    unemphasized_selection: 0x464646,
    selected_text: 0x3f638b,
    selected_content: 0x0059d1,
    link: 0x419cff,
    blue: 0x0091ff,
    green: 0x30d158,
    red: 0xff4245,
    orange: 0xff9230,
    xcode: Xcode {
        keyword: 0xfc5fa3,
        string: 0xfc6a5d,
        comment: 0x7f8c98,
        function: 0xa167e6,
        type_name: 0x5dd8ff,
        number: 0xd0bf69,
        attribute: 0xbf8555,
        property: 0x67b7a4,
    },
};

impl Fonts {
    /// The system font, which gpui calls `.SystemUIFont` and the font database `System Font`, and
    /// SF Mono for code when it is installed: macOS keeps its own copy hidden from other apps, and
    /// Xcode and the SF Mono download install it. Else Menlo, which comes with macOS.
    pub fn mac(installed: impl Fn(&str) -> bool) -> Self {
        Self {
            text: ".SystemUIFont",
            code: if installed("SF Mono") {
                "SF Mono"
            } else {
                "Menlo"
            },
            drawn_text: if installed("System Font") {
                "System Font"
            } else {
                "Helvetica Neue"
            },
        }
    }
}

/// Apple's corners: 6 px on a push button or a field, 10 px on a grouped box or a popover.
const RADII: Radii = Radii {
    card: 10.,
    control: 6.,
    inner: 4.,
    mark: 3.,
    pill: 999.,
};

pub(super) fn colors_of(appearance: Appearance) -> Colors {
    let own = Colors::of(appearance);
    let system = match appearance {
        Appearance::Light => &AQUA,
        Appearance::Dark => &DARK_AQUA,
    };
    let page = rgb(system.text_background);
    let label = rgb(system.label);
    let far_end = label;
    // A colour Apple gives as the label colour at an alpha, laid over the page.
    let label_at = |alpha| mix(page, label, alpha);
    let tinted = |color: u32, amount| mix(page, rgb(color), amount);
    let reading = |color: Rgba, grounds: &[Rgba]| {
        moved(color, far_end, |color| {
            grounds
                .iter()
                .all(|ground| contrast(color, *ground) >= BODY_TEXT)
        })
    };

    let shade = match appearance {
        Appearance::Light => Shades {
            scrim: 0.25,
            shadow: 0.14,
            accent: 0.12,
            card: 0.05,
            control: 0.14,
        },
        Appearance::Dark => Shades {
            scrim: 0.5,
            shadow: 0.45,
            accent: 0.3,
            card: 0.,
            control: 0.35,
        },
    };
    let sidebar = flat(rgb(system.under_page));
    let surface = label_at(0.035);
    let overlay = match appearance {
        Appearance::Light => page,
        Appearance::Dark => label_at(0.08),
    };
    let raised = match appearance {
        Appearance::Light => flat(page),
        Appearance::Dark => flat(label_at(system.control_alpha)),
    };
    let inset = label_at(system.quaternary_label_alpha);
    let hover = label_at(0.07);
    let pressed = rgb(system.unemphasized_selection);
    let current = tinted(system.blue, 0.12);
    let grounds = [
        page,
        surface,
        hover,
        pressed,
        overlay,
        sidebar.start,
        raised.start,
        inset,
    ];
    let text = reading(label_at(system.label_alpha), &grounds);
    let on_page = |more: &[Rgba]| [&grounds, more].concat();

    let [removed_line, removed_gutter, removed_word] =
        [0.1, 0.2, 0.28].map(|a| tinted(system.red, a));
    let [added_line, added_gutter, added_word] = [0.1, 0.2, 0.28].map(|a| tinted(system.green, a));
    let state_grounds = |color| [tinted(color, 0.1), tinted(color, 0.35)];
    let [success_background, success_border] = state_grounds(system.green);
    let [warning_background, warning_border] = state_grounds(system.orange);
    let [danger_background, danger_border] = state_grounds(system.red);
    let icon_tile = flat(current);
    let success_fill = flat(success_background);

    let muted_text = reading(
        label_at(system.secondary_label_alpha),
        &on_page(&[current, removed_gutter, added_gutter]),
    );
    let accent = reading(rgb(system.link), &on_page(&[current]));
    let success = reading(rgb(system.green), &on_page(&[success_background]));
    let warning = reading(rgb(system.orange), &on_page(&[warning_background]));
    let danger = reading(rgb(system.red), &on_page(&[danger_background]));
    let white = rgb(0xffffff);
    // A chip seen from afar: white reads on it, and it stands out from the page.
    let strong_fill = |color: u32| {
        let under_white = moved(rgb(color), rgb(0x000000), |fill| {
            contrast(white, fill) >= BODY_TEXT
        });
        moved(under_white, white, |fill| {
            contrast(fill, page) >= STRONG_FILL_AGAINST_PAGE
        })
    };
    let accent_fill = rgb(system.selected_content);

    let code_text = |color: u32| reading(rgb(color), &[page, surface, added_line, removed_line]);
    let xcode = &system.xcode;
    let (function, property) = (code_text(xcode.function), code_text(xcode.property));

    Colors {
        radii: RADII,
        sizes: Sizes::MAC,
        fonts: *MAC_FONTS,
        background: page,
        sidebar,
        surface,
        surface_sheen: surface,
        overlay,
        raised,
        inset,
        accent_border: rgb(system.blue),
        icon_tile,
        success_fill,
        hover,
        pressed,
        border: label_at(system.separator_alpha + 0.06),
        subtle_border: label_at(system.separator_alpha),
        inline_code: label_at(0.12),
        text,
        sidebar_text: text,
        muted_text,
        text_selection: rgb(system.selected_text),
        current,
        current_border: tinted(system.blue, 0.3),
        removed_line,
        added_line,
        removed_gutter,
        added_gutter,
        removed_word,
        added_word,
        accent,
        accent_fill: flat(accent_fill),
        accent_fill_hover: flat(mix(accent_fill, rgb(0x000000), 0.08)),
        accent_fill_pressed: mix(accent_fill, rgb(0x000000), 0.16),
        on_accent_fill: white,
        merged_fill: strong_fill(system.selected_content),
        closed_fill: strong_fill(system.red),
        warning,
        warning_background,
        warning_border,
        success,
        success_background,
        success_border,
        danger,
        danger_background,
        danger_border,
        trail: flat(rgb(system.blue)),
        trail_done: flat(rgb(system.green)),
        page_wash: flat(page),
        scrim: black(shade.scrim),
        shadow: black(shade.shadow),
        accent_shadow: black(shade.accent),
        card_shadow: black(shade.card),
        control_shadow: black(shade.control),
        code: CodeColors {
            keyword: code_text(xcode.keyword),
            string: code_text(xcode.string),
            comment: code_text(xcode.comment),
            function,
            type_name: code_text(xcode.type_name),
            number: code_text(xcode.number),
            constant: code_text(xcode.number),
            tag: code_text(xcode.keyword),
            attribute: code_text(xcode.attribute),
            property,
            variable: text,
            parameter: text,
            punctuation: muted_text,
        },
        ..own
    }
}

/// The alphas of black for the shadows: softer than the app's own, as a Mac window's are.
struct Shades {
    scrim: f32,
    shadow: f32,
    accent: f32,
    card: f32,
    control: f32,
}

fn black(alpha: f32) -> Rgba {
    rgb(0x000000).opacity(alpha)
}

/// Mac controls and grounds are flat: a run whose ends are one colour.
fn flat(color: Rgba) -> Gradient {
    gradient(color, color)
}
