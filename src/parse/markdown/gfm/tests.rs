// SPDX-License-Identifier: MIT

use super::*;
use crate::parse::ir::blocks::Break;
use crate::parse::ir::map::{Place, places_on_line};
use crate::text::position::ByteInLine;
use std::collections::BTreeMap;

/// Reads `texts` as the lines of a text, where each line starts at the byte 0 of its source line.
fn read_lines(texts: &[&str]) -> ReaderOutput {
    blocks(&source_of(texts)).unwrap_or_default()
}

/// Returns the text of the lines `texts`, where each line starts at the byte 0 of its source line.
fn source_of(texts: &[&str]) -> Source {
    let mut source = Source::default();
    for (index, text) in texts.iter().enumerate() {
        if index > 0 {
            source.text.push('\n');
            source.places.push(None);
        }
        source.text.push_str(text);
        let number = LineNumber::of_index(index);
        source.places.extend(places_on_line(number, text, ByteInLine::ZERO));
    }
    source
}

#[test]
fn a_task_marker_stays_a_marker_where_the_format_resolves_its_label_as_a_link() {
    let source =
        source_of(&["- [x] Done.", "- [X]\tAlso.", "- [ ] Open.", "", "See [x] here.", "", "- [x]Not a task."]);
    let names = Format { names: Some(|_| true), ..GFM };
    let expected = |link: &str| {
        [
            (Scope::ListItem, "Done.".to_string()),
            (Scope::ListItem, "Also.".to_string()),
            (Scope::ListItem, "Open.".to_string()),
            (Scope::Paragraph, format!("See {link} here.")),
            (Scope::ListItem, format!("{link}Not a task.")),
        ]
    };
    assert_eq!(block_summaries(&blocks_of(&source, names).unwrap_or_default()), expected("`x`"));
    assert_eq!(block_summaries(&blocks_cross_referencing(&source).unwrap_or_default()), expected("x"));
}

#[test]
fn a_label_of_blanks_names_no_element() {
    let source = source_of(&["A [] b [ ] c [operator []] d [[]] e."]);
    let names = Format { names: Some(|_| true), ..GFM };
    assert_eq!(
        block_summaries(&blocks_of(&source, names).unwrap_or_default()),
        [(Scope::Paragraph, "A [] b [ ] c [operator []] d [[]] e.".to_string())]
    );
}

#[test]
fn a_code_span_loses_only_the_markers_of_its_containers_at_a_line_start() {
    let output = read_lines(&["> Run `one", "> two`.", "", "Run `one", "    > two`."]);
    assert_eq!(
        block_summaries(&output),
        [(Scope::BlockQuote, "Run `one`|`two`.".to_string()), (Scope::Paragraph, "Run `one`|`> two`.".to_string())]
    );
}

/// Returns the scope of each block and its text, with code in backticks and a break as `|`.
fn block_summaries(output: &ReaderOutput) -> Vec<(Scope, String)> {
    output
        .blocks
        .iter()
        .map(|block| {
            let mut summary = String::new();
            for run in &block.runs {
                match run.kind {
                    Kind::Prose => summary.push_str(&run.text),
                    Kind::Masked => {
                        summary.push('`');
                        summary.push_str(&run.text);
                        summary.push('`');
                    }
                    Kind::Dropped => {}
                    Kind::Break(_) => summary.push('|'),
                }
            }
            (block.scope, summary)
        })
        .collect()
}

#[test]
fn each_block_has_its_scope_and_code_and_links_are_code() {
    let output = read_lines(&[
        "# Title",
        "",
        "Run `x` or <http://a.b> or [a link](u) or www.c.d,",
        "next ![an image](i.png).",
        "",
        "> A quote.",
        "",
        "- One.",
        "- Two.",
    ]);
    assert_eq!(
        block_summaries(&output),
        [
            (Scope::Heading(1), "Title".to_string()),
            (Scope::Paragraph, "Run `x` or `http://a.b` or a link or `www.c.d`,|next .".to_string()),
            (Scope::AltText, "an image".to_string()),
            (Scope::BlockQuote, "A quote.".to_string()),
            (Scope::ListItem, "One.".to_string()),
            (Scope::ListItem, "Two.".to_string()),
        ]
    );
    assert_eq!(output.lists, [BlockList { lead_block_index: None, item_block_indices: vec![4, 5] }]);
    assert_eq!(output.blocks[1].runs[1].places[0], Some(Place::on(3, 5)));
}

