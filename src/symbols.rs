use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::{Range, RangeInclusive};

use tree_sitter::{Node, Query, QueryCursor, StreamingIterator};

use crate::innermost_span::InnermostSpans;
use crate::language::Language;
use crate::piece_kind::PieceKind;

pub struct Symbol {
    /// `Order::total`
    pub path: String,
    pub kind: PieceKind,
    /// Its docblock's first line, else its own.
    pub first_line: usize,
    /// The line the declaration itself starts on, under its docblock and attributes.
    pub declaration_line: usize,
    pub last_line: usize,
    pub signature: String,
}

/// Where a line of a source file belongs: a symbol, the imports, or the rest of the file.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Slot {
    Symbol(String),
    Imports,
    Top,
}

impl Slot {
    pub fn id(&self) -> String {
        match self {
            Self::Symbol(path) => path.clone(),
            Self::Imports => "imports".to_owned(),
            Self::Top => "(top)".to_owned(),
        }
    }
}

/// A slot as the index keeps it: a symbol by the first one of its path, so symbols that share a path
/// are one slot.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum SlotKey {
    Symbol(usize),
    Imports,
    Top,
}

struct Token {
    text: String,
    line: usize,
}

/// A file's symbols, with what each slot holds sorted once: a file of 30,000 lines has thousands of
/// slots, and each asks for its own tokens.
pub struct Symbols {
    symbols: Vec<Symbol>,
    first_by_path: HashMap<String, usize>,
    innermost: InnermostSpans,
    imports: InnermostSpans,
    tokens: HashMap<SlotKey, Vec<String>>,
    lines: HashMap<SlotKey, Vec<String>>,
}

impl Symbols {
    pub fn find(source: &str, language: Language) -> Self {
        Self::found_by(source, language, language.symbol_query())
    }

    /// What a change can sit in, for every language parsed, cut into pieces or not.
    pub fn scopes(source: &str, language: Language) -> Vec<Symbol> {
        Self::found_by(source, language, Some(language.scope_query())).symbols
    }

