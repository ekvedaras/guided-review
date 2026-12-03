//! The tour agent port over herdr's `hc` CLI, and `herdr-app` to show a terminal.

use std::ffi::OsStr;
use std::io::{BufRead, BufReader};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use anyhow::{Context, bail};
use serde_json::Value;

use crate::agent_cli::AgentCli;
use crate::claude_cli::{review_agent_denied_tools, review_agent_tools, tour_agent_tools};
use crate::json::at;
use crate::platform::{HerdrRaise, Os, RaiseFailed};
use crate::review_subject::ReviewSubject;
use crate::viewer::{
    AgentLinkOff, AgentRole, AgentStatus, AppAgent, HerdrRefused, LiveTerminal, ReviewAgentStart,
    SendOutcome, TerminalId, TourAgentPort, TourAgentStart,
};

const APP_LABEL: &str = "app=guided-review";
const STARTED_BY_APP_LABEL: &str = "gr.started-by=app";
/// Names the subject the reviewer picked the terminal for as its tour agent.
const PICKED_LABEL_KEY: &str = "gr.picked";

/// The herdr-app space every agent the app starts is shown in, one tab each. Herdr-app shows a terminal
/// labelled `herdr.space=<id>`, making a space or tab for an id it does not know, so the agents are
/// placed while the window is closed too.
const AGENTS_SPACE: &str = "guided-review";
/// Not plain "guided-review": a space nobody named is called after its repo, and the maintainer's own
/// space of this repo already is.
const AGENTS_SPACE_NAME: &str = "guided-review agents";

/// Herdr-app takes up a newly labelled terminal a moment after `hc run` returns; until then it knows
/// no space or tab to name.
const ADOPTION_TRIES: u32 = 30;
const ADOPTION_WAIT: Duration = Duration::from_millis(100);

pub struct HcTourAgents {
    hc: PathBuf,
    herdr_app: PathBuf,
    /// Where the agents the app starts may write tours.
    tours: PathBuf,
    herdr_raise: HerdrRaise,
    /// Where the raise program is looked up; a stand-in in tests.
    herdr_raise_program: PathBuf,
    /// The `PATH` an agent the app starts runs with.
    agents_path: String,
    cli: AgentCli,
}

impl HcTourAgents {
    /// Agents that write their tours in `tours`.
    pub fn new(tours: PathBuf) -> Self {
        let agents_path = crate::platform::running_binary().map_or_else(
            |_| std::env::var("PATH").unwrap_or_default(),
            |own| Self::path_for_agents(&own, std::env::var_os("PATH").as_deref()),
        );
        Self::with_binaries(PathBuf::from("hc"), PathBuf::from("herdr-app"), tours)
            .giving_agents_path(&agents_path)
            .agents_running_guided_review_as(AgentCli::of_running_app())
    }

    pub fn with_binaries(hc: PathBuf, herdr_app: PathBuf, tours: PathBuf) -> Self {
        let herdr_raise = Os::RUNNING.herdr_raise();
        Self {
            hc,
            herdr_app,
            tours,
            herdr_raise,
            herdr_raise_program: PathBuf::from(herdr_raise.program),
            agents_path: String::new(),
            cli: AgentCli::OnPath,
        }
    }

    /// Raises Herdr as `os` does, running `program` in place of that OS's raise program.
    pub fn raising_herdr_with(mut self, os: Os, program: PathBuf) -> Self {
        self.herdr_raise = os.herdr_raise();
        self.herdr_raise_program = program;
        self
    }

    pub fn giving_agents_path(mut self, path: &str) -> Self {
        path.clone_into(&mut self.agents_path);
        self
    }

    pub fn agents_running_guided_review_as(mut self, cli: AgentCli) -> Self {
        self.cli = cli;
        self
    }

