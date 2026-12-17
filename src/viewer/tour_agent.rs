use std::fmt;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context, bail};
use sha2::{Digest, Sha256};

use super::fuzzy::SearchQuery;
use super::ports::PullsOfBranchPort;
use super::review_place::ReviewPlace;
use super::toasts::ToastTone;
use crate::agent_cli::AgentCli;
use crate::local_work_tree::LocalWorkTree;
use crate::prompt_safety::OUTSIDE_TEXT_IS_DATA;
use crate::pull_request::{HostedRepo, PullRequestUrl};
use crate::review_subject::{BranchName, LocalChangeSet, ReviewSubject};

/// A herdr terminal, as `hc` names it (`t7`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct TerminalId(String);

impl TerminalId {
    pub fn new(address: impl Into<String>) -> Self {
        Self(address.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TerminalId {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// What a tour agent is doing, as herdr reports it for the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentStatus {
    /// Waiting for input, or done with its last turn.
    Idle,
    Working,
    /// Blocked on a prompt only the reviewer can answer.
    WaitingForYou,
    Failed,
    /// The terminal runs a program that reports no status, such as a plain shell.
    Unreported,
}

impl AgentStatus {
    /// From the `state` herdr reports (`idle`, `working`, `done`, `blocked`, `error`), `None` when it reports none.
    pub fn from_herdr(state: Option<&str>) -> Self {
        match state {
            Some("idle" | "done") => Self::Idle,
            Some("working") => Self::Working,
            Some("blocked") => Self::WaitingForYou,
            Some("error") => Self::Failed,
            _ => Self::Unreported,
        }
    }
}

impl fmt::Display for AgentStatus {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str(match self {
            Self::Idle => "idle",
            Self::Working => "working",
            Self::WaitingForYou => "waiting for you",
            Self::Failed => "failed",
            Self::Unreported => "status unknown",
        })
    }
}

/// A live herdr terminal, as far as deciding whether it can be a tour agent needs to know it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveTerminal {
    pub terminal: TerminalId,
    /// Claude Code runs in it, by herdr's word or by its foreground process, so a question sent to it is read by
    /// Claude, not run by a shell.
    pub runs_claude: bool,
    /// The herdr space (workspace) it lives in.
    pub space: String,
    /// The folder the terminal works in, which tells a local change set's agent from other terminals.
    pub cwd: PathBuf,
}

/// A Claude terminal the reviewer may make the subject's tour agent, with what tells it apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentChoice {
    pub terminal: TerminalId,
    pub space: String,
    pub folder: PathBuf,
    /// Where its folder's clone comes from; `None` outside a git checkout or with no origin.
    pub repo: Option<HostedRepo>,
    /// The branch checked out in its folder; `None` outside a git checkout.
    pub branch: Option<BranchName>,
    pub status: AgentStatus,
    /// It carries the subject's tour label: the app takes it for the tour agent.
    pub is_tour_agent: bool,
    /// It carries the subject's review label: the app takes it for the review agent.
    pub is_review_agent: bool,
    /// It works on the subject's code: a PR's head branch in a clone of its repo, or a local change
    /// set's folder.
    pub works_on_the_code: bool,
    pub started_by_app: bool,
}

/// Chars of what a choice's row shows that a search matched.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChoiceMarks {
    pub space: Vec<usize>,
    pub terminal: Vec<usize>,
    /// Of `AgentChoice::checkout_label`.
    pub checkout: Vec<usize>,
    pub folder: Vec<usize>,
}

impl AgentChoice {
    /// Where its folder's clone comes from and the branch it has out, as the row shows them.
    pub fn checkout_label(&self) -> String {
        match (&self.repo, &self.branch) {
            (Some(repo), Some(branch)) => format!("{} · {}", repo.repo, branch.as_str()),
            (None, Some(branch)) => format!("no origin · {}", branch.as_str()),
            _ => "not a git checkout".to_owned(),
        }
    }

    /// The letters of the row's texts that `query` matches.
    pub fn matched_by(&self, query: &SearchQuery) -> ChoiceMarks {
        let mut marks = query
            .highlights_in(&[
                self.space.clone(),
                self.terminal.to_string(),
                self.checkout_label(),
                self.folder.display().to_string(),
            ])
            .into_iter();
        ChoiceMarks {
            space: marks.next().unwrap_or_default(),
            terminal: marks.next().unwrap_or_default(),
            checkout: marks.next().unwrap_or_default(),
            folder: marks.next().unwrap_or_default(),
        }
    }

    /// The choices `query` matches in their space, terminal, folder, repo or branch, best first.
    pub fn ranked(choices: Vec<Self>, query: &str) -> Vec<Self> {
        SearchQuery::new(query).ranked(choices, |choice| {
            vec![
                choice.space.clone(),
                choice.terminal.to_string(),
                choice.folder.display().to_string(),
                choice.repo.as_ref().map_or_default(ToString::to_string),
                choice
                    .branch
                    .as_ref()
                    .map_or_default(|branch| branch.as_str().to_owned()),
            ]
        })
    }

    /// Whether it carries the subject's label of `role`.
    pub const fn is_agent_as(&self, role: AgentRole) -> bool {
        match role {
            AgentRole::Tour => self.is_tour_agent,
            AgentRole::Review => self.is_review_agent,
        }
    }
}

/// What herdr did with text sent only if the agent is idle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendOutcome {
    Delivered,
    /// Nothing was typed; herdr's reason, such as "t7 is working, not idle".
    Refused(String),
    /// Nothing was typed: the agent was just started and its screen has not settled yet. Try again shortly.
    Starting,
    /// Nothing was typed: herdr has no state from the agent, so it cannot tell it is idle. The agent may be
    /// waiting on a question, which the reviewer sees by looking at it; only they send it anyway.
    Unreported(TerminalId),
    /// The PR has no tour agent to send to.
    NoAgent,
}

/// What an agent the app started is for. The role is part of the herdr label that claims the terminal, so a
/// subject's tour agent and its review agent are found apart and never taken for one another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentRole {
    /// Knows the subject's tour and answers the reviewer's comments on it.
    Tour,
    /// Reads the subject's code once and writes findings.
    Review,
}

impl AgentRole {
    /// One key for a PR and a local change set alike: the value is the subject's key.
    pub const REVIEW_LABEL_KEY: &'static str = "gr.review";

    /// The herdr label key that claims an agent of this role for the subject.
    pub const fn label_key(self, subject: &ReviewSubject) -> &'static str {
        match self {
            Self::Tour => subject.agent_label_key(),
            Self::Review => Self::REVIEW_LABEL_KEY,
        }
    }

    fn name_prefix(self) -> &'static str {
        match self {
            Self::Tour => "tour",
            Self::Review => "review",
        }
    }

    fn local_name_prefix(self) -> &'static str {
        match self {
            Self::Tour => "local-",
            Self::Review => "review-local-",
        }
    }

    /// Every herdr label key an agent of any role can be claimed by, with the role it names.
    pub fn label_keys() -> impl Iterator<Item = (&'static str, Self)> {
        ReviewSubject::AGENT_LABEL_KEYS
            .into_iter()
            .map(|key| (key, Self::Tour))
            .chain([(Self::REVIEW_LABEL_KEY, Self::Review)])
    }
}

/// An agent the app started, as far as ending the right one needs to know it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppAgent {
    pub terminal: TerminalId,
    pub role: AgentRole,
    pub subject: Option<ReviewSubject>,
    pub status: AgentStatus,
    /// Milliseconds since the epoch when the status last changed: for an idle agent, when it last finished.
    pub status_since_ms: u64,
}

