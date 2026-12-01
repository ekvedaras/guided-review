use std::path::Path;
use std::sync::Arc;

use crate::app_folders::AppFolders;
use crate::code_source::CodeSource;
use crate::config::Config;
use crate::hc_tour_agent::HcTourAgents;
use crate::ide::{Ide, NoIde};
use crate::instructions::TourWriter;
use crate::open_clock::OpenClock;
use crate::opened_subject::{OpenedChangeSet, OpenedCode, OpenedSubject, TourRepinner, adapter_of};
use crate::review_subject::{LocalChangeSet, ReviewSubject};
use crate::tour::Tour;
use crate::viewer::{
    CodeHost, HostCapabilities, Pace, PrMover, PullsOfBranchPort, Review, TourAgentRefresh,
    TourAgents, TourRefresher, TourReloader, TourSwitcher,
};

/// Everything the app shows and works with for one PR. Nothing else holds the PR's objects, so dropping
/// this frees them.
pub struct OpenedReview {
    pub review: Review,
    /// The review shows the tour as it was last shown because the clone lacks the commits of the tour
    /// on disk; the app reads the tour again at once, which fetches them.
    pub catching_up: bool,
    pub source: Arc<dyn CodeSource>,
    pub ide: Result<Ide, NoIde>,
    pub host: Arc<dyn CodeHost>,
    pub repinner: TourRepinner,
    pub refresher: TourRefresher,
    pub reloader: TourReloader,
    pub switcher: TourSwitcher,
    pub tour_agents: TourAgents,
}

/// Builds the review of `subject` at the commits its tour is pinned to. `clones_from` is the folder a
/// local clone is searched from. Slow, so the app runs it off the UI thread.
pub fn open_review(
    subject: &ReviewSubject,
    clones_from: &Path,
    folders: &AppFolders,
) -> anyhow::Result<OpenedReview> {
    open_review_timed(subject, clones_from, folders, &OpenClock::silent())
}

/// `open_review` for an open the reviewer waits for: each phase goes to the app's log.
pub fn open_review_timed(
    subject: &ReviewSubject,
    clones_from: &Path,
    folders: &AppFolders,
    clock: &OpenClock,
) -> anyhow::Result<OpenedReview> {
    let opened = OpenedSubject::in_folders(subject, folders, clones_from);
    // A local change set keeps the repo its clone names for every review rebuilt after this open.
    let subject = &opened.subject();
    let OpenedCode {
        review,
        source,
        catching_up,
    } = opened.open_review_timed(clock)?;
    let pick_code_source = opened.code_source_picker();
    let host = opened.host();
    let capabilities = HostCapabilities::of(host.as_ref());
    let clone = source.local_clone().map(Path::to_path_buf);
    let config = Config::load_from(folders)?;
    let agent_folder = clone
        .clone()
        .unwrap_or_else(|| folders.home().to_path_buf());
    let tour_agents = TourAgents::new(Arc::new(HcTourAgents::new(Tour::tours_dir(folders))))
        .finding_head_branches_with(Arc::clone(&host) as Arc<dyn PullsOfBranchPort>)
        .starting_in(agent_folder)
        .with_summary_skill(Config::skill_for_launch::<TourWriter>(folders));
    let refresher = TourRefresher {
        folders: folders.clone(),
        subject: subject.clone(),
        pick_code_source: Arc::clone(&pick_code_source),
        host: capabilities,
        writer: Arc::new(TourAgentRefresh::new(tour_agents.clone(), Pace::real())),
    };
    let reloader = TourReloader {
        folders: folders.clone(),
        subject: subject.clone(),
        pick_code_source: Arc::clone(&pick_code_source),
        host: capabilities,
    };
    let switcher = TourSwitcher {
        folders: folders.clone(),
        subject: subject.clone(),
        pick_code_source: Arc::clone(&pick_code_source),
        host: capabilities,
    };
    let repinner = TourRepinner {
        folders: folders.clone(),
        subject: subject.clone(),
        pick_code_source,
        host: capabilities,
    };
    clock.phase("agents and IDE set up");
    Ok(OpenedReview {
        review,
        catching_up,
        source: source.into(),
        ide: Ide::for_clone(clone, config.ide_template()),
        host,
        repinner,
        refresher,
        reloader,
        switcher,
        tour_agents,
    })
}

/// The move of a local review to a PR, reading the PR's commits from the review's own folder.
pub fn mover_of(folders: &AppFolders, change_set: &LocalChangeSet) -> PrMover {
    let folder = change_set.folder().as_path().to_path_buf();
    PrMover {
        folders: folders.clone(),
        change_set: change_set.clone(),
        pick_code_source: Arc::new(move |pr, tips| {
            crate::pick_code_source::pick_code_source(
                adapter_of(pr.host).as_ref(),
                pr,
                tips,
                &folder,
            )
        }),
        drop_local_review: Arc::new(|change_set, folders| {
            OpenedChangeSet::new(change_set, folders).drop_review()
        }),
    }
}
