// SPDX-License-Identifier: MIT
//! The tests of `text.rs` and `xml.rs` name the tool that produces their expected values.

use super::*;
use crate::parse::comments_of;
use crate::parse::extract::CommentKind;
use crate::parse::extract::{DocValuePosition, comment_line_range};
use crate::parse::ir::blocks::{BlockList, Kind, Skip};
use crate::parse::ir::map::Scope;
use crate::parse::{Settings, parse_named};
use crate::text::position::CharCount;

/// Returns the blocks of the first doc comment of the C# source `source`, read with the tags `tags`.
fn read_with(source: &str, tags: &ProjectTags) -> ReaderOutput {
    let comments = comments_of("A.cs", source).unwrap_or_default();
    let comment = comments.iter().find(|comment| comment.kind == CommentKind::Doc);
    comment.map(|comment| read(comment, tags)).unwrap_or_default()
}

fn read_source(source: &str) -> ReaderOutput {
    read_with(source, &ProjectTags::default())
}

/// Returns the scope and the text of each block.
/// In the text, code is between `«` and `»`, and a break is `|`.
/// The text omits the markup.
fn block_summaries(output: &ReaderOutput) -> Vec<(Scope, String)> {
    output
        .blocks
        .iter()
        .map(|block| {
            let mut text = String::new();
            for run in &block.runs {
                match run.kind {
                    Kind::Prose => text.push_str(&run.text),
                    Kind::Masked => {
                        text.push('«');
                        text.push_str(&run.text);
                        text.push('»');
                    }
                    Kind::Dropped => {}
                    Kind::Break(_) => text.push('|'),
                }
            }
            (block.scope, text)
        })
        .collect()
}

/// Returns the text of each block of the comment whose lines are the lines of `body`.
fn block_texts(body: &str) -> Vec<String> {
    block_summaries(&read_source(&comment(body))).into_iter().map(|(_, text)| text).collect()
}

/// Returns the scope and the text of each block of the comment whose lines are the lines of `body`.
fn scoped_blocks(body: &str) -> Vec<(Scope, String)> {
    block_summaries(&read_source(&comment(body)))
}

/// Returns a doc comment with the lines of `body`, and a class below it.
fn comment(body: &str) -> String {
    let mut source = String::new();
    for line in body.lines() {
        source.push_str("/// ");
        source.push_str(line);
        source.push('\n');
    }
    source.push_str("class A {}\n");
    source
}

fn tags(prose: &[&str], code: &[&str], ignore: &[&str]) -> ProjectTags {
    let own = |names: &[&str]| names.iter().map(ToString::to_string).collect();
    ProjectTags::new(own(prose), own(code), own(ignore))
}

fn paragraph(text: &str) -> (Scope, String) {
    (Scope::Paragraph, text.to_string())
}

fn item(text: &str) -> (Scope, String) {
    (Scope::ListItem, text.to_string())
}

#[test]
fn the_two_openers_open_a_doc_comment_and_the_others_a_plain_one() {
    // `///` and `/** */` are doc comments, and consecutive `///` lines are one doc comment.
    assert_eq!(block_texts("<summary>A.</summary>"), ["A."]);
    assert_eq!(block_texts("<summary>A\nB.</summary>"), ["A|B."]);
    let output = read_source("/** <summary>A.</summary> */\nclass A {}\n");
    assert_eq!(block_summaries(&output), [paragraph("A.")]);
    // `////`, `/***`, `/**/` and `/*!` start plain comments, as in `Lexer.cs` of Roslyn.
    // `csc` 4.8 writes no documentation for a member with one of them.
    for (text, opener) in [
        ("//// <summary>A.</summary>\n", "////"),
        ("/*** <summary>A.</summary> */\n", "/***"),
        ("/**/\n", "/**/"),
        ("/*! <summary>A.</summary> */\n", "/*!"),
    ] {
        let comments = comments_of("A.cs", text).unwrap_or_default();
        assert_eq!(comments[0].kind, CommentKind::Plain, "{opener}");
    }
}

// The tests of the margin are in `text.rs`.

#[derive(Debug, PartialEq, Eq)]
struct FindingSummary {
    line_number: LineNumber,
    column: CharColumn,
    message: String,
}

impl FindingSummary {
    fn from_finding(finding: &Finding) -> Self {
        Self { line_number: finding.line, column: finding.column, message: finding.message.to_string() }
    }
}

/// Returns the line number, the column and the message of the finding of the first doc comment of `source`.
fn finding_of(source: &str) -> FindingSummary {
    let output = read_source(source);
    assert!(output.blocks.is_empty(), "{source:?}");
    assert_eq!(output.findings.len(), 1, "{source:?}");
    let finding = &output.findings[0];
    assert_eq!(finding.rule_id, "malformed-doc-comment");
    assert_eq!(finding.severity, Severity::Error);
    FindingSummary::from_finding(finding)
}

#[test]
fn a_comment_that_is_not_well_formed_produces_no_block_and_a_finding_at_its_first_error() {
    // `csc` 4.8 drops each of these comments with CS1570, and a run on the same input shows it.
    let cases = [
        (
            "/// <summary>Valid.</summary><remarks>Wrong.</summary>\nclass A {}\n",
            1,
            45,
            "does not match the start tag `<remarks>`",
        ),
        // This comment has no end tag, so the error is where the text ends.
        ("/// <summary>Missing end.\nclass A {}\n", 1, 26, "the element `summary` has no end tag"),
        ("/// </orphan><summary>Later.</summary>\nclass A {}\n", 1, 5, "the end tag `</orphan>` has no start tag"),
        ("/// <summary>Start <!-- unclosed\nclass A {}\n", 1, 33, "the XML comment is not closed"),
        ("/// <summary>Start <![CDATA[ unclosed\nclass A {}\n", 1, 38, "the CDATA section is not closed"),
        ("/// <summary>Start <!-- bad -- dash --> end.</summary>\nclass A {}\n", 1, 20, "comment of XML contains `--`"),
        (
            "/// <summary>Start <x:unknown>E.</x:unknown></summary>\nclass A {}\n",
            1,
            21,
            "the prefix `x` is not declared",
        ),
    ];
    for (source, line_number, column, message) in cases {
        let summary = finding_of(source);
        assert_eq!(
            (summary.line_number, summary.column),
            (LineNumber::new(line_number), CharColumn::new(column)),
            "{source:?}"
        );
        assert!(summary.message.contains(message) && summary.message.ends_with("fix the XML"), "{}", summary.message);
    }
}

