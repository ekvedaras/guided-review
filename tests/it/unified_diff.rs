use crate::support::FixtureRepo;
use guided_review::code_source::{Hunk, parse_unified_diff};

const TEN_LINES: &str = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n";

/// What changes in `notes.txt`, its text at base and at head; `None` where the file does not exist.
const CHANGES: &[(&str, Option<&str>, Option<&str>)] = &[
    (
        "one line replaced",
        Some(TEN_LINES),
        Some("1\n2\n3\n4\nfive\n6\n7\n8\n9\n10\n"),
    ),
    (
        "lines added in the middle",
        Some(TEN_LINES),
        Some("1\n2\n3\n4\n5\na\nb\n6\n7\n8\n9\n10\n"),
    ),
    (
        "lines removed in the middle",
        Some(TEN_LINES),
        Some("1\n2\n3\n4\n7\n8\n9\n10\n"),
    ),
    (
        "several changes with few lines between",
        Some(TEN_LINES),
        Some("1\na\n2\n3\n5\nsix\nsix and a half\n7\n8\n10\n"),
    ),
    (
        "lines added at the top and the end",
        Some(TEN_LINES),
        Some("0\n1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n"),
    ),
    (
        "the first and last lines removed",
        Some(TEN_LINES),
        Some("2\n3\n4\n5\n6\n7\n8\n9\n"),
    ),
    (
        "the first and last lines replaced",
        Some(TEN_LINES),
        Some("one\n2\n3\n4\n5\n6\n7\n8\n9\nten\n"),
    ),
    (
        "the line break at the end removed",
        Some("1\n2\n3\n"),
        Some("1\n2\n3"),
    ),
    ("a new file", None, Some("1\n2\n")),
    ("a deleted file", Some("1\n2\n"), None),
];

#[test]
fn a_diff_with_context_lines_has_the_hunks_of_one_without() {
    for (change, base, head) in CHANGES {
        let repo = FixtureRepo::cloned_from("acme/shop");
        let commit = |text: Option<&str>, message: &str| {
            match text {
                Some(text) => repo.write("notes.txt", text),
                None => {
                    std::fs::remove_file(repo.path().join("notes.txt")).ok();
                }
            }
            repo.commit(message)
        };
        let base = commit(*base, "base");
        let head = commit(*head, "head");
        let diff = |context: &str| repo.git(&["diff", "-M", context, &base, &head]);
        let without_context = diff("-U0");

        let expected = parse_unified_diff(&without_context).unwrap();
        let headers: Vec<String> = without_context
            .lines()
            .filter(|line| line.starts_with("@@ "))
            .map(|line| format!("{} @@", line.rsplit_once(" @@").unwrap().0))
            .collect();
        let parsed_headers: Vec<String> = expected
            .iter()
            .flat_map(|file| &file.hunks)
            .map(Hunk::header)
            .collect();
        assert_eq!(parsed_headers, headers, "{change}: git's own hunks");

        for context in ["-U1", "-U3", "-U20"] {
            let parsed = parse_unified_diff(&diff(context)).unwrap();
            assert_eq!(
                format!("{parsed:#?}"),
                format!("{expected:#?}"),
                "{change}, {context}"
            );
        }
    }
}
