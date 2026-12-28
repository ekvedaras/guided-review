//! Pictures of the app for looking at the UI without a screen grab. Built with the `snapshots`
//! feature and on when `GUIDED_REVIEW_SNAPSHOTS` names a folder: the layout stages its screens and
//! overlays one by one (`layouts::one_step::scenes`), each is saved there as a PNG, then the app quits.
//!
//! The window is drawn here on a timer, not by the display: a locked screen or a sleeping display
//! delivers no frames, so a run that waited for them would never draw.

use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Context as _;
use gpui::{AsyncWindowContext, Global, Modifiers, MouseMoveEvent, PlatformInput, point, px};

use crate::agent_cli::AgentCli;
use crate::app::components::palette::{Appearance, MacAccent};
use crate::file_path::FilePath;
use crate::line_number::LineNumber;
use crate::navigation::{Definition, DefinitionKind, Lookup, Place, Reach, Usage};
use crate::pull_request::PullRequestUrl;
use crate::review_subject::ReviewSubject;
use crate::viewer::HoveredName;
use crate::viewer::{
    AgentLinkOff, AgentStatus, AppAgent, HostError, HostPicturePort, LiveTerminal, PrAuthor,
    PrState, RelevantPullRequest, RelevantPullRequests, RelevantPullRequestsPort, ReviewAgentStart,
    SendOutcome, TerminalId, TourAgentPort, TourAgentStart, WhyListed,
};

const FOLDER_ENV: &str = "GUIDED_REVIEW_SNAPSHOTS";
const APPEARANCE_ENV: &str = "GUIDED_REVIEW_SNAPSHOT_APPEARANCE";
const RELEASE_LOOK_ENV: &str = "GUIDED_REVIEW_SNAPSHOT_RELEASE_LOOK";
const THEME_ENV: &str = "GUIDED_REVIEW_SNAPSHOT_THEME";
const ACCENT_ENV: &str = "GUIDED_REVIEW_SNAPSHOT_ACCENT";
const TICK: Duration = Duration::from_millis(50);
const MIN_SETTLE: Duration = Duration::from_millis(400);
/// A scene is done once its picture stops changing for this long: code loaded, highlights and
/// diagrams drawn, one-shot animations ended.
const STABLE_FOR: Duration = Duration::from_secs(1);
/// A scene that never stops changing (an endless animation) is taken as it is after this long.
const MAX_SETTLE: Duration = Duration::from_secs(20);

pub fn is_on() -> bool {
    folder().is_some()
}

