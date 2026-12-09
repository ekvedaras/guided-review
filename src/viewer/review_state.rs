use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::app_folders::{AppFolders, remove_if_there};
use crate::file_path::FilePath;
use crate::findings::{Finding, FindingId};
use crate::pieces::PieceId;
use crate::pull_request::{HostedRepo, PullRequestUrl, Sha};
use crate::repin::{Repin, RepinStatus};
use crate::review_subject::{LOCAL_FILES_FOLDER, ReviewSubject};
use crate::timestamp::UtcTimestamp;
use crate::tour::Tour;

use super::carried::CarriedReads;
use super::carried::MovedReview;
use super::comments::{CommentDraft, CommentPlace, QueuedComment};
use super::finding_decisions::{Fate, FindingDecisions};
use super::finding_threads::{FindingThreads, NoQuestion, WhyAuthor, WhyReply};
use super::fix_requests::{FixReply, FixRequests, NoFixQuestion, NoFixRequest};
use super::hand_offs::{AgentReplied, AgentReplyRefused, HandOffId, HandOffs};
use super::kept_values::{KeptEntries, KeptSection};
use super::local_threads::LocalThreads;
use super::ports::Viewed;
use super::review_thread::ThreadId;
use super::screen::ReadSubject;
use super::written_on::WrittenOn;
use crate::tour::StepId;

fn no_finding_decisions(section: &KeptSection<FindingDecisions>) -> bool {
    section.skips_when(FindingDecisions::is_empty)
}

fn no_fix_requests(section: &KeptSection<FixRequests>) -> bool {
    section.skips_when(FixRequests::is_empty)
}

fn no_finding_threads(section: &KeptSection<FindingThreads>) -> bool {
    section.skips_when(FindingThreads::is_empty)
}

fn not_done(section: &KeptSection<Option<ReadTick>>) -> bool {
    section.skips_when(Option::is_none)
}

fn no_section_reads(section: &KeptSection<BTreeMap<StepId, BTreeMap<FilePath, ReadTick>>>) -> bool {
    section.skips_when(BTreeMap::is_empty)
}

fn no_written_on(section: &KeptSection<WrittenOn>) -> bool {
    section.skips_when(WrittenOn::is_empty)
}

fn no_local_threads(section: &KeptSection<LocalThreads>) -> bool {
    section.skips_when(LocalThreads::is_empty)
}

/// PR links in the state file stay the strings an earlier build wrote.
mod pull_request_links {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use crate::pull_request::PullRequestUrl;

    pub fn serialize<S: Serializer>(prs: &[PullRequestUrl], to: S) -> Result<S::Ok, S::Error> {
        prs.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        from: D,
    ) -> Result<Vec<PullRequestUrl>, D::Error> {
        Vec::<String>::deserialize(from)?
            .iter()
            .map(|link| link.parse().map_err(serde::de::Error::custom))
            .collect()
    }
}

/// What the viewer remembers about one PR, apart from the tour: everything that is the reviewer's,
/// not the tour writer's. Every section defaults to empty, so a file written before a section
/// existed still loads.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ReviewState {
    #[serde(flatten)]
    viewer: ViewerSections,
    #[serde(flatten)]
    typed: TypedText,
    /// The key of the local review the file belongs to. Its path holds only a short hash of the folder, so
    /// the key is what tells a file of another review that landed on the same path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    subject: Option<String>,
    #[serde(default)]
    last_repin: KeptSection<Option<RepinRecord>>,
    /// The folder the PR was last opened from, so a switch back to it finds the same clone.
    #[serde(default)]
    opened_from: Option<PathBuf>,
    /// The PRs whose offer to move this local review to them was declined, written as their links.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        with = "pull_request_links"
    )]
    declined_moves: Vec<PullRequestUrl>,
    /// A local review's threads, written only through `LocalThreadStore`, never with the viewer's sections.
    #[serde(default, skip_serializing_if = "no_local_threads")]
    local_threads: KeptSection<LocalThreads>,
    /// The clone whose refs keep the snapshots a moved local review was read at, while this review
    /// still reads a file or step at one of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    read_heads_kept_in: Option<PathBuf>,
    /// Sections this build does not know, written by a newer one. Kept so saving does not drop them.
    #[serde(flatten)]
    unknown_sections: serde_json::Map<String, serde_json::Value>,
}

/// The sections the viewer owns and writes back whole, with `typed` beside it (serde cannot
/// flatten one flattened struct into another); the re-pin record is written by
/// others, so a save of these never touches them.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct ViewerSections {
    #[serde(default)]
    read_ticks: KeptSection<BTreeMap<StepId, ReadTick>>,
    /// Per file, whether the host said viewed at the last sync. A pull reacts to changes against it.
    #[serde(default, rename = "viewed_on_github")]
    viewed_on_host: KeptSection<BTreeMap<FilePath, Viewed>>,
    /// Viewed changes the host has not taken yet, newest wish per file.
    #[serde(default)]
    unsent_viewed: KeptSection<BTreeMap<FilePath, Viewed>>,
    /// When viewed marks started to wait for the host, in seconds since the epoch, so a restart keeps it.
    #[serde(default)]
    viewed_waiting_since: KeptSection<Option<u64>>,
    /// Ticks a re-pin took away; the step was read at that head, so it can show what changed since.
    #[serde(default)]
    read_before: KeptSection<BTreeMap<StepId, ReadTick>>,
    /// File boxes of a step the reviewer marked read one by one, at the head they read them at.
    #[serde(default, skip_serializing_if = "no_section_reads")]
    section_reads: KeptSection<BTreeMap<StepId, BTreeMap<FilePath, ReadTick>>>,
    /// A basic tour's read ticks, per file, apart from the steps' so one never reads as the other.
    #[serde(default)]
    file_read_ticks: KeptSection<BTreeMap<FilePath, ReadTick>>,
    /// What a re-pin took from the file ticks, as `read_before` does for steps.
    #[serde(default)]
    file_read_before: KeptSection<BTreeMap<FilePath, ReadTick>>,
    /// After a re-pin the host's viewed state is taken as it is, so its "not viewed" for files
    /// the new commits touched is not read as the reviewer unticking.
    #[serde(default, rename = "github_baseline_due")]
    host_baseline_due: KeptSection<bool>,
    /// A review agent was started and has not said findings-done since, so an idle one found
    /// again later has stopped without its findings, whatever an earlier run left in the file.
    #[serde(default)]
    ai_run_open: KeptSection<bool>,
    /// What the reviewer did with the findings of an AI review.
    #[serde(default, skip_serializing_if = "no_finding_decisions")]
    finding_decisions: KeptSection<FindingDecisions>,
    /// The findings sent to the tour agent to fix, and where each fix is.
    #[serde(default, skip_serializing_if = "no_fix_requests")]
    fix_requests: KeptSection<FixRequests>,
    /// Ask why: the threads under findings, with the review agent's answers.
    #[serde(default, skip_serializing_if = "no_finding_threads")]
    finding_threads: KeptSection<FindingThreads>,
    /// Comments the host did not take, oldest first.
    #[serde(default)]
    comment_queue: KeptSection<KeptEntries<QueuedComment>>,
    /// The PR's body at the last pull, so the summary shows it before the host answers.
    #[serde(default)]
    pr_description: KeptSection<String>,
    /// The comments sent with Comment and ask agent and where each is with the tour agent.
    #[serde(default)]
    hand_offs: KeptSection<HandOffs>,
    /// The step each thread the reviewer started was written on, so it stays there.
    #[serde(default, skip_serializing_if = "no_written_on")]
    threads_written_on: KeptSection<WrittenOn>,
    /// The head the reviewer marked the review done at, with no new review sent. New commits move
    /// the head on, so the mark then says nothing.
    #[serde(default, skip_serializing_if = "not_done")]
    done_at: KeptSection<Option<ReadTick>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadTick {
    /// The head the step was read at; after new commits it tells what changed since.
    pub head: Sha,
}

