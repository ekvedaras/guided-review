use gpui::{FontWeight, px};
use guided_review::app::components::palette::{
    Appearance, ButtonSize, ControlStyle, ListKind, MacAccent, OnOffLook, Theme, ToolbarLook,
};
use guided_review::oklch::Oklch;
use guided_review::platform::{OmarchyPalette, Os, ThemeColor};

const DESKTOP: OmarchyPalette = OmarchyPalette {
    background: ThemeColor::new(0x1c1d28),
    foreground: ThemeColor::new(0xc8d0e8),
    accent: ThemeColor::new(0x78a0f0),
    red: ThemeColor::new(0xe67078),
    orange: ThemeColor::new(0xe09068),
    yellow: ThemeColor::new(0xd8b870),
    green: ThemeColor::new(0x90c880),
    cyan: ThemeColor::new(0x70c0c8),
    blue: ThemeColor::new(0x78a0f0),
    magenta: ThemeColor::new(0xc890d8),
};

#[test]
fn macos_opens_in_the_mac_theme() {
    assert_eq!(
        Theme::first(
            Os::MacOs.native_look(),
            None,
            Appearance::Dark,
            MacAccent::Purple
        ),
        Theme::Mac(Appearance::Dark, MacAccent::Purple)
    );
}

#[test]
fn linux_opens_in_the_app_s_own_theme() {
    assert_eq!(
        Theme::first(
            Os::Linux.native_look(),
            None,
            Appearance::Light,
            MacAccent::Purple
        ),
        Theme::Own(Appearance::Light)
    );
}

#[test]
fn an_omarchy_desktop_s_theme_comes_before_the_os_s_look() {
    assert_eq!(
        Theme::first(
            Os::MacOs.native_look(),
            Some(DESKTOP),
            Appearance::Light,
            MacAccent::Purple
        ),
        Theme::Omarchy(DESKTOP)
    );
}

fn every_theme() -> Vec<Theme> {
    let mut themes = vec![Theme::Omarchy(DESKTOP)];
    for appearance in [Appearance::Light, Appearance::Dark] {
        themes.push(Theme::Own(appearance));
        themes.push(Theme::Mac(appearance, MacAccent::Blue));
    }
    themes
}

fn lightness(color: gpui::Rgba) -> f32 {
    (color.r + color.g + color.b) / 3.
}

#[test]
fn no_theme_lets_the_desktop_through_the_sidebar() {
    for theme in every_theme() {
        let colors = theme.colors();
        assert!(
            colors.sidebar.start.a >= 1. && colors.sidebar.end.a >= 1.,
            "{theme:?}: the sidebar is opaque"
        );
    }
}

#[test]
fn the_mac_theme_s_grounds_lean_visibly_to_a_cool_blue() {
    for appearance in [Appearance::Light, Appearance::Dark] {
        let colors = Theme::Mac(appearance, MacAccent::Blue).colors();
        for (name, ground) in [
            ("page", colors.background),
            ("sidebar", colors.sidebar.start),
            ("card", colors.surface),
        ] {
            // White cards in the light are the one neutral ground: they stand out by being the lightest.
            if appearance == Appearance::Light && name == "card" {
                continue;
            }
            let lean = match appearance {
                Appearance::Light => 0.025,
                Appearance::Dark => 0.04,
            };
            assert!(
                ground.b - ground.r >= lean,
                "{appearance:?} {name} leans to blue by {}",
                ground.b - ground.r
            );
        }
    }
}

#[test]
fn the_mac_theme_s_dark_page_is_darker_than_appkit_s_and_its_cards_lighter() {
    let colors = Theme::Mac(Appearance::Dark, MacAccent::Blue).colors();
    assert!(lightness(colors.background) < f32::from(0x1e_u8) / 255.);
    assert!(lightness(colors.surface) > lightness(colors.background));
    assert!(lightness(colors.sidebar.start) > lightness(colors.background));
}

#[test]
fn the_mac_theme_s_light_page_is_near_white_with_cards_and_a_sidebar_a_step_apart() {
    let colors = Theme::Mac(Appearance::Light, MacAccent::Blue).colors();
    assert!(lightness(colors.background) > 0.95);
    assert!(lightness(colors.surface) > lightness(colors.background));
    assert!(lightness(colors.sidebar.start) < lightness(colors.background) - 0.03);
}