    #[expect(
        clippy::expect_used,
        reason = "the symbol queries are compiled in, so they match their grammars"
    )]
    fn found_by(source: &str, language: Language, symbol_query: Option<&str>) -> Self {
        let grammar = language.grammar();
        let mut parser = language.parser();
        let (Some(tree), Some(symbol_query)) = (parser.parse(source, None), symbol_query) else {
            return Self::indexed(source, Vec::new(), &[], Vec::new());
        };
        let query = Query::new(&grammar, symbol_query).expect("valid symbol query");

        let mut found: Vec<(Node, &str, PieceKind)> = Vec::new();
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(&query, tree.root_node(), source.as_bytes());
        while let Some(found_match) = matches.next() {
            let mut name = "";
            let mut definition = None;
            for capture in found_match.captures() {
                let Some(&capture_name) = query.capture_names().get(capture.index as usize) else {
                    continue;
                };
                match capture_name {
                    helper if helper.starts_with('_') => {}
                    "name" => name = text_of(capture.node, source),
                    other => {
                        if let Some(kind) = kind_of(other) {
                            definition = Some((capture.node, kind));
                        }
                    }
                }
            }
            if let Some((node, kind)) = definition {
                found.push((node, name, kind));
            }
        }
        found.sort_by_key(|(node, ..)| (node.start_byte(), std::cmp::Reverse(node.end_byte())));

        let mut symbols = Vec::new();
        let mut enclosing: Vec<(Node, String)> = Vec::new();
        for (node, name, kind) in found {
            let name = name.replace(['#', '@', '/'], "_");
            while enclosing.last().is_some_and(|(outer, _)| {
                outer.end_byte() < node.end_byte() || outer.byte_range() == node.byte_range()
            }) {
                enclosing.pop();
            }
            let path = match enclosing.last() {
                Some((_, outer_path)) => format!("{outer_path}::{name}"),
                None => name,
            };
            let kind = if language.is_test(kind, &path) {
                PieceKind::Test
            } else {
                kind
            };
            symbols.push(Symbol {
                path: path.clone(),
                kind,
                first_line: first_line_with_docblock(node),
                declaration_line: declaration_start(node).start_position().row + 1,
                last_line: node.end_position().row + 1,
                signature: signature_of(node, source),
            });
            enclosing.push((node, path));
        }
        Self::indexed(
            source,
            symbols,
            &import_lines(tree.root_node(), language),
            tokens_of(tree.root_node(), source),
        )
    }

    fn indexed(
        source: &str,
        symbols: Vec<Symbol>,
        imports: &[RangeInclusive<usize>],
        tokens: Vec<Token>,
    ) -> Self {
        let mut first_by_path = HashMap::new();
        for (index, symbol) in symbols.iter().enumerate() {
            first_by_path.entry(symbol.path.clone()).or_insert(index);
        }
        let mut outer_first: Vec<(usize, RangeInclusive<usize>)> = symbols
            .iter()
            .filter_map(|symbol| {
                let first_of_path = *first_by_path.get(&symbol.path)?;
                Some((first_of_path, symbol.first_line..=symbol.last_line))
            })
            .collect();
        outer_first.sort_by_key(|(_, lines)| *lines.start());
        let mut index = Self {
            symbols,
            first_by_path,
            innermost: InnermostSpans::of(outer_first),
            imports: InnermostSpans::of(imports.iter().cloned().enumerate()),
            tokens: HashMap::new(),
            lines: HashMap::new(),
        };
        for token in tokens {
            let slot = index.key_at(token.line);
            index.tokens.entry(slot).or_default().push(token.text);
        }
        for (above, line) in source.lines().enumerate() {
            let slot = index.key_at(above + 1);
            index.lines.entry(slot).or_default().push(line.to_owned());
        }
        index
    }

    fn key_at(&self, line: usize) -> SlotKey {
        if let Some(symbol) = self.innermost.at(line) {
            SlotKey::Symbol(symbol)
        } else if self.imports.at(line).is_some() {
            SlotKey::Imports
        } else {
            SlotKey::Top
        }
    }

    /// `None` for a symbol the file does not have.
    fn key_of(&self, slot: &Slot) -> Option<SlotKey> {
        Some(match slot {
            Slot::Symbol(path) => SlotKey::Symbol(*self.first_by_path.get(path)?),
            Slot::Imports => SlotKey::Imports,
            Slot::Top => SlotKey::Top,
        })
    }

    pub fn slot_at(&self, line: usize) -> Slot {
        match self.key_at(line) {
            SlotKey::Symbol(index) => self
                .symbols
                .get(index)
                .map_or(Slot::Top, |symbol| Slot::Symbol(symbol.path.clone())),
            SlotKey::Imports => Slot::Imports,
            SlotKey::Top => Slot::Top,
        }
    }

    /// Tokens in the lines the slot owns; layout and blank lines are not tokens.
    pub fn tokens_in(&self, slot: &Slot) -> Vec<&str> {
        self.key_of(slot)
            .and_then(|key| self.tokens.get(&key))
            .map_or_default(|tokens| tokens.iter().map(String::as_str).collect())
    }

    pub fn text_in(&self, slot: &Slot) -> String {
        self.key_of(slot)
            .and_then(|key| self.lines.get(&key))
            .map_or_default(|lines| lines.join("\n"))
    }

    /// Maps each base symbol path to the head path it continues as. Same paths pair first,
    /// then the symbols left over pair top-down with the same kind under the same parent.
    pub fn pair_with_head(&self, head: &Self) -> HashMap<String, String> {
        let mut pairs: HashMap<String, String> = HashMap::new();
        let mut claimed: HashSet<&str> = HashSet::new();
        let max_depth = self.symbols.iter().map(|s| depth_of(&s.path)).max();
        for depth in 0..=max_depth.unwrap_or_default() {
            let level: Vec<&Symbol> = self
                .symbols
                .iter()
                .filter(|symbol| depth_of(&symbol.path) == depth)
                .collect();
            let mut unpaired = Vec::new();
            for symbol in level {
                let parent = head_parent_of(&symbol.path, &pairs);
                if parent == HeadParent::Unpaired {
                    continue;
                }
                let head_path = join_path(parent.path(), name_of(&symbol.path));
                if let Some(same_path) = head.named(&head_path) {
                    claimed.insert(&same_path.path);
                    pairs.insert(symbol.path.clone(), head_path);
                } else {
                    unpaired.push((symbol, parent));
                }
            }
            if unpaired.is_empty() {
                continue;
            }
            let mut free: HashMap<(PieceKind, Option<&str>), VecDeque<&str>> = HashMap::new();
            for candidate in &head.symbols {
                if depth_of(&candidate.path) == depth && self.named(&candidate.path).is_none() {
                    free.entry((candidate.kind, parent_of(&candidate.path)))
                        .or_default()
                        .push_back(&candidate.path);
                }
            }
            for (symbol, parent) in &unpaired {
                let Some(candidates) = free.get_mut(&(symbol.kind, parent.path())) else {
                    continue;
                };
                while let Some(candidate) = candidates.pop_front() {
                    if claimed.insert(candidate) {
                        pairs.insert(symbol.path.clone(), candidate.to_owned());
                        break;
                    }
                }
            }
        }
        pairs
    }

    pub fn named(&self, path: &str) -> Option<&Symbol> {
        self.symbols.get(*self.first_by_path.get(path)?)
    }
}