fn folder() -> Option<PathBuf> {
    std::env::var(FOLDER_ENV)
        .ok()
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Pictures in one appearance whatever macOS shows, so a run gives the same pictures each time.
pub fn appearance() -> Option<Appearance> {
    if !is_on() {
        return None;
    }
    match std::env::var(APPEARANCE_ENV).ok()?.as_str() {
        "light" => Some(Appearance::Light),
        "dark" => Some(Appearance::Dark),
        _ => None,
    }
}

/// Pictures of the app's own look on a Mac, as Linux shows it, instead of the Mac theme.
pub fn stages_own_theme() -> bool {
    is_on() && std::env::var(THEME_ENV).is_ok_and(|value| value == "own")
}

/// The accent the Mac theme is drawn with, as the number `AppleAccentColor` holds, so a run gives the same
/// pictures whatever this Mac has picked: blue when none is staged.
pub fn accent() -> Option<MacAccent> {
    if !is_on() {
        return None;
    }
    let staged = std::env::var(ACCENT_ENV)
        .ok()
        .and_then(|value| value.parse().ok());
    Some(MacAccent::from_preference(staged))
}

/// Pictures for the README look like the release install, with no `TEST` badge.
pub fn hides_build_badge() -> bool {
    is_on() && std::env::var(RELEASE_LOOK_ENV).is_ok_and(|value| value == "1")
}

pub struct Camera {
    folder: PathBuf,
    /// Name starts of the pictures to take; empty takes them all.
    only: Vec<String>,
}

impl Camera {
    pub fn from_env() -> Option<Self> {
        let folder = folder()?;
        if let Err(error) = std::fs::create_dir_all(&folder) {
            eprintln!("could not make {}: {error}", folder.display());
            return None;
        }
        let only = std::env::var("GUIDED_REVIEW_SNAPSHOT_ONLY")
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|start| !start.is_empty())
            .map(str::to_owned)
            .collect();
        Some(Self { folder, only })
    }

    fn wants(&self, name: &str) -> bool {
        self.only.is_empty()
            || self
                .only
                .iter()
                .any(|start| name.starts_with(start.as_str()))
    }

    /// Draws the window until its picture settles, then saves it as `<name>.png`. Fails once the
    /// window is gone.
    pub async fn take(&self, name: &str, cx: &mut AsyncWindowContext) -> anyhow::Result<()> {
        if !self.wants(name) {
            return Ok(());
        }
        let image = Self::settle(name, cx).await?;
        let path = self.folder.join(format!("{name}.png"));
        image
            .save(&path)
            .with_context(|| format!("could not save {}", path.display()))
    }

    /// Why the run stopped early, beside its pictures: the app's own log goes with its throwaway home.
    pub fn note_stop(&self, error: &anyhow::Error) {
        std::fs::write(self.folder.join("stopped.txt"), format!("{error:#}\n")).ok();
    }

    /// When pictures are skipped nothing waits for the code to load, and the scenes need it loaded.
    pub async fn wait_for_loading(&self, cx: &mut AsyncWindowContext) -> anyhow::Result<()> {
        if !self.only.is_empty() {
            Self::settle("loading", cx).await?;
        }
        Ok(())
    }

    async fn settle(name: &str, cx: &mut AsyncWindowContext) -> anyhow::Result<image::RgbaImage> {
        let started = Instant::now();
        let mut last = None;
        let mut unchanged_since = started;
        loop {
            cx.background_executor().timer(TICK).await;
            let image = cx
                .update(|window, cx| {
                    // The real pointer may rest over the window; hover marks would differ run to run.
                    window.dispatch_event(
                        PlatformInput::MouseMove(MouseMoveEvent {
                            position: point(px(-1000.), px(-1000.)),
                            pressed_button: None,
                            modifiers: Modifiers::default(),
                        }),
                        cx,
                    );
                    window.refresh();
                    window.draw(cx).clear(cx);
                    window.render_to_image()
                })
                .context("the window is gone")?
                .context("could not draw the window")?;
            if last.as_ref() != Some(&image) {
                unchanged_since = Instant::now();
            }
            let is_settled =
                started.elapsed() >= MIN_SETTLE && unchanged_since.elapsed() >= STABLE_FOR;
            if is_settled || started.elapsed() >= MAX_SETTLE {
                if !is_settled {
                    eprintln!("{name} kept changing; taken after {MAX_SETTLE:?}");
                }
                return Ok(image);
            }
            last = Some(image);
        }
    }
}

/// Opens the finish-review form, whose open state lives in the sidebar's element state.
#[derive(Default)]
pub struct StagedFinishReview(pub bool);

impl Global for StagedFinishReview {}

/// Shows the gallery of surfaces the demo PR has none of, in place of the screen.
#[derive(Default)]
pub struct StagedGallery(pub bool);

impl Global for StagedGallery {}

/// Where the gallery's screenshots are said to be kept: a picture there is one of the app's icons,
/// so a run fetches nothing.
pub const SAMPLE_PICTURES: &str = "https://github.com/user-attachments/assets/sample-";

pub struct SamplePictures;

impl HostPicturePort for SamplePictures {
    fn stores(&self, url: &str) -> bool {
        url.starts_with(SAMPLE_PICTURES)
    }

    fn picture(&self, url: &str) -> anyhow::Result<Vec<u8>> {
        let picture: &[u8] = if url.ends_with("after") {
            include_bytes!("../../assets/app-icon-dark.png")
        } else {
            include_bytes!("../../assets/app-icon-light.png")
        };
        Ok(picture.to_vec())
    }
}

