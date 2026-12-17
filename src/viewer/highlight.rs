use std::collections::HashMap;
use std::ops::Range;
use std::sync::OnceLock;

use tree_sitter_highlight::{HighlightConfiguration, HighlightEvent, Highlighter};

mod blade;
mod yaml_scripts;

use crate::code_source::{CodeSource, FileAt, FileStatus};
use crate::file_path::FilePath;
use crate::pieces::ChangedFile;
use crate::pull_request::Sha;

use super::line_location::Side;

/// What a piece of code is. Spans keep this and not a colour, so a theme switch needs no new highlighting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Capture {
    Attribute,
    Comment,
    Constant,
    ConstantBuiltin,
    Constructor,
    Function,
    FunctionBuiltin,
    FunctionMethod,
    Keyword,
    Number,
    Operator,
    Property,
    Punctuation,
    PunctuationBracket,
    PunctuationDelimiter,
    PunctuationSpecial,
    String,
    StringSpecial,
    Tag,
    Type,
    TypeBuiltin,
    Variable,
    VariableBuiltin,
    VariableParameter,
    /// Markup: drawn in the text colour, in bold, italic or struck through.
    Strong,
    Emphasis,
    Strikethrough,
}

impl Capture {
    pub const ALL: [Self; 27] = [
        Self::Attribute,
        Self::Comment,
        Self::Constant,
        Self::ConstantBuiltin,
        Self::Constructor,
        Self::Function,
        Self::FunctionBuiltin,
        Self::FunctionMethod,
        Self::Keyword,
        Self::Number,
        Self::Operator,
        Self::Property,
        Self::Punctuation,
        Self::PunctuationBracket,
        Self::PunctuationDelimiter,
        Self::PunctuationSpecial,
        Self::String,
        Self::StringSpecial,
        Self::Tag,
        Self::Type,
        Self::TypeBuiltin,
        Self::Variable,
        Self::VariableBuiltin,
        Self::VariableParameter,
        Self::Strong,
        Self::Emphasis,
        Self::Strikethrough,
    ];

    /// The name the grammars' highlight queries use.
    fn query_name(self) -> &'static str {
        match self {
            Self::Attribute => "attribute",
            Self::Comment => "comment",
            Self::Constant => "constant",
            Self::ConstantBuiltin => "constant.builtin",
            Self::Constructor => "constructor",
            Self::Function => "function",
            Self::FunctionBuiltin => "function.builtin",
            Self::FunctionMethod => "function.method",
            Self::Keyword => "keyword",
            Self::Number => "number",
            Self::Operator => "operator",
            Self::Property => "property",
            Self::Punctuation => "punctuation",
            Self::PunctuationBracket => "punctuation.bracket",
            Self::PunctuationDelimiter => "punctuation.delimiter",
            Self::PunctuationSpecial => "punctuation.special",
            Self::String => "string",
            Self::StringSpecial => "string.special",
            Self::Tag => "tag",
            Self::Type => "type",
            Self::TypeBuiltin => "type.builtin",
            Self::Variable => "variable",
            Self::VariableBuiltin => "variable.builtin",
            Self::VariableParameter => "variable.parameter",
            Self::Strong => "strong",
            Self::Emphasis => "emphasis",
            Self::Strikethrough => "strikethrough",
        }
    }
}

/// A coloured stretch of one line: byte offsets into that line's text. Kept for every line of every
/// changed file, so the offsets are `u32`: 12 bytes a span instead of 24.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Span {
    start: u32,
    end: u32,
    pub capture: Capture,
}

impl Span {
    /// None for a line longer than 4 GiB, which stays plain.
    fn new(range: Range<usize>, capture: Capture) -> Option<Self> {
        Some(Self {
            start: u32::try_from(range.start).ok()?,
            end: u32::try_from(range.end).ok()?,
            capture,
        })
    }

    pub fn range(&self) -> Range<usize> {
        let at = |offset: u32| usize::try_from(offset).unwrap_or(usize::MAX);
        at(self.start)..at(self.end)
    }
}

