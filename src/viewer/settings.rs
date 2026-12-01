use std::path::{Path, PathBuf};

use anyhow::Context;
use toml_edit::{DocumentMut, InlineTable, Item, Table, TableLike, Value};

use crate::app_folders::AppFolders;
use crate::code_theme::CodeTheme;
use crate::codebase::Codebase;
use crate::diff_layout::DiffLayout;
use crate::home::expand_home;
use crate::ide::{IdeChoice, IdeTemplate};
use crate::instructions::{InstructionsChoice, InstructionsKind, SkillName};
use crate::local_git::{CloneProblem, LocalGit};
use crate::navigation::ServerAnswer;
use crate::pull_request::HostedRepo;

use crate::keys::Chord;
use crate::keys::Command;
use crate::keys::{KeyChanges, KeyProblem, Keymap, WrittenKeys};
use crate::keys::{SendAction, SendChoice};
use crate::merge_method::MergeMethod;
use crate::more_lines::{MoreLines, MoreLinesEntry};

use super::saved_settings::{SavedChanges, Setting};

/// The reviewer's settings in `config.toml` in the config folder, as the Settings panel shows and edits them.
/// Save writes only the keys that changed, so the reviewer's comments and key order survive.
pub struct Settings {
    folders: AppFolders,
    file: PathBuf,
    document: DocumentMut,
    saved: Values,
    edited: Values,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Values {
    ide: Option<IdeTemplate>,
    /// The last custom value: `ide` while it is not a preset, else what `ide_custom` keeps beside it.
    ide_custom: String,
    summary_instructions: InstructionsChoice,
    review_instructions: InstructionsChoice,
    clones: Vec<CloneRow>,
    keys: KeyChanges,
    more_lines: MoreLinesEntry,
    /// A value that names no method reads as the default, as the app reads it.
    merge_method: MergeMethod,
    language_servers: Vec<LanguageServersRow>,
    /// A value that names no theme reads as the default, as the app reads it.
    code_theme: CodeTheme,
    /// A value that names no layout reads as the default, as the app reads it.
    diff_layout: DiffLayout,
}

impl Values {
    fn read(document: &DocumentMut) -> Self {
        let text = |key: &str| document.get(key).and_then(Item::as_str).map(str::to_owned);
        let ide = text(IDE).map(IdeTemplate::new);
        Self {
            ide_custom: IdeChoice::of(ide.as_ref())
                .custom_text()
                .map(str::to_owned)
                .or_else(|| text(IDE_CUSTOM))
                .unwrap_or_default(),
            ide,
            summary_instructions: instructions_in(document, InstructionsKind::Summary),
            review_instructions: instructions_in(document, InstructionsKind::Review),
            clones: document
                .get(CLONES)
                .and_then(Item::as_table_like)
                .into_iter()
                .flat_map(TableLike::iter)
                .filter_map(|(repo, folder)| {
                    Some(CloneRow::new(repo, PathBuf::from(folder.as_str()?)))
                })
                .collect(),
            keys: key_changes_in(document),
            more_lines: more_lines_in(document),
            merge_method: text(MERGE_METHOD)
                .as_deref()
                .and_then(MergeMethod::of_config_text)
                .unwrap_or_default(),
            language_servers: language_servers_in(document),
            code_theme: text(CODE_THEME)
                .as_deref()
                .and_then(CodeTheme::of_config_text)
                .unwrap_or_default(),
            diff_layout: text(DIFF_LAYOUT)
                .as_deref()
                .and_then(DiffLayout::of_config_text)
                .unwrap_or_default(),
        }
    }

