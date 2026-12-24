// SPDX-License-Identifier: MIT
//! These tests state the blocks that the reader produces from a comment.
//!
//! The expected text of each margin and each part is the value that the tools produce for the input of the test.
//! The compiler is the Swift snapshot 2026-12-01-a.
//! `swiftc -emit-symbol-graph` emits the lines of a comment.
//! DocC is swift-docc eef84f8 with swift-markdown ea1d88b.
//! Its tree of a comment contains the blocks.
//! A run of these tools on the input of a test shows the value.

use super::*;
use crate::parse::comments_of;
use crate::parse::extract::CommentKind;
use crate::parse::ir::blocks::{BlockList, Skip};
use crate::parse::ir::map::Scope::{AltText, BlockQuote, Heading, ListItem, Paragraph};

/// Returns the blocks of each doc comment that follows no code in the Swift source `text`.
/// `tags` are the tags of the project.
fn read_with(text: &str, tags: &ProjectTags) -> Vec<ReaderOutput> {
    comments_of("a.swift", text)
        .unwrap_or_default()
        .iter()
        .filter(|comment| comment.kind == CommentKind::Doc && !comment.follows_code)
        .map(|comment| read(comment, tags))
        .collect()
}

/// Returns the scope and the text of each block.
/// Code is in backticks.
/// Markup is absent.
/// A break appears as `|`.
fn shapes_of(output: &ReaderOutput) -> Vec<(Scope, String)> {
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
            (block.scope, summary.trim().to_string())
        })
        .collect()
}

/// Returns the scope and the text of each block of each doc comment of `text`.
fn read_all(text: &str) -> Vec<(Scope, String)> {
    read_with(text, &ProjectTags::default()).iter().flat_map(shapes_of).collect()
}

/// Returns the text of each block of each doc comment, without the scope.
fn texts(text: &str) -> Vec<String> {
    read_all(text).into_iter().map(|(_, summary)| summary).collect()
}

fn shape(scope: Scope, text: &str) -> (Scope, String) {
    (scope, text.to_string())
}

/// Returns the lines of the text that DocC reads from the doc comments of `source`, one list for each comment.
fn lines_of(source: &str) -> Vec<Vec<String>> {
    comments_of("a.swift", source)
        .unwrap_or_default()
        .iter()
        .filter(|comment| comment.kind == CommentKind::Doc)
        .map(|comment| {
            let text = text::text_of(comment);
            text.lines.iter().map(|range| text.source.text[range.clone()].to_string()).collect()
        })
        .collect()
}

/// Returns the source of a declaration that the doc comment of the lines `lines` documents.
/// Each line of that comment starts with `///`.
fn doc(lines: &[&str]) -> String {
    let mut source = String::from("func z() {}\n");
    for line in lines {
        source.push_str(if line.is_empty() { "///\n" } else { "/// " });
        if !line.is_empty() {
            source.push_str(line);
            source.push('\n');
        }
    }
    source.push_str("func f() {}\n");
    source
}

/// Returns the scope and the text of each block of the comment that `doc` builds from `lines`.
fn blocks_of(lines: &[&str]) -> Vec<(Scope, String)> {
    read_all(&doc(lines))
}

fn strings(lines: &[&str]) -> Vec<String> {
    lines.iter().map(ToString::to_string).collect()
}

/// Returns the lines of the text of the doc comment `comment`, which a declaration follows and another precedes.
fn one(comment: &str) -> Vec<String> {
    lines_of(&format!("func z() {{}}\n{comment}\nfunc f() {{}}\n")).into_iter().next().unwrap_or_default()
}

#[test]
fn the_compiler_reads_extra_delimiters_as_text_after_a_marker() {
    let source = "func z() {}\n/// Before.\n///* Star text.\n/// After.\nfunc a() {}\n\n//// Extra slash.\nfunc b() {}\n\n/***** Many stars. */\nfunc c() {}\n";
    assert_eq!(
        lines_of(source),
        [strings(&["Before.", "* Star text.", "After."]), strings(&["/ Extra slash."]), strings(&["*** Many stars. "])]
    );
    assert_eq!(
        read_all(source),
        [
            shape(Paragraph, "Before."),
            shape(ListItem, "Star text.|After."),
            shape(Paragraph, "/ Extra slash."),
            shape(Paragraph, "*** Many stars."),
        ]
    );
}

#[test]
fn a_line_comment_loses_three_bytes_and_the_indent_of_its_first_line_that_contains_bytes() {
    // The compiler drops the seven blanks from the second line too, up to the one blank that the line has.
    let source = "///       First sentence.\n/// Second sentence.\nfunc f() {}\n";
    assert_eq!(lines_of(source), [strings(&["First sentence.", "Second sentence."])]);
    // A line of blanks contains bytes, so its seven blanks set the indent of the lines under it.
    let source = "///\n///       \n///   Indented first text.\n/// Last text.\nfunc f() {}\n";
    assert_eq!(lines_of(source), [strings(&["", "", "Indented first text.", "Last text."])]);
}

#[test]
fn docc_drops_the_least_indent_of_the_lines_that_contain_text() {
    // The compiler drops the indent of the first line from each line.
    // DocC counts the blanks that remain.
    // Here at least one line has none.
    assert_eq!(lines_of("/// a\n///   b\n///\n///  c\nfunc f() {}\n"), [strings(&["a", "  b", "", " c"])]);
    assert_eq!(lines_of("///    a\n///   b\n///\nfunc f() {}\n"), [strings(&["a", "b", ""])][..]);
}

#[test]
fn the_compiler_cuts_a_block_comment_at_its_opener_its_closer_and_the_line_ending_after_the_opener() {
    assert_eq!(one("/** Same line. */"), ["Same line. "]);
    assert_eq!(one("/** First\n * second\n */"), ["First", "* second", ""]);
    assert_eq!(one("/** */"), [""]);
    for empty in ["/**\n*/", "/***/"] {
        assert_eq!(one(empty), Vec::<String>::new(), "{empty:?}");
    }
}

#[test]
fn a_block_comment_has_a_margin_when_the_line_after_the_opener_has_it() {
    // The margin is ` * ` after as many spaces as the column of the comment opener, or ` *` before a line ending.
    assert_eq!(
        one("/**\n * A block paragraph.\n *\n *     f()\n Nonmatching margin.\n */"),
        ["A block paragraph.", "", "    f()", " Nonmatching margin.", " "]
    );
    assert_eq!(one("/**\n Plain block.\n   Indented more.\n */"), ["Plain block.", "  Indented more.", ""]);
    assert_eq!(
        one("  /**\n   * Indented comment.\n   *\n   * Second.\n   */"),
        ["Indented comment.", "", "Second.", "   "]
    );
    // The last line has no line ending after it, so the ` *` on that line is not a margin.
    assert_eq!(one("/**\n * Margin with trailing star.\n **/"), ["Margin with trailing star.", " *"]);
    assert_eq!(one("/**\n * Only star line below.\n *\n */"), ["Only star line below.", "", " "]);
    assert_eq!(one("/**\n * a\n *\n * \n * b\n */"), ["a", "", "", "b", " "]);
    assert_eq!(one("/**\n * a\n * b */"), ["a", "b "]);
    assert_eq!(one("/**\n * a\n */ "), ["a", " "]);
}

#[test]
fn a_margin_that_the_first_line_lacks_or_that_a_line_does_not_match_stays_text() {
    // The comment is at column 0, so the line below the comment opener has a margin only if that line opens with ` * `.
    assert_eq!(
        one("/**\n   * Art with wrong column.\n   * Second.\n */"),
        ["* Art with wrong column.", "* Second.", ""]
    );
    assert_eq!(
        one("/** Inline start\n * second line with art\n * third\n */"),
        ["Inline start", "* second line with art", "* third", ""]
    );
    assert_eq!(one("/**\n *Missing space after star.\n * Next.\n */"), ["*Missing space after star.", "* Next.", ""]);
    assert_eq!(one("/**\n\u{a0}* NBSP before star.\n * Next.\n */"), ["* NBSP before star.", "* Next.", ""][..]);
}

#[test]
fn the_indent_of_the_first_line_that_contains_bytes_decides_what_each_line_loses() {
    // A line of blanks contains bytes.
    // A line of blanks that is longer than the indent retains the blanks after the indent.
    assert_eq!(one("///\n///   "), ["", ""]);
    assert_eq!(one("/// a\n///      \n/// b"), ["a", "     ", "b"]);
    assert_eq!(one("///\n///  a\n///   b"), ["", "a", " b"]);
    assert_eq!(one("/** a\n  b\n    c\n */"), ["a", " b", "   c", ""]);
    assert_eq!(one("/**\n   a\n  b\n    c\n*/"), ["a", "b", " c"]);
    // A tab, a vertical tab and a form feed are one byte of indent each.
    assert_eq!(one("/**\n\tTab indented block.\n\tSecond tab line.\n*/"), ["Tab indented block.", "Second tab line."]);
    assert_eq!(one("/// \tTab after marker.\n///\tTab at marker."), ["Tab after marker.", "Tab at marker."]);
    assert_eq!(one("///\u{b}\u{c}VT and FF indent.\n///  Next."), ["VT and FF indent.", "Next."]);
}