/// What the last re-pin (or re-pins, until a Refresh) did, from the head the tour was read at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepinRecord {
    pub from_base: Sha,
    pub from_head: Sha,
    pub to_base: Sha,
    pub to_head: Sha,
    /// Pieces at `to_head`, by id.
    #[serde(deserialize_with = "statuses_of_readable_ids")]
    pub pieces: BTreeMap<PieceId, RepinStatus>,
    /// By old id: a gone hunk's ordinal may belong to another hunk now.
    #[serde(deserialize_with = "readable_gone_ids")]
    pub gone_by_step: BTreeMap<StepId, BTreeSet<PieceId>>,
}

impl RepinRecord {
    /// How many pieces at `to_head` are new or changed, of how many there are.
    pub fn new_or_changed_of_all(&self) -> (usize, usize) {
        let new_or_changed = self
            .pieces
            .values()
            .filter(|status| matches!(status, RepinStatus::New | RepinStatus::Changed))
            .count();
        (new_or_changed, self.pieces.len())
    }

    pub fn new(
        from_base: &Sha,
        from_head: &Sha,
        to_base: &Sha,
        to_head: &Sha,
        repin: &Repin,
    ) -> Self {
        Self {
            from_base: from_base.clone(),
            from_head: from_head.clone(),
            to_base: to_base.clone(),
            to_head: to_head.clone(),
            pieces: repin
                .pieces
                .iter()
                .filter(|piece| piece.status != RepinStatus::Gone)
                .map(|piece| (piece.id.clone(), piece.status))
                .collect(),
            gone_by_step: repin
                .steps
                .iter()
                .map(|step| {
                    let gone = step
                        .pieces
                        .iter()
                        .filter(|piece| piece.status == RepinStatus::Gone)
                        .map(|piece| piece.id.clone())
                        .collect();
                    (step.step.clone(), gone)
                })
                .filter(|(_, gone): &(StepId, BTreeSet<PieceId>)| !gone.is_empty())
                .collect(),
        }
    }

    pub fn status_of(&self, piece: &PieceId) -> Option<RepinStatus> {
        self.pieces
            .get(piece)
            .or_else(|| {
                self.pieces
                    .iter()
                    .find_map(|(id, status)| id.may_be(piece).then_some(status))
            })
            .copied()
    }

    /// What the re-pin did to a file as a whole: `New` when all its pieces are new, `Changed` when
    /// some are changed or new, nothing when it stayed as it was.
    pub fn status_of_file(&self, path: &FilePath) -> Option<RepinStatus> {
        let statuses: Vec<RepinStatus> = self
            .pieces
            .iter()
            .filter(|(id, _)| id.path() == path)
            .map(|(_, status)| *status)
            .collect();
        if !statuses.is_empty() && statuses.iter().all(|status| *status == RepinStatus::New) {
            Some(RepinStatus::New)
        } else if statuses
            .iter()
            .any(|status| matches!(status, RepinStatus::Changed | RepinStatus::New))
        {
            Some(RepinStatus::Changed)
        } else {
            None
        }
    }

    pub fn gone_count(&self, step: &StepId) -> usize {
        self.gone_by_step.get(step).map_or(0, BTreeSet::len)
    }

    /// Two re-pins with no Refresh between read as one, from where the first one started:
    /// what changed in the first stays changed even when the second leaves it alone.
    fn following(self, earlier: &Self) -> Self {
        let was_new_then = |id: &PieceId| earlier.pieces.get(id) == Some(&RepinStatus::New);
        let pieces = self
            .pieces
            .into_iter()
            .map(|(id, now)| {
                let status = match (earlier.pieces.get(&id), now) {
                    (Some(RepinStatus::New), _) => RepinStatus::New,
                    (Some(RepinStatus::Changed), RepinStatus::Same) => RepinStatus::Changed,
                    _ => now,
                };
                (id, status)
            })
            .collect();
        let mut gone_by_step = earlier.gone_by_step.clone();
        for (step, gone) in self.gone_by_step {
            gone_by_step
                .entry(step)
                .or_default()
                .extend(gone.into_iter().filter(|id| !was_new_then(id)));
        }
        gone_by_step.retain(|_, gone| !gone.is_empty());
        Self {
            from_base: earlier.from_base.clone(),
            from_head: earlier.from_head.clone(),
            pieces,
            gone_by_step,
            ..self
        }
    }
}

/// An id no build wrote (empty, or an absolute path) is dropped, so one bad key never makes the
/// whole state file unreadable.
fn statuses_of_readable_ids<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<PieceId, RepinStatus>, D::Error> {
    let by_text = BTreeMap::<String, RepinStatus>::deserialize(deserializer)?;
    Ok(by_text
        .into_iter()
        .filter_map(|(text, status)| Some((text.parse().ok()?, status)))
        .collect())
}

