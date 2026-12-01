//! Moving a local review to the PR opened from its branch: a hand-over of its findings and state to the
//! PR's. The PR's files are saved first and only then do the local tours, findings, state file and
//! snapshot ref go, so a crash between the two carries again instead of losing work.

use crate::viewer::carried::MovedReview;
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::app_folders::AppFolders;
use crate::code_source::CodeSource;
use crate::file_path::FilePath;
use crate::findings::{Finding, FindingsFile};
use crate::local_work_tree::LocalWorkTree;
use crate::make_basic_tour::make_basic_tour;
use crate::pull_request::{ChangeTips, PullRequestUrl, Sha};
use crate::repin::repin;
use crate::review_subject::{LocalChangeSet, ReviewSubject, WorkTreeRoot};
use crate::tour::{Tour, ToursOnDisk};

use super::carried::{CarriedReads, ReadCarrier};
use super::finding_follow::follow_findings;
use super::move_offer::MoveOffer;
use super::ports::ChangeTipsPort;
use super::review_state::{RepinRecord, ReviewState, ReviewStateFile};

/// Finds the code source that reads the PR's commits, fetching what is missing.
pub type PickPullCodeSource =
    Arc<dyn Fn(&PullRequestUrl, &ChangeTips) -> anyhow::Result<Box<dyn CodeSource>> + Send + Sync>;

/// Deletes a local review's tours, state file and snapshot ref.
pub type DropLocalReview =
    Arc<dyn Fn(&LocalChangeSet, &AppFolders) -> anyhow::Result<()> + Send + Sync>;

/// The move of one local review to a PR, as the app runs it.
pub struct PrMover {
    pub folders: AppFolders,
    pub change_set: LocalChangeSet,
    pub pick_code_source: PickPullCodeSource,
    pub drop_local_review: DropLocalReview,
}

impl PrMover {
    /// Blocks on git and on the host; the app runs it off the main thread. Nothing is posted: the open
    /// comments become drafts the reviewer sends or drops.
    pub fn run(&self, offer: &MoveOffer, host: &dyn ChangeTipsPort) -> anyhow::Result<()> {
        self.carry(offer, host)?;
        self.forget_local()
    }

    /// Everything of the local review that the PR's review takes, saved in the PR's findings and state
    /// files. The local review is not touched, so a crash after this and before `forget_local` carries
    /// again.
    pub fn carry(&self, offer: &MoveOffer, host: &dyn ChangeTipsPort) -> anyhow::Result<()> {
        let pr = ReviewSubject::from(offer.pr.clone());
        self.have_a_tour_of(offer, &pr, host)?;
        let pr_tour = Tour::load_of(&Tour::shown_path_for(&self.folders, &pr), &pr)?;
        let source = (self.pick_code_source)(&offer.pr, &pr_tour.pin().pinned_tips())?;
        let local = LocalReviewOnDisk::read(&self.folders, &self.change_set)?;
        let moved_findings =
            self.hand_over_findings(&pr, local.findings, &pr_tour, source.as_ref())?;
        let moved = Self::worked_out(
            &pr_tour,
            local.tour,
            local.state,
            &moved_findings,
            source.as_ref(),
        )?;
        let clone = self.change_set.folder();
        let mut kept = Ok(());
        // The refs are made under the state file's lock, so a `let_go_of_unread_snapshots` of the PR's
        // review never sees the record without the refs, or the refs without the record.
        ReviewStateFile::for_subject(&self.folders, &pr).update(|state| {
            kept = LocalWorkTree::at(clone.clone())
                .keep_read_heads(&offer.pr, &moved.heads_before_the_pr());
            state.take_moved_review(&moved);
            state.keep_read_heads_in(clone.as_path());
        })?;
        Ok(kept?)
    }

    /// Only once the PR's state is saved: a crash before this carries again.
    pub fn forget_local(&self) -> anyhow::Result<()> {
        (self.drop_local_review)(&self.change_set, &self.folders)
    }

    /// The PR may have no tour yet, as when it was opened a moment ago from another machine.
    fn have_a_tour_of(
        &self,
        offer: &MoveOffer,
        pr: &ReviewSubject,
        host: &dyn ChangeTipsPort,
    ) -> anyhow::Result<()> {
        if ToursOnDisk::of(&self.folders, pr) != ToursOnDisk::None {
            return Ok(());
        }
        let tips = host.pull_request_tips(&offer.pr)?;
        let source = (self.pick_code_source)(&offer.pr, &tips)?;
        make_basic_tour(&self.folders, pr, source.as_ref(), &tips, &offer.title)?;
        Ok(())
    }

    /// The local review's findings join the PR's, followed to the commits the PR's findings file is
    /// pinned to, else to the PR tour's. A finding whose id the PR's file holds already stays out, so a
    /// move that carries again adds none twice. Returns the local findings as they now read.
    fn hand_over_findings(
        &self,
        pr: &ReviewSubject,
        local: Option<FindingsFile>,
        pr_tour: &Tour,
        source: &dyn CodeSource,
    ) -> anyhow::Result<Vec<Finding>> {
        let Some(mut moved) = local else {
            return Ok(Vec::new());
        };
        let theirs = FindingsFile::read_of(&self.folders, pr)?;
        let to = match &theirs {
            Some(theirs) if theirs.pin.is_pinned() => theirs.pin.pinned_tips(),
            _ => pr_tour.pin().pinned_tips(),
        };
        if moved.pin.is_pinned() {
            follow_findings(&mut moved, pr, source, &to.base_branch_tip, &to.head);
        } else {
            moved.pin.pin_to(pr, &to.base_branch_tip, &to.head);
        }
        let carried = moved.findings.clone();
        let file = match theirs {
            Some(mut theirs) => {
                for finding in moved.findings {
                    if !theirs.findings.iter().any(|their| their.id == finding.id) {
                        theirs.findings.push(finding);
                    }
                }
                theirs
            }
            None => moved,
        };
        file.save(&Tour::findings_path_for(&self.folders, pr))?;
        Ok(carried)
    }

