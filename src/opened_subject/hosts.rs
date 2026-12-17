//! The adapter of each code host the app reads: the one place a `HostSite` becomes the adapter that
//! talks to it. A PR's link names its host, and a local change set's origin names the host its
//! branch's PR would be on.

use std::sync::Arc;

use crate::github::GitHub;
use crate::pull_request::{HostSite, HostedRepo, PullRequestUrl};
use crate::review_subject::{BranchName, LocalChangeSet, ReviewSubject};
use crate::viewer::{
    CodeHost, HostError, HostPicturePort, NoHost, PullOfBranch, PullsOfBranchPort,
    RelevantPullRequest, RelevantPullRequests, RelevantPullRequestsPort,
};

pub fn adapter_of(host: HostSite) -> Arc<dyn CodeHost> {
    match host {
        HostSite::GitHub => Arc::new(GitHub::from_env()),
    }
}

/// The code host a review talks to: a PR's, or a local review's `NoHost`.
pub fn host_of(subject: &ReviewSubject) -> Arc<dyn CodeHost> {
    match subject {
        ReviewSubject::PullRequest(pr) => adapter_of(pr.host),
        ReviewSubject::Local(change_set) => Arc::new(local_host(change_set)),
    }
}

/// A local review asks a host only for the PR of its branch, on the host its origin is on. With no
/// origin on a host the app reads it asks none, so it has no branch link.
fn local_host(change_set: &LocalChangeSet) -> NoHost {
    change_set.origin().map_or_else(NoHost::default, |origin| {
        NoHost::looking_up_branches_with(adapter_of(origin.host))
    })
}

/// Every code host the app reads, each through its own adapter: the switcher lists the PRs of all of
/// them, and a branch's PR or a PR's branch is looked up on the host its repo or PR is on.
pub struct EveryHost {
    github: GitHub,
}

impl EveryHost {
    pub fn from_env() -> Self {
        Self {
            github: GitHub::from_env(),
        }
    }

    fn adapter(&self, host: HostSite) -> &dyn CodeHost {
        match host {
            HostSite::GitHub => &self.github,
        }
    }

    fn pictures(&self, host: HostSite) -> &dyn HostPicturePort {
        match host {
            HostSite::GitHub => &self.github,
        }
    }

    fn host_storing(&self, url: &str) -> Option<HostSite> {
        HostSite::ALL
            .into_iter()
            .find(|host| self.pictures(*host).stores(url))
    }
}

/// A picture is fetched from the host whose store holds it, whatever host the review is on.
impl HostPicturePort for EveryHost {
    fn stores(&self, url: &str) -> bool {
        self.host_storing(url).is_some()
    }

    fn picture(&self, url: &str) -> anyhow::Result<Vec<u8>> {
        let host = self
            .host_storing(url)
            .ok_or_else(|| anyhow::anyhow!("no code host keeps {url}"))?;
        self.pictures(host).picture(url)
    }
}

impl PullsOfBranchPort for EveryHost {
    fn open_pull_of_branch(
        &self,
        repo: &HostedRepo,
        branch: &BranchName,
    ) -> Result<Option<PullOfBranch>, HostError> {
        self.adapter(repo.host).open_pull_of_branch(repo, branch)
    }

    fn pull_request_head_branch(
        &self,
        pr: &PullRequestUrl,
    ) -> Result<Option<BranchName>, HostError> {
        self.adapter(pr.host).pull_request_head_branch(pr)
    }

    fn viewer_avatar_url(&self, repo: &HostedRepo) -> Result<Option<Arc<str>>, HostError> {
        self.adapter(repo.host).viewer_avatar_url(repo)
    }
}

impl RelevantPullRequestsPort for EveryHost {
    fn relevant_pull_requests(&self) -> Result<RelevantPullRequests, HostError> {
        RelevantPullRequests::merged(
            HostSite::ALL.map(|host| self.adapter(host).relevant_pull_requests()),
        )
    }

    fn search_pull_requests(&self, words: &str) -> Result<Vec<RelevantPullRequest>, HostError> {
        RelevantPullRequest::found_on_every_host(
            HostSite::ALL.map(|host| self.adapter(host).search_pull_requests(words)),
        )
    }
}