fn readable_gone_ids<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<StepId, BTreeSet<PieceId>>, D::Error> {
    let by_step = BTreeMap::<StepId, Vec<String>>::deserialize(deserializer)?;
    Ok(by_step
        .into_iter()
        .map(|(step, texts)| {
            let ids = texts.iter().filter_map(|text| text.parse().ok()).collect();
            (step, ids)
        })
        .collect())
}

impl ReviewState {
    /// What this build could not read and keeps as written: whole sections by name, and lists with
    /// how many of their entries.
    pub fn parts_not_read(&self) -> Vec<String> {
        let viewer = &self.viewer;
        let typed = &self.typed;
        let sections = [
            ("read_ticks", viewer.read_ticks.is_unread()),
            ("viewed_on_github", viewer.viewed_on_host.is_unread()),
            ("unsent_viewed", viewer.unsent_viewed.is_unread()),
            ("read_before", viewer.read_before.is_unread()),
            ("file_read_ticks", viewer.file_read_ticks.is_unread()),
            ("file_read_before", viewer.file_read_before.is_unread()),
            ("github_baseline_due", viewer.host_baseline_due.is_unread()),
            ("ai_run_open", viewer.ai_run_open.is_unread()),
            ("finding_decisions", viewer.finding_decisions.is_unread()),
            ("fix_requests", viewer.fix_requests.is_unread()),
            ("finding_threads", viewer.finding_threads.is_unread()),
            ("comment_queue", viewer.comment_queue.is_unread()),
            ("pr_description", viewer.pr_description.is_unread()),
            ("hand_offs", viewer.hand_offs.is_unread()),
            ("threads_written_on", viewer.threads_written_on.is_unread()),
            ("done_at", viewer.done_at.is_unread()),
            ("comment_drafts", typed.comment_drafts.is_unread()),
            ("reply_drafts", typed.reply_drafts.is_unread()),
            ("finish_body", typed.finish_body.is_unread()),
            ("last_repin", self.last_repin.is_unread()),
            ("local_threads", self.local_threads.is_unread()),
        ];
        let entries = [
            (
                "finding_decisions",
                viewer.finding_decisions.unread_entries(),
            ),
            ("fix_requests", viewer.fix_requests.unread_entries()),
            ("finding_threads", viewer.finding_threads.unread_entries()),
            ("comment_queue", viewer.comment_queue.unread_count()),
            ("hand_offs", viewer.hand_offs.unread_entries()),
            ("comment_drafts", typed.comment_drafts.unread_count()),
        ];
        sections
            .into_iter()
            .filter(|(_, is_unread)| *is_unread)
            .map(|(name, _)| name.to_owned())
            .chain(
                entries.into_iter().filter(|(_, count)| *count > 0).map(
                    |(name, count)| match count {
                        1 => format!("1 entry of {name}"),
                        count => format!("{count} entries of {name}"),
                    },
                ),
            )
            .collect()
    }

    /// Steps whose pieces changed or gained new ones lose their tick; it is kept as `read_before`.
    /// A file box of a step loses its read mark the same way, and keeps it otherwise.
    pub fn record_repin(&mut self, record: RepinRecord, repin: &Repin) {
        for step in repin
            .steps
            .iter()
            .filter(|step| step.has_changed_or_new_piece())
        {
            let id = step.step.clone();
            if let Some(tick) = self.viewer.read_ticks.remove(&id) {
                self.viewer.read_before.insert(id.clone(), tick);
            }
            for piece in step
                .pieces
                .iter()
                .filter(|piece| matches!(piece.status, RepinStatus::Changed | RepinStatus::New))
            {
                self.unmark_section_read(&id, piece.id.path());
            }
        }
        let touched_files: BTreeSet<&FilePath> = repin
            .pieces
            .iter()
            .filter(|piece| matches!(piece.status, RepinStatus::Changed | RepinStatus::New))
            .map(|piece| piece.id.path())
            .collect();
        for path in touched_files {
            if let Some(tick) = self.viewer.file_read_ticks.remove(path) {
                self.viewer.file_read_before.insert(path.clone(), tick);
            }
        }
        *self.last_repin = Some(match self.last_repin.take() {
            Some(earlier) if earlier.to_head == record.from_head => record.following(&earlier),
            _ => record,
        });
        *self.viewer.host_baseline_due = true;
    }

    /// The head each file of a basic tour was last read at: its tick, or the tick a re-pin took away.
    pub(super) fn file_read_heads(&self) -> BTreeMap<FilePath, Sha> {
        self.viewer
            .file_read_before
            .iter()
            .chain(self.viewer.file_read_ticks.iter())
            .map(|(path, tick)| (path.clone(), tick.head.clone()))
            .collect()
    }

    /// The hand-over of a switch to a guided tour. The basic review stayed on screen while the guided
    /// one was built, so what it holds is the reviewer's latest: ticks, viewed marks, queued
    /// comments, hand-offs, typed text and declined moves are all taken from it, and its file reads go
    /// into the steps.
    pub(super) fn take_over_from_basic(&mut self, basic: &Self, carried: &CarriedReads) {
        self.take_viewer_sections(basic);
        for pr in &basic.declined_moves {
            self.decline_move_to(pr);
        }
        self.carry_file_reads_into_steps(carried);
    }

    /// Switching to a guided tour: its steps take the reads the files had, and the file sections and
    /// the re-pin record, which only a basic tour holds, are cleared, as after a Refresh.
    pub(super) fn carry_file_reads_into_steps(&mut self, carried: &CarriedReads) {
        for (step, head) in &carried.ticked {
            self.tick(step, head);
        }
        for (step, head) in &carried.read_before {
            self.viewer
                .read_before
                .insert(step.clone(), ReadTick { head: head.clone() });
        }
        self.viewer.file_read_ticks.clear();
        self.viewer.file_read_before.clear();
        *self.last_repin = None;
        *self.viewer.host_baseline_due = true;
    }

    /// A Refresh answered what the re-pin left open, so its marks go.
    pub fn finish_refresh(&mut self) {
        *self.last_repin = None;
    }

    pub fn last_repin(&self) -> Option<&RepinRecord> {
        self.last_repin.as_ref()
    }

    pub fn read_before(&self, step: &StepId) -> Option<&ReadTick> {
        self.viewer.read_before.get(step)
    }

    pub fn host_baseline_due(&self) -> bool {
        *self.viewer.host_baseline_due
    }

