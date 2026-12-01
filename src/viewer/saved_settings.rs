/// A setting Save can change. Each is classed by what reads it: see `Setting::applies`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    Ide,
    SummaryInstructions,
    ReviewInstructions,
    Clones,
    Keys,
    CommentActions,
    MoreLines,
    MergeMethod,
    LanguageServers,
    CodeTheme,
    DiffLayout,
}

/// How a changed setting reaches the PR on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applies {
    /// Whatever reads it reads it at render or per action, so Save applies it to the open review at once.
    InPlace,
    /// The built review baked it in, so only a reopen applies it.
    NeedsReopen,
}

impl Setting {
    /// The one place that says which settings a reopen is for. No wildcard: a new setting must be classed.
    pub fn applies(self) -> Applies {
        match self {
            // Baked into the built review or what it keeps: the window's `Ide` is made from the template
            // and the clone's folder, the code source reads the clone picked on open, and the tour agents
            // carry the summary skill chosen then.
            Self::Ide | Self::SummaryInstructions | Self::Clones => Applies::NeedsReopen,
            // Save rebuilds the window's keymap, code colours and language-server answers from what it
            // wrote; the review agent's launch and the review brief read the config each time; the
            // review takes more lines, the merge method and the layout from Save itself.
            Self::ReviewInstructions
            | Self::Keys
            | Self::CommentActions
            | Self::MoreLines
            | Self::MergeMethod
            | Self::LanguageServers
            | Self::CodeTheme
            | Self::DiffLayout => Applies::InPlace,
        }
    }
}

/// The settings a Save changed, so what the PR on screen needs is decided from them and not from the
/// fact that something was saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedChanges(Vec<Setting>);

impl SavedChanges {
    pub fn new(changed: impl IntoIterator<Item = Setting>) -> Self {
        Self(changed.into_iter().collect())
    }

    pub fn settings(&self) -> &[Setting] {
        &self.0
    }

    pub fn has(&self, setting: Setting) -> bool {
        self.0.contains(&setting)
    }

    pub fn needs_reopen(&self) -> bool {
        self.0
            .iter()
            .any(|setting| setting.applies() == Applies::NeedsReopen)
    }
}