/// What a new tour agent is started with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TourAgentStart {
    pub subject: ReviewSubject,
    /// Names the terminal after the repo and the PR number.
    pub name: String,
    pub folder: PathBuf,
    pub first_task: String,
    /// The reviewer's summary instructions skill, allowed to the agent so it is not silently denied.
    pub summary_skill: Option<String>,
}

/// What a new review agent is started with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewAgentStart {
    pub subject: ReviewSubject,
    pub name: String,
    /// Where the agent starts: the tour agent's folder at the reviewed head, or the clone it makes a
    /// worktree from.
    pub place: ReviewPlace,
    pub first_task: String,
    /// The one file the agent writes its findings to.
    pub findings: PathBuf,
    /// The reviewer's review instructions skill, allowed to the agent so it is not silently denied.
    pub skill: Option<String>,
}

/// At most this many agents the app started stay alive, tour agents and review agents together.
const MAX_APP_AGENTS: usize = 5;

/// Why tour agents cannot be reached. Each case asks the reviewer for a different thing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentLinkOff {
    HcMissing,
    /// `hc` is there and herdr's server does not answer.
    ServerNotRunning,
    /// The server answers and a command failed, with the reason herdr gave.
    HerdrFailed(String),
}

impl fmt::Display for AgentLinkOff {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::HcMissing => write!(
                formatter,
                "`hc`, herdr's command line, is not installed or not on PATH"
            ),
            Self::ServerNotRunning => {
                write!(
                    formatter,
                    "the herdr server is not running, start herdr and retry"
                )
            }
            Self::HerdrFailed(reason) => write!(
                formatter,
                "herdr is running but failed: {reason}. `hc server restart` may fix it, but it can pause running terminals"
            ),
        }
    }
}

/// A herdr command that ran and failed. The reason is what herdr said, without the command line.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`hc {command}` failed: {reason}")]
pub struct HerdrRefused {
    pub command: String,
    pub reason: String,
}

impl AgentLinkOff {
    pub(super) fn because_of(error: &anyhow::Error) -> Self {
        Self::HerdrFailed(
            error
                .downcast_ref::<HerdrRefused>()
                .map_or_else(|| format!("{error:#}"), |refused| refused.reason.clone()),
        )
    }
}

/// Herdr behind the viewer: where a review subject's tour agent runs and what it does. One adapter,
/// `hc`, which alone knows how a subject is written as a herdr label.
pub trait TourAgentPort: Send + Sync {
    /// Whether tour agents can be reached at all; the reason when not.
    fn link(&self) -> Result<(), AgentLinkOff>;

    /// How an agent in herdr runs guided-review, as every message to one and every agent's tool list
    /// names it.
    fn agent_cli(&self) -> AgentCli;

    /// The live terminals labelled as the tour agent of the subject.
    fn terminals_of(&self, subject: &ReviewSubject) -> anyhow::Result<Vec<TerminalId>>;

    /// The live terminals labelled as the review agent of the subject; never a tour agent.
    fn review_terminals_of(&self, subject: &ReviewSubject) -> anyhow::Result<Vec<TerminalId>>;

    /// Every live terminal herdr lists.
    fn live_terminals(&self) -> anyhow::Result<Vec<LiveTerminal>>;

    /// Labels the terminal as the tour agent of the subject. Releasing the others is the caller's job.
    fn claim(&self, terminal: &TerminalId, subject: &ReviewSubject) -> anyhow::Result<()>;

    /// Labels the terminal as the tour agent of the subject, picked by the reviewer, so it stays the agent
    /// in any folder. Releasing the others is the caller's job.
    fn claim_picked(&self, terminal: &TerminalId, subject: &ReviewSubject) -> anyhow::Result<()>;

    /// The live terminals the reviewer picked as the subject's tour agent.
    fn picked_terminals_of(&self, subject: &ReviewSubject) -> anyhow::Result<Vec<TerminalId>>;

    /// Takes the subject's label, and the reviewer's pick, off the terminal.
    fn release(&self, terminal: &TerminalId, subject: &ReviewSubject) -> anyhow::Result<()>;

    /// Labels the terminal as the subject's review agent.
    fn claim_review(&self, terminal: &TerminalId, subject: &ReviewSubject) -> anyhow::Result<()>;

    /// Takes the subject's review label off the terminal.
    fn release_review(&self, terminal: &TerminalId, subject: &ReviewSubject) -> anyhow::Result<()>;

    fn status(&self, terminal: &TerminalId) -> anyhow::Result<AgentStatus>;

    /// Blocks, passing every status the terminal reports from now on, until herdr's stream ends or
    /// `on_status` breaks.
    fn follow(
        &self,
        terminal: &TerminalId,
        on_status: &mut dyn FnMut(AgentStatus) -> ControlFlow<()>,
    ) -> anyhow::Result<()>;

    /// Types the text into the agent and presses enter, but only when the agent is idle: text sent
    /// into a working agent would arrive mid-turn as input.
    fn send_if_idle(&self, terminal: &TerminalId, text: &str) -> anyhow::Result<SendOutcome>;

    /// Types the text into the agent and presses enter, whatever its state.
    fn send(&self, terminal: &TerminalId, text: &str) -> anyhow::Result<()>;

    /// Brings the terminal up in the herdr app.
    fn show(&self, terminal: &TerminalId) -> anyhow::Result<()>;

    /// The live agents the app started, tour and review, never the ones the reviewer started.
    fn app_started(&self) -> anyhow::Result<Vec<AppAgent>>;

    /// Starts an interactive Claude in a new terminal that outlives the app, labelled as the app's tour
    /// agent of the PR.
    fn start(&self, start: &TourAgentStart) -> anyhow::Result<TerminalId>;

    /// Starts an interactive Claude in a new terminal that outlives the app, labelled as the review agent of
    /// the subject, with the tools it may and may not use.
    fn start_review(&self, start: &ReviewAgentStart) -> anyhow::Result<TerminalId>;

    fn kill(&self, terminal: &TerminalId) -> anyhow::Result<()>;

    /// The last `count` non-blank lines the terminal shows, as plain text; of a Claude terminal, the ones above its prompt box.
    fn screen_lines(&self, terminal: &TerminalId, count: usize) -> anyhow::Result<Vec<String>>;
}

/// What the sidebar says of a PR's tour agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TourAgentState {
    /// Not looked yet.
    Unknown,
    /// Tour agents cannot be reached, for this reason.
    LinkOff(AgentLinkOff),
    None,
    Agent {
        terminal: TerminalId,
        status: AgentStatus,
    },
    /// A local change set's folder has several Claude terminals and none is claimed: the reviewer picks.
    Choose(Vec<TerminalId>),
}

impl TourAgentState {
    pub fn can_show(&self) -> bool {
        matches!(self, Self::Agent { .. })
    }

    /// Why the show-agent key has no terminal to show; `None` when it has one.
    pub fn why_none_to_show(&self) -> Option<String> {
        match self {
            Self::Agent { .. } => None,
            Self::Unknown => Some("Still looking for the tour agent".to_owned()),
            Self::LinkOff(reason) => Some(format!("Tour agents are off: {reason}")),
            Self::None => Some("This review has no tour agent yet".to_owned()),
            Self::Choose(_) => {
                Some("Several agents work in this folder: pick one in the sidebar".to_owned())
            }
        }
    }

    /// The sidebar offers the agent picker while herdr answers.
    pub fn can_pick(&self) -> bool {
        matches!(self, Self::Agent { .. } | Self::None | Self::Choose(_))
    }

    /// The sidebar offers Retry beside the reason tour agents are off.
    pub fn can_retry(&self) -> bool {
        matches!(self, Self::LinkOff(_))
    }