/// A fixed list of PRs for the switcher's pictures: this repo's own, and made-up ones on `acme` repos with a
/// long repo name, long titles and drafts. The reviewer's real list may hold private repos.
pub struct SamplePullRequests;

impl RelevantPullRequestsPort for SamplePullRequests {
    /// Two PRs of others, whatever the words.
    fn search_pull_requests(&self, _words: &str) -> Result<Vec<RelevantPullRequest>, HostError> {
        let found = [
            (
                "acme/shop",
                57,
                "Payments: refunds go back to the card they came from",
                "noor",
            ),
            (
                "acme/shop",
                51,
                "Payments page shows the fee before the total",
                "sam",
            ),
        ];
        Ok(found
            .into_iter()
            .filter_map(|(repo, number, title, author)| {
                Some(RelevantPullRequest {
                    url: format!("https://github.com/{repo}/pull/{number}")
                        .parse()
                        .ok()?,
                    title: title.to_owned(),
                    author: PrAuthor {
                        login: author.into(),
                        avatar_url: None,
                    },
                    is_draft: false,
                    state: PrState::Open,
                    updated_at: "2026-11-04T09:00:00Z".to_owned(),
                    why_listed: WhyListed::Found,
                })
            })
            .collect())
    }

    fn relevant_pull_requests(&self) -> Result<RelevantPullRequests, HostError> {
        const OURS: &str = "ekvedaras/guided-review";
        const STOREFRONT: &str = "acme/storefront-checkout-and-payments-gateway";
        let sample = [
            (
                OURS,
                14,
                "Settings opens without a PR and keeps the app alive while an open builds",
                "ekvedaras",
                WhyListed::Mine,
                false,
            ),
            (
                "acme/shop",
                42,
                "Cart totals in cents, not floats",
                "sam",
                WhyListed::Involved,
                true,
            ),
            (
                OURS,
                12,
                "Settings panel for summary instructions, IDE and clones",
                "ekvedaras",
                WhyListed::Mine,
                false,
            ),
            (
                STOREFRONT,
                231,
                "Checkout retries a declined card once with 3-D Secure before the order is cancelled and its stock goes back",
                "rivera",
                WhyListed::ReviewRequested,
                false,
            ),
            (
                OURS,
                11,
                "viewer: a Settings model for config.toml that keeps comments",
                "ekvedaras",
                WhyListed::ReviewRequested,
                false,
            ),
            (
                OURS,
                10,
                "viewer: the summary screen shows the tour's reviewer summary",
                "ekvedaras",
                WhyListed::Involved,
                false,
            ),
            (
                STOREFRONT,
                229,
                "Stock never drops below zero when two orders race",
                "rivera",
                WhyListed::Involved,
                true,
            ),
            (
                OURS,
                8,
                "outline: summary_instructions may be { skill = \"<name>\" }, which outline names for the tour writer to run, and the tour agent the app starts is allowed Skill(<name>)",
                "ekvedaras",
                WhyListed::Mine,
                false,
            ),
            (
                OURS,
                7,
                "Summary instructions end the outline, and check warns when reviewer_summary is empty",
                "ekvedaras",
                WhyListed::Mine,
                false,
            ),
        ];
        let pull_requests = sample
            .into_iter()
            .enumerate()
            .filter_map(
                |(nth, (repo, number, title, author, why_listed, is_draft))| {
                    let url = format!("https://github.com/{repo}/pull/{number}")
                        .parse()
                        .ok()?;
                    Some(RelevantPullRequest {
                        url,
                        title: title.to_owned(),
                        author: PrAuthor {
                            login: author.into(),
                            avatar_url: (author == "ekvedaras").then(|| {
                                "https://avatars.githubusercontent.com/ekvedaras?s=64".into()
                            }),
                        },
                        is_draft,
                        state: PrState::Open,
                        updated_at: format!("2026-11-{:02}T12:00:00Z", 20 - nth),
                        why_listed,
                    })
                },
            )
            .collect();
        Ok(RelevantPullRequests {
            pull_requests,
            teams_left_out: Vec::new(),
        })
    }
}

