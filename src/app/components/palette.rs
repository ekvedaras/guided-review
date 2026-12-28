mod controls;
mod mac;
mod mixing;
mod omarchy;
mod sizes;

pub use controls::{ControlStyle, Fills, ListKind, OnOffLook, SelectedRow};
pub use mac::MacAccent;

pub use sizes::{ButtonSize, Sizes, TextSize, WithTextSize};

use std::path::PathBuf;
use std::sync::LazyLock;

use usvg::fontdb::{Database, Family, Source};

use crate::app_icon::{AppIcon, Look};
use crate::platform::{FontRole, NativeLook, OmarchyPalette, Os, WindowRounding};
use crate::update::running_build;

use gpui::{
    App, Background, BoxShadow, FontStyle, FontWeight, Global, HighlightStyle, Pixels, Rgba,
    StrikethroughStyle, Window, WindowAppearance, linear_color_stop, linear_gradient, px,
};

use crate::code_theme::CodeTheme;
use crate::oklch::{Oklch, lch, rgb};
use crate::viewer::{Capture, ReadProgress};

/// The families a theme sets its text and its code in. gpui has no usable default font outside Zed,
/// so every text names its family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fonts {
    pub text: &'static str,
    pub code: &'static str,
    /// The text family as the font database names it, for what is drawn as SVG, like a diagram:
    /// gpui knows names the database does not, like `.SystemUIFont`.
    pub drawn_text: &'static str,
}

/// The fonts this OS's adapter picks, which the app's own theme sets its text in.
pub static OS_FONTS: LazyLock<Fonts> = LazyLock::new(|| {
    let text = Os::RUNNING.font(FontRole::Text, is_installed, || {
        INSTALLED_FONTS.family_name(&Family::SansSerif)
    });
    Fonts {
        text,
        code: Os::RUNNING.font(FontRole::Code, is_installed, || {
            INSTALLED_FONTS.family_name(&Family::Monospace)
        }),
        drawn_text: text,
    }
});

static MAC_FONTS: LazyLock<Fonts> = LazyLock::new(|| Fonts::mac(is_installed));

/// The fonts on this machine, read once: reading them is slow.
pub static INSTALLED_FONTS: LazyLock<Database> = LazyLock::new(|| {
    let mut fonts = Database::new();
    fonts.load_system_fonts();
    fonts
});

fn is_installed(family: &str) -> bool {
    !font_files(family).is_empty()
}

/// The files that hold a family's faces on this machine.
pub fn font_files(family: &str) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = INSTALLED_FONTS
        .faces()
        .filter(|face| face.families.iter().any(|(name, _)| name == family))
        .filter_map(|face| match &face.source {
            Source::File(path) | Source::SharedFile(path, _) => Some(path.clone()),
            Source::Binary(_) => None,
        })
        .collect();
    files.sort();
    files.dedup();
    files
}

/// How the page meets the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageEdge {
    /// On top of the sidebar, with rounded corners and a shadow.
    Lifted,
    /// Square, beside the sidebar, parted from it by a thin line.
    Flush,
}

/// The corner radii, so corners agree.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Radii {
    /// A sheet, a popover and a floating panel: rounder than the cards that lie inside it.
    pub panel: f32,
    /// Every card on the page, sheet and callout.
    pub card: f32,
    /// Every button, field, row and segmented track.
    pub control: f32,
    /// What sits inside a control or is too small for its radius: a segment's thumb, a chip, a key cap.
    pub inner: f32,
    /// A check box, and the ground of inline code.
    pub mark: f32,
    /// A label that is round at both ends.
    pub pill: f32,
}

impl Radii {
    pub const OWN: Self = Self {
        panel: 12.,
        card: 12.,
        control: 8.,
        inner: 6.,
        mark: 4.,
        pill: 999.,
    };

    /// The corners of the desktop's windows, no rounder than fits the thing.
    pub fn of_windows(rounding: WindowRounding) -> Self {
        const ROUNDEST_CARD: f32 = 16.;
        let no_rounder_than = |most| rounding.pixels().min(most);
        Self {
            panel: no_rounder_than(ROUNDEST_CARD),
            card: no_rounder_than(ROUNDEST_CARD),
            control: no_rounder_than(Self::OWN.control),
            inner: no_rounder_than(Self::OWN.inner),
            mark: no_rounder_than(Self::OWN.mark),
            pill: no_rounder_than(Self::OWN.control),
        }
    }
}

/// The page lies right of the sidebar; what stands in for the page while the tour is written keeps
/// to the same line, so the page's edge runs unbroken from the title bar down.
pub const SIDEBAR_WIDTH: f32 = 300.;

/// The corners of what paints its own ground along the edge of a rounded surface with a 1 px
/// border. gpui clips children to a rectangle, never to the parent's corners, so a band at a
/// sheet's foot or a box's head that is not rounded itself shows square past the curve.
pub const fn inside_edge(surface_radius: f32) -> f32 {
    (surface_radius - 1.).max(0.)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Appearance {
    Light,
    Dark,
}

impl Appearance {
    /// What macOS shows before the app has a window.
    fn of_system(cx: &App) -> Self {
        Self::of_window(cx.window_appearance())
    }

    pub const fn look(self) -> Look {
        match self {
            Self::Light => Look::Light,
            Self::Dark => Look::Dark,
        }
    }

    fn of(window: &Window) -> Self {
        #[cfg(feature = "snapshots")]
        if let Some(staged) = crate::app::snapshots::appearance() {
            return staged;
        }
        Self::of_window(window.appearance())
    }

    fn of_window(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::Light,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::Dark,
        }
    }
}

/// Where the app's colours come from: its own look, the look of macOS, or the theme of an Omarchy desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Theme {
    Own(Appearance),
    Mac(Appearance, MacAccent),
    Omarchy(OmarchyPalette),
}

/// The theme on screen.
impl Global for Theme {}

/// The code theme on screen.
impl Global for CodeTheme {}