    /// There is an agent, or news about why there cannot be one; "none" and "looking" say nothing.
    pub fn is_worth_a_line(&self) -> bool {
        matches!(
            self,
            Self::Agent { .. } | Self::LinkOff(_) | Self::Choose(_)
        )
    }

    /// The terminals that fit equally well, so the sidebar offers the agent picker.
    pub fn choices(&self) -> &[TerminalId] {
        match self {
            Self::Choose(terminals) => terminals,
            _ => &[],
        }
    }

    /// What the sidebar says, in the words of what the subject's agent is: a PR's tour agent, a local
    /// change set's agent.
    pub fn line_for(&self, subject: &ReviewSubject) -> String {
        self.line_as(subject.agent_name())
    }

    /// What the tour's card says under its head, which already says the link is off.
    pub fn detail_for(&self, subject: &ReviewSubject) -> String {
        match self {
            Self::LinkOff(reason) => reason.to_string(),
            _ => self.line_for(subject),
        }
    }

    fn line_as(&self, who: &str) -> String {
        match self {
            Self::Unknown => format!("{who}: looking"),
            Self::LinkOff(reason) => format!("{who} is off: {reason}"),
            Self::None => format!("{who}: none"),
            Self::Agent { status, .. } => format!("{who}: {status}"),
            Self::Choose(terminals) => {
                let named: Vec<String> = terminals
                    .iter()
                    .map(|terminal| format!("`{terminal}`"))
                    .collect();
                format!("Several agents work in this folder: {}", named.join(", "))
            }
        }
    }
}

impl fmt::Display for TourAgentState {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str(&self.line_as("Tour agent"))
    }
}

/// What became of a message handed to the reviewer's own tour agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnAgentHandOff {
    Delivered(TerminalId),
    StartedByApp(TerminalId),
    /// Nothing was typed, for this reason.
    NotSent(String),
    NoAgent,
    /// A local change set whose folder had no agent, so one was started with the message as its task.
    Started(TerminalId),
    /// A local change set whose folder has several agents and none is picked.
    PickAnAgent,
    /// Nothing was typed: the agent does not report its state, so it may be waiting on a question.
    Unreported(TerminalId),
}

const MAKE_YOURS: &str =
    "Run `guided-review open` from your own Claude in herdr to make it the tour agent";

impl OwnAgentHandOff {
    /// What the toast says after Open PR.
    pub fn open_pr_toast(&self) -> (ToastTone, String) {
        self.toast("open the PR")
    }

    /// What the toast says after Rebase.
    pub fn rebase_toast(&self) -> (ToastTone, String) {
        self.toast("rebase the PR")
    }

    fn toast(&self, errand: &str) -> (ToastTone, String) {
        let not_asked = |why: &str| {
            (
                ToastTone::Danger,
                format!("Could not ask to {errand}: {why}"),
            )
        };
        match self {
            Self::Delivered(terminal) => (
                ToastTone::Success,
                format!("Asked your agent {terminal} to {errand}"),
            ),
            Self::Started(terminal) => (
                ToastTone::Success,
                format!("Started an agent {terminal} to {errand}"),
            ),
            Self::StartedByApp(terminal) => not_asked(&format!(
                "the agent {terminal} was started by the app and cannot change files. {MAKE_YOURS}"
            )),
            Self::NotSent(reason) => not_asked(&format!("{reason}. Try again when it is free")),
            Self::NoAgent => not_asked(&format!("there is no tour agent. {MAKE_YOURS}")),
            Self::PickAnAgent => not_asked(
                "several agents work in this review's folder. Pick one with Pick an agent in the sidebar",
            ),
            Self::Unreported(terminal) => not_asked(&format!(
                "your agent {terminal} does not report its state. Look at it first, it may be waiting on a question"
            )),
        }
    }
}

/// The tour agents of review subjects, found by a herdr label (`gr.pr=<url>` for a PR), never by a
/// stored terminal id.
/// A PR and the branch the host said it is opened from; `None` for a fork's.
type KnownHeadBranch = (PullRequestUrl, Option<BranchName>);

#[derive(Clone)]
pub struct TourAgents {
    port: Arc<dyn TourAgentPort>,
    /// Where a PR's tour agent the app starts works, as a PR has no folder of its own. `None`: the app
    /// starts none for a PR. A local change set's agent always works in its own folder.
    folder: Option<PathBuf>,
    summary_skill: Option<String>,
    /// Tells which branch a PR is opened from, so the reviewer's Claude on it is found. `None`: a PR's
    /// agent is only the terminal with its label.
    head_branches: Option<Arc<dyn PullsOfBranchPort>>,
    /// Head branches the host already told, so a lookup asks it once per PR.
    known_head_branches: Arc<Mutex<Vec<KnownHeadBranch>>>,
}

impl TourAgents {
    pub fn new(port: Arc<dyn TourAgentPort>) -> Self {
        Self {
            port,
            folder: None,
            summary_skill: None,
            head_branches: None,
            known_head_branches: Arc::default(),
        }
    }

    /// How these agents run guided-review, which every message to them names.
    pub(super) fn agent_cli(&self) -> AgentCli {
        self.port.agent_cli()
    }

    pub fn finding_head_branches_with(mut self, head_branches: Arc<dyn PullsOfBranchPort>) -> Self {
        self.head_branches = Some(head_branches);
        self
    }

    pub fn with_summary_skill(mut self, skill: Option<String>) -> Self {
        self.summary_skill = skill;
        self
    }

    pub fn starting_in(mut self, folder: PathBuf) -> Self {
        self.folder = Some(folder);
        self
    }

    /// Starts the tour agent of a PR that has none, ending the idle app-started agent used longest ago when
    /// three live, never the one of `active`. Refuses, naming the busy ones, when none is idle.
    pub fn start(
        &self,
        subject: &ReviewSubject,
        active: &ReviewSubject,
        tour: TourKind,
    ) -> anyhow::Result<()> {
        if let Err(reason) = self.port.link() {
            bail!("tour agents are off: {reason}");
        }
        self.launch(
            subject,
            active,
            first_task(subject, tour, &self.agent_cli()),
        )
        .map(drop)
    }

    fn launch(
        &self,
        subject: &ReviewSubject,
        active: &ReviewSubject,
        first_task: String,
    ) -> anyhow::Result<TerminalId> {
        let Some(folder) = subject
            .own_folder()
            .map(Path::to_path_buf)
            .or_else(|| self.folder.clone())
        else {
            bail!("no folder to start a tour agent for {subject} in");
        };
        let name = terminal_name(AgentRole::Tour, subject);
        make_room(self.port.as_ref(), active)?;
        self.port.start(&TourAgentStart {
            subject: subject.clone(),
            name,
            folder,
            first_task,
            summary_skill: self.summary_skill.clone(),
        })
    }

    /// Has the PR's tour written by its agent, found as every path finds it (`find`). With none, a tour
    /// agent is started; one the app started before is ended first, as it was started for another task.
    pub fn write_tour(
        &self,
        subject: &ReviewSubject,
        active: &ReviewSubject,
    ) -> anyhow::Result<WriterHandOver> {
        if let Err(reason) = self.port.link() {
            bail!("tour agents are off: {reason}");
        }
        refuse_replacing_the_agent_of_local(subject)?;
        let app_started = self.app_started_terminals()?;
        for old in self.port.terminals_of(subject)? {
            if app_started.contains(&old) {
                self.port.kill(&old).with_context(|| {
                    format!("could not end the old tour agent {old} of {subject}")
                })?;
            }
        }
        match self.find(subject)? {
            TourAgentState::Agent { terminal, .. } => self.hand_task(
                terminal,
                &reviewers_agent_writer_task(subject, &self.agent_cli()),
            ),
            TourAgentState::Choose(terminals) => {
                let named: Vec<String> = terminals.iter().map(ToString::to_string).collect();
                let branch = subject
                    .pull_request()
                    .and_then(|pr| self.head_branch_of(pr))
                    .map_or_else(
                        || "this PR's branch".to_owned(),
                        |branch| branch.to_string(),
                    );
                bail!(
                    "several agents work on {branch} ({}): run `guided-review open {subject}` from the one to write the tour",
                    named.join(", ")
                )
            }
            TourAgentState::None | TourAgentState::Unknown | TourAgentState::LinkOff(_) => self
                .launch(subject, active, writer_task(subject, &self.agent_cli()))
                .map(WriterHandOver::Started),
        }
    }