#[test]
fn the_finding_is_at_the_first_error_of_a_later_line() {
    let summary = finding_of("/// <summary>\n///   A & B\n/// </summary>\nclass A {}\n");
    assert_eq!((summary.line_number, summary.column), (LineNumber::new(2), CharColumn::new(9)));
    assert!(summary.message.contains("`&` starts no reference"), "{}", summary.message);
}

#[test]
fn a_numeric_reference_to_a_character_that_xml_forbids_has_its_own_message() {
    for (source, reference) in [("&#1;", "&#1;"), ("&#0;", "&#0;"), ("&#x1F;", "&#x1F;"), ("&#x0b; x", "&#x0b;")] {
        let summary = finding_of(&format!("/// <summary>A {source} B.</summary>\nclass A {{}}\n"));
        assert_eq!(summary.column, CharColumn::new(16), "{source}");
        assert!(
            summary.message.contains(&format!("`{reference}` is a reference to a character that XML does not allow")),
            "{}",
            summary.message
        );
    }
    // A `&` that starts no numeric reference retains its own message.
    for source in ["&#;", "&#x;", "&#12", "& b"] {
        let summary = finding_of(&format!("/// <summary>A {source} B.</summary>\nclass A {{}}\n"));
        assert!(summary.message.contains("`&` starts no reference"), "{source}: {}", summary.message);
    }
}

#[test]
fn each_other_fault_of_the_syntax_is_an_error_too() {
    let cases = [
        ("/// <summary>&nosuch;</summary>\nclass A {}\n", "`&nosuch;` is not a reference"),
        ("/// <summary a=\"<\">x</summary>\nclass A {}\n", "expected `\"`, found `<`"),
        ("/// <summary a=\"1\" a=\"2\">x</summary>\nclass A {}\n", "the attribute `a` appears twice"),
        ("/// <summary>a < b</summary>\nclass A {}\n", "write `&lt;` for a `<` that starts no tag"),
        ("/// <summary>a ]]> b</summary>\nclass A {}\n", "`]]>` ends no CDATA section"),
        ("/// <!DOCTYPE a>\nclass A {}\n", "a `<` starts no tag"),
        ("/// <summary>\u{1}</summary>\nclass A {}\n", "U+0001 is not a character of XML"),
        ("/// <summary x=1>a</summary>\nclass A {}\n", "expected a quote"),
    ];
    for (source, message) in cases {
        let summary = finding_of(source);
        assert!(summary.message.contains(message), "{source:?}: {}", summary.message);
    }
}

#[test]
fn a_processing_instruction_that_xml_rejects_is_an_error() {
    // `roxmltree` accepts a reserved target in any letter case.
    // It also accepts data that no blank separates from its target.
    for (source, message) in [
        ("/// <summary>a<?xml?>b</summary>\nclass A {}\n", "`xml` is not a valid target"),
        ("/// <summary>a<?XML a?>b</summary>\nclass A {}\n", "`xml` is not a valid target"),
        ("/// <summary>a<?a\"x\"?>b</summary>\nclass A {}\n", "needs a blank after its target"),
    ] {
        let summary = finding_of(source);
        assert!(summary.message.contains(message), "{source:?}: {}", summary.message);
    }
    // A `<?` inside an XML comment or a CDATA section does not start a processing instruction.
    let texts = block_texts("<summary>a<?p?>b<?p x?>c<!-- <?xml?> -->d<![CDATA[<?xml?>]]>e</summary>");
    assert_eq!(texts, ["abcd<?xml?>e"]);
}

#[test]
fn the_first_of_two_faults_in_the_text_is_the_one_that_is_reported() {
    let summary = finding_of("/// <summary>a<?xml?> &nosuch;</summary>\nclass A {}\n");
    assert_eq!(summary.column, CharColumn::new(17));
    assert!(summary.message.contains("`xml` is not a valid target"), "{}", summary.message);
    let summary = finding_of("/// <summary>&nosuch; <?xml?></summary>\nclass A {}\n");
    assert_eq!(summary.column, CharColumn::new(14));
    assert!(summary.message.contains("`&nosuch;`"), "{}", summary.message);
}

#[test]
fn a_comment_does_not_hide_a_fault_of_another_comment() {
    let source = "/// <summary>Missing end.\nclass A {}\n/// <summary>Fine.</summary>\nclass B {}\n";
    let comments = comments_of("A.cs", source).unwrap_or_default();
    assert_eq!(read(&comments[0], &ProjectTags::default()).findings.len(), 1);
    let second_output = read(&comments[1], &ProjectTags::default());
    assert_eq!(block_summaries(&second_output), [paragraph("Fine.")]);
    assert_eq!(second_output.findings.len(), 0);
}

