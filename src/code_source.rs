use std::collections::BTreeSet;
use std::fmt;
use std::path::Path;
use std::sync::Arc;

use anyhow::Context as _;

use crate::file_path::FilePath;
use crate::line_number::LineNumber;
use crate::local_work_tree::OnDisk;
use crate::pull_request::Sha;
use crate::review_subject::LocalChangeSet;

pub trait CodeSource: Send + Sync {
    fn file_at(&self, sha: &Sha, path: &FilePath) -> anyhow::Result<String>;
    /// Shared, so a cache can hand out what it holds without copying it.
    fn blob_at(&self, sha: &Sha, path: &FilePath) -> anyhow::Result<Arc<[u8]>>;
    /// What a file is at `sha`, without reading it: the blob id names its content, so equal ids are equal bytes.
    fn blob_info_at(&self, sha: &Sha, path: &FilePath) -> anyhow::Result<BlobInfo>;
    fn diff(&self, base: &Sha, head: &Sha) -> anyhow::Result<Vec<FileDiff>>;
    /// `diff` of the files at `paths` alone, on either side.
    fn diff_of_files(
        &self,
        base: &Sha,
        head: &Sha,
        paths: &BTreeSet<&FilePath>,
    ) -> anyhow::Result<Vec<FileDiff>> {
        let mut diffs = self.diff(base, head)?;
        diffs.retain(|diff| {
            [&diff.old_path, &diff.new_path]
                .into_iter()
                .flatten()
                .any(|path| paths.contains(path))
        });
        Ok(diffs)
    }
    fn merge_base(&self, a: &Sha, b: &Sha) -> anyhow::Result<Sha>;
    /// True when the checked-out files are exactly `head`, so they can be opened in an IDE.
    fn working_tree_is_at(&self, head: &Sha) -> bool;
    /// Where a local change set's folder is against its snapshot. Only a local review's clone can tell.
    fn change_set_on_disk(
        &self,
        change_set: &LocalChangeSet,
        snapshot: &Sha,
    ) -> anyhow::Result<OnDisk> {
        anyhow::bail!(
            "{} cannot tell whether {} changed on disk since {snapshot}",
            std::any::type_name::<Self>(),
            change_set.folder().as_path().display()
        )
    }
    /// The clone this source reads, so a file can be opened in an IDE. `None` for the host.
    fn local_clone(&self) -> Option<&Path> {
        None
    }

    /// Why the code is read from the host though the PR's repo has a clone; `None` when it is not.
    fn fallback_reason(&self) -> Option<&str> {
        None
    }

    /// Says which files will be read next, so a source that can fetch them together does.
    fn read_ahead(&self, _files: &[FileAt]) {}
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobInfo {
    pub id: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FileAt {
    pub sha: Sha,
    pub path: FilePath,
}

#[derive(Debug, Default)]
pub struct FileDiff {
    pub old_path: Option<FilePath>,
    pub new_path: Option<FilePath>,
    pub binary: bool,
    pub removed: Vec<Line>,
    pub added: Vec<Line>,
    pub hunks: Vec<Hunk>,
}

/// One run of changed lines, with no unchanged line in it.
#[derive(Debug, Clone)]
pub struct Hunk {
    head_line_above: usize,
    base_line_above: usize,
    pub removed: Vec<Line>,
    pub added: Vec<Line>,
}

impl Hunk {
    /// `@@ -2 +2 @@`, as `git diff -U0` writes it.
    pub fn header(&self) -> String {
        format!(
            "@@ -{} +{} @@",
            header_range(self.base_line_above, self.removed.len()),
            header_range(self.head_line_above, self.added.len())
        )
    }

    /// The last unchanged line at head above this hunk; 0 at the top of the file.
    pub fn head_line_above(&self) -> usize {
        self.head_line_above
    }

    /// The first unchanged line at head below this hunk.
    pub fn head_line_below(&self) -> usize {
        self.head_line_above + self.added.len() + 1
    }

    /// The first unchanged line at base below this hunk.
    pub fn base_line_below(&self) -> usize {
        self.base_line_above + self.removed.len() + 1
    }

    /// The index of the hunk that added this head line. `hunks` are in file order.
    pub fn index_of_added(hunks: &[Self], head_line: usize) -> Option<usize> {
        let index = hunks.partition_point(|hunk| hunk.head_line_below() <= head_line);
        (hunks.get(index)?.head_line_above < head_line).then_some(index)
    }

    /// The index of the hunk that removed this base line. `hunks` are in file order.
    pub fn index_of_removed(hunks: &[Self], base_line: usize) -> Option<usize> {
        let index = hunks.partition_point(|hunk| hunk.base_line_below() <= base_line);
        (hunks.get(index)?.base_line_above < base_line).then_some(index)
    }

    /// The last hunk that ends above this head line. `hunks` are in file order.
    pub fn last_above(hunks: &[Self], head_line: usize) -> Option<&Self> {
        hunks
            .partition_point(|hunk| hunk.head_line_below() <= head_line)
            .checked_sub(1)
            .and_then(|index| hunks.get(index))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileStatus {
    Added,
    Modified,
    Renamed,
    Deleted,
}

impl fmt::Display for FileStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Added => "added",
            Self::Modified => "modified",
            Self::Renamed => "renamed",
            Self::Deleted => "deleted",
        })
    }
}