/// The spans of every line of one file in one allocation, instead of one `Vec` per line.
#[derive(Debug, Default)]
struct FileSpans {
    spans: Box<[Span]>,
    /// Where each line's spans end in `spans`.
    line_ends: Box<[u32]>,
}

impl FileSpans {
    fn of(lines: Vec<Vec<Span>>) -> Self {
        let mut line_ends = Vec::with_capacity(lines.len());
        let mut spans = Vec::with_capacity(lines.iter().map(Vec::len).sum());
        for line in lines {
            spans.extend(line);
            line_ends.push(u32::try_from(spans.len()).unwrap_or(u32::MAX));
        }
        Self {
            spans: spans.into(),
            line_ends: line_ends.into(),
        }
    }

    /// `index` counts from 0.
    fn line(&self, index: usize) -> &[Span] {
        let end_of = |line: usize| {
            self.line_ends
                .get(line)
                .and_then(|&end| usize::try_from(end).ok())
        };
        let start = match index.checked_sub(1) {
            Some(previous) => end_of(previous),
            None => Some(0),
        };
        match (start, end_of(index)) {
            (Some(start), Some(end)) => self.spans.get(start..end).unwrap_or(&[]),
            _ => &[],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum HighlightLanguage {
    Php,
    Blade,
    TypeScript,
    Tsx,
    JavaScript,
    Json,
    Css,
    Html,
    Rust,
    Bash,
    Yaml,
    Python,
    Go,
    Sql,
    Markdown,
    /// The text inside a Markdown block, which the Markdown grammar hands on.
    MarkdownInline,
}

impl HighlightLanguage {
    fn for_path(path: &str) -> Option<Self> {
        if path.ends_with(".blade.php") {
            return Some(Self::Blade);
        }
        let extension = path.rsplit_once('.')?.1;
        match extension {
            "php" => Some(Self::Php),
            "ts" | "mts" | "cts" => Some(Self::TypeScript),
            "tsx" => Some(Self::Tsx),
            "js" | "jsx" | "mjs" | "cjs" => Some(Self::JavaScript),
            "json" => Some(Self::Json),
            "css" => Some(Self::Css),
            "html" | "htm" => Some(Self::Html),
            "rs" => Some(Self::Rust),
            "sh" | "bash" | "zsh" => Some(Self::Bash),
            "yml" | "yaml" => Some(Self::Yaml),
            "py" | "pyi" => Some(Self::Python),
            "go" => Some(Self::Go),
            "sql" => Some(Self::Sql),
            "md" | "markdown" => Some(Self::Markdown),
            _ => None,
        }
    }

    /// A script without an extension names its interpreter on its first line instead:
    /// `#!/usr/bin/env python3`, `#!/bin/bash`.
    fn for_file(path: &str, source: &str) -> Option<Self> {
        Self::for_path(path).or_else(|| Self::for_shebang(source))
    }

    fn for_shebang(source: &str) -> Option<Self> {
        let line = source.lines().next()?.strip_prefix("#!")?;
        let mut words = line.split_whitespace();
        let program = words.next()?.rsplit('/').next()?;
        let interpreter = if program == "env" {
            words.find(|word| !word.starts_with('-') && !word.contains('='))?
        } else {
            program
        };
        match interpreter.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.') {
            "python" | "pypy" => Some(Self::Python),
            "sh" | "bash" | "zsh" | "dash" | "ksh" => Some(Self::Bash),
            "node" | "nodejs" | "deno" | "bun" => Some(Self::JavaScript),
            "ts-node" | "tsx" => Some(Self::TypeScript),
            "php" => Some(Self::Php),
            _ => None,
        }
    }

    /// Only a file without an extension may name its language on its first line.
    fn may_have_shebang(path: &str) -> bool {
        let name = path.rsplit('/').next().unwrap_or(path);
        !name.contains('.')
    }

    fn injected(name: &str) -> Option<&'static HighlightConfiguration> {
        Self::for_fence(name).and_then(Self::configuration)
    }

    /// The names code fences use: a file extension or the language's own name.
    fn for_fence(language: &str) -> Option<Self> {
        let extension = match language.to_ascii_lowercase().as_str() {
            "javascript" => "js",
            "typescript" => "ts",
            "shell" | "zsh" | "console" => "sh",
            "yaml" => "yml",
            "rust" => "rs",
            "python" => "py",
            "golang" => "go",
            "markdown" => "md",
            "markdown_inline" => return Some(Self::MarkdownInline),
            "blade" => "blade.php",
            other => return Self::for_path(&format!("snippet.{other}")),
        };
        Self::for_path(&format!("snippet.{extension}"))
    }

    /// None when the language's query is broken, which leaves the file plain.
    fn highlight(self, source: &str) -> Option<Vec<Vec<Span>>> {
        match self {
            Self::Blade => highlight_blade(source),
            Self::Yaml => highlight_yaml(source),
            _ => Some(highlight_file(
                self.configuration()?,
                source,
                &Self::injected,
            )),
        }
    }

    /// Compiling a language's queries takes milliseconds, so each is compiled once, on first use, and shared.
    /// Blade is drawn with the HTML configuration.
    fn configuration(self) -> Option<&'static HighlightConfiguration> {
        const COMPILED_LANGUAGES: [HighlightLanguage; 15] = [
            HighlightLanguage::Php,
            HighlightLanguage::TypeScript,
            HighlightLanguage::Tsx,
            HighlightLanguage::JavaScript,
            HighlightLanguage::Json,
            HighlightLanguage::Css,
            HighlightLanguage::Html,
            HighlightLanguage::Rust,
            HighlightLanguage::Bash,
            HighlightLanguage::Yaml,
            HighlightLanguage::Python,
            HighlightLanguage::Go,
            HighlightLanguage::Sql,
            HighlightLanguage::Markdown,
            HighlightLanguage::MarkdownInline,
        ];
        static COMPILED: [OnceLock<Option<HighlightConfiguration>>; COMPILED_LANGUAGES.len()] =
            [const { OnceLock::new() }; COMPILED_LANGUAGES.len()];
        let language = match self {
            Self::Blade => Self::Html,
            other => other,
        };
        let index = COMPILED_LANGUAGES
            .iter()
            .position(|compiled| *compiled == language)?;
        COMPILED
            .get(index)?
            .get_or_init(|| language.compile())
            .as_ref()
    }