impl Theme {
    /// Sets the theme before the app has a window, and gives the appearance it has.
    pub fn start(omarchy: Option<OmarchyPalette>, cx: &mut App) -> Appearance {
        #[cfg(feature = "snapshots")]
        let native = Os::RUNNING
            .native_look()
            .filter(|_| !crate::app::snapshots::stages_own_theme());
        #[cfg(not(feature = "snapshots"))]
        let native = Os::RUNNING.native_look();
        let theme = Self::first(native, omarchy, Appearance::of_system(cx), system_accent());
        theme.activate(cx);
        theme.appearance()
    }

    /// The theme the app opens in: the desktop's Omarchy theme, else the look of the OS, else its own.
    pub fn first(
        native: Option<NativeLook>,
        omarchy: Option<OmarchyPalette>,
        appearance: Appearance,
        accent: MacAccent,
    ) -> Self {
        match (omarchy, native) {
            (Some(palette), _) => Self::Omarchy(palette),
            (None, Some(NativeLook::MacOs)) => Self::Mac(appearance, accent),
            (None, None) => Self::Own(appearance),
        }
    }

    /// The window's light or dark picks the app's own look and the Mac's, and the Mac's accent is the one
    /// System Settings has now. Both say nothing about an Omarchy theme. Called when a window opens, when
    /// its appearance changes and when it becomes active, which is where a Mac comes back from changing
    /// the accent in System Settings.
    pub fn follow_window(window: &Window, cx: &mut App) {
        let shown = Self::active(cx);
        let next = shown.followed(Appearance::of(window), system_accent());
        if next == shown {
            return;
        }
        Self::show(next, cx);
        if next.accent() != shown.accent() {
            cx.refresh_windows();
        }
    }

    /// This theme moved to the window's appearance and the system's accent; an Omarchy theme stays.
    pub fn followed(self, appearance: Appearance, accent: MacAccent) -> Self {
        match self {
            Self::Own(_) => Self::Own(appearance),
            Self::Mac(..) => Self::Mac(appearance, accent),
            Self::Omarchy(_) => self,
        }
    }

    fn accent(self) -> Option<MacAccent> {
        match self {
            Self::Mac(_, accent) => Some(accent),
            Self::Own(_) | Self::Omarchy(_) => None,
        }
    }

    pub fn follow_omarchy(palette: OmarchyPalette, cx: &mut App) {
        if Self::active(cx) != Self::Omarchy(palette) {
            Self::show(Self::Omarchy(palette), cx);
            cx.refresh_windows();
        }
    }

    pub fn active(cx: &App) -> Self {
        *cx.global::<Self>()
    }

    pub fn appearance(self) -> Appearance {
        match self {
            Self::Own(appearance) | Self::Mac(appearance, _) => appearance,
            Self::Omarchy(palette) => omarchy::appearance_of(palette),
        }
    }

    /// The other theme the reader may turn to at any moment.
    pub fn counterpart(self) -> Option<Self> {
        match self {
            Self::Own(Appearance::Light) => Some(Self::Own(Appearance::Dark)),
            Self::Own(Appearance::Dark) => Some(Self::Own(Appearance::Light)),
            Self::Mac(Appearance::Light, accent) => Some(Self::Mac(Appearance::Dark, accent)),
            Self::Mac(Appearance::Dark, accent) => Some(Self::Mac(Appearance::Light, accent)),
            Self::Omarchy(_) => None,
        }
    }

    pub fn colors(self) -> Colors {
        match self {
            Self::Own(appearance) => Colors::of(appearance),
            Self::Mac(appearance, accent) => mac::colors_of(appearance, accent),
            Self::Omarchy(palette) => omarchy::colors_of(palette),
        }
    }

    /// The colours with the reviewer's code theme in place of the code and diff colours of the theme.
    pub fn colors_coded(self, code: CodeTheme) -> Colors {
        self.colors().with_code_theme(code, self.appearance())
    }

    /// Picks the code theme the colours are drawn with, in every open window at once.
    pub fn use_code_theme(code: CodeTheme, cx: &mut App) {
        if cx.try_global::<CodeTheme>() == Some(&code) {
            return;
        }
        cx.set_global(code);
        Self::active(cx).activate(cx);
        cx.refresh_windows();
    }

    /// Turns the Dock icon to match when light or dark changed.
    fn show(theme: Self, cx: &mut App) {
        let shown = Self::active(cx);
        if shown == theme {
            return;
        }
        if shown.appearance() != theme.appearance() {
            let look = theme.appearance().look();
            crate::platform::show_icon(AppIcon::of(running_build(), look));
        }
        theme.activate(cx);
    }

    /// Keeps the radii of the theme before, which may follow the desktop's window corners; the first
    /// theme brings its own. A theme never changes kind while the app runs, so the radii stay its own.
    fn activate(self, cx: &mut App) {
        let code = cx.try_global::<CodeTheme>().copied().unwrap_or_default();
        let colors = self.colors_coded(code);
        let radii = cx
            .try_global::<Colors>()
            .map_or(colors.radii, |shown| shown.radii);
        cx.set_global(self);
        cx.set_global(Colors { radii, ..colors });
    }
}

/// The accent System Settings has now. Pictures take the accent they are staged with.
fn system_accent() -> MacAccent {
    #[cfg(feature = "snapshots")]
    if let Some(staged) = crate::app::snapshots::accent() {
        return staged;
    }
    MacAccent::from_preference(Os::RUNNING.accent_preference())
}

/// The colour ladders the roles are picked from (OKLCH-derived, chroma falling near white and
/// black). Components never read these; they read the roles of `Colors`.
#[expect(
    dead_code,
    reason = "the ladders are kept whole, so a role can move a step without a new colour"
)]
mod ladder {
    use crate::oklch::{Oklch, lch};

    pub const WHITE: Oklch = lch(1., 0., 0.);
    pub const BLACK: Oklch = lch(0., 0., 0.);

    /// Neutral, tinted to the brand hue.
    pub mod ink {
        use crate::oklch::{Oklch, lch};