#[test]
fn the_mac_theme_s_page_lies_flat_against_the_sidebar() {
    for appearance in [Appearance::Light, Appearance::Dark] {
        let colors = Theme::Mac(appearance, MacAccent::Blue).colors();
        assert_eq!(f32::from(colors.page_corner()), 0., "{appearance:?}");
        assert!(colors.page_shadow().is_empty(), "{appearance:?}");
    }
}

#[test]
fn the_other_themes_keep_the_page_lifted_off_the_sidebar_with_a_rounded_corner() {
    for theme in [
        Theme::Own(Appearance::Light),
        Theme::Own(Appearance::Dark),
        Theme::Omarchy(DESKTOP),
    ] {
        let colors = theme.colors();
        assert!(f32::from(colors.page_corner()) > 0., "{theme:?}");
        assert!(!colors.page_shadow().is_empty(), "{theme:?}");
    }
}

fn over(top: gpui::Rgba, under: gpui::Rgba) -> gpui::Rgba {
    let channel = |top_channel: f32, under_channel: f32| {
        under_channel + (top_channel - under_channel) * top.a
    };
    gpui::Rgba {
        r: channel(top.r, under.r),
        g: channel(top.g, under.g),
        b: channel(top.b, under.b),
        a: 1.,
    }
}

fn mac_themes() -> [Theme; 2] {
    [
        Theme::Mac(Appearance::Light, MacAccent::Blue),
        Theme::Mac(Appearance::Dark, MacAccent::Blue),
    ]
}

fn other_themes() -> [Theme; 3] {
    [
        Theme::Own(Appearance::Light),
        Theme::Own(Appearance::Dark),
        Theme::Omarchy(DESKTOP),
    ]
}

#[test]
fn the_mac_theme_tells_controls_apart_by_a_fill_with_no_outline_or_shadow() {
    for theme in mac_themes() {
        let colors = theme.colors();
        assert_eq!(colors.control_outline(colors.border).a, 0., "{theme:?}");
        assert!(
            colors.control_lift(colors.control_shadow()).is_empty(),
            "{theme:?}"
        );
        assert!(
            (lightness(colors.raised.start) - lightness(colors.background)).abs() > 0.04,
            "{theme:?}: a secondary button's fill stands out from the page"
        );
    }
}

#[test]
fn the_mac_theme_draws_no_outline_on_boxes_or_divider_between_rows() {
    for theme in mac_themes() {
        let colors = theme.colors();
        assert_eq!(colors.card_outline(colors.subtle_border).a, 0., "{theme:?}");
        assert_eq!(colors.row_divider(colors.subtle_border).a, 0., "{theme:?}");
        assert_ne!(
            colors.well_fill(),
            colors.background.into(),
            "{theme:?}: a field reads as one with no outline"
        );
    }
}

/// Brown is a dark, dull orange: amber laid thinly over a dark ground reads as one. The dark Mac theme keeps
/// a warning's ground a neutral step of its own grounds and puts the amber in the text and the edge.
#[test]
fn the_dark_mac_theme_s_warning_ground_is_a_neutral_step_with_the_amber_in_its_text_and_edge() {
    for accent in [MacAccent::Blue, MacAccent::Purple, MacAccent::Graphite] {
        let colors = Theme::Mac(Appearance::Dark, accent).colors();
        let ground = gpui::Hsla::from(colors.warning_background);
        let page = gpui::Hsla::from(colors.background);
        assert!(
            (ground.h - page.h).abs() * 360. < 20. || ground.s < 0.1,
            "{accent:?}: the ground keeps the page's hue, not amber's ({} against {})",
            ground.h * 360.,
            page.h * 360.
        );
        assert!(ground.l > page.l, "{accent:?}: a step off the page");
        for (name, amber) in [("text", colors.warning), ("edge", colors.warning_border)] {
            let amber = gpui::Hsla::from(amber);
            let hue = amber.h * 360.;
            assert!(
                (25. ..=50.).contains(&hue) && amber.s >= 0.4,
                "{accent:?} {name}: hue {hue}, saturation {} is amber or Apple's orange",
                amber.s
            );
        }
    }
}

