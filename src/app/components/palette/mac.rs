//! The look of a macOS app. The grounds, labels, separators, selection and system colours are `AppKit`'s
//! named colours (`NSColor.windowBackgroundColor`, `labelColor`, `systemBlue`, ...) as macOS 27 draws
//! them in Aqua and Dark Aqua; a colour Apple gives with an alpha is laid over the ground it sits on.
//! The code colours are Xcode's Default (Light) and Default (Dark) themes. Where a colour of Apple's
//! would not read at body contrast on a ground the app draws it on (`tests/it/contrast.rs`), it is moved
//! towards black (light) or white (dark) as little as makes it read, as the Omarchy theme does.

use gpui::{Rgba, hsla};

use crate::oklch::{Oklch, lch, rgb};

use super::mixing::{BODY_TEXT, contrast, deepened, gradient, mix, moved, over, rich_tint};
use super::{
    Appearance, CodeColors, Colors, ControlStyle, Fills, Fonts, Gradient, MAC_FONTS, PageEdge,
    Radii, Sizes, VividMarks,
};

const STRONG_FILL_AGAINST_PAGE: f32 = 3.;

/// How many times the chroma of its tint amount the added and removed grounds get, so they read as green and
/// red and not as a grey that leans; the grounds' lightness is the mix's, so text contrast holds. The dark's
/// amounts are smaller (green glares on slate), so its factor is larger.
const fn diff_richness(appearance: Appearance) -> f32 {
    match appearance {
        Appearance::Light => 1.7,
        Appearance::Dark => 1.9,
    }
}
/// The same for the ground and the edge of a state's chip or band. The edge stays nearer a plain mix, since
/// its light tints lie close to the edge of sRGB.
const STATE_GROUND_RICHNESS: f32 = 1.4;
const STATE_BORDER_RICHNESS: f32 = 1.15;

/// How far the dark panel ground lies from the page towards black.
const DARK_PANEL_DEPTH: f32 = 0.2;

/// The named colours of one appearance, as `AppKit` gives them.
struct System {
    /// `textBackgroundColor`: the page, and the ground of code. Leans to a cool blue-slate, more than Xcode's
    /// editor does, and the dark page is a step darker than `AppKit`'s `#1e1e1e`.
    text_background: Oklch,
    /// `underPageBackgroundColor` in the same cool tint, a step apart from the page: the sidebar's ground.
    under_page: Oklch,
    /// The ground of a card, a step lighter than the page.
    surface: Oklch,
    /// `labelColor`, `secondaryLabelColor`, `quaternaryLabelColor` and `separatorColor`: the label
    /// colour (black or white) at these alphas.
    label: Oklch,
    label_alpha: f32,
    secondary_label_alpha: f32,
    quaternary_label_alpha: f32,
    separator_alpha: f32,
    /// `unemphasizedSelectedContentBackgroundColor`.
    unemphasized_selection: Oklch,
    green: Oklch,
    red: Oklch,
    orange: Oklch,
    xcode: Xcode,
}

/// Xcode's default theme for one appearance.
struct Xcode {
    keyword: Oklch,
    string: Oklch,
    comment: Oklch,
    function: Oklch,
    type_name: Oklch,
    number: Oklch,
    attribute: Oklch,
    property: Oklch,
}

const AQUA: System = System {
    text_background: lch(0.9696, 0.0086, 264.52),
    under_page: lch(0.9389, 0.0133, 262.38),
    surface: lch(1., 0., 0.),
    label: lch(0., 0., 0.),
    label_alpha: 0.847,
    secondary_label_alpha: 0.498,
    quaternary_label_alpha: 0.098,
    separator_alpha: 0.1,
    unemphasized_selection: lch(0.8962, 0.0081, 286.23),
    green: lch(0.7303, 0.1944, 147.44),
    red: lch(0.6532, 0.2328, 25.74),
    orange: lch(0.7533, 0.172, 55.72),
    xcode: Xcode {
        keyword: lch(0.4944, 0.1958, 331.08),
        string: lch(0.5247, 0.2018, 28.56),
        comment: lch(0.523_505, 0.045, 244.49),
        function: lch(0.4634, 0.1758, 301.32),
        type_name: lch(0.4109, 0.12, 243.03),
        number: lch(0.3933, 0.2627, 267.91),
        attribute: lch(0.5071, 0.125, 83.81),
        property: lch(0.4985, 0.1, 205.73),
    },
};