#[test]
fn docc_drops_the_least_count_of_leading_whitespace_characters_in_the_text() {
    // The compiler counts blanks of ASCII only.
    // DocC counts the characters that Unicode calls whitespace, so DocC removes the no-break spaces in the second step.
    // The tree shows `NBSP indent.` at column 1 and a no-break space in front of `Mixed.`.
    assert_eq!(one("/// \u{a0}\u{a0}NBSP indent.\n///   \u{a0}Mixed."), ["NBSP indent.", "\u{a0}Mixed."]);
    assert_eq!(one("///   \n///  \n///     text\n///  more"), ["", "", "  text", "more"]);
    // The compiler drops the three blanks of the second line.
    // DocC drops nothing from a comment of blank lines only.
    assert_eq!(one("///\n///   "), ["", ""]);
}

#[test]
fn each_byte_of_the_text_retains_its_source_place() {
    // The text has a character of two bytes.
    let source = "    /// \u{e9}a *b*\n    ///  c\n    func f() {}\n";
    let comment = comments_of("a.swift", source).unwrap_or_default().remove(0);
    let output = read(&comment, &ProjectTags::default());
    // The first line loses the byte after its comment marker.
    // The second line loses one of the two blanks after its comment marker.
    let offsets: Vec<(usize, usize)> = output.blocks[0]
        .runs
        .iter()
        .flat_map(|run| run.places.iter().flatten())
        .map(|place| (place.line.get(), place.offset.get()))
        .collect();
    assert_eq!(offsets[..3], [(1, 8), (1, 8), (1, 10)]);
    assert!(offsets.contains(&(2, 9)));
}

#[test]
fn a_bullet_aside_has_a_label_that_is_markup_and_a_description_that_is_a_quote() {
    // These are the aside kinds of `Aside.Kind` that have a body of prose.
    // The match compares the whole name.
    // The match ignores the case.
    for kind in [
        "Note",
        "Tip",
        "Important",
        "Experiment",
        "Warning",
        "Attention",
        "Bug",
        "Complexity",
        "Invariant",
        "Postcondition",
        "Precondition",
        "Remark",
        "Requires",
        "ToDo",
        "nOtE",
    ] {
        let line = format!("- {kind}: A description.");
        assert_eq!(
            blocks_of(&["Summary.", "", &line]),
            [shape(Paragraph, "Summary."), shape(BlockQuote, "A description.")]
        );
    }
}

#[test]
fn the_description_of_throws_is_a_paragraph_as_the_guide_describes_it() {
    // The guide describes a `Throws` section like a `Returns` section.
    // swift-docc eef84f8 `TaggedListItemExtractor.visitDocument` converts the item into an aside.
    // The reader follows the guide.
    assert_eq!(
        blocks_of(&["- Throws: An error.", "- tHrOwS: Another error.", "- Throws foo: Not a callout."]),
        [
            shape(Paragraph, "An error."),
            shape(Paragraph, "Another error."),
            shape(ListItem, "Throws foo: Not a callout.")
        ]
    );
}

#[test]
fn the_variants_of_a_mutating_member_are_no_callouts_because_no_page_describes_them() {
    // `Aside.Kind` of swift-markdown ea1d88b contains `MutatingVariant` and `NonMutatingVariant`.
    // No page describes them, so the whole item is prose.
    assert_eq!(
        blocks_of(&["Summary.", "", "- MutatingVariant: A description.", "- nonmutatingvariant: Another."]),
        [
            shape(Paragraph, "Summary."),
            shape(ListItem, "MutatingVariant: A description."),
            shape(ListItem, "nonmutatingvariant: Another.")
        ]
    );
    assert_eq!(
        blocks_of(&["> NonMutatingVariant: A description.", "", "> Note: Kept."]),
        [shape(BlockQuote, "NonMutatingVariant: A description."), shape(BlockQuote, "Kept.")]
    );
}

#[test]
fn a_value_callout_produces_no_block_and_neither_do_its_continuations() {
    // These are the values of the legacy fields, which `docc/README.md` classifies as not prose.
    for kind in ["Author", "Authors", "Copyright", "Date", "SeeAlso", "Since", "Version", "sInCe"] {
        let line = format!("- {kind}: A value.");
        assert_eq!(blocks_of(&["Summary.", "", &line]), [shape(Paragraph, "Summary.")], "{kind}");
    }
    assert_eq!(
        blocks_of(&[
            "Summary.",
            "",
            "- Since: 2.4.",
            "  Continued value.",
            "",
            "  Another paragraph of the value.",
            "- Note: After values."
        ]),
        [shape(Paragraph, "Summary."), shape(BlockQuote, "After values.")]
    );
}

#[test]
fn the_description_of_returns_and_of_a_parameter_is_a_paragraph() {
    // The guide shows `Returns` and `Parameter` with one name after it.
    // The first word of a longer name produces a callout in swift-docc, and here its label is prose.
    let blocks = blocks_of(&[
        "Summary.",
        "",
        "- Returns: The sum.",
        "- Returns the page: The text.",
        "- Parameter x: The x.",
        "- Parameter x y: Two words.",
        "- Parameter : Empty name.",
        "- Parameter x without colon.",
        "- Parameter\ttab: Tab name.",
    ]);
    assert_eq!(
        blocks,
        [
            shape(Paragraph, "Summary."),
            shape(Paragraph, "The sum."),
            shape(ListItem, "Returns the page: The text."),
            shape(Paragraph, "The x."),
            shape(ListItem, "Parameter x y: Two words."),
            shape(ListItem, "Parameter : Empty name."),
            shape(ListItem, "Parameter x without colon."),
            shape(ListItem, "Parameter\ttab: Tab name."),
        ]
    );
}

#[test]
fn a_description_can_start_on_the_line_after_its_label_and_continue_in_blocks() {
    assert_eq!(
        blocks_of(&[
            "Summary.",
            "",
            "- Returns:",
            "  The return value on the next line.",
            "- Parameter x:",
            "  Next line description.",
            "",
            "  Second paragraph.",
            "- Note:",
            "  Note on the next line.",
        ]),
        [
            shape(Paragraph, "Summary."),
            shape(Paragraph, "The return value on the next line."),
            shape(Paragraph, "Next line description."),
            shape(Paragraph, "Second paragraph."),
            shape(BlockQuote, "Note on the next line."),
        ]
    );
}

#[test]
fn an_outline_of_parameters_has_a_label_that_is_markup_and_the_text_that_the_guide_leaves_out_is_prose() {
    // The guide describes nested `name: description` items.
    // `extractInnerTagOutline` drops the text of the item, each block that is not a bullet list, the ordered sublist
    // and the bullet that has no colon.
    // No page describes them, so they are prose.
    assert_eq!(
        blocks_of(&[
            "Summary.",
            "",
            "- Parameters: Outline text.",
            "  - x: Nested description.",
            "  - Missing colon.",
            "  1. y: Ordered description.",
            "  - z: Third.",
            "    More of z.",
            "",
            "    Second paragraph of z.",
        ]),
        [
            shape(Paragraph, "Summary."),
            shape(Paragraph, "Outline text."),
            shape(Paragraph, "Nested description."),
            shape(ListItem, "Missing colon."),
            shape(ListItem, "y: Ordered description."),
            shape(Paragraph, "Third.|More of z."),
            shape(Paragraph, "Second paragraph of z."),
        ]
    );
    assert_eq!(
        blocks_of(&[
            "- Parameters: the two args of the call",
            "  1. ordered one",
            "  - second arg without a label",
            "  - `code`: x",
            "  - a: described",
            "",
            "  Extra text on outline.",
        ]),
        [
            shape(Paragraph, "the two args of the call"),
            shape(ListItem, "ordered one"),
            shape(ListItem, "second arg without a label"),
            shape(ListItem, "`code`: x"),
            shape(Paragraph, "described"),
            shape(Paragraph, "Extra text on outline."),
        ]
    );
    assert_eq!(
        blocks_of(&[
            "Summary.",
            "",
            "- Parameters:",
            "  - x: One.",
            "  - y: Two.",
            "    - detail: A nested bullet.",
            "  Extra text.",
            "",
            "  Another paragraph.",
            "- Returns: Done.",
        ]),
        [
            shape(Paragraph, "Summary."),
            shape(Paragraph, "One."),
            shape(Paragraph, "Two."),
            shape(ListItem, "detail: A nested bullet.|Extra text."),
            shape(Paragraph, "Another paragraph."),
            shape(Paragraph, "Done."),
        ]
    );
    // The guide shows `Parameters` alone, so a name with more words is prose.
    assert_eq!(
        blocks_of(&["Summary.", "", "- Parameters foo: bar", "  - x: One."]),
        [shape(Paragraph, "Summary."), shape(ListItem, "Parameters foo: bar"), shape(ListItem, "x: One.")]
    );
}