    /// The settings whose values differ from `saved`.
    fn changes_since(&self, saved: &Self) -> SavedChanges {
        // Every field is named on both sides, so a new setting does not compile until it is classed.
        let Self {
            ide,
            // Only Settings reads it, and it changes with `ide` or beside it.
            ide_custom: _,
            summary_instructions,
            review_instructions,
            clones,
            keys,
            more_lines,
            merge_method,
            language_servers,
            code_theme,
            diff_layout,
        } = self;
        let was = saved;
        let changed = [
            (ide != &was.ide, Setting::Ide),
            (
                summary_instructions != &was.summary_instructions,
                Setting::SummaryInstructions,
            ),
            (
                review_instructions != &was.review_instructions,
                Setting::ReviewInstructions,
            ),
            (clones != &was.clones, Setting::Clones),
            (keys.entries().ne(was.keys.entries()), Setting::Keys),
            (
                keys.send_choice() != was.keys.send_choice(),
                Setting::CommentActions,
            ),
            (more_lines != &was.more_lines, Setting::MoreLines),
            (merge_method != &was.merge_method, Setting::MergeMethod),
            (
                language_servers != &was.language_servers,
                Setting::LanguageServers,
            ),
            (code_theme != &was.code_theme, Setting::CodeTheme),
            (diff_layout != &was.diff_layout, Setting::DiffLayout),
        ];
        SavedChanges::new(
            changed
                .into_iter()
                .filter_map(|(is_changed, setting)| is_changed.then_some(setting)),
        )
    }

    /// What `ide_custom` holds: the custom text, kept only while another choice is active and there is text.
    fn ide_custom_key(&self) -> Option<&str> {
        let is_active = matches!(IdeChoice::of(self.ide.as_ref()), IdeChoice::Custom(_));
        Self::kept_custom(&self.ide_custom, is_active)
    }

    fn kept_custom(custom: &str, is_active: bool) -> Option<&str> {
        (!is_active && !custom.trim().is_empty()).then_some(custom)
    }
}

/// One `[clones]` entry: the repo as typed, and the folder of its local clone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloneRow {
    pub repo: String,
    pub folder: PathBuf,
}

impl CloneRow {
    pub fn new(repo: &str, folder: PathBuf) -> Self {
        Self {
            repo: repo.to_owned(),
            folder,
        }
    }

    pub fn folder_label(&self) -> String {
        if self.folder.as_os_str().is_empty() {
            "No folder yet".to_owned()
        } else {
            self.folder.display().to_string()
        }
    }

    fn hosted_repo(&self) -> Option<HostedRepo> {
        self.repo.parse().ok()
    }
}

/// One `[language_servers]` entry: the codebase, and what the reviewer answered for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageServersRow {
    pub codebase: Codebase,
    pub answer: ServerAnswer,
}

/// A setting that would be wrong if saved, so Save writes nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingProblem {
    Clone {
        row: usize,
        clone: CloneRow,
        problem: CloneRowProblem,
    },
    InstructionsFileGone(InstructionsKind, PathBuf),
    /// The config holds a `summary_instructions` or `review_instructions` that is not a path, `"off"` or a skill name; the value as written.
    InstructionsUnreadable(InstructionsKind, String),
    /// Custom is picked and no template is typed.
    IdeTemplateBlank,
    /// The `more_lines` is not a whole number the app can show; the text as written.
    MoreLinesNotACount(String),
    Key(KeyProblem),
}