fn rem_16(size: guided_review::app::components::palette::TextSize) -> f32 {
    f32::from(size.to_pixels(px(16.)))
}

#[test]
fn the_mac_theme_reads_prose_code_and_step_titles_a_step_larger_than_its_controls() {
    for theme in mac_themes() {
        let text = theme.colors().sizes.text;
        assert_eq!(
            rem_16(text.body),
            13.,
            "{theme:?}: controls keep AppKit's body"
        );
        assert_eq!(rem_16(text.prose), 15., "{theme:?}");
        assert_eq!(rem_16(text.code), 14., "{theme:?}");
        assert_eq!(rem_16(text.code_label), 12., "{theme:?}");
        assert_eq!(rem_16(text.step_title), 14., "{theme:?}");
    }
}

#[test]
fn the_other_themes_read_code_and_step_titles_at_the_sizes_they_always_had() {
    for theme in other_themes() {
        let text = theme.colors().sizes.text;
        assert_eq!(rem_16(text.prose), 16., "{theme:?}");
        assert_eq!(rem_16(text.code), rem_16(text.body), "{theme:?}");
        assert_eq!(rem_16(text.code_label), rem_16(text.caption), "{theme:?}");
        assert_eq!(rem_16(text.step_title), rem_16(text.body), "{theme:?}");
    }
}

#[test]
fn a_bullet_s_line_is_the_height_gpui_sets_for_the_text_it_sits_beside() {
    for theme in every_theme() {
        let sizes = theme.colors().sizes;
        for (line, size) in [
            (sizes.line.body, sizes.text.body),
            (sizes.line.prose, sizes.text.prose),
        ] {
            let set_by_gpui = rem_16(size) * 1.618;
            assert!(
                (f32::from(line) - set_by_gpui).abs() < 1.,
                "{theme:?}: {line:?} for text of {}",
                rem_16(size)
            );
        }
    }
}

#[test]
fn the_other_themes_keep_the_outlines_and_dividers_of_their_boxes() {
    for theme in other_themes() {
        let colors = theme.colors();
        assert_eq!(
            colors.card_outline(colors.subtle_border),
            colors.subtle_border,
            "{theme:?}"
        );
        assert_eq!(
            colors.row_divider(colors.subtle_border),
            colors.subtle_border,
            "{theme:?}"
        );
        assert_eq!(colors.well_fill(), colors.background.into(), "{theme:?}");
    }
}

#[test]
fn the_other_themes_keep_their_outlined_controls() {
    for theme in other_themes() {
        let colors = theme.colors();
        assert_eq!(
            colors.control_outline(colors.border),
            colors.border,
            "{theme:?}"
        );
        assert_eq!(
            colors.control_lift(colors.control_shadow()).len(),
            colors.control_shadow().len(),
            "{theme:?}"
        );
    }
}

#[test]
fn mac_buttons_are_capsules_and_the_other_themes_keep_their_corner() {
    for theme in mac_themes() {
        assert_eq!(theme.colors().control_corner(px(22.)), px(11.), "{theme:?}");
    }
    for theme in other_themes() {
        let colors = theme.colors();
        assert_eq!(
            colors.control_corner(px(22.)),
            px(colors.radii.control),
            "{theme:?}"
        );
    }
}

#[test]
fn a_mac_content_list_selects_its_row_in_a_neutral_fill_a_step_off_the_sidebar() {
    for theme in mac_themes() {
        let colors = theme.colors();
        let selected = colors.selected_row(ListKind::Content);
        let sidebar = colors.sidebar.start;
        let on_sidebar = over(selected.fill, sidebar);
        assert!(
            (lightness(on_sidebar) - lightness(sidebar)).abs() > 0.06,
            "{theme:?}: a step off the sidebar"
        );
        assert!(
            (selected.fill.r - selected.fill.b).abs() < 0.02,
            "{theme:?}: neutral, not the accent"
        );
        assert_eq!(selected.edge.a, 0., "{theme:?}");
        assert_eq!(selected.text, None, "{theme:?}");
        assert!(selected.weight >= FontWeight::SEMIBOLD, "{theme:?}");
    }
}