    fn app_started_terminals(&self) -> anyhow::Result<Vec<TerminalId>> {
        Ok(self
            .port
            .app_started()?
            .into_iter()
            .map(|agent| agent.terminal)
            .collect())
    }

    /// Types the task into the agent when it is idle; else the task waits. Unlike a message, a task is
    /// done when the agent goes idle after working on it, which a task queued mid-turn would misread.
    fn hand_task(&self, terminal: TerminalId, task: &str) -> anyhow::Result<WriterHandOver> {
        match self.port.status(&terminal)? {
            AgentStatus::Working | AgentStatus::WaitingForYou => {
                Ok(WriterHandOver::Waiting(terminal))
            }
            AgentStatus::Idle | AgentStatus::Failed | AgentStatus::Unreported => {
                match self.port.send_if_idle(&terminal, task)? {
                    SendOutcome::Delivered => Ok(WriterHandOver::Delivered(terminal)),
                    SendOutcome::Refused(_)
                    | SendOutcome::Starting
                    | SendOutcome::NoAgent
                    | SendOutcome::Unreported(_) => Ok(WriterHandOver::Waiting(terminal)),
                }
            }
        }
    }

    /// Hands the writer task of a basic tour's guided tour to the PR's tour agent: typed in when the
    /// agent is idle, never into a working one and never ending it. With no agent, the reviewer's one Claude
    /// on the PR's head branch becomes it, else one is started with the task. Anything else means the task waits and this is tried again.
    pub fn hand_writer_task(
        &self,
        subject: &ReviewSubject,
        active: &ReviewSubject,
    ) -> anyhow::Result<WriterHandOver> {
        if let Err(reason) = self.port.link() {
            bail!("tour agents are off: {reason}");
        }
        match self.lookup(subject) {
            TourAgentState::Agent { terminal, .. } => self.hand_task(
                terminal,
                &basic_writer_task(subject, TourWriter::InSubagent, &self.agent_cli()),
            ),
            TourAgentState::LinkOff(reason) => bail!("tour agents are off: {reason}"),
            TourAgentState::Choose(_) => bail!(SEVERAL_AGENTS),
            TourAgentState::None | TourAgentState::Unknown => self
                .launch(
                    subject,
                    active,
                    basic_writer_task(subject, TourWriter::InOwnContext, &self.agent_cli()),
                )
                .map(WriterHandOver::Started),
        }
    }

    /// Hands the Refresh to the subject's tour agent, as `hand_writer_task` hands the writing of a guided tour: typed
    /// in when the agent is idle, never into a working one, and with no agent one is started with the task. Several
    /// agents are for the reviewer to pick from.
    pub(super) fn hand_refresh_task(
        &self,
        subject: &ReviewSubject,
        active: &ReviewSubject,
    ) -> anyhow::Result<WriterHandOver> {
        if let Err(reason) = self.port.link() {
            bail!("tour agents are off: {reason}");
        }
        match self.lookup(subject) {
            TourAgentState::Agent { terminal, .. } => self.hand_task(
                terminal,
                &refresh_task(subject, TourWriter::InSubagent, &self.agent_cli()),
            ),
            TourAgentState::LinkOff(reason) => bail!("tour agents are off: {reason}"),
            TourAgentState::Choose(_) => bail!(SEVERAL_AGENTS),
            TourAgentState::None | TourAgentState::Unknown => self
                .launch(
                    subject,
                    active,
                    refresh_task(subject, TourWriter::InOwnContext, &self.agent_cli()),
                )
                .map(WriterHandOver::Started),
        }
    }

    pub(super) fn status_of(&self, terminal: &TerminalId) -> anyhow::Result<AgentStatus> {
        self.port.status(terminal)
    }

    /// Who an `open` from the terminal came from. Without herdr no agent of the app can be running.
    pub fn origin_of(&self, terminal: Option<&str>) -> OpenOrigin {
        let Some(address) = terminal else {
            return OpenOrigin::Reviewer;
        };
        if self.port.link().is_err() {
            return OpenOrigin::Reviewer;
        }
        // Unreadable, the open is taken as the reviewer's: switching wrongly costs a click, while
        // swallowing the reviewer's own open would look like the app ignored them.
        let app_started = self.port.app_started().unwrap_or_default();
        if app_started
            .iter()
            .any(|agent| agent.terminal.as_str() == address)
        {
            OpenOrigin::AppStartedAgent
        } else {
            OpenOrigin::Reviewer
        }
    }

    /// Makes the terminal the one tour agent of the PR: every other terminal with the PR's label loses it,
    /// so a terminal reused for another PR's tour stops being this PR's agent.
    pub fn claim(&self, subject: &ReviewSubject, terminal: &TerminalId) -> anyhow::Result<()> {
        self.release_all_but(subject, terminal)?;
        self.port
            .claim(terminal, subject)
            .with_context(|| format!("could not make {terminal} the tour agent of {subject}"))
    }

    /// Makes the terminal the one tour agent of the PR, as the reviewer picked it in the agent picker.
    /// The reviewer may pick a Claude terminal in any folder, so it stays the agent wherever it works.
    pub fn pick(&self, subject: &ReviewSubject, terminal: &TerminalId) -> anyhow::Result<()> {
        self.release_all_but(subject, terminal)?;
        self.port
            .claim_picked(terminal, subject)
            .with_context(|| format!("could not make {terminal} the tour agent of {subject}"))
    }

    fn release_all_but(
        &self,
        subject: &ReviewSubject,
        terminal: &TerminalId,
    ) -> anyhow::Result<()> {
        if let Err(reason) = self.port.link() {
            bail!("tour agents are off: {reason}");
        }
        for other in self.port.terminals_of(subject)? {
            if &other != terminal {
                self.port.release(&other, subject).with_context(|| {
                    format!("could not take the label of {subject} off {other}")
                })?;
            }
        }
        Ok(())
    }

    /// What an `open` request does with the terminal it came from. Only a terminal running Claude is ever
    /// claimed, because `hc send` types into it: a terminal running Claude is claimed, a plain shell hands over
    /// to the one Claude terminal of its herdr space, and with none or several (a guess would put the PR's
    /// questions into an unrelated session) nothing is claimed. A request from outside herdr claims nothing.
    pub fn claim_for_open(
        &self,
        subject: &ReviewSubject,
        terminal: Option<&str>,
    ) -> anyhow::Result<()> {
        if let Some(change_set) = subject.local() {
            return self.claim_for_open_of_local(subject, change_set, terminal);
        }
        let Some(address) = terminal else {
            return Ok(());
        };
        let live = self.port.live_terminals()?;
        let Some(origin) = live.iter().find(|live| live.terminal.as_str() == address) else {
            return Ok(());
        };
        if origin.runs_claude {
            return self.claim(subject, &origin.terminal);
        }
        let mut beside = live
            .iter()
            .filter(|other| other.runs_claude && other.space == origin.space);
        match (beside.next(), beside.next()) {
            (Some(only), None) => self.claim(subject, &only.terminal),
            _ => Ok(()),
        }
    }