#[test]
fn a_callout_has_to_be_a_bullet_item_directly_under_the_document() {
    assert_eq!(
        blocks_of(&[
            "Summary.",
            "",
            "1. Note: Ordered note.",
            "2. Returns: Ordered returns.",
            "",
            "- Items:",
            "  - Note: Nested note.",
            "  - Returns: Nested returns.",
            "",
            "> - Note: In quote.",
            "> - Returns: In quote.",
        ]),
        [
            shape(Paragraph, "Summary."),
            shape(ListItem, "Note: Ordered note."),
            shape(ListItem, "Returns: Ordered returns."),
            shape(ListItem, "Items:"),
            shape(ListItem, "Note: Nested note."),
            shape(ListItem, "Returns: Nested returns."),
            shape(BlockQuote, "Note: In quote."),
            shape(BlockQuote, "Returns: In quote."),
        ]
    );
}

#[test]
fn a_name_that_the_tables_of_docc_do_not_match_remains_an_ordinary_item() {
    // `Note :` contains a blank in its name.
    // The first text of `**Note:**` is empty.
    // DocC reads `Keyword` and `DictionaryKey` as tags, and no documentation describes them.
    // So the reader retains their text.
    assert_eq!(
        blocks_of(&[
            "Summary.",
            "",
            "- Note : Spaced tag.",
            "- Note that: Not a tag.",
            "- **Note:** Strong.",
            "- `Note`: Code.",
            "- Parameter `x`: Formatted name.",
            "- Parameter *x*: Emphasis name.",
            "- :No name.",
            "- Keyword: Dropped by DocC.",
            "- Remarks: Not an aside.",
            "- See Also: A reference.",
            "- Throws foo: Not an aside.",
            "- DictionaryKey x: Key.",
        ]),
        [
            shape(Paragraph, "Summary."),
            shape(ListItem, "Note : Spaced tag."),
            shape(ListItem, "Note that: Not a tag."),
            shape(ListItem, "Note: Strong."),
            shape(ListItem, "`Note`: Code."),
            shape(ListItem, "Parameter `x`: Formatted name."),
            shape(ListItem, "Parameter x: Emphasis name."),
            shape(ListItem, ":No name."),
            shape(ListItem, "Keyword: Dropped by DocC."),
            shape(ListItem, "Remarks: Not an aside."),
            shape(ListItem, "See Also: A reference."),
            shape(ListItem, "Throws foo: Not an aside."),
            shape(ListItem, "DictionaryKey x: Key."),
        ]
    );
}

#[test]
fn the_label_is_the_text_up_to_the_first_colon_of_the_first_text_with_its_marks_decoded() {
    // cmark joins the text nodes that an unmatched mark splits.
    // An escape or a character reference produces its character, so an escaped colon ends the label.
    assert_eq!(
        blocks_of(&[
            "- Parameter my_name: Underscore name.",
            "- Parameter my\\_name: Escaped underscore.",
            "- Parameter a*b: Star name.",
            "- Parameter [x]: Bracket name.",
            "- Parameter x&amp;y: Entity name.",
            "- Parameter x\\: y: Escaped colon.",
            "- Returns:   Many spaces.",
            "- Returns:\tTab after colon.",
        ]),
        [
            shape(Paragraph, "Underscore name."),
            shape(Paragraph, "Escaped underscore."),
            shape(Paragraph, "Star name."),
            shape(Paragraph, "Bracket name."),
            shape(Paragraph, "Entity name."),
            shape(Paragraph, "y: Escaped colon."),
            shape(Paragraph, "Many spaces."),
            shape(Paragraph, "Tab after colon."),
        ]
    );
}

#[test]
fn a_callout_with_a_task_mark_is_a_callout() {
    // The task marker is not text, so the first text is the label.
    assert_eq!(
        blocks_of(&["Summary.", "", "- [x] Note: Task item.", "- [ ] Returns: Open task.", "- [x] Plain done."]),
        [
            shape(Paragraph, "Summary."),
            shape(BlockQuote, "Task item."),
            shape(Paragraph, "Open task."),
            shape(ListItem, "Plain done."),
        ]
    );
}

#[test]
fn a_description_retains_its_blocks_and_a_nested_block_retains_its_own_scope() {
    // To the blocks inside it, the callout is neither a block quote nor a list item.
    let blocks = blocks_of(&[
        "Summary.",
        "",
        "- Note: Text with `code`, <doc:Guide>, and [link](doc:Link).",
        "  - Nested item.",
        "",
        "  ```swift",
        "  code()",
        "  ```",
        "",
        "  # Heading in note",
        "",
        "  > A quote in note.",
        "",
        "  ![alt](image.png) after.",
        "- Returns: Value.",
        "  - Item.",
        "  > Quote in returns.",
    ]);
    assert_eq!(
        blocks,
        [
            shape(Paragraph, "Summary."),
            shape(BlockQuote, "Text with `code`, `doc:Guide`, and link."),
            shape(ListItem, "Nested item."),
            shape(Heading(1), "Heading in note"),
            shape(BlockQuote, "A quote in note."),
            shape(BlockQuote, "after."),
            shape(AltText, "alt"),
            shape(Paragraph, "Value."),
            shape(ListItem, "Item."),
            shape(BlockQuote, "Quote in returns."),
        ]
    );
}

#[test]
fn the_text_before_the_first_colon_of_a_quote_is_a_label_only_when_a_page_names_it() {
    // The guide names five asides.
    // The Quick Help reference names the other kinds.
    // `parseAsideTag` of `Aside.swift` in swift-markdown accepts any text before the colon.
    // The reader follows the guide, so any other text is prose.
    let blocks = blocks_of(&[
        "> Tip: Quoted aside.",
        "> More.",
        "",
        "> A custom label: Quoted content.",
        "",
        "> No colon here.",
        "",
        "> **Note:** Strong label.",
        "",
        "> Note:",
        "> Continued on the next line.",
        "",
        "> See https://example.org: text.",
        "",
        "> > Nested: inner.",
        "",
        "> Warning: First.",
        ">",
        "> - Item in aside.",
        "",
        ">    Spaced: text.",
        "",
        "> Tab:\ttext.",
        "",
        "> : empty label.",
        "",
        "> Remember this rule: always be nice.",
        "",
        "> Earlier Versions: text.",
        "",
        "> Note : text.",
    ]);
    assert_eq!(
        blocks,
        [
            shape(BlockQuote, "Quoted aside.|More."),
            shape(BlockQuote, "A custom label: Quoted content."),
            shape(BlockQuote, "No colon here."),
            shape(BlockQuote, "Note: Strong label."),
            shape(BlockQuote, "Continued on the next line."),
            shape(BlockQuote, "See https://example.org: text."),
            shape(BlockQuote, "Nested: inner."),
            shape(BlockQuote, "First."),
            shape(BlockQuote, "Item in aside."),
            shape(BlockQuote, "Spaced: text."),
            shape(BlockQuote, "Tab:\ttext."),
            shape(BlockQuote, ": empty label."),
            shape(BlockQuote, "Remember this rule: always be nice."),
            shape(BlockQuote, "Earlier Versions: text."),
            shape(BlockQuote, "Note : text."),
        ]
    );
    // The five asides of the guide and the kinds of the Quick Help reference have a label that is markup.
    for kind in [
        "Note",
        "Important",
        "Warning",
        "Tip",
        "Experiment",
        "Attention",
        "Bug",
        "Complexity",
        "Invariant",
        "Postcondition",
        "Precondition",
        "Remark",
        "Requires",
        "ToDo",
        "Throws",
        "tIp",
    ] {
        let line = format!("> {kind}: A description.");
        assert_eq!(blocks_of(&[&line]), [shape(BlockQuote, "A description.")], "{kind}");
    }
}

#[test]
fn the_callouts_leave_the_other_items_as_a_list_and_the_paragraph_before_it_as_its_lead() {
    // DocC removes the callouts from the list.
    // A list that contains only callouts disappears.
    let source = doc(&[
        "Lead:",
        "",
        "- Note: A note.",
        "- Plain item.",
        "- Returns: A return.",
        "- Other item.",
        "",
        "Gone:",
        "",
        "- Note: Only a callout.",
    ]);
    let output = read_with(&source, &ProjectTags::default()).remove(0);
    assert_eq!(
        shapes_of(&output),
        [
            shape(Paragraph, "Lead:"),
            shape(BlockQuote, "A note."),
            shape(ListItem, "Plain item."),
            shape(Paragraph, "A return."),
            shape(ListItem, "Other item."),
            shape(Paragraph, "Gone:"),
            shape(BlockQuote, "Only a callout."),
        ]
    );
    assert_eq!(output.lists, [BlockList { lead_block_index: Some(0), item_block_indices: vec![2, 4] }]);
}

#[test]
fn a_doxygen_command_has_a_head_that_is_markup_and_a_description_that_continues_to_the_next_blank_line() {
    assert_eq!(
        blocks_of(&[
            "Summary.",
            "",
            "@param x The x value.",
            "  Continued description.",
            "",
            "\\param y The y value.",
            "@return The result.",
            "@returns Same result.",
            "@result Also result.",
            "@brief A brief.",
            "@abstract An abstract.",
            "@discussion A discussion.",
            "@note A note.",
            "  With continuation.",
        ]),
        [
            shape(Paragraph, "Summary."),
            shape(Paragraph, "The x value.|Continued description."),
            shape(Paragraph, "The y value."),
            shape(Paragraph, "The result."),
            shape(Paragraph, "Same result."),
            shape(Paragraph, "Also result."),
            shape(Paragraph, "A brief."),
            shape(Paragraph, "An abstract."),
            shape(Paragraph, "A discussion."),
            shape(Paragraph, "A note.|With continuation."),
        ]
    );
}