#[test]
fn a_mac_settings_list_selects_its_row_in_the_accent_with_white_text() {
    for theme in mac_themes() {
        let colors = theme.colors();
        let selected = colors.selected_row(ListKind::Settings);
        assert_eq!(selected.fill, colors.accent_fill.start, "{theme:?}");
        assert_eq!(selected.edge.a, 0., "{theme:?}");
        assert_eq!(selected.text, Some(colors.on_accent_fill), "{theme:?}");
    }
}

#[test]
fn the_other_themes_select_every_list_in_the_current_ground() {
    for theme in other_themes() {
        let colors = theme.colors();
        for list in [ListKind::Content, ListKind::Settings] {
            let selected = colors.selected_row(list);
            assert_eq!(selected.fill, colors.current, "{theme:?}");
            assert_eq!(selected.edge, colors.current_border, "{theme:?}");
            assert_eq!(selected.text, None, "{theme:?}");
            assert_eq!(selected.weight, FontWeight::MEDIUM, "{theme:?}");
        }
    }
}

#[test]
fn a_hovered_row_shows_on_every_ground_of_the_mac_theme_at_about_half_the_selection() {
    for theme in mac_themes() {
        let colors = theme.colors();
        for ground in [
            colors.background,
            colors.sidebar.start,
            colors.surface,
            colors.overlay,
        ] {
            let step = (lightness(over(colors.hover, ground)) - lightness(ground)).abs();
            assert!(step > 0.025, "{theme:?}: hover on {ground:?} is {step}");
        }
        let sidebar = colors.sidebar.start;
        let hover = (lightness(over(colors.hover, sidebar)) - lightness(sidebar)).abs();
        let selected = colors.selected_row(ListKind::Content).fill;
        let selection = (lightness(over(selected, sidebar)) - lightness(sidebar)).abs();
        let share = hover / selection;
        assert!((0.35..=0.65).contains(&share), "{theme:?}: {share}");
    }
}

#[test]
fn the_mac_title_bar_holds_toolbar_sized_controls_with_room_around_them() {
    for theme in mac_themes() {
        let colors = theme.colors();
        let size = colors.sizes.toolbar;
        let height = f32::from(colors.button_height(size));
        assert!((32. ..=36.).contains(&height), "{theme:?}: {height}");
        assert!(
            f32::from(colors.sizes.control.title_bar) >= height + 12.,
            "{theme:?}"
        );
    }
}

#[test]
fn the_other_themes_keep_their_title_bar_and_its_small_buttons() {
    for theme in other_themes() {
        let colors = theme.colors();
        assert_eq!(colors.sizes.toolbar, ButtonSize::Small, "{theme:?}");
        assert_eq!(colors.sizes.control.title_bar, px(40.), "{theme:?}");
    }
}

#[test]
fn the_window_buttons_sit_in_the_middle_of_the_title_bar() {
    for (bar, top) in [(40., 14.), (52., 20.)] {
        let options = Os::MacOs.titlebar("Window".into(), px(bar));
        let position = options
            .traffic_light_position
            .expect("macOS has window buttons");
        assert_eq!(position.y, px(top), "{bar}");
        assert_eq!(position.x, px(14.), "{bar}");
    }
}

#[test]
fn the_mac_theme_draws_an_on_off_setting_as_a_switch() {
    for theme in mac_themes() {
        assert_eq!(theme.colors().on_off_look(), OnOffLook::Switch, "{theme:?}");
    }
    for theme in other_themes() {
        assert_eq!(
            theme.colors().on_off_look(),
            OnOffLook::Segmented,
            "{theme:?}"
        );
    }
}

#[test]
fn a_mac_title_bar_shows_only_the_icon_of_its_actions_and_the_other_themes_their_names() {
    for theme in mac_themes() {
        assert_eq!(
            theme.colors().toolbar_look(),
            ToolbarLook::Adapts,
            "{theme:?}"
        );
    }
    for theme in other_themes() {
        assert_eq!(
            theme.colors().toolbar_look(),
            ToolbarLook::Labeled,
            "{theme:?}"
        );
    }
}