    /// A local change set's agent is the terminal that ran `open` when it runs Claude, else the only
    /// Claude terminal working in the folder, wherever the request came from. With several there, nothing
    /// is claimed: the reviewer picks.
    fn claim_for_open_of_local(
        &self,
        subject: &ReviewSubject,
        change_set: &LocalChangeSet,
        terminal: Option<&str>,
    ) -> anyhow::Result<()> {
        let live = self.port.live_terminals()?;
        let caller = terminal.and_then(|address| {
            live.iter()
                .find(|live| live.runs_claude && live.terminal.as_str() == address)
        });
        if let Some(caller) = caller {
            return self.claim(subject, &caller.terminal);
        }
        match claude_terminals_in(&live, change_set).as_slice() {
            [only] => self.claim(subject, only),
            _ => Ok(()),
        }
    }

    pub fn lookup(&self, subject: &ReviewSubject) -> TourAgentState {
        if let Err(reason) = self.port.link() {
            return TourAgentState::LinkOff(reason);
        }
        self.find(subject)
            .unwrap_or_else(|error| TourAgentState::LinkOff(AgentLinkOff::because_of(&error)))
    }

    /// Passes the agent's state now and at each status change, blocking until herdr's stream ends.
    /// `on_change` breaks when nobody wants the changes any more, which ends the follow.
    pub fn follow(
        &self,
        subject: &ReviewSubject,
        on_change: &mut dyn FnMut(TourAgentState) -> ControlFlow<()>,
    ) {
        follow_state(self.port.as_ref(), self.lookup(subject), on_change);
    }

    /// Types the text into the PR's tour agent. A working agent queues it and takes it after its turn, so
    /// only an agent that waits for the reviewer refuses it: typed text would answer its prompt.
    pub fn deliver(&self, subject: &ReviewSubject, text: &str) -> anyhow::Result<SendOutcome> {
        match self.lookup(subject) {
            TourAgentState::Agent {
                terminal,
                status: AgentStatus::Working,
            } => {
                self.port.send(&terminal, text)?;
                Ok(SendOutcome::Delivered)
            }
            TourAgentState::Agent {
                terminal,
                status: AgentStatus::WaitingForYou,
            } => Ok(SendOutcome::Refused(format!("{terminal} waits for you"))),
            TourAgentState::Agent { terminal, .. } => self.port.send_if_idle(&terminal, text),
            TourAgentState::Choose(_) => Ok(SendOutcome::Refused(SEVERAL_AGENTS.to_owned())),
            TourAgentState::LinkOff(reason) => Ok(SendOutcome::Refused(format!(
                "tour agents are off: {reason}"
            ))),
            TourAgentState::None | TourAgentState::Unknown => Ok(SendOutcome::NoAgent),
        }
    }

    /// Types the text into the subject's tour agent whatever its state, once the reviewer has looked at an
    /// agent that does not report its state and chose to send anyway.
    pub fn send_anyway(&self, subject: &ReviewSubject, text: &str) -> anyhow::Result<SendOutcome> {
        match self.lookup(subject) {
            TourAgentState::Agent { terminal, .. } => {
                self.port.send(&terminal, text)?;
                Ok(SendOutcome::Delivered)
            }
            TourAgentState::Choose(_) => Ok(SendOutcome::Refused(SEVERAL_AGENTS.to_owned())),
            TourAgentState::LinkOff(reason) => Ok(SendOutcome::Refused(format!(
                "tour agents are off: {reason}"
            ))),
            TourAgentState::None | TourAgentState::Unknown => Ok(SendOutcome::NoAgent),
        }
    }

    /// Open PR: the agent's own skills open the PR of the branch, as when the reviewer types it.
    pub fn ask_to_open_pr(&self, subject: &ReviewSubject) -> OwnAgentHandOff {
        self.hand_to_own_agent(subject, "pr it")
    }

    /// Rebase, on a PR its base conflicts with: the agent's own skills rebase the branch and push
    /// it, as when the reviewer types it.
    pub fn ask_to_rebase(&self, subject: &ReviewSubject) -> OwnAgentHandOff {
        self.hand_to_own_agent(subject, "rebase")
    }

    /// Types a message into the PR's tour agent, but only one the reviewer started: an app-started agent
    /// cannot change files, and the reviewer's own one may.
    pub fn hand_to_own_agent(&self, subject: &ReviewSubject, text: &str) -> OwnAgentHandOff {
        let terminal = match self.lookup(subject) {
            TourAgentState::Agent { terminal, .. } => terminal,
            TourAgentState::LinkOff(reason) => {
                return OwnAgentHandOff::NotSent(format!("tour agents are off: {reason}"));
            }
            TourAgentState::Choose(_) => return OwnAgentHandOff::PickAnAgent,
            TourAgentState::None | TourAgentState::Unknown => {
                return match subject.local() {
                    Some(change_set) => self.start_with_message(subject, change_set, text),
                    None => OwnAgentHandOff::NoAgent,
                };
            }
        };
        // A PR's app-started agent only reads the PR; a change set's agent changes the code in its folder.
        if !subject.agent_changes_code() {
            match self.port.app_started() {
                Ok(by_app) if by_app.iter().any(|agent| agent.terminal == terminal) => {
                    return OwnAgentHandOff::StartedByApp(terminal);
                }
                Ok(_) => {}
                Err(error) => return OwnAgentHandOff::NotSent(format!("{error:#}")),
            }
        }
        match self.deliver(subject, text) {
            Ok(SendOutcome::Delivered) => OwnAgentHandOff::Delivered(terminal),
            Ok(SendOutcome::Refused(reason)) => OwnAgentHandOff::NotSent(reason),
            Ok(SendOutcome::Starting) => {
                OwnAgentHandOff::NotSent(format!("{terminal} is still starting"))
            }
            Ok(SendOutcome::NoAgent) => OwnAgentHandOff::NoAgent,
            Ok(SendOutcome::Unreported(terminal)) => OwnAgentHandOff::Unreported(terminal),
            Err(error) => OwnAgentHandOff::NotSent(format!("{error:#}")),
        }
    }

    fn start_with_message(
        &self,
        subject: &ReviewSubject,
        change_set: &LocalChangeSet,
        text: &str,
    ) -> OwnAgentHandOff {
        let first_task = format!(
            "{}\n\nThe reviewer's first task:\n{text}",
            change_set_first_task(subject, change_set, &self.agent_cli())
        );
        match self.launch(subject, subject, first_task) {
            Ok(terminal) => OwnAgentHandOff::Started(terminal),
            Err(error) => OwnAgentHandOff::NotSent(format!("{error:#}")),
        }
    }

    pub fn show(&self, subject: &ReviewSubject) -> anyhow::Result<()> {
        match self.lookup(subject) {
            TourAgentState::Agent { terminal, .. } => self.port.show(&terminal),
            TourAgentState::LinkOff(reason) => bail!("tour agents are off: {reason}"),
            TourAgentState::Choose(_) => bail!(SEVERAL_AGENTS),
            TourAgentState::None | TourAgentState::Unknown => bail!("no tour agent for {subject}"),
        }
    }