#[test]
fn a_doxygen_command_ignores_case_and_consumes_a_run_of_its_prefix_characters() {
    assert_eq!(
        blocks_of(&[
            "@PARAM X Upper case.",
            "@Note Mixed case.",
            "@@note Double at.",
            "\\\\note Double backslash.",
            "\\@note Mixed prefix.",
        ]),
        [
            shape(Paragraph, "Upper case."),
            shape(Paragraph, "Mixed case."),
            shape(Paragraph, "Double at."),
            shape(Paragraph, "Double backslash."),
            shape(Paragraph, "Mixed prefix."),
        ]
    );
}

#[test]
fn a_param_needs_a_name_and_an_unknown_command_is_no_command() {
    // `@param` alone opens a block directive of that name.
    // The rest of its line is prose.
    assert_eq!(
        blocks_of(&[
            "Summary.",
            "",
            "@param",
            "@param x",
            "@param x",
            "  Description on the next line.",
            "@foo bar",
            "\\unknown text",
            "@note:",
            "@return",
        ]),
        [
            shape(Paragraph, "Summary."),
            shape(Paragraph, "Description on the next line."),
            shape(Paragraph, "bar"),
            shape(Paragraph, "\\unknown text"),
            shape(Paragraph, ":"),
        ]
    );
}

#[test]
fn the_rest_of_a_line_that_opens_a_directive_with_no_parenthesis_and_no_brace_is_prose() {
    // `parseBlockDirectiveOpening` of swift-markdown ea1d88b calls the rest of such a line garbage.
    // No page describes such a directive.
    assert_eq!(
        blocks_of(&[
            "Summary.",
            "",
            "@see Other thing",
            "@c `code here` and \\p other",
            "@since 1.0",
            "@Comment {",
            "  @see Inside a directive.",
            "}",
            "@Small { Brace opens }",
            "@Image(source: \"a.png\", alt: \"Alt.\")",
        ]),
        [
            shape(Paragraph, "Summary."),
            shape(Paragraph, "Other thing"),
            shape(Paragraph, "`code here` and \\p other"),
            shape(Paragraph, "1.0"),
            shape(Paragraph, "Inside a directive."),
            shape(Paragraph, "Brace opens"),
            shape(AltText, "Alt."),
        ]
    );
    // The `@see` line ends the description above it, because the parser opens a directive there.
    assert_eq!(
        blocks_of(&["@return A value.", "@see Other thing"]),
        [shape(Paragraph, "A value."), shape(Paragraph, "Other thing")]
    );
}

#[test]
fn the_description_of_a_command_contains_markdown_but_no_callout() {
    // A list or a block quote that follows the command with no blank line belongs to it.
    // Its parent is not the document, so `- Returns:` is not a callout there.
    assert_eq!(
        blocks_of(&["Summary.", "", "@note A note", "- Item right after.", "@param x A param", "> Quote right after."]),
        [
            shape(Paragraph, "Summary."),
            shape(Paragraph, "A note"),
            shape(ListItem, "Item right after."),
            shape(Paragraph, "A param"),
            shape(BlockQuote, "Quote right after."),
        ]
    );
    assert_eq!(
        blocks_of(&[
            "Summary.",
            "",
            "- Note: Callout.",
            "@param x After a callout list.",
            "- Returns: A callout after a command.",
        ]),
        [
            shape(Paragraph, "Summary."),
            shape(BlockQuote, "Callout."),
            shape(Paragraph, "After a callout list."),
            shape(ListItem, "Returns: A callout after a command."),
        ]
    );
    assert_eq!(
        blocks_of(&[
            "@param x Text with `code` and [link](u).",
            "  - item in param",
            "  - another",
            "@return Result with **bold**."
        ]),
        [
            shape(Paragraph, "Text with `code` and link."),
            shape(ListItem, "item in param"),
            shape(ListItem, "another"),
            shape(Paragraph, "Result with bold."),
        ]
    );
}

#[test]
fn a_command_in_code_or_inside_a_line_is_no_command() {
    assert_eq!(
        blocks_of(&[
            "Summary.",
            "",
            "```",
            "@param x In a fence.",
            "```",
            "",
            "    @param y In indented code.",
            "",
            "Text @param z inline.",
        ]),
        [shape(Paragraph, "Summary."), shape(Paragraph, "Text @param z inline.")]
    );
}

#[test]
fn a_command_ends_at_a_blank_line_and_the_indent_of_its_first_later_line_is_removed() {
    assert_eq!(
        blocks_of(&[
            "Summary.",
            "",
            "@param x Para one.",
            "",
            "Paragraph after the blank line.",
            "@note Another",
            "    indented continuation",
            "",
            "    second paragraph of the note.",
        ]),
        [
            shape(Paragraph, "Summary."),
            shape(Paragraph, "Para one."),
            shape(Paragraph, "Paragraph after the blank line."),
            shape(Paragraph, "Another|indented continuation"),
        ]
    );
    assert_eq!(
        blocks_of(&[
            "Summary.",
            "",
            "  @param x Indented command.",
            "    Indented continuation.",
            "  Next line less indented.",
        ]),
        [
            shape(Paragraph, "Summary."),
            shape(Paragraph, "Indented command.|Indented continuation.|Next line less indented.")
        ]
    );
}

#[test]
fn a_directive_is_markup_and_its_markdown_content_is_prose() {
    assert_eq!(
        blocks_of(&[
            "Summary.",
            "",
            "@Comment {",
            "  Writer notes.",
            "",
            "  Second paragraph.",
            "}",
            "",
            "After.",
            "",
            "@Small { Small print. }",
            "",
            "@DeprecationSummary {",
            "  Use `other()` instead.",
            "}",
        ]),
        [
            shape(Paragraph, "Summary."),
            shape(Paragraph, "Writer notes."),
            shape(Paragraph, "Second paragraph."),
            shape(Paragraph, "After."),
            shape(Paragraph, "Small print."),
            shape(Paragraph, "Use `other()` instead."),
        ]
    );
}

#[test]
fn the_text_of_an_unclosed_or_broken_directive_follows_the_parser() {
    // swift-markdown loses the text after `{` on the line of a directive that never closes.
    // No document describes that place, so the reader classifies the text as prose.
    // A `}` that ends a line of content closes the directive and stays in the paragraph.
    // A `}` that closes a directive on its `{` line is syntax, so the reader removes that `}` and the blanks after it.
    assert_eq!(
        blocks_of(&["Summary.", "", "@Comment { unclosed text", "Next line."]),
        [shape(Paragraph, "Summary."), shape(Paragraph, "unclosed text|Next line.")]
    );
    assert_eq!(
        blocks_of(&["Summary.", "", "@Comment { first line text", "  second line", "}", "", "@C { x", "}"]),
        [shape(Paragraph, "Summary."), shape(Paragraph, "first line text|second line"), shape(Paragraph, "x")]
    );
    assert_eq!(
        blocks_of(&["Summary.", "", "@Foo {", "  Text line }", "After the broken close."]),
        [shape(Paragraph, "Summary."), shape(Paragraph, "Text line }|After the broken close.")]
    );
    assert_eq!(
        blocks_of(&["Summary.", "", "@Foo { one } ", "@Foo { two }  ", "@Foo {three}", "@Foo{four}"]),
        [
            shape(Paragraph, "Summary."),
            shape(Paragraph, "one"),
            shape(Paragraph, "two"),
            shape(Paragraph, "three"),
            shape(Paragraph, "four"),
        ]
    );
}

#[test]
fn directives_nest_and_their_arguments_span_lines() {
    assert_eq!(
        blocks_of(&[
            "@Row {",
            "  @Column {",
            "    Column text.",
            "  }",
            "  @Column {",
            "    - Item in column.",
            "  }",
            "}",
            "",
            "@Unknown(arg: \"value\") {",
            "  Unknown body text.",
            "}",
            "",
            "@Foo(a: 1,",
            "     b: \"two\") {",
            "  Multi-line arguments body.",
            "}",
            "",
            "@Comment {",
            "  Nested.",
            "  @Comment {",
            "    Inner.",
            "  }",
            "  After inner.",
            "}",
        ]),
        [
            shape(Paragraph, "Column text."),
            shape(ListItem, "Item in column."),
            shape(Paragraph, "Unknown body text."),
            shape(Paragraph, "Multi-line arguments body."),
            shape(Paragraph, "Nested."),
            shape(Paragraph, "Inner."),
            shape(Paragraph, "After inner."),
        ]
    );
    // A directive that has no braces contains no content.
    // The text after it is Markdown.
    assert_eq!(
        blocks_of(&["@Foo", "Text right after a directive without content.", "", "@Bar(x)", "Text after arguments."]),
        [shape(Paragraph, "Text right after a directive without content."), shape(Paragraph, "Text after arguments.")]
    );
}