    /// The host's state replaces what was seen before; only wishes it does not match yet stay queued.
    pub(super) fn take_host_baseline(
        &mut self,
        on_host: &BTreeMap<FilePath, Viewed>,
        wishes: &BTreeMap<FilePath, Viewed>,
    ) {
        *self.viewer.viewed_on_host = on_host.clone();
        *self.viewer.unsent_viewed = wishes
            .iter()
            .filter(|(path, viewed)| self.was_viewed_on_host(path) != **viewed)
            .map(|(path, viewed)| (path.clone(), *viewed))
            .collect();
        *self.viewer.host_baseline_due = false;
    }

    pub fn tick(&mut self, step: &StepId, head: &Sha) {
        self.viewer.read_before.remove(step);
        self.viewer
            .read_ticks
            .insert(step.clone(), ReadTick { head: head.clone() });
    }

    pub fn untick(&mut self, step: &StepId) {
        self.viewer.read_ticks.remove(step);
    }

    pub fn section_read_tick(&self, step: &StepId, path: &FilePath) -> Option<&ReadTick> {
        self.viewer.section_reads.get(step)?.get(path)
    }

    pub fn mark_section_read(&mut self, step: &StepId, path: &FilePath, head: &Sha) {
        self.viewer
            .section_reads
            .entry(step.clone())
            .or_default()
            .insert(path.clone(), ReadTick { head: head.clone() });
    }

    pub fn unmark_section_read(&mut self, step: &StepId, path: &FilePath) {
        if let Some(marks) = self.viewer.section_reads.get_mut(step) {
            marks.remove(path);
            if marks.is_empty() {
                self.viewer.section_reads.remove(step);
            }
        }
    }

    pub fn mark_done(&mut self, head: &Sha) {
        *self.viewer.done_at = Some(ReadTick { head: head.clone() });
    }

    pub fn is_done_at(&self, head: &Sha) -> bool {
        self.viewer
            .done_at
            .as_ref()
            .is_some_and(|done| done.head == *head)
    }

    pub fn file_read_tick(&self, path: &FilePath) -> Option<&ReadTick> {
        self.viewer.file_read_ticks.get(path)
    }

    pub fn file_read_before(&self, path: &FilePath) -> Option<&ReadTick> {
        self.viewer.file_read_before.get(path)
    }

    pub fn tick_file(&mut self, path: &FilePath, head: &Sha) {
        self.viewer.file_read_before.remove(path);
        self.viewer
            .file_read_ticks
            .insert(path.clone(), ReadTick { head: head.clone() });
    }

    pub fn untick_file(&mut self, path: &FilePath) {
        self.viewer.file_read_ticks.remove(path);
    }

    pub(super) fn is_read(&self, subject: &ReadSubject) -> bool {
        match subject {
            ReadSubject::Step(step) => self.read_tick(step).is_some(),
            ReadSubject::File(path) => self.file_read_tick(path).is_some(),
        }
    }

    pub(super) fn tick_subject(&mut self, subject: &ReadSubject, head: &Sha) {
        match subject {
            ReadSubject::Step(step) => self.tick(step, head),
            ReadSubject::File(path) => self.tick_file(path, head),
        }
    }

    pub(super) fn untick_subject(&mut self, subject: &ReadSubject) {
        match subject {
            ReadSubject::Step(step) => self.untick(step),
            ReadSubject::File(path) => self.untick_file(path),
        }
    }

    pub(super) fn was_viewed_on_host(&self, path: &FilePath) -> Viewed {
        self.viewer
            .viewed_on_host
            .get(path)
            .copied()
            .unwrap_or(Viewed::No)
    }

    pub(super) fn saw_on_host(&mut self, path: &FilePath, viewed: Viewed) {
        self.viewer.viewed_on_host.insert(path.clone(), viewed);
    }

    /// A wish that equals what the host already says needs no push, so it cancels the queued one.
    pub(super) fn want_viewed(&mut self, path: &FilePath, viewed: Viewed) {
        if self.was_viewed_on_host(path) == viewed {
            self.viewer.unsent_viewed.remove(path);
        } else {
            self.viewer.unsent_viewed.insert(path.clone(), viewed);
        }
    }

    pub(super) fn unsent_viewed(&self) -> &BTreeMap<FilePath, Viewed> {
        &self.viewer.unsent_viewed
    }

    pub(super) fn viewed_waiting_since(&self) -> Option<u64> {
        *self.viewer.viewed_waiting_since
    }

    pub(super) fn set_viewed_waiting_since(&mut self, since: Option<u64>) {
        *self.viewer.viewed_waiting_since = since;
    }

    pub(super) fn sent_viewed(&mut self, path: &FilePath, viewed: Viewed) {
        self.saw_on_host(path, viewed);
        if self.viewer.unsent_viewed.get(path) == Some(&viewed) {
            self.viewer.unsent_viewed.remove(path);
        }
    }

    /// Every snapshot of a finding kept beside the findings file (decisions, fix requests, questions) takes
    /// the place a re-pin followed it to.
    pub(super) fn follow_findings(&mut self, moved: &[Finding]) {
        self.viewer.finding_decisions.follow(moved);
        self.viewer.fix_requests.follow(moved);
        self.viewer.finding_threads.follow(moved);
    }

    pub fn ai_run_is_open(&self) -> bool {
        *self.viewer.ai_run_open
    }

    pub(super) fn ai_run_is(&mut self, open: bool) {
        *self.viewer.ai_run_open = open;
    }

    pub fn finding_decisions(&self) -> &FindingDecisions {
        &self.viewer.finding_decisions
    }

    /// A decided finding is not fixed any more: it leaves the fixes to send, and a question on it is dropped.
    pub(super) fn decide_finding(&mut self, finding: Finding, fate: Fate) {
        self.viewer.fix_requests.forget_decided(&finding.id);
        self.viewer.finding_decisions.record(finding, fate);
    }

    pub(super) fn finding_used(&mut self, finding: Finding, thread: Option<ThreadId>) {
        self.viewer.fix_requests.forget_decided(&finding.id);
        self.viewer.finding_decisions.record_used(finding, thread);
    }

    #[cfg(feature = "snapshots")]
    pub(super) fn forget_findings_used_in(&mut self, thread: &ThreadId) {
        self.viewer.finding_decisions.forget_used_in(thread);
    }

    pub(super) fn restore_finding(&mut self, id: &FindingId) -> Option<Finding> {
        self.viewer.finding_decisions.restore(id)
    }

    pub fn fix_requests(&self) -> &FixRequests {
        &self.viewer.fix_requests
    }