#[test]
fn the_text_after_a_comment_on_the_line_of_its_end_is_prose() {
    let output = read_lines(&["<!-- a", "note --> text"]);
    assert_eq!(block_summaries(&output), [(Scope::Paragraph, "text".to_string())]);
}

#[test]
fn a_carriage_return_ends_a_line_and_the_code_after_it_retains_its_place() {
    let output = read_lines(&["日\r,`x`", "::{α`y`"]);
    assert_eq!(block_summaries(&output), [(Scope::Paragraph, "日|,`x`|::{α`y`".to_string())]);
}

#[test]
fn a_table_and_a_block_of_code_produce_no_block_and_html_is_markup_of_its_line() {
    let output =
        read_lines(&["| a | b |", "|---|---|", "| c | d |", "", "```", "x();", "```", "", "<!-- tersely-off: -->"]);
    assert_eq!(block_summaries(&output), []);
    assert_eq!(
        output.skips,
        BTreeMap::from([
            (LineNumber::new(1), Skip::Table),
            (LineNumber::new(2), Skip::Table),
            (LineNumber::new(3), Skip::Table),
            (LineNumber::new(5), Skip::Code),
            (LineNumber::new(6), Skip::Code),
            (LineNumber::new(7), Skip::Code),
        ])
    );
    assert_eq!(output.markup, BTreeMap::from([(LineNumber::new(9), vec!["<!-- tersely-off: -->".to_string()])]));
}

#[test]
fn each_line_of_an_html_table_is_a_line_of_the_table() {
    let output = read_lines(&["<div>", "Text before <table><tr><td>a</td></tr>", "</table>", "</div>"]);
    assert_eq!(output.skips, BTreeMap::from([2, 3].map(|number| (LineNumber::new(number), Skip::Table))));
}

#[test]
fn inline_html_reads_as_an_html_block_does() {
    // An `<img>` inside an element of no prose or of code produces no alt text.
    let output = read_lines(&["A <script><img alt=\"x\"></script> b <code><img alt=\"y\"></code> c."]);
    assert_eq!(block_summaries(&output), [(Scope::Paragraph, "A  b  c.".to_string())]);
    // Inside `script`, only its own end tag is a tag, as in the raw text of an HTML block.
    let output = read_lines(&["A <code>x <script>\"</code>\"</script> y</code> b."]);
    assert_eq!(block_summaries(&output), [(Scope::Paragraph, "A `x  y` b.".to_string())]);
    // The text of a link can contain the end tag of the element.
    let output = read_lines(&["A <script>[x</script> b](u) c."]);
    assert_eq!(block_summaries(&output), [(Scope::Paragraph, "A  b c.".to_string())]);
}

#[test]
fn the_body_of_an_alert_is_a_quote_and_its_marker_is_no_text() {
    let output = read_lines(&["> [!WARNING]", "> Run it first.", "", "> A quote."]);
    assert_eq!(
        block_summaries(&output),
        [(Scope::BlockQuote, "Run it first.".to_string()), (Scope::BlockQuote, "A quote.".to_string())]
    );
}

#[test]
fn an_alert_marker_alone_on_its_line_is_not_prose() {
    let summaries = |lines: &[&str]| block_summaries(&read_lines(lines));
    let quote = |text: &str| (Scope::BlockQuote, text.to_string());
    for marker in ["[!NOTE]", "[!note]", "[!Caution]  ", "[!TIP]\t", "[!IMPORTANT]\\"] {
        let output = read_lines(&[&format!("> {marker}"), "> Body.", "> Two."]);
        assert_eq!(block_summaries(&output), [quote("Body.|Two.")], "{marker}");
        assert_eq!(output.blocks[0].lead.content_starts.keys().map(|number| number.get()).collect::<Vec<_>>(), [2, 3]);
        assert_eq!(summaries(&[&format!("> {marker}")]), [], "{marker}");
    }
    assert_eq!(summaries(&["> [!NOTE]", "> - Item."]), [quote("Item.")]);
    assert_eq!(summaries(&["> [!NOTE]", "> ---", "> Text."]), [quote("Text.")]);
    assert_eq!(summaries(&["> > [!NOTE]", "> > Text."]), [quote("Text.")]);
}