#[test]
fn a_name_of_html_is_an_error_in_text_and_in_an_attribute_value() {
    // The lexer of Roslyn recognizes only the five names of XML, and `csc` 4.8 drops each comment below with CS1570.
    for source in [
        "/// <summary>Before &nbsp; after.</summary>\nclass A {}\n",
        "/// <summary>&copy;</summary>\nclass A {}\n",
        "/// <summary>&AMP;</summary>\nclass A {}\n",
        "/// <summary>See <a href=\"&nbsp;\">t</a>.</summary>\nclass A {}\n",
    ] {
        let summary = finding_of(source);
        assert!(summary.message.contains("is not a reference of XML"), "{source:?}: {}", summary.message);
    }
    assert_eq!(block_texts("<summary>&lt;&gt;&amp;&apos;&quot;&#60;&#x3E;</summary>"), ["<>&'\"<>"]);
}

#[test]
fn a_cdata_section_and_an_xml_comment_contain_the_text_of_a_name_that_xml_lacks() {
    assert_eq!(block_texts("<summary>A <![CDATA[&nbsp;]]>B<!-- &nbsp; -->.</summary>"), ["A &nbsp;B."]);
}

#[test]
fn the_descriptions_of_the_member_tags_are_paragraph_prose() {
    for tag in ["summary", "remarks", "returns", "value", "safety", "example"] {
        assert_eq!(scoped_blocks(&format!("<{tag}>The text.</{tag}>")), [paragraph("The text.")], "{tag}");
    }
    for (open, close) in [
        ("<param name=\"x\">", "</param>"),
        ("<typeparam name=\"T\">", "</typeparam>"),
        ("<exception cref=\"System.Exception\">", "</exception>"),
        ("<permission cref=\"System.Security.PermissionSet\">", "</permission>"),
    ] {
        assert_eq!(scoped_blocks(&format!("{open}The text.{close}")), [paragraph("The text.")], "{open}");
    }
}

#[test]
fn an_area_ends_where_its_element_ends_and_a_line_end_is_a_break() {
    assert_eq!(
        scoped_blocks("<summary>\n  First line\n  second line.\n</summary>\n<remarks>Next.</remarks>"),
        [paragraph("First line|second line."), paragraph("Next.")]
    );
}

#[test]
fn a_para_is_a_block_of_its_own() {
    assert_eq!(block_texts("<summary>Before<para>Inside.</para>After.</summary>"), ["Before", "Inside.", "After."]);
    assert_eq!(block_texts("<summary><para>One.</para><para>Two.</para></summary>"), ["One.", "Two."]);
}

#[test]
fn a_lone_carriage_return_is_a_line_end() {
    // The standard and `FormatComment` of Roslyn end a line at it, and the break of the block has no source place.
    let line = |text: &str| crate::parse::extract::Line {
        number: LineNumber::FIRST,
        start: crate::text::position::ByteInLine::ZERO,
        chars_before: CharCount::default(),
        text_with_syntax: text.to_string(),
        unmasked_text: None,
        starts_with_ignored_block: false,
        uncommented: comment_line_range(3.min(text.len())..text.len()),
    };
    let comment = |text: &str| Comment {
        kind: CommentKind::Doc,
        form: crate::parse::extract::CommentForm::Line(crate::parse::language::LineCommentKind::SlashSlash),
        doc_marker: Some("///".to_string()),
        follows_code: false,
        split: None,
        doc_value_position: DocValuePosition::None,
        ends_switch_case: false,
        code_kind: crate::parse::FileKind::with_id("csharp"),
        lines: vec![line(text)],
    };
    let read_blocks = |text: &str| block_summaries(&read(&comment(text), &ProjectTags::default()));
    assert_eq!(read_blocks("/// <summary>One\rtwo.</summary>"), [paragraph("One|two.")]);
    assert_eq!(read_blocks("/// <summary>\r One.\r</summary>"), [paragraph("One.")]);
    // A pair of a carriage return and a line feed is one line end.
    assert_eq!(read_blocks("/// <summary>One\r\ntwo.</summary>"), [paragraph("One|two.")]);
    // The break has no source place, and the bytes around it retain their source places.
    let output = read(&comment("/// <summary>One\rtwo.</summary>"), &ProjectTags::default());
    let offsets: Vec<usize> = output.blocks[0]
        .runs
        .iter()
        .flat_map(|run| run.places.iter().flatten().map(|place| place.offset.get()))
        .collect();
    assert_eq!(offsets, [13, 14, 15, 17, 18, 19, 20]);
}

#[test]
fn a_br_is_a_break_inside_the_block() {
    assert_eq!(block_texts("<summary>One<br/>two.<br />three.</summary>"), ["One|two.|three."]);
}

#[test]
fn a_description_of_an_item_is_a_list_item_and_the_term_and_the_header_are_prose() {
    let body = "<summary>Items:\n<list type=\"bullet\">\n\
<listheader><term>Header</term><description>Meaning</description></listheader>\n\
<item><term>Name</term><description>First item.</description></item>\n\
<item><description>Second <b>item</b>.</description></item>\n\
</list></summary>";
    assert_eq!(
        scoped_blocks(body),
        [
            paragraph("Items:"),
            paragraph("Header"),
            paragraph("Meaning"),
            item("Name"),
            item("First item."),
            item("Second item.")
        ]
    );
    // If an item has a term, the first block of the item is that term.
    let output = read_source(&comment(body));
    assert_eq!(output.lists, [BlockList { lead_block_index: Some(0), item_block_indices: vec![3, 5] }]);
    // A list without a type is a list too, and a `para` in an item is a list item.
    assert_eq!(
        scoped_blocks("<list><item><description><para>One.</para><para>Two.</para></description></item></list>"),
        [item("One."), item("Two.")]
    );
}