        pub const S0: Oklch = lch(0.9943, 0.0013, 286.38);
        pub const S1: Oklch = lch(0.9825, 0.0054, 274.97);
        pub const S2: Oklch = lch(0.9654, 0.0094, 279.69);
        pub const S3: Oklch = lch(0.9409, 0.011, 274.89);
        pub const S4: Oklch = lch(0.8989, 0.0138, 277.05);
        pub const S5: Oklch = lch(0.8306, 0.0156, 273.81);
        pub const S6: Oklch = lch(0.7207, 0.0205, 276.22);
        pub const S7: Oklch = lch(0.599, 0.023, 276.7);
        pub const S8: Oklch = lch(0.4989, 0.0241, 276.54);
        pub const S9: Oklch = lch(0.42, 0.0269, 276.83);
        pub const S10: Oklch = lch(0.3445, 0.0283, 276.51);
        pub const S11: Oklch = lch(0.2888, 0.0278, 275.73);
        pub const S12: Oklch = lch(0.2466, 0.0252, 274.34);
        pub const S13: Oklch = lch(0.2091, 0.026, 277.16);
        pub const S14: Oklch = lch(0.1803, 0.0232, 272.17);
        pub const S15: Oklch = lch(0.1481, 0.022, 274.21);
    }

    /// Brand and action.
    pub mod iris {
        use crate::oklch::{Oklch, lch};

        pub const S50: Oklch = lch(0.9759, 0.0099, 267.36);
        pub const S100: Oklch = lch(0.9446, 0.0249, 273.5);
        pub const S200: Oklch = lch(0.8953, 0.0507, 273.1);
        pub const S300: Oklch = lch(0.8195, 0.0903, 274.55);
        pub const S400: Oklch = lch(0.7357, 0.1355, 275.6);
        pub const S500: Oklch = lch(0.6501, 0.1869, 277.16);
        pub const S600: Oklch = lch(0.5651, 0.2067, 278.11);
        pub const S700: Oklch = lch(0.4806, 0.1816, 279.3);
        pub const S800: Oklch = lch(0.4002, 0.1462, 280.42);
        pub const S900: Oklch = lch(0.3094, 0.095, 281.75);
        pub const S950: Oklch = lch(0.2395, 0.0455, 282.42);
    }

    /// The trail's far end, and information.
    pub mod azure {
        use crate::oklch::{Oklch, lch};

        pub const S50: Oklch = lch(0.9749, 0.0117, 239.9);
        pub const S100: Oklch = lch(0.9453, 0.0277, 239.66);
        pub const S200: Oklch = lch(0.8947, 0.0555, 240.18);
        pub const S300: Oklch = lch(0.8196, 0.0995, 239.73);
        pub const S400: Oklch = lch(0.7359, 0.1418, 239.75);
        pub const S500: Oklch = lch(0.6512, 0.1486, 239.98);
        pub const S600: Oklch = lch(0.5652, 0.1284, 239.75);
        pub const S700: Oklch = lch(0.4796, 0.1088, 239.8);
        pub const S800: Oklch = lch(0.4007, 0.09, 239.86);
        pub const S900: Oklch = lch(0.3101, 0.0704, 240.14);
        pub const S950: Oklch = lch(0.2385, 0.0375, 241.24);
    }

    pub mod green {
        use crate::oklch::{Oklch, lch};

        pub const S50: Oklch = lch(0.976, 0.028, 151.94);
        pub const S100: Oklch = lch(0.9443, 0.0455, 152.16);
        pub const S200: Oklch = lch(0.8951, 0.073, 152.05);
        pub const S300: Oklch = lch(0.8203, 0.11, 152.03);
        pub const S400: Oklch = lch(0.7337, 0.1422, 151.93);
        pub const S500: Oklch = lch(0.6491, 0.1636, 152.09);
        pub const S600: Oklch = lch(0.5643, 0.1461, 152.16);
        pub const S700: Oklch = lch(0.4809, 0.1252, 152.07);
        pub const S800: Oklch = lch(0.4005, 0.1039, 152.2);
        pub const S900: Oklch = lch(0.3107, 0.0763, 152.08);
        pub const S950: Oklch = lch(0.2391, 0.0368, 151.24);
    }

    pub mod red {
        use crate::oklch::{Oklch, lch};

        pub const S50: Oklch = lch(0.9747, 0.0109, 24.32);
        pub const S100: Oklch = lch(0.9457, 0.0256, 26.53);
        pub const S200: Oklch = lch(0.8947, 0.055, 25.16);
        pub const S300: Oklch = lch(0.8199, 0.099, 24.76);
        pub const S400: Oklch = lch(0.7349, 0.1623, 24.92);
        pub const S500: Oklch = lch(0.65, 0.1936, 24.92);
        pub const S600: Oklch = lch(0.5641, 0.196, 25.09);
        pub const S700: Oklch = lch(0.4807, 0.1731, 25.24);
        pub const S800: Oklch = lch(0.3988, 0.1388, 24.94);
        pub const S900: Oklch = lch(0.3104, 0.0895, 24.81);
        pub const S950: Oklch = lch(0.2391, 0.0439, 23.11);
    }

    pub mod amber {
        use crate::oklch::{Oklch, lch};

        pub const S50: Oklch = lch(0.9751, 0.0268, 85.66);
        pub const S100: Oklch = lch(0.9451, 0.043, 83.22);
        pub const S200: Oklch = lch(0.8952, 0.0687, 82.67);
        pub const S300: Oklch = lch(0.8189, 0.1028, 80.96);
        pub const S400: Oklch = lch(0.7337, 0.1335, 79.52);
        pub const S500: Oklch = lch(0.6507, 0.1349, 77.79);
        pub const S600: Oklch = lch(0.5648, 0.1169, 76.74);
        pub const S700: Oklch = lch(0.4801, 0.1004, 75.23);
        pub const S800: Oklch = lch(0.3999, 0.0852, 72.91);
        pub const S900: Oklch = lch(0.3098, 0.0652, 72.59);
        pub const S950: Oklch = lch(0.2398, 0.0347, 68.55);
    }

    /// Code constants only.
    pub mod orchid {
        use crate::oklch::{Oklch, lch};