#[test]
fn brackets_of_another_type_or_at_another_place_are_not_an_alert_marker() {
    let summaries = |lines: &[&str]| block_summaries(&read_lines(lines));
    let quote = |text: &str| (Scope::BlockQuote, text.to_string());
    assert_eq!(summaries(&["> [!FOO]", "> Text."]), [quote("[!FOO]|Text.")]);
    assert_eq!(summaries(&["> Text.", "> [!NOTE]"]), [quote("Text.|[!NOTE]")]);
    assert_eq!(summaries(&["[!NOTE]", "Text."]), [(Scope::Paragraph, "[!NOTE]|Text.".to_string())]);
}

#[test]
fn a_block_with_text_after_an_alert_marker_contains_that_text() {
    let output = read_lines(&["> [!NOTE] A *title* `x`.", "> Body.", "> Two."]);
    let block = &output.blocks[0];
    assert_eq!(block_summaries(&output), [(Scope::BlockQuote, "A title `x`.|Body.|Two.".to_string())]);
    assert_eq!(block.runs[0].places[0], Some(Place::on(1, 10)));
    assert_eq!(block.lead.content_starts[&LineNumber::new(1)], ByteInLine::new(10));
    assert!(block.runs.iter().all(|run| !run.kind.is_break() || run.kind == Kind::Break(Break::Soft)));
    // A format can resolve each label as a link.
    let source = source_of(&["> [!NOTE] Title.", "> [Name]"]);
    let output = blocks_cross_referencing(&source).unwrap_or_default();
    assert_eq!(block_summaries(&output), [(Scope::BlockQuote, "Title.|Name".to_string())]);
}

#[test]
fn an_alert_marker_is_prose_only_as_the_text_of_a_link() {
    let cases = [
        ("> [!NOTE](u) A title.", "!NOTE A title.|Body."),
        // These brackets and parentheses open no link.
        ("> [!NOTE](see below) A title.", "(see below) A title.|Body."),
        ("> [!NOTE][x] A title.", "[x] A title.|Body."),
    ];
    for (first_line, text) in cases {
        let output = read_lines(&[first_line, "> Body."]);
        assert_eq!(block_summaries(&output), [(Scope::BlockQuote, text.to_string())]);
    }
}

#[test]
fn the_cells_of_a_table_that_starts_in_another_block_are_not_prose() {
    let output = read_lines(&["Text.", "", "<table>", "", "<tr><td>A cell.</td></tr>", "", "</table>"]);
    assert_eq!(block_summaries(&output), [(Scope::Paragraph, "Text.".to_string())]);
}

#[test]
fn a_sentence_that_names_a_part_of_a_table_stays_prose() {
    let output = read_lines(&["It creates a <tr> element for each row."]);
    assert_eq!(block_summaries(&output), [(Scope::Paragraph, "It creates a  element for each row.".to_string())]);
}

#[test]
fn each_comment_of_an_html_block_is_markup_of_its_line() {
    let output = read_lines(&["<div>", "a <!-- b --> <!-- c -->", "<!-- tersely-off: -->", "</div>"]);
    assert_eq!(
        output.markup,
        BTreeMap::from([
            (LineNumber::new(2), vec!["<!-- b -->".to_string(), "<!-- c -->".to_string()]),
            (LineNumber::new(3), vec!["<!-- tersely-off: -->".to_string()]),
        ])
    );
}