    /// None when the built-in query does not compile; the file then stays plain, and stderr says which language.
    fn compile(self) -> Option<HighlightConfiguration> {
        // The later pattern wins, so a grammar's own additions come after the JavaScript base they extend.
        let (name, language, highlights, injections, locals) = match self {
            Self::Blade => return Self::Html.compile(),
            Self::Php => (
                "php",
                tree_sitter_php::LANGUAGE_PHP.into(),
                tree_sitter_php::HIGHLIGHTS_QUERY.to_owned(),
                "",
                "",
            ),
            Self::TypeScript => (
                "typescript",
                tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
                [
                    tree_sitter_javascript::HIGHLIGHT_QUERY,
                    tree_sitter_typescript::HIGHLIGHTS_QUERY,
                ]
                .join("\n"),
                "",
                tree_sitter_typescript::LOCALS_QUERY,
            ),
            Self::Tsx => (
                "tsx",
                tree_sitter_typescript::LANGUAGE_TSX.into(),
                [
                    tree_sitter_javascript::HIGHLIGHT_QUERY,
                    tree_sitter_javascript::JSX_HIGHLIGHT_QUERY,
                    tree_sitter_typescript::HIGHLIGHTS_QUERY,
                ]
                .join("\n"),
                "",
                tree_sitter_typescript::LOCALS_QUERY,
            ),
            Self::JavaScript => (
                "javascript",
                tree_sitter_javascript::LANGUAGE.into(),
                [
                    tree_sitter_javascript::HIGHLIGHT_QUERY,
                    tree_sitter_javascript::JSX_HIGHLIGHT_QUERY,
                ]
                .join("\n"),
                "",
                tree_sitter_javascript::LOCALS_QUERY,
            ),
            Self::Json => (
                "json",
                tree_sitter_json::LANGUAGE.into(),
                tree_sitter_json::HIGHLIGHTS_QUERY.to_owned(),
                "",
                "",
            ),
            Self::Css => (
                "css",
                tree_sitter_css::LANGUAGE.into(),
                tree_sitter_css::HIGHLIGHTS_QUERY.to_owned(),
                "",
                "",
            ),
            Self::Html => (
                "html",
                tree_sitter_html::LANGUAGE.into(),
                tree_sitter_html::HIGHLIGHTS_QUERY.to_owned(),
                "",
                "",
            ),
            Self::Rust => (
                "rust",
                tree_sitter_rust::LANGUAGE.into(),
                tree_sitter_rust::HIGHLIGHTS_QUERY.to_owned(),
                "",
                "",
            ),
            Self::Bash => (
                "bash",
                tree_sitter_bash::LANGUAGE.into(),
                tree_sitter_bash::HIGHLIGHT_QUERY.to_owned(),
                "",
                "",
            ),
            Self::Yaml => (
                "yaml",
                tree_sitter_yaml::LANGUAGE.into(),
                tree_sitter_yaml::HIGHLIGHTS_QUERY.to_owned(),
                include_str!("../../queries/yaml/injections.scm"),
                "",
            ),
            Self::Python => (
                "python",
                tree_sitter_python::LANGUAGE.into(),
                tree_sitter_python::HIGHLIGHTS_QUERY.to_owned(),
                "",
                "",
            ),
            Self::Go => (
                "go",
                tree_sitter_go::LANGUAGE.into(),
                tree_sitter_go::HIGHLIGHTS_QUERY.to_owned(),
                "",
                "",
            ),
            Self::Sql => (
                "sql",
                tree_sitter_sequel::LANGUAGE.into(),
                tree_sitter_sequel::HIGHLIGHTS_QUERY.to_owned(),
                "",
                "",
            ),
            Self::Markdown => (
                "markdown",
                tree_sitter_md::LANGUAGE.into(),
                include_str!("../../queries/markdown/highlights.scm").to_owned(),
                include_str!("../../queries/markdown/injections.scm"),
                "",
            ),
            Self::MarkdownInline => (
                "markdown_inline",
                tree_sitter_md::INLINE_LANGUAGE.into(),
                include_str!("../../queries/markdown/inline.scm").to_owned(),
                "",
                "",
            ),
        };
        let mut configuration =
            HighlightConfiguration::new(language, name, &highlights, injections, locals)
                .inspect_err(|error| eprintln!("the {name} highlight query is broken: {error}"))
                .ok()?;
        let names: Vec<&str> = Capture::ALL
            .iter()
            .map(|capture| capture.query_name())
            .collect();
        configuration.configure(&names);
        Some(configuration)
    }
}