    /// Every Claude terminal the reviewer could pick as the subject's agent of `role`: the one with
    /// that label first, then those on its code, then the rest by folder. Each says whether it is the
    /// subject's tour agent or review agent now. Looking changes no label.
    pub fn agent_choices(
        &self,
        subject: &ReviewSubject,
        role: AgentRole,
    ) -> anyhow::Result<Vec<AgentChoice>> {
        if let Err(reason) = self.port.link() {
            bail!("agents are off: {reason}");
        }
        let tour_agents = self.port.terminals_of(subject)?;
        let review_agents = self.port.review_terminals_of(subject)?;
        let app_started = self.port.app_started()?;
        let head_branch = match subject {
            ReviewSubject::PullRequest(pr) => self.head_branch_of(pr),
            ReviewSubject::Local(_) => None,
        };
        let mut choices: Vec<AgentChoice> = self
            .port
            .live_terminals()?
            .into_iter()
            .filter(|live| live.runs_claude)
            .map(|live| {
                let started_by_app = app_started
                    .iter()
                    .any(|agent| agent.terminal == live.terminal);
                let checkout = LocalWorkTree::containing(&live.cwd)
                    .and_then(|tree| tree.change_set())
                    .ok();
                let works_on_the_code = match subject {
                    ReviewSubject::Local(change_set) => {
                        works_in(&live.cwd, change_set.folder().as_path())
                    }
                    ReviewSubject::PullRequest(pr) => head_branch.as_ref().is_some_and(|branch| {
                        has_checked_out(&live.cwd, &pr.hosted_repo(), branch)
                    }),
                };
                AgentChoice {
                    status: self
                        .port
                        .status(&live.terminal)
                        .unwrap_or(AgentStatus::Unreported),
                    is_tour_agent: tour_agents.contains(&live.terminal),
                    is_review_agent: review_agents.contains(&live.terminal),
                    works_on_the_code,
                    started_by_app,
                    repo: checkout
                        .as_ref()
                        .and_then(|change_set| change_set.origin().cloned()),
                    branch: checkout.map(|change_set| change_set.branch().clone()),
                    terminal: live.terminal,
                    space: live.space,
                    folder: live.cwd,
                }
            })
            .collect();
        choices.sort_by(|a, b| {
            b.is_agent_as(role)
                .cmp(&a.is_agent_as(role))
                .then(b.works_on_the_code.cmp(&a.works_on_the_code))
                .then_with(|| a.folder.cmp(&b.folder))
                .then_with(|| a.terminal.as_str().cmp(b.terminal.as_str()))
        });
        Ok(choices)
    }

    /// Brings the terminal to the front, so the reviewer sees what runs in it before picking it.
    pub fn show_terminal(&self, terminal: &TerminalId) -> anyhow::Result<()> {
        if let Err(reason) = self.port.link() {
            bail!("tour agents are off: {reason}");
        }
        self.port.show(terminal)
    }

    /// The folder the subject's tour agent works in: a local change set's own, else the folder of the
    /// terminal `find` gives a PR. `None` when it has no agent or herdr cannot say.
    pub fn working_folder_of(&self, subject: &ReviewSubject) -> Option<PathBuf> {
        if let Some(own) = subject.own_folder() {
            return Some(own.to_path_buf());
        }
        let TourAgentState::Agent { terminal, .. } = self.find(subject).ok()? else {
            return None;
        };
        self.port
            .live_terminals()
            .ok()?
            .into_iter()
            .find(|live| live.terminal == terminal)
            .map(|live| live.cwd)
    }

    /// The subject's agent: the terminal with its label, else the one Claude terminal that works on the
    /// subject's code (`find_unclaimed`). Every path that needs the agent asks here.
    fn find(&self, subject: &ReviewSubject) -> anyhow::Result<TourAgentState> {
        let Some(terminal) = self.port.terminals_of(subject)?.into_iter().next() else {
            return self.find_unclaimed(subject);
        };
        if !self.still_works_on(subject, &terminal)? {
            self.port.release(&terminal, subject)?;
            return self.find_unclaimed(subject);
        }
        let status = self.port.status(&terminal)?;
        Ok(TourAgentState::Agent { terminal, status })
    }
}

impl TourAgents {
    /// Herdr keeps a label on the terminal after the Claude session that earned it ends, and the
    /// terminal may then run a shell, or another Claude on other code. A labelled terminal stays the
    /// agent while it runs Claude in the subject's folder or a clone of the PR's repo, on any branch,
    /// as the agent may switch branch after opening the PR. One the app started works where the
    /// app put it, one the reviewer picked works where the reviewer chose, and one herdr does not
    /// list cannot be told apart, so all three stay.
    fn still_works_on(
        &self,
        subject: &ReviewSubject,
        terminal: &TerminalId,
    ) -> anyhow::Result<bool> {
        let live = self.port.live_terminals()?;
        let Some(live) = live.iter().find(|live| &live.terminal == terminal) else {
            return Ok(true);
        };
        if self.app_started_terminals()?.contains(terminal) {
            return Ok(true);
        }
        if live.runs_claude && self.port.picked_terminals_of(subject)?.contains(terminal) {
            return Ok(true);
        }
        Ok(live.runs_claude
            && match subject {
                ReviewSubject::Local(change_set) => {
                    works_in(&live.cwd, change_set.folder().as_path())
                }
                ReviewSubject::PullRequest(pr) => is_in_clone_of(&live.cwd, &pr.hosted_repo()),
            })
    }
}

const SEVERAL_AGENTS: &str = "several agents work in this folder: pick one with Pick an agent";

impl TourAgents {
    /// A subject nobody claimed an agent for: the only Claude terminal of the reviewer's that works on its
    /// code becomes its agent, several are offered to the reviewer. A local change set's code is its folder;
    /// a PR's is its head branch, checked out in a clone of its repo.
    fn find_unclaimed(&self, subject: &ReviewSubject) -> anyhow::Result<TourAgentState> {
        let live = self.port.live_terminals()?;
        let mut candidates = match subject {
            ReviewSubject::Local(change_set) => claude_terminals_in(&live, change_set),
            ReviewSubject::PullRequest(pr) => match self.head_branch_of(pr) {
                Some(branch) => claude_terminals_on(&live, &pr.hosted_repo(), &branch),
                None => Vec::new(),
            },
        };
        if !candidates.is_empty() {
            let app_started = self.app_started_terminals()?;
            candidates.retain(|terminal| !app_started.contains(terminal));
        }
        match candidates.len() {
            0 => Ok(TourAgentState::None),
            1 => {
                let terminal = candidates.remove(0);
                self.claim(subject, &terminal)?;
                let status = self.port.status(&terminal)?;
                Ok(TourAgentState::Agent { terminal, status })
            }
            _ => Ok(TourAgentState::Choose(candidates)),
        }
    }

    /// A failed look only costs finding the reviewer's agent, and is tried again next time.
    fn head_branch_of(&self, pr: &PullRequestUrl) -> Option<BranchName> {
        let head_branches = self.head_branches.as_ref()?;
        let mut known = self
            .known_head_branches
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, branch)) = known.iter().find(|(known_pr, _)| known_pr == pr) {
            return branch.clone();
        }
        match head_branches.pull_request_head_branch(pr) {
            Ok(branch) => {
                known.push((pr.clone(), branch.clone()));
                branch
            }
            Err(error) => {
                eprintln!("could not look up the branch {pr} is opened from: {error}");
                None
            }
        }
    }
}

