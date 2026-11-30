use guided_review::app::components::palette::{Appearance, MacAccent, Theme};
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
fn the_mac_theme_s_grounds_lean_cool() {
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
            assert!(ground.b > ground.r, "{appearance:?} {name} leans cool");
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

#[test]
fn the_mac_theme_s_current_row_glows_faintly_in_the_accent_colour() {
    for appearance in [Appearance::Light, Appearance::Dark] {
        let colors = Theme::Mac(appearance, MacAccent::Purple).colors();
        let glow = colors.current_row_shadow();
        assert_eq!(glow.len(), 1, "{appearance:?}");
        let shadow = &glow[0];
        assert!(
            shadow.color.a > 0. && shadow.color.a <= 0.3,
            "{appearance:?}: faint"
        );
        assert!(f32::from(shadow.blur_radius) >= 16., "{appearance:?}: soft");
        let accent = gpui::Rgba::from(shadow.color);
        let purple = gpui::Rgba::from(colors.accent_border);
        assert!(
            (accent.r - purple.r).abs() < 0.02 && (accent.b - purple.b).abs() < 0.02,
            "{appearance:?}: the accent's colour"
        );
    }
}

#[test]
fn the_other_themes_draw_no_glow() {
    for theme in [
        Theme::Own(Appearance::Light),
        Theme::Own(Appearance::Dark),
        Theme::Omarchy(DESKTOP),
    ] {
        assert!(theme.colors().current_row_shadow().is_empty(), "{theme:?}");
    }
}
