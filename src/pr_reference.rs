//! A pull request named by its number, as a reviewer types or pastes it into a search.

use crate::pull_request::{PullRequestUrl, RepoName};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrReference {
    /// `1234` or `#1234`: the number in whichever repo has it.
    Number(u64),
    /// `acme/shop#1234` or the PR's link.
    InRepo { repo: RepoName, number: u64 },
}

impl PrReference {
    /// `None` for words that name no PR.
    pub fn parse(typed: &str) -> Option<Self> {
        let typed = typed.trim();
        if let Ok(url) = typed.parse::<PullRequestUrl>() {
            return Some(Self::InRepo {
                repo: url.repo,
                number: url.number,
            });
        }
        let (before, number) = typed.rsplit_once('#').unwrap_or(("", typed));
        let number = number.parse().ok()?;
        if before.is_empty() {
            return Some(Self::Number(number));
        }
        let (owner, name) = before.split_once('/')?;
        let is_name = |part: &str| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        };
        (is_name(owner) && is_name(name)).then(|| Self::InRepo {
            repo: RepoName::new(owner, name),
            number,
        })
    }

    pub fn names(&self, pr: &PullRequestUrl) -> bool {
        match self {
            Self::Number(number) => pr.number == *number,
            Self::InRepo { repo, number } => pr.repo == *repo && pr.number == *number,
        }
    }
}