impl SettingProblem {
    /// The red line under the setting.
    pub fn message(&self) -> String {
        match self {
            Self::Clone { clone, problem, .. } => problem.message(clone),
            Self::InstructionsFileGone(kind, path) => {
                format!("The {} file {} is gone", kind.label(), path.display())
            }
            Self::InstructionsUnreadable(_, written) => {
                format!(
                    "{written} is not a file, \"{}\" or a skill name",
                    InstructionsChoice::OFF
                )
            }
            Self::IdeTemplateBlank => {
                "Type the command or link, with {path} and {line}, or pick another choice"
                    .to_owned()
            }
            Self::MoreLinesNotACount(written) => format!(
                "{written} is not a whole number from {} to {}",
                MoreLines::MIN,
                MoreLines::MAX
            ),
            Self::Key(problem) => problem.message(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloneRowProblem {
    NotARepoPath,
    SameRepoTwice,
    FolderGone,
    NoRemoteOfRepo,
}

impl CloneRowProblem {
    pub fn message(self, clone: &CloneRow) -> String {
        match self {
            Self::NotARepoPath => {
                "Write the repo as its path on its code host, as owner/repo".to_owned()
            }
            Self::SameRepoTwice => format!("{} is set twice", clone.repo),
            Self::FolderGone => "This folder is gone".to_owned(),
            Self::NoRemoteOfRepo => {
                format!("No remote of this clone points at {}", clone.repo)
            }
        }
    }
}

impl From<CloneProblem> for CloneRowProblem {
    fn from(problem: CloneProblem) -> Self {
        match problem {
            CloneProblem::FolderGone => Self::FolderGone,
            CloneProblem::NoRemoteOfRepo => Self::NoRemoteOfRepo,
        }
    }
}

const IDE: &str = "ide";
const IDE_CUSTOM: &str = "ide_custom";
const CLONES: &str = "clones";
const KEYS: &str = "keys";
const MORE_LINES: &str = "more_lines";
const MERGE_METHOD: &str = "merge_method";
const CODE_THEME: &str = "code_theme";
const DIFF_LAYOUT: &str = "diff_layout";
const LANGUAGE_SERVERS: &str = "language_servers";
const PRIMARY_COMMENT_ACTION: &str = "primary_comment_action";
const SECONDARY_COMMENT_ACTION: &str = "secondary_comment_action";
const SKILLS_FOLDER: &str = ".claude/skills";

/// A document `toml_edit` accepts and `toml` refuses holds something this config cannot read, so the setting says so.
fn instructions_in(document: &DocumentMut, kind: InstructionsKind) -> InstructionsChoice {
    let Some(item) = document.get(kind.key()) else {
        return InstructionsChoice::DefaultFile;
    };
    document
        .to_string()
        .parse::<toml::Table>()
        .ok()
        .and_then(|table| table.get(kind.key()).map(InstructionsChoice::from_value))
        .unwrap_or_else(|| InstructionsChoice::Unreadable(item.to_string().trim().to_owned()))
}

/// Writing is all Settings adds to what the domain reads.
fn instructions_value(
    kind: InstructionsKind,
    choice: &InstructionsChoice,
) -> anyhow::Result<Option<Value>> {
    Ok(match choice {
        InstructionsChoice::DefaultFile => None,
        InstructionsChoice::Off => Some(Value::from(InstructionsChoice::OFF)),
        InstructionsChoice::OtherFile(path) => Some(Value::from(config_path(path)?)),
        InstructionsChoice::Skill(name) => {
            let mut table = InlineTable::new();
            table.insert(InstructionsChoice::SKILL_KEY, Value::from(name.as_str()));
            Some(Value::InlineTable(table))
        }
        InstructionsChoice::Unreadable(written) => {
            anyhow::bail!("{written} is not a {} that can be saved", kind.key())
        }
    })
}

#[derive(Debug, PartialEq, Eq)]
pub enum SaveOutcome {
    NothingChanged,
    /// The config file was written; the changes say which settings changed, so the open PR is reopened
    /// only when one of them needs it.
    Written(SavedChanges),
    /// Nothing was written; each problem goes under its setting.
    Refused(Vec<SettingProblem>),
}

impl Settings {
    pub fn load(folders: &AppFolders) -> anyhow::Result<Self> {
        let file = folders.config_file();
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(error) => {
                return Err(error).with_context(|| format!("could not read {}", file.display()));
            }
        };
        let document = text
            .parse::<DocumentMut>()
            .with_context(|| format!("could not read {}", file.display()))?;
        let saved = Values::read(&document);
        Ok(Self {
            folders: folders.clone(),
            file,
            document,
            edited: saved.clone(),
            saved,
        })
    }

    /// What a Custom box opens with: the last custom IDE template, even while a preset is picked.
    pub fn ide_custom_text(&self) -> &str {
        &self.edited.ide_custom
    }

    pub fn ide(&self) -> IdeChoice {
        IdeChoice::of(self.edited.ide.as_ref())
    }

    pub fn set_ide(&mut self, ide: &IdeChoice) {
        if let Some(text) = ide.custom_text() {
            text.clone_into(&mut self.edited.ide_custom);
        }
        self.edited.ide = ide.template();
    }

    pub fn instructions(&self, kind: InstructionsKind) -> &InstructionsChoice {
        match kind {
            InstructionsKind::Summary => &self.edited.summary_instructions,
            InstructionsKind::Review => &self.edited.review_instructions,
        }
    }

    pub fn set_instructions(&mut self, kind: InstructionsKind, choice: InstructionsChoice) {
        match kind {
            InstructionsKind::Summary => self.edited.summary_instructions = choice,
            InstructionsKind::Review => self.edited.review_instructions = choice,
        }
    }

    pub fn default_file(&self, kind: InstructionsKind) -> PathBuf {
        kind.default_file(&self.folders)
    }

    pub fn default_file_exists(&self, kind: InstructionsKind) -> bool {
        self.default_file(kind).is_file()
    }

    /// Makes an empty default file when there is none, and returns its path to open.
    pub fn create_default_file(&self, kind: InstructionsKind) -> anyhow::Result<PathBuf> {
        let file = self.default_file(kind);
        let folder = file
            .parent()
            .with_context(|| format!("{} has no folder", file.display()))?;
        std::fs::create_dir_all(folder)
            .with_context(|| format!("could not create {}", folder.display()))?;
        std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(&file)
            .with_context(|| format!("could not create {}", file.display()))?;
        Ok(file)
    }

    pub fn clones(&self) -> &[CloneRow] {
        &self.edited.clones
    }

    /// Returns the new row.
    pub fn add_clone(&mut self) -> usize {
        self.edited.clones.push(CloneRow::new("", PathBuf::new()));
        self.edited.clones.len() - 1
    }

    pub fn remove_clone(&mut self, row: usize) {
        if row < self.edited.clones.len() {
            self.edited.clones.remove(row);
        }
    }

    pub fn set_clone_repo(&mut self, row: usize, repo: String) {
        if let Some(clone) = self.edited.clones.get_mut(row) {
            clone.repo = repo;
        }
    }

    pub fn set_clone_folder(&mut self, row: usize, folder: PathBuf) {
        if let Some(clone) = self.edited.clones.get_mut(row) {
            clone.folder = folder;
        }
    }

    pub fn pick_clone_folder(&mut self, row: usize, folder: PathBuf) {
        let origin = LocalGit::origin_of(&self.in_home(&folder));
        if let (Some(clone), Some(origin)) = (self.edited.clones.get_mut(row), origin) {
            clone.repo = origin.to_string();
        }
        self.set_clone_folder(row, folder);
    }

    /// The skills in `~/.claude/skills`, symlinked ones too, by name.
    pub fn skills(&self) -> Vec<SkillName> {
        let Ok(entries) = std::fs::read_dir(self.folders.home().join(SKILLS_FOLDER)) else {
            return Vec::new();
        };
        let mut skills: Vec<SkillName> = entries
            .filter_map(Result::ok)
            .filter(|entry| entry.path().join("SKILL.md").is_file())
            .filter_map(|entry| SkillName::parse(entry.file_name().to_str()?).ok())
            .collect();
        skills.sort();
        skills
    }

    /// The problems the config already has in it. The rest show once Save refuses them.
    pub fn problems_on_open(&self) -> Vec<SettingProblem> {
        self.check()
            .into_iter()
            .filter(|problem| {
                matches!(
                    problem,
                    SettingProblem::InstructionsUnreadable(..)
                        | SettingProblem::MoreLinesNotACount(_)
                        | SettingProblem::Key(_)
                )
            })
            .collect()
    }

    /// One problem per setting that would be wrong if saved.
    pub fn check(&self) -> Vec<SettingProblem> {
        let clones = &self.edited.clones;
        let mut problems: Vec<SettingProblem> = clones
            .iter()
            .enumerate()
            .filter_map(|(row, clone)| {
                let problem = self.check_clone(clone, clones.get(..row)?)?;
                Some(SettingProblem::Clone {
                    row,
                    clone: clone.clone(),
                    problem,
                })
            })
            .collect();
        if matches!(self.ide(), IdeChoice::Custom(template) if template.as_str().trim().is_empty())
        {
            problems.push(SettingProblem::IdeTemplateBlank);
        }
        for kind in InstructionsKind::ALL {
            match self.instructions(kind) {
                InstructionsChoice::OtherFile(path) if !self.in_home(path).is_file() => {
                    problems.push(SettingProblem::InstructionsFileGone(kind, path.clone()));
                }
                InstructionsChoice::Unreadable(written) => problems.push(
                    SettingProblem::InstructionsUnreadable(kind, written.clone()),
                ),
                _ => {}
            }
        }
        if let MoreLinesEntry::NotACount(written) = &self.edited.more_lines {
            problems.push(SettingProblem::MoreLinesNotACount(written.clone()));
        }
        if let Err(key_problems) = self.edited.keys.keymap() {
            problems.extend(key_problems.into_iter().map(SettingProblem::Key));
        }
        problems
    }

    fn check_clone(&self, clone: &CloneRow, rows_before: &[CloneRow]) -> Option<CloneRowProblem> {
        let Some(repo) = clone.hosted_repo() else {
            return Some(CloneRowProblem::NotARepoPath);
        };
        if rows_before.iter().any(|before| before.repo == clone.repo) {
            return Some(CloneRowProblem::SameRepoTwice);
        }
        LocalGit::configured_clone(&repo, &self.in_home(&clone.folder))
            .err()
            .map(CloneRowProblem::from)
    }

    fn in_home(&self, path: &Path) -> PathBuf {
        expand_home(path, self.folders.home())
    }

    /// The keys it answers to once saved; its defaults while its entry cannot be read.
    pub fn key_chords(&self, command: Command) -> Vec<Chord> {
        self.edited
            .keys
            .chords(command)
            .unwrap_or_else(|| self.edited.keys.default_chords(command).to_vec())
    }

    /// What is wrong with the keys as edited, before any Save.
    pub fn key_problems(&self) -> Vec<KeyProblem> {
        self.edited.keys.resolve().problems
    }

    /// The keymap the app binds once these keys are saved.
    pub fn keymap(&self) -> Keymap {
        self.edited.keys.resolve().keymap
    }

    pub fn is_key_changed(&self, command: Command) -> bool {
        self.edited.keys.chords(command).is_some()
    }

    /// The one chord it answers to from now on.
    pub fn set_key(&mut self, command: Command, chord: Chord) {
        self.edited.keys.set(command, &[chord]);
    }

    pub fn reset_key(&mut self, command: Command) {
        self.edited.keys.reset(command);
    }

    /// The `[keys]` entries named for no command, which only removing fixes.
    pub fn unknown_key_names(&self) -> Vec<String> {
        self.edited
            .keys
            .unknown_names()
            .map(str::to_owned)
            .collect()
    }

    pub fn remove_unknown_key(&mut self, name: &str) {
        self.edited.keys.remove(name);
    }

    /// What the number's text box shows: the number, or what was typed that is not one.
    pub fn more_lines_text(&self) -> String {
        self.edited.more_lines.text()
    }

    pub fn set_more_lines_text(&mut self, text: &str) {
        self.edited.more_lines = MoreLinesEntry::of_text(text);
    }

    pub fn primary_comment_action(&self) -> SendAction {
        self.edited.keys.send_choice().primary()
    }

    pub fn send_choice(&self) -> SendChoice {
        self.edited.keys.send_choice()
    }

    pub fn secondary_comment_action(&self) -> SendAction {
        self.edited.keys.send_choice().secondary()
    }

    /// Picking what the secondary is makes the old primary the secondary.
    pub fn set_primary_comment_action(&mut self, action: SendAction) {
        self.edited.keys.choose_primary(action);
    }

    /// Picking what the primary is makes the old secondary the primary.
    pub fn set_secondary_comment_action(&mut self, action: SendAction) {
        self.edited.keys.choose_secondary(action);
    }

    /// The global `merge_method`; `[merge_methods]` per repo is edited in the config only.
    pub fn merge_method(&self) -> MergeMethod {
        self.edited.merge_method
    }

    pub fn code_theme(&self) -> CodeTheme {
        self.edited.code_theme
    }

    pub fn set_code_theme(&mut self, theme: CodeTheme) {
        self.edited.code_theme = theme;
    }

    pub fn diff_layout(&self) -> DiffLayout {
        self.edited.diff_layout
    }

    pub fn set_diff_layout(&mut self, layout: DiffLayout) {
        self.edited.diff_layout = layout;
    }

    pub fn set_merge_method(&mut self, method: MergeMethod) {
        self.edited.merge_method = method;
    }

    /// The codebases the reviewer was asked about, in the order the config lists them.
    pub fn language_servers(&self) -> &[LanguageServersRow] {
        &self.edited.language_servers
    }

    /// Changes the answer of a listed repo.
    pub fn change_language_servers(&mut self, row: usize, answer: ServerAnswer) {
        if let Some(row) = self.edited.language_servers.get_mut(row) {
            row.answer = answer;
        }
    }

    pub fn set_language_servers(&mut self, codebase: &Codebase, answer: ServerAnswer) {
        let rows = &mut self.edited.language_servers;
        match rows.iter_mut().find(|row| row.codebase == *codebase) {
            Some(row) => row.answer = answer,
            None => rows.push(LanguageServersRow {
                codebase: codebase.clone(),
                answer,
            }),
        }
    }

    /// Loads the config, sets the repo's answer and saves, as the Settings page would.
    pub fn remember_language_servers(
        folders: &AppFolders,
        codebase: &Codebase,
        answer: ServerAnswer,
    ) -> anyhow::Result<()> {
        let mut settings = Self::load(folders)?;
        settings.set_language_servers(codebase, answer);
        match settings.save()? {
            SaveOutcome::Refused(problems) => {
                anyhow::bail!("config.toml has settings that must be fixed first: {problems:?}")
            }
            SaveOutcome::NothingChanged | SaveOutcome::Written(_) => Ok(()),
        }
    }

    pub fn has_unsaved_changes(&self) -> bool {
        self.edited != self.saved
    }

    pub fn save(&mut self) -> anyhow::Result<SaveOutcome> {
        if !self.has_unsaved_changes() {
            return Ok(SaveOutcome::NothingChanged);
        }
        let problems = self.check();
        if !problems.is_empty() {
            return Ok(SaveOutcome::Refused(problems));
        }
        let changes = self.edited.changes_since(&self.saved);
        let root = self.document.as_table_mut();
        let (saved, edited) = (&self.saved, &self.edited);
        if saved.ide != edited.ide {
            set_text(root, IDE, edited.ide.as_ref().map(IdeTemplate::as_str));
        }
        if saved.ide_custom_key() != edited.ide_custom_key() {
            set_text(root, IDE_CUSTOM, edited.ide_custom_key());
        }
        for (kind, saved, edited) in [
            (
                InstructionsKind::Summary,
                &saved.summary_instructions,
                &edited.summary_instructions,
            ),
            (
                InstructionsKind::Review,
                &saved.review_instructions,
                &edited.review_instructions,
            ),
        ] {
            if saved != edited {
                set_value(root, kind.key(), instructions_value(kind, edited)?);
            }
        }
        if saved.clones != edited.clones {
            write_clones(root, &saved.clones, &edited.clones)?;
        }
        if saved.keys.entries().ne(edited.keys.entries()) {
            write_keys(root, &saved.keys, &edited.keys)?;
        }
        if saved.keys.send_choice() != edited.keys.send_choice() {
            let (choice, default) = (edited.keys.send_choice(), SendChoice::default());
            set_text(
                root,
                PRIMARY_COMMENT_ACTION,
                (choice.primary() != default.primary()).then(|| choice.primary().config_text()),
            );
            set_text(
                root,
                SECONDARY_COMMENT_ACTION,
                (choice.secondary() != default.secondary())
                    .then(|| choice.secondary().config_text()),
            );
        }
        if saved.more_lines != edited.more_lines {
            set_value(root, MORE_LINES, more_lines_value(&edited.more_lines));
        }
        if saved.merge_method != edited.merge_method {
            let method = edited.merge_method;
            set_text(
                root,
                MERGE_METHOD,
                (method != MergeMethod::default()).then(|| method.config_text()),
            );
        }
        if saved.code_theme != edited.code_theme {
            let theme = edited.code_theme;
            set_text(
                root,
                CODE_THEME,
                (theme != CodeTheme::default()).then(|| theme.config_text()),
            );
        }
        if saved.diff_layout != edited.diff_layout {
            let layout = edited.diff_layout;
            set_text(
                root,
                DIFF_LAYOUT,
                (layout != DiffLayout::default()).then(|| layout.config_text()),
            );
        }
        if saved.language_servers != edited.language_servers {
            write_language_servers(root, &saved.language_servers, &edited.language_servers)?;
        }
        self.write()?;
        self.saved = self.edited.clone();
        Ok(SaveOutcome::Written(changes))
    }

    fn write(&self) -> anyhow::Result<()> {
        let folder = self
            .file
            .parent()
            .with_context(|| format!("{} has no folder", self.file.display()))?;
        std::fs::create_dir_all(folder)
            .with_context(|| format!("could not create {}", folder.display()))?;
        let temporary = self.file.with_extension("toml.tmp");
        std::fs::write(&temporary, self.document.to_string())
            .with_context(|| format!("could not write {}", temporary.display()))?;
        std::fs::rename(&temporary, &self.file)
            .with_context(|| format!("could not replace {}", self.file.display()))
    }
}

/// Touches only the entries that were added, removed or moved to another folder.
fn write_clones(root: &mut Table, saved: &[CloneRow], edited: &[CloneRow]) -> anyhow::Result<()> {
    let clones = root
        .entry(CLONES)
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_like_mut()
        .with_context(|| format!("{CLONES} is not a table"))?;
    for gone in saved
        .iter()
        .filter(|saved| !edited.iter().any(|edited| edited.repo == saved.repo))
    {
        clones.remove(&gone.repo);
    }
    for clone in edited.iter().filter(|edited| !saved.contains(edited)) {
        set_value(
            clones,
            &clone.repo,
            Some(Value::from(config_path(&clone.folder)?)),
        );
    }
    Ok(())
}

/// Touches only the entries that were added, removed or changed. One chord is written as its text.
fn write_keys(root: &mut Table, saved: &KeyChanges, edited: &KeyChanges) -> anyhow::Result<()> {
    let keys = root
        .entry(KEYS)
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_like_mut()
        .with_context(|| format!("{KEYS} is not a table"))?;
    for (gone, _) in saved
        .entries()
        .filter(|(name, _)| edited.written(name).is_none())
    {
        keys.remove(gone);
    }
    for (name, written) in edited
        .entries()
        .filter(|(name, written)| saved.written(name) != Some(*written))
    {
        if let WrittenKeys::Texts(texts) = written {
            let value = match texts.as_slice() {
                [one] => Value::from(one.as_str()),
                many => Value::Array(many.iter().map(String::as_str).collect()),
            };
            set_value(keys, name, Some(value));
        }
    }
    Ok(())
}

fn language_servers_in(document: &DocumentMut) -> Vec<LanguageServersRow> {
    document
        .get(LANGUAGE_SERVERS)
        .and_then(Item::as_table_like)
        .into_iter()
        .flat_map(TableLike::iter)
        .filter_map(|(codebase, answer)| {
            Some(LanguageServersRow {
                codebase: codebase.parse().ok()?,
                answer: ServerAnswer::of(answer.as_bool()?),
            })
        })
        .collect()
}

/// Touches only the entries that were added or changed.
fn write_language_servers(
    root: &mut Table,
    saved: &[LanguageServersRow],
    edited: &[LanguageServersRow],
) -> anyhow::Result<()> {
    let servers = root
        .entry(LANGUAGE_SERVERS)
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_like_mut()
        .with_context(|| format!("{LANGUAGE_SERVERS} is not a table"))?;
    for row in edited.iter().filter(|row| !saved.contains(row)) {
        set_value(
            servers,
            &row.codebase.to_string(),
            Some(Value::from(row.answer.is_yes())),
        );
    }
    Ok(())
}

fn more_lines_in(document: &DocumentMut) -> MoreLinesEntry {
    let Some(item) = document.get(MORE_LINES) else {
        return MoreLinesEntry::Default;
    };
    item.as_integer().map_or_else(
        || MoreLinesEntry::NotACount(item.to_string().trim().to_owned()),
        MoreLinesEntry::of_integer,
    )
}

fn more_lines_value(entry: &MoreLinesEntry) -> Option<Value> {
    match entry {
        MoreLinesEntry::Count(lines) => i64::try_from(lines.get()).ok().map(Value::from),
        MoreLinesEntry::Default | MoreLinesEntry::NotACount(_) => None,
    }
}

fn key_changes_in(document: &DocumentMut) -> KeyChanges {
    let entries = document
        .get(KEYS)
        .and_then(Item::as_table_like)
        .into_iter()
        .flat_map(TableLike::iter)
        .map(|(name, item)| (name.to_owned(), written_keys(item)));
    let text_of = |name| document.get(name).and_then(Item::as_str);
    let choice = SendChoice::of_config_text(
        text_of(PRIMARY_COMMENT_ACTION),
        text_of(SECONDARY_COMMENT_ACTION),
    );
    KeyChanges::new(entries).with_send_choice(choice)
}

fn written_keys(item: &Item) -> WrittenKeys {
    let texts = match item.as_value() {
        Some(Value::String(text)) => Some(vec![text.value().clone()]),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| item.as_str().map(str::to_owned))
            .collect(),
        _ => None,
    };
    texts.map_or_else(
        || {
            let written = item.as_value().map_or_else(
                || item.to_string(),
                |value| value.clone().decorated("", "").to_string(),
            );
            WrittenKeys::NotText(written.trim().to_owned())
        },
        WrittenKeys::Texts,
    )
}

fn config_path(path: &Path) -> anyhow::Result<&str> {
    path.to_str()
        .with_context(|| format!("{} is not a path config.toml can hold", path.display()))
}

/// Keeps the spaces and comment around a value it replaces.
fn set_text(table: &mut dyn TableLike, key: &str, text: Option<&str>) {
    set_value(table, key, text.map(Value::from));
}

fn set_value(table: &mut dyn TableLike, key: &str, value: Option<Value>) {
    let Some(mut value) = value else {
        table.remove(key);
        return;
    };
    match table.get_mut(key) {
        Some(Item::Value(old)) => {
            *value.decor_mut() = old.decor().clone();
            *old = value;
        }
        Some(other) => *other = Item::Value(value),
        None => {
            table.insert(key, Item::Value(value));
        }
    }
}
