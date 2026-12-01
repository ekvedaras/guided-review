use crate::app_icon::Look;

/// A family of colours for code and for the added and removed lines of a diff. The reviewer picks one
/// in Settings (`code_theme` in `config.toml`); light or dark follows the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CodeTheme {
    /// The app's own colours, as before themes existed.
    #[default]
    Default,
    GitHub,
    One,
    Solarized,
    Gruvbox,
    Catppuccin,
    TokyoNight,
}

/// One theme in one look: a colour (0xRRGGBB) for each kind of code, and the hues the app tints its own
/// page ground with for added and removed lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeScheme {
    pub keyword: u32,
    pub string: u32,
    pub comment: u32,
    pub function: u32,
    pub type_name: u32,
    pub number: u32,
    pub constant: u32,
    pub tag: u32,
    pub attribute: u32,
    pub property: u32,
    pub variable: u32,
    pub parameter: u32,
    pub punctuation: u32,
    pub added: u32,
    pub removed: u32,
}

impl CodeTheme {
    pub const ALL: [Self; 7] = [
        Self::Default,
        Self::GitHub,
        Self::One,
        Self::Solarized,
        Self::Gruvbox,
        Self::Catppuccin,
        Self::TokyoNight,
    ];

    /// Its value of `code_theme` in `config.toml`.
    pub fn config_text(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::GitHub => "github",
            Self::One => "one",
            Self::Solarized => "solarized",
            Self::Gruvbox => "gruvbox",
            Self::Catppuccin => "catppuccin",
            Self::TokyoNight => "tokyo_night",
        }
    }

    /// None for a value that names no theme, which the app reads as the default.
    pub fn of_config_text(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|theme| theme.config_text() == text)
    }

    /// As Settings names it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::GitHub => "GitHub",
            Self::One => "One",
            Self::Solarized => "Solarized",
            Self::Gruvbox => "Gruvbox",
            Self::Catppuccin => "Catppuccin",
            Self::TokyoNight => "Tokyo Night",
        }
    }

    /// None for the default, whose colours are the app's own.
    pub fn scheme(self, look: Look) -> Option<CodeScheme> {
        let (light, dark) = match self {
            Self::Default => return None,
            Self::GitHub => (GITHUB_LIGHT, GITHUB_DARK),
            Self::One => (ONE_LIGHT, ONE_DARK),
            Self::Solarized => (SOLARIZED_LIGHT, SOLARIZED_DARK),
            Self::Gruvbox => (GRUVBOX_LIGHT, GRUVBOX_DARK),
            Self::Catppuccin => (CATPPUCCIN_LATTE, CATPPUCCIN_MOCHA),
            Self::TokyoNight => (TOKYO_NIGHT_DAY, TOKYO_NIGHT),
        };
        Some(match look {
            Look::Light => light,
            Look::Dark => dark,
        })
    }
}

/// The colours of each theme as its authors published them, where they read on the app's grounds, and a
/// step toward the same hue where they do not (the contrast test in `tests/it/contrast.rs` says which).
const fn scheme(colors: [u32; 13], added: u32, removed: u32) -> CodeScheme {
    let [
        keyword,
        string,
        comment,
        function,
        type_name,
        number,
        constant,
        tag,
        attribute,
        property,
        variable,
        parameter,
        punctuation,
    ] = colors;
    CodeScheme {
        keyword,
        string,
        comment,
        function,
        type_name,
        number,
        constant,
        tag,
        attribute,
        property,
        variable,
        parameter,
        punctuation,
        added,
        removed,
    }
}