        pub const S50: Oklch = lch(0.975, 0.022, 325.74);
        pub const S100: Oklch = lch(0.946, 0.047, 324.86);
        pub const S200: Oklch = lch(0.8947, 0.0829, 324.94);
        pub const S300: Oklch = lch(0.8193, 0.1226, 324.74);
        pub const S400: Oklch = lch(0.7353, 0.1598, 325.11);
        pub const S500: Oklch = lch(0.651, 0.1834, 324.9);
        pub const S600: Oklch = lch(0.5652, 0.1877, 325.09);
        pub const S700: Oklch = lch(0.48, 0.1638, 325.07);
        pub const S800: Oklch = lch(0.4004, 0.1314, 324.78);
        pub const S900: Oklch = lch(0.311, 0.0847, 324.57);
        pub const S950: Oklch = lch(0.2396, 0.0415, 324.85);
    }
}

use ladder::{BLACK, WHITE, amber, azure, green, ink, iris, red};

fn translucent(hex: Oklch, alpha: f32) -> Rgba {
    rgb(hex).opacity(alpha)
}

/// Two colours a fill runs between; `start` is the top or the left end.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gradient {
    pub start: Rgba,
    pub end: Rgba,
}

impl Gradient {
    fn of(start: Oklch, end: Oklch) -> Self {
        Self {
            start: rgb(start),
            end: rgb(end),
        }
    }

    pub fn top_down(self) -> Background {
        linear_gradient(
            180.,
            linear_color_stop(self.start, 0.),
            linear_color_stop(self.end, 1.),
        )
    }

    pub fn left_right(self) -> Background {
        linear_gradient(
            90.,
            linear_color_stop(self.start, 0.),
            linear_color_stop(self.end, 1.),
        )
    }

    /// From the top left corner to the bottom right one.
    pub fn diagonal(self) -> Background {
        linear_gradient(
            135.,
            linear_color_stop(self.start, 0.),
            linear_color_stop(self.end, 1.),
        )
    }

    /// The same run at a share of its opacity, for a fill that fades in or out.
    pub fn opacity(self, factor: f32) -> Self {
        Self {
            start: self.start.opacity(factor),
            end: self.end.opacity(factor),
        }
    }
}

/// Every colour of the app for one theme. Drawings that must match the app (diagrams)
/// take the `Colors` of the theme they draw for and do not read the active one.
/// The radii are here too, since all that paints a surface takes its `Colors`.
#[derive(Debug, Clone, Copy)]
pub struct Colors {
    pub radii: Radii,
    pub sizes: Sizes,
    pub fonts: Fonts,
    /// The canvas and the ground of code.
    pub background: Rgba,
    /// What the code boxes are drawn on: the diff and code of a file box, the code pane of the Files list and of the Definition card. The page's own ground unless a code theme brings its editor background.
    pub code_ground: Rgba,
    /// The line numbers in the gutters of code boxes: `muted_text`, moved to read on the theme's own gutter grounds.
    pub code_line_number: Rgba,
    /// The coloured rail on the left, top to bottom; draw it with `sidebar_ground`.
    pub sidebar: Gradient,
    /// Whether the page lies on the sidebar, lifted and rounded, or flat against it as in Mail.
    pub page_edge: PageEdge,
    /// Whether controls are outlined and lifted, or told apart by a fill; ask `control_outline` and the like.
    pub control_style: ControlStyle,
    /// Raised parts of the page: piece headers, bands, cards.
    pub surface: Rgba,
    /// A header band's surface runs to this a step darker; draw it with `header_band`.
    pub surface_sheen: Rgba,
    /// What floats over the page: palettes, the switcher, dialogs, tooltips; with `overlay_shadow`.
    pub overlay: Rgba,
    /// A control that stands up from the page like a key: a secondary button, a segment's thumb.
    pub raised: Gradient,
    /// What a control is sunk into: the track of a segmented control.
    pub inset: Rgba,
    /// The edge of a raised control under the mouse, leaning to the accent.
    pub accent_border: Rgba,
    /// The ground of a section's icon tile, iris running to azure.
    pub icon_tile: Gradient,
    /// The ground of a button for something finished.
    pub success_fill: Gradient,
    /// Under the mouse on anything clickable that is not a primary button.
    pub hover: Rgba,
    /// Under the mouse button while it is held down (`.active()`).
    pub pressed: Rgba,
    pub border: Rgba,
    pub subtle_border: Rgba,
    /// Behind inline code in prose, on the page or on a card.
    pub inline_code: Rgba,
    pub text: Rgba,
    /// The sidebar's labels: a step quieter than `text`, so the page leads.
    pub sidebar_text: Rgba,
    pub muted_text: Rgba,
    /// Behind text the reader selected.
    pub text_selection: Rgba,
    /// The letters of a result that the search matched; it reads on every ground a list's row takes.
    pub search_match: Rgba,
    /// The system colours of a state, for marks that hold no text (a status dot, an icon), where the
    /// text colours of a state had to be darkened to read. None where the text colours are the marks.
    vivid_marks: Option<VividMarks>,
    /// The selected row, the open screen in the sidebar, a toggle that is on.
    pub current: Rgba,
    /// The 1 px edge of a `current` ground.
    pub current_border: Rgba,
    pub removed_line: Rgba,
    pub added_line: Rgba,
    pub removed_gutter: Rgba,
    pub added_gutter: Rgba,
    /// Both sides of a line rewritten, which the words that changed tell apart in red and green.
    /// Blue, as amber is too near the olive green of a theme like Solarized.
    pub updated_line: Rgba,
    pub updated_gutter: Rgba,
    /// What was changed in place, in text and marks: beside `success` for added and `danger` for removed.
    pub updated: Rgba,
    /// Behind the words that changed inside a removed or added line, which are drawn in `text`.
    pub removed_word: Rgba,
    pub added_word: Rgba,
    /// Links, marks, the focus ring and lines in the accent colour.
    pub accent: Rgba,
    /// The fill of a primary button, top to bottom; `accent` reads too light under white text in the dark.
    pub accent_fill: Gradient,
    pub accent_fill_hover: Gradient,
    pub accent_fill_pressed: Rgba,
    pub on_accent_fill: Rgba,
    /// A merged PR's chip in the title bar, flat, under `on_accent_fill`; brighter in the dark, to stand out from the page.
    pub merged_fill: Rgba,
    /// A closed PR's chip, likewise.
    pub closed_fill: Rgba,
    pub warning: Rgba,
    pub warning_background: Rgba,
    pub warning_border: Rgba,
    pub success: Rgba,
    pub success_background: Rgba,
    pub success_border: Rgba,
    pub danger: Rgba,
    pub danger_background: Rgba,
    pub danger_border: Rgba,
    /// Progress, and only that: the tour's meter, the current step's dot, the busy sweep and the
    /// line under the title bar that follows the scroll down a screen.
    pub trail: Gradient,
    /// The trail once every step is read.
    pub trail_done: Gradient,
    /// Dims what lies under a modal overlay.
    pub scrim: Rgba,
    /// The far, soft layer of a floating thing's shadow; `overlay_shadow` adds a nearer one.
    pub shadow: Rgba,
    /// The near layer under a primary button.
    pub accent_shadow: Rgba,
    /// The faint lift of a card on the page; transparent in the dark, where cards do not cast.
    pub card_shadow: Rgba,
    /// What a raised control casts, in both appearances: it reads as a key that can be pushed in.
    pub control_shadow: Rgba,
    /// A quiet iris wash at the top of a screen, behind its heading, fading into `background`.
    pub page_wash: Gradient,
    pub checker_light: Rgba,
    pub checker_dark: Rgba,
    code: CodeColors,
}