#[test]
fn the_text_of_an_html_block_retains_its_places_after_a_tab_and_before_a_carriage_return() {
    // `comrak` removes the carriage return, and it expands a tab that the list item consumes in part.
    for (texts, start) in [
        (["<div>\r", "Text.<!-- a -->\r", "</div>\r"], Place::on(2, 0)),
        (["- <div>", "\tText.<!-- a -->", "\t</div>"], Place::on(2, 1)),
        (["> <div>", ">\tText.<!-- a -->", "> </div>"], Place::on(2, 2)),
    ] {
        let output = read_lines(&texts);
        let run = &output.blocks[0].runs[0];
        assert_eq!((run.text.as_str(), run.places[0]), ("Text.", Some(start)), "{texts:?}");
        assert!(output.markup.contains_key(&LineNumber::new(2)), "{texts:?}");
    }
}

#[test]
fn a_br_in_a_paragraph_ends_the_line_as_it_does_in_an_html_block() {
    let output = read_lines(&["One<br>two<br/>three<BR />four.", "", "<p>One<br>two</p>", "", "Five<br>", "six."]);
    assert_eq!(
        block_summaries(&output),
        [
            (Scope::Paragraph, "One|two|three|four.".to_string()),
            (Scope::Paragraph, "One|two".to_string()),
            (Scope::Paragraph, "Five|six.".to_string()),
        ]
    );
    // A tag whose name only starts with `br` is not a break.
    let output = read_lines(&["A <brand>name</brand> stays."]);
    assert_eq!(block_summaries(&output), [(Scope::Paragraph, "A name stays.".to_string())]);
}

#[test]
fn the_text_of_code_and_of_no_prose_in_an_html_block_has_the_same_kind_in_a_paragraph() {
    let output = read_lines(&[
        "A <code>x</code> and <kbd>Ctrl</kbd> and <samp>out *a*</samp> end.",
        "",
        "Inline <script>alert(1)</script> and <style>p{}</style> text.",
        "",
        "<div>",
        "A <code>x</code> and <script>alert(1)</script> end.",
        "</div>",
    ]);
    assert_eq!(
        block_summaries(&output),
        [
            (Scope::Paragraph, "A `x` and `Ctrl` and `out a` end.".to_string()),
            (Scope::Paragraph, "Inline  and  text.".to_string()),
            (Scope::Paragraph, "A `x` and  end.|".to_string()),
        ]
    );
    // A tag that nothing closes ends with its paragraph, and a stray end tag opens nothing.
    let output = read_lines(&["A <code>open", "", "B </code>text and <script>x"]);
    assert_eq!(
        block_summaries(&output),
        [(Scope::Paragraph, "A `open`".to_string()), (Scope::Paragraph, "B text and ".to_string())]
    );
}

#[test]
fn the_text_after_the_end_of_an_html_block_on_its_line_is_prose() {
    let output = read_lines(&[
        "<script>alert(1)</script> after script",
        "",
        "<style>",
        "p{}",
        "</style> after style",
        "",
        "<?php if ($a > 1) ?> after instruction",
        "",
        "<!DOCTYPE html> after declaration",
        "",
        "<![CDATA[ a > b ]]> after cdata",
        "",
        "<pre>",
        "kept *x*",
        "</pre> after pre",
    ]);
    assert_eq!(
        block_summaries(&output)
            .iter()
            .map(|(_, text)| text.trim_end_matches('|').trim_end().to_string())
            .collect::<Vec<_>>(),
        [
            "after script",
            "after style",
            "after instruction",
            "after declaration",
            "after cdata",
            "kept *x*",
            "after pre"
        ]
    );
    // If an HTML block contains no prose, it produces no block of the output.
    assert_eq!(block_summaries(&read_lines(&["<script>a</script>", "", "<?x ?>", "", "<!DOCTYPE html>"])), []);
}

#[test]
fn the_alt_text_of_an_image_contains_the_alt_text_of_nested_images() {
    let output = read_lines(&["![a ![b ![c](c.png) d](b.png) e](a.png) and ![f *[g](u)* h](f.png)"]);
    assert_eq!(
        block_summaries(&output)
            .iter()
            .filter(|(scope, _)| *scope == Scope::AltText)
            .map(|(_, text)| text.as_str())
            .collect::<Vec<_>>(),
        ["a b c d e", "f g h"]
    );
}

