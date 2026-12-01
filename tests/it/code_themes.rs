use crate::support::folders_in;
use guided_review::app_icon::Look;
use guided_review::code_theme::CodeTheme;
use guided_review::config::Config;
use guided_review::viewer::Settings;
use std::path::Path;

fn loaded_from(config: &str) -> (tempfile::TempDir, Settings) {
    let home = tempfile::TempDir::new().unwrap();
    let path = home.path().join(".config/guided-review/config.toml");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, config).unwrap();
    let settings = Settings::load(&folders_in(home.path())).unwrap();
    (home, settings)
}

fn config_text(home: &Path) -> String {
    std::fs::read_to_string(home.join(".config/guided-review/config.toml")).unwrap()
}

#[test]
fn every_theme_reads_back_from_its_config_text_and_a_stranger_reads_as_none() {
    for theme in CodeTheme::ALL {
        assert_eq!(CodeTheme::of_config_text(theme.config_text()), Some(theme));
    }
    assert_eq!(CodeTheme::of_config_text("neon"), None);
    assert_eq!(CodeTheme::default(), CodeTheme::Default);
}

#[test]
fn the_default_theme_has_no_scheme_and_every_other_has_one_per_look() {
    for look in [Look::Light, Look::Dark] {
        assert_eq!(CodeTheme::Default.scheme(look), None);
        for theme in CodeTheme::ALL
            .into_iter()
            .filter(|theme| *theme != CodeTheme::Default)
        {
            assert!(theme.scheme(look).is_some(), "{theme:?} {look:?}");
        }
    }
}

#[test]
fn a_theme_codes_light_and_dark_differently() {
    for theme in CodeTheme::ALL
        .into_iter()
        .filter(|theme| *theme != CodeTheme::Default)
    {
        let light = theme.scheme(Look::Light).unwrap();
        let dark = theme.scheme(Look::Dark).unwrap();
        assert_ne!(light, dark, "{theme:?}");
    }
}

#[test]
fn the_config_names_the_theme_and_a_typo_is_the_default() {
    assert_eq!(
        Config::from_text("code_theme = \"gruvbox\"")
            .unwrap()
            .code_theme(),
        CodeTheme::Gruvbox
    );
    assert_eq!(
        Config::from_text("code_theme = \"neon\"")
            .unwrap()
            .code_theme(),
        CodeTheme::Default
    );
    assert_eq!(
        Config::from_text("").unwrap().code_theme(),
        CodeTheme::Default
    );
}

#[test]
fn settings_save_a_picked_theme_and_drop_the_key_for_the_default() {
    let (home, mut settings) = loaded_from("# mine\nmore_lines = 30\n");
    assert_eq!(settings.code_theme(), CodeTheme::Default);

    settings.set_code_theme(CodeTheme::TokyoNight);
    assert!(settings.has_unsaved_changes());
    settings.save().unwrap();
    assert_eq!(
        config_text(home.path()),
        "# mine\nmore_lines = 30\ncode_theme = \"tokyo_night\"\n"
    );

    settings.set_code_theme(CodeTheme::Default);
    settings.save().unwrap();
    assert_eq!(config_text(home.path()), "# mine\nmore_lines = 30\n");
}

#[test]
fn settings_read_the_saved_theme() {
    let (_home, settings) = loaded_from("code_theme = \"one\"\n");
    assert_eq!(settings.code_theme(), CodeTheme::One);
}

#[test]
fn each_theme_keeps_the_colours_its_project_publishes() {
    let published = [
        (CodeTheme::GitHub, Look::Light, 0x6639ba, 0x59636e),
        (CodeTheme::GitHub, Look::Dark, 0xd2a8ff, 0x9198a1),
        (CodeTheme::One, Look::Light, 0x4078f2, 0xa0a1a7),
        (CodeTheme::One, Look::Dark, 0x61afef, 0x5c6370),
        (CodeTheme::Solarized, Look::Light, 0x268bd2, 0x93a1a1),
        (CodeTheme::Solarized, Look::Dark, 0x268bd2, 0x586e75),
        (CodeTheme::Gruvbox, Look::Light, 0x79740e, 0x928374),
        (CodeTheme::Gruvbox, Look::Dark, 0xb8bb26, 0x928374),
        (CodeTheme::Catppuccin, Look::Light, 0x1e66f5, 0x7c7f93),
        (CodeTheme::Catppuccin, Look::Dark, 0x89b4fa, 0x9399b2),
        (CodeTheme::TokyoNight, Look::Light, 0x2e7de9, 0x848cb5),
        (CodeTheme::TokyoNight, Look::Dark, 0x7aa2f7, 0x565f89),
    ];
    for (theme, look, function, comment) in published {
        let scheme = theme.scheme(look).unwrap();
        assert_eq!(
            scheme.function.hex(),
            function,
            "{theme:?} {look:?} function"
        );
        assert_eq!(scheme.comment.hex(), comment, "{theme:?} {look:?} comment");
    }
}