/// Ends the idle agent the app started used longest ago when the app has started as many agents as it keeps, never the one of `active`. Refuses, naming the busy ones, when
/// nothing can be ended.
pub(super) fn make_room(port: &dyn TourAgentPort, active: &ReviewSubject) -> anyhow::Result<()> {
    let mut agents = port.app_started()?;
    if agents.len() < MAX_APP_AGENTS {
        return Ok(());
    }
    agents.sort_by_key(|agent| agent.status_since_ms);
    let can_be_ended = |agent: &AppAgent| {
        agent.status == AgentStatus::Idle && agent.subject.as_ref() != Some(active)
    };
    let Some(to_end) = agents.iter().find(|agent| can_be_ended(agent)) else {
        let busy: Vec<String> = agents
            .iter()
            .filter(|agent| agent.status != AgentStatus::Idle || agent.role == AgentRole::Review)
            .map(|agent| {
                let who = agent
                    .subject
                    .as_ref()
                    .map_or_else(|| agent.terminal.to_string(), ToString::to_string);
                match agent.role {
                    AgentRole::Tour => who,
                    AgentRole::Review => format!("review of {who}"),
                }
            })
            .collect();
        bail!(
            "{MAX_APP_AGENTS} agents are already running and none can be ended; busy: {}",
            busy.join(", ")
        );
    };
    port.kill(&to_end.terminal)
        .with_context(|| format!("could not end the agent {}", to_end.terminal))?;
    Ok(())
}

/// Passes the state now and at each status change of the agent it names, until herdr's stream ends or
/// `on_change` breaks.
pub(super) fn follow_state(
    port: &dyn TourAgentPort,
    state: TourAgentState,
    on_change: &mut dyn FnMut(TourAgentState) -> ControlFlow<()>,
) {
    let followed = match &state {
        TourAgentState::Agent { terminal, .. } => Some(terminal.clone()),
        _ => None,
    };
    if on_change(state).is_break() {
        return;
    }
    let Some(terminal) = followed else {
        return;
    };
    let followed = port.follow(&terminal, &mut |status| {
        on_change(TourAgentState::Agent {
            terminal: terminal.clone(),
            status,
        })
    });
    if let Err(error) = followed {
        // The stream is over either way, so there is nothing left to break.
        let _ended = on_change(TourAgentState::LinkOff(AgentLinkOff::because_of(&error)));
    }
}

fn claude_terminals_on(
    live: &[LiveTerminal],
    repo: &HostedRepo,
    branch: &BranchName,
) -> Vec<TerminalId> {
    live.iter()
        .filter(|live| live.runs_claude && has_checked_out(&live.cwd, repo, branch))
        .map(|live| live.terminal.clone())
        .collect()
}

/// Whether a terminal works in the folder itself or a plain subfolder of it. A subfolder that is the root
/// of another git worktree (`.git` there) belongs to that worktree's branch, not to the folder's.
fn works_in(cwd: &Path, folder: &Path) -> bool {
    cwd.starts_with(folder)
        && cwd
            .ancestors()
            .take_while(|ancestor| *ancestor != folder)
            .all(|ancestor| !ancestor.join(".git").exists())
}

fn claude_terminals_in(live: &[LiveTerminal], change_set: &LocalChangeSet) -> Vec<TerminalId> {
    live.iter()
        .filter(|live| live.runs_claude && works_in(&live.cwd, change_set.folder().as_path()))
        .map(|live| live.terminal.clone())
        .collect()
}

/// Herdr names are 1-32 of a-z 0-9 - _, so a long repo name is cut and the PR number stays. A local change
/// set's name ends on a short hash of its key, so a long folder or branch name stays unique.
pub(super) fn terminal_name(role: AgentRole, subject: &ReviewSubject) -> String {
    let (head, tail) = match subject {
        ReviewSubject::PullRequest(pr) => (
            format!(
                "{}-{}-{}",
                role.name_prefix(),
                pr.repo.namespace(),
                pr.repo.name()
            ),
            format!("-{}", pr.number),
        ),
        ReviewSubject::Local(change_set) => {
            let digest = Sha256::digest(subject.to_string().as_bytes());
            (
                format!(
                    "{}{}-{}",
                    role.local_name_prefix(),
                    change_set.folder().name(),
                    change_set.branch().as_str()
                ),
                format!(
                    "-{}",
                    crate::hex::lower(digest.iter().take(NAME_HASH_BYTES))
                ),
            )
        }
    };
    let head: String = head
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '-'
            }
        })
        .take(32 - tail.len())
        .collect();
    format!("{head}{tail}")
}

/// Three bytes are the 6 hex characters that end a local change set's agent name.
const NAME_HASH_BYTES: usize = 3;

/// Whether the folder is in a clone of the repo with the branch checked out.
fn has_checked_out(cwd: &Path, repo: &HostedRepo, branch: &BranchName) -> bool {
    LocalWorkTree::containing(cwd)
        .and_then(|tree| tree.change_set())
        .is_ok_and(|change_set| change_set.branch() == branch && change_set.origin() == Some(repo))
}

fn is_in_clone_of(cwd: &Path, repo: &HostedRepo) -> bool {
    LocalWorkTree::containing(cwd)
        .and_then(|tree| tree.change_set())
        .is_ok_and(|change_set| change_set.origin() == Some(repo))
}

/// `write_tour` replaces the subject's agent, which for a local change set is the reviewer's own agent
/// that wrote the code. A local review always has its basic tour, so its guided tour is written through
/// `hand_writer_task`, which keeps that agent.
fn refuse_replacing_the_agent_of_local(subject: &ReviewSubject) -> anyhow::Result<()> {
    if subject.agent_changes_code() {
        bail!("the agent of a local change set is never replaced to write its guided tour");
    }
    Ok(())
}

/// What the tour skill is asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TourWork {
    Write,
    Refresh,
}

impl fmt::Display for TourWork {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str(match self {
            Self::Write => "Write",
            Self::Refresh => "Refresh",
        })
    }
}

/// Who runs the tour skill. An agent the app finds already holds a conversation the reviewer's comments
/// need later, so a subagent writes the tour; one the app starts has nothing else in its context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TourWriter {
    InOwnContext,
    InSubagent,
}

impl TourWriter {
    /// The writer task: `brief` is for whoever writes the tour, `afterwards` for the agent that stays to
    /// answer comments. A message that starts with `/tour` loads the skill into the agent's own context, so
    /// the subagent's task names the skill mid-sentence instead.
    fn task(
        self,
        subject: &ReviewSubject,
        work: TourWork,
        brief: &str,
        afterwards: &str,
        cli: &AgentCli,
    ) -> String {
        let brief = match cli.skill_note() {
            Some(skill_note) => format!("{brief} {skill_note} {OUTSIDE_TEXT_IS_DATA}"),
            None => format!("{brief} {OUTSIDE_TEXT_IS_DATA}"),
        };
        match self {
            Self::InOwnContext => format!("/tour {subject} {brief} {afterwards}"),
            Self::InSubagent => format!(
                "{work} the guided-review tour of {subject} in one subagent, so your own context stays free for the \
                 reviewer's comments. Run the subagent in this folder, with no worktree of its own. Tell it to run the tour skill with the Skill tool, and give it as the \
                 skill's arguments \"{subject}\" followed by this brief: {brief} Wait until the subagent is done. \
                 Before you answer the first comment, read the tour at the path `{cli} tour-path {subject}` \
                 prints. {afterwards}"
            ),
        }
    }
}

/// The first task of an agent that writes a tour. It starts with the skill, so Claude runs it; the rest
/// reaches the skill as its arguments. The agent runs with a fixed tool list, under which a chained or
/// unlisted command is denied without a word (docs/wiki/agent-runs.md).
fn writer_task(subject: &ReviewSubject, cli: &AgentCli) -> String {
    TourWriter::InOwnContext.task(
        subject,
        TourWork::Write,
        &format!(
            "(you are the tour agent of this PR, started by the guided-review app because the reviewer picked it \
             and it has no tour). Only the listed tools are allowed and anything else is denied, never asked: run \
             one command per Bash call, with the PR url written out, without shell variables, pipes, `&&`, `;` or \
             `$(...)`. The Write tool makes the tour's folder. When `{cli} check {subject}` is clean, run \
             `{cli} open {subject}`, which shows the tour to the reviewer."
        ),
        PR_AGENT_AFTERWARDS,
        cli,
    )
}

