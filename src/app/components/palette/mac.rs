//! The look of a macOS app. The grounds, labels, separators, selection and system colours are `AppKit`'s
//! named colours (`NSColor.windowBackgroundColor`, `labelColor`, `systemBlue`, ...) as macOS 27 draws
//! them in Aqua and Dark Aqua; a colour Apple gives with an alpha is laid over the ground it sits on.
//! The code colours are Xcode's Default (Light) and Default (Dark) themes. Where a colour of Apple's
//! would not read at body contrast on a ground the app draws it on (`tests/it/contrast.rs`), it is moved
//! towards black (light) or white (dark) as little as makes it read, as the Omarchy theme does.

use gpui::{Rgba, hsla, rgb};

use super::mixing::{BODY_TEXT, contrast, deepened, gradient, mix, moved, over};
use super::{
    Appearance, CodeColors, Colors, ControlStyle, Fills, Fonts, Gradient, MAC_FONTS, PageEdge,
    Radii, Sizes, VividMarks,
};

const STRONG_FILL_AGAINST_PAGE: f32 = 3.;

/// How far the dark panel ground lies from the page towards black.
const DARK_PANEL_DEPTH: f32 = 0.2;

/// The named colours of one appearance, as `AppKit` gives them.
struct System {
    /// `textBackgroundColor`: the page, and the ground of code. Leans to a cool blue-slate, more than Xcode's
    /// editor does, and the dark page is a step darker than `AppKit`'s `#1e1e1e`.
    text_background: u32,
    /// `underPageBackgroundColor` in the same cool tint, a step apart from the page: the sidebar's ground.
    under_page: u32,
    /// The ground of a card, a step lighter than the page.
    surface: u32,
    /// `labelColor`, `secondaryLabelColor`, `quaternaryLabelColor` and `separatorColor`: the label
    /// colour (black or white) at these alphas.
    label: u32,
    label_alpha: f32,
    secondary_label_alpha: f32,
    quaternary_label_alpha: f32,
    separator_alpha: f32,
    /// `unemphasizedSelectedContentBackgroundColor`.
    unemphasized_selection: u32,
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
    text_background: 0xf2f5fb,
    under_page: 0xe6ebf4,
    surface: 0xffffff,
    label: 0x000000,
    label_alpha: 0.847,
    secondary_label_alpha: 0.498,
    quaternary_label_alpha: 0.098,
    separator_alpha: 0.1,
    unemphasized_selection: 0xdcdce2,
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
    text_background: 0x11151d,
    under_page: 0x171c27,
    surface: 0x1a202c,
    label: 0xffffff,
    label_alpha: 0.92,
    secondary_label_alpha: 0.549,
    quaternary_label_alpha: 0.098,
    separator_alpha: 0.12,
    unemphasized_selection: 0x45454c,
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

/// The accent colour a Mac picks in System Settings. A Mac with none picked (Multicolor) draws blue, as
/// does a value this app does not know.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MacAccent {
    Graphite,
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
    Pink,
}

impl MacAccent {
    /// The accent from the global preference `AppleAccentColor`: -1 graphite, 0 red, 1 orange, 2 yellow,
    /// 3 green, 4 blue, 5 purple, 6 pink; absent when the Mac is on Multicolor.
    pub const fn from_preference(value: Option<i64>) -> Self {
        match value {
            Some(-1) => Self::Graphite,
            Some(0) => Self::Red,
            Some(1) => Self::Orange,
            Some(2) => Self::Yellow,
            Some(3) => Self::Green,
            Some(5) => Self::Purple,
            Some(6) => Self::Pink,
            Some(_) | None => Self::Blue,
        }
    }

    fn tint(self, appearance: Appearance) -> Tint {
        let (light, dark) = match self {
            Self::Graphite => GRAPHITE,
            Self::Red => RED,
            Self::Orange => ORANGE,
            Self::Yellow => YELLOW,
            Self::Green => GREEN,
            Self::Blue => BLUE,
            Self::Purple => PURPLE,
            Self::Pink => PINK,
        };
        match appearance {
            Appearance::Light => light,
            Appearance::Dark => dark,
        }
    }
}

/// What an accent colours, as `AppKit` gives it in one appearance.
struct Tint {
    /// The accent itself: the edge of a hovered control, the trail of a progress, the tint of the current line.
    base: u32,
    /// What text in the accent colour starts from.
    link: u32,
    /// `selectedContentBackgroundColor`: a selected row or a default button, under white.
    fill: u32,
    /// `selectedTextBackgroundColor`.
    selection: u32,
}

/// Blue in Aqua and Dark Aqua: `systemBlue`, `linkColor`, and the two selection colours. It is the colour of
/// Multicolor too. The other accents give `controlAccentColor` for `base` and `link`, since `AppKit` keeps
/// `systemBlue` and `linkColor` blue whatever the accent.
const BLUE: (Tint, Tint) = (
    Tint {
        base: 0x0088ff,
        link: 0x0068da,
        fill: 0x0064e1,
        selection: 0xb3d7ff,
    },
    Tint {
        base: 0x0091ff,
        link: 0x419cff,
        fill: 0x0059d1,
        selection: 0x3f638b,
    },
);

