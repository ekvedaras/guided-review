use std::collections::BTreeSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use anyhow::{Context, bail};

use crate::app_folders::AppFolders;
use crate::code_folders::code_folders;
use crate::code_source::{BlobInfo, CodeSource, FileDiff, parse_unified_diff};
use crate::config::Config;
use crate::file_path::FilePath;
use crate::local_work_tree::{LocalWorkTree, OnDisk};
use crate::pull_request::{ChangeTips, HostedRepo, PullRequestUrl, Sha};
use crate::review_subject::{LocalChangeSet, WorkTreeRoot};

/// Why a folder set as a repo's clone cannot be used as one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloneProblem {
    FolderGone,
    NoRemoteOfRepo,
}

impl fmt::Display for CloneProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::FolderGone => "that folder is gone",
            Self::NoRemoteOfRepo => "no remote there points at that repo",
        })
    }
}

/// Reads git objects only, never the working tree, so uncommitted work never leaks into a tour.
pub struct LocalGit {
    repo: PathBuf,
    working_tree_rule: WorkingTreeRule,
}

/// What it takes for the checked-out files to be "at" a head.
enum WorkingTreeRule {
    /// A PR's head: that commit is checked out and nothing tracked has changed.
    PinnedHeadCheckedOut,
    /// A local review's snapshot: the files, untracked ones included, make the snapshot's tree.
    SameTreeAs(LocalWorkTree),
}

impl LocalGit {
    fn pr_clone(folder: &Path) -> Self {
        Self {
            repo: folder.to_path_buf(),
            working_tree_rule: WorkingTreeRule::PinnedHeadCheckedOut,
        }
    }

    /// Reads a local change set's working tree, which has no PR and so needs no repo name.
    pub fn at_worktree(root: &WorkTreeRoot) -> Self {
        Self {
            repo: root.as_path().to_path_buf(),
            working_tree_rule: WorkingTreeRule::SameTreeAs(LocalWorkTree::at(root.clone())),
        }
    }

    pub fn find(repo: &HostedRepo, current_dir: &Path) -> anyhow::Result<Option<Self>> {
        let current = Self::pr_clone(current_dir);
        if current.is_clone_of(repo) {
            return Ok(Some(current));
        }
        let folders = AppFolders::running()?;
        let config = Config::load_from(&folders)?;
        let Some(configured) = config.clone_of(repo) else {
            return Ok(Self::where_code_is_kept(repo, &config, folders.home()));
        };
        match Self::configured_clone(repo, &configured) {
            Ok(clone) => Ok(Some(clone)),
            Err(problem) => bail!(
                "config.toml says {} is a clone of {repo}, but {problem}",
                configured.display()
            ),
        }
    }

    /// A clone the config does not name, in a folder of the repo's name where the reviewer keeps their code.
    pub fn where_code_is_kept(repo: &HostedRepo, config: &Config, home: &Path) -> Option<Self> {
        code_folders(config, home, repo)
            .into_iter()
            .chain([home.to_path_buf()])
            .find_map(|folder| Self::configured_clone(repo, &folder.join(repo.repo.name())).ok())
    }

    /// The rule a folder set as the clone of `repo` must pass, both when a PR opens and when Settings saves.
    pub fn configured_clone(repo: &HostedRepo, folder: &Path) -> Result<Self, CloneProblem> {
        if !folder.is_dir() {
            return Err(CloneProblem::FolderGone);
        }
        let clone = Self::pr_clone(folder);
        if !clone.is_clone_of(repo) {
            return Err(CloneProblem::NoRemoteOfRepo);
        }
        Ok(clone)
    }

    /// The repo the folder's `origin` remote points at, on any code host the app reads.
    pub fn origin_of(folder: &Path) -> Option<HostedRepo> {
        let clone = Self::pr_clone(folder);
        let url = clone.git(&["config", "--get", "remote.origin.url"]).ok()?;
        HostedRepo::of_remote(url.trim())
    }

    pub fn root(&self) -> &Path {
        &self.repo
    }

    /// Fetches what is missing into `refs/guided-review/<n>` only; branches and files stay as they are.
    pub fn fetch_missing_commits(
        &self,
        pr: &PullRequestUrl,
        tips: &ChangeTips,
    ) -> anyhow::Result<()> {
        if !self.has_commit(&tips.head) {
            let pull_ref = format!("+{}:refs/guided-review/{}", pr.head_ref(), pr.number);
            self.fetch(&pr.hosted_repo(), &pull_ref)?;
        }
        if !self.has_commit(&tips.base_branch_tip) {
            self.fetch(&pr.hosted_repo(), tips.base_branch_tip.as_str())?;
        }
        for sha in [&tips.base_branch_tip, &tips.head] {
            if !self.has_commit(sha) {
                bail!(
                    "commit {sha} is not in the clone at {}",
                    self.repo.display()
                );
            }
        }
        Ok(())
    }

    /// True when both commits of `tips` are in the clone, so reading them needs no fetch.
    pub fn holds(&self, tips: &ChangeTips) -> bool {
        self.has_commit(&tips.base_branch_tip) && self.has_commit(&tips.head)
    }

    fn has_commit(&self, sha: &Sha) -> bool {
        self.git(&["cat-file", "-e", &format!("{sha}^{{commit}}")])
            .is_ok()
    }

