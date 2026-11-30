use gpui::WindowBackgroundAppearance;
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

#[test]
fn the_mac_theme_shows_the_desktop_blurred_behind_the_window() {
    for appearance in [Appearance::Light, Appearance::Dark] {
        assert_eq!(
            Theme::Mac(appearance, MacAccent::Blue).window_background(),
            WindowBackgroundAppearance::Blurred,
            "{appearance:?}"
        );
    }
}

#[test]
fn the_app_s_own_theme_and_an_omarchy_theme_keep_the_window_opaque() {
    for theme in [
        Theme::Own(Appearance::Light),
        Theme::Own(Appearance::Dark),
        Theme::Omarchy(DESKTOP),
    ] {
        assert_eq!(
            theme.window_background(),
            WindowBackgroundAppearance::Opaque,
            "{theme:?}"
        );
    }
}

#[test]
fn the_sidebar_alone_lets_the_desktop_through_in_the_mac_theme() {
    for appearance in [Appearance::Light, Appearance::Dark] {
        let colors = Theme::Mac(appearance, MacAccent::Blue).colors();
        assert!(
            colors.sidebar.start.a < 1. && colors.sidebar.end.a < 1.,
            "{appearance:?}: the sidebar is translucent"
        );
        let opaque = [
            ("background", colors.background),
            ("surface", colors.surface),
            ("overlay", colors.overlay),
            ("raised", colors.raised.start),
            ("inset", colors.inset),
            ("hover", colors.hover),
            ("pressed", colors.pressed),
            ("current", colors.current),
            ("page_wash", colors.page_wash.start),
            ("accent_fill", colors.accent_fill.start),
        ];
        for (name, ground) in opaque {
            assert!(ground.a >= 1., "{appearance:?}: {name} is opaque");
        }
    }
}