#[test]
fn the_name_of_a_tab_the_description_of_a_medium_and_the_content_of_a_column_are_prose() {
    assert_eq!(
        blocks_of(&[
            "@TabNavigator {",
            "  @Tab(\"Swift\") {",
            "    Swift tab.",
            "  }",
            "  @Tab(Objective-C) {",
            "    Other tab.",
            "  }",
            "  @Tab(title: \"Named\") {",
            "    Named tab.",
            "  }",
            "}",
        ]),
        [
            shape(Paragraph, "Swift"),
            shape(Paragraph, "Swift tab."),
            shape(Paragraph, "Objective-C"),
            shape(Paragraph, "Other tab."),
            shape(Paragraph, "Named tab."),
        ]
    );
    assert_eq!(
        blocks_of(&[
            "@Image(source: \"a.png\", alt: \"Alt text here\") {",
            "  A caption.",
            "}",
            "",
            "@Video(source: \"v.mp4\", poster: \"p.png\", alt: \"Video alt\") {",
            "  Video caption.",
            "}",
            "",
            "@Image(source: \"b.png\", alt: \"Escaped \\\"quote\\\" alt\")",
        ]),
        [
            shape(AltText, "Alt text here"),
            shape(Paragraph, "A caption."),
            shape(AltText, "Video alt"),
            shape(Paragraph, "Video caption."),
            shape(AltText, "Escaped \\\"quote\\\" alt"),
        ]
    );
}

#[test]
fn the_values_of_metadata_are_no_blocks() {
    // The arguments of `@DisplayName`, `@TitleHeading` and `@CallToAction` are values.
    // The `alt` of `@PageImage` is the text that describes an image.
    assert_eq!(
        blocks_of(&[
            "Summary.",
            "",
            "@Metadata {",
            "  @DisplayName(\"Shown name\")",
            "  @TitleHeading(\"Release Notes\")",
            "  @PageImage(purpose: card, source: \"card.png\", alt: \"Card alt\")",
            "  @CallToAction(url: \"https://example.org\", label: \"Label\")",
            "}",
        ]),
        [shape(Paragraph, "Summary."), shape(AltText, "Card alt")]
    );
}

#[test]
fn a_directive_is_no_directive_in_code_and_a_callout_is_none_inside_one() {
    // The list of a directive has the directive as its parent, but an aside is an aside everywhere.
    assert_eq!(
        blocks_of(&[
            "Summary.",
            "",
            "```swift",
            "@Comment { in fence }",
            "```",
            "",
            "    @Comment { indented code }",
            "",
            "Text.",
        ]),
        [shape(Paragraph, "Summary."), shape(Paragraph, "Text.")]
    );
    assert_eq!(
        blocks_of(&[
            "Summary.",
            "",
            "@Comment {",
            "  - Note: Not a callout here.",
            "  > Warning: But an aside here.",
            "  @param x Not a command inside a directive.",
            "}",
        ]),
        [
            shape(Paragraph, "Summary."),
            shape(ListItem, "Note: Not a callout here."),
            shape(BlockQuote, "But an aside here."),
            shape(Paragraph, "x Not a command inside a directive."),
        ]
    );
}

#[test]
fn the_first_line_of_content_sets_the_indent_that_a_directive_removes() {
    // The lines in the braces lose two bytes.
    // The line that has two more is text of the paragraph, because no blank line precedes it.
    assert_eq!(
        blocks_of(&["@Comment {", "  First.", "    indented four more", "", "  Second.", "}"]),
        [shape(Paragraph, "First.|indented four more"), shape(Paragraph, "Second.")]
    );
}

#[test]
fn each_place_of_prose_has_its_scope() {
    assert_eq!(
        blocks_of(&[
            "# Heading one",
            "Setext heading",
            "---",
            "",
            "## Heading two ##",
            "",
            "- Item one.",
            "  Continued.",
            "- [x] Done task.",
            "- [ ] Open task.",
            "- Term Sloth: A slow mammal.",
            "",
            "1. First.",
            "2. Second.",
            "   - Nested.",
            "",
            "> Quote text.",
            ">",
            "> - Quoted item.",
        ]),
        [
            shape(Heading(1), "Heading one"),
            shape(Heading(2), "Setext heading"),
            shape(Heading(2), "Heading two"),
            shape(ListItem, "Item one.|Continued."),
            shape(ListItem, "Done task."),
            shape(ListItem, "Open task."),
            shape(ListItem, "Sloth A slow mammal."),
            shape(ListItem, "First."),
            shape(ListItem, "Second."),
            shape(ListItem, "Nested."),
            shape(BlockQuote, "Quote text."),
            shape(BlockQuote, "Quoted item."),
        ]
    );
}

#[test]
fn inline_marks_and_the_destinations_of_links_are_markup_and_code_and_addresses_are_code() {
    // A bare URL stays prose for the unit step to mask.
    assert_eq!(
        blocks_of(&[
            "Paragraph with *emphasis*, **strong**, ~~struck~~, `code`, ``entry()``, ```triple```.",
            "Second line of the paragraph.",
            "",
            "A link [text](https://example.org \"title\") and [ref][r] and [shortcut] and <https://example.org/auto>.",
            "A symbol <doc:Guide> and [labeled](doc:Guide) and bare https://example.org/bare, www.example.org.",
            "",
            "[r]: https://example.org/ref",
            "[shortcut]: https://example.org/shortcut \"Title\"",
        ]),
        [
            shape(
                Paragraph,
                "Paragraph with emphasis, strong, struck, `code`, `entry()`, `triple`.|Second line of the paragraph."
            ),
            shape(
                Paragraph,
                "A link text and ref and shortcut and `https://example.org/auto`.|A symbol `doc:Guide` and labeled and bare https://example.org/bare, www.example.org."
            ),
        ]
    );
}

#[test]
fn an_image_assigns_its_alt_text_a_scope_and_the_syntax_of_extensions_that_swift_markdown_lacks_stays_text() {
    // swift-markdown has tables, strikethrough and task lists.
    // It has no footnote, math, shortcode, highlight or definition list.
    // Smart punctuation changes the text that the page shows, and the reader omits it.
    assert_eq!(
        blocks_of(&["An image ![alt text](image.png \"Title\") and a footnote[^1] and [^unresolved]."]),
        [shape(Paragraph, "An image  and a footnote[^1] and [^unresolved]."), shape(AltText, "alt text")]
    );
    assert_eq!(
        blocks_of(&[
            "Smart \"quotes\" -- dashes... and 'apostrophes'.",
            "",
            "$x_1$ math and $$y$$ block math.",
            "",
            ":smile: shortcodes and ==highlight== and ^super^.",
            "",
            "Term",
            ": Definition",
        ]),
        [
            shape(Paragraph, "Smart \"quotes\" -- dashes... and 'apostrophes'."),
            shape(Paragraph, "$x_1$ math and $$y$$ block math."),
            shape(Paragraph, ":smile: shortcodes and ==highlight== and ^super^."),
            shape(Paragraph, "Term|: Definition"),
        ]
    );
}

#[test]
fn the_two_inputs_where_comrak_differs_from_swift_cmark_retain_their_marks_as_prose() {
    // swift-cmark (cmark-gfm 0.29.0.gfm.13) reads emphasis in `*£*bravo` and a node of attributes in `^[text](...)`.
    // `docc/README.md` lists both as the differences of `comrak` 1.4.0.
    assert_eq!(
        blocks_of(&["*£*bravo", "", "*€*foo", "", "foo*€*", "", "^[text](rainbow: 'extreme')"]),
        [
            shape(Paragraph, "*£*bravo"),
            shape(Paragraph, "*€*foo"),
            shape(Paragraph, "foo*€*"),
            shape(Paragraph, "^text")
        ]
    );
}

#[test]
fn a_character_reference_an_escape_and_a_hard_break_produce_their_characters_and_a_break() {
    assert_eq!(
        blocks_of(&[
            "Hard break with spaces  ",
            "and backslash\\",
            "end. Entities &amp; &copy; &#35; &#x41; escapes \\* \\_ \\\\ done.",
        ]),
        [shape(Paragraph, "Hard break with spaces|and backslash|end. Entities & \u{a9} # A escapes * _ \\ done.")]
    );
}

#[test]
fn an_inline_html_tag_is_markup_and_the_text_between_tags_is_prose() {
    assert_eq!(
        blocks_of(&["Inline <b>HTML</b> and <span class=\"x\">span</span> text."]),
        [shape(Paragraph, "Inline HTML and span text.")]
    );
}