    /// Herdr starts a terminal with its server's environment, not the app's, and Claude's Bash tool
    /// looks commands up in it: without the folder of the running `guided-review` in front, an agent
    /// may find no `guided-review` at all, or another one earlier on `PATH` than the build that
    /// started it (docs/wiki/agent-runs.md).
    pub fn path_for_agents(guided_review: &Path, path: Option<&OsStr>) -> String {
        let mut folders: Vec<PathBuf> =
            path.map_or_default(|path| std::env::split_paths(path).collect());
        if let Some(own) = guided_review.parent() {
            folders.retain(|folder| folder != own);
            folders.insert(0, own.to_owned());
        }
        folders
            .iter()
            .map(|folder| folder.display().to_string())
            .collect::<Vec<_>>()
            .join(":")
    }

    fn hc(&self, args: &[&str]) -> anyhow::Result<Value> {
        let output = Command::new(&self.hc)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .with_context(|| format!("could not run `hc {}`", args.join(" ")))?;
        if !output.status.success() {
            return Err(HerdrRefused {
                command: args.join(" "),
                reason: herdr_words(&output.stderr),
            }
            .into());
        }
        if output.stdout.iter().all(u8::is_ascii_whitespace) {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&output.stdout)
            .with_context(|| format!("`hc {}` did not answer JSON", args.join(" ")))
    }
}

/// What `hc ls --json` names the Claude Code program in `agent`.
const CLAUDE_AGENT: &str = "claude-code";
const CLAUDE_PROGRAM: &str = "claude";

/// `where` reads `<space> / <tab>`.
fn space_of(place: &str) -> &str {
    place
        .rsplit_once(" / ")
        .map_or(place, |(space, _tab)| space)
}

fn label_of(role: AgentRole, subject: &ReviewSubject) -> String {
    format!("{}={subject}", role.label_key(subject))
}

/// The subject a terminal is an agent of, and in which role, read from its labels.
fn subject_labelled_in(terminal: &Value) -> Option<(AgentRole, ReviewSubject)> {
    AgentRole::label_keys().find_map(|(key, role)| {
        let subject = at(terminal, &format!("/labels/{key}"))
            .as_str()?
            .parse()
            .ok()?;
        Some((role, subject))
    })
}

fn state_of(terminal: &Value) -> AgentStatus {
    let reported = match at(terminal, "/status") {
        Value::String(state) => Some(state.as_str()),
        status => at(status, "/state").as_str(),
    };
    AgentStatus::from_herdr(reported)
}

/// The status an event line reports for the terminal: the snapshot `hc events` starts with lists terminals,
/// and each change after it is a JSON-RPC `status` event naming one.
fn status_in(line: &Value, address: &str) -> Option<AgentStatus> {
    let snapshot = at(line, "/terminals")
        .as_array()
        .and_then(|terminals| terminals.iter().find(|t| at(t, "/address") == address))
        .map(state_of);
    let change = (at(line, "/params/type") == "status" && at(line, "/params/terminal") == address)
        .then(|| AgentStatus::from_herdr(at(line, "/params/data/status/state").as_str()));
    snapshot.or(change)
}

impl TourAgentPort for HcTourAgents {
    fn agent_cli(&self) -> AgentCli {
        self.cli.clone()
    }

    fn link(&self) -> Result<(), AgentLinkOff> {
        match self.hc(&["server", "status", "--json"]) {
            Ok(_) => Ok(()),
            Err(_) if self.hc_is_missing() => Err(AgentLinkOff::HcMissing),
            Err(_) => Err(AgentLinkOff::ServerNotRunning),
        }
    }

    fn terminals_of(&self, subject: &ReviewSubject) -> anyhow::Result<Vec<TerminalId>> {
        self.terminals_with(AgentRole::Tour, subject)
    }

    fn review_terminals_of(&self, subject: &ReviewSubject) -> anyhow::Result<Vec<TerminalId>> {
        self.terminals_with(AgentRole::Review, subject)
    }