/// The configuration of a language a file names inside itself, as YAML names shell for a step's `run`.
type Injected<'a> = &'a dyn Fn(&str) -> Option<&'static HighlightConfiguration>;

/// For a part coloured on its own, which names no other language inside it.
fn no_injections(_: &str) -> Option<&'static HighlightConfiguration> {
    None
}

/// Spans per line of a whole file. Whole files, because a PHP fragment is read as HTML
/// and a multi-line string or comment is only coloured right with the lines around it.
fn highlight_file(
    configuration: &HighlightConfiguration,
    source: &str,
    injected: Injected,
) -> Vec<Vec<Span>> {
    split_into_lines(source, &highlight_ranges(configuration, source, injected))
}

/// A Blade file is HTML with Blade parts and PHP in them, each part coloured by its own grammar.
fn highlight_blade(source: &str) -> Option<Vec<Vec<Span>>> {
    let html = HighlightLanguage::Html.configuration()?;
    let php = HighlightLanguage::Php.configuration()?;
    let ranges = blade::BladeScan::of(source).coloured(source, html, php);
    Some(split_into_lines(source, &ranges))
}

/// YAML with each quoted step script coloured as shell between its quotes.
fn highlight_yaml(source: &str) -> Option<Vec<Vec<Span>>> {
    let yaml = HighlightLanguage::Yaml.configuration()?;
    let shell = HighlightLanguage::Bash.configuration()?;
    let scripts = yaml_scripts::quoted_scripts(source);
    let mut ranges: Vec<(Range<usize>, Capture)> =
        highlight_ranges(yaml, source, &HighlightLanguage::injected)
            .into_iter()
            .flat_map(|(range, capture)| {
                outside(range, &scripts)
                    .into_iter()
                    .map(move |part| (part, capture))
            })
            .collect();
    for script in &scripts {
        let Some(text) = source.get(script.clone()) else {
            continue;
        };
        ranges.extend(
            highlight_ranges(shell, text, &no_injections)
                .into_iter()
                .map(|(range, capture)| {
                    (
                        range.start + script.start..range.end + script.start,
                        capture,
                    )
                }),
        );
    }
    ranges.sort_by_key(|(range, _)| range.start);
    Some(split_into_lines(source, &ranges))
}

