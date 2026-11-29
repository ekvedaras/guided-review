use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::Context;

/// The theme Omarchy shows now. `omarchy theme set` deletes the theme's folder and moves the next one into its
/// place, so the file is missing for a moment in every switch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OmarchyTheme {
    colors_file: PathBuf,
}

impl OmarchyTheme {
    /// None on a desktop that is not Omarchy. Omarchy keeps its state here whatever `XDG_STATE_HOME` says.
    pub fn in_home(home: &Path) -> Option<Self> {
        let current = home.join(".local/state/omarchy/current");
        current.is_dir().then(|| Self {
            colors_file: current.join("theme/colors.toml"),
        })
    }

    /// None in the middle of a switch, and for a theme that ships no colours.
    pub fn palette(&self) -> anyhow::Result<Option<OmarchyPalette>> {
        let colors = match fs::read_to_string(&self.colors_file) {
            Ok(colors) => colors,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(error).with_context(|| self.could_not_read());
            }
        };
        OmarchyPalette::parse(&colors)
            .map(Some)
            .with_context(|| self.could_not_read())
    }

    fn could_not_read(&self) -> String {
        format!("could not read {}", self.colors_file.display())
    }
}

/// The colours of one Omarchy theme, as its `colors.toml` names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OmarchyPalette {
    pub background: ThemeColor,
    pub foreground: ThemeColor,
    pub accent: ThemeColor,
    pub red: ThemeColor,
    pub orange: ThemeColor,
    pub yellow: ThemeColor,
    pub green: ThemeColor,
    pub cyan: ThemeColor,
    pub blue: ThemeColor,
    pub magenta: ThemeColor,
}

impl OmarchyPalette {
    /// A theme written before Omarchy named its colours numbers them as a terminal does.
    pub fn parse(colors: &str) -> anyhow::Result<Self> {
        let colors: toml::Table = colors.parse().context("not TOML")?;
        let optional = |name: &str| {
            colors
                .get(name)
                .map(|value| ThemeColor::parse(name, value))
                .transpose()
        };
        let required = |name: &str, numbered: &str| match optional(name)? {
            Some(color) => Ok(color),
            None => optional(numbered)?.with_context(|| format!("no {name} and no {numbered}")),
        };
        let yellow = required("yellow", "color3")?;
        let blue = required("blue", "color4")?;
        Ok(Self {
            background: required("background", "color0")?,
            foreground: required("foreground", "color7")?,
            accent: optional("accent")?.unwrap_or(blue),
            red: required("red", "color1")?,
            orange: optional("orange")?.unwrap_or(yellow),
            yellow,
            green: required("green", "color2")?,
            cyan: required("cyan", "color6")?,
            blue,
            magenta: required("magenta", "color5")?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ThemeColor(u32);

impl ThemeColor {
    pub const fn new(rgb: u32) -> Self {
        Self(rgb)
    }

    fn parse(name: &str, value: &toml::Value) -> anyhow::Result<Self> {
        value
            .as_str()
            .and_then(|text| text.strip_prefix('#'))
            .filter(|digits| digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|digits| u32::from_str_radix(digits, 16).ok())
            .map(Self)
            .with_context(|| match value.as_str() {
                Some(text) => format!("{name} is {text}, not a #rrggbb colour"),
                None => format!("{name} is {value}, not a #rrggbb colour"),
            })
    }

    pub fn rgba(self) -> gpui::Rgba {
        gpui::rgb(self.0)
    }
}