#[test]
fn a_code_block_a_table_and_a_thematic_break_produce_no_block() {
    // As `doc_comments/README.md` specifies, the reader reads no table.
    // A code block passes its lines to the rules that read code.
    let source = doc(&[
        "Text.",
        "",
        "<!-- tersely-ignore: -->",
        "",
        "| A | B |",
        "| --- | --- |",
        "| C | D |",
        "",
        "```swift",
        "let x = 1",
        "```",
        "",
        "~~~",
        "tilde fence",
        "~~~",
        "",
        "    indented code",
        "",
        "---",
        "",
        "After.",
    ]);
    let output = read_with(&source, &ProjectTags::default()).remove(0);
    assert_eq!(shapes_of(&output), [shape(Paragraph, "Text."), shape(Paragraph, "After.")]);
    let skipped_lines: Vec<usize> = output.skips.keys().map(|line_number| line_number.get()).collect();
    assert_eq!(skipped_lines, [6, 7, 8, 10, 11, 12, 14, 15, 16, 18]);
    assert!(
        output
            .skips
            .iter()
            .all(|(line_number, skip)| *skip == if line_number.get() < 9 { Skip::Table } else { Skip::Code })
    );
    // The HTML comment is markup of its line, where a directive of Tersely can be.
    assert_eq!(output.markup.get(&LineNumber::new(4)), Some(&vec!["<!-- tersely-ignore: -->".to_string()]));
}

#[test]
fn the_text_of_an_html_block_is_prose_as_the_shared_html_grammar_reads_it() {
    // The guide describes no HTML.
    // swift-cmark decodes no character reference in raw HTML, so each stays as written.
    assert_eq!(
        blocks_of(&[
            "<div>Some prose in a div &amp; &copy; &#65;.</div>",
            "",
            "<details>",
            "<summary>Title</summary>",
            "Prose line inside.",
            "</details>",
            "",
            "<script>var hidden = 1;</script>",
            "",
            "<pre>preformatted</pre>",
            "",
            "<style>p { color: red }</style>",
            "",
            "<?php not html ?>",
        ]),
        [
            shape(Paragraph, "Some prose in a div &amp; &copy; &#65;."),
            shape(Paragraph, "Title"),
            shape(Paragraph, "Prose line inside.|"),
            shape(Paragraph, "preformatted"),
        ]
    );
    // The scope of the Markdown around the block, or of the callout that contains it, is the scope of the text.
    assert_eq!(
        blocks_of(&[
            "> <div>In a quote.</div>",
            "",
            "- <div>In an item.</div>",
            "",
            "- Note: A note.",
            "",
            "  <div>In a note.</div>"
        ]),
        [
            shape(BlockQuote, "In a quote."),
            shape(ListItem, "In an item."),
            shape(BlockQuote, "A note."),
            shape(BlockQuote, "In a note.")
        ]
    );
    let output = read_with(&doc(&["> <div>Placed.</div>"]), &ProjectTags::default()).remove(0);
    let run = &output.blocks[0].runs[0];
    assert_eq!(run.text, "Placed.");
    assert_eq!(run.places[0], Some(Place::on(2, 11)));
    assert_eq!(run.places[6], Some(Place::on(2, 17)));
}

#[test]
fn the_text_of_code_kbd_and_samp_is_code_in_an_html_block_and_between_inline_tags() {
    // The HTML standard defines these elements as code, keyboard input and sample output.
    assert_eq!(
        blocks_of(&[
            "<p>See <code>x</code> and <kbd>k</kbd>.</p>",
            "",
            "Use <code>foo</code> and <samp>out</samp> here.",
            "",
            "Open <code>never closed.",
            "",
            "Next paragraph.",
        ]),
        [
            shape(Paragraph, "See `x` and `k`."),
            shape(Paragraph, "Use `foo` and `out` here."),
            shape(Paragraph, "Open `never closed.`"),
            shape(Paragraph, "Next paragraph."),
        ]
    );
}

#[test]
fn a_swift_block_comment_of_four_bytes_is_a_doc_comment_with_no_text_that_splits_the_group_around_it() {
    // `getCommentKind` in `lib/AST/RawComment.cpp` of the compiler snapshot 2026-12-01-a reads `/**/` as a doc comment.
    // `toRawComment` skips a plain comment.
    // So a plain `/**/` joins `One.` and `Two.` over the blank line into one group.
    // A doc comment that starts after a blank line starts a group, so `One.` and `Two.` are two groups.
    let text = "/// One.\n\n/**/\n/// Two.\nfunc f() {}\n";
    let settings = crate::parse::Settings::defaults();
    assert_eq!(
        crate::parse::debug_blocks_named("a.swift", text, &settings),
        ["1: Paragraph: One.", "4: Paragraph: Two."]
    );
}

#[test]
fn the_text_of_an_html_block_in_a_callout_that_a_project_reads_as_code_is_code() {
    let tags = ProjectTags::new(Vec::new(), vec!["Example".to_string()], Vec::new());
    let output = read_with(&doc(&["- Example: <div>code text</div>"]), &tags).remove(0);
    assert!(output.blocks.iter().flat_map(|block| &block.runs).all(|run| run.kind == Kind::Masked));
}

#[test]
fn the_tags_of_a_project_name_callouts_whose_description_is_prose_code_or_no_prose() {
    // A callout that `[doc-comments.docc]` names has the same form as a built-in one: a bullet, a name and a colon.
    // The match ignores the case, and a built-in name retains its own reading.
    let tags = ProjectTags::new(
        vec!["Safety".to_string(), "Note".to_string()],
        vec!["Example".to_string()],
        vec!["Custom Tag".to_string(), "Safety".to_string()],
    );
    let source = doc(&[
        "Summary.",
        "",
        "- Safety: Prose text.",
        "- example: Code text.",
        "- Custom Tag: Ignored text.",
        "- Note: Still an aside.",
        "- Other: Still an item.",
        "- Safety x: Not named.",
    ]);
    let outputs = read_with(&source, &tags);
    assert_eq!(
        shapes_of(&outputs[0]),
        [
            shape(Paragraph, "Summary."),
            shape(Paragraph, "Prose text."),
            shape(Paragraph, "`Code text.`"),
            shape(BlockQuote, "Still an aside."),
            shape(ListItem, "Other: Still an item."),
            shape(ListItem, "Safety x: Not named."),
        ]
    );
}

#[test]
fn adjacent_doc_comments_are_read_alone_with_their_own_indent_and_margin() {
    // The compiler removes the comment markers of each comment.
    // The reader reads each comment as a block of its own.
    let source = "func z() {}\n///    a\n/**\n * b\n */\nfunc f() {}\n";
    let comments: Vec<_> = comments_of("a.swift", source).unwrap_or_default();
    let docs: Vec<&Comment> = comments.iter().filter(|comment| comment.kind == CommentKind::Doc).collect();
    assert_eq!(docs.len(), 2);
    let lines_of = |comment: &Comment| {
        let text = text::text_of(comment);
        text.lines.iter().map(|range| text.source.text[range.clone()].to_string()).collect::<Vec<_>>()
    };
    assert_eq!(lines_of(docs[0]), ["a"]);
    assert_eq!(lines_of(docs[1]), ["b", " "]);
    assert_eq!(shapes_of(&read(docs[0], &ProjectTags::default())), [shape(Paragraph, "a")]);
    assert_eq!(shapes_of(&read(docs[1], &ProjectTags::default())), [shape(Paragraph, "b")]);
}

#[test]
fn the_keyword_and_the_colon_of_a_term_list_item_are_markup() {
    // The sources of these rules are swift-docc eef84f8 `TermListItem.init?` (`Sources/DocCCommon/TermListItem.swift`)
    // and the row of `docc/README.md` for `Term` and its colon.
    // The match of the keyword ignores the case.
    // A space or a soft line break follows the keyword.
    // The colon and the keyword count only in text, so code before the colon stays in the term.
    assert_eq!(
        blocks_of(&[
            "- Term Sloth: A slow mammal.",
            "- term Moth: A night insect.",
            "- Term `Code` words: The definition.",
            "- Term",
            "  Split: After a soft break.",
        ]),
        [
            shape(ListItem, "Sloth A slow mammal."),
            shape(ListItem, "Moth A night insect."),
            shape(ListItem, "`Code` words The definition."),
            shape(ListItem, "Split After a soft break."),
        ]
    );
    // Without the keyword, its space, or a colon in text, the item is an ordinary item.
    assert_eq!(
        blocks_of(&["- Terms x: y.", "- Term: y.", "- Term x without colon.", "1. Term Ordered: y."]),
        [
            shape(ListItem, "Terms x: y."),
            shape(ListItem, "Term: y."),
            shape(ListItem, "Term x without colon."),
            shape(ListItem, "Term Ordered: y."),
        ]
    );
    assert_eq!(blocks_of(&["> - Term Quoted: Inside."]), [shape(BlockQuote, "Quoted Inside.")]);
}

#[test]
fn blanks_between_the_term_keyword_and_inline_markup_are_markup() {
    let outputs = read_with(
        &doc(&[
            "- Term   `Code`: The definition.",
            "- Term   *Emph*: The definition.",
            "- Term   Word: The definition.",
        ]),
        &ProjectTags::default(),
    );
    let runs: Vec<Vec<(Kind, &str)>> = outputs[0]
        .blocks
        .iter()
        .map(|block| block.runs.iter().map(|run| (run.kind, run.text.as_str())).collect())
        .collect();
    assert_eq!(
        runs,
        [
            vec![(Kind::Masked, "Code"), (Kind::Prose, " The definition.")],
            vec![(Kind::Prose, "Emph The definition.")],
            vec![(Kind::Prose, "  Word The definition.")],
        ]
    );
}