    fn fetch(&self, repo: &HostedRepo, what: &str) -> anyhow::Result<()> {
        let remote = self
            .remote_names_pointing_at(repo)
            .into_iter()
            .next()
            .with_context(|| format!("no remote of {} points at {repo}", self.repo.display()))?;
        self.git(&[
            "-c",
            "gc.auto=0",
            "fetch",
            "--quiet",
            "--no-tags",
            "--no-recurse-submodules",
            &remote,
            what,
        ])
        .map(drop)
    }

    fn is_clone_of(&self, repo: &HostedRepo) -> bool {
        !self.remote_names_pointing_at(repo).is_empty()
    }

    fn remote_names_pointing_at(&self, repo: &HostedRepo) -> Vec<String> {
        let Ok(remotes) = self.git(&["config", "--get-regexp", r"^remote\..*\.url$"]) else {
            return Vec::new();
        };
        remotes
            .lines()
            .filter_map(|line| line.split_once(' '))
            .filter(|(_, url)| {
                HostedRepo::of_remote(url.trim()).is_some_and(|remote| remote == *repo)
            })
            .filter_map(|(key, _)| key.strip_prefix("remote")?.strip_suffix(".url"))
            .map(|name| name.trim_start_matches('.').to_owned())
            .collect()
    }

    fn git(&self, args: &[&str]) -> anyhow::Result<String> {
        Ok(String::from_utf8_lossy(&self.git_bytes(args)?).into_owned())
    }

    fn git_bytes(&self, args: &[&str]) -> anyhow::Result<Vec<u8>> {
        let output = Command::new("git")
            .arg("-C")
            .arg(&self.repo)
            .args(args)
            .output()
            .context("could not run git")?;
        if !output.status.success() {
            bail!(
                "git {} failed: {}",
                args.join(" "),
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        Ok(output.stdout)
    }
}

impl LocalGit {
    /// `paths` limits the diff to those files, by their literal names; none means every file.
    fn diff_limited(
        &self,
        base: &Sha,
        head: &Sha,
        paths: &[&str],
    ) -> anyhow::Result<Vec<FileDiff>> {
        let mut args = vec![
            "-c",
            "core.quotePath=false",
            "--literal-pathspecs",
            "diff",
            "-U0",
            "-M",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            base.as_str(),
            head.as_str(),
        ];
        if !paths.is_empty() {
            args.push("--");
            args.extend_from_slice(paths);
        }
        parse_unified_diff(&self.git(&args)?)
    }
}

impl CodeSource for LocalGit {
    fn local_clone(&self) -> Option<&Path> {
        Some(&self.repo)
    }

    fn file_at(&self, sha: &Sha, path: &FilePath) -> anyhow::Result<String> {
        self.git(&["show", &format!("{sha}:{path}")])
    }

    fn blob_at(&self, sha: &Sha, path: &FilePath) -> anyhow::Result<Arc<[u8]>> {
        Ok(self.git_bytes(&["show", &format!("{sha}:{path}")])?.into())
    }

    fn blob_info_at(&self, sha: &Sha, path: &FilePath) -> anyhow::Result<BlobInfo> {
        let listed = self.git(&[
            "ls-tree",
            "-l",
            "--full-tree",
            sha.as_str(),
            "--",
            path.as_str(),
        ])?;
        let mut fields = listed.split_whitespace();
        let (id, size) = (fields.nth(2), fields.next());
        match (id, size.and_then(|size| size.parse().ok())) {
            (Some(id), Some(size)) => Ok(BlobInfo {
                id: id.to_owned(),
                size,
            }),
            _ => bail!("{path} is not a file at {sha}"),
        }
    }

    fn diff(&self, base: &Sha, head: &Sha) -> anyhow::Result<Vec<FileDiff>> {
        self.diff_limited(base, head, &[])
    }

    fn diff_of_files(
        &self,
        base: &Sha,
        head: &Sha,
        paths: &BTreeSet<&FilePath>,
    ) -> anyhow::Result<Vec<FileDiff>> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let paths: Vec<&str> = paths.iter().map(|path| path.as_str()).collect();
        self.diff_limited(base, head, &paths)
    }

    fn merge_base(&self, a: &Sha, b: &Sha) -> anyhow::Result<Sha> {
        Ok(Sha::new(&self.git(&[
            "merge-base",
            a.as_str(),
            b.as_str(),
        ])?))
    }

    fn working_tree_is_at(&self, head: &Sha) -> bool {
        if let WorkingTreeRule::SameTreeAs(work_tree) = &self.working_tree_rule {
            return work_tree.working_tree_matches(head);
        }
        let checked_out = self.git(&["rev-parse", "HEAD"]).map(|sha| Sha::new(&sha));
        let uncommitted = self.git(&["status", "--porcelain", "--untracked-files=no"]);
        checked_out.is_ok_and(|sha| sha == *head)
            && uncommitted.is_ok_and(|status| status.is_empty())
    }

    fn change_set_on_disk(
        &self,
        change_set: &LocalChangeSet,
        snapshot: &Sha,
    ) -> anyhow::Result<OnDisk> {
        match &self.working_tree_rule {
            WorkingTreeRule::SameTreeAs(work_tree) => Ok(work_tree.on_disk(change_set, snapshot)?),
            WorkingTreeRule::PinnedHeadCheckedOut => {
                bail!("the clone of a PR has no local change set")
            }
        }
    }
}
