//! How a theme draws its controls and list rows. The app's own theme and Omarchy's outline a control and
//! lift it with a shadow; the Mac theme tells a control apart by a fill alone, as macOS 26 does. Components
//! ask here instead of checking which theme is on.

use gpui::{Background, BoxShadow, FontWeight, Pixels, Rgba, px, transparent_black};

use super::Colors;

/// How a theme tells a control (a button, chip, key cap, field or segmented control) from what is around it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ControlStyle {
    /// An outline and a raised ground with a short shadow.
    Outlined,
    /// A fill alone, rounder, with no outline and no shadow.
    Filled(Fills),
}

/// The fills a filled theme tells its controls and rows apart by, beside the grounds every theme has.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fills {
    /// A neutral step off whatever it lies on, translucent: the selected row of a content list, a key cap.
    pub selection: Rgba,
    /// The track of a segmented control and the off side of a switch.
    pub track: Rgba,
    /// The ground of a text field and of the rows the settings show beside fields.
    pub well: Rgba,
    /// The picked option of a segmented control.
    pub thumb: Rgba,
    /// A raised control's fill under the mouse.
    pub raised_hover: Rgba,
}

/// What a list holds. Apple selects a row of content (Mail's mailboxes) in a quiet neutral fill and a row of
/// a settings list (System Settings' panes) in the accent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListKind {
    Content,
    Settings,
}

/// How a list draws its selected row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectedRow {
    pub fill: Rgba,
    pub edge: Rgba,
    /// The label's colour on the fill, where the fill needs its own.
    pub text: Option<Rgba>,
    pub weight: FontWeight,
}

/// How a setting of the Settings window that is on or off is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnOffLook {
    /// A two-segment control: "Use" or "Do not use".
    Segmented,
    /// A capsule with a knob: the accent with the knob at the end when on, grey when off.
    Switch,
}

/// How the title bar's action buttons choose between showing their name and key and showing only their icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarLook {
    /// Always the icon, the name and the key.
    Labeled,
    /// The name and key while the bar has room, then only the icon, in a circle with the name and key in a
    /// tooltip, as a macOS toolbar's items collapse.
    Adapts,
}

impl Colors {
    /// The outline a control is given: `outline` where the theme outlines its controls, none where a fill alone
    /// tells them apart.
    pub fn control_outline(&self, outline: Rgba) -> Rgba {
        match self.control_style {
            ControlStyle::Outlined => outline,
            ControlStyle::Filled(_) => transparent_black().into(),
        }
    }

    /// The edge of a card or a box on the page: `outline` where the theme outlines what it frames, none where a
    /// step of ground sets it apart.
    pub fn card_outline(&self, outline: Rgba) -> Rgba {
        self.control_outline(outline)
    }

    /// The line between two rows of one box or list: `line` where the theme draws one, none where spacing and
    /// ground group the rows.
    pub fn row_divider(&self, line: Rgba) -> Rgba {
        self.control_outline(line)
    }

    /// The ground of a text field, and of a list or file row the settings show beside its fields: the page
    /// where an outline frames them, a quiet fill where it does not.
    pub fn well_fill(&self) -> Background {
        match self.control_style {
            ControlStyle::Outlined => self.background.into(),
            ControlStyle::Filled(fills) => fills.well.into(),
        }
    }

    /// The shadow a control casts: `shadow` where the theme lifts its controls, none where they lie flat.
    pub fn control_lift(&self, shadow: Vec<BoxShadow>) -> Vec<BoxShadow> {
        match self.control_style {
            ControlStyle::Outlined => shadow,
            ControlStyle::Filled(_) => Vec::new(),
        }
    }

    /// The corner of a button, a chip or a group of buttons this tall: a capsule in a filled theme.
    pub fn control_corner(&self, height: Pixels) -> Pixels {
        self.capsule_or(self.radii.control, height)
    }

    pub fn toolbar_look(&self) -> ToolbarLook {
        match self.control_style {
            ControlStyle::Outlined => ToolbarLook::Labeled,
            ControlStyle::Filled(_) => ToolbarLook::Adapts,
        }
    }

    /// The corner of a shape this tall that macOS 26 draws as a capsule: a capsule in a filled theme, `own`
    /// where controls are outlined.
    pub fn capsule_or(&self, own: f32, height: Pixels) -> Pixels {
        match self.control_style {
            ControlStyle::Outlined => px(own),
            ControlStyle::Filled(_) => height / 2.,
        }
    }

    pub fn selected_row(&self, list: ListKind) -> SelectedRow {
        let none: Rgba = transparent_black().into();
        match (self.control_style, list) {
            (ControlStyle::Outlined, _) => SelectedRow {
                fill: self.current,
                edge: self.current_border,
                text: None,
                weight: FontWeight::MEDIUM,
            },
            (ControlStyle::Filled(fills), ListKind::Content) => SelectedRow {
                fill: fills.selection,
                edge: none,
                text: None,
                weight: FontWeight::SEMIBOLD,
            },
            (ControlStyle::Filled(_), ListKind::Settings) => SelectedRow {
                fill: self.accent_fill.start,
                edge: none,
                text: Some(self.on_accent_fill),
                weight: FontWeight::MEDIUM,
            },
        }
    }

    pub fn on_off_look(&self) -> OnOffLook {
        match self.control_style {
            ControlStyle::Outlined => OnOffLook::Segmented,
            ControlStyle::Filled(_) => OnOffLook::Switch,
        }
    }

    /// The ground of an accent action beside content (`ButtonKind::Tinted`): raised like a key, or tinted
    /// with the accent where controls are filled.
    pub fn tinted_fill(&self) -> Background {
        match self.control_style {
            ControlStyle::Outlined => self.raised_fill(),
            ControlStyle::Filled(_) => self.current.into(),
        }
    }

    /// The ground of a title bar's button at rest: none where controls are outlined, the raised fill where
    /// they are filled, as a macOS toolbar's items have.
    pub fn toolbar_fill(&self) -> Background {
        match self.control_style {
            ControlStyle::Outlined => transparent_black().into(),
            ControlStyle::Filled(_) => self.raised_fill(),
        }
    }

    /// Under the mouse on a title bar's button.
    pub fn toolbar_hover_fill(&self) -> Background {
        match self.control_style {
            ControlStyle::Outlined => self.hover.into(),
            ControlStyle::Filled(fills) => fills.raised_hover.into(),
        }
    }

    /// Under the mouse on a raised control: it keeps its ground where an edge shows the hover, and lightens
    /// where it has no edge.
    pub fn raised_hover_fill(&self) -> Background {
        match self.control_style {
            ControlStyle::Outlined => self.raised_fill(),
            ControlStyle::Filled(fills) => fills.raised_hover.into(),
        }
    }

    /// The ground of a key cap on the page or a control.
    pub fn key_cap_fill(&self) -> Background {
        match self.control_style {
            ControlStyle::Outlined => self.header_band(),
            ControlStyle::Filled(fills) => fills.selection.into(),
        }
    }

    /// The track of a segmented control, and the picked option's thumb on it.
    pub fn track_fill(&self) -> Background {
        match self.control_style {
            ControlStyle::Outlined => self.inset.into(),
            ControlStyle::Filled(fills) => fills.track.into(),
        }
    }

    pub fn thumb_fill(&self) -> Background {
        match self.control_style {
            ControlStyle::Outlined => self.raised_fill(),
            ControlStyle::Filled(fills) => fills.thumb.into(),
        }
    }
}