fn depth_of(path: &str) -> usize {
    path.matches("::").count()
}

fn parent_of(path: &str) -> Option<&str> {
    path.rsplit_once("::").map(|(parent, _)| parent)
}

fn name_of(path: &str) -> &str {
    path.rsplit_once("::").map_or(path, |(_, name)| name)
}

fn join_path(parent: Option<&str>, name: &str) -> String {
    parent.map_or_else(|| name.to_owned(), |parent| format!("{parent}::{name}"))
}

/// Where a symbol's parent is at head.
#[derive(PartialEq)]
enum HeadParent {
    TopLevel,
    At(String),
    /// The parent has no head path, so the symbol cannot be paired by name.
    Unpaired,
}

impl HeadParent {
    fn path(&self) -> Option<&str> {
        match self {
            Self::At(path) => Some(path),
            Self::TopLevel | Self::Unpaired => None,
        }
    }
}

fn head_parent_of(path: &str, pairs: &HashMap<String, String>) -> HeadParent {
    match parent_of(path) {
        None => HeadParent::TopLevel,
        Some(parent) => pairs
            .get(parent)
            .map_or(HeadParent::Unpaired, |head| HeadParent::At(head.clone())),
    }
}

/// A docblock sits right above its symbol and belongs to it.
fn first_line_with_docblock(node: Node) -> usize {
    let mut first_row = node.start_position().row;
    let anchor = node
        .parent()
        .filter(|parent| matches!(parent.kind(), "export_statement" | "decorated_definition"))
        .unwrap_or(node);
    first_row = first_row.min(anchor.start_position().row);
    let mut above = anchor.prev_sibling();
    while let Some(comment) = above.filter(|above| {
        matches!(
            above.kind(),
            "comment" | "line_comment" | "block_comment" | "attribute_item"
        )
    }) {
        if comment.end_position().row + 1 < first_row {
            break;
        }
        first_row = comment.start_position().row;
        above = comment.prev_sibling();
    }
    first_row + 1
}

fn import_lines(root: Node, language: Language) -> Vec<RangeInclusive<usize>> {
    let mut lines = Vec::new();
    let mut unvisited = vec![root];
    while let Some(node) = unvisited.pop() {
        if language.is_import(node) {
            lines.push(node.start_position().row + 1..=node.end_position().row + 1);
        } else {
            let mut children = node.walk();
            unvisited.extend(node.children(&mut children));
        }
    }
    lines
}

fn text_of<'a>(node: Node, source: &'a str) -> &'a str {
    source.get(node.byte_range()).unwrap_or_default()
}

fn tokens_of(root: Node, source: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut unvisited = vec![root];
    while let Some(node) = unvisited.pop() {
        if node.child_count() == 0 {
            let text = text_of(node, source);
            if !text.trim().is_empty() {
                tokens.push(Token {
                    text: text.to_owned(),
                    line: node.start_position().row + 1,
                });
            }
        } else {
            let mut children = node.walk();
            let mut node_children: Vec<Node> = node.children(&mut children).collect();
            node_children.reverse();
            unvisited.extend(node_children);
        }
    }
    tokens
}

/// None for a capture that names no kind, such as one a query only uses to find its parts.
fn kind_of(capture: &str) -> Option<PieceKind> {
    Some(match capture {
        "class" => PieceKind::Class,
        "interface" => PieceKind::Interface,
        "trait" => PieceKind::Trait,
        "enum" => PieceKind::Enum,
        "type_alias" => PieceKind::TypeAlias,
        "const" => PieceKind::Const,
        "component" => PieceKind::Component,
        "test" => PieceKind::Test,
        "method" => PieceKind::Method,
        "function" => PieceKind::Function,
        _ => return None,
    })
}