const fn tint(base: u32, fill: u32, selection: u32) -> Tint {
    Tint {
        base,
        link: base,
        fill,
        selection,
    }
}

/// `controlAccentColor`, `selectedContentBackgroundColor` and `selectedTextBackgroundColor` of each accent
/// in Aqua and Dark Aqua, read from `AppKit` on macOS 27 with the preference given as an argument.
const GRAPHITE: (Tint, Tint) = (
    tint(0x989898, 0x808080, 0xe0e0e0),
    tint(0x8c8c8c, 0x696969, 0x696969),
);
const RED: (Tint, Tint) = (
    tint(0xe0383e, 0xc4262b, 0xf6c4c5),
    tint(0xff5257, 0xd13539, 0x8b5759),
);
const ORANGE: (Tint, Tint) = (
    tint(0xf7821b, 0xd96b0a, 0xfddabb),
    tint(0xf7821b, 0xc96003, 0x896647),
);
const YELLOW: (Tint, Tint) = (
    tint(0xffc726, 0xe1ac15, 0xffeebe),
    tint(0xffc600, 0xd19e00, 0x8b7a3f),
);
const GREEN: (Tint, Tint) = (
    tint(0x62ba46, 0x4da033, 0xd0eac8),
    tint(0x62ba46, 0x43932a, 0x5c7654),
);
const PURPLE: (Tint, Tint) = (
    tint(0x953d96, 0x7d2a7e, 0xdfc5e0),
    tint(0xa550a7, 0x803482, 0x705771),
);
const PINK: (Tint, Tint) = (
    tint(0xf74f9e, 0xd93b86, 0xfdcbe2),
    tint(0xf74f9e, 0xc93379, 0x89576e),
);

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

/// macOS 26 rounds more than earlier releases and nests its corners: an inner shape's radius is its outer's
/// minus the padding between them. A sheet, popover or floating panel is 20, the cards inside it 14 (6 of
/// padding), a row or box inset in a card 10 (4), what sits inside that, a thumb in its track, 6 (4), and a
/// check box or inline code 4. Buttons, chips, key caps, switches, segmented controls and single-line
/// fields are capsules instead (`Colors::capsule_or`). No `AppKit` call reports these radii; the values are
/// chosen by eye from macOS 26 apps (Mail, System Settings) and the concentric rule.
const RADII: Radii = Radii {
    panel: 20.,
    card: 14.,
    control: 10.,
    inner: 6.,
    mark: 4.,
    pill: 999.,
};