#[derive(Debug, Clone, Copy)]
struct VividMarks {
    accent: Rgba,
    success: Rgba,
    warning: Rgba,
    danger: Rgba,
}

#[derive(Debug, Clone, Copy)]
struct CodeColors {
    keyword: Rgba,
    string: Rgba,
    comment: Rgba,
    function: Rgba,
    type_name: Rgba,
    number: Rgba,
    constant: Rgba,
    tag: Rgba,
    attribute: Rgba,
    property: Rgba,
    variable: Rgba,
    parameter: Rgba,
    punctuation: Rgba,
}

/// What a mark, note or band says about its state, which picks its text, ground and edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
}

/// The three roles one `Tone` is drawn with.
#[derive(Debug, Clone, Copy)]
pub struct ToneColors {
    pub text: Rgba,
    pub background: Rgba,
    pub border: Rgba,
}

/// Whether the trail has reached the end of the tour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrailStage {
    UnderWay,
    Complete,
}

impl TrailStage {
    pub fn of(progress: ReadProgress) -> Self {
        if progress.is_complete() {
            Self::Complete
        } else {
            Self::UnderWay
        }
    }
}

/// The colours of the theme on screen, made once per theme: every render reads them.
impl Global for Colors {}

impl Colors {
    pub fn button_height(&self, size: ButtonSize) -> Pixels {
        self.sizes.control.of_button(size)
    }

    /// The size of a paragraph of written text, or of a heading, which is a factor of it.
    pub fn prose_size(&self, factor: f32) -> TextSize {
        self.sizes.text.prose_scaled(factor)
    }

    pub fn code_text_pixels(&self, rem_size: Pixels) -> Pixels {
        self.sizes.text.code.to_pixels(rem_size)
    }

    fn light() -> Self {
        let text = rgb(ink::S13);
        let muted_text = rgb(lch(0.4812, 0.0243, 276.51));
        Self {
            radii: Radii::OWN,
            sizes: Sizes::OWN,
            fonts: *OS_FONTS,
            background: rgb(WHITE),
            code_ground: rgb(WHITE),
            code_line_number: muted_text,
            sidebar: Gradient::of(lch(0.9714, 0.0094, 279.69), lch(0.9457, 0.0189, 279.53)),
            surface: rgb(lch(0.9798, 0.0067, 277.16)),
            surface_sheen: rgb(lch(0.9624, 0.0094, 279.69)),
            overlay: rgb(WHITE),
            raised: Gradient::of(WHITE, ink::S2),
            inset: rgb(lch(0.9499, 0.0109, 274.89)),
            accent_border: rgb(iris::S300),
            icon_tile: Gradient::of(iris::S100, azure::S100),
            success_fill: Gradient::of(green::S50, green::S100),
            hover: rgb(lch(0.9499, 0.0109, 274.89)),
            pressed: rgb(ink::S4),
            border: rgb(lch(0.8465, 0.0169, 274.78)),
            subtle_border: rgb(lch(0.923, 0.0123, 276.09)),
            inline_code: rgb(lch(0.9163, 0.0168, 271.23)),
            text,
            sidebar_text: rgb(ink::S10),
            muted_text,
            current: rgb(lch(0.9346, 0.045, 277.6)),
            current_border: rgb(iris::S200),
            text_selection: rgb(iris::S200),
            search_match: rgb(iris::S700),
            vivid_marks: None,
            removed_line: rgb(lch(0.95, 0.034, 27.34)),
            added_line: rgb(lch(0.9603, 0.04, 153.36)),
            removed_gutter: rgb(lch(0.901, 0.07, 25.56)),
            added_gutter: rgb(lch(0.9186, 0.078, 152.75)),
            updated_line: rgb(lch(0.9553, 0.03, 240.)),
            updated_gutter: rgb(lch(0.9086, 0.06, 240.)),
            updated: rgb(azure::S700),
            removed_word: rgb(lch(0.8713, 0.09, 26.31)),
            added_word: rgb(lch(0.8913, 0.105, 152.4)),
            accent: rgb(iris::S700),
            accent_fill: Gradient::of(iris::S600, iris::S700),
            accent_fill_hover: Gradient::of(
                lch(0.577, 0.2049, 278.46),
                lch(0.5098, 0.1858, 279.68),
            ),
            accent_fill_pressed: rgb(iris::S700),
            on_accent_fill: rgb(WHITE),
            merged_fill: rgb(iris::S700),
            closed_fill: rgb(red::S700),
            warning: rgb(amber::S700),
            warning_background: rgb(lch(0.9751, 0.036, 85.66)),
            warning_border: rgb(amber::S300),
            success: rgb(green::S700),
            success_background: rgb(lch(0.976, 0.036, 151.94)),
            success_border: rgb(green::S300),
            danger: rgb(red::S700),
            danger_background: rgb(lch(0.9747, 0.022, 24.32)),
            danger_border: rgb(red::S300),
            trail: Gradient::of(iris::S500, azure::S400),
            trail_done: Gradient::of(green::S500, green::S400),
            scrim: translucent(ink::S15, 0.32),
            shadow: translucent(ink::S15, 0.16),
            accent_shadow: translucent(iris::S900, 0.4),
            page_edge: PageEdge::Lifted,
            control_style: ControlStyle::Outlined,
            card_shadow: translucent(ink::S15, 0.06),
            control_shadow: translucent(ink::S15, 0.12),
            page_wash: Gradient::of(lch(0.9604, 0.0175, 279.06), WHITE),
            checker_light: rgb(WHITE),
            checker_dark: rgb(ink::S3),
            code: CodeColors {
                keyword: rgb(iris::S700),
                string: rgb(green::S700),
                comment: rgb(lch(0.515, 0.035, 276.6)),
                function: rgb(azure::S700),
                type_name: rgb(amber::S700),
                number: rgb(lch(0.504, 0.1799, 333.1)),
                constant: rgb(lch(0.504, 0.1799, 333.1)),
                tag: rgb(green::S800),
                attribute: rgb(azure::S700),
                property: rgb(azure::S700),
                variable: text,
                parameter: rgb(amber::S800),
                punctuation: muted_text,
            },
        }
    }

