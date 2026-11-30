use guided_review::app::components::palette::{Appearance, MacAccent, Theme};
use guided_review::platform::{OmarchyPalette, Os, ThemeColor};

#[test]
fn each_value_of_the_accent_preference_is_its_accent() {
    let accents = [
        (-1, MacAccent::Graphite),
        (0, MacAccent::Red),
        (1, MacAccent::Orange),
        (2, MacAccent::Yellow),
        (3, MacAccent::Green),
        (4, MacAccent::Blue),
        (5, MacAccent::Purple),
        (6, MacAccent::Pink),
    ];
    for (value, accent) in accents {
        assert_eq!(MacAccent::from_preference(Some(value)), accent, "{value}");
    }
}

#[test]
fn no_accent_preference_is_blue() {
    assert_eq!(MacAccent::from_preference(None), MacAccent::Blue);
}

#[test]
fn an_accent_preference_this_app_does_not_know_is_blue() {
    for value in [-2, 7, 100, i64::MIN, i64::MAX] {
        assert_eq!(
            MacAccent::from_preference(Some(value)),
            MacAccent::Blue,
            "{value}"
        );
    }
}

#[test]
fn the_accent_colours_the_default_button_the_selection_and_the_progress_trail() {
    for appearance in [Appearance::Light, Appearance::Dark] {
        let blue = Theme::Mac(appearance, MacAccent::Blue).colors();
        for accent in [
            MacAccent::Graphite,
            MacAccent::Red,
            MacAccent::Orange,
            MacAccent::Yellow,
            MacAccent::Green,
            MacAccent::Purple,
            MacAccent::Pink,
        ] {
            let colors = Theme::Mac(appearance, accent).colors();
            assert_ne!(colors.accent_fill, blue.accent_fill, "{accent:?} fill");
            assert_ne!(colors.accent, blue.accent, "{accent:?} text");
            assert_ne!(colors.trail, blue.trail, "{accent:?} trail");
            assert_ne!(colors.current, blue.current, "{accent:?} current");
            assert_ne!(
                colors.text_selection, blue.text_selection,
                "{accent:?} selection"
            );
        }
    }
}

#[test]
fn two_accents_do_not_share_a_colour_of_the_default_button() {
    let accents = [
        MacAccent::Graphite,
        MacAccent::Red,
        MacAccent::Orange,
        MacAccent::Yellow,
        MacAccent::Green,
        MacAccent::Blue,
        MacAccent::Purple,
        MacAccent::Pink,
    ];
    let fills: Vec<_> = accents
        .iter()
        .map(|accent| Theme::Mac(Appearance::Light, *accent).colors().accent_fill)
        .collect();
    for (at, fill) in fills.iter().enumerate() {
        assert!(!fills[..at].contains(fill), "{:?}", accents[at]);
    }
}

#[test]
fn the_accent_does_not_touch_the_greens_and_reds_of_a_diff() {
    for accent in [MacAccent::Red, MacAccent::Green] {
        let blue = Theme::Mac(Appearance::Dark, MacAccent::Blue).colors();
        let colors = Theme::Mac(Appearance::Dark, accent).colors();
        assert_eq!(colors.added_line, blue.added_line);
        assert_eq!(colors.removed_line, blue.removed_line);
    }
}

#[test]
fn a_mac_follows_the_window_and_the_accent_system_settings_has_now() {
    assert_eq!(
        Theme::Mac(Appearance::Light, MacAccent::Blue).followed(Appearance::Dark, MacAccent::Pink),
        Theme::Mac(Appearance::Dark, MacAccent::Pink)
    );
}

#[test]
fn the_app_s_own_theme_follows_the_window_and_has_no_accent_to_take() {
    assert_eq!(
        Theme::Own(Appearance::Light).followed(Appearance::Dark, MacAccent::Pink),
        Theme::Own(Appearance::Dark)
    );
}

#[test]
fn an_omarchy_theme_follows_neither() {
    let palette = OmarchyPalette {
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
    assert_eq!(
        Theme::Omarchy(palette).followed(Appearance::Light, MacAccent::Pink),
        Theme::Omarchy(palette)
    );
}

#[test]
fn linux_has_no_accent_preference() {
    assert_eq!(Os::Linux.accent_preference(), None);
}
