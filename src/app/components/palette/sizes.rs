use gpui::{AbsoluteLength, Pixels, Rems, Styled, px};

/// A text size. Most are in rems, so the window's rem size scales them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextSize(AbsoluteLength);

impl TextSize {
    const fn rems(size: f32) -> Self {
        Self(AbsoluteLength::Rems(Rems(size)))
    }

    const fn pixels(size: f32) -> Self {
        Self(AbsoluteLength::Pixels(px(size)))
    }

    pub fn to_pixels(self, rem_size: Pixels) -> Pixels {
        self.0.to_pixels(rem_size)
    }

    /// This size times `factor`, as a length that scales with the size: the room for text of this size.
    pub fn times(self, factor: f32) -> AbsoluteLength {
        match self.0 {
            AbsoluteLength::Pixels(size) => AbsoluteLength::Pixels(size * factor),
            AbsoluteLength::Rems(size) => AbsoluteLength::Rems(Rems(size.0 * factor)),
        }
    }
}

/// The only way to set a text size; clippy refuses `text_xs`, `text_sm`, ... elsewhere, so a size
/// is a role of `Sizes` and a theme can change it.
pub trait WithTextSize: Styled + Sized {
    #[allow(
        clippy::disallowed_methods,
        reason = "the one place a text size reaches the style"
    )]
    fn with_text_size(self, size: TextSize) -> Self {
        self.text_size(size.0)
    }
}

impl<T: Styled + Sized> WithTextSize for T {}

/// The text sizes, by what the text is for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextSizes {
    /// Notes, hints, chips, small buttons, and everything a step quieter than the body.
    pub caption: TextSize,
    /// The heading over a list of rows, in a sheet, a picker or a settings page: not smaller than the rows, so
    /// its weight sets it apart.
    pub list_heading: TextSize,
    /// The body of the app: buttons, rows, prose, code.
    pub body: TextSize,
    /// A sheet's or card's heading, and the search field of a palette.
    pub heading: TextSize,
    /// The veil that covers the page while it switches.
    pub veil: TextSize,
    /// The title of a screen.
    pub title: TextSize,
    /// A branch name in the title bar, set in the code font.
    pub branch: TextSize,
    /// A paragraph of a written text; its headings are this size times a factor.
    pub prose: TextSize,
    /// Code a reviewer reads: the lines of a change, a file's name over them, a block of code in a text.
    pub code: TextSize,
    /// The name of a piece of code in the outline of a file, set in the code font.
    pub code_label: TextSize,
    /// The title of a step in the sidebar, which a reviewer scans to find their place.
    pub step_title: TextSize,
}

impl TextSizes {
    pub fn prose_scaled(&self, factor: f32) -> TextSize {
        match self.prose.0 {
            AbsoluteLength::Rems(Rems(size)) => TextSize::rems(size * factor),
            AbsoluteLength::Pixels(size) => TextSize::pixels(f32::from(size) * factor),
        }
    }
}

/// The gaps between things: a step of the scale each `gap`, padding and margin takes. Named by the
/// rems they are, since the usages are one scale and no role owns a step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spacing {
    pub s0p5: Rems,
    pub s1: Rems,
    pub s1p5: Rems,
    pub s2: Rems,
    pub s2p5: Rems,
    pub s3: Rems,
    pub s4: Rems,
    pub s5: Rems,
    pub s6: Rems,
    pub s8: Rems,
    pub s10: Rems,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonSize {
    /// The way on of a screen or a form, at its foot.
    Large,
    Regular,
    /// Inside a header band, a card or next to a line.
    Small,
    /// In the window's title bar, as a macOS toolbar's items.
    Toolbar,
}

/// The heights of what the pointer works, so a row and a control beside it line up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ControlHeights {
    /// A large button.
    pub large: Pixels,
    /// A regular button, a text field in a form, a palette's row.
    pub regular: Pixels,
    /// A small button.
    pub small: Pixels,
    /// A button of the title bar.
    pub toolbar: Pixels,
    /// A field that takes a sentence, in a thread's composer.
    pub field: Pixels,
    /// A title bar's row, a band over code, a reaction.
    pub row: Pixels,
    /// A header over a piece of code, a row of a block, the button that adds a reaction.
    pub compact: Pixels,
    /// A button that sits in a line of code and asks for more of it.
    pub mini: Pixels,
    /// A key cap.
    pub key: Pixels,
    /// The window's title bar, which holds the toolbar's controls.
    pub title_bar: Pixels,
}