/// The parts of `range` that no script covers.
fn outside(range: Range<usize>, scripts: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut parts = vec![range];
    for script in scripts {
        parts = parts
            .into_iter()
            .flat_map(|part| {
                [
                    part.start..part.end.min(script.start),
                    part.start.max(script.end)..part.end,
                ]
            })
            .filter(|part| !part.is_empty())
            .collect();
    }
    parts
}

/// The innermost capture of every coloured stretch, in source order.
fn highlight_ranges(
    configuration: &HighlightConfiguration,
    source: &str,
    injected: Injected,
) -> Vec<(Range<usize>, Capture)> {
    let mut ranges = Vec::new();
    let mut highlighter = Highlighter::new();
    let Ok(events) = highlighter.highlight(configuration, source.as_bytes(), None, None, |name| {
        injected(name)
    }) else {
        return ranges;
    };
    let mut open: Vec<usize> = Vec::new();
    for event in events.map_while(Result::ok) {
        match event {
            HighlightEvent::HighlightStart(highlight) => open.push(highlight.0),
            HighlightEvent::HighlightEnd => {
                open.pop();
            }
            HighlightEvent::Source { start, end } => {
                if let Some(capture) = open.last().and_then(|&open| Capture::ALL.get(open)) {
                    ranges.push((start..end, *capture));
                }
            }
        }
    }
    ranges
}

fn split_into_lines(source: &str, ranges: &[(Range<usize>, Capture)]) -> Vec<Vec<Span>> {
    let line_starts: Vec<usize> = std::iter::once(0)
        .chain(source.match_indices('\n').map(|(at, _)| at + 1))
        .collect();
    let mut lines: Vec<Vec<Span>> = vec![Vec::new(); line_starts.len()];
    for (range, capture) in ranges {
        let mut at = range.start;
        while at < range.end {
            let line = line_starts.partition_point(|&line_start| line_start <= at) - 1;
            let line_end = line_starts
                .get(line + 1)
                .map_or(source.len(), |&next| next - 1);
            let stop = range.end.min(line_end);
            let (Some(&line_start), Some(spans)) = (line_starts.get(line), lines.get_mut(line))
            else {
                break;
            };
            if stop > at
                && let Some(span) = Span::new(at - line_start..stop - line_start, *capture)
            {
                spans.push(span);
            }
            at = stop.max(line_end) + 1;
        }
    }
    lines
}

#[derive(Debug, Clone)]
struct Target {
    side: Side,
    sha: Sha,
    /// Where to read the file at `sha`.
    path: FilePath,
    /// The name the review shows it under.
    shown_path: FilePath,
}

/// What to highlight, owned so it can move to a background thread.
#[derive(Debug, Clone)]
pub struct HighlightRequest {
    base: Sha,
    head: Sha,
    targets: Vec<Target>,
}

impl HighlightRequest {
    pub(super) fn for_files(files: &[ChangedFile], base: &Sha, head: &Sha) -> Self {
        let mut targets = Vec::new();
        for file in files {
            if file.status != FileStatus::Added {
                targets.push(Target {
                    side: Side::Base,
                    sha: base.clone(),
                    path: file.old_path.as_ref().unwrap_or(&file.path).clone(),
                    shown_path: file.path.clone(),
                });
            }
            if file.status != FileStatus::Deleted {
                targets.push(Target {
                    side: Side::Head,
                    sha: head.clone(),
                    path: file.path.clone(),
                    shown_path: file.path.clone(),
                });
            }
        }
        targets.retain(|target| {
            HighlightLanguage::for_path(target.path.as_str()).is_some()
                || HighlightLanguage::may_have_shebang(target.path.as_str())
        });
        Self {
            base: base.clone(),
            head: head.clone(),
            targets,
        }
    }