    pub(super) fn fix_requests_mut(&mut self) -> &mut FixRequests {
        &mut self.viewer.fix_requests
    }

    /// The tour agent's word on one finding, said on its thread. A fixed one stays open until the reviewer marks it fixed.
    pub fn fix_replied(&mut self, id: &FindingId, reply: &FixReply) -> Result<(), NoFixRequest> {
        let finding = self.viewer.fix_requests.replied(id, reply)?;
        let said = match reply {
            FixReply::Working => None,
            FixReply::Question { text } => Some(text.clone()),
            FixReply::Fixed { commit, summary } => Some(match summary {
                Some(summary) => format!("Fixed in {commit}: {summary}"),
                None => format!("Fixed in {commit}"),
            }),
            FixReply::NotFixed { reason } => Some(format!("Not fixed: {reason}")),
        };
        if let Some(said) = said {
            self.viewer
                .finding_threads
                .say(finding, WhyAuthor::TourAgent, said);
        }
        Ok(())
    }

    /// The reviewer's answer to the tour agent's question: said on the finding's thread and queued for the agent.
    pub fn fix_question_answered(
        &mut self,
        id: &FindingId,
        answer: &str,
    ) -> Result<(), NoFixQuestion> {
        let finding = self.viewer.fix_requests.answered(id, answer)?;
        self.viewer
            .finding_threads
            .say(finding, WhyAuthor::Reviewer, answer.to_owned());
        Ok(())
    }

    pub fn finding_threads(&self) -> &FindingThreads {
        &self.viewer.finding_threads
    }

    pub(super) fn finding_threads_mut(&mut self) -> &mut FindingThreads {
        &mut self.viewer.finding_threads
    }

    /// The review agent's word on a question about one finding.
    pub fn why_replied(&mut self, id: &FindingId, reply: &WhyReply) -> Result<(), NoQuestion> {
        self.viewer.finding_threads.replied(id, reply)
    }

    pub fn hand_offs(&self) -> &HandOffs {
        &self.viewer.hand_offs
    }

    pub fn hand_off_replied(
        &mut self,
        id: HandOffId,
        replied: &AgentReplied,
    ) -> Result<(), AgentReplyRefused> {
        self.viewer.hand_offs.replied(id, replied)
    }

    pub(super) fn threads_written_on(&self) -> &WrittenOn {
        &self.viewer.threads_written_on
    }

    pub(super) fn thread_written_on(&mut self, thread: ThreadId, step: StepId) {
        self.viewer.threads_written_on.record(thread, step);
    }

    pub(super) fn hand_offs_mut(&mut self) -> &mut HandOffs {
        &mut self.viewer.hand_offs
    }

    /// The file ticks after a re-pin: those that stayed, and those a re-pin took away, each with the head
    /// the file was read at.
    pub(super) fn file_reads_after_repin(
        &self,
    ) -> (BTreeMap<FilePath, Sha>, BTreeMap<FilePath, Sha>) {
        let heads = |ticks: &BTreeMap<FilePath, ReadTick>| {
            ticks
                .iter()
                .map(|(path, tick)| (path.clone(), tick.head.clone()))
                .collect()
        };
        (
            heads(&self.viewer.file_read_ticks),
            heads(&self.viewer.file_read_before),
        )
    }

    /// A guided tour's step reads after a re-pin, as file reads, so they carry by the rule file ticks
    /// carry by. A file is read only when every step showing a piece of it was read; it stays ticked
    /// when none of its pieces changed, and shows what changed since the step's read otherwise.
    pub(super) fn step_reads_as_file_reads_after_repin(
        &self,
        repin: &Repin,
    ) -> (BTreeMap<FilePath, Sha>, BTreeMap<FilePath, Sha>) {
        #[derive(Default)]
        struct FileOfSteps {
            read_at: Option<Sha>,
            has_unread_step: bool,
            has_changed_piece: bool,
        }
        let mut files: BTreeMap<&FilePath, FileOfSteps> = BTreeMap::new();
        for step in &repin.steps {
            let read_at = self
                .read_tick(&step.step)
                .or_else(|| self.read_before(&step.step))
                .map(|tick| tick.head.clone());
            for piece in step
                .pieces
                .iter()
                .filter(|piece| piece.status != RepinStatus::Gone)
            {
                let file = files.entry(piece.id.path()).or_default();
                file.has_unread_step |= read_at.is_none();
                file.has_changed_piece |=
                    matches!(piece.status, RepinStatus::Changed | RepinStatus::New);
                if file.read_at.is_none() {
                    file.read_at.clone_from(&read_at);
                }
            }
        }
        let (mut kept, mut changed) = (BTreeMap::new(), BTreeMap::new());
        for (path, file) in files {
            let Some(read_at) = file.read_at.filter(|_| !file.has_unread_step) else {
                continue;
            };
            let reads = if file.has_changed_piece {
                &mut changed
            } else {
                &mut kept
            };
            reads.insert(path.clone(), read_at);
        }
        (kept, changed)
    }

    /// The hand-over of a local review's move to this PR. The PR's review may have gone on since the
    /// move was worked out, or a first try may have saved already, so a mark the PR's state has is kept
    /// and a draft it has already is never written twice.
    pub(super) fn take_moved_review(&mut self, moved: &MovedReview) {
        for (path, head) in &moved.file_ticks {
            if !self.viewer.file_read_ticks.contains_key(path) {
                self.tick_file(path, head);
            }
        }
        keep_read_before(
            &mut self.viewer.file_read_before,
            &self.viewer.file_read_ticks,
            &moved.file_read_before,
        );
        for (step, head) in &moved.steps.ticked {
            if !self.viewer.read_ticks.contains_key(step) {
                self.tick(step, head);
            }
        }
        keep_read_before(
            &mut self.viewer.read_before,
            &self.viewer.read_ticks,
            moved
                .steps
                .read_before
                .iter()
                .map(|(step, head)| (step, head)),
        );
        for comment in &moved.comments {
            self.take_moved_comment(&comment.place, &comment.body, &moved.head);
        }
        self.viewer
            .finding_decisions
            .take_moved(&moved.finding_decisions);
    }

    fn take_moved_comment(&mut self, place: &CommentPlace, body: &str, head: &Sha) {
        self.open_draft(place.clone(), Some(head));
        let Some(draft) = self
            .typed
            .comment_drafts
            .iter_mut()
            .find(|d| &d.place == place)
        else {
            return;
        };
        if draft.body.is_empty() {
            body.clone_into(&mut draft.body);
        } else if !draft.body.contains(body) {
            draft.body = format!("{}\n\n{body}", draft.body);
        }
    }

