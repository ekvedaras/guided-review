//! The code of a changed file as the Files list's right pane shows it: the whole file at the review's
//! head, coloured like the diff, cut after a few thousand lines.

use std::sync::Arc;

use super::highlight::{Capture, highlight_file_lines};
use super::name_code::{CodePane, PaneLine};
use crate::code_source::CodeSource;
use crate::file_path::FilePath;
use crate::pull_request::Sha;

/// A file longer than this is cut with a "…" line, so a generated file does not become one huge list.
pub const FILE_LINES_AT_MOST: usize = 3000;

/// What to read, owned so the app can run it where it likes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileCodeRequest {
    head: Sha,
    path: FilePath,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileCode {
    Lines(Arc<CodePane>),
    /// Deleted at head, not text, or not readable; says why in a few words.
    Unavailable(String),
}

impl FileCodeRequest {
    pub(super) fn new(head: Sha, path: FilePath) -> Self {
        Self { head, path }
    }

    pub fn path(&self) -> &FilePath {
        &self.path
    }

    pub fn compute(&self, source: &dyn CodeSource) -> FileCode {
        let Ok(text) = source.file_at(&self.head, &self.path) else {
            return FileCode::Unavailable("No text of this file at the PR's head.".to_owned());
        };
        let colours = highlight_file_lines(self.path.as_str(), &text).unwrap_or_default();
        let total = text.lines().count();
        let lines = text
            .lines()
            .take(FILE_LINES_AT_MOST)
            .enumerate()
            .map(|(index, raw)| {
                let captures: Vec<(std::ops::Range<usize>, Capture)> =
                    colours.get(index).map_or_default(|spans| {
                        spans
                            .iter()
                            .map(|span| (span.range(), span.capture))
                            .collect()
                    });
                PaneLine::of(index + 1, raw, &captures)
            })
            .collect();
        FileCode::Lines(Arc::new(CodePane {
            place: self.path.to_string().into(),
            lines,
            cut: total > FILE_LINES_AT_MOST,
            marked: None,
        }))
    }
}