// Order: keyword, string, comment, function, type, number, constant, tag, attribute, property, variable, parameter, punctuation.
const GITHUB_LIGHT: CodeScheme = scheme(
    [
        0xcf222e, 0x0a3069, 0x6e7781, 0x8250df, 0x953800, 0x0550ae, 0x0550ae, 0x116329, 0x0550ae,
        0x0550ae, 0x24292f, 0x953800, 0x57606a,
    ],
    0x2da44e,
    0xcf222e,
);
const GITHUB_DARK: CodeScheme = scheme(
    [
        0xff7b72, 0xa5d6ff, 0x8b949e, 0xd2a8ff, 0xffa657, 0x79c0ff, 0x79c0ff, 0x7ee787, 0x79c0ff,
        0x79c0ff, 0xe6edf3, 0xffa657, 0xc9d1d9,
    ],
    0x2ea043,
    0xf85149,
);
const ONE_LIGHT: CodeScheme = scheme(
    [
        0xa626a4, 0x40803f, 0x696c77, 0x2f62d9, 0x986801, 0x986801, 0x986801, 0xc9372c, 0x986801,
        0xc9372c, 0x383a42, 0x986801, 0x383a42,
    ],
    0x40a02b,
    0xe45649,
);
const ONE_DARK: CodeScheme = scheme(
    [
        0xc678dd, 0x98c379, 0x7f848e, 0x61afef, 0xe5c07b, 0xd19a66, 0xd19a66, 0xe06c75, 0xd19a66,
        0xe06c75, 0xabb2bf, 0xd19a66, 0xabb2bf,
    ],
    0x98c379,
    0xe06c75,
);
const SOLARIZED_LIGHT: CodeScheme = scheme(
    [
        0x6f7f00, 0x1c7f78, 0x657b83, 0x1f6fa8, 0x8f6c00, 0xb72a6e, 0xb03d10, 0x1f6fa8, 0x586e75,
        0x1f6fa8, 0x586e75, 0x586e75, 0x586e75,
    ],
    0x859900,
    0xdc322f,
);
const SOLARIZED_DARK: CodeScheme = scheme(
    [
        0x859900, 0x2aa198, 0x7d9199, 0x268bd2, 0xb58900, 0xe0529a, 0xe0663a, 0x268bd2, 0x93a1a1,
        0x268bd2, 0x93a1a1, 0x93a1a1, 0x93a1a1,
    ],
    0x859900,
    0xdc322f,
);
const GRUVBOX_LIGHT: CodeScheme = scheme(
    [
        0x9d0006, 0x79740e, 0x7c6f64, 0x427b58, 0x8f5b0c, 0x8f3f71, 0x8f3f71, 0x3a6e4f, 0x8f5b0c,
        0x076678, 0x3c3836, 0x076678, 0x665c54,
    ],
    0x79740e,
    0xcc241d,
);
const GRUVBOX_DARK: CodeScheme = scheme(
    [
        0xfb4934, 0xb8bb26, 0x928374, 0xb8bb26, 0xfabd2f, 0xd3869b, 0xd3869b, 0x8ec07c, 0xfabd2f,
        0x83a598, 0xebdbb2, 0x83a598, 0xa89984,
    ],
    0x98971a,
    0xcc241d,
);
const CATPPUCCIN_LATTE: CodeScheme = scheme(
    [
        0x8839ef, 0x2e7d1e, 0x7c7f93, 0x1e66f5, 0xa8650a, 0xc64600, 0xc64600, 0x1e66f5, 0xa8650a,
        0x1a7fa6, 0x4c4f69, 0xc8303c, 0x6c6f85,
    ],
    0x40a02b,
    0xd20f39,
);
const CATPPUCCIN_MOCHA: CodeScheme = scheme(
    [
        0xcba6f7, 0xa6e3a1, 0x9399b2, 0x89b4fa, 0xf9e2af, 0xfab387, 0xfab387, 0x89b4fa, 0xf9e2af,
        0x74c7ec, 0xcdd6f4, 0xeba0ac, 0x9399b2,
    ],
    0xa6e3a1,
    0xf38ba8,
);
const TOKYO_NIGHT_DAY: CodeScheme = scheme(
    [
        0x7847bd, 0x587539, 0x6a7099, 0x2e7de9, 0x007197, 0xb15c00, 0xb15c00, 0x8c4351, 0x8f5e15,
        0x387068, 0x3760bf, 0x8f5e15, 0x5c6a99,
    ],
    0x587539,
    0xf52a65,
);
const TOKYO_NIGHT: CodeScheme = scheme(
    [
        0xbb9af7, 0x9ece6a, 0x7a84ad, 0x7aa2f7, 0x2ac3de, 0xff9e64, 0xff9e64, 0xf7768e, 0xe0af68,
        0x73daca, 0xc0caf5, 0xe0af68, 0x9aa5ce,
    ],
    0x9ece6a,
    0xf7768e,
);
