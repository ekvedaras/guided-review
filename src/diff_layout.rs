//! How a file box lays out its hunks: one column of lines, or base on the left and head on the right.

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum DiffLayout {
    #[default]
    Unified,
    SideBySide,
}

impl DiffLayout {
    pub const ALL: [Self; 2] = [Self::Unified, Self::SideBySide];

    pub fn of_config_text(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|layout| layout.config_text() == text)
    }

    pub const fn config_text(self) -> &'static str {
        match self {
            Self::Unified => "unified",
            Self::SideBySide => "side_by_side",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Unified => "Unified",
            Self::SideBySide => "Side by side",
        }
    }

    #[must_use]
    pub fn toggled(self) -> Self {
        match self {
            Self::Unified => Self::SideBySide,
            Self::SideBySide => Self::Unified,
        }
    }
}