#[derive(Debug, Clone)]
pub struct Line {
    pub number: LineNumber,
    pub text: String,
}

impl FileDiff {
    pub fn file_path(&self) -> Option<&FilePath> {
        self.new_path.as_ref().or(self.old_path.as_ref())
    }

    pub fn path(&self) -> &str {
        self.file_path().map_or("", FilePath::as_str)
    }

    pub fn status(&self) -> FileStatus {
        match (&self.old_path, &self.new_path) {
            (None, _) => FileStatus::Added,
            (_, None) => FileStatus::Deleted,
            (Some(old), Some(new)) if old != new => FileStatus::Renamed,
            _ => FileStatus::Modified,
        }
    }

    /// The hunk a changed line belongs to, when these are the next lines of both sides: the last
    /// one if it reaches here, else a new one.
    fn hunk_reaching(&mut self, base_line: usize, head_line: usize) -> Option<&mut Hunk> {
        let is_reached = self.hunks.last().is_some_and(|hunk| {
            hunk.base_line_below() == base_line && hunk.head_line_below() == head_line
        });
        if !is_reached {
            self.hunks.push(Hunk {
                head_line_above: head_line.saturating_sub(1),
                base_line_above: base_line.saturating_sub(1),
                removed: Vec::new(),
                added: Vec::new(),
            });
        }
        self.hunks.last_mut()
    }
}

/// Parses `git diff` output. Context lines only separate hunks, so any `-U<n>` gives the hunks of `-U0`.
pub fn parse_unified_diff(patch: &str) -> anyhow::Result<Vec<FileDiff>> {
    let mut files: Vec<FileDiff> = Vec::new();
    let mut old_line = 0;
    let mut new_line = 0;
    let mut old_left = 0;
    let mut new_left = 0;

    for raw in patch.lines() {
        if old_left > 0 || new_left > 0 {
            let Some(file) = files.last_mut() else {
                break;
            };
            if let Some(text) = raw.strip_prefix('-') {
                let line = Line {
                    number: LineNumber::try_from(old_line).context("a removed line of the diff")?,
                    text: text.to_owned(),
                };
                if let Some(hunk) = file.hunk_reaching(old_line, new_line) {
                    hunk.removed.push(line.clone());
                }
                file.removed.push(line);
                old_line += 1;
                old_left -= 1;
            } else if let Some(text) = raw.strip_prefix('+') {
                let line = Line {
                    number: LineNumber::try_from(new_line).context("an added line of the diff")?,
                    text: text.to_owned(),
                };
                if let Some(hunk) = file.hunk_reaching(old_line, new_line) {
                    hunk.added.push(line.clone());
                }
                file.added.push(line);
                new_line += 1;
                new_left -= 1;
            } else if raw.starts_with(' ') || raw.is_empty() {
                old_line += 1;
                new_line += 1;
                old_left -= 1;
                new_left -= 1;
            }
            continue;
        }

        if let Some(paths) = raw.strip_prefix("diff --git ") {
            let path = same_path_in_git_header(paths)?;
            files.push(FileDiff {
                old_path: path.clone(),
                new_path: path,
                ..FileDiff::default()
            });
            continue;
        }
        let Some(file) = files.last_mut() else {
            continue;
        };
        if raw.starts_with("new file mode") {
            file.old_path = None;
        } else if raw.starts_with("deleted file mode") {
            file.new_path = None;
        } else if let Some(path) = raw.strip_prefix("rename from ") {
            file.old_path = Some(repo_path(&unquote(path))?);
        } else if let Some(path) = raw.strip_prefix("rename to ") {
            file.new_path = Some(repo_path(&unquote(path))?);
        } else if let Some(path) = raw.strip_prefix("--- ") {
            file.old_path = path_after_prefix(path, "a/")?;
        } else if let Some(path) = raw.strip_prefix("+++ ") {
            file.new_path = path_after_prefix(path, "b/")?;
        } else if raw.starts_with("Binary files ") {
            file.binary = true;
        } else if let Some((old, new)) = hunk_ranges(raw) {
            (old_line, old_left) = (first_line_of(old), old.1);
            (new_line, new_left) = (first_line_of(new), new.1);
        }
    }
    Ok(files)
}