#[test]
fn the_text_of_an_item_without_a_description_is_one_list_item_with_its_inline_elements() {
    // `SingleInitNullable.cs` of Roslyn writes its items in this form.
    assert_eq!(
        scoped_blocks(
            "<list type=\"bullet\"><item>0. <see cref=\"_value\"/> is not initialized.</item><item>1. Done.</item></list>"
        ),
        [item("0. «_value» is not initialized."), item("1. Done.")]
    );
}

#[test]
fn a_term_without_a_description_and_a_header_of_text_are_prose() {
    // D.3.7 assigns to the term and the heading row no meaning that excludes prose, so each is a place of prose.
    assert_eq!(
        scoped_blocks("<list type=\"number\"><listheader>Steps</listheader><item><term>One</term></item></list>"),
        [paragraph("Steps"), item("One")]
    );
}

#[test]
fn a_table_and_all_its_cells_produce_no_block() {
    let body = "<summary>Before.<list type=\"table\">\n\
<listheader><term>A</term><description>B</description></listheader>\n\
<item><term>Cell one</term><description>Cell two.</description></item>\n\
</list>After.</summary>";
    assert_eq!(block_texts(body), ["Before.", "After."]);
}

#[test]
fn the_lead_and_the_items_of_a_list_are_the_blocks_before_it_and_the_first_of_each_item() {
    let output = read_source(&comment(
        "<summary>Items:\n<list><item><description>One.</description></item>\n<item><description>Two.</description></item></list></summary>",
    ));
    assert_eq!(output.lists, [BlockList { lead_block_index: Some(0), item_block_indices: vec![1, 2] }]);
    // The paragraph right before the list is the lead, also when a `para` contains the paragraph.
    // A code block breaks the lead.
    let output = read_source(&comment(
        "<remarks><para>Intro:</para><list><item><description>One.</description></item></list>\n<code>x</code><list><item><description>Two.</description></item></list></remarks>",
    ));
    assert_eq!(
        output.lists,
        [
            BlockList { lead_block_index: Some(0), item_block_indices: vec![1] },
            BlockList { lead_block_index: None, item_block_indices: vec![2] }
        ]
    );
}

#[test]
fn b_i_and_u_retain_the_scope_of_their_place() {
    assert_eq!(
        block_texts("<summary>A <b>bold</b>, <i>italic</i> and <u>under</u>line.</summary>"),
        ["A bold, italic and underline."]
    );
    assert_eq!(
        scoped_blocks("<list><item><description>An <b>item</b>.</description></item></list>"),
        [item("An item.")]
    );
}

#[test]
fn c_and_tt_are_code_and_backticks_are_text() {
    // The C# documentation marks code with elements, and a backtick is a character of the text.
    assert_eq!(
        block_texts("<summary>Use <c>x.Run()</c> or <tt>y</tt> or `z` now.</summary>"),
        ["Use «x.Run()» or «y» or `z` now."]
    );
    // The code of a `c` contains a decoded reference and a break, and it loses the blanks after the break.
    assert_eq!(block_texts("<summary>X <c>a &lt; b\n   c</c> Y</summary>"), ["X «a < b»|«c» Y"]);
}

#[test]
fn a_code_block_produces_no_block_and_ends_the_blocks_around_it() {
    assert_eq!(
        block_texts("<example>See this.\n<code>\nint x = 1;\n</code>\nThat is all.</example>"),
        ["See this.", "That is all."]
    );
    assert_eq!(block_texts("<summary>Call <code>f()</code> now.</summary>"), ["Call", "now."]);
}

#[test]
fn each_line_of_a_code_block_is_marked_as_code() {
    let output =
        read_source(&comment("<example>Text.\n<code>\nint x = 1;\n</code>\nNext <code>y</code> end.</example>"));
    assert_eq!(output.skips.keys().map(|line_number| line_number.get()).collect::<Vec<_>>(), [2, 3, 4, 5]);
    assert!(output.skips.values().all(|skip| *skip == Skip::Code));
}

#[test]
fn the_label_of_a_see_and_an_a_is_prose_and_an_unlabeled_one_produces_its_target_as_code() {
    assert_eq!(
        block_texts("<summary>Use <see cref=\"Run\">the method</see> or <a href=\"http://x.y\">a page</a>.</summary>"),
        ["Use the method or a page."]
    );
    assert_eq!(
        block_texts(
            "<summary>Use <see cref=\"List{T}\"/>, <see cref=\"A.B&lt;C&gt;\"/>, <see href=\"http://x.y\"/>, <see langword=\"null\"/> and <a href=\"u\"/>.</summary>"
        ),
        ["Use «List{T}», «A.B<C>», «http://x.y», «null» and «u»."]
    );
    // If no attribute names the target of a link, the link produces nothing.
    // The rank of the attributes is `cref`, `href`, `langword`.
    assert_eq!(
        block_texts("<summary>A <see/> B <see href=\"h\" cref=\"c\"/> C <see other=\"o\"/>.</summary>"),
        ["A  B «c» C ."]
    );
    // A label of blanks is not a label.
    assert_eq!(block_texts("<summary>A <see cref=\"X\"> </see>.</summary>"), ["A «X»."]);
}

#[test]
fn paramref_and_typeparamref_produce_their_name_as_code() {
    assert_eq!(
        block_texts("<summary>The <paramref name=\"count\"/> and <typeparamref name=\"T\"/> values.</summary>"),
        ["The «count» and «T» values."]
    );
}

#[test]
fn the_names_and_the_attributes_are_markup() {
    let output = read_source(&comment("<summary>A <see cref=\"X\">label</see>.</summary>"));
    let markup: String =
        output.blocks[0].runs.iter().filter(|run| run.kind == Kind::Dropped).map(|run| run.text.as_str()).collect();
    assert_eq!(markup, "<see cref=\"X\"></see>");
}