pub(super) fn colors_of(appearance: Appearance, accent: MacAccent) -> Colors {
    let own = Colors::of(appearance);
    let system = match appearance {
        Appearance::Light => &AQUA,
        Appearance::Dark => &DARK_AQUA,
    };
    let tint = accent.tint(appearance);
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
            control: 0.,
        },
        Appearance::Dark => Shades {
            scrim: 0.5,
            shadow: 0.45,
            accent: 0.3,
            card: 0.,
            control: 0.,
        },
    };
    let sidebar = flat(rgb(system.under_page));
    let surface = rgb(system.surface);
    // A modal, popover or sheet reads best on a ground darker than the page in the dark, so its text and the
    // hover and selection fills laid on it stand out; in the light it is white over the dimmed page.
    let overlay = match appearance {
        Appearance::Light => surface,
        Appearance::Dark => mix(page, rgb(0x000000), DARK_PANEL_DEPTH),
    };
    // Controls are told apart by a fill, as macOS 26 draws them. The steps are the label colour laid over
    // whatever is under them, so a hovered row shows as well on the sidebar as in a palette.
    let step = |strength: f32| {
        label.opacity(match appearance {
            Appearance::Light => strength * 0.7,
            Appearance::Dark => strength,
        })
    };
    let raised_at = |strength: f32| {
        label_at(match appearance {
            Appearance::Light => strength * 0.6,
            Appearance::Dark => strength,
        })
    };
    let raised = flat(raised_at(0.13));
    let fills = Fills {
        selection: step(0.12),
        track: step(0.07),
        // A field is a well: darker than its card in the dark, where a lighter slab read as washed out.
        well: match appearance {
            Appearance::Light => step(0.07),
            Appearance::Dark => black(0.28),
        },
        thumb: match appearance {
            Appearance::Light => surface,
            Appearance::Dark => label_at(0.24),
        },
        raised_hover: raised_at(0.18),
    };
    let inset = label_at(system.quaternary_label_alpha);
    let hover = step(0.075);
    let pressed = rgb(system.unemphasized_selection);
    let current = tinted(tint.base, 0.12);
    let laid = |top: Rgba| [page, surface, overlay, sidebar.start].map(|ground| over(top, ground));
    let grounds = [
        &[
            page,
            surface,
            pressed,
            overlay,
            sidebar.start,
            raised.start,
            inset,
            fills.thumb,
        ][..],
        &laid(hover),
        &laid(fills.selection),
        &laid(fills.track),
        &laid(fills.well),
    ]
    .concat();
    let text = reading(label_at(system.label_alpha), &grounds);
    let on_page = |more: &[Rgba]| [&grounds, more].concat();

    // In the dark, green on slate glares more than red does, so the added grounds are the dimmer pair.
    let (removed_tints, added_tints) = match appearance {
        Appearance::Light => ([0.1, 0.2, 0.28], [0.1, 0.2, 0.28]),
        Appearance::Dark => ([0.085, 0.17, 0.25], [0.065, 0.14, 0.22]),
    };
    let [removed_line, removed_gutter, removed_word] = removed_tints.map(|a| tinted(system.red, a));
    let [added_line, added_gutter, added_word] = added_tints.map(|a| tinted(system.green, a));
    // A state's ground is a clear tint of its colour, not a wash: the chip reads as the colour it names.
    let state_grounds = |color| match appearance {
        Appearance::Light => [tinted(color, 0.2), tinted(color, 0.5)],
        Appearance::Dark => [tinted(color, 0.14), tinted(color, 0.4)],
    };
    let [success_background, success_border] = state_grounds(system.green);
    let [warning_background, warning_border] = match appearance {
        Appearance::Light => state_grounds(system.orange),
        // Amber laid over the dark slate reads as brown, so the ground is a neutral step and the amber is in
        // the text and the edge.
        Appearance::Dark => [label_at(0.07), warm_ground(0.34, 0.6)],
    };
    let [danger_background, danger_border] = state_grounds(system.red);
    let icon_tile = flat(current);
    let success_fill = flat(success_background);

    let muted_text = reading(
        label_at(system.secondary_label_alpha),
        &on_page(&[current, removed_gutter, added_gutter]),
    );
    // Graphite's selection in the dark is too light for the text over it.
    let text_selection = moved(rgb(tint.selection), page, |selection| {
        contrast(text, selection) >= BODY_TEXT
    });
    // Coloured words reach the contrast floor by lowering (light) or raising (dark) lightness at the colour's
    // own saturation, so green stays green and orange stays orange instead of going olive and brown.
    let end_lightness = match appearance {
        Appearance::Light => 0.,
        Appearance::Dark => 1.,
    };
    let vivid = |color: u32, grounds: &[Rgba]| {
        deepened(rgb(color), end_lightness, |color| {
            grounds
                .iter()
                .all(|ground| contrast(color, *ground) >= BODY_TEXT)
        })
    };
    let accent_text = vivid(tint.link, &on_page(&[current]));
    let success = vivid(system.green, &on_page(&[success_background]));
    let warning = vivid(system.orange, &on_page(&[warning_background]));
    let danger = vivid(system.red, &on_page(&[danger_background]));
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
    // White reads on the fill, as on the strong fills: AppKit's yellow, orange and green are too light.
    let accent_fill = moved(rgb(tint.fill), rgb(0x000000), |fill| {
        contrast(white, fill) >= BODY_TEXT
    });

    let code_text = |color: u32| reading(rgb(color), &[page, surface, added_line, removed_line]);
    let xcode = &system.xcode;
    let (function, property) = (code_text(xcode.function), code_text(xcode.property));

    Colors {
        radii: RADII,
        sizes: Sizes::MAC,
        fonts: *MAC_FONTS,
        background: page,
        sidebar,
        page_edge: PageEdge::Flush,
        control_style: ControlStyle::Filled(fills),
        surface,
        surface_sheen: surface,
        overlay,
        raised,
        inset,
        accent_border: rgb(tint.base),
        icon_tile,
        success_fill,
        hover,
        pressed,
        border: label_at(system.separator_alpha + 0.06),
        subtle_border: label_at(system.separator_alpha),
        inline_code: label_at(match appearance {
            Appearance::Light => 0.12,
            Appearance::Dark => 0.17,
        }),
        text,
        sidebar_text: text,
        muted_text,
        text_selection,
        search_match: accent_text,
        vivid_marks: Some(VividMarks {
            accent: rgb(tint.base),
            success: rgb(system.green),
            warning: rgb(system.orange),
            danger: rgb(system.red),
        }),
        current,
        current_border: tinted(tint.base, 0.3),
        removed_line,
        added_line,
        removed_gutter,
        added_gutter,
        removed_word,
        added_word,
        accent: accent_text,
        accent_fill: flat(accent_fill),
        accent_fill_hover: flat(mix(accent_fill, rgb(0x000000), 0.08)),
        accent_fill_pressed: mix(accent_fill, rgb(0x000000), 0.16),
        on_accent_fill: white,
        merged_fill: strong_fill(tint.fill),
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
        trail: flat(rgb(tint.base)),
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

/// Amber over the dark page is a brown: a dull orange of little lightness. The dark warning grounds keep amber's
/// hue, the yellow side of orange, at a lightness and saturation that read as a tint of their own.
fn warm_ground(lightness: f32, saturation: f32) -> Rgba {
    const AMBER_DEGREES: f32 = 42.;
    hsla(AMBER_DEGREES / 360., saturation, lightness, 1.).into()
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