/// `a/<path> b/<path>` when the path did not change; renames get their paths from `rename from/to`.
fn same_path_in_git_header(paths: &str) -> anyhow::Result<Option<FilePath>> {
    let paths = unquote_pair(paths);
    let Some(half) = paths.len().checked_sub(5).map(|len| len / 2) else {
        return Ok(None);
    };
    let (Some(old), Some(new)) = (paths.get(2..2 + half), paths.get(half + 5..)) else {
        return Ok(None);
    };
    if old != new {
        return Ok(None);
    }
    repo_path(old).map(Some)
}

/// Git ends `---` and `+++` paths that hold a space with a tab. `/dev/null` has no prefix and names no side.
fn path_after_prefix(path: &str, prefix: &str) -> anyhow::Result<Option<FilePath>> {
    let unquoted = unquote(path.trim_end_matches('\t'));
    unquoted.strip_prefix(prefix).map(repo_path).transpose()
}

fn repo_path(path: &str) -> anyhow::Result<FilePath> {
    Ok(FilePath::new(path)?)
}

fn unquote_pair(paths: &str) -> String {
    if !paths.starts_with('"') {
        return paths.to_owned();
    }
    let Some(end) = paths.get(1..).and_then(|rest| rest.find("\" ")) else {
        return paths.to_owned();
    };
    match (paths.get(..end + 2), paths.get(end + 3..)) {
        (Some(first), Some(second)) => format!("{} {}", unquote(first), unquote(second)),
        _ => paths.to_owned(),
    }
}

fn unquote(path: &str) -> String {
    let Some(inner) = path.strip_prefix('"').and_then(|p| p.strip_suffix('"')) else {
        return path.to_owned();
    };
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some(escaped) => out.push(escaped),
            None => {}
        }
    }
    out
}

/// An empty range starts at the line above it.
fn first_line_of((start, count): (usize, usize)) -> usize {
    if count == 0 { start + 1 } else { start }
}

fn header_range(line_above: usize, count: usize) -> String {
    match count {
        0 => format!("{line_above},0"),
        1 => (line_above + 1).to_string(),
        _ => format!("{},{count}", line_above + 1),
    }
}

/// `@@ -start[,count] +start[,count] @@` → ((old start, old count), (new start, new count))
fn hunk_ranges(raw: &str) -> Option<((usize, usize), (usize, usize))> {
    let ranges = raw.strip_prefix("@@ -")?.split(" @@").next()?;
    let (old, new) = ranges.split_once(" +")?;
    Some((range(old)?, range(new)?))
}

fn range(text: &str) -> Option<(usize, usize)> {
    match text.split_once(',') {
        Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
        None => Some((text.parse().ok()?, 1)),
    }
}