#[test]
fn a_capsule_is_half_the_height_in_the_mac_theme_and_the_given_corner_in_the_others() {
    for theme in mac_themes() {
        assert_eq!(theme.colors().capsule_or(6., px(24.)), px(12.), "{theme:?}");
    }
    for theme in other_themes() {
        assert_eq!(theme.colors().capsule_or(6., px(24.)), px(6.), "{theme:?}");
    }
}

#[test]
fn mac_corners_are_concentric_and_sheets_are_rounder_than_cards() {
    for theme in mac_themes() {
        let radii = theme.colors().radii;
        assert_eq!(
            radii.panel - radii.card,
            6.,
            "{theme:?}: padding of a card in a sheet"
        );
        assert_eq!(
            radii.card - radii.control,
            4.,
            "{theme:?}: a row inset in a card"
        );
        assert_eq!(
            radii.control - radii.inner,
            4.,
            "{theme:?}: a thumb in its track"
        );
        assert_eq!(radii.mark, 4., "{theme:?}");
    }
}

#[test]
fn the_other_themes_keep_a_sheet_as_round_as_a_card() {
    for theme in other_themes() {
        let radii = theme.colors().radii;
        assert_eq!(radii.panel, radii.card, "{theme:?}");
    }
}

#[test]
fn a_list_heading_reads_at_least_as_large_as_the_rows_under_it() {
    for theme in mac_themes() {
        let text = theme.colors().sizes.text;
        assert!(
            rem_16(text.list_heading) >= rem_16(text.body),
            "{theme:?}: rows of a sheet or picker are body size"
        );
    }
}

#[test]
fn the_other_themes_keep_their_list_headings_in_the_caption_size() {
    for theme in other_themes() {
        let text = theme.colors().sizes.text;
        assert_eq!(rem_16(text.list_heading), rem_16(text.caption), "{theme:?}");
    }
}

#[test]
fn the_dark_mac_theme_s_cards_and_sidebar_are_deep_and_its_text_bright() {
    let colors = Theme::Mac(Appearance::Dark, MacAccent::Blue).colors();
    assert!(lightness(colors.surface) < 0.14, "a card");
    assert!(lightness(colors.sidebar.start) < 0.125, "the sidebar");
    let contrast = relative_luminance_contrast(colors.sidebar_text, colors.sidebar.start);
    assert!(contrast >= 14., "sidebar text on the sidebar: {contrast}");
}

/// A field is a well: in the dark it is darker than the card it sits in, not a lighter slab.
#[test]
fn the_dark_mac_theme_s_text_field_is_darker_than_the_card_it_sits_in() {
    let colors = Theme::Mac(Appearance::Dark, MacAccent::Blue).colors();
    let ControlStyle::Filled(fills) = colors.control_style else {
        panic!("the Mac theme fills its controls");
    };
    assert!(lightness(over(fills.well, colors.surface)) < lightness(colors.surface));
}

#[test]
fn the_app_s_own_dark_theme_reads_its_sidebar_text_brighter() {
    let colors = Theme::Own(Appearance::Dark).colors();
    assert!(lightness(colors.sidebar_text) > 0.89);
}

fn relative_luminance_contrast(a: gpui::Rgba, b: gpui::Rgba) -> f32 {
    let linear = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance =
        |c: gpui::Rgba| 0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b);
    let (high, low) = (
        luminance(a).max(luminance(b)),
        luminance(a).min(luminance(b)),
    );
    (high + 0.05) / (low + 0.05)
}

/// A tint of green over the slate page leaned teal and one of red magenta, and both were greys that hinted at
/// a colour. The grounds of added and removed lines keep their colour's own hue and a clear chroma.
#[test]
fn the_mac_theme_s_added_and_removed_grounds_are_green_and_red_and_not_greys_that_lean() {
    for theme in mac_themes() {
        let colors = theme.colors();
        for (name, ground, hues) in [
            ("added gutter", colors.added_gutter, 135.0..160.0),
            ("removed gutter", colors.removed_gutter, 15.0..40.0),
        ] {
            let ground = Oklch::of_rgba(ground);
            assert!(
                hues.contains(&ground.h) && ground.c >= 0.05,
                "{theme:?} {name}: hue {}, chroma {}",
                ground.h,
                ground.c
            );
        }
    }
}
