use guided_review::viewer::{
    AlertKind, Block, CellPart, ColumnAlignment, Markdown, Run, Table, TableCell,
};

fn plain(text: &str) -> Run {
    Run {
        text: text.into(),
        ..Run::default()
    }
}

fn paragraph_runs(block: &Block) -> &[Run] {
    match block {
        Block::Paragraph(runs) => runs,
        other => panic!("expected a paragraph, got {other:?}"),
    }
}

#[test]
fn bold_italic_code_and_links_keep_their_style_in_one_paragraph() {
    let markdown =
        Markdown::parse("a **bold** and *soft* with `code` and [docs](https://x.test/d)");

    let runs = paragraph_runs(&markdown.blocks[0]);
    assert_eq!(runs[0], plain("a "));
    assert!(runs[1].bold && runs[1].text == "bold");
    assert!(runs[3].italic && runs[3].text == "soft");
    assert!(runs[5].code && runs[5].text == "code");
    assert_eq!(runs[7].text, "docs");
    assert_eq!(runs[7].link.as_deref(), Some("https://x.test/d"));
}

#[test]
fn a_fenced_block_keeps_its_language_and_text() {
    let markdown = Markdown::parse("```php\n$a = 1;\n$b = 2;\n```");

    let [
        Block::Code {
            language,
            text,
            spans,
        },
    ] = markdown.blocks.as_slice()
    else {
        panic!("one code block, got {:?}", markdown.blocks);
    };
    assert_eq!(language.as_deref(), Some("php"));
    assert_eq!(text, "$a = 1;\n$b = 2;\n");
    assert_eq!(spans.len(), 2, "one line of colours per line of code");
    assert!(spans.iter().all(|line| !line.is_empty()));
}

#[test]
fn lists_keep_their_items_and_numbering() {
    let markdown = Markdown::parse("- one\n- two\n\n3. three\n4. four");

    let Block::List {
        first_number,
        items,
    } = &markdown.blocks[0]
    else {
        panic!("{:?}", markdown.blocks)
    };
    assert_eq!((*first_number, items.len()), (None, 2));
    assert_eq!(paragraph_runs(&items[1][0]), [plain("two")]);
    let Block::List {
        first_number,
        items,
    } = &markdown.blocks[1]
    else {
        panic!("{:?}", markdown.blocks)
    };
    assert_eq!((*first_number, items.len()), (Some(3), 2));
}

#[test]
fn a_details_block_becomes_a_fold_with_a_summary_and_a_body() {
    let markdown = Markdown::parse(
        "before\n\n<details>\n<summary>Logs <b>here</b></summary>\n\nthe **body**\n\n```\ncode\n```\n\n</details>\n\nafter",
    );

    assert_eq!(markdown.blocks.len(), 3);
    let Block::Details { summary, body } = &markdown.blocks[1] else {
        panic!("{:?}", markdown.blocks)
    };
    assert_eq!(
        summary
            .iter()
            .map(|run| run.text.as_str())
            .collect::<String>(),
        "Logs here"
    );
    assert!(summary[1].bold);
    assert_eq!(body.len(), 2);
    assert!(matches!(body[1], Block::Code { .. }));
    assert_eq!(paragraph_runs(&markdown.blocks[2]), [plain("after")]);
}

#[test]
fn an_unclosed_details_still_ends_with_the_text_it_held() {
    let markdown = Markdown::parse("<details>\n<summary>S</summary>\n\ninside");

    let Block::Details { body, .. } = &markdown.blocks[0] else {
        panic!("{:?}", markdown.blocks)
    };
    assert_eq!(paragraph_runs(&body[0]), [plain("inside")]);
}

#[test]
fn web_pictures_stand_as_blocks_of_their_own_between_the_text_around_them() {
    let markdown = Markdown::parse(
        "Before ![the chart](https://img.test/a.png) after\n\n<img width=\"10\" alt=\"shot\" src=\"https://img.test/b.png\">",
    );

    assert_eq!(paragraph_runs(&markdown.blocks[0]), [plain("Before ")]);
    assert_eq!(
        markdown.blocks[1],
        Block::WebPicture {
            url: "https://img.test/a.png".to_owned(),
            alt: "the chart".to_owned(),
        }
    );
    assert_eq!(paragraph_runs(&markdown.blocks[2]), [plain(" after")]);
    assert_eq!(
        markdown.blocks[3],
        Block::WebPicture {
            url: "https://img.test/b.png".to_owned(),
            alt: "shot".to_owned(),
        }
    );
}

#[test]
fn a_picture_inside_a_link_stays_a_link_so_the_link_keeps_its_target() {
    let markdown =
        Markdown::parse("[![build](https://img.test/badge.svg)](https://ci.test/acme/shop)");

    let run = &paragraph_runs(&markdown.blocks[0])[0];
    assert_eq!(
        (run.text.as_str(), run.link.as_deref()),
        ("build", Some("https://ci.test/acme/shop"))
    );
}

