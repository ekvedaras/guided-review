use super::SettingProblem;

/// One page of Settings, picked in the list on its left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsPage {
    #[default]
    Agents,
    Code,
    PullRequests,
    Keys,
    About,
}

/// Where Settings were left: the page and how far it was scrolled, in pixels from its top. Opening
/// them again shows the same place, for as long as the app runs.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SettingsPlace {
    page: SettingsPage,
    scrolled: f32,
}

impl SettingsPlace {
    pub const fn left_at(page: SettingsPage, scrolled: f32) -> Self {
        Self { page, scrolled }
    }

    pub const fn page(self) -> SettingsPage {
        self.page
    }

    pub const fn scrolled(self) -> f32 {
        self.scrolled
    }

    /// Opening again shows the place left, unless the config read now has a problem on another page
    /// and none on it: then that page shows, from its top, as after a refused Save.
    #[must_use]
    pub fn reopened_with(self, problems: &[SettingProblem]) -> Self {
        let page = self.page.after_refusal(problems);
        if page == self.page {
            self
        } else {
            Self::left_at(page, 0.)
        }
    }
}

impl SettingsPage {
    pub const ALL: [Self; 5] = [
        Self::Agents,
        Self::Code,
        Self::PullRequests,
        Self::Keys,
        Self::About,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Agents => "Agents",
            Self::Code => "Code",
            Self::PullRequests => "Pull requests",
            Self::Keys => "Keys",
            Self::About => "About",
        }
    }

    pub fn of(problem: &SettingProblem) -> Self {
        match problem {
            SettingProblem::InstructionsFileGone(..)
            | SettingProblem::InstructionsUnreadable(..) => Self::Agents,
            SettingProblem::Clone { .. }
            | SettingProblem::IdeTemplateBlank
            | SettingProblem::MoreLinesNotACount(_) => Self::Code,
            SettingProblem::Key(_) => Self::Keys,
        }
    }

    /// A Save refused for a problem on a page out of sight would look like a Save that did nothing.
    pub fn after_refusal(self, problems: &[SettingProblem]) -> Self {
        let pages_with_problems: Vec<Self> = problems.iter().map(Self::of).collect();
        if pages_with_problems.contains(&self) {
            return self;
        }
        Self::ALL
            .into_iter()
            .find(|page| pages_with_problems.contains(page))
            .unwrap_or(self)
    }
}