    /// Every head a tick or a read-before mark names.
    pub(super) fn read_heads(&self) -> BTreeSet<Sha> {
        let viewer = &self.viewer;
        viewer
            .read_ticks
            .values()
            .chain(viewer.read_before.values())
            .chain(viewer.file_read_ticks.values())
            .chain(viewer.file_read_before.values())
            .map(|tick| tick.head.clone())
            .collect()
    }

    pub(super) fn read_heads_kept_in(&self) -> Option<&Path> {
        self.read_heads_kept_in.as_deref()
    }

    pub(super) fn keep_read_heads_in(&mut self, clone: &Path) {
        self.read_heads_kept_in = Some(clone.to_path_buf());
    }

    pub(super) fn read_heads_kept_nowhere(&mut self) {
        self.read_heads_kept_in = None;
    }

    pub(super) fn has_declined_move_to(&self, pr: &PullRequestUrl) -> bool {
        self.declined_moves.contains(pr)
    }

    pub(super) fn decline_move_to(&mut self, pr: &PullRequestUrl) {
        if !self.has_declined_move_to(pr) {
            self.declined_moves.push(pr.clone());
        }
    }

    pub(super) fn local_threads(&self) -> &LocalThreads {
        &self.local_threads
    }

    pub(super) fn local_threads_mut(&mut self) -> &mut LocalThreads {
        &mut self.local_threads
    }

    pub(super) fn pr_description(&self) -> &str {
        &self.viewer.pr_description
    }

    pub(super) fn saw_pr_description(&mut self, body: &str) {
        body.clone_into(&mut self.viewer.pr_description);
    }

    pub(super) fn take_viewer_sections(&mut self, from: &Self) {
        self.viewer = from.viewer.clone();
        self.typed = from.typed.clone();
    }

    pub(super) fn typed_text(&self) -> TypedText {
        self.typed.clone()
    }

    pub(super) fn take_typed_text(&mut self, typed: TypedText) {
        self.typed = typed;
    }

    pub(super) fn reply_drafts(&self) -> &BTreeMap<ThreadId, String> {
        &self.typed.reply_drafts
    }

    pub(super) fn reply_draft(&self, thread_id: &ThreadId) -> Option<&str> {
        self.typed.reply_drafts.get(thread_id).map(String::as_str)
    }

    pub(super) fn open_reply(&mut self, thread_id: &ThreadId) {
        self.typed
            .reply_drafts
            .entry(thread_id.clone())
            .or_default();
    }

    pub(super) fn write_reply(&mut self, thread_id: &ThreadId, text: &str) {
        if let Some(draft) = self.typed.reply_drafts.get_mut(thread_id) {
            text.clone_into(draft);
        }
    }

    pub(super) fn drop_reply(&mut self, thread_id: &ThreadId) {
        self.typed.reply_drafts.remove(thread_id);
    }

    pub(super) fn finish_body(&self) -> &str {
        &self.typed.finish_body
    }

    pub(super) fn write_finish_body(&mut self, text: &str) {
        text.clone_into(&mut self.typed.finish_body);
    }

    pub(super) fn comment_drafts(&self) -> &[CommentDraft] {
        &self.typed.comment_drafts
    }

    pub(super) fn comment_queue(&self) -> &[QueuedComment] {
        &self.viewer.comment_queue
    }

    pub(super) fn draft_at(&self, place: &CommentPlace) -> Option<&CommentDraft> {
        self.typed
            .comment_drafts
            .iter()
            .find(|draft| &draft.place == place)
    }

    pub(super) fn open_draft(&mut self, place: CommentPlace, head: Option<&Sha>) {
        if self.draft_at(&place).is_none() {
            self.typed.comment_drafts.push(CommentDraft {
                place,
                body: String::new(),
                written_at: head.cloned(),
                from_findings: Vec::new(),
            });
        }
    }

    /// The draft at `place` carries the finding's text, so the finding goes once it is sent.
    pub(super) fn draft_carries(&mut self, place: &CommentPlace, finding: Finding) {
        if let Some(draft) = self
            .typed
            .comment_drafts
            .iter_mut()
            .find(|d| &d.place == place)
        {
            draft
                .from_findings
                .retain(|carried| carried.id != finding.id);
            draft.from_findings.push(finding);
        }
    }

    pub(super) fn write_draft(&mut self, place: &CommentPlace, body: &str) {
        if let Some(draft) = self
            .typed
            .comment_drafts
            .iter_mut()
            .find(|d| &d.place == place)
        {
            body.clone_into(&mut draft.body);
        }
    }

    pub(super) fn drop_draft(&mut self, place: &CommentPlace) -> Option<CommentDraft> {
        let at = self
            .typed
            .comment_drafts
            .iter()
            .position(|d| &d.place == place)?;
        Some(self.typed.comment_drafts.remove(at))
    }

    /// Drafts written at `from` move to the place `follow` finds for them at `to`. A draft it finds
    /// no place for, or whose place another draft holds, keeps its old head.
    pub(super) fn follow_drafts(
        &mut self,
        from: &Sha,
        to: &Sha,
        mut follow: impl FnMut(&CommentPlace) -> Option<CommentPlace>,
    ) {
        let mut taken: Vec<CommentPlace> = self
            .typed
            .comment_drafts
            .iter()
            .map(|draft| draft.place.clone())
            .collect();
        for draft in self
            .typed
            .comment_drafts
            .iter_mut()
            .filter(|draft| draft.written_at.as_ref() == Some(from))
        {
            let Some(place) = follow(&draft.place) else {
                continue;
            };
            if place != draft.place && taken.contains(&place) {
                continue;
            }
            taken.push(place.clone());
            draft.place = place;
            draft.written_at = Some(to.clone());
        }
    }

    pub(super) fn queue_comment(&mut self, queued: QueuedComment) {
        self.viewer.comment_queue.push(queued);
    }

    pub(super) fn queued_at(&mut self, place: &CommentPlace) -> Option<&mut QueuedComment> {
        self.viewer
            .comment_queue
            .iter_mut()
            .find(|queued| &queued.draft.place == place)
    }

    pub(super) fn drop_queued(&mut self, place: &CommentPlace) -> Option<QueuedComment> {
        let at = self
            .viewer
            .comment_queue
            .iter()
            .position(|queued| &queued.draft.place == place)?;
        Some(self.viewer.comment_queue.remove(at))
    }