#[test]
fn a_value_callout_in_a_quote_produces_no_block_as_its_bullet_form_does() {
    // `Aside.init(BlockQuote)` of swift-markdown ea1d88b and `TaggedListItemExtractor.visitDocument` of swift-docc
    // eef84f8 produce the same `Aside.Kind` for both forms.
    // The row of `docc/README.md` for the value kinds names kinds, not a form.
    // The tree of the compiler snapshot 2026-12-01-a and swift-markdown shows one block quote for the first two lines.
    for kind in ["Author", "Authors", "Copyright", "Date", "SeeAlso", "Since", "Version"] {
        let first = format!("> {kind}: A value.");
        assert_eq!(
            blocks_of(&["Summary.", "", &first, "> More of it.", ">", "> A continuation paragraph."]),
            [shape(Paragraph, "Summary.")],
            "{kind}"
        );
    }
    assert_eq!(
        blocks_of(&[
            "> Author: John Doe.",
            "> Since: 1.0.",
            "",
            "> Version: 2.0.",
            ">",
            "> Continuation paragraph.",
            "",
            "> Note: Kept."
        ]),
        [shape(BlockQuote, "Kept.")]
    );
}

#[test]
fn a_quote_and_a_bullet_match_a_value_name_case_insensitively() {
    // The guide says that the type of an aside is case insensitive.
    // swift-docc eef84f8 `TaggedListItemExtractor.visitDocument` lowercases the name of a bullet item before it
    // compares.
    // swift-markdown ea1d88b `Aside.Kind` compares the raw value exactly, so a run of it produces `equals=[]` for
    // `> author:`, `> AUTHOR:` and `> seealso:`.
    // The reader follows the guide, so each of these block quotes is a value.
    assert_eq!(
        blocks_of(&["> author: Gone.", "", "> AUTHOR: Gone.", "", "> seealso: Gone.", "", "> Author: Gone."]),
        []
    );
    assert_eq!(blocks_of(&["- author: Gone.", "- sInCe: Gone.", "- seealso: Gone."]), []);
}

#[test]
fn a_tab_after_the_colon_of_a_bullet_aside_is_markup_and_that_of_a_parameter_is_text() {
    // swift-docc `visitDocument` converts a bullet aside into a block quote, and `Aside.parseAsideTag` removes blanks
    // after the colon.
    // `splitNameAndContent` of a parameter or a return removes only spaces.
    // DocC starts the text of `- Note:\ttext` at `t`.
    let note = read_all("func z() {}\n/// - Note:\ttext\nfunc f() {}\n");
    assert_eq!(note, [shape(BlockQuote, "text")]);
    let outputs =
        read_with("func z() {}\n/// - Note:\ttext\n/// - Returns:\ttext\nfunc f() {}\n", &ProjectTags::default());
    assert_eq!(outputs[0].blocks[0].runs[0].text, "text");
    assert_eq!(outputs[0].blocks[1].runs[0].text, "\ttext");
}

#[test]
fn a_callout_or_a_quote_with_no_text_on_its_first_paragraph_produces_no_empty_block() {
    // In swift-docc eef84f8 `extractTag`, the first paragraph contains only the label, and the next paragraph is the
    // description.
    let outputs = read_with(
        &doc(&["- Note:", "", "  Second para.", "", "> Tip:", ">", "> Third para.", "", "#", "", "![](x.png)"]),
        &ProjectTags::default(),
    );
    assert_eq!(shapes_of(&outputs[0]), [shape(BlockQuote, "Second para."), shape(BlockQuote, "Third para.")]);
    assert!(outputs[0].blocks.iter().all(|block| !block.runs.is_empty()));
}

#[test]
fn an_unnamed_argument_is_the_first_of_its_line_segment() {
    // swift-markdown ea1d88b `LineSegment.parseNameValueArguments` starts its own list of arguments for each segment.
    // So `"Swift"` on the second line is unnamed, and `@Tab` reads it as its name.
    // The tree of DocC shows the two segments `a: 1,` and `"Swift"`.
    assert_eq!(
        blocks_of(&["@TabNavigator {", "  @Tab(a: 1,", "       \"Swift\") {", "    Body.", "  }", "}"]),
        [shape(Paragraph, "Swift"), shape(Paragraph, "Body.")]
    );
}

#[test]
fn a_tab_directive_uses_only_its_first_unnamed_argument_as_its_name() {
    assert_eq!(
        blocks_of(&["@TabNavigator {", "  @Tab(\"First\",", "       \"Second\") {", "    Body.", "  }", "}"]),
        [shape(Paragraph, "First"), shape(Paragraph, "Body.")]
    );
}

const LIMIT: usize = 100;

/// Returns the findings of the first doc comment of `source`, as line, column and rule.
fn findings_of(source: &str) -> Vec<(usize, usize, &'static str)> {
    let outputs = read_with(source, &ProjectTags::default());
    outputs[0].findings.iter().map(|finding| (finding.line.get(), finding.column.get(), finding.rule_id)).collect()
}

#[test]
fn a_directive_nested_past_the_limit_produces_no_block_and_a_finding_at_its_opener() {
    // The reader nests at most 100 levels (`doc_comments/README.md`, "Nesting").
    let nested = |levels: usize| {
        let mut lines = vec!["@Comment {"; levels];
        lines.push("Text.");
        doc(&lines)
    };
    assert_eq!(read_all(&nested(LIMIT)), [shape(Paragraph, "Text.")]);
    let source = nested(LIMIT + 1);
    assert_eq!(read_all(&source), []);
    // The source starts with a declaration, so the comment starts on line 2.
    // Its 101st directive opener is on line 102.
    assert_eq!(findings_of(&source), [(LIMIT + 2, 5, "nesting-depth")]);
}

#[test]
fn a_quote_or_a_list_nested_past_the_limit_produces_no_block_and_a_finding_at_its_opener() {
    // Each opener below adds `levels` levels, and the 101st level starts at `offset` characters of the text.
    for (opener, levels, offset) in [("> ", 1, 200), ("- ", 1, 200), ("1. ", 1, 300), ("> - ", 2, 4 * 50)] {
        let line = |repeats: usize| doc(&[&format!("{}Text.", opener.repeat(repeats))]);
        assert!(!read_all(&line(LIMIT / levels)).is_empty(), "{opener}");
        let source = line(LIMIT / levels + 1);
        assert_eq!(read_all(&source), [], "{opener}");
        // The text starts at the fifth character of the line, after `/// `.
        assert_eq!(findings_of(&source), [(2, offset + 5, "nesting-depth")], "{opener}");
    }
}

#[test]
fn an_html_opener_past_the_limit_after_a_tab_of_a_list_item_has_its_own_place() {
    // comrak expands the tab, so the text of the HTML block differs from the line of the comment.
    let mut lines = vec!["- <ul>"];
    lines.extend(["\t<ul>"; LIMIT]);
    // The list and 99 `<ul>` are 100 levels, and the declaration is the first line of the file.
    assert_eq!(findings_of(&doc(&lines)), [(LIMIT + 1, 6, "nesting-depth")]);
}

#[test]
fn the_quotes_and_lists_of_an_html_block_count_as_levels() {
    let source = |levels: usize| doc(&[&format!("{}Text.", "<blockquote>".repeat(levels))]);
    assert_eq!(read_all(&source(LIMIT)).len(), 1);
    let overflow_source = source(LIMIT + 1);
    assert_eq!(read_all(&overflow_source), []);
    assert_eq!(findings_of(&overflow_source).len(), 1);
    // The levels of the Markdown around the block count with the levels of the HTML block.
    let inside = doc(&[&format!("> {}Text.", "<ul>".repeat(LIMIT))]);
    assert_eq!(read_all(&inside), []);
    assert_eq!(findings_of(&inside).len(), 1);
}

#[test]
fn the_levels_of_directives_and_of_markdown_in_them_count_together() {
    let source = |pairs: usize| {
        let mut lines = vec!["@Comment {"; 60];
        let text = format!("{}Text.", "> - ".repeat(pairs));
        lines.push(&text);
        doc(&lines)
    };
    // 60 directives and 20 pairs of a list and a block quote produce 100 levels.
    assert_eq!(read_all(&source(20)).len(), 1);
    // One more pair produces 102 levels, and the 101st level is the block quote of that pair.
    let overflow_source = source(21);
    assert_eq!(read_all(&overflow_source), []);
    assert_eq!(findings_of(&overflow_source), [(62, 4 + 4 * 20 + 1, "nesting-depth")]);
}

#[test]
fn an_html_element_that_contains_a_block_quote_counts_with_it() {
    let source = |tags: usize| doc(&[&"<ul>".repeat(tags), "", &format!("{}Text.", "> ".repeat(50))]);
    assert_eq!(read_all(&source(50)).len(), 1);
    let overflow_source = source(51);
    assert_eq!(read_all(&overflow_source), []);
    assert_eq!(findings_of(&overflow_source), [(4, 4 + 2 * 49 + 1, "nesting-depth")]);
}