    /// A file that cannot be read stays plain.
    pub fn compute(&self, source: &dyn CodeSource) -> Highlights {
        source.read_ahead(
            &self
                .targets
                .iter()
                .map(|target| FileAt {
                    sha: target.sha.clone(),
                    path: target.path.clone(),
                })
                .collect::<Vec<_>>(),
        );
        let mut base = HashMap::new();
        let mut head = HashMap::new();
        for target in &self.targets {
            let Ok(text) = source.file_at(&target.sha, &target.path) else {
                continue;
            };
            let Some(language) = HighlightLanguage::for_file(target.path.as_str(), &text) else {
                continue;
            };
            let Some(lines) = language.highlight(&text) else {
                continue;
            };
            let side = match target.side {
                Side::Base => &mut base,
                Side::Head => &mut head,
            };
            side.insert(target.shown_path.clone(), FileSpans::of(lines));
        }
        Highlights {
            base_sha: self.base.clone(),
            head_sha: self.head.clone(),
            base,
            head,
        }
    }
}

#[derive(Debug, Default)]
pub struct Highlights {
    base_sha: Sha,
    head_sha: Sha,
    /// Spans per line, by the path the review shows the file under; one map per side, so a lookup borrows the path.
    base: HashMap<FilePath, FileSpans>,
    head: HashMap<FilePath, FileSpans>,
}

impl Highlights {
    pub(super) fn is_of(&self, base: &Sha, head: &Sha) -> bool {
        self.base_sha == *base && self.head_sha == *head
    }

    pub(super) fn spans(&self, side: Side, path: &str, line: usize) -> &[Span] {
        let files = match side {
            Side::Base => &self.base,
            Side::Head => &self.head,
        };
        files
            .get(path)
            .map_or(&[], |lines| lines.line(line.wrapping_sub(1)))
    }
}

/// Spans per line of a whole file, read in the context of all its lines; `None` for a file the
/// highlighter has no language for.
pub fn highlight_file_lines(path: &str, source: &str) -> Option<Vec<Vec<Span>>> {
    HighlightLanguage::for_file(path, source)?.highlight(source)
}

/// Spans per line of a code fence in a comment. A language we cannot colour gives plain lines.
pub fn highlight_snippet(language: Option<&str>, text: &str) -> Vec<Vec<Span>> {
    let line_count = text.lines().count();
    let Some(language) = language.and_then(HighlightLanguage::for_fence) else {
        return vec![Vec::new(); line_count];
    };
    // A PHP fragment without an opening tag is read as HTML, so give it one and drop its line again.
    let needs_php_tag = language == HighlightLanguage::Php && !text.trim_start().starts_with("<?");
    let source = if needs_php_tag {
        format!("<?php\n{text}")
    } else {
        text.to_owned()
    };
    let Some(mut lines) = language.highlight(&source) else {
        return vec![Vec::new(); line_count];
    };
    if needs_php_tag {
        lines.remove(0);
    }
    lines.resize(line_count, Vec::new());
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(range: Range<usize>) -> Span {
        Span::new(range, Capture::Keyword).unwrap()
    }

    #[test]
    fn a_span_is_twelve_bytes() {
        assert_eq!(size_of::<Span>(), 12);
    }

    #[test]
    fn each_line_gets_its_own_spans_back_from_the_one_list() {
        let file = FileSpans::of(vec![vec![span(0..2)], vec![], vec![span(1..3), span(4..5)]]);

        assert_eq!(file.line(0), [span(0..2)]);
        assert_eq!(file.line(1), [] as [Span; 0]);
        assert_eq!(file.line(2), [span(1..3), span(4..5)]);
        assert_eq!(file.line(3), [] as [Span; 0]);
        assert_eq!(file.line(usize::MAX), [] as [Span; 0]);
    }
}