const DARK_AQUA: System = System {
    text_background: lch(0.1954, 0.0174, 264.05),
    under_page: lch(0.2267, 0.0228, 265.6),
    surface: lch(0.2433, 0.0247, 263.95),
    label: lch(1., 0., 0.),
    label_alpha: 0.92,
    secondary_label_alpha: 0.549,
    quaternary_label_alpha: 0.098,
    separator_alpha: 0.12,
    unemphasized_selection: lch(0.393, 0.0117, 285.85),
    green: lch(0.7556, 0.2082, 146.98),
    red: lch(0.662, 0.2246, 25.12),
    orange: lch(0.7619, 0.167, 57.05),
    xcode: Xcode {
        keyword: lch(0.7069, 0.2007, 356.67),
        string: lch(0.7035, 0.1811, 27.72),
        comment: lch(0.6336, 0.04, 246.02),
        function: lch(0.6328, 0.1875, 302.44),
        type_name: lch(0.8278, 0.1212, 222.16),
        number: lch(0.8007, 0.14, 98.39),
        attribute: lch(0.6645, 0.13, 59.68),
        property: lch(0.7226, 0.11, 176.67),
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
    base: Oklch,
    /// What text in the accent colour starts from.
    link: Oklch,
    /// `selectedContentBackgroundColor`: a selected row or a default button, under white.
    fill: Oklch,
    /// `selectedTextBackgroundColor`.
    selection: Oklch,
}

/// Blue in Aqua and Dark Aqua: `systemBlue`, `linkColor`, and the two selection colours. It is the colour of
/// Multicolor too. The other accents give `controlAccentColor` for `base` and `link`, since `AppKit` keeps
/// `systemBlue` and `linkColor` blue whatever the accent.
const BLUE: (Tint, Tint) = (
    Tint {
        base: lch(0.6321, 0.2018, 254.09),
        link: lch(0.537, 0.1926, 257.25),
        fill: lch(0.5343, 0.2062, 258.91),
        selection: lch(0.8667, 0.0677, 251.3),
    },
    Tint {
        base: lch(0.6515, 0.192, 251.47),
        link: lch(0.6857, 0.1695, 253.16),
        fill: lch(0.4986, 0.1991, 259.6),
        selection: lch(0.4904, 0.0768, 252.01),
    },
);

const fn tint(base: Oklch, fill: Oklch, selection: Oklch) -> Tint {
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
    tint(
        lch(0.6797, 0., 0.),
        lch(0.5999, 0., 0.),
        lch(0.9067, 0., 0.),
    ),
    tint(
        lch(0.6401, 0., 0.),
        lch(0.5208, 0., 0.),
        lch(0.5208, 0., 0.),
    ),
);
const RED: (Tint, Tint) = (
    tint(
        lch(0.5999, 0.204, 24.22),
        lch(0.5338, 0.1929, 25.5),
        lch(0.8646, 0.0573, 16.98),
    ),
    tint(
        lch(0.6794, 0.2089, 23.12),
        lch(0.5707, 0.1925, 24.57),
        lch(0.5153, 0.0692, 17.24),
    ),
);
const ORANGE: (Tint, Tint) = (
    tint(
        lch(0.7247, 0.1741, 53.99),
        lch(0.6467, 0.1639, 51.85),
        lch(0.9099, 0.0566, 63.56),
    ),
    tint(
        lch(0.7247, 0.1741, 53.99),
        lch(0.6064, 0.1573, 50.95),
        lch(0.5383, 0.0636, 62.37),
    ),
);
const YELLOW: (Tint, Tint) = (
    tint(
        lch(0.8564, 0.1676, 86.89),
        lch(0.7724, 0.1545, 85.61),
        lch(0.951, 0.0645, 90.86),
    ),
    tint(
        lch(0.8536, 0.1745, 87.53),
        lch(0.7273, 0.149, 85.31),
        lch(0.5821, 0.0814, 93.64),
    ),
);
const GREEN: (Tint, Tint) = (
    tint(
        lch(0.7092, 0.1749, 138.92),
        lch(0.6308, 0.1658, 139.16),
        lch(0.9089, 0.0532, 138.33),
    ),
    tint(
        lch(0.7092, 0.1749, 138.92),
        lch(0.5911, 0.1603, 139.27),
        lch(0.5356, 0.06, 138.43),
    ),
);
const PURPLE: (Tint, Tint) = (
    tint(
        lch(0.513, 0.1621, 327.18),
        lch(0.4422, 0.1547, 327.32),
        lch(0.8534, 0.0464, 324.84),
    ),
    tint(
        lch(0.5686, 0.1574, 326.53),
        lch(0.4609, 0.1452, 326.61),
        lch(0.4916, 0.0511, 325.08),
    ),
);
const PINK: (Tint, Tint) = (
    tint(
        lch(0.6811, 0.2145, 355.52),
        lch(0.6077, 0.2035, 356.16),
        lch(0.8922, 0.0635, 349.11),
    ),
    tint(
        lch(0.6811, 0.2145, 355.52),
        lch(0.5703, 0.1942, 357.02),
        lch(0.5194, 0.073, 350.83),
    ),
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
        Appearance::Dark => mix(page, rgb(lch(0., 0., 0.)), DARK_PANEL_DEPTH),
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
    let current = rich_tint(
        page,
        tint.base,
        0.12,
        match appearance {
            Appearance::Light => 2.,
            Appearance::Dark => 2.5,
        },
    );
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
    let diff_tint =
        |color: Oklch, amount| rich_tint(page, color, amount, diff_richness(appearance));
    let [removed_line, removed_gutter, removed_word] =
        removed_tints.map(|a| diff_tint(system.red, a));
    let [added_line, added_gutter, added_word] = added_tints.map(|a| diff_tint(system.green, a));
    let blue = match appearance {
        Appearance::Light => BLUE.0.base,
        Appearance::Dark => BLUE.1.base,
    };
    let [updated_line, updated_gutter] =
        [removed_tints[0], removed_tints[1]].map(|a| diff_tint(blue, a));
    // A state's ground is a clear tint of its colour, not a wash: the chip reads as the colour it names.
    let state_grounds = |color| {
        let (ground_amount, border_amount) = match appearance {
            Appearance::Light => (0.2, 0.5),
            Appearance::Dark => (0.14, 0.4),
        };
        [
            rich_tint(page, color, ground_amount, STATE_GROUND_RICHNESS),
            rich_tint(page, color, border_amount, STATE_BORDER_RICHNESS),
        ]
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
        &on_page(&[current, removed_gutter, added_gutter, updated_gutter]),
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
    let vivid = |color: Oklch, grounds: &[Rgba]| {
        deepened(color, end_lightness, |color| {
            grounds
                .iter()
                .all(|ground| contrast(color, *ground) >= BODY_TEXT)
        })
    };
    let accent_text = vivid(tint.link, &on_page(&[current]));
    let success = vivid(system.green, &on_page(&[current, success_background]));
    let warning = vivid(system.orange, &on_page(&[current, warning_background]));
    let danger = vivid(system.red, &on_page(&[current, danger_background]));
    let updated = vivid(blue, &on_page(&[current]));
    let white = rgb(lch(1., 0., 0.));
    // A chip seen from afar: white reads on it, and it stands out from the page.
    let strong_fill = |color: Oklch| {
        let under_white = moved(rgb(color), rgb(lch(0., 0., 0.)), |fill| {
            contrast(white, fill) >= BODY_TEXT
        });
        moved(under_white, white, |fill| {
            contrast(fill, page) >= STRONG_FILL_AGAINST_PAGE
        })
    };
    // White reads on the fill, as on the strong fills: AppKit's yellow, orange and green are too light.
    let accent_fill = moved(rgb(tint.fill), rgb(lch(0., 0., 0.)), |fill| {
        contrast(white, fill) >= BODY_TEXT
    });

    let code_text = |color: Oklch| {
        reading(
            rgb(color),
            &[page, surface, added_line, removed_line, updated_line],
        )
    };
    let xcode = &system.xcode;
    let (function, property) = (code_text(xcode.function), code_text(xcode.property));

    Colors {
        radii: RADII,
        sizes: Sizes::MAC,
        fonts: *MAC_FONTS,
        background: page,
        code_ground: page,
        code_line_number: muted_text,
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
        current_border: rich_tint(page, tint.base, 0.3, 1.3),
        removed_line,
        added_line,
        removed_gutter,
        added_gutter,
        updated_line,
        updated_gutter,
        updated,
        removed_word,
        added_word,
        accent: accent_text,
        accent_fill: flat(accent_fill),
        accent_fill_hover: flat(mix(accent_fill, rgb(lch(0., 0., 0.)), 0.08)),
        accent_fill_pressed: mix(accent_fill, rgb(lch(0., 0., 0.)), 0.16),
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
    rgb(lch(0., 0., 0.)).opacity(alpha)
}

/// Mac controls and grounds are flat: a run whose ends are one colour.
fn flat(color: Rgba) -> Gradient {
    gradient(color, color)
}