#[test]
fn inheritdoc_and_include_produce_no_block() {
    let body = "<inheritdoc/>\n<inheritdoc cref=\"X\">Text.</inheritdoc>\n\
<include file=\"a.xml\" path=\"p\">Text.</include>\n<summary>Keep.</summary>";
    assert_eq!(block_texts(body), ["Keep."]);
}

#[test]
fn the_label_of_a_seealso_is_prose_as_that_of_a_see_and_one_without_a_label_produces_no_block() {
    // Learn uses the term "link text" for the label of a `seealso`, as it does for the label of a `see`.
    let body = "<seealso href=\"https://example.com\">See also label.</seealso>\n\
<seealso cref=\"X\"/>\n<seealso cref=\"Y\">The type Y.</seealso>\n<summary>Keep.</summary>";
    assert_eq!(block_texts(body), ["See also label.", "The type Y.", "Keep."]);
    // Inside a sentence the label is part of the sentence, and an element without a label does not split the sentence.
    assert_eq!(
        block_texts("<summary>A <seealso href=\"u\">label</seealso> B <seealso cref=\"X\"/>C.</summary>"),
        ["A label B C."]
    );
    let output = read_source(&comment("<seealso href=\"u\">Label.</seealso>"));
    let markup: String =
        output.blocks[0].runs.iter().filter(|run| run.kind == Kind::Dropped).map(|run| run.text.as_str()).collect();
    assert_eq!(markup, "<seealso href=\"u\"></seealso>");
}

#[test]
fn a_cdata_section_retains_its_text_literal_and_its_delimiters_are_markup() {
    assert_eq!(block_texts("<summary>A <![CDATA[<b> &amp; ]]>Z.</summary>"), ["A <b> &amp; Z."]);
    // Text and CDATA join into one text node of `roxmltree`, and each retains its own bytes.
    let output = read_source(&comment("<summary>a&amp;<![CDATA[b&amp;]]>c&lt;</summary>"));
    let text: String =
        output.blocks[0].runs.iter().filter(|run| run.kind == Kind::Prose).map(|run| run.text.as_str()).collect();
    assert_eq!(text, "a&b&amp;c<");
    let markup: String =
        output.blocks[0].runs.iter().filter(|run| run.kind == Kind::Dropped).map(|run| run.text.as_str()).collect();
    assert_eq!(markup, "<![CDATA[]]>");
}

#[test]
fn the_marker_of_an_alert_in_a_cdata_section_is_not_prose() {
    let output = read_source(&comment("<remarks><![CDATA[\n> [!IMPORTANT]\n> Call the base.\n]]></remarks>"));
    assert_eq!(block_summaries(&output), [(Scope::BlockQuote, "Call the base.".to_string())]);
}

#[test]
fn a_cdata_section_in_remarks_is_markdown() {
    // Learn says that tools such as docfx process the Markdown in a CDATA section of `remarks`.
    let body =
        "<remarks>Before.<![CDATA[Use `x` and [l](http://y.z). &amp; <b>raw</b>\n\n## Head\n\nBody.]]>After.</remarks>";
    assert_eq!(
        scoped_blocks(body),
        [
            paragraph("Before."),
            paragraph("Use «x» and l. & raw"),
            (Scope::Heading(2), "Head".to_string()),
            paragraph("Body."),
            paragraph("After.")
        ]
    );
    let output = read_source(&comment("<remarks><![CDATA[\nText.\n\n```\ncode\n```\n]]></remarks>"));
    assert_eq!(block_summaries(&output), [paragraph("Text.")]);
    assert_eq!(output.skips.keys().map(|line_number| line_number.get()).collect::<Vec<_>>(), [4, 5, 6]);
    // A list of the Markdown has its lead and its items, and they follow the blocks before the Markdown.
    let output = read_source(&comment("<remarks>Intro.<![CDATA[\nItems:\n\n- One.\n- Two.\n]]></remarks>"));
    assert_eq!(block_summaries(&output), [paragraph("Intro."), paragraph("Items:"), item("One."), item("Two.")]);
    assert_eq!(output.lists, [BlockList { lead_block_index: Some(1), item_block_indices: vec![2, 3] }]);
}

#[test]
fn a_bare_url_in_a_markdown_section_stays_prose_in_the_reader_and_the_unit_step_masks_it() {
    let project = ProjectTags::default();
    // By the grammar of Markdig, the reader produces no URL as code, so the shared unit step masks the URL as GFM does.
    assert_eq!(
        debug_lines("/// <remarks><![CDATA[See http://test, a@b.c and https://a.b/c.]]></remarks>\nint x;\n", &project),
        ["1: Paragraph: See http://test, a@b.c and https://a.b/c."]
    );
    let output = read_source(&comment("<summary>See http://test.</summary><remarks><![CDATA[See.]]></remarks>"));
    assert!(!output.links_bare_urls);
}

#[test]
fn a_cdata_section_elsewhere_is_no_markdown() {
    assert_eq!(block_texts("<summary><![CDATA[Use `x` and *y*.]]></summary>"), ["Use `x` and *y*."]);
    // The code of a `c` stays as written, and so does a CDATA section that is inside the `c` in a `remarks`.
    assert_eq!(block_texts("<remarks>A <c><![CDATA[`x`]]></c> B.</remarks>"), ["A «`x`» B."]);
    // The places of the Markdown are those of the comment.
    let output = read_source(&comment("<remarks><![CDATA[ab *c*]]></remarks>"));
    let places: Vec<usize> = output.blocks[0]
        .runs
        .iter()
        .flat_map(|run| run.places.iter().flatten().map(|place| place.offset.get()))
        .collect();
    assert_eq!(places.first(), Some(&22));
}