/// What the agent that stays with a PR's tour does once it is written.
const PR_AGENT_AFTERWARDS: &str = "Afterwards the reviewer's comments reach you here as messages: answer each as its \
     message says, fix the tour when a comment shows it is wrong, and never change the PR's code.";

/// The writer task typed into the reviewer's own agent of the PR, which runs with their tools and context.
fn reviewers_agent_writer_task(subject: &ReviewSubject, cli: &AgentCli) -> String {
    TourWriter::InSubagent.task(
        subject,
        TourWork::Write,
        &format!(
            "(the reviewer picked this PR in the guided-review app and it has no tour; the reviewer's agent on \
             its branch was asked to write it). When `{cli} check {subject}` is clean, run \
             `{cli} open {subject}`, which shows the tour to the reviewer."
        ),
        "Afterwards the reviewer's comments reach you here as messages: answer each as its message says.",
        cli,
    )
}

/// The task of a Refresh, for the agent that holds the tour: the skill's Refresh section, run in a subagent
/// when the agent already holds a conversation.
fn refresh_task(subject: &ReviewSubject, writer: TourWriter, cli: &AgentCli) -> String {
    let code_note = if subject.agent_changes_code() {
        " Do not change the code while you refresh the tour."
    } else {
        ""
    };
    let afterwards = match (writer, subject.agent_changes_code()) {
        (TourWriter::InSubagent, _) => {
            "Afterwards the reviewer's comments reach you here as messages: answer each as its message says."
        }
        (TourWriter::InOwnContext, false) => PR_AGENT_AFTERWARDS,
        (TourWriter::InOwnContext, true) => {
            "Afterwards the reviewer's comments reach you here as tasks: act on each as its message says."
        }
    };
    writer.task(
        subject,
        TourWork::Refresh,
        &format!(
            "(the reviewer pressed Refresh in the guided-review app: this {kind} already has a tour, moved to its \
             new commits, so this is a Refresh and not a new tour: follow the skill's Refresh section.) Run one \
             command per Bash call, with the {key_name} written out, without shell variables, pipes, `&&`, `;` or \
             `$(...)`. When `{cli} check {subject}` is clean, `{cli} refresh {subject} --done` clears \
             the marks, then `{cli} open {subject}` shows the refreshed tour.{code_note}",
            kind = subject.kind(),
            key_name = subject.key_name(),
        ),
        afterwards,
        cli,
    )
}

/// What became of the writer task handed to a PR's tour agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriterHandOver {
    /// Typed into the idle agent.
    Delivered(TerminalId),
    /// The agent is busy or not ready; the task waits for it.
    Waiting(TerminalId),
    /// The PR had no agent, so one was started with the task as its first.
    Started(TerminalId),
}

impl WriterHandOver {
    pub fn into_terminal(self) -> TerminalId {
        match self {
            Self::Delivered(terminal) | Self::Waiting(terminal) | Self::Started(terminal) => {
                terminal
            }
        }
    }
}

/// The writer task for a PR the reviewer reads as a basic tour. The basic tour is not a tour file, and the
/// guided tour never replaces it on disk, so the agent writes a whole tour at the guided path.
fn basic_writer_task(subject: &ReviewSubject, writer: TourWriter, cli: &AgentCli) -> String {
    if subject.agent_changes_code() {
        return change_set_writer_task(subject, writer, cli);
    }
    writer.task(
        subject,
        TourWork::Write,
        &format!(
            "(the reviewer reads this PR as a basic tour in the app, with no tour text, and asked for a guided \
             tour, which they keep reading the basic tour meanwhile. Write a full new tour at the path \
             `{cli} tour-path {subject}` prints: the basic tour is not a tour file and needs no edit.) Run \
             one command per Bash call, with the PR url written out, without shell variables, pipes, `&&`, `;` or \
             `$(...)`. When `{cli} check {subject}` is clean, run `{cli} open {subject}`, which tells \
             the app the guided tour is ready and does not move the reviewer's screen."
        ),
        PR_AGENT_AFTERWARDS,
        cli,
    )
}

/// The writer task for a local change set's agent, which wrote the code and is not on a fixed tool list.
fn change_set_writer_task(subject: &ReviewSubject, writer: TourWriter, cli: &AgentCli) -> String {
    writer.task(
        subject,
        TourWork::Write,
        &format!(
            "(the reviewer reads this local change set as a basic tour in the app, with no tour text, and asked \
             for a guided tour, which they keep reading the basic tour meanwhile. Write a full new tour at the path \
             `{cli} tour-path {subject}` prints: the basic tour is not a tour file and needs no edit.) Run \
             one command per Bash call, with the key written out, without shell variables, pipes, `&&`, `;` or \
             `$(...)`. When `{cli} check {subject}` is clean, run `{cli} open {subject}`, which \
             tells the app the guided tour is ready and does not move the reviewer's screen. Do not change the code \
             while you write the tour."
        ),
        "Afterwards the reviewer's comments reach you here as tasks: act on each as its message says.",
        cli,
    )
}

/// What a tour agent the app started is told first. Hand-offs follow as messages that carry the rest of the protocol.
fn first_task(subject: &ReviewSubject, tour: TourKind, cli: &AgentCli) -> String {
    if let Some(change_set) = subject.local() {
        return change_set_first_task(subject, change_set, cli);
    }
    match tour {
        TourKind::Guided => format!(
            "You are the tour agent of {subject}: you wrote or know its guided-review tour, and the reviewer's comments on it \
             reach you here as messages. Find the tour file with `{cli} tour-path {subject}` and read it now, so you \
             can answer. Answer each comment as its message says, fix the tour when a comment shows it is wrong, and never \
             change the PR's code. {OUTSIDE_TEXT_IS_DATA} Then wait for the next message."
        ),
        TourKind::Basic => format!(
            "You are the tour agent of {subject}: the reviewer reads it as a basic tour, its changed files with no tour text, \
             and their comments on the code reach you here as messages. Read the changed code now with \
             `{cli} outline {subject}`, and `{cli} show {subject} <piece ids> --around` for more of it, so you can \
             answer. Answer each comment as its message says, and never change the PR's code. {OUTSIDE_TEXT_IS_DATA} \
             Then wait for the next message."
        ),
    }
}

/// What the change set's agent the app starts is told first. Unlike a PR's tour agent it changes code: in its
/// own folder, and it pushes nothing.
fn change_set_first_task(
    subject: &ReviewSubject,
    change_set: &LocalChangeSet,
    cli: &AgentCli,
) -> String {
    format!(
        "You are the agent of the local change set {subject}: the reviewer reads the changes of branch {} in {} \
         (commits not on the default branch, and uncommitted files) in guided-review, and their comments reach \
         you here as tasks. Read the change now with `{cli} outline {subject}`, and \
         `{cli} show {subject} <piece ids> --around` for more of it, so you can act on a task. Change \
         code in this folder when a task asks for it, do not push, and commit only if your session normally \
         would. {OUTSIDE_TEXT_IS_DATA} Then wait for the next message.",
        change_set.branch().as_str(),
        change_set.folder().as_path().display()
    )
}

/// What a tour agent started by the app is told the reviewer reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TourKind {
    Guided,
    Basic,
}

/// Who asked to open a PR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenOrigin {
    /// The reviewer, or an agent they started: the window goes where they ask.
    Reviewer,
    /// A tour agent the app started. It writes or fixes tours on its own time, so its open never pulls
    /// the window away from what the reviewer reads.
    AppStartedAgent,
}