    fn live_terminals(&self) -> anyhow::Result<Vec<LiveTerminal>> {
        let listed = self.hc(&["ls", "--json"])?;
        Ok(at(&listed, "/terminals")
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|terminal| {
                let address = at(terminal, "/address").as_str()?;
                Some(LiveTerminal {
                    terminal: TerminalId::new(address),
                    runs_claude: at(terminal, "/agent") == CLAUDE_AGENT
                        || self.runs_claude_unreported(address),
                    space: space_of(at(terminal, "/where").as_str()?).to_owned(),
                    // A terminal herdr gives no cwd is in no folder, so it is never taken for a change
                    // set's agent: an empty path starts with no folder.
                    cwd: at(terminal, "/cwd").as_str().map_or_default(PathBuf::from),
                })
            })
            .collect())
    }

    fn claim(&self, terminal: &TerminalId, subject: &ReviewSubject) -> anyhow::Result<()> {
        self.hc(&[
            "label",
            terminal.as_str(),
            APP_LABEL,
            &label_of(AgentRole::Tour, subject),
        ])
        .map(drop)
    }

    fn claim_picked(&self, terminal: &TerminalId, subject: &ReviewSubject) -> anyhow::Result<()> {
        self.hc(&[
            "label",
            terminal.as_str(),
            APP_LABEL,
            &label_of(AgentRole::Tour, subject),
            &format!("{PICKED_LABEL_KEY}={subject}"),
        ])
        .map(drop)
    }

    fn picked_terminals_of(&self, subject: &ReviewSubject) -> anyhow::Result<Vec<TerminalId>> {
        self.terminals_labelled(&format!("{PICKED_LABEL_KEY}={subject}"))
    }

    fn release(&self, terminal: &TerminalId, subject: &ReviewSubject) -> anyhow::Result<()> {
        let emptied = format!("{}=", subject.agent_label_key());
        let unpicked = format!("{PICKED_LABEL_KEY}=");
        self.hc(&["label", terminal.as_str(), &emptied, &unpicked])
            .map(drop)
    }

    fn claim_review(&self, terminal: &TerminalId, subject: &ReviewSubject) -> anyhow::Result<()> {
        self.hc(&[
            "label",
            terminal.as_str(),
            APP_LABEL,
            &label_of(AgentRole::Review, subject),
        ])
        .map(drop)
    }

    fn release_review(&self, terminal: &TerminalId, subject: &ReviewSubject) -> anyhow::Result<()> {
        let emptied = format!("{}=", AgentRole::Review.label_key(subject));
        self.hc(&["label", terminal.as_str(), &emptied]).map(drop)
    }

    fn status(&self, terminal: &TerminalId) -> anyhow::Result<AgentStatus> {
        let got = self.hc(&["get", terminal.as_str(), "--json"])?;
        Ok(state_of(&got))
    }

    fn follow(
        &self,
        terminal: &TerminalId,
        on_status: &mut dyn FnMut(AgentStatus) -> ControlFlow<()>,
    ) -> anyhow::Result<()> {
        let mut events = Command::new(&self.hc)
            .args(["events", "--json", "--terminal", terminal.as_str()])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("could not run `hc events`")?;
        let stdout = events
            .stdout
            .take()
            .context("`hc events` gave no output to read")?;
        let mut last = None;
        for line in BufReader::new(stdout).lines() {
            let line = line.context("could not read `hc events`")?;
            let Ok(json) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let Some(status) = status_in(&json, terminal.as_str()) else {
                continue;
            };
            if last != Some(status) {
                last = Some(status);
                if on_status(status).is_break() {
                    events.kill().context("could not stop `hc events`")?;
                    events.wait().context("`hc events` did not end")?;
                    return Ok(());
                }
            }
        }
        events.wait().context("`hc events` did not end cleanly")?;
        Ok(())
    }

    fn send_if_idle(&self, terminal: &TerminalId, text: &str) -> anyhow::Result<SendOutcome> {
        let output = Command::new(&self.hc)
            .args(["send", terminal.as_str(), "--if", "idle", text])
            .stdin(Stdio::null())
            .output()
            .context("could not run `hc send`")?;
        if output.status.success() {
            return Ok(SendOutcome::Delivered);
        }
        let refusal: Value = serde_json::from_slice(&output.stderr).unwrap_or(Value::Null);
        // Herdr waits for a new terminal's screen to settle before it types into it; a Claude busy with
        // the first task from its command line can outlast that wait.
        if at(&refusal, "/error/kind") == "unavailable" {
            return Ok(SendOutcome::Starting);
        }
        if at(&refusal, "/error/kind") != "status_mismatch" {
            bail!(
                "herdr did not type it into {terminal}: {}",
                herdr_words(&output.stderr)
            );
        }
        let reason = at(&refusal, "/error/message")
            .as_str()
            .unwrap_or("the agent is not idle");
        // Herdr keeps an agent at `done` after a turn until someone looks at the terminal, and `--if idle`
        // refuses it, so an agent running in the background would never take a comment.
        if reason.contains(" is done, not idle") {
            self.send(terminal, text)?;
            return Ok(SendOutcome::Delivered);
        }
        if reason.contains(" is silent, not idle") {
            return Ok(SendOutcome::Unreported(terminal.clone()));
        }
        Ok(SendOutcome::Refused(reason.to_owned()))
    }

    fn send(&self, terminal: &TerminalId, text: &str) -> anyhow::Result<()> {
        self.hc(&["send", terminal.as_str(), text]).map(drop)
    }

    fn show(&self, terminal: &TerminalId) -> anyhow::Result<()> {
        let got = self.hc(&["get", terminal.as_str(), "--json"])?;
        if at(&got, "/labels/gr.started-by") == "app" {
            self.place_in_agents_space(terminal, &got)?;
        }
        let output = self.herdr_app(&["do", "agent.focus", "--terminal", terminal.as_str()])?;
        if !output.status.success() {
            bail!(
                "`herdr-app do agent.focus` failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        self.bring_herdr_to_the_front()
    }

    fn app_started(&self) -> anyhow::Result<Vec<AppAgent>> {
        let listed = self.hc(&[
            "ls",
            "--label",
            APP_LABEL,
            "--label",
            STARTED_BY_APP_LABEL,
            "--json",
        ])?;
        at(&listed, "/terminals")
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|terminal| at(terminal, "/address").as_str())
            .map(|address| {
                let got = self.hc(&["get", address, "--json"])?;
                let labelled = subject_labelled_in(&got);
                Ok(AppAgent {
                    terminal: TerminalId::new(address),
                    role: labelled.as_ref().map_or(AgentRole::Tour, |(role, _)| *role),
                    subject: labelled.map(|(_, subject)| subject),
                    status: state_of(&got),
                    status_since_ms: at(&got, "/status_ms").as_u64().unwrap_or(0),
                })
            })
            .collect()
    }

    fn start(&self, start: &TourAgentStart) -> anyhow::Result<TerminalId> {
        let tools = tour_agent_tools(
            &start.folder,
            &self.tours,
            start.summary_skill.as_deref(),
            &self.cli,
        );
        self.run_agent(&RunAgent {
            role: AgentRole::Tour,
            subject: &start.subject,
            name: &start.name,
            folder: &start.folder,
            first_task: &start.first_task,
            tools: &tools,
            denied_tools: None,
        })
    }

    fn start_review(&self, start: &ReviewAgentStart) -> anyhow::Result<TerminalId> {
        let tools = review_agent_tools(
            &start.place,
            &start.findings,
            start.skill.as_deref(),
            &self.cli,
        );
        self.run_agent(&RunAgent {
            role: AgentRole::Review,
            subject: &start.subject,
            name: &start.name,
            folder: start.place.folder(),
            first_task: &start.first_task,
            tools: &tools,
            denied_tools: Some(&review_agent_denied_tools()),
        })
    }

    fn kill(&self, terminal: &TerminalId) -> anyhow::Result<()> {
        self.hc(&["kill", terminal.as_str()]).map(drop)
    }

    fn screen_lines(&self, terminal: &TerminalId, count: usize) -> anyhow::Result<Vec<String>> {
        let read = self.hc(&[
            "read",
            terminal.as_str(),
            "--json",
            "--lines",
            &count.to_string(),
        ])?;
        let text = at(&read, "/text").as_str().unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        let work: Vec<&str> = above_claudes_prompt_box(&lines)
            .iter()
            .map(|line| line.trim_end())
            .filter(|line| !line.is_empty())
            .collect();
        Ok(work
            .iter()
            .skip(work.len().saturating_sub(count))
            .map(|line| (*line).to_owned())
            .collect())
    }
}