    pub fn read_tick(&self, step: &StepId) -> Option<&ReadTick> {
        self.viewer.read_ticks.get(step)
    }
}

/// The text boxes of the viewer: what is saved while typing.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct TypedText {
    /// Comment text not sent yet; each one is an open comment box.
    #[serde(default)]
    comment_drafts: KeptSection<KeptEntries<CommentDraft>>,
    /// Reply text not sent yet, by thread id; each one is an open reply box.
    #[serde(default)]
    reply_drafts: KeptSection<BTreeMap<ThreadId, String>>,
    /// The body of the review being finished, not sent yet.
    #[serde(default)]
    finish_body: KeptSection<String>,
}

/// `<owner>/<repo>/<pr>.json` in the state files folder
#[derive(Debug, Clone)]
pub struct ReviewStateFile {
    path: PathBuf,
    local_key: Option<String>,
    /// The files that hold a local review on disk. With none of them there the review was dropped or
    /// moved, and its state is never written again.
    local_review_files: Option<[PathBuf; 3]>,
    tour_files: PathBuf,
}

impl ReviewStateFile {
    pub fn for_subject(folders: &AppFolders, subject: &ReviewSubject) -> Self {
        Self {
            local_key: subject.local_key(),
            local_review_files: subject
                .local()
                .map(|_| Tour::review_files_for(folders, subject)),
            path: folders
                .state_files()
                .join(subject.files_folder())
                .join(format!("{}.json", subject.file_stem())),
            tour_files: Tour::files_for(folders, subject),
        }
    }

    /// The folder of the PR's tour, whose pictures its summary shows. Named here, beside the state, so
    /// every way of opening a review finds it.
    pub fn tour_files(&self) -> &Path {
        &self.tour_files
    }

    /// The folders any PR of the repo was last opened from, for the PRs the app knows. Unreadable files
    /// and folders count for nothing: this only looks for a clone to work in.
    pub fn folders_opened_from_in(folders: &AppFolders, pr: &PullRequestUrl) -> Vec<PathBuf> {
        Self::folders_opened_from_repo(folders, &pr.hosted_repo())
    }

    /// The folders any PR of any repo was last opened from, as far as the state files tell. Unreadable
    /// folders and files are skipped on purpose: this only seeds where to look for clones, a folder
    /// missed here is still found through the configured clone folders and the reviews on disk, and a
    /// state file that cannot be read is raised by the review that owns it when it is opened.
    pub fn folders_opened_from_any_repo(folders: &AppFolders) -> Vec<PathBuf> {
        let state_files = folders.state_files();
        let mut repos = Vec::new();
        let mut unread: Vec<PathBuf> = subfolders(&state_files)
            .into_iter()
            .filter(|folder| folder.as_os_str() != LOCAL_FILES_FOLDER)
            .collect();
        while let Some(folder) = unread.pop() {
            match HostedRepo::of_files_folder(&folder) {
                Some(repo) => repos.push(repo),
                None => unread.extend(
                    subfolders(&state_files.join(&folder))
                        .into_iter()
                        .map(|name| folder.join(name)),
                ),
            }
        }
        repos.sort_by(|a, b| {
            (a.repo.namespace(), a.repo.name()).cmp(&(b.repo.namespace(), b.repo.name()))
        });
        repos
            .iter()
            .flat_map(|repo| Self::folders_opened_from_repo(folders, repo))
            .collect()
    }

    fn folders_opened_from_repo(folders: &AppFolders, repo: &HostedRepo) -> Vec<PathBuf> {
        let Ok(files) = std::fs::read_dir(folders.state_files().join(repo.files_folder())) else {
            return Vec::new();
        };
        let mut numbers: Vec<u64> = files
            .filter_map(|file| file.ok()?.path().file_stem()?.to_str()?.parse().ok())
            .collect();
        numbers.sort_unstable();
        numbers
            .into_iter()
            .filter_map(|number| {
                let other = PullRequestUrl {
                    host: repo.host,
                    repo: repo.repo.clone(),
                    number,
                };
                Self::for_subject(folders, &ReviewSubject::from(other))
                    .opened_from()
                    .ok()
                    .flatten()
            })
            .collect()
    }

    /// Whether the move of this review to the PR was declined. An unreadable file declines nothing, which
    /// is safe: the offer only shows again, a move reads the same file and fails with its error before it
    /// changes anything, and opening the review raises the unreadable file as a problem of its own.
    pub fn has_declined_move_to(&self, pr: &PullRequestUrl) -> bool {
        self.load()
            .is_ok_and(|state| state.has_declined_move_to(pr))
    }

    /// The one writer of `declined_moves`, which the review's own saves never write, so neither side
    /// of a move writes a stale copy of the other's sections.
    pub(super) fn decline_move_to(&self, pr: &PullRequestUrl) -> anyhow::Result<()> {
        self.update(|state| state.decline_move_to(pr))
    }

    /// The review agent said findings-done while the app did not show the review, so no open review
    /// heard it: the run is closed on disk, or an idle agent found again later reads as one that
    /// stopped before it reported.
    pub fn close_ai_run(&self) -> anyhow::Result<()> {
        self.update_if(|state| {
            let was_open = state.ai_run_is_open();
            state.ai_run_is(false);
            was_open
        })
    }