/// Herdr as it is, but with none of the reviewer's own terminals: the switcher lists the folders their
/// Claude terminals work in, and those may be private repos that must not reach a picture.
pub struct NoReviewerTerminals(pub Arc<dyn TourAgentPort>);

impl TourAgentPort for NoReviewerTerminals {
    fn agent_cli(&self) -> AgentCli {
        self.0.agent_cli()
    }

    fn link(&self) -> Result<(), AgentLinkOff> {
        self.0.link()
    }

    fn terminals_of(&self, subject: &ReviewSubject) -> anyhow::Result<Vec<TerminalId>> {
        self.0.terminals_of(subject)
    }

    fn review_terminals_of(&self, subject: &ReviewSubject) -> anyhow::Result<Vec<TerminalId>> {
        self.0.review_terminals_of(subject)
    }

    fn live_terminals(&self) -> anyhow::Result<Vec<LiveTerminal>> {
        Ok(Vec::new())
    }

    fn claim(&self, terminal: &TerminalId, subject: &ReviewSubject) -> anyhow::Result<()> {
        self.0.claim(terminal, subject)
    }

    fn claim_picked(&self, terminal: &TerminalId, subject: &ReviewSubject) -> anyhow::Result<()> {
        self.0.claim_picked(terminal, subject)
    }

    fn picked_terminals_of(&self, subject: &ReviewSubject) -> anyhow::Result<Vec<TerminalId>> {
        self.0.picked_terminals_of(subject)
    }

    fn release(&self, terminal: &TerminalId, subject: &ReviewSubject) -> anyhow::Result<()> {
        self.0.release(terminal, subject)
    }

    fn claim_review(&self, terminal: &TerminalId, subject: &ReviewSubject) -> anyhow::Result<()> {
        self.0.claim_review(terminal, subject)
    }

    fn release_review(&self, terminal: &TerminalId, subject: &ReviewSubject) -> anyhow::Result<()> {
        self.0.release_review(terminal, subject)
    }

    fn status(&self, terminal: &TerminalId) -> anyhow::Result<AgentStatus> {
        self.0.status(terminal)
    }

    fn follow(
        &self,
        terminal: &TerminalId,
        on_status: &mut dyn FnMut(AgentStatus) -> ControlFlow<()>,
    ) -> anyhow::Result<()> {
        self.0.follow(terminal, on_status)
    }

    fn send_if_idle(&self, terminal: &TerminalId, text: &str) -> anyhow::Result<SendOutcome> {
        self.0.send_if_idle(terminal, text)
    }

    fn send(&self, terminal: &TerminalId, text: &str) -> anyhow::Result<()> {
        self.0.send(terminal, text)
    }

    fn show(&self, terminal: &TerminalId) -> anyhow::Result<()> {
        self.0.show(terminal)
    }

    fn app_started(&self) -> anyhow::Result<Vec<AppAgent>> {
        self.0.app_started()
    }

    fn start(&self, start: &TourAgentStart) -> anyhow::Result<TerminalId> {
        self.0.start(start)
    }

    fn start_review(&self, start: &ReviewAgentStart) -> anyhow::Result<TerminalId> {
        self.0.start_review(start)
    }

    fn kill(&self, terminal: &TerminalId) -> anyhow::Result<()> {
        self.0.kill(terminal)
    }

    fn screen_lines(&self, terminal: &TerminalId, count: usize) -> anyhow::Result<Vec<String>> {
        self.0.screen_lines(terminal, count)
    }
}