/// What herdr said on stderr, in words: the message of its JSON error, or the text as it is.
fn herdr_words(stderr: &[u8]) -> String {
    let said = String::from_utf8_lossy(stderr);
    serde_json::from_str::<Value>(&said)
        .ok()
        .and_then(|error| at(&error, "/error/message").as_str().map(str::to_owned))
        .unwrap_or_else(|| said.trim().to_owned())
}

/// Claude keeps its prompt box and status bar at the bottom of a screen of mostly blank rows, so the
/// last lines of its screen show none of its work. The box starts with a rule over the `❯` line.
fn above_claudes_prompt_box<'a>(lines: &'a [&'a str]) -> &'a [&'a str] {
    let is_rule = |line: &str| {
        let line = line.trim();
        !line.is_empty() && line.chars().all(|c| c == '─')
    };
    let box_top = lines.windows(2).rposition(|pair| match pair {
        [rule, prompt] => is_rule(rule) && prompt.trim_start().starts_with('❯'),
        _ => false,
    });
    box_top.and_then(|top| lines.get(..top)).unwrap_or(lines)
}

/// What came of asking herdr-app to name an agent's space and tab.
enum Naming {
    Named,
    NotTakenUpYet,
    /// No window to ask, or it refused: the agent runs on unnamed, which is no reason to fail its start.
    GivenUp,
}

/// What `hc run` starts an agent with.
struct RunAgent<'a> {
    role: AgentRole,
    subject: &'a ReviewSubject,
    name: &'a str,
    folder: &'a Path,
    first_task: &'a str,
    tools: &'a str,
    denied_tools: Option<&'a str>,
}

