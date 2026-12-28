use gpui::Rgba;
use guided_review::app::components::palette::{
    Appearance, Colors, ListKind, MacAccent, Theme, Tone,
};
use guided_review::code_theme::CodeTheme;
use guided_review::platform::{OmarchyPalette, ThemeColor};
use guided_review::viewer::Capture;

const BODY_TEXT: f32 = 4.5;

fn channel(value: f32) -> f32 {
    if value <= 0.03928 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn luminance(color: Rgba) -> f32 {
    0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
}

fn contrast(text: Rgba, ground: Rgba) -> f32 {
    let (a, b) = (luminance(text) + 0.05, luminance(ground) + 0.05);
    a.max(b) / a.min(b)
}

fn over(top: Rgba, under: Rgba) -> Rgba {
    let channel = |top_channel: f32, under_channel: f32| {
        under_channel + (top_channel - under_channel) * top.a
    };
    Rgba {
        r: channel(top.r, under.r),
        g: channel(top.g, under.g),
        b: channel(top.b, under.b),
        a: 1.,
    }
}

fn hex(color: Rgba) -> String {
    format!("#{:06x}", u32::from(color) >> 8)
}

/// Every pair that falls short, named, so one run lists all of them.
fn shortfalls(theme: Theme) -> Vec<String> {
    shortfalls_coded(theme, CodeTheme::Default)
}

fn shortfalls_coded(theme: Theme, code: CodeTheme) -> Vec<String> {
    let colors = theme.colors_coded(code);
    let mut pairs: Vec<(String, Rgba, Rgba)> = Vec::new();
    let mut on = |text_name: &str, text: Rgba, grounds: &[(&str, Rgba)]| {
        for (ground_name, ground) in grounds {
            pairs.push((format!("{text_name} on {ground_name}"), text, *ground));
        }
    };
    let sidebar = [
        ("sidebar top", colors.sidebar.start),
        ("sidebar bottom", colors.sidebar.end),
    ];
    let with_sidebar = |grounds: &[(&'static str, Rgba)]| [grounds, &sidebar[..]].concat();
    // A hovered or selected row may be translucent: it is read over what it lies on.
    let selected = colors.selected_row(ListKind::Content).fill;
    let page_grounds = with_sidebar(&[
        ("background", colors.background),
        ("surface", colors.surface),
        ("hover on the page", over(colors.hover, colors.background)),
        ("hover on a card", over(colors.hover, colors.surface)),
        ("hover on an overlay", over(colors.hover, colors.overlay)),
        (
            "hover on the sidebar",
            over(colors.hover, colors.sidebar.start),
        ),
        (
            "selected row on the sidebar",
            over(selected, colors.sidebar.start),
        ),
        ("selected row on an overlay", over(selected, colors.overlay)),
        ("current", colors.current),
        ("overlay", colors.overlay),
        ("page_wash top", colors.page_wash.start),
    ]);
    on("text", colors.text, &page_grounds);
    on("muted_text", colors.muted_text, &page_grounds);
    on("search_match", colors.search_match, &page_grounds);
    on(
        "accent",
        colors.accent,
        &with_sidebar(&[
            ("background", colors.background),
            ("surface", colors.surface),
            ("current", colors.current),
            ("page_wash top", colors.page_wash.start),
        ]),
    );
    for (name, tone, own_ground) in [
        ("success", colors.success, colors.success_background),
        ("warning", colors.warning, colors.warning_background),
        ("danger", colors.danger, colors.danger_background),
    ] {
        // The status letter of a file row, which may be the current one or lie on a sheet.
        on(
            name,
            tone,
            &[("current", colors.current), ("overlay", colors.overlay)],
        );
        on(
            name,
            tone,
            &with_sidebar(&[
                ("background", colors.background),
                ("its own background", own_ground),
            ]),
        );
    }
    on(
        "updated",
        colors.updated,
        &with_sidebar(&[
            ("background", colors.background),
            ("current", colors.current),
            ("overlay", colors.overlay),
        ]),
    );
    on(
        "on_accent_fill",
        colors.on_accent_fill,
        &[
            ("accent_fill top", colors.accent_fill.start),
            ("accent_fill bottom", colors.accent_fill.end),
            ("accent_fill_hover top", colors.accent_fill_hover.start),
            ("accent_fill_hover bottom", colors.accent_fill_hover.end),
            ("accent_fill_pressed", colors.accent_fill_pressed),
        ],
    );
    // A theme's colours are measured on its own editor background; the default's on the page and cards too.
    let page_and_card = [
        ("background", colors.background),
        ("surface", colors.surface),
    ];
    let code_grounds = [
        ("code ground", colors.code_ground),
        ("added_line", colors.added_line),
        ("removed_line", colors.removed_line),
        ("updated_line", colors.updated_line),
    ];
    for capture in Capture::ALL {
        let grounds = if code == CodeTheme::Default {
            [&page_and_card[..], &code_grounds[..]].concat()
        } else {
            code_grounds.to_vec()
        };
        on(&format!("code {capture:?}"), colors.code(capture), &grounds);
    }
    on(
        "code_line_number",
        colors.code_line_number,
        &[
            ("code ground", colors.code_ground),
            ("added_gutter", colors.added_gutter),
            ("removed_gutter", colors.removed_gutter),
            ("updated_gutter", colors.updated_gutter),
        ],
    );
    on(
        "text",
        colors.text,
        &[
            ("text_selection", colors.text_selection),
            (
                "added_word, a changed word in plain text",
                colors.added_word,
            ),
            (
                "removed_word, a changed word in plain text",
                colors.removed_word,
            ),
            (
                "current_border, the gutter of selected lines",
                colors.current_border,
            ),
        ],
    );
    let control_grounds = [
        ("raised top", colors.raised.start),
        ("raised bottom", colors.raised.end),
        ("inset", colors.inset),
    ];
    on("text", colors.text, &control_grounds);
    on("muted_text", colors.muted_text, &control_grounds);
    on("accent", colors.accent, &control_grounds);
    on(
        "danger",
        colors.danger,
        &[
            ("surface", colors.surface),
            ("raised top", colors.raised.start),
            ("overlay", colors.overlay),
        ],
    );
    on(
        "success",
        colors.success,
        &[
            ("success_fill top", colors.success_fill.start),
            ("success_fill bottom", colors.success_fill.end),
        ],
    );
    on(
        "accent",
        colors.accent,
        &[
            ("icon_tile top", colors.icon_tile.start),
            ("icon_tile bottom", colors.icon_tile.end),
        ],
    );
    on(
        "sidebar_text",
        colors.sidebar_text,
        &with_sidebar(&[
            ("hover", over(colors.hover, colors.sidebar.start)),
            ("selected row", over(selected, colors.sidebar.start)),
            ("pressed", colors.pressed),
        ]),
    );
    pairs
        .into_iter()
        .filter_map(|(name, text, ground)| {
            let ratio = contrast(text, ground);
            (ratio < BODY_TEXT)
                .then(|| format!("{name}: {} on {} is {ratio:.2}", hex(text), hex(ground)))
        })
        .collect()
}

const STRONG_FILL_AGAINST_PAGE: f32 = 3.0;

#[test]
fn the_merged_and_closed_chips_are_strong_fills_with_white_content_in_both_appearances() {
    for appearance in [Appearance::Light, Appearance::Dark] {
        let colors = Colors::of(appearance);
        for tone in [Tone::Accent, Tone::Danger] {
            let strong = colors.strong_tone(tone);
            assert_eq!(
                strong.text, colors.on_accent_fill,
                "{tone:?} {appearance:?} text"
            );
            assert!(
                contrast(strong.text, strong.background) >= BODY_TEXT,
                "{tone:?} {appearance:?}: white on its fill"
            );
            assert!(
                contrast(strong.background, colors.background) >= STRONG_FILL_AGAINST_PAGE,
                "{tone:?} {appearance:?}: the fill stands out from the page"
            );
        }
    }
}

const INLINE_CODE_LIGHT: f32 = 1.2;
const INLINE_CODE_DARK: f32 = 1.3;

#[test]
fn the_ground_of_inline_code_stands_out_from_the_page_and_from_a_card_in_both_appearances() {
    for (appearance, least) in [
        (Appearance::Light, INLINE_CODE_LIGHT),
        (Appearance::Dark, INLINE_CODE_DARK),
    ] {
        let colors = Colors::of(appearance);
        for (under, ground) in [("page", colors.background), ("card", colors.surface)] {
            assert!(
                contrast(colors.inline_code, ground) >= least,
                "{appearance:?}: inline code on the {under}"
            );
        }
    }
}

#[test]
fn every_code_theme_reads_at_body_contrast_on_the_grounds_of_each_look() {
    let looks = [
        Theme::Own(Appearance::Light),
        Theme::Own(Appearance::Dark),
        Theme::Mac(Appearance::Light, MacAccent::from_preference(None)),
        Theme::Mac(Appearance::Dark, MacAccent::from_preference(None)),
    ];
    for code in CodeTheme::ALL {
        for theme in looks {
            assert_eq!(
                shortfalls_coded(theme, code),
                Vec::<String>::new(),
                "{code:?} on {theme:?}"
            );
        }
    }
}

#[test]
fn a_code_theme_changes_the_code_and_the_diff_grounds_and_the_default_changes_nothing() {
    let theme = Theme::Own(Appearance::Dark);
    let plain = theme.colors();
    let coded = theme.colors_coded(CodeTheme::Gruvbox);
    assert_ne!(plain.code(Capture::Keyword), coded.code(Capture::Keyword));
    assert_ne!(plain.added_line, coded.added_line);
    assert_ne!(plain.removed_gutter, coded.removed_gutter);
    assert_eq!(plain.background, coded.background);
    let same = theme.colors_coded(CodeTheme::Default);
    assert_eq!(plain.code(Capture::Keyword), same.code(Capture::Keyword));
    assert_eq!(plain.added_line, same.added_line);
}

#[test]
fn a_code_theme_picked_replaces_an_omarchy_theme_s_code_colours_and_the_default_keeps_them() {
    let theme = Theme::Omarchy(DARK);
    let desktop = theme.colors();
    let picked = theme.colors_coded(CodeTheme::Gruvbox);
    assert_ne!(
        desktop.code(Capture::Keyword),
        picked.code(Capture::Keyword)
    );
    assert_ne!(desktop.added_line, picked.added_line);
    let default = theme.colors_coded(CodeTheme::Default);
    assert_eq!(
        desktop.code(Capture::Keyword),
        default.code(Capture::Keyword)
    );
}

#[test]
fn every_text_colour_of_the_light_appearance_reads_at_body_contrast() {
    assert_eq!(
        shortfalls(Theme::Own(Appearance::Light)),
        Vec::<String>::new()
    );
}

#[test]
fn every_text_colour_of_the_dark_appearance_reads_at_body_contrast() {
    assert_eq!(
        shortfalls(Theme::Own(Appearance::Dark)),
        Vec::<String>::new()
    );
}

const ACCENTS: [MacAccent; 8] = [
    MacAccent::Graphite,
    MacAccent::Red,
    MacAccent::Orange,
    MacAccent::Yellow,
    MacAccent::Green,
    MacAccent::Blue,
    MacAccent::Purple,
    MacAccent::Pink,
];

fn mac_themes() -> Vec<Theme> {
    ACCENTS
        .into_iter()
        .flat_map(|accent| {
            [Appearance::Light, Appearance::Dark].map(|appearance| Theme::Mac(appearance, accent))
        })
        .collect()
}

#[test]
fn every_text_colour_of_the_mac_theme_reads_at_body_contrast() {
    for theme in mac_themes() {
        assert_eq!(shortfalls(theme), Vec::<String>::new(), "{theme:?}");
    }
}

#[test]
fn the_strong_fills_and_the_ground_of_inline_code_stand_out_in_the_mac_theme() {
    for theme in mac_themes() {
        let colors = theme.colors();
        for tone in [Tone::Accent, Tone::Danger] {
            let strong = colors.strong_tone(tone);
            assert!(
                contrast(strong.text, strong.background) >= BODY_TEXT,
                "{theme:?}: {tone:?} text on its fill"
            );
            assert!(
                contrast(strong.background, colors.background) >= STRONG_FILL_AGAINST_PAGE,
                "{theme:?}: the {tone:?} fill on the page"
            );
        }
        let least = match theme.appearance() {
            Appearance::Light => INLINE_CODE_LIGHT,
            Appearance::Dark => INLINE_CODE_DARK,
        };
        for ground in [colors.background, colors.surface] {
            assert!(
                contrast(colors.inline_code, ground) >= least,
                "{theme:?}: inline code"
            );
        }
    }
}

#[test]
fn the_mac_theme_tells_added_from_removed() {
    for theme in mac_themes() {
        assert!(tells_added_from_removed(&theme.colors()), "{theme:?}");
    }
}

const fn palette(
    background: u32,
    foreground: u32,
    accent: u32,
    [red, orange, yellow, green, cyan, blue, magenta]: [u32; 7],
) -> OmarchyPalette {
    OmarchyPalette {
        background: ThemeColor::new(background),
        foreground: ThemeColor::new(foreground),
        accent: ThemeColor::new(accent),
        red: ThemeColor::new(red),
        orange: ThemeColor::new(orange),
        yellow: ThemeColor::new(yellow),
        green: ThemeColor::new(green),
        cyan: ThemeColor::new(cyan),
        blue: ThemeColor::new(blue),
        magenta: ThemeColor::new(magenta),
    }
}

const DARK_HUES: [u32; 7] = [
    0xe67078, 0xe09068, 0xd8b870, 0x90c880, 0x70c0c8, 0x78a0f0, 0xc890d8,
];
const LIGHT_HUES: [u32; 7] = [
    0xc82040, 0xd06030, 0xd89020, 0x409030, 0x209098, 0x2060e0, 0xc060b0,
];

const DARK: OmarchyPalette = palette(0x1c1d28, 0xc8d0e8, 0x78a0f0, DARK_HUES);
const LIGHT: OmarchyPalette = palette(0xf6f2e8, 0x504c68, 0x50909c, LIGHT_HUES);
const GREYS_ON_BLACK: OmarchyPalette = palette(
    0x000000,
    0xffffff,
    0x8c8c8c,
    [
        0xa4a4a4, 0xb8b8b8, 0xcccccc, 0xb4b4b4, 0xb0b0b0, 0x8c8c8c, 0x9a9a9a,
    ],
);
const GREYS_ON_WHITE: OmarchyPalette = palette(
    0xffffff,
    0x000000,
    0x6c6c6c,
    [
        0x2a2a2a, 0x484848, 0x4a4a4a, 0x3a3a3a, 0x3e3e3e, 0x1a1a1a, 0x2e2e2e,
    ],
);
const ALL_BLUE: OmarchyPalette = palette(
    0x16242e,
    0xd8e4f0,
    0x88c8e8,
    [
        0x4c84b0, 0x88c8e8, 0x70a4c8, 0x5c94bc, 0xb4e4f4, 0x70b8e0, 0x88c8e8,
    ],
);
const YELLOW_GREEN_SWAPPED: OmarchyPalette = palette(
    0x121212,
    0xbcbcbc,
    0xe48c10,
    [
        0xd06060, 0xc43c3c, 0xb81c1c, 0xffc008, 0xbcbcbc, 0xe48c10, 0xd06060,
    ],
);
const FAINT: OmarchyPalette = palette(0x30383c, 0x8a9088, 0x50584c, [0x685844; 7]);

const SALMON_AND_STEEL: OmarchyPalette = palette(
    0x0c0c0c,
    0xfafafa,
    0xb49890,
    [
        0xc48c7c, 0x6c6074, 0x6c6074, 0x88a8b0, 0xa4a0b4, 0xb49890, 0xc4d8e0,
    ],
);
const BROWN_RED: OmarchyPalette = palette(
    0x222222,
    0xc2c2b0,
    0x78824c,
    [
        0x685844, 0x8c6040, 0xb46c44, 0x608860, 0xc8a454, 0x78824c, 0xb87844,
    ],
);
const PASTELS: OmarchyPalette = palette(
    0x2e343f,
    0xd8dee8,
    0x82a0c0,
    [
        0xbe626a, 0xd4967a, 0xeaca8a, 0xa2be8c, 0x88c0d0, 0x82a0c0, 0xb48eac,
    ],
);
const OLIVE_GREEN: OmarchyPalette = palette(
    0x282828,
    0xd4be98,
    0x7caea2,
    [
        0xea6a62, 0xe0865c, 0xd8a656, 0xa8b464, 0x88b482, 0x7caea2, 0xd2869a,
    ],
);

const THEMES: [(&str, OmarchyPalette); 11] = [
    ("salmon and steel", SALMON_AND_STEEL),
    ("brown red", BROWN_RED),
    ("pastels", PASTELS),
    ("olive green", OLIVE_GREEN),
    ("dark", DARK),
    ("light", LIGHT),
    ("greys on black", GREYS_ON_BLACK),
    ("greys on white", GREYS_ON_WHITE),
    ("all blue", ALL_BLUE),
    ("yellow green swapped", YELLOW_GREEN_SWAPPED),
    ("faint", FAINT),
];

#[test]
fn every_text_colour_of_an_omarchy_theme_reads_at_body_contrast() {
    for (name, palette) in THEMES {
        assert_eq!(
            shortfalls(Theme::Omarchy(palette)),
            Vec::<String>::new(),
            "{name}"
        );
    }
}

#[test]
fn the_strong_fills_and_the_ground_of_inline_code_stand_out_in_an_omarchy_theme() {
    for (name, palette) in THEMES {
        let colors = Theme::Omarchy(palette).colors();
        for tone in [Tone::Accent, Tone::Danger] {
            let strong = colors.strong_tone(tone);
            assert!(
                contrast(strong.text, strong.background) >= BODY_TEXT,
                "{name}: {tone:?} text on its fill"
            );
            assert!(
                contrast(strong.background, colors.background) >= STRONG_FILL_AGAINST_PAGE,
                "{name}: the {tone:?} fill on the page"
            );
        }
        let least = match Theme::Omarchy(palette).appearance() {
            Appearance::Light => INLINE_CODE_LIGHT,
            Appearance::Dark => INLINE_CODE_DARK,
        };
        for ground in [colors.background, colors.surface] {
            assert!(
                contrast(colors.inline_code, ground) >= least,
                "{name}: inline code"
            );
        }
    }
}

#[test]
fn the_page_is_the_omarchy_theme_s_background_and_light_or_dark_with_it() {
    for (palette, appearance) in [(DARK, Appearance::Dark), (LIGHT, Appearance::Light)] {
        let theme = Theme::Omarchy(palette);
        assert_eq!(theme.appearance(), appearance);
        assert_eq!(
            hex(theme.colors().background),
            hex(palette.background.rgba())
        );
        assert_eq!(hex(theme.colors().text), hex(palette.foreground.rgba()));
    }
}

/// Against the page: a removed line leans red, an added one green.
fn tells_added_from_removed(colors: &Colors) -> bool {
    let page = colors.background;
    let dominant = |color: Rgba| {
        let leans = [color.r - page.r, color.g - page.g, color.b - page.b];
        (0..leans.len()).max_by(|a, b| leans[*a].total_cmp(&leans[*b]))
    };
    let (red, green) = (Some(0), Some(1));
    [colors.removed_line, colors.removed_word, colors.danger]
        .into_iter()
        .all(|color| dominant(color) == red)
        && [colors.added_line, colors.added_word, colors.success]
            .into_iter()
            .all(|color| dominant(color) == green)
}

#[test]
fn a_theme_with_no_red_and_green_of_its_own_still_tells_added_from_removed() {
    for (name, palette) in THEMES {
        assert!(
            tells_added_from_removed(&Theme::Omarchy(palette).colors()),
            "{name}"
        );
    }
}

/// A red from the theme beside a green from the app would not look like a pair.
#[test]
fn a_theme_with_only_one_of_red_and_green_keeps_neither() {
    let own = Theme::Omarchy(OmarchyPalette {
        red: ThemeColor::new(0xffc008),
        ..YELLOW_GREEN_SWAPPED
    });

    assert_eq!(
        hex(Theme::Omarchy(YELLOW_GREEN_SWAPPED).colors().danger),
        hex(own.colors().danger)
    );
}

#[test]
fn the_grounds_of_added_and_removed_lines_are_not_near_the_same() {
    const LEAST_APART: f32 = 0.05;
    for (name, palette) in THEMES {
        let Colors {
            removed_line: removed,
            added_line: added,
            ..
        } = Theme::Omarchy(palette).colors();
        let apart = [
            removed.r - added.r,
            removed.g - added.g,
            removed.b - added.b,
        ]
        .into_iter()
        .fold(0., |most: f32, channel| most.max(channel.abs()));
        assert!(
            apart >= LEAST_APART,
            "{name}: {} and {}",
            hex(removed),
            hex(added)
        );
    }
}

#[test]
fn a_theme_s_own_red_and_green_are_kept() {
    for palette in [DARK, OLIVE_GREEN, PASTELS] {
        let colors = Theme::Omarchy(palette).colors();
        for (shown, named) in [
            (colors.danger, palette.red),
            (colors.success, palette.green),
        ] {
            let degrees_apart = (hue(shown) - hue(named.rgba())).abs();
            assert!(
                degrees_apart < 2.,
                "{} is not the hue of {named:?}",
                hex(shown)
            );
        }
    }
}

fn hue(color: Rgba) -> f32 {
    gpui::Hsla::from(color).h * 360.
}

/// How far a hovered row stands from the ground of the panel its list lies on: a list's hover must
/// show clearly on every theme (docs/wiki/review-ux.md, "Every list follows one set of rules").
const HOVER_APART: f32 = 1.1;

#[test]
fn a_hovered_row_stands_apart_from_the_panel_its_list_lies_on_in_every_theme() {
    let themes = [
        ("own light".to_owned(), Theme::Own(Appearance::Light)),
        ("own dark".to_owned(), Theme::Own(Appearance::Dark)),
    ]
    .into_iter()
    .chain(
        mac_themes()
            .into_iter()
            .map(|theme| (format!("{theme:?}"), theme)),
    )
    .chain(
        THEMES
            .into_iter()
            .map(|(name, palette)| (name.to_owned(), Theme::Omarchy(palette))),
    );
    let faint: Vec<String> = themes
        .filter_map(|(name, theme)| {
            let colors = theme.colors();
            let ratio = contrast(over(colors.hover, colors.overlay), colors.overlay);
            (ratio < HOVER_APART).then(|| format!("{name}: {ratio:.3}"))
        })
        .collect();

    assert_eq!(faint, Vec::<String>::new());
}

fn saturation(color: Rgba) -> f32 {
    gpui::Hsla::from(color).s
}

#[test]
fn a_coloured_word_in_the_mac_theme_keeps_the_saturation_of_its_system_colour() {
    let dull: Vec<String> = mac_themes()
        .into_iter()
        .flat_map(|theme| {
            let colors = theme.colors();
            [
                ("success", colors.success, 0.5),
                ("warning", colors.warning, 0.9),
                ("danger", colors.danger, 0.9),
            ]
            .into_iter()
            .filter(move |(_, color, least)| saturation(*color) < *least)
            .map(move |(name, color, _)| format!("{theme:?} {name} {}", hex(color)))
        })
        .collect();

    assert_eq!(dull, Vec::<String>::new());
}

#[test]
fn a_mark_that_holds_no_text_is_the_mac_system_colour_and_in_other_themes_the_text_colour() {
    for appearance in [Appearance::Light, Appearance::Dark] {
        let own = Theme::Own(appearance).colors();
        for tone in [Tone::Success, Tone::Warning, Tone::Danger, Tone::Accent] {
            assert_eq!(
                own.mark(tone),
                own.tone(tone).text,
                "own {appearance:?} {tone:?}"
            );
        }
        let mac = Theme::Mac(appearance, MacAccent::Blue).colors();
        let brighter: Vec<Tone> = [Tone::Success, Tone::Warning, Tone::Danger]
            .into_iter()
            .filter(|tone| luminance(mac.mark(*tone)) < luminance(mac.tone(*tone).text))
            .collect();
        match appearance {
            Appearance::Light => assert_eq!(
                brighter,
                Vec::<Tone>::new(),
                "light marks are lighter than their words"
            ),
            Appearance::Dark => {}
        }
    }
}

/// How far the page behind a modal, dimmed by the scrim, stands from the modal's own ground: in the dark
/// the panel is deeper than the page, so its hairline edge and shadow carry the separation.
const PANEL_APART_FROM_PAGE: [(Appearance, f32); 2] =
    [(Appearance::Light, 1.25), (Appearance::Dark, 1.04)];
/// The least contrast the label colour keeps on a modal's ground, over the body floor.
const PANEL_TEXT: f32 = 12.;
/// Likewise on a selected row of the panel, which is a step lighter than the ground.
const SELECTED_ROW_TEXT: f32 = 9.;

#[test]
fn the_mac_theme_s_modal_ground_gives_its_text_high_contrast_and_stands_apart_from_the_page_behind()
{
    for theme in mac_themes() {
        let colors = theme.colors();
        let behind = over(colors.scrim, colors.background);
        let apart = contrast(colors.overlay, behind);
        let least = PANEL_APART_FROM_PAGE
            .iter()
            .find(|(appearance, _)| matches!(theme, Theme::Mac(own, _) if own == *appearance))
            .map_or(1., |(_, least)| *least);
        assert!(
            apart >= least,
            "{theme:?}: the panel {} on the dimmed page {} is {apart:.2}",
            hex(colors.overlay),
            hex(behind)
        );
        let text = contrast(colors.text, colors.overlay);
        assert!(
            text >= PANEL_TEXT,
            "{theme:?}: text on the panel is {text:.2}"
        );
        let selected = over(colors.selected_row(ListKind::Content).fill, colors.overlay);
        let selected_text = contrast(colors.text, selected);
        assert!(
            selected_text >= SELECTED_ROW_TEXT,
            "{theme:?}: text on a selected row of the panel is {selected_text:.2}"
        );
    }
}

#[test]
fn the_dark_mac_panel_is_darker_than_the_page_it_floats_over() {
    for accent in ACCENTS {
        let colors = Theme::Mac(Appearance::Dark, accent).colors();
        assert!(
            luminance(colors.overlay) < luminance(colors.background),
            "{accent:?}: panel {} page {}",
            hex(colors.overlay),
            hex(colors.background)
        );
    }
}

/// Light enough to lie under code, yet not taken for an added or a removed line.
#[test]
fn the_ground_of_an_updated_line_is_told_from_the_added_and_the_removed_one() {
    const LEAST_APART: f32 = 0.02;
    let apart = |a: Rgba, b: Rgba| {
        [a.r - b.r, a.g - b.g, a.b - b.b]
            .into_iter()
            .fold(0., |most: f32, channel| most.max(channel.abs()))
    };
    let own = [Appearance::Light, Appearance::Dark].map(Theme::Own);
    let omarchy = THEMES.map(|(_, palette)| Theme::Omarchy(palette));
    for theme in own.into_iter().chain(omarchy) {
        for code in CodeTheme::ALL {
            let colors = theme.colors_coded(code);
            for (name, updated, other) in [
                ("added line", colors.updated_line, colors.added_line),
                ("removed line", colors.updated_line, colors.removed_line),
                ("added gutter", colors.updated_gutter, colors.added_gutter),
                (
                    "removed gutter",
                    colors.updated_gutter,
                    colors.removed_gutter,
                ),
            ] {
                assert!(
                    apart(updated, other) >= LEAST_APART,
                    "{theme:?} {code:?} {name}: {} and {}",
                    hex(updated),
                    hex(other)
                );
            }
        }
    }
}