    fn dark() -> Self {
        let text = rgb(lch(0.9379, 0.004, 286.32));
        let muted_text = rgb(lch(0.7202, 0.0072, 286.22));
        Self {
            radii: Radii::OWN,
            sizes: Sizes::OWN,
            fonts: *OS_FONTS,
            background: rgb(lch(0.2048, 0.0061, 271.11)),
            code_ground: rgb(lch(0.2048, 0.0061, 271.11)),
            code_line_number: muted_text,
            sidebar: Gradient::of(lch(0.2019, 0.0121, 277.81), lch(0.164, 0.0065, 271.)),
            surface: rgb(lch(0.2399, 0.0078, 274.62)),
            surface_sheen: rgb(lch(0.2266, 0.006, 271.15)),
            overlay: rgb(lch(0.2484, 0.0077, 274.64)),
            raised: Gradient::of(lch(0.3022, 0.0091, 276.83), lch(0.2696, 0.0093, 276.76)),
            inset: rgb(lch(0.187, 0.0063, 271.07)),
            accent_border: rgb(iris::S600),
            icon_tile: Gradient::of(iris::S900, azure::S900),
            success_fill: Gradient::of(lch(0.2891, 0.0477, 153.99), green::S950),
            hover: rgb(lch(0.286, 0.0092, 276.8)),
            pressed: rgb(lch(0.3455, 0.0088, 276.9)),
            border: rgb(lch(0.3613, 0.0104, 278.32)),
            subtle_border: rgb(lch(0.2887, 0.0078, 264.44)),
            inline_code: rgb(lch(0.3333, 0.0109, 271.08)),
            text,
            sidebar_text: rgb(lch(0.9258, 0.004, 286.32)),
            muted_text,
            current: rgb(lch(0.3064, 0.1, 277.86)),
            current_border: rgb(iris::S800),
            text_selection: rgb(iris::S800),
            search_match: rgb(iris::S400),
            vivid_marks: None,
            removed_line: rgb(lch(0.2416, 0.05, 22.)),
            added_line: rgb(lch(0.258, 0.05, 152.)),
            removed_gutter: rgb(lch(0.3058, 0.09, 22.)),
            added_gutter: rgb(lch(0.3394, 0.085, 152.)),
            updated_line: rgb(lch(0.256, 0.05, 240.)),
            updated_gutter: rgb(lch(0.33, 0.08, 240.)),
            updated: rgb(azure::S400),
            removed_word: rgb(lch(0.3414, 0.11, 22.)),
            added_word: rgb(lch(0.3763, 0.095, 152.)),
            accent: rgb(iris::S400),
            accent_fill: Gradient::of(lch(0.5229, 0.1989, 278.32), lch(0.4409, 0.1614, 280.05)),
            accent_fill_hover: Gradient::of(iris::S600, iris::S700),
            accent_fill_pressed: rgb(lch(0.4156, 0.154, 280.06)),
            on_accent_fill: rgb(WHITE),
            merged_fill: rgb(iris::S600),
            closed_fill: rgb(red::S600),
            warning: rgb(amber::S400),
            warning_background: rgb(lch(0.2398, 0.05, 68.55)),
            warning_border: rgb(amber::S800),
            success: rgb(green::S400),
            success_background: rgb(lch(0.2391, 0.05, 151.24)),
            success_border: rgb(green::S800),
            danger: rgb(red::S400),
            danger_background: rgb(lch(0.2391, 0.06, 23.11)),
            danger_border: rgb(red::S800),
            trail: Gradient::of(iris::S500, azure::S400),
            trail_done: Gradient::of(green::S500, green::S400),
            scrim: translucent(BLACK, 0.55),
            shadow: translucent(BLACK, 0.5),
            accent_shadow: translucent(iris::S900, 0.4),
            page_edge: PageEdge::Lifted,
            control_style: ControlStyle::Outlined,
            card_shadow: translucent(BLACK, 0.),
            control_shadow: translucent(BLACK, 0.45),
            page_wash: Gradient::of(lch(0.2396, 0.023, 280.79), lch(0.2048, 0.0061, 271.11)),
            checker_light: rgb(lch(0.2891, 0., 0.)),
            checker_dark: rgb(lch(0.3523, 0., 0.)),
            code: CodeColors {
                keyword: rgb(iris::S300),
                string: rgb(green::S300),
                comment: rgb(lch(0.6607, 0.02, 277.1)),
                function: rgb(azure::S300),
                type_name: rgb(amber::S300),
                number: rgb(lch(0.8062, 0.1111, 331.72)),
                constant: rgb(lch(0.8062, 0.1111, 331.72)),
                tag: rgb(green::S300),
                attribute: rgb(azure::S300),
                property: rgb(azure::S300),
                variable: text,
                parameter: rgb(amber::S200),
                punctuation: muted_text,
            },
        }
    }

