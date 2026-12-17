//! A step's script written as a quoted YAML value, `run: 'restock "$DAY"'`. The injection query hands
//! a node to the shell whole, quotes and all, so the shell would read the script as one string; the
//! text between the quotes is found here instead.

use std::ops::Range;
use std::sync::OnceLock;

use tree_sitter::{Parser, Query, QueryCursor, StreamingIterator};

const QUOTED_SCRIPTS: &str = r#"
(block_mapping_pair
  key: (flow_node) @key
  value: (flow_node [(single_quote_scalar) (double_quote_scalar)] @script)
  (#match? @key "^(run|script|before_script|after_script|command|commands|cmd)$"))
"#;

fn query() -> Option<&'static Query> {
    static QUERY: OnceLock<Option<Query>> = OnceLock::new();
    QUERY
        .get_or_init(|| {
            Query::new(&tree_sitter_yaml::LANGUAGE.into(), QUOTED_SCRIPTS)
                .inspect_err(|error| eprintln!("the YAML script query is broken: {error}"))
                .ok()
        })
        .as_ref()
}

/// The text between the quotes of each quoted script, in source order.
pub(super) fn quoted_scripts(source: &str) -> Vec<Range<usize>> {
    let Some(query) = query() else {
        return Vec::new();
    };
    let Some(script) = query.capture_index_for_name("script") else {
        return Vec::new();
    };
    let mut parser = Parser::new();
    if parser
        .set_language(&tree_sitter_yaml::LANGUAGE.into())
        .is_err()
    {
        return Vec::new();
    }
    let Some(tree) = parser.parse(source, None) else {
        return Vec::new();
    };
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, tree.root_node(), source.as_bytes());
    let mut scripts = Vec::new();
    while let Some(found) = matches.next() {
        for capture in found
            .captures()
            .iter()
            .filter(|capture| capture.index == script)
        {
            let quoted = capture.node.byte_range();
            if quoted.len() >= 2 {
                scripts.push(quoted.start + 1..quoted.end - 1);
            }
        }
    }
    scripts
}