    pub fn exists(&self) -> bool {
        self.path.exists()
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// For a dropped review; a file never written is already gone.
    /// Under the writers' lock, so a save that began before it ends before the file goes.
    pub fn delete(&self) -> anyhow::Result<()> {
        let _lock = self.lock()?;
        remove_if_there(&self.path, std::fs::remove_file(&self.path))
    }

    /// A PR not reviewed before has no file yet: that is an empty state, not an error.
    pub fn load(&self) -> anyhow::Result<ReviewState> {
        match self.read_text()? {
            Some(text) => self
                .parse(&text)
                .and_then(|state| self.of_this_review(state)),
            None => Ok(ReviewState::default()),
        }
    }

    pub fn remember_folder(&self, folder: &Path) -> anyhow::Result<()> {
        self.update(|state| state.opened_from = Some(folder.to_path_buf()))
    }

    /// The folder the PR was last opened from, when it was opened before.
    pub fn opened_from(&self) -> anyhow::Result<Option<PathBuf>> {
        Ok(self.load()?.opened_from)
    }

    /// Opens the app on a file it cannot parse: the file is moved aside, before anything new is
    /// written, and the state starts empty. Says where the file went. When the move fails the
    /// error of `load` is returned, so the reviewer's data is never overwritten.
    pub fn load_or_set_aside(&self) -> anyhow::Result<(ReviewState, Option<PathBuf>)> {
        let Some(text) = self.read_text()? else {
            return Ok((ReviewState::default(), None));
        };
        match self.parse(&text) {
            Ok(state) => Ok((self.of_this_review(state)?, None)),
            Err(not_valid) => {
                let backup = self
                    .set_aside()
                    .map_err(|move_error| not_valid.context(format!("{move_error:#}")))?;
                Ok((ReviewState::default(), Some(backup)))
            }
        }
    }

    fn read_text(&self) -> anyhow::Result<Option<String>> {
        match std::fs::read_to_string(&self.path) {
            Ok(text) => Ok(Some(text)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => {
                Err(error).with_context(|| format!("could not read {}", self.path.display()))
            }
        }
    }

    fn parse(&self, text: &str) -> anyhow::Result<ReviewState> {
        serde_json::from_str(text)
            .with_context(|| format!("{} is not a valid review state file", self.path.display()))
    }

    /// A file of another review is not this review's to read, nor to set aside.
    fn of_this_review(&self, state: ReviewState) -> anyhow::Result<ReviewState> {
        match (&self.local_key, &state.subject) {
            (Some(wanted), Some(held)) if wanted != held => anyhow::bail!(
                "{} holds the review of {held}, not of {wanted}",
                self.path.display()
            ),
            _ => Ok(state),
        }
    }

    /// A hard link fails when the name is taken, so an earlier backup is never overwritten.
    fn set_aside(&self) -> anyhow::Result<PathBuf> {
        let _lock = self.lock()?;
        let stamp = UtcTimestamp::now();
        let stem = self
            .path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .with_context(|| format!("{} has no name", self.path.display()))?;
        for attempt in 1_u32.. {
            let suffix = if attempt == 1 {
                String::new()
            } else {
                format!("-{attempt}")
            };
            let backup = self
                .path
                .with_file_name(format!("{stem}.broken-{stamp}{suffix}.json"));
            match std::fs::hard_link(&self.path, &backup) {
                Ok(()) => {
                    std::fs::remove_file(&self.path)
                        .with_context(|| format!("could not move {} aside", self.path.display()))?;
                    return Ok(backup);
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => {
                    return Err(error).with_context(|| {
                        format!(
                            "could not move {} to {}",
                            self.path.display(),
                            backup.display()
                        )
                    });
                }
            }
        }
        anyhow::bail!("no free backup name for {}", self.path.display())
    }

    /// Reads the file again before changing it: the viewer and the local threads each keep their
    /// own copy in memory, and neither may write the other's section back stale.
    pub fn update(&self, change: impl FnOnce(&mut ReviewState)) -> anyhow::Result<()> {
        self.update_if(|state| {
            change(state);
            true
        })
    }

    /// `update` that writes only when `change` says it changed something.
    pub(super) fn update_if(
        &self,
        change: impl FnOnce(&mut ReviewState) -> bool,
    ) -> anyhow::Result<()> {
        let _lock = self.lock()?;
        let mut state = self.load()?;
        if change(&mut state) {
            self.write(&state)?;
        }
        Ok(())
    }

    pub fn save(&self, state: &ReviewState) -> anyhow::Result<()> {
        let _lock = self.lock()?;
        self.write(state)
    }

    /// One lock file per state file, so writers in this app, in its background work and in a
    /// CLI run at the same time take turns instead of overwriting each other.
    fn lock(&self) -> anyhow::Result<std::fs::File> {
        let folder = self
            .path
            .parent()
            .with_context(|| format!("{} has no folder", self.path.display()))?;
        std::fs::create_dir_all(folder)
            .with_context(|| format!("could not create {}", folder.display()))?;
        let lock_path = self.path.with_extension("json.lock");
        let lock = std::fs::File::create(&lock_path)
            .with_context(|| format!("could not create {}", lock_path.display()))?;
        lock.lock()
            .with_context(|| format!("could not lock {}", lock_path.display()))?;
        Ok(lock)
    }

    fn unique_temp_path(&self) -> PathBuf {
        static WRITES: AtomicU64 = AtomicU64::new(0);
        let write = WRITES.fetch_add(1, Ordering::Relaxed);
        self.path
            .with_extension(format!("json.{}.{write}.tmp", std::process::id()))
    }

    /// Written to a temp file of its own first, so a crash mid-write never leaves half a file behind.
    /// Drop review deletes the tours before the state file, so a writer that finds no tour never puts
    /// back the state of a review that is gone.
    fn write(&self, state: &ReviewState) -> anyhow::Result<()> {
        if let (Some(key), Some(files)) = (&self.local_key, &self.local_review_files) {
            anyhow::ensure!(
                files.iter().any(|file| file.exists()),
                "the review of {key} was dropped, so nothing of it is saved"
            );
        }
        let mut value = serde_json::to_value(state)?;
        if let (Some(key), Some(object)) = (&self.local_key, value.as_object_mut()) {
            object.insert("subject".into(), key.clone().into());
        }
        let text = serde_json::to_string_pretty(&value)? + "\n";
        let temp = self.unique_temp_path();
        std::fs::write(&temp, text)
            .with_context(|| format!("could not write {}", temp.display()))?;
        std::fs::rename(&temp, &self.path)
            .with_context(|| format!("could not write {}", self.path.display()))
    }
}

/// What a move marks as read before its change, but not where the PR's review has a tick or a mark of
/// its own.
/// The folders in `parent` by name, sorted; none when it cannot be read.
fn subfolders(parent: &Path) -> Vec<PathBuf> {
    let mut names: Vec<PathBuf> = std::fs::read_dir(parent)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let entry = entry.ok()?;
            entry
                .file_type()
                .ok()?
                .is_dir()
                .then(|| PathBuf::from(entry.file_name()))
        })
        .collect();
    names.sort_unstable();
    names
}

fn keep_read_before<'a, K: Ord + Clone + 'a>(
    marks: &mut BTreeMap<K, ReadTick>,
    ticks: &BTreeMap<K, ReadTick>,
    moved: impl IntoIterator<Item = (&'a K, &'a Sha)>,
) {
    for (key, head) in moved {
        if !ticks.contains_key(key) && !marks.contains_key(key) {
            marks.insert(key.clone(), ReadTick { head: head.clone() });
        }
    }
}