    pub fn of(appearance: Appearance) -> Self {
        match appearance {
            Appearance::Light => Self::light(),
            Appearance::Dark => Self::dark(),
        }
    }

    pub fn active(cx: &App) -> Self {
        *cx.global::<Self>()
    }

    /// Follows the corners of the desktop's windows, whatever the theme.
    pub fn follow_windows(rounding: WindowRounding, cx: &mut App) {
        let radii = Radii::of_windows(rounding);
        if Self::active(cx).radii != radii {
            cx.global_mut::<Self>().radii = radii;
            cx.refresh_windows();
        }
    }

    /// The code and the added and removed lines in the colours of `theme`. Its code colours move toward the
    /// text colour as far as they must to read on the page, the card and the changed lines, and its green and
    /// red tint the page as the Mac's do, so the grounds stay the theme's own and only the hues are the code theme's.
    fn with_code_theme(self, theme: CodeTheme, appearance: Appearance) -> Self {
        let Some(scheme) = theme.scheme(appearance.look()) else {
            return self;
        };
        let ground = rgb(scheme.ground);
        let tinted = |color: Oklch, amount| mixing::mix(ground, rgb(color), amount);
        let [line, gutter, word] = match appearance {
            Appearance::Light => [0.08, 0.16, 0.24],
            Appearance::Dark => [0.08, 0.17, 0.25],
        };
        let (added_line, removed_line) = (tinted(scheme.added, line), tinted(scheme.removed, line));
        // The themes name no colour for a rewritten line.
        let updated = azure::S500;
        let updated_line = tinted(updated, line);
        let grounds = [ground, added_line, removed_line, updated_line];
        let reading = |color: Oklch| {
            mixing::moved(rgb(color), self.text, |color| {
                grounds
                    .iter()
                    .all(|ground| mixing::contrast(color, *ground) >= mixing::BODY_TEXT)
            })
        };
        let gutters = [
            ground,
            tinted(scheme.added, gutter),
            tinted(scheme.removed, gutter),
            tinted(updated, gutter),
        ];
        Self {
            code_ground: ground,
            code_line_number: mixing::moved(self.muted_text, self.text, |color| {
                gutters
                    .iter()
                    .all(|ground| mixing::contrast(color, *ground) >= mixing::BODY_TEXT)
            }),
            added_line,
            removed_line,
            added_gutter: tinted(scheme.added, gutter),
            removed_gutter: tinted(scheme.removed, gutter),
            updated_line,
            updated_gutter: tinted(updated, gutter),
            added_word: tinted(scheme.added, word),
            removed_word: tinted(scheme.removed, word),
            code: CodeColors {
                keyword: reading(scheme.keyword),
                string: reading(scheme.string),
                comment: reading(scheme.comment),
                function: reading(scheme.function),
                type_name: reading(scheme.type_name),
                number: reading(scheme.number),
                constant: reading(scheme.constant),
                tag: reading(scheme.tag),
                attribute: reading(scheme.attribute),
                property: reading(scheme.property),
                variable: reading(scheme.variable),
                parameter: reading(scheme.parameter),
                punctuation: reading(scheme.punctuation),
            },
            ..self
        }
    }

    pub fn code(&self, capture: Capture) -> Rgba {
        let code = &self.code;
        match capture {
            Capture::Keyword | Capture::Operator => code.keyword,
            Capture::String | Capture::StringSpecial => code.string,
            Capture::Comment => code.comment,
            Capture::Function
            | Capture::FunctionBuiltin
            | Capture::FunctionMethod
            | Capture::Constructor => code.function,
            Capture::Type | Capture::TypeBuiltin => code.type_name,
            Capture::Number => code.number,
            Capture::Constant | Capture::ConstantBuiltin => code.constant,
            Capture::Tag => code.tag,
            Capture::Attribute => code.attribute,
            Capture::Property => code.property,
            Capture::Variable | Capture::VariableBuiltin => code.variable,
            Capture::VariableParameter => code.parameter,
            Capture::Punctuation
            | Capture::PunctuationBracket
            | Capture::PunctuationDelimiter
            | Capture::PunctuationSpecial => code.punctuation,
            Capture::Strong | Capture::Emphasis | Capture::Strikethrough => self.text,
        }
    }

    /// How code shows a capture: its colour, and the weight, slant or line of Markdown's markup.
    pub fn code_style(&self, capture: Capture) -> HighlightStyle {
        let style = HighlightStyle {
            color: Some(self.code(capture).into()),
            ..HighlightStyle::default()
        };
        match capture {
            Capture::Strong => HighlightStyle {
                font_weight: Some(FontWeight::BOLD),
                ..style
            },
            Capture::Emphasis => HighlightStyle {
                font_style: Some(FontStyle::Italic),
                ..style
            },
            Capture::Strikethrough => HighlightStyle {
                strikethrough: Some(StrikethroughStyle {
                    thickness: px(1.),
                    color: None,
                }),
                ..style
            },
            _ => style,
        }
    }

    /// The fill and edge of inline code on a ground of `tone`: a callout's own border colour, so the code
    /// reads as part of the callout; plain text's grey on a neutral ground.
    pub fn code_ground(&self, tone: Tone) -> (Rgba, Rgba) {
        match tone {
            Tone::Neutral => (self.inline_code, self.subtle_border),
            Tone::Accent | Tone::Success | Tone::Warning | Tone::Danger => {
                let border = self.tone(tone).border;
                (border, border)
            }
        }
    }