#[test]
fn a_footnote_reference_stays_a_marker_where_the_format_resolves_each_label_as_a_link() {
    let source = source_of(&["See [Name][] here.[^1]", "", "[^1]: The note."]);
    assert_eq!(
        block_summaries(&blocks_cross_referencing(&source).unwrap_or_default()),
        [(Scope::Paragraph, "See Name here.".to_string()), (Scope::Paragraph, "The note.".to_string())]
    );
}

#[test]
fn a_pre_element_in_an_html_block_ends_the_block_around_it() {
    let output = read_lines(&["<div>", "One:", "<pre>two</pre>", "Three.", "</div>"]);
    assert_eq!(block_summaries(&output), ["One:|", "two", "Three.|"].map(|text| (Scope::Paragraph, text.to_string())));
}

#[test]
fn a_footnote_produces_its_text_without_marker_and_retains_source_order() {
    let output = read_lines(&[
        "First[^1] and second[^note].",
        "",
        "[^1]: The first note.",
        "[^note]: The second",
        "    note over two lines.",
        "",
        "Last paragraph.",
        "",
        "- A list[^1]",
        "",
        "[^late]: Not used, but after the list.",
    ]);
    assert_eq!(
        block_summaries(&output),
        [
            (Scope::Paragraph, "First and second.".to_string()),
            (Scope::Paragraph, "The first note.".to_string()),
            (Scope::Paragraph, "The second|note over two lines.".to_string()),
            (Scope::Paragraph, "Last paragraph.".to_string()),
            (Scope::ListItem, "A list".to_string()),
            (Scope::Paragraph, "Not used, but after the list.".to_string()),
        ]
    );
    assert_eq!(output.blocks[1].runs[0].places[0], Some(Place::on(3, 6)));
    // A reference with no definition is text.
    let output = read_lines(&["Text[^none] here."]);
    assert_eq!(block_summaries(&output), [(Scope::Paragraph, "Text[^none] here.".to_string())]);
}

#[test]
fn a_list_after_a_paragraph_has_it_as_its_lead() {
    let output = read_lines(&["Lead:", "", "1. First.", "2. Second."]);
    assert_eq!(output.lists, [BlockList { lead_block_index: Some(0), item_block_indices: vec![1, 2] }]);
}

#[test]
fn the_alt_text_of_an_img_in_a_paragraph_follows_its_block_as_that_of_an_img_in_an_html_block_does() {
    let output = read_lines(&[
        "Inline <img src=\"b.png\" alt=\"blue dot\"> and <IMG ALT='red dot'> here.",
        "",
        "<img alt=\"block dot\">",
    ]);
    assert_eq!(
        block_summaries(&output),
        [
            (Scope::Paragraph, "Inline  and  here.".to_string()),
            (Scope::AltText, "blue dot".to_string()),
            (Scope::AltText, "red dot".to_string()),
            (Scope::AltText, "block dot".to_string()),
        ]
    );
    // The text of an image is plain text.
    // A tag with no `alt` or an empty `alt` produces no alt text.
    let output = read_lines(&["![a <img alt=\"b\"> c](i.png) <img src=\"x.png\"> <img alt=\"\">"]);
    assert_eq!(block_summaries(&output).iter().filter(|(scope, _)| *scope == Scope::AltText).count(), 1);
}

#[test]
fn ten_thousand_levels_of_inline_marks_and_of_quotes_use_no_stack_of_the_process() {
    let levels = 10_000;
    let summaries_between = |open: &str, close: &str| {
        let output = read_lines(&[&format!("{}x{}", open.repeat(levels), close.repeat(levels))]);
        block_summaries(&output)
    };
    let words = format!("{}x{}", "a ".repeat(levels), " b".repeat(levels));
    for (open, close) in [("*a ", " b*"), ("**a ", " b**")] {
        assert_eq!(summaries_between(open, close), [(Scope::Paragraph, words.clone())], "{open}");
    }
    assert_eq!(
        summaries_between("![a", "](u)"),
        [(Scope::Paragraph, String::new()), (Scope::AltText, format!("{}x", "a".repeat(levels)))]
    );
    let quotes = source_of(&[&format!("{}x", "> ".repeat(levels))]);
    assert_eq!(blocks(&quotes).err(), Some(NestingOverflow { place: Some(Place::on(1, 200)) }));
}