#[test]
fn a_processing_instruction_is_markup_and_an_xml_comment_is_no_block() {
    assert_eq!(block_texts("<summary>A<?probe hidden?> B<!-- hidden --> C.</summary>"), ["A B C."]);
    let output = read_source(&comment(
        "<summary>A.</summary>\n<!-- tersely-off: -->\n<summary>\nB<!-- one\ntwo -->\n</summary>",
    ));
    assert_eq!(
        output.markup,
        [
            (LineNumber::new(2), vec!["<!-- tersely-off: -->".to_string()]),
            (LineNumber::new(4), vec!["<!-- one\ntwo -->".to_string()])
        ]
        .into()
    );
    let markup: String =
        output.blocks[0].runs.iter().filter(|run| run.kind == Kind::Dropped).map(|run| run.text.as_str()).collect();
    assert_eq!(markup, "");
}

#[test]
fn a_reference_in_prose_decodes_and_retains_the_place_of_its_ampersand() {
    let output = read_source(&comment("<summary>A &amp; &#x41;&#66; &#xA0; &#x1F600;.</summary>"));
    assert_eq!(block_summaries(&output), [paragraph("A & AB \u{a0} \u{1f600}.")]);
    let places: Vec<usize> = output.blocks[0]
        .runs
        .iter()
        .flat_map(|run| run.places.iter().flatten().map(|place| place.offset.get()))
        .collect();
    // `/// <summary>` occupies 13 bytes.
    // The bytes of a decoded character share the place of the `&` of its reference.
    assert_eq!(places[2], 15);
    assert_eq!(places[4], 21);
    assert_eq!(places[5], 27);
    assert_eq!(places[7..9], [33, 33]);
    assert_eq!(places[10..14], [40; 4]);
}

#[test]
fn the_places_of_the_bytes_of_a_block_follow_the_lines_of_the_comment() {
    let output = read_source(
        "    /// <summary>\n    ///   First \u{e9}.\n    ///   Second.\n    /// </summary>\n    class A {}\n",
    );
    let places: Vec<(usize, usize)> = output.blocks[0]
        .runs
        .iter()
        .filter(|run| !run.kind.is_break())
        .flat_map(|run| run.places.iter().flatten().map(|place| (place.line.get(), place.offset.get())))
        .collect();
    assert_eq!(places.first(), Some(&(2, 10)));
    assert_eq!(places.last(), Some(&(3, 16)));
    let accent_offset = output.blocks[0].runs[0].text.find('\u{e9}').unwrap_or(0);
    assert_eq!(output.blocks[0].runs[0].places[accent_offset], output.blocks[0].runs[0].places[accent_offset + 1]);
}

#[test]
fn an_element_that_no_documentation_defines_produces_prose_and_markup() {
    // `csc` 4.8 copies an unknown element to its documentation file.
    // The text of the element is prose at its position.
    assert_eq!(block_texts("<summary>Start <unknown>Extension.</unknown> end.</summary>"), ["Start Extension. end."]);
    assert_eq!(
        block_texts("<summary>A <pre>pre</pre> <span class=\"x\">span</span> <ul><li>li</li></ul>.</summary>"),
        ["A pre span li."]
    );
    // If a tag of the list is outside its list, the name of the tag is not a name of the documentation.
    assert_eq!(block_texts("<summary><item><term>T</term><description>D</description></item></summary>"), ["TD"]);
    // A name with a prefix, or in a namespace, is another name than the unqualified one.
    assert_eq!(block_texts("<summary xmlns:x=\"u\">A<x:b>B</x:b><x:code>C</x:code>.</summary>"), ["ABC."]);
    // The elements of the documentation inside an unknown element retain their reading.
    assert_eq!(block_texts("<summary><unknown>A<para>B</para><c>c</c> d</unknown></summary>"), ["A", "B", "«c» d"]);
}

#[test]
fn text_outside_any_element_is_a_paragraph() {
    assert_eq!(
        scoped_blocks("Top text here.\n<summary>Inside.</summary>\nMore top text."),
        [paragraph("Top text here."), paragraph("Inside."), paragraph("More top text.")]
    );
    assert_eq!(scoped_blocks("<custom>Text <c>x</c> and <b>bold</b>.</custom>"), [paragraph("Text «x» and bold.")]);
    assert_eq!(
        scoped_blocks("<list>Outside.<item><description>In.</description></item><other>Also.</other></list>"),
        [paragraph("Outside."), item("In."), paragraph("Also.")]
    );
}

#[test]
fn the_elements_of_the_project_read_as_the_settings_name_them() {
    let project = tags(&["note"], &["jls"], &["audit"]);
    let source = comment(
        "<summary>A <jls>3.7</jls> B <audit>hidden</audit> C.</summary>\n<note>Noted.</note>\n<audit>Gone.</audit>\n<jls>top</jls>",
    );
    assert_eq!(block_summaries(&read_with(&source, &project)), [paragraph("A «3.7» B  C."), paragraph("Noted.")]);
    // A name in two lists receives the first of the readings prose, code and ignore.
    // An element of the documentation retains its reading.
    let both = tags(&["x", "summary"], &["x", "y", "c"], &["x", "y", "b", "see"]);
    let source = comment("<summary>A <x>px</x> <y>cy</y> <b>b</b> <see cref=\"S\"/>.</summary>");
    assert_eq!(block_summaries(&read_with(&source, &both)), [paragraph("A px «cy» b «S».")]);
}

fn debug_lines(source: &str, project: &ProjectTags) -> Vec<String> {
    let mut doc_tags = crate::parse::DocTags::default();
    doc_tags.insert("xmldoc", project.clone());
    let settings = Settings { doc_tags: &doc_tags, ..Settings::defaults() };
    crate::parse::debug_blocks_named("A.cs", source, &settings)
}

