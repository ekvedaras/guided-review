//! Reviews the window showed earlier in this app session, kept whole so switching back to one shows it
//! at once, with no build.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::SystemTime;

use crate::app_folders::AppFolders;
use crate::review_subject::ReviewSubject;
use crate::tour::Tour;

use super::review_state::ReviewStateFile;

/// How many reviews are kept besides the one on screen. Each holds its files' text, pieces and colours
/// in memory, a few MB for a big PR.
pub const REVIEWS_KEPT: usize = 4;

/// What the files a review is built from looked like on disk: its tours, state file, findings and the
/// config. Another process (the CLI, an agent) writes these while the review is kept; a kept review
/// whose files changed is not shown, since its memory would write the old state back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskStamp(Vec<(PathBuf, Option<(SystemTime, u64)>)>);

impl DiskStamp {
    pub fn of_review(folders: &AppFolders, subject: &ReviewSubject) -> Self {
        let paths = [
            Tour::path_for(folders, subject),
            Tour::basic_path_for(folders, subject),
            Tour::findings_path_for(folders, subject),
            ReviewStateFile::for_subject(folders, subject)
                .path()
                .to_path_buf(),
            folders.config_file(),
            folders.summary_file(),
        ];
        Self(
            paths
                .into_iter()
                .map(|path| {
                    let seen = std::fs::metadata(&path)
                        .ok()
                        .and_then(|meta| Some((meta.modified().ok()?, meta.len())));
                    (path, seen)
                })
                .collect(),
        )
    }
}

/// The kept reviews, the one left last at the back. `T` is whatever the app keeps of a review.
pub struct KeptReviews<T> {
    kept: VecDeque<Kept<T>>,
}

struct Kept<T> {
    subject: ReviewSubject,
    stamp: DiskStamp,
    review: T,
}

impl<T> Default for KeptReviews<T> {
    fn default() -> Self {
        Self {
            kept: VecDeque::new(),
        }
    }
}

impl<T> KeptReviews<T> {
    /// `stamp` is taken once the review left the screen and saved what was typed.
    pub fn keep(&mut self, subject: ReviewSubject, stamp: DiskStamp, review: T) {
        self.forget(&subject);
        self.kept.push_back(Kept {
            subject,
            stamp,
            review,
        });
        while self.kept.len() > REVIEWS_KEPT {
            self.kept.pop_front();
        }
    }

    /// The kept review of `subject`, once, when nothing it was built from changed on disk since it was
    /// kept. One that changed is let go: the caller builds the review afresh.
    pub fn take(&mut self, subject: &ReviewSubject, stamp_now: &DiskStamp) -> Option<T> {
        let at = self.kept.iter().position(|kept| &kept.subject == subject)?;
        let kept = self.kept.remove(at)?;
        (kept.stamp == *stamp_now).then_some(kept.review)
    }

    /// Lets the review of `subject` go, as when a command changes its files or it is dropped.
    pub fn forget(&mut self, subject: &ReviewSubject) {
        self.kept.retain(|kept| &kept.subject != subject);
    }

    pub fn holds(&self, subject: &ReviewSubject) -> bool {
        self.kept.iter().any(|kept| &kept.subject == subject)
    }
}