#[test]
fn html_comments_and_unknown_tags_leave_only_their_text() {
    let markdown = Markdown::parse("hi <!-- hidden --> <span>there</span>");

    let text: String = paragraph_runs(&markdown.blocks[0])
        .iter()
        .map(|run| run.text.as_str())
        .collect();
    assert_eq!(text, "hi there");
}

fn linked(markdown: &Markdown) -> Vec<(String, Option<String>)> {
    paragraph_runs(markdown.blocks.first().unwrap())
        .iter()
        .map(|run| (run.text.clone(), run.link.clone()))
        .collect()
}

fn link(text: &str) -> (String, Option<String>) {
    (text.to_owned(), Some(text.to_owned()))
}

fn unlinked(text: &str) -> (String, Option<String>) {
    (text.to_owned(), None)
}

#[test]
fn a_bare_url_is_a_link_without_the_punctuation_after_it() {
    let markdown =
        Markdown::parse("Slack: https://acme.slack.com/archives/C01/p17?ts=1_2 (see it).");

    assert_eq!(
        linked(&markdown),
        [
            unlinked("Slack: "),
            link("https://acme.slack.com/archives/C01/p17?ts=1_2"),
            unlinked(" (see it)."),
        ]
    );
}

#[test]
fn an_angle_bracket_url_is_a_link() {
    let markdown = Markdown::parse("Docs <https://x.test/d>.");

    assert_eq!(linked(&markdown)[1], link("https://x.test/d"));
}

#[test]
fn a_url_in_code_or_inside_a_link_stays_as_it_is() {
    let in_code = Markdown::parse("run `curl https://x.test/a`");
    let in_link = Markdown::parse("[see https://x.test/a](https://x.test/b)");

    assert_eq!(linked(&in_code)[1], unlinked("curl https://x.test/a"));
    assert_eq!(
        linked(&in_link),
        [(
            "see https://x.test/a".to_owned(),
            Some("https://x.test/b".to_owned())
        )]
    );
}

#[test]
fn a_url_keeps_a_closing_parenthesis_it_opened() {
    let markdown = Markdown::parse("see https://x.test/Rust_(language)");

    assert_eq!(linked(&markdown)[1], link("https://x.test/Rust_(language)"));
}

