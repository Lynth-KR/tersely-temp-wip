// SPDX-License-Identifier: MIT

use super::*;
use crate::parse::ir::map::places_on_line;
use crate::text::position::ByteInLine;
use std::collections::BTreeMap;

/// Reads `texts` as the lines of a comment whose text starts at byte 4 of each line.
fn read_lines(texts: &[&str]) -> ReaderOutput {
    blocks(&source_of(texts)).output
}

/// Returns `texts` as the lines of a comment whose text starts at byte 4 of each line.
fn source_of(texts: &[&str]) -> Source {
    let mut source = Source::default();
    for (index, text) in texts.iter().enumerate() {
        if index > 0 {
            source.text.push('\n');
            source.places.push(None);
        }
        source.text.push_str(text);
        let number = LineNumber::of_index(index);
        source.places.extend(places_on_line(number, text, ByteInLine::new(4)));
    }
    source
}

fn block_runs(output: &ReaderOutput) -> Vec<Vec<(Kind, &str)>> {
    output.blocks.iter().map(|block| block.runs.iter().map(|run| (run.kind, run.text.as_str())).collect()).collect()
}

#[test]
fn the_backslash_of_an_escape_the_brackets_of_a_link_and_the_angles_of_an_autolink_are_markup() {
    let output = read_lines(&[r"a \* [t](u) ![i](p) <https://x> b\", "c"]);
    assert_eq!(
        block_runs(&output),
        [
            vec![
                (Kind::Prose, "a "),
                (Kind::Dropped, "\\"),
                (Kind::Prose, "* "),
                (Kind::Dropped, "["),
                (Kind::Prose, "t"),
                (Kind::Dropped, "](u)"),
                (Kind::Prose, " "),
                (Kind::Dropped, "!["),
                (Kind::Dropped, "](p)"),
                (Kind::Prose, " "),
                (Kind::Dropped, "<"),
                (Kind::Masked, "https://x"),
                (Kind::Dropped, ">"),
                (Kind::Prose, " b"),
                (Kind::Dropped, "\\"),
                // The `\` at the end of the line produces a hard line break.
                (Kind::Break(Break::Hard), "\n"),
                (Kind::Prose, "c"),
            ],
            vec![(Kind::Prose, "i")],
        ]
    );
    // The second backslash of `\\` is the escaped character.
    assert_eq!(
        block_runs(&read_lines(&[r"a \\b"])),
        [vec![(Kind::Prose, "a "), (Kind::Dropped, "\\"), (Kind::Prose, "\\b")]]
    );
}

#[test]
fn an_html_block_that_nests_10000_elements_reads_in_a_time_that_grows_with_the_text() {
    // No limit counts a `div` or a table, so each element retains the state of the text inside it.
    let deep_html = format!("<div>{}x{}{}", "<div>".repeat(10_000), "</div>".repeat(10_000), "</span>".repeat(10_000));
    assert_eq!(block_runs(&read_lines(&[&deep_html])), [vec![(Kind::Prose, "x")]]);
    let tables = format!("<div>{}<p>x</p>", "<table><tr><td>".repeat(10_000));
    assert_eq!(read_lines(&[&tables]).blocks.len(), 0);
}

#[test]
fn the_indent_of_a_line_of_an_html_block_is_no_prose_at_the_place_of_its_tag() {
    // The indent of two blanks arrives as a text with no source.
    // That text once produced a `Prose` blank at the place of `<`.
    let output =
        read_lines(&["Text:", "", "  <MarkerFilter marker=\"Q\"/>", "", "- a", "", "   <div>", "   x", "   </div>"]);
    assert_eq!(
        block_runs(&output),
        [
            vec![(Kind::Prose, "Text:")],
            vec![(Kind::Prose, "a")],
            vec![(Kind::Prose, "x"), (Kind::Break(Break::Soft), "\n")]
        ]
    );
    assert_eq!(output.blocks[2].runs[0].places[0], Some(Place::on(8, 7)));
}

#[test]
fn the_text_after_the_end_of_an_html_block_on_its_line_is_prose_as_in_the_reader_of_gfm() {
    // The reader of `gfm.rs` has a test with the same lines, and both produce the same text.
    let lines = [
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
    ];
    let block_texts = |output: &ReaderOutput| {
        block_runs(output)
            .into_iter()
            .map(|block| block.into_iter().map(|(_, text)| text).collect::<String>().trim_end().to_string())
            .collect::<Vec<_>>()
    };
    let expected = ["after script", "after style", "after instruction", "after declaration", "after cdata"];
    assert_eq!(block_texts(&read_lines(&lines)), [&expected[..], &["kept *x*", "after pre"]].concat());
    assert_eq!(read_lines(&["<script>a</script>", "", "<?x ?>", "", "<!DOCTYPE html>"]).blocks, []);
}

#[test]
fn the_text_after_a_comment_on_the_line_of_its_end_is_prose() {
    let output = read_lines(&["<!-- a", "note --> text", "", "<?php x ?> code"]);
    // The HTML grammar drops the blank at the start of a block.
    assert_eq!(
        block_runs(&output),
        [vec![(Kind::Prose, "text"), (Kind::Break(Break::Soft), "\n")], vec![(Kind::Prose, "code")]]
    );
    assert_eq!(output.blocks[0].runs[0].places[0], Some(Place::on(2, 13)));
}

#[test]
fn the_lines_of_a_block_of_code_are_code_and_html_is_markup_of_its_line() {
    let output = read_lines(&["Text <b>x</b>.", "", "```", "let x;", "```", "", "<!-- tersely-off: -->"]);
    assert_eq!(
        output.skips,
        BTreeMap::from([
            (LineNumber::new(3), Skip::Code),
            (LineNumber::new(4), Skip::Code),
            (LineNumber::new(5), Skip::Code),
        ])
    );
    assert_eq!(
        output.markup,
        BTreeMap::from([
            (LineNumber::new(1), vec!["<b>".to_string(), "</b>".to_string()]),
            (LineNumber::new(7), vec!["<!-- tersely-off: -->".to_string()]),
        ])
    );
}

/// Returns the scope of each block and its runs as `kind:text`, where a break is `|`.
fn block_summaries(output: &ReaderOutput) -> Vec<(Scope, String)> {
    output
        .blocks
        .iter()
        .map(|block| {
            let runs: Vec<String> = block
                .runs
                .iter()
                .map(|run| match run.kind {
                    Kind::Prose => format!("p:{}", run.text),
                    Kind::Masked => format!("c:{}", run.text),
                    Kind::Dropped => format!("m:{}", run.text),
                    Kind::Break(_) => "|".to_string(),
                })
                .collect();
            (block.scope, runs.join(" "))
        })
        .collect()
}

#[test]
fn each_kind_of_block_has_its_scope_and_a_table_produces_none() {
    let output = read_lines(&["# Title", "", "Text.", "", "> Quote.", "", "| h |", "|---|", "| c |"]);
    assert_eq!(
        block_summaries(&output),
        [
            (Scope::Heading(1), "p:Title".to_string()),
            (Scope::Paragraph, "p:Text.".to_string()),
            (Scope::BlockQuote, "p:Quote.".to_string()),
        ]
    );
}

#[test]
fn inline_code_is_code_and_a_line_break_is_a_break() {
    let output = read_lines(&["Run `x` and `a", "b` now  ", "then."]);
    assert_eq!(
        block_summaries(&output),
        [(Scope::Paragraph, "p:Run  c:x p: and  c:a | c:b p: now | p:then.".to_string())]
    );
    let code = &output.blocks[0].runs[1];
    assert_eq!(code.places, [Some(Place::on(1, 9))]);
}

#[test]
fn the_text_of_a_link_is_prose_and_its_destination_is_markup() {
    let output =
        read_lines(&["See [the *page*](http://a.b \"T\") or [x][r], <http://c.d>, [Name].", "", "[r]: http://e.f"]);
    assert_eq!(
            block_summaries(&output),
            [(
                Scope::Paragraph,
                "p:See  m:[ p:the  p:page m:](http://a.b \"T\") p: or  m:[ p:x m:][r] p:,  m:< c:http://c.d m:> p:,  m:[ c:Name m:] p:."
                    .to_string()
            )]
        );
}

#[test]
fn inline_html_is_markup_and_an_html_block_reads_as_html() {
    let output =
        read_lines(&["Some <b>bold</b> text.", "", "<div>Block <code>x</code>.</div>", "", "<pre>", "Pre", "</pre>"]);
    assert_eq!(
        block_summaries(&output),
        [
            (Scope::Paragraph, "p:Some  m:<b> p:bold m:</b> p: text.".to_string()),
            (Scope::Paragraph, "p:Block  c:x p:.".to_string()),
            (Scope::Paragraph, "p:Pre |".to_string()),
        ]
    );
    assert_eq!(output.blocks[1].runs[0].places[0], Some(Place::on(3, 9)));
}

#[test]
fn a_br_ends_its_line_and_a_br_at_the_end_of_a_line_produces_one_break() {
    let output = read_lines(&["One<br>two. Three<BR/>four.", "Five<br>", "six.", "", "Alt ![a<br>b](i.png)."]);
    assert_eq!(
        block_summaries(&output),
        [
            (Scope::Paragraph, "p:One m:<br> | p:two. Three m:<BR/> | p:four. | p:Five m:<br> | p:six.".to_string()),
            (Scope::Paragraph, "p:Alt  m:![ m:](i.png) p:.".to_string()),
            (Scope::AltText, "p:a m:<br> | p:b".to_string()),
        ]
    );
}

#[test]
fn a_code_block_produces_no_block() {
    let output = read_lines(&["Text.", "", "```", "not prose", "```", "", "    indented"]);
    assert_eq!(block_summaries(&output), [(Scope::Paragraph, "p:Text.".to_string())]);
}

#[test]
fn an_image_produces_its_alt_text_after_its_block() {
    let output = read_lines(&["A ![the alt](i.png) here."]);
    assert_eq!(
        block_summaries(&output),
        [(Scope::Paragraph, "p:A  m:![ m:](i.png) p: here.".to_string()), (Scope::AltText, "p:the alt".to_string()),]
    );
    let output = read_lines(&["A ![outer ![inner](in.png) end](i.png) here."]);
    assert_eq!(block_summaries(&output)[1], (Scope::AltText, "p:outer  m:![ p:inner m:](in.png) p: end".to_string()));
}

#[test]
fn the_alt_text_of_an_img_in_a_paragraph_follows_its_block_as_that_of_an_img_in_an_html_block_does() {
    let output = read_lines(&["A <img src=\"a.png\" alt=\"red dot\"> and <IMG ALT='blue dot'> here."]);
    assert_eq!(
        block_summaries(&output),
        [
            (
                Scope::Paragraph,
                "p:A  m:<img src=\"a.png\" alt=\"red dot\"> p: and  m:<IMG ALT='blue dot'> p: here.".to_string()
            ),
            (Scope::AltText, "p:red dot".to_string()),
            (Scope::AltText, "p:blue dot".to_string()),
        ]
    );
    // A tight list item has no paragraph event, so the first inline event opens its paragraph.
    // The alt text follows that paragraph.
    let output = read_lines(&["- <img alt=\"in a list\"> after"]);
    assert_eq!(
        block_summaries(&output),
        [
            (Scope::ListItem, "m:<img alt=\"in a list\"> p: after".to_string()),
            (Scope::AltText, "p:in a list".to_string()),
        ]
    );
    // The text of an image is plain text, and a tag without `alt` or with an empty one produces none.
    let output = read_lines(&["![a <img alt=\"b\"> c](i.png) <img src=\"x.png\"> <img alt=\"\">"]);
    assert_eq!(block_summaries(&output).len(), 2);
    assert_eq!(block_summaries(&output)[1].0, Scope::AltText);
}

#[test]
fn nested_lists_produce_their_items_and_their_leads() {
    let output =
        read_lines(&["Lead:", "", "- one", "  - inner", "- ```", "  code", "  ```", "- [ ] three", "", "  More."]);
    assert_eq!(
        block_summaries(&output),
        [
            (Scope::Paragraph, "p:Lead:".to_string()),
            (Scope::ListItem, "p:one".to_string()),
            (Scope::ListItem, "p:inner".to_string()),
            (Scope::ListItem, "m:[ ] p:three".to_string()),
            (Scope::ListItem, "p:More.".to_string()),
        ]
    );
    assert_eq!(
        output.lists,
        [
            BlockList { lead_block_index: Some(1), item_block_indices: vec![2] },
            BlockList { lead_block_index: Some(0), item_block_indices: vec![1, 3] },
        ]
    );
}

#[test]
fn a_list_nested_in_a_tight_item_has_the_paragraph_of_the_item_as_its_lead() {
    let output = read_lines(&["Lead:", "- one", "  - inner"]);
    assert_eq!(
        output.lists,
        [
            BlockList { lead_block_index: Some(1), item_block_indices: vec![2] },
            BlockList { lead_block_index: Some(0), item_block_indices: vec![1] },
        ]
    );
}

#[test]
fn a_soft_break_of_alt_text_stays_after_a_break_that_ends_the_line_before() {
    let output = read_lines(&["Text<br>", "![alt one", "two](x.png)"]);
    assert_eq!(block_summaries(&output)[1], (Scope::AltText, "p:alt one | p:two".to_string()));
}

#[test]
fn an_escape_and_a_character_reference_retain_the_place_of_their_first_byte() {
    let output = read_lines(&["a\\*b &amp; c"]);
    let runs = &output.blocks[0].runs;
    let text: String = runs.iter().map(|run| run.text.as_str()).collect();
    let places: Vec<Option<Place>> = runs.iter().flat_map(|run| run.places.iter().copied()).collect();
    // The backslash is markup in its own place.
    assert_eq!(text, "a\\*b & c");
    assert_eq!(
        (places[1], places[2], places[5], places[6]),
        (Some(Place::on(1, 5)), Some(Place::on(1, 6)), Some(Place::on(1, 9)), Some(Place::on(1, 14)))
    );
}