#[test]
fn the_levels_around_a_text_count_with_those_of_the_text() {
    let quotes = source_of(&[&format!("{}x", "> ".repeat(60))]);
    assert!(blocks_inside(&quotes, GFM, 40).is_ok());
    assert_eq!(blocks_inside(&quotes, GFM, 41).err(), Some(NestingOverflow { place: Some(Place::on(1, 118)) }));
}

#[test]
fn the_blocks_before_the_opener_past_the_limit_accompany_the_overflow() {
    let texts_and_overflow = |lines: &[&str]| {
        let OutputUpToLimit { output, overflow, .. } = blocks_up_to_limit(&source_of(lines));
        let texts: Vec<String> = block_summaries(&output).into_iter().map(|(_, text)| text).collect();
        (texts, overflow.and_then(|overflow| overflow.place))
    };
    let quotes = format!("{}x", "> ".repeat(101));
    assert_eq!(
        texts_and_overflow(&["One.", "", "- Two.", "", &quotes, "", "Three."]),
        (vec!["One.".to_string(), "Two.".to_string()], Some(Place::on(5, 200)))
    );
    // The paragraph that contains the opener past the limit is whole.
    let html = "<ul>".repeat(101);
    assert_eq!(
        texts_and_overflow(&[&format!("One {html}two."), "", "Three."]),
        (vec!["One two.".to_string()], Some(Place::on(1, 4 + 100 * 4)))
    );
    assert_eq!(texts_and_overflow(&["One.", "", "Two."]), (vec!["One.".to_string(), "Two.".to_string()], None));
}

#[test]
fn the_start_of_each_table_row_after_the_header_has_its_place() {
    let table = source_of(&["| a | b |", "|---|---|", "| c | d |", "  e", "", "> | a |", "> |---|", "> f", "> # g"]);
    assert_eq!(blocks_up_to_limit(&table).table_body_row_starts, [Place::on(3, 0), Place::on(4, 2), Place::on(8, 2)]);
}

#[test]
fn an_element_that_the_text_of_an_image_opens_ends_with_the_image() {
    for element in ["code", "script"] {
        let output = read_lines(&[&format!("![A <{element}>picture](u) Then prose.")]);
        let paragraph = &output.blocks[0];
        assert_eq!(paragraph.scope, Scope::Paragraph);
        assert!(
            paragraph.runs.iter().any(|run| run.kind == Kind::Prose && run.text.contains("Then prose.")),
            "{element}: {paragraph:?}"
        );
    }
}

#[test]
fn an_end_tag_closes_the_last_open_element_of_its_name_and_all_that_it_contains() {
    let text_of = |line: &str| block_summaries(&read_lines(&[line])).remove(0).1;
    assert_eq!(text_of("a <code>b <kbd>c</code> d</kbd> e."), "a `b c` d e.");
    assert_eq!(text_of("a <code>b <code>c</code> d</code> e."), "a `b c d` e.");
    // If a paragraph opened no `kbd` element, or already closed it, a `</kbd>` closes nothing.
    assert_eq!(text_of("a <code>b</kbd> c</code> d."), "a `b c` d.");
    assert_eq!(text_of("a <kbd>b</kbd> <code>c</kbd> d</code> e."), "a `b` `c d` e.");
    assert_eq!(text_of("a <script>b <code>c</script> d."), "a  d.");
}

#[test]
fn a_tag_in_the_text_of_an_image_changes_no_text_outside_the_image() {
    let summaries = block_summaries(&read_lines(&["a <code>b ![c</code> d](u) e</code> f ![<kbd>g](u) h."]));
    let texts: Vec<&str> = summaries.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(texts, ["a `b  e` f  h.", "`c d`", "`g`"]);
}

#[test]
fn an_img_in_the_text_of_an_image_produces_no_alt_text() {
    let output = read_lines(&["![a <img alt=\"b\"> c](u) and <img alt=\"d\">"]);
    let alt_texts: Vec<String> = block_summaries(&output)
        .into_iter()
        .filter(|(scope, _)| *scope == Scope::AltText)
        .map(|(_, text)| text)
        .collect();
    assert_eq!(alt_texts, ["a  c", "d"]);
}