#[test]
fn headings_nested_one_level_down_shrink_and_stop_at_the_smallest() {
    let markdown = Markdown::parse("# Top\n\n###### Least\n\n> ## Quoted").nested_one_level();

    let levels: Vec<u8> = markdown
        .blocks
        .iter()
        .map(|block| match block {
            Block::Heading { level, .. } => *level,
            Block::Quote(inner) => match &inner[0] {
                Block::Heading { level, .. } => *level,
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(levels, [2, 6, 3]);
}

fn all_text(blocks: &[Block]) -> String {
    let mut text = String::new();
    for block in blocks {
        match block {
            Block::Paragraph(runs) | Block::Heading { text: runs, .. } => {
                text.extend(runs.iter().map(|run| run.text.as_str()));
                text.push('\n');
            }
            Block::List { items, .. } => items.iter().for_each(|item| text += &all_text(item)),
            Block::Quote(blocks) | Block::Alert { body: blocks, .. } => text += &all_text(blocks),
            Block::Details { summary, body } => {
                text.extend(summary.iter().map(|run| run.text.as_str()));
                text += &all_text(body);
            }
            Block::Code { text: code, .. } => text += code,
            Block::Rule | Block::Picture { .. } | Block::WebPicture { .. } | Block::Table(_) => {}
        }
    }
    text
}

#[test]
fn a_details_closed_inside_a_list_item_loses_no_text_after_it() {
    let markdown = Markdown::parse("<details>\n\n- item </details>\n- next\n\nafter\n\n# end");

    let text = all_text(&markdown.blocks);
    for expected in ["item", "next", "after", "end"] {
        assert!(
            text.contains(expected),
            "{expected} is missing from {text:?}"
        );
    }
}

#[test]
fn a_details_left_open_inside_a_list_item_ends_with_the_item() {
    let markdown = Markdown::parse("- one <details> two\n- three\n\nafter");

    let text = all_text(&markdown.blocks);
    for expected in ["one", "two", "three", "after"] {
        assert!(
            text.contains(expected),
            "{expected} is missing from {text:?}"
        );
    }
    assert!(matches!(markdown.blocks.last(), Some(Block::Paragraph(_))));
}

#[test]
fn a_diff_fence_colours_plus_and_minus_lines() {
    use guided_review::viewer::{FenceLine, fence_lines};
    let text = " app/\n-  old.php\n+  new.php\n+++ b/file\n--- a/file\n";

    assert_eq!(
        fence_lines(Some("diff"), text),
        [
            FenceLine::Plain,
            FenceLine::Removed,
            FenceLine::Added,
            FenceLine::Plain,
            FenceLine::Plain,
        ]
    );
}

#[test]
fn a_patch_fence_is_coloured_like_a_diff_fence() {
    use guided_review::viewer::{FenceLine, fence_lines};

    assert_eq!(fence_lines(Some("Patch"), "+a"), [FenceLine::Added]);
}

#[test]
fn other_fences_have_only_plain_lines() {
    use guided_review::viewer::{FenceLine, fence_lines};

    assert_eq!(fence_lines(Some("php"), "-1\n+2"), [FenceLine::Plain; 2]);
    assert_eq!(fence_lines(None, "-1"), [FenceLine::Plain]);
}

#[test]
fn mermaid_fences_are_the_diagrams_of_the_text_in_reading_order_even_inside_folds_and_lists() {
    let markdown = Markdown::parse(
        "```mermaid\nflowchart TD\n  A --> B\n```\n\n\
         ```php\n$a = 1;\n```\n\n\
         <details><summary>Before / after</summary>\n\n\
         ```Mermaid\nflowchart LR\n  X --> Y\n```\n\n\
         </details>\n\n\
         - item\n\n  ```mermaid\n  sequenceDiagram\n    A->>B: hi\n  ```\n",
    );

    assert_eq!(
        markdown.diagrams(),
        [
            "flowchart TD\n  A --> B\n",
            "flowchart LR\n  X --> Y\n",
            "sequenceDiagram\n  A->>B: hi\n",
        ]
    );
}

/// A tour's folder holding a 40×20 picture and an explainer page.
fn tour_files() -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    image::RgbaImage::new(40, 20)
        .save(folder.path().join("deadline.png"))
        .unwrap();
    std::fs::write(
        folder.path().join("flow.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="60" height="30"><rect width="60" height="30"/></svg>"#,
    )
    .unwrap();
    std::fs::write(folder.path().join("broken.png"), "not a picture").unwrap();
    std::fs::write(folder.path().join("explainer.html"), "<html></html>").unwrap();
    folder
}

#[test]
fn an_svg_saved_in_the_tours_folder_shows_as_a_picture_of_its_size() {
    let files = tour_files();

    let markdown = Markdown::parse_with_files("![flow](flow.svg)", files.path());

    assert_eq!(
        markdown.blocks[0],
        Block::Picture {
            path: files.path().join("flow.svg"),
            alt: "flow".into(),
            width: 60,
            height: 30,
        }
    );
}

#[test]
fn a_file_in_the_tours_folder_that_is_no_picture_is_a_link_that_opens_it() {
    let files = tour_files();

    let markdown = Markdown::parse_with_files("![broken](broken.png)", files.path());

    let expected = format!("file://{}", files.path().join("broken.png").display());
    assert_eq!(
        paragraph_runs(&markdown.blocks[0])[0].link.as_deref(),
        Some(expected.as_str())
    );
}

#[test]
fn a_picture_saved_in_the_tours_folder_shows_as_a_picture_of_its_size() {
    let files = tour_files();

    let markdown = Markdown::parse_with_files("Before\n\n![deadline](deadline.png)", files.path());

    assert_eq!(
        markdown.blocks[1],
        Block::Picture {
            path: files.path().join("deadline.png"),
            alt: "deadline".into(),
            width: 40,
            height: 20,
        }
    );
}

#[test]
fn a_missing_picture_stays_a_link_and_a_web_picture_is_left_to_the_host() {
    let files = tour_files();

    let markdown = Markdown::parse_with_files(
        "![a](https://example.com/a.png) ![b](gone.png)",
        files.path(),
    );

    assert_eq!(
        markdown.blocks[0],
        Block::WebPicture {
            url: "https://example.com/a.png".to_owned(),
            alt: "a".to_owned(),
        }
    );
    let links: Vec<Option<&str>> = paragraph_runs(&markdown.blocks[1])
        .iter()
        .filter(|run| run.link.is_some())
        .map(|run| run.link.as_deref())
        .collect();
    assert_eq!(links, [Some("gone.png")]);
}

#[test]
fn a_link_to_a_file_in_the_tours_folder_opens_that_file() {
    let files = tour_files();

    let markdown = Markdown::parse_with_files("[Open the explainer](explainer.html)", files.path());

    let expected = format!("file://{}", files.path().join("explainer.html").display());
    assert_eq!(
        paragraph_runs(&markdown.blocks[0])[0].link.as_deref(),
        Some(expected.as_str())
    );
}

fn table_of(block: &Block) -> &Table {
    match block {
        Block::Table(table) => table,
        other => panic!("expected a table, got {other:?}"),
    }
}

fn cell_text(cell: &TableCell) -> String {
    cell.runs().map(|run| run.text.as_str()).collect()
}

#[test]
fn a_summary_table_is_one_table_with_header_rows_and_inline_style() {
    let markdown = Markdown::parse(
        "| | Deal holds all stock |\n|---|---|\n| \u{274c} Before | reminder **sent** |\n| \u{2705} After | reminder **waits** |",
    );

    let [block] = markdown.blocks.as_slice() else {
        panic!("one table, got {:?}", markdown.blocks);
    };
    let table = table_of(block);
    assert_eq!(table.alignments.len(), 2);
    assert_eq!(table.header.len(), 2);
    assert_eq!(cell_text(&table.header[1]), "Deal holds all stock");
    assert_eq!(table.rows.len(), 2);
    assert_eq!(cell_text(&table.rows[0][0]), "\u{274c} Before");
    let sent = &table.rows[0][1];
    assert_eq!(cell_text(sent), "reminder sent");
    assert!(sent.runs().any(|run| run.bold && run.text == "sent"));
    assert_eq!(cell_text(&table.rows[1][1]), "reminder waits");
}

#[test]
fn colons_in_the_separator_line_set_the_column_alignments() {
    let markdown = Markdown::parse("| a | b | c | d |\n|:--|:-:|--:|---|\n| 1 | 2 | 3 | 4 |");

    assert_eq!(
        table_of(&markdown.blocks[0]).alignments,
        [
            ColumnAlignment::Left,
            ColumnAlignment::Center,
            ColumnAlignment::Right,
            ColumnAlignment::Left,
        ]
    );
}

#[test]
fn cells_keep_code_and_links() {
    let markdown = Markdown::parse("| a |\n|---|\n| `x` [d](https://x.test) |");

    let cell = &table_of(&markdown.blocks[0]).rows[0][0];
    assert!(cell.runs().any(|run| run.code && run.text == "x"));
    assert!(
        cell.runs()
            .any(|run| run.link.as_deref() == Some("https://x.test"))
    );
}

#[test]
fn web_pictures_in_table_cells_show_in_their_cells() {
    let markdown = Markdown::parse(
        "| Before | After |\n|---|---|\n| ![Before](https://img.test/a.png) | <img alt=\"After\" src=\"https://img.test/b.png\"> |",
    );

    let row = &table_of(&markdown.blocks[0]).rows[0];
    assert_eq!(
        row[0].parts,
        [CellPart::WebPicture {
            url: "https://img.test/a.png".to_owned(),
            alt: "Before".to_owned(),
        }]
    );
    assert_eq!(
        row[1].parts,
        [CellPart::WebPicture {
            url: "https://img.test/b.png".to_owned(),
            alt: "After".to_owned(),
        }]
    );
}

#[test]
fn a_table_after_a_paragraph_is_a_block_of_its_own() {
    let markdown = Markdown::parse("Before:\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\nAfter.");

    assert!(matches!(
        markdown.blocks.as_slice(),
        [Block::Paragraph(_), Block::Table(_), Block::Paragraph(_)]
    ));
}

#[test]
fn a_table_inside_a_list_item_stays_in_the_item() {
    let markdown = Markdown::parse("- item\n\n  | a | b |\n  |---|---|\n  | 1 | 2 |\n");

    let [Block::List { items, .. }] = markdown.blocks.as_slice() else {
        panic!("one list, got {:?}", markdown.blocks);
    };
    assert!(matches!(
        items[0].as_slice(),
        [Block::Paragraph(_), Block::Table(_)]
    ));
}

#[test]
fn pipes_without_a_separator_line_stay_a_paragraph() {
    let markdown = Markdown::parse("| a | b |\n| 1 | 2 |");

    assert!(matches!(markdown.blocks.as_slice(), [Block::Paragraph(_)]));
}

#[test]
fn a_quote_that_opens_with_a_github_alert_marker_is_that_alert_without_the_marker() {
    for (marker, kind) in [
        ("NOTE", AlertKind::Note),
        ("TIP", AlertKind::Tip),
        ("IMPORTANT", AlertKind::Important),
        ("WARNING", AlertKind::Warning),
        ("CAUTION", AlertKind::Caution),
        ("note", AlertKind::Note),
    ] {
        let markdown = Markdown::parse(&format!("> [!{marker}]\n> Back up **first**."));

        let [Block::Alert { kind: shown, body }] = &markdown.blocks[..] else {
            panic!("{marker}: {:?}", markdown.blocks);
        };
        assert_eq!(*shown, kind);
        assert_eq!(all_text(body), "Back up first.\n");
    }
}

#[test]
fn a_quote_with_an_unknown_marker_stays_a_quote() {
    let markdown = Markdown::parse("> [!OTHER]\n> text");

    assert!(matches!(&markdown.blocks[..], [Block::Quote(_)]));
}
