use crate::app_icon::Look;
use crate::oklch::{Oklch, lch};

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

/// One theme in one look: the editor background, a colour for each kind of code, and the hues the
/// added and removed lines tint that background with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CodeScheme {
    /// The theme's own editor background, which the code boxes are drawn on.
    pub ground: Oklch,
    pub keyword: Oklch,
    pub string: Oklch,
    pub comment: Oklch,
    pub function: Oklch,
    pub type_name: Oklch,
    pub number: Oklch,
    pub constant: Oklch,
    pub tag: Oklch,
    pub attribute: Oklch,
    pub property: Oklch,
    pub variable: Oklch,
    pub parameter: Oklch,
    pub punctuation: Oklch,
    pub added: Oklch,
    pub removed: Oklch,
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

/// The colours of each theme as its authors published them (checked 2026-12-01 against the theme
/// projects' own files, `docs/wiki/oklch-palettes.md`), written in OKLCH to the digits that give the
/// published hex again. Where one does not read on the theme's own ground, `Colors::with_code_theme` moves it.
const fn scheme(ground: Oklch, colors: [Oklch; 13], added: Oklch, removed: Oklch) -> CodeScheme {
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
        ground,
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

// Order: ground, then keyword, string, comment, function, type, number, constant, tag, attribute, property, variable, parameter, punctuation.
const GITHUB_LIGHT: CodeScheme = scheme(
    lch(1.0000, 0.0000, 89.88),
    [
        lch(0.5517, 0.2051, 24.53),
        lch(0.321, 0.1084, 259.11),
        lch(0.4951, 0.0215, 250.78),
        lch(0.4743, 0.1908, 293.84),
        lch(0.4657, 0.1371, 43.35),
        lch(0.4509, 0.1641, 258.18),
        lch(0.4509, 0.1641, 258.18),
        lch(0.4509, 0.1641, 258.18),
        lch(0.4509, 0.1641, 258.18),
        lch(0.4509, 0.1641, 258.18),
        lch(0.2542, 0.0111, 254.04),
        lch(0.4657, 0.1371, 43.35),
        lch(0.2542, 0.0111, 254.04),
    ],
    lch(0.6343, 0.162, 148.39),
    lch(0.5517, 0.2051, 24.53),
);
const GITHUB_DARK: CodeScheme = scheme(
    lch(0.1763, 0.0140, 258.36),
    [
        lch(0.7345, 0.1626, 25.78),
        lch(0.856, 0.0768, 244.09),
        lch(0.6769, 0.0155, 254.64),
        lch(0.8005, 0.1275, 305.86),
        lch(0.7991, 0.1412, 60.1),
        lch(0.7857, 0.1153, 246.66),
        lch(0.7857, 0.1153, 246.66),
        lch(0.8416, 0.1641, 145.75),
        lch(0.7857, 0.1153, 246.66),
        lch(0.7857, 0.1153, 246.66),
        lch(0.9425, 0.0111, 243.66),
        lch(0.7991, 0.1412, 60.1),
        lch(0.9425, 0.0111, 243.66),
    ],
    lch(0.6222, 0.1661, 146.22),
    lch(0.6651, 0.2046, 26.96),
);
const ONE_LIGHT: CodeScheme = scheme(
    lch(0.9851, 0.0000, 89.88),
    [
        lch(0.523_617, 0.211, 328.78),
        lch(0.6381, 0.1419, 143.46),
        lch(0.71, 0.0087, 278.58),
        lch(0.6017, 0.193, 263.25),
        lch(0.6584, 0.138, 76.2),
        lch(0.5537, 0.1156, 76.94),
        lch(0.5537, 0.1156, 76.94),
        lch(0.6391, 0.1792, 28.34),
        lch(0.5537, 0.1156, 76.94),
        lch(0.6391, 0.1792, 28.34),
        lch(0.3496, 0.0141, 274.5),
        lch(0.5537, 0.1156, 76.94),
        lch(0.3496, 0.0141, 274.5),
    ],
    lch(0.6381, 0.1419, 143.46),
    lch(0.6391, 0.1792, 28.34),
);
const ONE_DARK: CodeScheme = scheme(
    lch(0.2925, 0.0157, 264.30),
    [
        lch(0.6936, 0.1635, 318.21),
        lch(0.7683, 0.1103, 133.),
        lch(0.4983, 0.0225, 262.91),
        lch(0.7304, 0.1213, 245.3),
        lch(0.8249, 0.097, 82.26),
        lch(0.7273, 0.0949, 63.82),
        lch(0.7273, 0.0949, 63.82),
        lch(0.6709, 0.1448, 17.),
        lch(0.7273, 0.0949, 63.82),
        lch(0.6709, 0.1448, 17.),
        lch(0.7621, 0.0202, 262.99),
        lch(0.7273, 0.0949, 63.82),
        lch(0.7621, 0.0202, 262.99),
    ],
    lch(0.7683, 0.1103, 133.),
    lch(0.6709, 0.1448, 17.),
);
const SOLARIZED_LIGHT: CodeScheme = scheme(
    lch(0.9735, 0.0261, 90.10),
    [
        lch(0.6444, 0.1508, 118.6),
        lch(0.6437, 0.1019, 187.38),
        lch(0.6979, 0.0159, 196.79),
        lch(0.6149, 0.1394, 244.93),
        lch(0.6545, 0.134, 85.72),
        lch(0.5924, 0.2025, 355.89),
        lch(0.5808, 0.1732, 39.5),
        lch(0.6149, 0.1394, 244.93),
        lch(0.6545, 0.134, 85.72),
        lch(0.6149, 0.1394, 244.93),
        lch(0.5682, 0.0285, 221.9),
        lch(0.5682, 0.0285, 221.9),
        lch(0.5682, 0.0285, 221.9),
    ],
    lch(0.6444, 0.1508, 118.6),
    lch(0.5863, 0.2064, 27.12),
);
const SOLARIZED_DARK: CodeScheme = scheme(
    lch(0.2673, 0.0486, 219.82),
    [
        lch(0.6444, 0.1508, 118.6),
        lch(0.6437, 0.1019, 187.38),
        lch(0.523, 0.0283, 219.14),
        lch(0.6149, 0.1394, 244.93),
        lch(0.6545, 0.134, 85.72),
        lch(0.5924, 0.2025, 355.89),
        lch(0.5808, 0.1732, 39.5),
        lch(0.6149, 0.1394, 244.93),
        lch(0.6545, 0.134, 85.72),
        lch(0.6149, 0.1394, 244.93),
        lch(0.6537, 0.0197, 205.26),
        lch(0.6537, 0.0197, 205.26),
        lch(0.6537, 0.0197, 205.26),
    ],
    lch(0.6444, 0.1508, 118.6),
    lch(0.5863, 0.2064, 27.12),
);
const GRUVBOX_LIGHT: CodeScheme = scheme(
    lch(0.9555, 0.0555, 96.15),
    [
        lch(0.4374, 0.1789, 28.26),
        lch(0.5463, 0.1124, 106.46),
        lch(0.6192, 0.0286, 67.26),
        lch(0.5463, 0.1124, 106.46),
        lch(0.6176, 0.1277, 70.67),
        lch(0.4893, 0.1242, 344.28),
        lch(0.4893, 0.1242, 344.28),
        lch(0.5336, 0.0822, 155.4),
        lch(0.6176, 0.1277, 70.67),
        lch(0.4706, 0.0816, 215.81),
        lch(0.3441, 0.0066, 48.52),
        lch(0.4706, 0.0816, 215.81),
        lch(0.5505, 0.0234, 62.57),
    ],
    lch(0.5463, 0.1124, 106.46),
    lch(0.5458, 0.203, 28.66),
);
const GRUVBOX_DARK: CodeScheme = scheme(
    lch(0.2768, 0.0000, 89.88),
    [
        lch(0.6597, 0.2175, 30.39),
        lch(0.7652, 0.1581, 110.83),
        lch(0.6192, 0.0286, 67.26),
        lch(0.7652, 0.1581, 110.83),
        lch(0.8325, 0.1595, 82.99),
        lch(0.7054, 0.0976, 2.19),
        lch(0.7054, 0.0976, 2.19),
        lch(0.7555, 0.1078, 137.68),
        lch(0.8325, 0.1595, 82.99),
        lch(0.6927, 0.042, 169.77),
        lch(0.8941, 0.0566, 89.24),
        lch(0.6927, 0.042, 169.77),
        lch(0.6903, 0.0346, 76.31),
    ],
    lch(0.6564, 0.1354, 109.12),
    lch(0.5458, 0.203, 28.66),
);
const CATPPUCCIN_LATTE: CodeScheme = scheme(
    lch(0.9578, 0.0058, 264.53),
    [
        lch(0.5547, 0.2503, 297.02),
        lch(0.625, 0.1772, 140.44),
        lch(0.6009, 0.0305, 278.69),
        lch(0.5586, 0.2255, 262.09),
        lch(0.714, 0.1494, 67.78),
        lch(0.692, 0.2041, 42.43),
        lch(0.692, 0.2041, 42.43),
        lch(0.5586, 0.2255, 262.09),
        lch(0.714, 0.1494, 67.78),
        lch(0.6477, 0.1068, 212.89),
        lch(0.4355, 0.043, 279.33),
        lch(0.6252, 0.1967, 20.27),
        lch(0.6009, 0.0305, 278.69),
    ],
    lch(0.625, 0.1772, 140.44),
    lch(0.5505, 0.2155, 19.81),
);
const CATPPUCCIN_MOCHA: CodeScheme = scheme(
    lch(0.2429, 0.0304, 283.91),
    [
        lch(0.7871, 0.1187, 304.77),
        lch(0.8577, 0.1092, 142.72),
        lch(0.6865, 0.0374, 274.73),
        lch(0.7664, 0.1113, 259.88),
        lch(0.9193, 0.0704, 86.53),
        lch(0.8237, 0.1015, 52.63),
        lch(0.8237, 0.1015, 52.63),
        lch(0.7664, 0.1113, 259.88),
        lch(0.9193, 0.0704, 86.53),
        lch(0.7906, 0.0965, 228.65),
        lch(0.8787, 0.0426, 272.28),
        lch(0.7821, 0.0903, 8.85),
        lch(0.6865, 0.0374, 274.73),
    ],
    lch(0.8577, 0.1092, 142.72),
    lch(0.7556, 0.1297, 2.76),
);
const TOKYO_NIGHT_DAY: CodeScheme = scheme(
    lch(0.9135, 0.0068, 277.16),
    [
        lch(0.5152, 0.1779, 299.17),
        lch(0.5249, 0.0929, 130.28),
        lch(0.6486, 0.062, 275.95),
        lch(0.5999, 0.1804, 257.53),
        lch(0.5531, 0.0911, 212.85),
        lch(0.565, 0.1381, 56.14),
        lch(0.565, 0.1381, 56.14),
        lch(0.6337, 0.2326, 11.57),
        lch(0.5045, 0.0609, 183.48),
        lch(0.5045, 0.0609, 183.48),
        lch(0.5121, 0.1563, 264.1),
        lch(0.5527, 0.0749, 75.19),
        lch(0.5653, 0.0983, 271.32),
    ],
    lch(0.5249, 0.0929, 130.28),
    lch(0.6337, 0.2326, 11.57),
);
const TOKYO_NIGHT: CodeScheme = scheme(
    lch(0.2263, 0.0214, 280.49),
    [
        lch(0.6555, 0.1367, 299.14),
        lch(0.7953, 0.1395, 130.14),
        lch(0.4955, 0.0682, 274.37),
        lch(0.719, 0.1322, 264.2),
        lch(0.7537, 0.1243, 213.18),
        lch(0.787, 0.1373, 50.56),
        lch(0.787, 0.1373, 50.56),
        lch(0.7227, 0.1589, 10.28),
        lch(0.8217, 0.0996, 182.49),
        lch(0.8217, 0.0996, 182.49),
        lch(0.8456, 0.0611, 274.76),
        lch(0.7839, 0.1057, 75.43),
        lch(0.7666, 0.0537, 275.49),
    ],
    lch(0.7953, 0.1395, 130.14),
    lch(0.7227, 0.1589, 10.28),
);