    pub fn tone(&self, tone: Tone) -> ToneColors {
        let (text, background, border) = match tone {
            Tone::Neutral => (self.muted_text, self.surface, self.subtle_border),
            Tone::Accent => (self.accent, self.current, self.current_border),
            Tone::Success => (self.success, self.success_background, self.success_border),
            Tone::Warning => (self.warning, self.warning_background, self.warning_border),
            Tone::Danger => (self.danger, self.danger_background, self.danger_border),
        };
        ToneColors {
            text,
            background,
            border,
        }
    }

    /// The colour of a mark of a state that holds no text, such as a status dot or an icon: no text
    /// contrast to keep, so the Mac theme gives the system colour as it is.
    pub fn mark(&self, tone: Tone) -> Rgba {
        let text = self.tone(tone).text;
        match (self.vivid_marks, tone) {
            (Some(marks), Tone::Accent) => marks.accent,
            (Some(marks), Tone::Success) => marks.success,
            (Some(marks), Tone::Warning) => marks.warning,
            (Some(marks), Tone::Danger) => marks.danger,
            (Some(_), Tone::Neutral) | (None, _) => text,
        }
    }

    /// A tone as a strong fill with white content, for a state that must be seen from afar: a merged or closed PR.
    pub fn strong_tone(&self, tone: Tone) -> ToneColors {
        let fill = match tone {
            Tone::Accent => self.merged_fill,
            Tone::Danger => self.closed_fill,
            Tone::Neutral | Tone::Success | Tone::Warning => return self.tone(tone),
        };
        ToneColors {
            text: self.on_accent_fill,
            background: fill,
            border: fill,
        }
    }

    /// The top of a screen, behind its heading.
    pub fn page_wash_fill(&self) -> Background {
        self.page_wash.top_down()
    }

    /// The sidebar's ground, lighter (light) or deeper (dark) at the top.
    pub fn sidebar_ground(&self) -> Background {
        self.sidebar.top_down()
    }

    /// A primary button at rest and under the mouse; pressed is the flat `accent_fill_pressed`.
    pub fn primary_fill(&self) -> Background {
        self.accent_fill.top_down()
    }

    pub fn primary_fill_hover(&self) -> Background {
        self.accent_fill_hover.top_down()
    }

    /// The trail for a progress: under way it runs iris to azure, complete it turns green.
    pub fn trail_of(&self, stage: TrailStage) -> Gradient {
        match stage {
            TrailStage::UnderWay => self.trail,
            TrailStage::Complete => self.trail_done,
        }
    }

    /// A trail bar, left to right.
    pub fn trail_fill(&self, stage: TrailStage) -> Background {
        self.trail_of(stage).left_right()
    }

    /// File header bands and other bands: surface with a one-step sheen downwards.
    pub fn header_band(&self) -> Background {
        Gradient {
            start: self.surface,
            end: self.surface_sheen,
        }
        .top_down()
    }

    /// Palettes, the switcher, dialogs, tooltips: a near and a far soft layer, cast downwards.
    pub fn overlay_shadow(&self) -> Vec<BoxShadow> {
        vec![
            BoxShadow::new(px(0.), px(2.), self.shadow.opacity(0.6).into()).blur_radius(px(6.)),
            BoxShadow::new(px(0.), px(12.), self.shadow.into()).blur_radius(px(32.)),
        ]
    }

    /// Cards on the page: a hairline lift in the light; none in the dark.
    pub fn card_shadow(&self) -> Vec<BoxShadow> {
        if self.card_shadow.a == 0. {
            return Vec::new();
        }
        vec![BoxShadow::new(px(0.), px(1.), self.card_shadow.into()).blur_radius(px(2.))]
    }

    /// A primary button sits a little above the page, with a short drop and no glow of its colour.
    pub fn primary_shadow(&self) -> Vec<BoxShadow> {
        vec![
            BoxShadow::new(px(0.), px(1.), self.accent_shadow.into()).blur_radius(px(2.)),
            BoxShadow::new(px(0.), px(2.), self.shadow.opacity(0.3).into()).blur_radius(px(4.)),
        ]
    }

    /// A raised control (a secondary button, a segment's thumb): a short, soft drop.
    pub fn control_shadow(&self) -> Vec<BoxShadow> {
        vec![BoxShadow::new(px(0.), px(1.), self.control_shadow.into()).blur_radius(px(2.))]
    }

    /// A bar pinned to the bottom of a panel casts upwards over what scrolls under it.
    pub fn bar_shadow(&self) -> Vec<BoxShadow> {
        vec![BoxShadow::new(px(0.), px(-6.), self.shadow.opacity(0.5).into()).blur_radius(px(20.))]
    }

    pub fn page_corner(&self) -> Pixels {
        match self.page_edge {
            PageEdge::Lifted => px(self.radii.card),
            PageEdge::Flush => px(0.),
        }
    }

    /// A lifted page lies on top of the sidebar and casts leftwards; a flush one casts nothing.
    pub fn page_shadow(&self) -> Vec<BoxShadow> {
        if self.page_edge == PageEdge::Flush {
            return Vec::new();
        }
        vec![BoxShadow::new(px(-2.), px(0.), self.shadow.opacity(0.6).into()).blur_radius(px(14.))]
    }

    /// A bar pinned to the top of the page casts downwards over what scrolls under it.
    pub fn sticky_shadow(&self) -> Vec<BoxShadow> {
        vec![BoxShadow::new(px(0.), px(4.), self.shadow.opacity(0.35).into()).blur_radius(px(12.))]
    }

    /// The ground of a secondary button, top down.
    pub fn raised_fill(&self) -> Background {
        self.raised.top_down()
    }

    /// Around a focused text box, with a 1 px `accent` border: a soft accent ring outside it.
    pub fn focus_ring(&self) -> Rgba {
        self.accent.opacity(0.25)
    }

    /// Fainter than `muted_text`, for what is there to look up and not read day to day, like the version.
    pub fn faint_text(&self) -> Rgba {
        self.muted_text.opacity(0.6)
    }

    /// The soft disc behind the current step's trail dot.
    pub fn trail_glow(&self) -> Rgba {
        self.trail.start.opacity(0.28)
    }
}