    /// The local review's ticks carried by the re-pin rule from its tour's pin to the PR's, its open
    /// threads as drafts at the PR's head, and what the reviewer decided of its findings. With no tour
    /// there is nothing its ticks were read in, so none carry.
    fn worked_out(
        pr_tour: &Tour,
        local_tour: Option<Tour>,
        mut local_state: ReviewState,
        moved_findings: &[Finding],
        source: &dyn CodeSource,
    ) -> anyhow::Result<MovedReview> {
        let to = pr_tour.pin().pinned_tips();
        let reads = match local_tour {
            Some(local_tour) => Self::reads_carried(pr_tour, local_tour, &mut local_state, source)?,
            None => CarriedTicks::default(),
        };
        let mut finding_decisions = local_state.finding_decisions().clone();
        finding_decisions.follow(moved_findings);
        Ok(MovedReview {
            head: to.head.clone(),
            file_ticks: reads.file_ticks,
            file_read_before: reads.file_read_before,
            steps: reads.steps,
            comments: local_state.local_threads().moved_to(source, &to.head),
            finding_decisions,
        })
    }

    fn reads_carried(
        pr_tour: &Tour,
        mut local_tour: Tour,
        local_state: &mut ReviewState,
        source: &dyn CodeSource,
    ) -> anyhow::Result<CarriedTicks> {
        let to = pr_tour.pin().pinned_tips();
        let from = local_tour.pin().pinned_tips();
        let repinned = repin(&mut local_tour, source, &to.base_branch_tip, &to.head)?;
        local_state.record_repin(
            RepinRecord::new(
                &from.base_branch_tip,
                &from.head,
                &to.base_branch_tip,
                &to.head,
                &repinned,
            ),
            &repinned,
        );
        let files = pr_tour.pin().cut(source)?;
        let in_the_pr = |path: &FilePath| files.iter().any(|file| file.path == *path);
        let (mut kept, mut changed) = local_state.file_reads_after_repin();
        let (steps_kept, steps_changed) =
            local_state.step_reads_as_file_reads_after_repin(&repinned);
        kept.extend(steps_kept);
        changed.extend(steps_changed);
        // A file whose code is the same is read at the PR's head from here on, so its tick never needs
        // the snapshot, which nothing keeps once the local review is gone.
        let file_ticks: BTreeMap<FilePath, Sha> = kept
            .into_keys()
            .filter(|path| in_the_pr(path))
            .map(|path| (path, to.head.clone()))
            .collect();
        let file_read_before: BTreeMap<FilePath, Sha> = changed
            .into_iter()
            .filter(|(path, _)| in_the_pr(path))
            .collect();
        Ok(match pr_tour {
            Tour::Basic(_) => CarriedTicks {
                file_ticks,
                file_read_before,
                steps: CarriedReads::default(),
            },
            Tour::Guided(guided) => {
                let reads: BTreeMap<FilePath, Sha> =
                    file_ticks.into_iter().chain(file_read_before).collect();
                let heads = reads.values().cloned().collect();
                CarriedTicks {
                    steps: ReadCarrier::of(guided, &files, &heads, source)?.carry(&reads),
                    ..CarriedTicks::default()
                }
            }
        })
    }
}

/// What a local review has on disk, any part of it missing: a review whose tour is gone may still
/// hold findings and threads worth moving.
struct LocalReviewOnDisk {
    tour: Option<Tour>,
    state: ReviewState,
    findings: Option<FindingsFile>,
}

impl LocalReviewOnDisk {
    fn read(folders: &AppFolders, change_set: &LocalChangeSet) -> anyhow::Result<Self> {
        let local = ReviewSubject::from(change_set.clone());
        let tour = match ToursOnDisk::of(folders, &local) {
            ToursOnDisk::None => None,
            ToursOnDisk::Basic | ToursOnDisk::Guided | ToursOnDisk::BasicWithGuided => Some(
                Tour::load_of(&Tour::shown_path_for(folders, &local), &local)?,
            ),
        };
        Ok(Self {
            tour,
            state: ReviewStateFile::for_subject(folders, &local).load()?,
            findings: FindingsFile::read_of(folders, &local)?,
        })
    }
}

/// The ticks of a local review as the PR's review takes them.
#[derive(Default)]
struct CarriedTicks {
    file_ticks: BTreeMap<FilePath, Sha>,
    file_read_before: BTreeMap<FilePath, Sha>,
    steps: CarriedReads,
}

/// Deletes the refs that keep the snapshots a moved local review was read at, of those the PR's review
/// no longer reads a file or step at, so `git gc` takes them. Forgets the clone once none is kept.
pub fn let_go_of_unread_snapshots(folders: &AppFolders, pr: &PullRequestUrl) -> anyhow::Result<()> {
    let mut outcome = Ok(());
    ReviewStateFile::for_subject(folders, &ReviewSubject::from(pr.clone())).update_if(|state| {
        let Some(clone) = state.read_heads_kept_in() else {
            return false;
        };
        let still_kept = WorkTreeRoot::new(clone.to_path_buf()).and_then(|clone| {
            Ok(LocalWorkTree::at(clone).let_go_of_read_heads(pr, &state.read_heads())?)
        });
        match still_kept {
            Ok(0) => {
                state.read_heads_kept_nowhere();
                true
            }
            Ok(_) => false,
            Err(error) => {
                outcome = Err(error);
                false
            }
        }
    })?;
    outcome
}
