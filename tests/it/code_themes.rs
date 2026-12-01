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
        assert_ne!(light.keyword, dark.keyword, "{theme:?}");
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