#[test]
fn a_doc_comment_after_code_is_read_as_a_doc_comment() {
    // A doc comment marker after code starts a doc comment, as in `Lexer.cs` of Roslyn.
    assert_eq!(
        debug_lines("int x; /// <summary>Does a thing.</summary>\n", &ProjectTags::default()),
        ["1: Paragraph: Does a thing."]
    );
    assert_eq!(
        debug_lines("/// <summary>Does a <c>thing</c>.</summary>\nint x;\n", &ProjectTags::default()),
        ["1: Paragraph: Does a `thing`."]
    );
}

#[test]
fn a_finding_follows_the_blocks_of_its_comment() {
    let source = "/// <summary>One.</summary>\n/// <b>Two.</summary>\nint x;\n/// <summary>Three.</summary>\nint y;\n";
    let lines = debug_lines(source, &ProjectTags::default());
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(
        lines[0].starts_with("2:12: malformed-doc-comment: the end tag `</summary>` does not match"),
        "{}",
        lines[0]
    );
    assert_eq!(lines[1], "4: Paragraph: Three.");
}

#[test]
fn the_settings_of_the_project_reach_the_reader() {
    let project = tags(&[], &["jls"], &["audit"]);
    assert_eq!(
        debug_lines("/// <summary>See <jls>3.7</jls>.<audit>x</audit></summary>\nint x;\n", &project),
        ["1: Paragraph: See `3.7`."]
    );
}

#[test]
fn an_xml_comment_in_an_unlabeled_link_is_markup_of_its_line_and_no_run() {
    for link in ["<see cref=\"X\">", "<a href=\"X\">", "<paramref name=\"X\">", "<typeparamref name=\"X\">"] {
        let end_tag = link.split_whitespace().next().unwrap_or("").replace('<', "</") + ">";
        let output = read_source(&comment(&format!("<summary>A {link}<!-- tersely-off: -->{end_tag} B.</summary>")));
        assert_eq!(output.markup, [(LineNumber::FIRST, vec!["<!-- tersely-off: -->".to_string()])].into(), "{link}");
        let markup: String =
            output.blocks[0].runs.iter().filter(|run| run.kind == Kind::Dropped).map(|run| run.text.as_str()).collect();
        assert!(!markup.contains("tersely"), "{link}: {markup}");
    }
}

#[test]
fn a_comment_that_opens_with_dashes_and_a_slash_is_not_closed_by_its_own_opener() {
    // The text `<!-->` opens a comment of XML, and the closer `-->` needs three more characters.
    // So `roxmltree` finds the comment that never ends, before the instruction inside that comment.
    for opener in ["<!-->", "<!--->"] {
        let summary = finding_of(&format!("/// {opener}<?xml?>\nclass A {{}}\n"));
        assert!(summary.message.contains("the XML comment is not closed"), "{opener}: {}", summary.message);
    }
}

#[test]
fn an_instruction_that_ends_after_its_target_at_the_end_of_the_comment_is_not_closed() {
    for source in ["/// <?p\nclass A {}\n", "/// <summary>a<?p\nclass A {}\n"] {
        let summary = finding_of(source);
        assert!(
            summary.message.contains("the processing instruction is not closed"),
            "{source:?}: {}",
            summary.message
        );
    }
}

#[test]
fn the_column_of_a_finding_counts_the_characters_before_the_comment_and_in_it() {
    let summary = finding_of("\u{a0}/// <summary><b>bad</summary>\nclass A {}\n");
    assert_eq!((summary.line_number, summary.column), (LineNumber::new(1), CharColumn::new(21)));
    let summary = finding_of("/* caf\u{e9} */ /// <summary><b>bad</summary>\nclass A {}\n");
    assert_eq!((summary.line_number, summary.column), (LineNumber::new(1), CharColumn::new(31)));
    // On a later line of the comment, the column also counts the characters.
    // A non-ASCII indent counts one column for each character.
    let summary = finding_of("\u{a0}\u{a0}/// <summary>\n\u{a0}\u{a0}/// <b>bad</summary>\nclass A {}\n");
    assert_eq!((summary.line_number, summary.column), (LineNumber::new(2), CharColumn::new(13)));
}

#[test]
fn a_processing_instruction_inside_a_block_is_markup_and_no_prose() {
    let output = read_source(&comment("<summary>A<?probe hidden?> B.</summary>"));
    let kinds: Vec<(Kind, &str)> = output.blocks[0].runs.iter().map(|run| (run.kind, run.text.as_str())).collect();
    assert_eq!(kinds, [(Kind::Prose, "A"), (Kind::Dropped, "<?probe hidden?>"), (Kind::Prose, " B.")]);
}

#[test]
fn a_labeled_link_in_an_item_retains_the_scope_of_the_item() {
    assert_eq!(
        scoped_blocks(
            "<list><item><description>See <see cref=\"X\">the type</see> and <a href=\"u\">a page</a>.</description></item></list>"
        ),
        [item("See the type and a page.")]
    );
    assert_eq!(
        scoped_blocks("<list><item>See <see cref=\"X\">the type</see> and <a href=\"u\">a page</a>.</item></list>"),
        [item("See the type and a page.")]
    );
}

#[test]
fn a_block_doc_comment_after_code_is_read_as_a_doc_comment() {
    assert_eq!(
        debug_lines("int x; /** <summary>Does a thing.</summary> */\n", &ProjectTags::default()),
        ["1: Paragraph: Does a thing."]
    );
    assert_eq!(
        debug_lines("/** <summary>Does a <c>thing</c>.</summary> */\nint x;\n", &ProjectTags::default()),
        ["1: Paragraph: Does a `thing`."]
    );
}

