use crate::support::folders_in;
use guided_review::app::components::palette::{Appearance, Theme};
use guided_review::app_icon::Look;
use guided_review::code_theme::CodeTheme;
use guided_review::config::Config;
use guided_review::viewer::{Capture, SampleKind, Settings, code_sample};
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

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a channel is rounded within 0..=255 before the cast"
)]
fn hex(color: gpui::Rgba) -> u32 {
    let [r, g, b] = [color.r, color.g, color.b].map(|channel| (channel * 255.).round() as u8);
    u32::from_be_bytes([0, r, g, b])
}

fn own(look: Look) -> Theme {
    Theme::Own(match look {
        Look::Light => Appearance::Light,
        Look::Dark => Appearance::Dark,
    })
}

#[test]
fn the_sample_shows_a_keyword_a_function_a_string_a_comment_and_one_added_and_one_removed_line() {
    let sample = code_sample();
    let captures: Vec<Capture> = sample
        .iter()
        .flat_map(|line| line.pieces.iter().map(|(_, capture)| *capture))
        .collect();
    for wanted in [
        Capture::Keyword,
        Capture::Function,
        Capture::String,
        Capture::Comment,
    ] {
        assert!(captures.contains(&wanted), "{wanted:?}");
    }
    let count = |kind| sample.iter().filter(|line| line.kind == kind).count();
    assert_eq!(count(SampleKind::Added), 1);
    assert_eq!(count(SampleKind::Removed), 1);
    assert!((4..=8).contains(&sample.len()), "a few lines");
}

#[test]
fn each_theme_draws_the_code_boxes_on_its_own_editor_background_and_the_default_on_the_page() {
    let published = [
        (CodeTheme::GitHub, Look::Light, 0xffffff),
        (CodeTheme::GitHub, Look::Dark, 0x0d1117),
        (CodeTheme::One, Look::Light, 0xfafafa),
        (CodeTheme::One, Look::Dark, 0x282c34),
        (CodeTheme::Solarized, Look::Light, 0xfdf6e3),
        (CodeTheme::Solarized, Look::Dark, 0x002b36),
        (CodeTheme::Gruvbox, Look::Light, 0xfbf1c7),
        (CodeTheme::Gruvbox, Look::Dark, 0x282828),
        (CodeTheme::Catppuccin, Look::Light, 0xeff1f5),
        (CodeTheme::Catppuccin, Look::Dark, 0x1e1e2e),
        (CodeTheme::TokyoNight, Look::Light, 0xe1e2e7),
        (CodeTheme::TokyoNight, Look::Dark, 0x1a1b26),
    ];
    for (theme, look, ground) in published {
        let colors = own(look).colors_coded(theme);
        assert_eq!(hex(colors.code_ground), ground, "{theme:?} {look:?}");
    }
    for look in [Look::Light, Look::Dark] {
        let colors = own(look).colors_coded(CodeTheme::Default);
        assert_eq!(colors.code_ground, colors.background);
    }
}

#[test]
fn a_theme_leaves_the_window_chrome_to_the_app() {
    for look in [Look::Light, Look::Dark] {
        let plain = own(look).colors();
        let coded = own(look).colors_coded(CodeTheme::Solarized);
        assert_eq!(plain.background, coded.background);
        assert_eq!(plain.surface, coded.surface);
    }
}

#[test]
fn added_and_removed_lines_are_the_theme_s_green_and_red_mixed_on_its_ground() {
    for theme in CodeTheme::ALL
        .into_iter()
        .filter(|theme| *theme != CodeTheme::Default)
    {
        for look in [Look::Light, Look::Dark] {
            let scheme = theme.scheme(look).unwrap();
            let colors = own(look).colors_coded(theme);
            for (line, hue) in [
                (colors.added_line, scheme.added),
                (colors.removed_line, scheme.removed),
            ] {
                for (shown, ground, tint) in [
                    (line.r, colors.code_ground.r, hue.rgba().r),
                    (line.g, colors.code_ground.g, hue.rgba().g),
                    (line.b, colors.code_ground.b, hue.rgba().b),
                ] {
                    let (low, high) = (ground.min(tint), ground.max(tint));
                    assert!(
                        (low - 0.002..=high + 0.002).contains(&shown),
                        "{theme:?} {look:?}"
                    );
                }
                assert_ne!(line, colors.code_ground, "{theme:?} {look:?}");
            }
        }
    }
}

#[test]
fn a_colour_that_reads_on_the_theme_s_ground_stays_as_published_and_one_that_does_not_is_moved() {
    let github_dark = own(Look::Dark).colors_coded(CodeTheme::GitHub);
    assert_eq!(hex(github_dark.code(Capture::Keyword)), 0xff7b72);
    let solarized_light = own(Look::Light).colors_coded(CodeTheme::Solarized);
    assert_ne!(hex(solarized_light.code(Capture::Comment)), 0x93a1a1);
}

#[test]
fn every_theme_keeps_the_floor_on_its_own_ground() {
    for theme in CodeTheme::ALL {
        for look in [Look::Light, Look::Dark] {
            let colors = own(look).colors_coded(theme);
            for capture in Capture::ALL {
                let ratio = contrast(colors.code(capture), colors.code_ground);
                assert!(
                    ratio >= 4.5 - 0.01,
                    "{theme:?} {look:?} {capture:?} {ratio}"
                );
            }
        }
    }
}

fn contrast(one: gpui::Rgba, other: gpui::Rgba) -> f32 {
    let luminance = |color: gpui::Rgba| {
        let linear = |channel: f32| {
            if channel <= 0.03928 {
                channel / 12.92
            } else {
                ((channel + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
    };
    let (one, other) = (luminance(one) + 0.05, luminance(other) + 0.05);
    one.max(other) / one.min(other)
}
