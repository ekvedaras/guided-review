use std::path::PathBuf;

use guided_review::app::components::palette::{
    Appearance, Fonts, MacAccent, OS_FONTS, Theme, font_files,
};
use guided_review::platform::{FontRole, NativeLook, Os};

#[test]
fn macos_names_its_own_fonts_without_asking_what_is_installed() {
    let not_asked = |family: &str| panic!("asked whether {family} is installed");
    let no_default = || panic!("asked for the default family");

    assert_eq!(
        Os::MacOs.font(FontRole::Text, not_asked, no_default),
        "Helvetica Neue"
    );
    assert_eq!(
        Os::MacOs.font(FontRole::Code, not_asked, no_default),
        "Menlo"
    );
}

#[test]
fn linux_takes_its_first_choice_that_is_installed() {
    let no_default = || panic!("asked for the default family");

    assert_eq!(
        Os::Linux.font(
            FontRole::Text,
            |family| ["Noto Sans", "Liberation Sans"].contains(&family),
            no_default
        ),
        "Noto Sans"
    );
    assert_eq!(
        Os::Linux.font(
            FontRole::Code,
            |family| family == "Liberation Mono",
            no_default
        ),
        "Liberation Mono"
    );
}

#[test]
fn linux_falls_back_to_the_default_family_when_none_of_its_choices_is_installed() {
    assert_eq!(
        Os::Linux.font(FontRole::Text, |_| false, || "Default Sans"),
        "Default Sans"
    );
    assert_eq!(
        Os::Linux.font(FontRole::Code, |_| false, || "Default Mono"),
        "Default Mono"
    );
}

#[test]
fn the_mac_theme_sets_text_in_the_system_font() {
    assert_eq!(Fonts::mac(|_| true).text, ".SystemUIFont");
}

#[test]
fn the_mac_theme_sets_code_in_sf_mono_when_it_is_installed() {
    assert_eq!(Fonts::mac(|family| family == "SF Mono").code, "SF Mono");
}

#[test]
fn the_mac_theme_sets_code_in_menlo_when_sf_mono_is_not_installed() {
    assert_eq!(Fonts::mac(|family| family != "SF Mono").code, "Menlo");
}

#[test]
fn the_app_fonts_are_installed_files() {
    let mut families = vec![OS_FONTS.text, OS_FONTS.code];
    if Os::RUNNING.native_look() == Some(NativeLook::MacOs) {
        let mac = Theme::Mac(Appearance::Light, MacAccent::Blue)
            .colors()
            .fonts;
        families.extend([mac.drawn_text, mac.code]);
    }
    for family in families {
        let files = font_files(family);

        assert!(!files.is_empty(), "{family} has no file");
        assert!(files.iter().all(|file| file.is_file()), "{files:?}");
    }
}

#[test]
fn a_family_that_is_not_installed_has_no_files() {
    assert_eq!(font_files("No Such Family Anywhere"), Vec::<PathBuf>::new());
}