/// Returns the finding of the comment `text` of one line, written after `///`.
fn nesting_finding(text: &str) -> Option<FindingSummary> {
    let output = read_source(&format!("/// {text}\nclass A {{}}\n"));
    output.findings.first().map(FindingSummary::from_finding)
}

#[test]
fn tags_nest_100_levels_and_the_level_past_the_limit_is_a_finding_at_its_opener() {
    let nested = |levels: usize| format!("{}x{}", "<b>".repeat(levels), "</b>".repeat(levels));
    assert_eq!(nesting_finding(&nested(100)), None);
    let source = format!("/// <summary>{}</summary>\nclass A {{}}\n", nested(99));
    assert_eq!(read_source(&source).findings.len(), 0);
    // The level 101 opens at the character 4 + 100 * 3 of the line, and its column is one more than that number.
    let summary = nesting_finding(&nested(101));
    assert_eq!(summary.as_ref().map(|summary| summary.column), Some(CharColumn::new(305)));
    assert!(summary.as_ref().is_some_and(|summary| summary.message.contains("100 levels")), "{summary:?}");
    let output = read_source(&format!("/// {}\nclass A {{}}\n", nested(101)));
    assert_eq!(output.blocks.len(), 0);
}

#[test]
fn a_comment_of_10000_levels_of_any_kind_returns_with_the_finding() {
    let kinds = [
        ("<b>", "</b>"),
        ("<c>", "</c>"),
        ("<para>", "</para>"),
        ("<unknown>", "</unknown>"),
        ("<see cref=\"X\">", "</see>"),
        ("<summary>", "</summary>"),
        ("<list><item><description>", "</description></item></list>"),
    ];
    for (open, close) in kinds {
        let levels = 10_000;
        let summary = nesting_finding(&format!("{}x{}", open.repeat(levels), close.repeat(levels)));
        assert!(summary.as_ref().is_some_and(|summary| summary.message.contains("100 levels")), "{open}: {summary:?}");
    }
}

#[test]
fn the_markdown_of_a_cdata_section_counts_its_levels_with_the_elements_around_it() {
    let section = |quotes: usize| format!("<remarks><![CDATA[{}x]]></remarks>", "> ".repeat(quotes));
    assert_eq!(nesting_finding(&section(99)), None);
    // 4 + 18 characters precede the first block quote in the line, and the element `remarks` is a level.
    let summary = nesting_finding(&section(100));
    assert_eq!(summary.as_ref().map(|summary| summary.column), Some(CharColumn::new(4 + 18 + 99 * 2 + 1)));
    let output = read_source(&format!("/// {}\nclass A {{}}\n", section(10_000)));
    assert_eq!((output.blocks.len(), output.findings.len()), (0, 1));
}

/// Returns the line and column of each `split-doc-comment` finding that the doc comments of `source` produce.
fn split_positions(source: &str) -> Vec<(LineNumber, CharColumn)> {
    let parsed = parse_named("A.cs", source, &Settings::defaults()).unwrap_or_default();
    parsed
        .findings
        .iter()
        .filter(|finding| finding.rule_id == "split-doc-comment")
        .map(|finding| (finding.line, finding.column))
        .collect()
}

#[test]
fn a_blank_line_between_two_doc_comments_is_a_split_at_the_blank_line() {
    // Roslyn writes the doc comments of one declaration into one `member` element.
    // It does so whatever blank lines are between them.
    // The reader reads each doc comment alone.
    let position = |line_number, column| (LineNumber::new(line_number), CharColumn::new(column));
    assert_eq!(
        split_positions("/// <summary>A.</summary>\n\n/// <remarks>B.</remarks>\nclass C {}\n"),
        [position(2, 1)]
    );
    assert_eq!(
        split_positions("    /// <summary>A.</summary>\n\n\n    /// <remarks>B.</remarks>\n    class C {}\n"),
        [position(2, 1)]
    );
    assert_eq!(
        split_positions("/** <summary>A.</summary> */\n\n/// <remarks>B.</remarks>\nclass C {}\n"),
        [position(2, 1)]
    );
    assert_eq!(
        split_positions("/// <a>A.</a>\n\n/// <b>B.</b>\n\n/// <c>C.</c>\nclass C {}\n"),
        [position(2, 1), position(4, 1)]
    );
    // A line of blanks is a blank line.
    assert_eq!(
        split_positions("/// <summary>A.</summary>\n  \n/// <remarks>B.</remarks>\nclass C {}\n"),
        [position(2, 1)]
    );
}

#[test]
fn nothing_else_between_doc_comments_is_a_split() {
    for source in [
        // A plain comment ends the walk of Roslyn, so the doc comment before it joins nothing.
        "/// <summary>A.</summary>\n// plain\n/// <remarks>B.</remarks>\nclass C {}\n",
        "/// <summary>A.</summary>\n\n// plain\n\n/// <remarks>B.</remarks>\nclass C {}\n",
        // Adjacent doc comments are two blocks.
        "/// <summary>A.</summary>\n/** <remarks>B.</remarks> */\nclass C {}\n",
        "/** <summary>A.</summary> */\n/** <remarks>B.</remarks> */\nclass C {}\n",
        // The next sources have a plain comment above or below, or code between.
        "// plain\n/// <summary>A.</summary>\n// plain\nclass C {}\n",
        "/// <summary>A.</summary>\nint a;\n\n/// <remarks>B.</remarks>\nclass C {}\n",
        "int a; /// <summary>A.</summary>\n\n/// <remarks>B.</remarks>\nclass C {}\n",
    ] {
        assert_eq!(split_positions(source), [], "{source:?}");
    }
}