#[test]
fn a_number_after_a_link_definition_opens_no_level_where_comrak_accepts_a_list() {
    // comrak removes the link definition, so the paragraph starts at `2.`, which cannot interrupt a paragraph.
    let quotes = "> ".repeat(40);
    let mut lines = vec!["@Comment {"; 60];
    let (definition, text) = (format!("{quotes}[a]: /u"), format!("{quotes}2. Text."));
    lines.extend([definition.as_str(), text.as_str()]);
    assert_eq!(findings_of(&doc(&lines)), []);
}

#[test]
fn a_comment_nested_ten_thousand_levels_returns() {
    // These sources contain each kind of nesting that the reader knows, 10,000 levels deep.
    let levels = 10_000;
    let directives = vec!["@Comment {"; levels];
    let sources = [
        doc(&directives),
        doc(&[&"> ".repeat(levels)]),
        doc(&[&format!("{}Text.", "> ".repeat(levels))]),
        doc(&[&format!("{}Text.", "- ".repeat(levels))]),
        doc(&[&format!("{}Text.", "1. ".repeat(levels))]),
        doc(&[&format!("{}Text.", "> - ".repeat(levels / 2))]),
        doc(&[&format!("{}Text.", "- > ".repeat(levels / 2))]),
        doc(&[&format!("{}Text.", "<blockquote>".repeat(levels))]),
        doc(&[&format!("{}Text.", "<ul><li>".repeat(levels))]),
    ];
    for source in sources {
        let outputs = read_with(&source, &ProjectTags::default());
        assert_eq!(outputs[0].blocks.len(), 0);
        assert_eq!(outputs[0].findings.len(), 1);
    }
    // The reader still returns for lists nested by their indent, which comrak truncates at its own limit.
    let lines: Vec<String> = (0..2_000).map(|level| format!("{}- Item.", "  ".repeat(level))).collect();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    assert_eq!(read_with(&doc(&refs), &ProjectTags::default()).len(), 1);
}

#[test]
fn inline_marks_nested_deeply_return() {
    // Emphasis, strikethrough and links have no limit of levels in the rules of `doc_comments/README.md`, so the reader
    // produces their text.
    let levels = 5_000;
    for text in [
        format!("{}x{}", "*a ".repeat(levels), " a*".repeat(levels)),
        format!("{}x{}", "~~a ".repeat(levels), " a~~".repeat(levels)),
        format!("{}x{}", "[a ".repeat(levels), "](u)".repeat(levels)),
    ] {
        let blocks = read_all(&doc(&[&text]));
        assert_eq!(blocks.len(), 1);
    }
}

#[test]
fn a_carriage_return_ends_a_line_and_the_code_after_it_retains_its_place() {
    // swift-markdown reads with cmark-gfm, which ends a line at a lone carriage return, as comrak does.
    assert_eq!(texts("/// 日\r,`x`\n/// ::{α`y`\nfunc f() {}\n"), ["日|,`x`|::{α`y`"]);
}

#[test]
fn a_br_between_words_produces_a_break_and_a_br_at_the_end_of_a_line_produces_one_break() {
    // A `<br>` breaks its line in HTML, as a hard line break does, and the words around it stay apart.
    assert_eq!(
        blocks_of(&["One<br>two<br/>three.", "Four<br>", "five.", "Six  ", "<br>seven."]),
        [shape(Paragraph, "One|two|three.|Four|five.|Six|seven.")]
    );
    assert_eq!(blocks_of(&["<br>Text."]), [shape(Paragraph, "Text.")]);
}

#[test]
fn the_alt_text_of_an_image_in_the_alt_text_of_an_image_is_part_of_the_outer_text() {
    // In CommonMark, the alt text of `![outer ![inner](b.png) tail](c.png)` is `outer inner tail`.
    assert_eq!(
        blocks_of(&["Text ![outer ![inner](b.png) tail](c.png) end."]),
        [shape(Paragraph, "Text  end."), shape(AltText, "outer inner tail")]
    );
}

#[test]
fn the_alt_text_of_an_img_in_a_paragraph_follows_its_block() {
    let blocks = read_all("/// Inline <img src=\"b.png\" alt=\"blue dot\"> here.\nstruct S {}\n");
    assert_eq!(blocks, [shape(Paragraph, "Inline  here."), shape(AltText, "blue dot")]);
    // The text of an image is plain text, so an `<img>` inside one produces no alt text of its own.
    let blocks = read_all("/// ![a <img alt=\"b\"> c](i.png)\nstruct S {}\n");
    assert_eq!(blocks.iter().filter(|(scope, _)| *scope == AltText).count(), 1);
}

#[test]
fn the_html_of_docc_reads_as_the_shared_rules_of_html_say() {
    // The text of `script` and `style` in a paragraph produces no prose, as in an HTML block.
    assert_eq!(
        blocks_of(&["Run <script>alert(1)</script> now and <code>x</code>."]),
        [shape(Paragraph, "Run  now and `x`.")]
    );
    // The text of a link can contain the end tag of a `script` or `style` element.
    // An address inside such an element is not prose.
    assert_eq!(blocks_of(&["Run <script>[x</script> now](u) here."]), [shape(Paragraph, "Run  now here.")]);
    assert_eq!(blocks_of(&["Run <script><https://a.b></script> now."]), [shape(Paragraph, "Run  now.")]);
    // The alt text of an image is a block of its own, so a tag in it changes no text after the image.
    assert_eq!(blocks_of(&["Run ![a <script> b](i) here."]), [shape(Paragraph, "Run  here."), shape(AltText, "a")]);
    assert_eq!(
        blocks_of(&["Run <code>![a</code> b](i)x</code> here."]),
        [shape(Paragraph, "Run `x` here."), shape(AltText, "`a b`")]
    );
    // A processing instruction ends at its own `?>` marker, and the text after it on its line is prose.
    assert_eq!(blocks_of(&["<?pi x?> Tail."]), [shape(Paragraph, "Tail.")]);
    // The limit of nesting applies to that text too, at the opener of level 101.
    let nested_html = format!("<?pi x?> {}Deep.{}", "<blockquote>".repeat(101), "</blockquote>".repeat(101));
    let output = read_with(&doc(&[&nested_html]), &ProjectTags::default()).remove(0);
    assert_eq!(shapes_of(&output), []);
    let location = output.findings.first().map(|finding| (finding.line.get(), finding.column.get()));
    assert_eq!(location, Some((2, 4 + 9 + 100 * 12 + 1)));
}

#[test]
fn the_text_of_an_html_block_retains_its_places_after_a_tab_and_before_a_carriage_return() {
    // comrak expands the tab, and a list item consumes a part of it.
    for source in ["/// - <div>\n/// \tText.\n/// \t</div>\nfunc f() {}\n", "/// <div>\r\n/// Text.\r\nfunc f() {}\r\n"]
    {
        let output = read_with(source, &ProjectTags::default()).remove(0);
        let run = &output.blocks[0].runs[0];
        let line = source.lines().nth(1).unwrap_or_default();
        let start = Place::on(2, line.find("Text.").unwrap_or_default());
        assert_eq!((run.text.as_str(), run.places[0]), ("Text.", Some(start)), "{source:?}");
    }
}

/// Returns the lines of the text that DocC reads from the doc comments of the Objective-C source `source`.
fn objc_lines_of(source: &str) -> Vec<Vec<String>> {
    comments_of("a.mm", source)
        .unwrap_or_default()
        .iter()
        .filter(|comment| comment.kind == CommentKind::Doc)
        .map(|comment| {
            let text = text::text_of(comment);
            text.lines.iter().map(|range| text.source.text[range.clone()].to_string()).collect()
        })
        .collect()
}

#[test]
fn objective_c_trims_lines_as_clang_does_while_swift_retains_its_rules() {
    let closing_star = "/**\n * First.\n **/\n";
    assert_eq!(objc_lines_of(closing_star), [strings(&["", "First.", ""])]);
    assert_eq!(lines_of(&format!("{closing_star}func f() {{}}\n")), [strings(&["First.", " *"])]);

    let inline_block = "/** Checks it.\n * More.\n */\n";
    assert_eq!(objc_lines_of(inline_block), [strings(&["Checks it.", "More.", ""])]);
    assert_eq!(lines_of(&format!("{inline_block}func f() {{}}\n")), [strings(&["Checks it.", "* More.", ""])]);
    assert_eq!(objc_lines_of("/*! Checks it.\n * More.\n */\n"), [strings(&["Checks it.", "More.", ""])]);

    let trailing = "int x; ///< Field.\n";
    assert_eq!(objc_lines_of(trailing), [strings(&["Field."])]);
    assert_eq!(lines_of("let x = 1 /// Field.\n"), [strings(&["Field."])]);
    assert_eq!(lines_of("let x = 1 ///< Field.\n"), [strings(&["< Field."])]);
    assert_eq!(objc_lines_of("int x; /**< Field. */\n"), [strings(&["Field. "])]);

    // The indent column of an opening line with text counts from column 0 in Objective-C, and from after `/**` in
    // Swift.
    let indented = "/**  First.\n   Second.\n */\n";
    assert_eq!(objc_lines_of(indented), [strings(&["First.", "Second.", ""])]);
    assert_eq!(lines_of(&format!("{indented}func f() {{}}\n")), [strings(&["First.", " Second.", ""])]);
}