/// The declaration without attributes and body: `public function total(): int`
pub(crate) fn signature_of(node: Node, source: &str) -> String {
    signature_with_origin(node, source).text
}

/// A declaration as one line, and where each of its bytes sits in the source.
pub(crate) struct Signature {
    pub text: String,
    /// The source byte each byte of `text` came from; `NO_ORIGIN` for the single space that
    /// stands for a run of whitespace.
    pub origin: Vec<u32>,
    space_pending: bool,
}

pub(crate) const NO_ORIGIN: u32 = u32::MAX;

impl Signature {
    pub(crate) const fn empty() -> Self {
        Self {
            text: String::new(),
            origin: Vec::new(),
            space_pending: false,
        }
    }

    /// Adds `range` of `source`, whitespace runs collapsed to one space and none at the start.
    pub(crate) fn push(&mut self, source: &str, range: Range<usize>) {
        for (at, c) in source.get(range.clone()).unwrap_or_default().char_indices() {
            if c.is_whitespace() {
                self.space_pending = true;
                continue;
            }
            if self.space_pending && !self.text.is_empty() {
                self.text.push(' ');
                self.origin.push(NO_ORIGIN);
            }
            self.space_pending = false;
            self.text.push(c);
            for byte in 0..c.len_utf8() {
                let from = range.start + at + byte;
                self.origin.push(u32::try_from(from).unwrap_or(NO_ORIGIN));
            }
        }
    }

    /// Without the semicolons that end it.
    pub(crate) fn finished(mut self) -> Self {
        while self.text.ends_with([';', ' ']) {
            self.text.pop();
            self.origin.pop();
        }
        self
    }
}

pub(crate) fn signature_with_origin(node: Node, source: &str) -> Signature {
    let mut signature = Signature::empty();
    push_signature(&mut signature, node, source);
    signature.finished()
}

pub(crate) fn push_signature(signature: &mut Signature, node: Node, source: &str) {
    let start = declaration_start(node).start_byte();
    let end = body_of(node).map_or_else(|| node.end_byte(), |body| body.start_byte());
    let mut from = start;
    for comment in comments_inside(node) {
        if comment.start >= from && comment.end <= end {
            signature.push(source, from..comment.start);
            from = comment.end;
        }
    }
    signature.push(source, from..end.max(from));
}

/// The declaration without the attributes, decorators and comments over it.
fn declaration_start(node: Node) -> Node {
    let mut children = node.walk();
    node.children(&mut children)
        .find(|child| !matches!(child.kind(), "attribute_list" | "decorator" | "comment"))
        .unwrap_or(node)
}

/// Arrow functions and test callbacks keep their body further down:
/// `const Cart = () => {}`, `it("works", () => {})`.
fn body_of(node: Node) -> Option<Node> {
    node.child_by_field_name("body").or_else(|| {
        if node.kind() == "type_spec" {
            // Go: the fields of `type Cart struct {`, the methods of `type Shape interface {`.
            let shape = node.child_by_field_name("type")?;
            let mut children = shape.walk();
            return shape
                .children(&mut children)
                .find(|child| matches!(child.kind(), "field_declaration_list" | "{"));
        }
        if node.kind() == "expression_statement" {
            let arguments = node.named_child(0)?.child_by_field_name("arguments")?;
            let callback = arguments
                .named_child(u32::try_from(arguments.named_child_count().checked_sub(1)?).ok()?)?;
            return callback.child_by_field_name("body");
        }
        let mut children = node.walk();
        let declarator = node
            .children(&mut children)
            .find(|child| child.kind() == "variable_declarator")?;
        declarator
            .child_by_field_name("value")?
            .child_by_field_name("body")
    })
}

fn comments_inside(node: Node) -> Vec<Range<usize>> {
    let mut comments = Vec::new();
    let mut unvisited = vec![node];
    while let Some(node) = unvisited.pop() {
        if node.kind() == "comment" {
            comments.push(node.byte_range());
            continue;
        }
        let mut children = node.walk();
        unvisited.extend(node.children(&mut children));
    }
    comments.sort_by_key(|comment| comment.start);
    comments
}
