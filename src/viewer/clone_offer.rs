use std::path::{Path, PathBuf};

use crate::app_folders::AppFolders;
use crate::code_folders::code_folders;
use crate::code_source::CodeSource;
use crate::config::Config;
use crate::local_git::LocalGit;
use crate::pull_request::HostedRepo;

use super::ports::ClonePort;
use super::settings::{SaveOutcome, SettingProblem, Settings};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloneOfferState {
    Offered,
    Cloning,
    Failed(String),
}

/// The sidebar's offer to clone a repo whose code is read from its code host, so the next reads come from disk.
pub struct CloneOffer {
    repo: HostedRepo,
    folders: AppFolders,
    folder: PathBuf,
    state: CloneOfferState,
}

impl CloneOffer {
    /// Only when no clone was found: a clone that could not give the commits has a problem of its own.
    pub fn for_source(
        repo: HostedRepo,
        source: &dyn CodeSource,
        folders: &AppFolders,
    ) -> Option<Self> {
        let has_no_clone = source.local_clone().is_none() && source.fallback_reason().is_none();
        has_no_clone.then(|| Self::new(repo, folders))
    }

    pub fn new(repo: HostedRepo, folders: &AppFolders) -> Self {
        // Settings reports a config that cannot be read; here it only names no clones.
        let config = Config::load_from(folders).unwrap_or_default();
        let parent = code_folders(&config, folders.home(), &repo)
            .into_iter()
            .next()
            .unwrap_or_else(|| folders.home().to_path_buf());
        Self {
            folder: parent.join(repo.repo.name()),
            repo,
            folders: folders.clone(),
            state: CloneOfferState::Offered,
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn state(&self) -> &CloneOfferState {
        &self.state
    }

    pub fn line(&self) -> String {
        let shown = self.folder.strip_prefix(self.folders.home()).map_or_else(
            |_| self.folder.display().to_string(),
            |in_home| format!("~/{}", in_home.display()),
        );
        match self.state {
            CloneOfferState::Cloning => format!("Cloning {} to {shown}", self.repo.repo),
            CloneOfferState::Offered | CloneOfferState::Failed(_) => format!(
                "The code comes from {}, so it loads slowly. Clone {} to {shown}?",
                self.repo.host.name(),
                self.repo.repo
            ),
        }
    }

    /// A folder that already is a clone of the repo is used as it is; any other gets the clone inside it.
    pub fn pick_folder(&mut self, picked: PathBuf) {
        self.folder = if LocalGit::configured_clone(&self.repo, &picked).is_ok() {
            picked
        } else {
            picked.join(self.repo.repo.name())
        };
    }

    pub fn start(&mut self) -> Option<CloneJob> {
        if self.state == CloneOfferState::Cloning {
            return None;
        }
        self.state = CloneOfferState::Cloning;
        Some(CloneJob {
            repo: self.repo.clone(),
            folders: self.folders.clone(),
            folder: self.folder.clone(),
        })
    }

    pub fn failed(&mut self, reason: String) {
        self.state = CloneOfferState::Failed(reason);
    }
}

/// Blocks on the network; the app runs it off the main thread.
pub struct CloneJob {
    repo: HostedRepo,
    folders: AppFolders,
    folder: PathBuf,
}

impl CloneJob {
    pub fn run(&self, cloner: &dyn ClonePort) -> anyhow::Result<()> {
        if LocalGit::configured_clone(&self.repo, &self.folder).is_err() {
            cloner.clone_repo(&self.repo.repo, &self.folder)?;
        }
        let mut settings = Settings::load(&self.folders)?;
        let row = settings.add_clone();
        settings.set_clone_repo(row, self.repo.to_string());
        settings.set_clone_folder(row, self.folder.clone());
        match settings.save()? {
            SaveOutcome::Written(_) | SaveOutcome::NothingChanged => Ok(()),
            SaveOutcome::Refused(problems) => anyhow::bail!(
                "cloned, but Settings did not save it: {}",
                problems
                    .iter()
                    .map(SettingProblem::message)
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
        }
    }
}
