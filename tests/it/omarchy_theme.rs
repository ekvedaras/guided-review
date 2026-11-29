//! The colours of the Omarchy theme, read from a temp home on any host.

use std::fs;
use std::path::PathBuf;

use guided_review::platform::{OmarchyPalette, OmarchyTheme, Os, ThemeColor};
use tempfile::TempDir;

const NAMED: &str = r##"
mode = "dark"
accent = "#aa5500"
background = "#101112"
foreground = "#EEEFf0"
red = "#e01020"
orange = "#e08020"
yellow = "#e0e020"
green = "#20e030"
cyan = "#20e0e0"
blue = "#2030e0"
magenta = "#e020e0"
"##;

fn named() -> OmarchyPalette {
    OmarchyPalette {
        background: ThemeColor::new(0x101112),
        foreground: ThemeColor::new(0xeeeff0),
        accent: ThemeColor::new(0xaa5500),
        red: ThemeColor::new(0xe01020),
        orange: ThemeColor::new(0xe08020),
        yellow: ThemeColor::new(0xe0e020),
        green: ThemeColor::new(0x20e030),
        cyan: ThemeColor::new(0x20e0e0),
        blue: ThemeColor::new(0x2030e0),
        magenta: ThemeColor::new(0xe020e0),
    }
}

#[test]
fn a_theme_that_names_its_colours_is_read() {
    assert_eq!(OmarchyPalette::parse(NAMED).unwrap(), named());
}

/// Omarchy makes such a file for a theme that only has an `alacritty.toml`.
#[test]
fn a_theme_that_numbers_its_terminal_colours_is_read() {
    let numbered = r##"
accent = "#aa5500"
background = "#101112"
foreground = "#eeeff0"
color0 = "#101112"
color1 = "#e01020"
color2 = "#20e030"
color3 = "#e0e020"
color4 = "#2030e0"
color5 = "#e020e0"
color6 = "#20e0e0"
color7 = "#eeeff0"
"##;

    assert_eq!(
        OmarchyPalette::parse(numbered).unwrap(),
        OmarchyPalette {
            orange: ThemeColor::new(0xe0e020),
            ..named()
        }
    );
}

#[test]
fn a_theme_without_an_accent_takes_its_blue() {
    let without = NAMED.replace("accent = \"#aa5500\"", "");

    assert_eq!(
        OmarchyPalette::parse(&without).unwrap().accent,
        ThemeColor::new(0x2030e0)
    );
}

#[test]
fn a_missing_or_broken_colour_is_named() {
    let missing = NAMED.replace("green = \"#20e030\"", "");
    let broken = NAMED.replace("#20e030", "rgb(1,2,3)");

    for (colors, why) in [(missing, "no green"), (broken, "green is rgb(1,2,3)")] {
        let error = OmarchyPalette::parse(&colors).map_or_else(
            |error| format!("{error:#}"),
            |palette| format!("{palette:?}"),
        );
        assert!(error.contains(why), "{error}");
    }
}

fn home_with_current() -> (TempDir, PathBuf) {
    let home = tempfile::tempdir().unwrap();
    let current = home.path().join(".local/state/omarchy/current");
    fs::create_dir_all(&current).unwrap();
    (home, current)
}

#[test]
fn a_home_without_omarchy_has_no_theme() {
    let home = tempfile::tempdir().unwrap();

    assert_eq!(OmarchyTheme::in_home(home.path()), None);
}

#[test]
fn the_palette_is_the_one_in_the_home() {
    let (home, current) = home_with_current();
    fs::create_dir(current.join("theme")).unwrap();
    fs::write(current.join("theme/colors.toml"), NAMED).unwrap();

    let palette = OmarchyTheme::in_home(home.path())
        .unwrap()
        .palette()
        .unwrap();

    assert_eq!(palette, Some(named()));
}

#[test]
fn a_theme_being_switched_has_no_palette_for_the_moment() {
    let (home, _) = home_with_current();

    let theme = OmarchyTheme::in_home(home.path());

    assert_eq!(theme.map(|theme| theme.palette().unwrap()), Some(None));
}

#[test]
fn only_linux_asks_omarchy() {
    let (home, _) = home_with_current();

    assert!(Os::Linux.omarchy_theme(home.path()).is_some());
    assert!(Os::MacOs.omarchy_theme(home.path()).is_none());
}