impl ControlHeights {
    pub fn of_button(&self, size: ButtonSize) -> Pixels {
        match size {
            ButtonSize::Large => self.large,
            ButtonSize::Regular => self.regular,
            ButtonSize::Small => self.small,
            ButtonSize::Toolbar => self.toolbar,
        }
    }
}

/// The height of one line of text, for what sits beside the first line, like a bullet's dot. gpui sets a
/// line 1.618 times the text size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineHeights {
    /// A line of `TextSizes::body`.
    pub body: Pixels,
    /// A line of `TextSizes::prose`, the size a window's text has unless it says otherwise.
    pub prose: Pixels,
}

/// What size things are, so a theme can size the app its own way. Like `Radii`, it travels with
/// the colours: every component already reads them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sizes {
    pub text: TextSizes,
    pub space: Spacing,
    pub control: ControlHeights,
    pub line: LineHeights,
    /// The size of the title bar's buttons.
    pub toolbar: ButtonSize,
}

impl Sizes {
    /// A Mac app's: `AppKit`'s 13 pt body text (`NSFont.systemFontSize`) and its text styles (callout 12,
    /// title 3 15, title 2 17, title 1 22, subheadline 11), with regular and large controls 22 and
    /// 28 px tall. Text a reviewer reads at length (prose, code, a step's title) is a step larger than the
    /// controls, which suits a full-screen window. The spacing steps are the app's own: they are a 4 px grid,
    /// as Apple's layout is.
    pub const MAC: Self = Self {
        text: TextSizes {
            caption: TextSize::rems(0.6875),
            list_heading: TextSize::rems(0.8125),
            body: TextSize::rems(0.8125),
            heading: TextSize::rems(0.9375),
            veil: TextSize::rems(1.0625),
            title: TextSize::rems(1.375),
            branch: TextSize::pixels(12.),
            prose: TextSize::rems(0.9375),
            code: TextSize::rems(0.875),
            code_label: TextSize::rems(0.75),
            step_title: TextSize::rems(0.875),
        },
        space: Self::OWN.space,
        control: ControlHeights {
            large: px(28.),
            regular: px(22.),
            small: px(20.),
            toolbar: px(32.),
            field: px(28.),
            row: px(24.),
            compact: px(20.),
            mini: px(18.),
            key: px(16.),
            title_bar: px(52.),
        },
        line: LineHeights {
            body: px(21.),
            prose: px(24.),
        },
        toolbar: ButtonSize::Toolbar,
    };

    /// The sizes the app has always had: gpui's `text_xs` ... `text_2xl` and its spacing steps.
    pub const OWN: Self = Self {
        text: TextSizes {
            caption: TextSize::rems(0.75),
            list_heading: TextSize::rems(0.75),
            body: TextSize::rems(0.875),
            heading: TextSize::rems(1.),
            veil: TextSize::rems(1.125),
            title: TextSize::rems(1.5),
            branch: TextSize::pixels(13.),
            prose: TextSize::rems(1.),
            code: TextSize::rems(0.875),
            code_label: TextSize::rems(0.75),
            step_title: TextSize::rems(0.875),
        },
        space: Spacing {
            s0p5: Rems(0.125),
            s1: Rems(0.25),
            s1p5: Rems(0.375),
            s2: Rems(0.5),
            s2p5: Rems(0.625),
            s3: Rems(0.75),
            s4: Rems(1.),
            s5: Rems(1.25),
            s6: Rems(1.5),
            s8: Rems(2.),
            s10: Rems(2.5),
        },
        control: ControlHeights {
            large: px(40.),
            regular: px(32.),
            small: px(26.),
            toolbar: px(26.),
            field: px(36.),
            row: px(28.),
            compact: px(24.),
            mini: px(22.),
            key: px(18.),
            title_bar: px(40.),
        },
        line: LineHeights {
            body: px(22.),
            prose: px(26.),
        },
        toolbar: ButtonSize::Small,
    };
}