impl HcTourAgents {
    fn terminals_with(
        &self,
        role: AgentRole,
        subject: &ReviewSubject,
    ) -> anyhow::Result<Vec<TerminalId>> {
        self.terminals_labelled(&label_of(role, subject))
    }

    fn terminals_labelled(&self, label: &str) -> anyhow::Result<Vec<TerminalId>> {
        let listed = self.hc(&["ls", "--label", APP_LABEL, "--label", label, "--json"])?;
        Ok(at(&listed, "/terminals")
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|terminal| at(terminal, "/address").as_str())
            .map(TerminalId::new)
            .collect())
    }

    fn run_agent(&self, agent: &RunAgent) -> anyhow::Result<TerminalId> {
        let folder = agent.folder.display().to_string();
        let subject_label = label_of(agent.role, agent.subject);
        let path = format!("PATH={}", self.agents_path);
        let tab = agent.name;
        let space_label = format!("herdr.space={AGENTS_SPACE}");
        let tab_label = format!("herdr.tab={tab}");
        let mut args = vec![
            "run",
            "--bg",
            "--json",
            "--outlive-parent",
            "--no-parent",
            "--name",
            tab,
            "--cwd",
            &folder,
            "--label",
            APP_LABEL,
            "--label",
            &subject_label,
            "--label",
            STARTED_BY_APP_LABEL,
            "--label",
            &space_label,
            "--label",
            &tab_label,
            "--",
            "env",
            &path,
            "claude",
            agent.first_task,
            "--permission-mode",
            "auto",
            "--allowedTools",
            agent.tools,
        ];
        if let Some(denied) = agent.denied_tools {
            args.extend(["--disallowedTools", denied]);
        }
        let started = self.hc(&args)?;
        let address = at(&started, "/address")
            .as_str()
            .context("`hc run` did not say which terminal it started")?;
        self.name_place(tab, agent.subject);
        Ok(TerminalId::new(address))
    }

    /// `agent.focus` switches the Herdr window to the terminal but leaves the window behind ours.
    fn bring_herdr_to_the_front(&self) -> anyhow::Result<()> {
        let raised = self.raise_herdr();
        match (raised, self.herdr_raise.when_it_fails) {
            (Err(error), RaiseFailed::LeavesHerdrBehind) => {
                eprintln!("{error:#}");
                Ok(())
            }
            (raised, _) => raised,
        }
    }

    fn raise_herdr(&self) -> anyhow::Result<()> {
        let program = self.herdr_raise_program.display();
        let output = Command::new(&self.herdr_raise_program)
            .args(self.herdr_raise.args)
            .stdin(Stdio::null())
            .output()
            .with_context(|| format!("could not run `{program}`"))?;
        if !output.status.success() {
            bail!(
                "could not bring Herdr to the front with `{program}`: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        Ok(())
    }

    fn herdr_app(&self, args: &[&str]) -> anyhow::Result<Output> {
        Command::new(&self.herdr_app)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .with_context(|| format!("could not run `{}`", self.herdr_app.display()))
    }

    /// An agent started before the app placed its agents runs hidden from herdr-app; labelling it puts it
    /// in the window. One placed while the window was closed has no names yet.
    fn place_in_agents_space(&self, terminal: &TerminalId, got: &Value) -> anyhow::Result<()> {
        let space = at(got, "/labels/herdr.space");
        let tab = if space.is_null() {
            let tab = at(got, "/name").as_str().unwrap_or(terminal.as_str());
            self.hc(&[
                "label",
                terminal.as_str(),
                &format!("herdr.space={AGENTS_SPACE}"),
                &format!("herdr.tab={tab}"),
            ])?;
            tab
        } else if space == AGENTS_SPACE
            && let Some(tab) = at(got, "/labels/herdr.tab").as_str()
        {
            tab
        } else {
            return Ok(());
        };
        if let Some((_, subject)) = subject_labelled_in(got) {
            self.name_place(tab, &subject);
        }
        Ok(())
    }

    /// Names the agents' space and the agent's tab once herdr-app has taken the terminal up.
    fn name_place(&self, tab: &str, subject: &ReviewSubject) {
        for _ in 0..ADOPTION_TRIES {
            match self.try_naming(tab, subject) {
                Naming::Named | Naming::GivenUp => return,
                Naming::NotTakenUpYet => std::thread::sleep(ADOPTION_WAIT),
            }
        }
    }

    fn try_naming(&self, tab: &str, subject: &ReviewSubject) -> Naming {
        let tab_name = subject.short();
        let renames = [
            [
                "do",
                "space.rename",
                "--id",
                AGENTS_SPACE,
                "--name",
                AGENTS_SPACE_NAME,
            ],
            ["do", "tab.rename", "--id", tab, "--name", &tab_name],
        ];
        for rename in renames {
            let Ok(output) = self.herdr_app(&rename) else {
                return Naming::GivenUp;
            };
            if output.status.success() {
                continue;
            }
            let said = String::from_utf8_lossy(&output.stdout);
            return if said.contains("no space") || said.contains("no tab") {
                Naming::NotTakenUpYet
            } else {
                Naming::GivenUp
            };
        }
        Naming::Named
    }

    /// Herdr lists a terminal as `claude-code` only once Claude has reported a status to it, so a Claude
    /// started by hand that herdr has not heard from is listed by its shell; its foreground process still
    /// says Claude. A terminal gone since the list runs nothing.
    fn runs_claude_unreported(&self, address: &str) -> bool {
        self.hc(&["get", address, "--json"]).is_ok_and(|got| {
            at(&got, "/foreground/argv/0")
                .as_str()
                .and_then(|program| Path::new(program).file_name())
                .is_some_and(|program| program == CLAUDE_PROGRAM)
        })
    }

    fn hc_is_missing(&self) -> bool {
        Command::new(&self.hc)
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    }
}