/// A small clone for a local review's pictures, under `home`: `main` with a README and a file that goes,
/// then `feature/cart` one commit ahead, with a changed README, a changed cart and a note that git does
/// not know yet. Made with git itself and no network, so no PR is needed.
pub fn local_repo_in(home: &std::path::Path) -> anyhow::Result<PathBuf> {
    let folder = home.join("shop");
    // Staged once per scene: the tour on disk is pinned to this clone's commits, so it is kept as it is.
    if folder.join(".git").exists() {
        return Ok(folder);
    }
    std::fs::create_dir_all(folder.join("src"))?;
    let git = |args: &[&str]| -> anyhow::Result<()> {
        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(&folder)
            .args([
                "-c",
                "user.name=Sample",
                "-c",
                "user.email=sample@example.invalid",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .status()?;
        anyhow::ensure!(status.success(), "git {} failed", args.join(" "));
        Ok(())
    };
    let write = |path: &str, text: &str| std::fs::write(folder.join(path), text);
    git(&["init", "--quiet", "--initial-branch=main"])?;
    git(&[
        "remote",
        "add",
        "origin",
        "https://github.com/acme/shop.git",
    ])?;
    write("README.md", "# Shop\n\nOrders cost two.\n")?;
    write("old.txt", "goes away\n")?;
    git(&["add", "--all"])?;
    git(&["commit", "--quiet", "-m", "Start the shop"])?;
    git(&["checkout", "--quiet", "-b", "feature/cart"])?;
    write(
        "src/cart.rs",
        "pub fn total(items: &[u32]) -> u32 {\n    items.iter().sum()\n}\n",
    )?;
    std::fs::remove_file(folder.join("old.txt"))?;
    git(&["add", "--all"])?;
    git(&["commit", "--quiet", "-m", "Add the cart"])?;
    write(
        "README.md",
        "# Shop\n\nOrders cost two, and a cart adds them up.\n",
    )?;
    write(
        "src/cart.rs",
        "pub fn total(items: &[u32]) -> u32 {\n    items.iter().sum()\n}\n\npub fn tax(total: u32) -> u32 {\n    total / 5\n}\n",
    )?;
    write("notes.txt", "ask about tax rules\n")?;
    Ok(folder)
}

pub fn sample_pr(number: u32) -> Option<PullRequestUrl> {
    format!("https://github.com/ekvedaras/guided-review/pull/{number}")
        .parse()
        .ok()
}

// The Definition card the name card scenes show: a made-up lookup of the hovered name and the files
// its code pane reads.

/// The enum's own file, so the card's code pane has a body to show beside the lists.
pub fn staged_files(lookup: &Lookup) -> Vec<(FilePath, String)> {
    const ENUM: &str = r"<?php

declare(strict_types=1);

namespace App\Models\Enum\Subscriptions;

use Acme\Support\Contracts\HasColor;
use Acme\Support\Contracts\HasLabel;
use JsonSerializable;

/** Where a scheduled renewal is in its life. */
#[Entity]
#[Table('renewals')]
enum SubscriptionRenewalStatus: string implements HasLabel, HasColor, JsonSerializable
{
    case PENDING = 'pending';
    case WAITING_FOR_APPROVAL = 'waiting_for_approval';
    case REJECTED = 'rejected';
    case CANCELLED = 'cancelled';
    case RENEWED = 'renewed';

    public function getLabel(): string
    {
        // The label a customer reads in the renewal reminder email, the account page and the invoice footer.
        return match ($this) {
            self::PENDING => 'Planned',
            self::WAITING_FOR_APPROVAL => 'Waiting for approval',
            self::REJECTED => 'Rejected',
            self::CANCELLED => 'Called off',
            self::RENEWED => 'Renewed',
        };
    }

    public function jsonSerialize(): string
    {
        return $this->value;
    }
}
";
    lookup
        .definitions
        .iter()
        .map(|definition| definition.place.path.clone())
        .filter(|path| {
            std::path::Path::new(path.as_str())
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("php"))
        })
        .map(|path| {
            (
                path,
                ENUM.replace("SubscriptionRenewalStatus", lookup.word.as_str()),
            )
        })
        .chain(first_usage_file(lookup))
        .collect()
}

/// The file the card lists first, holding its usages at their lines, so a usage's pane has code.
fn first_usage_file(lookup: &Lookup) -> Option<(FilePath, String)> {
    let path = first_usage_path(lookup)?;
    let mut lines = vec!["<?php".to_owned()];
    for usage in lookup
        .usages
        .iter()
        .filter(|usage| usage.place.path == path)
    {
        let index = usize::try_from(usage.place.line.get()).ok()? - 1;
        if lines.len() <= index {
            lines.resize(index + 1, String::new());
        }
        if let Some(line) = lines.get_mut(index) {
            *line = format!("        {}", usage.text);
        }
    }
    Some((path, lines.join("\n") + "\n"))
}

/// The card lists usage files by path, as none of the staged ones is in the PR.
fn first_usage_path(lookup: &Lookup) -> Option<FilePath> {
    lookup
        .usages
        .iter()
        .map(|usage| usage.place.path.clone())
        .min()
}

/// A PHP enum used all over a big repo, with a same-named TypeScript enum.
pub fn staged_lookup(hovered: &HoveredName) -> Lookup {
    const FOLDERS: [&str; 6] = [
        "app/Domain/Subscriptions/Actions",
        "app/Http/Controllers/Api/V2/Subscriptions",
        "app/Models/Subscriptions/Scopes",
        "tests/Feature/Domain/Subscriptions",
        "resources/js/features/subscriptions/components",
        "database/migrations",
    ];
    const FILES: [&str; 7] = [
        "UpdateSubscription.php",
        "Subscription.php",
        "ListSubscriptionRenewals.php",
        "CancelSubscriptionTest.php",
        "ScheduleItemRow.tsx",
        "SubscriptionRenewalFactory.php",
        "RescheduleRenewals.php",
    ];
    const LINES: [&str; 4] = [
        "use App\\Models\\Enum\\Subscriptions\\{word};",
        "->where('status', {word}::PENDING)",
        "return collect([{word}::PENDING, {word}::WAITING_FOR_APPROVAL, {word}::CANCELLED])->contains($this->status);",
        "$items = $subscription->renewals()->whereIn('status', [{word}::PENDING, {word}::REJECTED]);",
    ];
    let word = &hovered.word;
    let line = |number: u32| LineNumber::try_from(number).unwrap_or(LineNumber::FIRST);
    let place = |path: &str, number: u32| Place {
        path: FilePath::new(path).unwrap_or_else(|_| hovered.at.path.clone()),
        line: line(number),
    };
    let mut usages = Vec::new();
    for file in 0..41_usize {
        let folder = FOLDERS
            .get(file % FOLDERS.len())
            .copied()
            .unwrap_or_default();
        let name = FILES.get(file % FILES.len()).copied().unwrap_or_default();
        let path = format!("{folder}/{}/{name}", file / FILES.len());
        for (n, template) in LINES
            .iter()
            .cycle()
            .take(if file < 14 { 16 } else { 15 })
            .enumerate()
        {
            usages.push(Usage {
                place: place(&path, u32::try_from(7 + n * 3).unwrap_or(7)),
                text: template.replace("{word}", word.as_str()).into(),
            });
        }
    }
    Lookup {
        word: word.clone(),
        definitions: vec![
            Definition {
                name: word.clone(),
                kind: DefinitionKind::Enum,
                place: place("app/Models/Enum/Subscriptions/SubscriptionRenewalStatus.php", 14),
                signature: format!(
                    "enum {word}: string implements HasLabel, HasColor, JsonSerializable"
                )
                .into(),
                signature_origin: Arc::from([]),
                doc: Some(
                    "Where a scheduled renewal is in its life, from the week it is planned to the day it is renewed or called off. Drives the badge in the schedule."
                        .into(),
                ),
            },
            Definition {
                name: word.clone(),
                kind: DefinitionKind::Enum,
                place: place("resources/js/features/subscriptions/types/subscription-renewal-status.ts", 3),
                signature: format!("export enum {word}").into(),
                signature_origin: Arc::from([]),
                doc: None,
            },
        ],
        usages: Arc::from(usages),
        reach: Reach::ChangedFiles,
        cut_short: false,
        on_disk_files: Arc::new([]),
    }
}
