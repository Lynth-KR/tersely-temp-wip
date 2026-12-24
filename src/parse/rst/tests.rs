// SPDX-License-Identifier: MIT
//! This file contains the tests of the reader of reStructuredText files.
//! The inputs and the expected structure originate from the tests of docutils 0.23.1.
//! They also originate from a run of docutils or of Sphinx 9.2.0 on the same input.

use std::fmt::Write as _;

use super::*;
use crate::parse::ir::blocks::{BlockList, Kind, Skip};
use crate::parse::ir::map::Scope;

fn empty_tags() -> Tags {
    Tags::new::<&str>(&[], &[])
}

/// Returns the scope and the text of each block with code in backticks, markup removed, and a break as `|`.
pub(crate) fn shown(output: &ReaderOutput) -> Vec<(Scope, String)> {
    output.blocks.iter().map(|block| (block.scope, render(block, false))).collect()
}

/// Returns the text of a block, with the markup in braces when `includes_markup` is true.
pub(crate) fn render(block: &crate::parse::ir::blocks::Block, includes_markup: bool) -> String {
    let mut summary = String::new();
    for run in &block.runs {
        match run.kind {
            Kind::Prose => summary.push_str(&run.text),
            Kind::Masked => {
                summary.push('`');
                summary.push_str(&run.text);
                summary.push('`');
            }
            Kind::Dropped if includes_markup => {
                summary.push('{');
                summary.push_str(&run.text);
                summary.push('}');
            }
            Kind::Dropped => {}
            Kind::Break(_) => summary.push('|'),
        }
    }
    summary
}

fn rst(text: &str) -> Vec<(Scope, String)> {
    shown(&read_document(text, &empty_tags(), None))
}

/// Returns the text of the first block of the file `text`, with its markup in braces.
fn marked(text: &str) -> String {
    read_document(text, &empty_tags(), None).blocks.first().map(|block| render(block, true)).unwrap_or_default()
}

pub(crate) fn p(text: &str) -> (Scope, String) {
    (Scope::Paragraph, text.to_string())
}

pub(crate) fn item(text: &str) -> (Scope, String) {
    (Scope::ListItem, text.to_string())
}

pub(crate) fn block_quote(text: &str) -> (Scope, String) {
    (Scope::BlockQuote, text.to_string())
}

pub(crate) fn alt(text: &str) -> (Scope, String) {
    (Scope::AltText, text.to_string())
}

pub(crate) fn head(level: u8, text: &str) -> (Scope, String) {
    (Scope::Heading(level), text.to_string())
}

#[test]
fn a_paragraph_ends_at_a_blank_line_and_its_lines_are_joined_by_a_break() {
    assert_eq!(rst("one\ntwo\n\nthree\n"), [p("one|two"), p("three")]);
}

// The test checks the rows "Bullet list and enumerated list: each item" and "List marker" of `prose.md`.
#[test]
fn each_item_of_a_list_is_a_list_item_and_its_marker_is_markup() {
    let text = "- a\n- b\n\n1. c\n2. d\n\n(i) e\n(ii) f\n";
    assert_eq!(rst(text), [item("a"), item("b"), item("c"), item("d"), item("e"), item("f")]);
    // The list marker is markup that the block does not contain.
    assert_eq!(marked("- a\n"), "a");
    assert_eq!(marked("(ii) f\n"), "f");
}

#[test]
fn a_list_records_the_paragraph_before_it_and_the_first_paragraph_of_each_item() {
    let output = read_document("Intro:\n\n- a\n- b\n\n  nested para\n\nOutro.\n", &empty_tags(), None);
    assert_eq!(output.lists, [BlockList { lead_block_index: Some(0), item_block_indices: vec![1, 2] }]);
    // A list after a literal block has no lead, and an item that opens with a block quote has no first paragraph.
    let output = read_document("Intro::\n\n  code\n\n- a\n", &empty_tags(), None);
    assert_eq!(output.lists, [BlockList { lead_block_index: None, item_block_indices: vec![1] }]);
    // For this input, docutils 0.23.1 produces a `block_quote` as the first child of the first item.
    let output = read_document("Intro:\n\n-\n\n      quoted\n\n  other\n- b\n", &empty_tags(), None);
    assert_eq!(shown(&output), [p("Intro:"), item("quoted"), item("other"), item("b")]);
    assert_eq!(output.lists, [BlockList { lead_block_index: Some(0), item_block_indices: vec![3] }]);
}

#[test]
fn a_definition_list_produces_its_definition_and_its_term_is_markup() {
    assert_eq!(
        rst("term : classifier\n    definition text\n    more\n\nnext\n    other\n"),
        [p("definition text|more"), p("other")]
    );
}

#[test]
fn a_field_produces_its_body_as_prose_and_its_marker_and_name_are_markup() {
    assert_eq!(
        rst("Intro.\n\n:name: body text\n    more body\n:other: second\n"),
        [p("Intro."), p("body text|more body"), p("second")]
    );
}

#[test]
fn an_option_produces_its_description_as_prose_and_its_group_is_markup() {
    assert_eq!(
        rst("-a            description of a\n--long=ARG    description\n                two\n"),
        [p("description of a"), p("description|two")]
    );
}

#[test]
fn a_line_block_is_one_block_with_a_break_at_each_line_end() {
    assert_eq!(rst("| one\n| two\n|   three\n\nAfter.\n"), [p("one|two|three"), p("After.")]);
    assert_eq!(marked("| one\n| two\n"), "one|two");
}

// The test checks the attribution markers of `Body.attribution_pattern`.
#[test]
fn a_block_quote_is_a_quote_and_its_attribution_too_without_the_marker() {
    let text = "Intro.\n\n   Quote text.\n   more\n\n   -- Attribution\n     continued\n\nAfter.\n";
    assert_eq!(
        rst(text),
        [p("Intro."), block_quote("Quote text.|more"), block_quote("Attribution|continued"), p("After.")]
    );
    assert_eq!(rst("   q\n\n   --- Three\n"), [block_quote("q"), block_quote("Three")]);
    assert_eq!(rst("   q\n\n   \u{2014} Dash\n"), [block_quote("q"), block_quote("Dash")]);
}

#[test]
fn literal_blocks_quoted_literal_blocks_and_doctests_produce_no_block() {
    let text = "Para::\n\n  code line\n\n  more code\n\nAfter.\n\n>>> doctest\n... more\n\nQuoted::\n\n> quoted\n> lines\n\nlast\n";
    let output = read_document(text, &empty_tags(), None);
    assert_eq!(shown(&output), [p("Para:"), p("After."), p("Quoted:"), p("last")]);
    let skipped_line_numbers: Vec<usize> = output.skips.keys().map(|number| number.get()).collect();
    assert_eq!(skipped_line_numbers, [3, 4, 5, 9, 10, 14, 15]);
    assert!(output.skips.values().all(|skip| *skip == Skip::Code));
}

#[test]
fn the_marker_that_ends_a_paragraph_is_markup_and_a_colon_stays_after_text() {
    assert_eq!(marked("Text ::\n\n  a\n"), "Text");
    assert_eq!(marked("Text::\n\n  b\n"), "Text:");
    // A paragraph that contains only `::` produces no block, and a `::` at the end of the input still drops a colon.
    assert_eq!(rst("::\n\n  c\n\nAfter.\n"), [p("After.")]);
    assert_eq!(marked("End of input::\n"), "End of input:");
    assert_eq!(marked("Escaped \\::\n"), "Escaped {\\}::");
}

#[test]
fn a_grid_table_and_a_simple_table_produce_no_block() {
    assert_eq!(
        rst("Before.\n\n+---+---+\n| a | b |\n+---+---+\n\n= =\na b\n= =\n\nAfter.\n"),
        [p("Before."), p("After.")]
    );
}

#[test]
fn a_title_is_a_heading_of_the_depth_of_the_section_that_it_opens() {
    let text =
        "Title\n=====\n\nBody.\n\n-----\nOver\n-----\n\nBody two.\n\nSub\n---\n\nAnother\n=======\n\nShort\n--\n";
    assert_eq!(
        rst(text),
        [
            head(1, "Title"),
            p("Body."),
            head(2, "Over"),
            p("Body two."),
            head(3, "Sub"),
            head(1, "Another"),
            p("Short|--")
        ]
    );
}

#[test]
#[expect(clippy::let_underscore_must_use, reason = "a write to a String cannot fail")]
fn the_level_of_a_heading_stops_at_6_and_a_style_that_skips_a_level_is_no_title() {
    let mut text = String::new();
    for (index, mark) in "=-~^\"+*".chars().enumerate() {
        let underline = mark.to_string().repeat(4);
        let _ = writeln!(text, "T{index}\n{underline}\n");
    }
    let levels: Vec<Scope> = read_document(&text, &empty_tags(), None).blocks.iter().map(|block| block.scope).collect();
    assert_eq!(levels.last(), Some(&Scope::Heading(6)));
    assert_eq!(levels.len(), 7);
    // A new style under a title of level 1 can open level 2 only, so the title of a third style is not a title.
    assert_eq!(rst("A\n=\n\nB\n-\n\nC\n=\n\nD\n~\n"), [head(1, "A"), head(2, "B"), head(1, "C")]);
}

#[test]
fn a_title_inside_a_list_item_is_no_title_and_its_lines_are_markup() {
    assert_eq!(rst("- Item\n\n  Title\n  =====\n\n  Text.\n"), [item("Item"), item("Text.")]);
}

#[test]
fn the_body_of_a_footnote_and_a_citation_is_prose_and_the_label_is_markup() {
    assert_eq!(
        rst(".. [1] Body one\n   continued.\n.. [CIT] Citation body.\n.. [#] Auto body.\n"),
        [p("Body one|continued."), p("Citation body."), p("Auto body.")]
    );
}

#[test]
fn a_hyperlink_target_and_an_anonymous_target_produce_no_block() {
    assert_eq!(
        rst("Text.\n\n.. _t: http://example.com\n__ http://other.example\n\nAfter.\n"),
        [p("Text."), p("After.")]
    );
}

#[test]
fn the_text_of_replace_in_a_substitution_definition_is_prose_and_other_directives_are_markup() {
    assert_eq!(
        rst(".. |x| replace:: replaced *text*\n.. |i| image:: a.png\n\nAfter.\n"),
        [p("replaced text"), p("After.")]
    );
    assert_eq!(rst(".. replace:: outside\n"), Vec::<(Scope, String)>::new());
}

#[test]
fn a_comment_produces_no_block_and_its_text_goes_to_markup_of_its_first_line() {
    let output = read_document("Intro.\n\n.. a comment\n   second line\n\n..\n\nOutro.\n", &empty_tags(), None);
    assert_eq!(shown(&output), [p("Intro."), p("Outro.")]);
    assert_eq!(
        output.markup.get(&LineNumber::new(3)).map(Vec::as_slice),
        Some(["a comment\nsecond line".to_string()].as_slice())
    );
    assert_eq!(output.markup.get(&LineNumber::new(6)).map(Vec::as_slice), Some([String::new()].as_slice()));
}

#[test]
fn the_first_field_list_of_a_file_is_markup_except_the_abstract_and_the_dedication() {
    let text = ".. comment\n\n:Author: Someone\n:Abstract: The abstract words.\n\nBody text.\n\n:Plain: after body\n";
    assert_eq!(rst(text), [p("The abstract words."), p("Body text."), p("after body")]);
    // A field list after a title is not metadata.
    assert_eq!(rst("Title\n=====\n\n:Author: Someone\n"), [head(1, "Title"), p("Someone")]);
}

#[test]
fn emphasis_and_strong_produce_their_text_as_prose_and_their_marks_as_markup() {
    assert_eq!(marked("*em* **strong**\n"), "{*}em{*} {**}strong{**}");
}

#[test]
fn an_inline_literal_and_a_role_that_is_code_produce_code_and_the_marks_markup() {
    assert_eq!(marked("``code``\n"), "{``}`code`{``}");
    assert_eq!(marked("`title`\n"), "{`}title{`}");
    assert_eq!(marked(":kbd:`k`\n"), "{:kbd:`}`k`{`}");
    assert_eq!(marked(":py:class:`~pkg.Class`\n"), "{:py:class:`}`~pkg.Class`{`}");
}

#[test]
fn a_role_of_prose_produces_its_text_as_prose() {
    assert_eq!(marked(":emphasis:`e` :dfn:`d`\n"), "{:emphasis:`}e{`} {:dfn:`}d{`}");
    assert_eq!(marked("`s`:strong:\n"), "{`}s{`:strong:}");
}

#[test]
fn a_reference_role_produces_its_title_as_prose_and_its_target_as_code_when_it_has_no_title() {
    assert_eq!(marked(":ref:`the docs <intro>`\n"), "{:ref:`}the docs{ <intro>`}");
    assert_eq!(marked(":ref:`intro`\n"), "{:ref:`}`intro`{`}");
    assert_eq!(marked(":abbr:`LIFO (last-in, first-out)`\n"), "{:abbr:`}LIFO{ (last-in, first-out)`}");
}

#[test]
fn a_hyperlink_reference_produces_its_name_or_phrase_as_prose_and_its_marks_as_markup() {
    assert_eq!(marked("name_\n"), "name{_}");
    assert_eq!(marked("name__\n"), "name{__}");
    assert_eq!(marked("`a phrase`_ `other`__\n"), "{`}a phrase{`_} {`}other{`__}");
    assert_eq!(marked("`a <b>`_\n"), "{`}a{ <b>`_}");
    assert_eq!(marked("`<t>`_\n"), "{`<}`t`{>`_}");
}

#[test]
fn an_inline_internal_target_a_footnote_reference_and_a_substitution_reference_are_marked() {
    assert_eq!(marked("_`target`\n"), "{_`}target{`}");
    assert_eq!(marked("text [1]_ more\n"), "text{ [1]_} more");
    assert_eq!(marked("text [CIT]_\n"), "text {[CIT]_}");
    assert_eq!(marked("|sub| |sub|_\n"), "{|}`sub`{|} {|}`sub`{|_}");
}

#[test]
fn a_construct_that_the_inliner_does_not_recognize_is_text_and_a_standalone_uri_is_code() {
    assert_eq!(marked("*args and 2 * x and snake_case_name\n"), "*args and 2 * x and snake_case_name");
    // `implicit_inline` links `http://` and not `www.`.
    assert_eq!(marked("see http://example.com/x now\n"), "see `http://example.com/x` now");
    assert_eq!(marked("see www.example.com now\n"), "see www.example.com now");
}

// The parser of docutils 0.23.1 links `http://` and not `www.`.
// So the file decides its URLs, and the unit step masks none.
#[test]
fn a_file_decides_its_own_urls_and_www_stays_prose() {
    let output = read_document("see http://example.com/x and www.example.com now\n", &empty_tags(), None);
    assert!(output.links_bare_urls);
    assert_eq!(shown(&output), [p("see `http://example.com/x` and www.example.com now")]);
}

#[test]
fn a_backslash_is_markup_with_the_whitespace_after_it_and_the_escaped_character_is_prose() {
    assert_eq!(marked("\\*esc\\* and re\\ Structured\n"), "{\\}*esc{\\}* and re{\\ }Structured");
    // A backslash inside an inline literal means nothing, so the literal retains it as code.
    assert_eq!(marked("``a\\b``\n"), "{``}`a\\b`{``}");
}

#[test]
fn a_document_reads_no_character_reference() {
    assert_eq!(rst("Text &amp; more.\n"), [p("Text &amp; more.")]);
}

#[test]
fn the_content_of_an_admonition_is_prose_in_the_scope_of_the_place() {
    assert_eq!(
        rst(".. note:: First line\n   continued\n\n   Body para.\n\n.. warning::\n\n   Only body.\n"),
        [p("First line|continued"), p("Body para."), p("Only body.")]
    );
    assert_eq!(rst("- item\n\n  .. note:: In item.\n"), [item("item"), item("In item.")]);
}

#[test]
fn the_argument_of_admonition_topic_and_sidebar_is_a_heading_and_the_subtitle_of_a_sidebar_a_heading_of_level_2() {
    assert_eq!(
        rst(
            ".. admonition:: A *title*\n   :class: x\n\n   Body.\n\n.. topic:: Topic\n\n   Topic body.\n\n.. sidebar:: Side\n   :subtitle: Sub\n\n   Side body.\n"
        ),
        [
            head(1, "A title"),
            p("Body."),
            head(1, "Topic"),
            p("Topic body."),
            head(1, "Side"),
            head(2, "Sub"),
            p("Side body.")
        ]
    );
}

#[test]
fn a_rubric_is_a_heading_of_level_1_or_the_level_of_its_option() {
    assert_eq!(
        rst(".. rubric:: Rubric text\n\n.. rubric:: Deep\n   :heading-level: 3\n"),
        [head(1, "Rubric text"), head(3, "Deep")]
    );
}

#[test]
fn the_content_of_epigraph_highlights_and_pull_quote_is_a_quote_with_its_attribution() {
    assert_eq!(
        rst(
            ".. epigraph::\n\n   Epigraph text.\n\n   -- Someone\n\n.. pull-quote::\n\n   Pull.\n\n.. highlights::\n\n   High.\n"
        ),
        [block_quote("Epigraph text."), block_quote("Someone"), block_quote("Pull."), block_quote("High.")]
    );
}

#[test]
fn the_content_of_compound_header_footer_container_and_class_is_prose() {
    assert_eq!(
        rst(
            ".. compound::\n\n   Compound para.\n\n.. container:: cls\n\n   Container para.\n\n.. rst-class:: c\n\n   Class para.\n\n.. header::\n\n   Header.\n"
        ),
        [p("Compound para."), p("Container para."), p("Class para."), p("Header.")]
    );
}

#[test]
fn the_alt_option_and_the_caption_of_a_figure_are_alt_text_and_its_legend_is_prose() {
    assert_eq!(
        rst(".. figure:: pic.png\n   :alt: Alt words\n\n   Caption words.\n\n   Legend words.\n"),
        [alt("Alt words"), alt("Caption words."), p("Legend words.")]
    );
    assert_eq!(rst(".. image:: pic.png\n   :alt: Image alt\n"), [alt("Image alt")]);
}

#[test]
fn the_content_of_the_line_block_directive_is_one_block_with_its_lines() {
    assert_eq!(rst(".. line-block::\n\n   one\n   two\n"), [p("one|two")]);
}

#[test]
fn the_title_of_a_table_directive_is_alt_text_and_its_content_produces_no_block() {
    assert_eq!(
        rst(".. table:: A title\n\n   = =\n   a b\n   = =\n\n.. csv-table:: Csv title\n\n   a,b\n"),
        [alt("A title"), alt("Csv title")]
    );
}

#[test]
fn the_content_of_the_directives_of_code_produces_no_block_and_its_lines_are_code() {
    let text = ".. code:: python\n\n   x = 1\n\n.. code-block:: python\n   :caption: A caption\n\n   y = 2\n\n.. math::\n\n   a = b\n\n.. raw:: html\n\n   <b>x</b>\n\n.. parsed-literal::\n\n   lit\n";
    let output = read_document(text, &empty_tags(), None);
    assert_eq!(shown(&output), [alt("A caption")]);
    let skipped_line_numbers: Vec<usize> = output.skips.keys().map(|number| number.get()).collect();
    assert_eq!(skipped_line_numbers, [3, 8, 12, 16, 20]);
}

#[test]
fn the_caption_options_of_code_block_literalinclude_and_toctree_are_alt_text() {
    assert_eq!(
        rst(
            ".. testcode::\n\n   z = 3\n\n.. graphviz::\n\n   digraph {}\n\n.. literalinclude:: f.py\n   :caption: Cap\n"
        ),
        [alt("Cap")]
    );
    assert_eq!(rst(".. toctree::\n   :caption: Contents cap\n\n   intro\n   usage\n"), [alt("Contents cap")]);
}

#[test]
fn the_version_is_markup_and_the_text_after_it_is_prose() {
    assert_eq!(
        rst(
            ".. versionadded:: 1.2 Text after the version\n   continues.\n\n   Body words.\n\n.. deprecated:: 3.0\n\n   Use another.\n"
        ),
        [p("Text after the version|continues."), p("Body words."), p("Use another.")]
    );
}

#[test]
fn centered_hlist_glossary_and_only_read_their_arguments_and_content() {
    assert_eq!(rst(".. centered:: Centered words\n"), [p("Centered words")]);
    assert_eq!(rst(".. hlist::\n   :columns: 2\n\n   - one\n   - two\n"), [item("one"), item("two")]);
    assert_eq!(rst(".. glossary::\n\n   term\n      Definition words.\n"), [p("Definition words.")]);
    assert_eq!(rst(".. only:: html\n\n   Only words.\n"), [p("Only words.")]);
}

#[test]
fn an_object_description_of_the_python_domain_reads_its_info_fields() {
    let text = ".. py:function:: f(x)\n\n   Describes *f*.\n\n   :param x: The x.\n   :type x: int\n   :returns: A value.\n   :rtype: str\n   :meta private:\n   :note: Other field.\n";
    assert_eq!(rst(text), [p("Describes f."), p("The x."), p("A value."), p("Other field.")]);
}

// The names of the fields that contain a type are those of `doc_field_types` of the directive class in Sphinx 9.2.0.
#[test]
fn a_field_that_contains_a_type_is_no_prose_in_each_domain_that_declares_it() {
    let fields = "   :param x: The x.\n   :type x: int\n   :paramtype y: int\n   :returns: A value.\n   :rtype: str\n   :meta private: Hidden.\n";
    // The domain `c` names `type` and `rtype`, so its `paramtype` is prose.
    // The domain `js` names `paramtype`, `type` and `rtype`, and `py` names `vartype` and `meta` too.
    for (directive, prose) in [
        ("c:function:: int g(int x)", vec!["The x.", "int", "A value.", "Hidden."]),
        ("c:macro:: M(x)", vec!["The x.", "int", "A value.", "Hidden."]),
        ("js:function:: g(x)", vec!["The x.", "A value.", "Hidden."]),
        ("js:method:: g(x)", vec!["The x.", "A value.", "Hidden."]),
        ("js:class:: G(x)", vec!["The x.", "A value.", "Hidden."]),
        ("py:function:: g(x)", vec!["The x.", "A value."]),
    ] {
        let blocks = rst(&format!(".. {directive}\n\n   Words.\n\n{fields}"));
        let mut expected = vec![p("Words.")];
        expected.extend(prose.into_iter().map(p));
        assert_eq!(blocks, expected, "{directive}");
    }
}

// The object descriptions that have no `doc_field_types` read every field as prose.
#[test]
fn a_directive_of_a_domain_without_type_fields_reads_every_field_as_prose() {
    for directive in ["c:var:: int v", "c:struct:: S", "cpp:function:: int g(int x)", "js:data:: d", "js:attribute:: a"]
    {
        let blocks = rst(&format!(".. {directive}\n\n   Words.\n\n   :type x: int\n   :rtype: str\n"));
        assert_eq!(blocks, [p("Words."), p("int"), p("str")], "{directive}");
    }
}

#[test]
fn a_field_list_in_a_list_item_or_outside_a_python_directive_of_a_file_is_plain() {
    assert_eq!(
        rst("- Item:\n\n  :param x: In item.\n  :type x: int\n"),
        [item("Item:"), item("In item."), item("int")]
    );
    assert_eq!(rst("Text.\n\n:type x: int\n"), [p("Text."), p("int")]);
}

#[test]
fn the_directives_of_the_last_row_of_the_table_produce_no_block() {
    assert_eq!(
        rst(
            ".. index:: single: word\n\n.. meta::\n   :keywords: a, b\n\n.. include:: other.rst\n\n.. title:: Page title\n\n.. role:: custom\n"
        ),
        Vec::<(Scope, String)>::new()
    );
}

#[test]
fn the_marker_and_name_of_an_unknown_directive_are_markup_and_the_rest_of_its_block_is_prose() {
    assert_eq!(
        rst(".. frobnicate:: argument words\n   :opt: value\n\n   Block words.\n"),
        [p("argument words|:opt: value"), p("Block words.")]
    );
}

#[test]
fn the_directives_of_autodoc_contain_a_name_and_options_that_are_no_prose_and_a_content_that_is_prose() {
    for name in [
        "automodule",
        "autoclass",
        "autoexception",
        "autofunction",
        "autodecorator",
        "autodata",
        "automethod",
        "autoattribute",
        "autoproperty",
    ] {
        let text = format!(
            ".. {name}:: pkg.name\n   :members: a, b\n   :undoc-members:\n\n   Content words.\n\n   :param x: A param.\n   :type x: int\n"
        );
        assert_eq!(rst(&text), [p("Content words."), p("A param.")], "{name}");
    }
    assert_eq!(rst(".. autoclass:: pkg.Name\n   :members:\n"), Vec::<(Scope, String)>::new());
}

#[test]
fn the_caption_and_the_alt_of_a_diagram_directive_are_alt_text_and_its_other_parts_are_no_prose() {
    assert_eq!(
        rst(
            ".. graphviz::\n   :alt: Alt words.\n   :caption: Caption words.\n   :layout: dot\n\n   digraph { a -> b }\n"
        ),
        [alt("Alt words."), alt("Caption words.")]
    );
    assert_eq!(
        rst(
            ".. digraph:: name\n   :caption: Caption words.\n\n   a -> b;\n\n.. graph:: name\n   :alt: Alt words.\n\n   a -- b;\n"
        ),
        [alt("Caption words."), alt("Alt words.")]
    );
    assert_eq!(
        rst(".. inheritance-diagram:: pkg.A pkg.B\n   :parts: 1\n   :caption: Caption words.\n"),
        [alt("Caption words.")]
    );
    assert_eq!(
        rst(".. autosummary::\n   :toctree: gen\n   :caption: Caption words.\n\n   pkg.a\n   pkg.b\n"),
        [alt("Caption words.")]
    );
}

#[test]
fn a_directive_error_does_not_change_the_kinds() {
    assert_eq!(rst(".. note::\n\n.. image:: a.png\n   :alt: Kept\n\n   content not permitted\n"), [alt("Kept")]);
    assert_eq!(rst(".. figure:: pic.png\n   :bogus: x\n\n   Caption kept.\n"), [alt("Caption kept.")]);
}

#[test]
fn a_block_inside_an_item_or_a_quote_has_the_scope_of_the_outermost_one() {
    assert_eq!(
        rst("- Item\n\n    Quote in item.\n\n  Para in item.\n"),
        [item("Item"), item("Quote in item."), item("Para in item.")]
    );
    assert_eq!(rst("   term\n      definition in quote\n"), [block_quote("definition in quote")]);
}

#[test]
fn a_tab_counts_to_the_next_multiple_of_8_columns_and_the_text_retains_it() {
    assert_eq!(
        rst("Text\n\n\tindented by a tab\n\nPara\twith a tab.\n"),
        [p("Text"), block_quote("indented by a tab"), p("Para\twith a tab.")]
    );
}

#[test]
fn a_carriage_return_before_a_line_feed_a_form_feed_and_trailing_whitespace_are_whitespace() {
    assert_eq!(rst("one \r\ntwo\t\n"), [p("one|two")]);
    assert_eq!(rst("a\u{c}b\n"), [p("a b")]);
    // The line separators of Unicode split no line.
    assert_eq!(rst("a\u{2028}b\n"), [p("a\u{2028}b")]);
}

#[test]
fn a_term_role_produces_its_title_as_prose_and_its_target_as_markup_and_a_text_with_no_title_as_prose() {
    assert_eq!(
        rst(":term:`glossary term <target>` and :term:`plain term` and :ref:`label` and :ref:`Title <label>`.\n"),
        [p("glossary term and plain term and `label` and Title.")]
    );
}

// The role that the project declares replaces `title-reference` for text in one pair of backquotes with no role.
#[test]
fn the_declared_default_role_decides_what_text_in_one_pair_of_backquotes_is() {
    let kinds = |role: Option<&str>| {
        shown(&read_document("`plain` and `Title <target>` and :emphasis:`words`.\n", &empty_tags(), role))
    };
    assert_eq!(kinds(None), [p("plain and Title <target> and words.")]);
    assert_eq!(kinds(Some("code")), [p("`plain` and `Title <target>` and words.")]);
    assert_eq!(kinds(Some("emphasis")), [p("plain and Title <target> and words.")]);
    // A role that produces a reference accepts `title <target>`, and a text with no title is a name.
    assert_eq!(kinds(Some("autolink")), [p("`plain` and Title and words.")]);
    assert_eq!(kinds(Some("py:obj")), [p("`plain` and Title and words.")]);
    // An explicit role overrides the declared one.
    assert_eq!(kinds(Some("kbd")).last(), Some(&p("`plain` and `Title <target>` and words.")));
    // A role that the reader does not know, such as one of an extension of Sphinx, produces code, as `:issue:` does.
    assert_eq!(kinds(Some("issue")), [p("`plain` and `Title <target>` and words.")]);
    assert_eq!(shown(&read_document(":issue:`plain`.\n", &empty_tags(), None)), [p("`plain`.")]);
}

#[test]
fn a_byte_order_mark_at_the_start_of_a_file_is_no_text_of_the_first_line() {
    assert_eq!(rst("\u{feff}.. note:: Words.\n"), [p("Words.")]);
    assert_eq!(rst("\u{feff}Title\n=====\n\nText.\n"), [head(1, "Title"), p("Text.")]);
    // The bytes after the byte order mark retain their places in the file.
    // A byte order mark inside the file is text.
    let output = read_document("\u{feff}Title\n=====\n", &empty_tags(), None);
    let place = output.blocks[0].runs[0].places[0];
    assert_eq!(place.map(|place| (place.line.get(), place.offset.get())), Some((1, 3)));
    assert_eq!(rst("Text.\n\n\u{feff}More.\n"), [p("Text."), p("\u{feff}More.")]);
}

#[test]
fn a_file_never_receives_a_section() {
    // The lines are a definition list whose term is `Args:`.
    assert_eq!(rst("Summary.\n\nArgs:\n    x: Not a section.\n"), [p("Summary."), p("x: Not a section.")]);
}

#[test]
fn the_other_directives_of_the_table_read_their_parts_as_the_table_says() {
    // `contents` has a heading argument, and `acks`, `ifconfig`, `footer` and the other names of a row share its shape.
    assert_eq!(rst(".. contents:: Table words\n   :depth: 2\n"), [head(1, "Table words")]);
    assert_eq!(rst(".. acks::\n\n   - Thanks one\n"), [item("Thanks one")]);
    assert_eq!(rst(".. ifconfig:: flag\n\n   Config words.\n"), [p("Config words.")]);
    assert_eq!(rst(".. footer::\n\n   Footer words.\n"), [p("Footer words.")]);
    assert_eq!(
        rst(".. rst-class:: a\n\n   Class words.\n\n.. cssclass:: b\n\n   More words.\n"),
        [p("Class words."), p("More words.")]
    );
    // The hyphenated names of the version directives and the Sphinx directives with code behave the same as the others.
    assert_eq!(rst(".. version-added:: 1.0 Added words\n"), [p("Added words")]);
    assert_eq!(rst(".. versionchanged:: 2.0\n\n   Changed words.\n"), [p("Changed words.")]);
    assert_eq!(rst(".. versionremoved:: 3.0\n\n   Removed words.\n"), [p("Removed words.")]);
    assert_eq!(
        rst(".. sourcecode:: python\n\n   x = 1\n\n.. doctest::\n\n   >>> 1\n   1\n\n.. testoutput::\n\n   out\n"),
        Vec::<(Scope, String)>::new()
    );
    assert_eq!(
        rst(".. py:class:: C\n\n   Class words.\n\n.. py:attribute:: a\n\n   Attribute words.\n"),
        [p("Class words."), p("Attribute words.")]
    );
    assert_eq!(
        rst(".. productionlist::\n   a: b\n\n.. tabularcolumns:: ll\n\n.. highlight:: python\n"),
        Vec::<(Scope, String)>::new()
    );
}

#[test]
fn the_reader_does_not_follow_a_default_role_directive() {
    // The default role of the docs is `title-reference`, so the text is words.
    // After a directive that names a code role, the text is still words.
    assert_eq!(marked(".. default-role:: kbd\n\n`text`\n"), "{`}text{`}");
}

// The test uses the input 5 of the test `test_figures` of docutils 0.23.1.
#[test]
fn the_caption_of_a_figure_follows_the_targets_and_the_class_directives_before_it() {
    let text = ".. figure:: pic.png\n\n   .. rst-class:: custom\n   .. _figure:caption:\n\n   Caption words.\n\n   Legend words.\n";
    assert_eq!(rst(text), [alt("Caption words."), p("Legend words.")]);
    // A paragraph after another kind of node is not a caption, and docutils reports an error for it.
    assert_eq!(rst(".. figure:: pic.png\n\n   - item\n\n   Legend.\n"), [item("item"), p("Legend.")]);
}

// Sphinx 9.2.0 parses these contents with titles, and a run of it on the input produces their kinds.
#[test]
fn the_content_of_an_object_description_py_module_only_and_ifconfig_contains_titles_of_its_own() {
    let titled = |directive: &str| {
        format!(".. {directive}\n\n   Inner\n   =====\n\n   Body.\n\n   Deeper\n   ------\n\n   Text.\n")
    };
    for directive in [
        "py:function:: f()",
        "py:class:: C",
        "class:: C",
        "c:function:: int g(void)",
        "describe:: d",
        "py:module:: m",
        "only:: html",
        "ifconfig:: flag",
    ] {
        assert_eq!(
            rst(&titled(directive)),
            [head(1, "Inner"), p("Body."), head(2, "Deeper"), p("Text.")],
            "{directive}"
        );
    }
}

#[test]
fn the_titles_of_a_directive_start_with_no_style_and_the_styles_of_the_text_come_back() {
    let text = "Doc\n===\n\n.. py:function:: f()\n\n   Inner\n   -----\n\n   Body.\n\nAfter\n=====\n\nNext\n----\n";
    assert_eq!(rst(text), [head(1, "Doc"), head(1, "Inner"), p("Body."), head(1, "After"), head(2, "Next")]);
    // The directives of other kinds read no title in their content.
    assert_eq!(rst(".. note::\n\n   Inner\n   =====\n\n   Body.\n"), [p("Body.")]);
}

#[test]
fn class_without_a_prefix_is_py_class_with_info_fields() {
    assert_eq!(rst(".. class:: C\n\n   Words.\n\n   :param x: The x.\n   :type x: int\n"), [p("Words."), p("The x.")]);
    assert_eq!(rst(".. py:classmethod:: m\n\n   :rtype: int\n\n   Words.\n"), [p("Words.")]);
}

// `extract_options` of docutils 0.23.1 lower-cases the text of the field name of an option.
// The inliner has removed the escapes from that text.
#[test]
fn the_name_of_an_option_is_lower_cased_and_unescaped_before_the_table_reads_it() {
    assert_eq!(rst(".. image:: x.png\n   :ALT: A useful description.\n"), [alt("A useful description.")]);
    assert_eq!(rst(".. image:: image.svg\n   :a\\lt: A useful label.\n"), [alt("A useful label.")]);
    assert_eq!(rst(".. rubric:: Section title\n   :Heading-Level: 3\n"), [head(3, "Section title")]);
}

// `SubstitutionDef.embedded_directive` of docutils 0.23.1 runs the directive of the definition.
// The node that it produces is part of the substitution, so every embedded directive but `replace` is markup.
#[test]
fn an_embedded_directive_other_than_replace_produces_no_block() {
    assert_eq!(
        rst(".. |icon| image:: icon.svg\n   :alt: A visible label.\n\nText with |icon|.\n"),
        [p("Text with `icon`.")]
    );
    assert_eq!(rst(".. |icon| invented:: A visible label.\n\nText with |icon|.\n"), [p("Text with `icon`.")]);
    assert_eq!(rst(".. |note| note:: Hidden words.\n\nText.\n"), [p("Text.")]);
    assert_eq!(rst(".. |note| replace:: Shown words.\n\nText.\n"), [p("Shown words."), p("Text.")]);
}

// When only invisible nodes precede a field list, the list is the metadata of the file.
// `MetadataCollector.process_doc` of Sphinx selects the first child of the document that is not a `PreBibliographic`.
#[test]
fn a_field_list_is_metadata_when_only_prebibliographic_nodes_come_before_it() {
    for before in [
        ".. comment\n",
        ".. _anchor:\n",
        "__ http://example.org\n",
        ".. |name| replace:: words\n",
        ".. raw:: html\n\n   <b>x</b>\n",
        ".. meta::\n   :keywords: a\n",
        ".. role:: custom\n",
        ".. default-role:: emphasis\n",
        ".. rst-class:: wide\n",
        ".. index:: single: word\n",
    ] {
        let blocks = rst(&format!("{before}\n:Author: A name.\n:Dedication: For readers.\n"));
        let prose: Vec<_> = blocks.into_iter().filter(|(_, text)| text != "words").collect();
        assert_eq!(prose, [p("For readers.")], "{before}");
    }
}

#[test]
fn a_field_list_after_a_node_of_the_body_is_no_metadata() {
    for before in ["Title\n=====\n", "Text.\n", ".. note:: Words.\n", "- item\n", ".. include:: file.rst\n"] {
        let blocks = rst(&format!("{before}\n:Author: A name.\n"));
        assert_eq!(
            blocks.last(),
            Some(&(blocks.last().map_or(Scope::Paragraph, |entry| entry.0), "A name.".to_string())),
            "{before}"
        );
    }
}

#[test]
fn the_dedication_after_comments_is_prose_and_the_other_fields_are_markup() {
    assert_eq!(rst(".. comment\n\n:Author: A name.\n:Dedication: For our readers.\n"), [p("For our readers.")]);
}

// The scope of the outermost list item or block quote applies to the heading of a rubric and the alt text of an image.
// It applies to the title of a section in a directive that Sphinx parses with titles.
// Docutils 0.23.1 and Sphinx 9.2.0 produce the nodes of these inputs.
#[test]
fn a_heading_or_alt_text_in_a_list_item_has_the_scope_of_the_item() {
    assert_eq!(
        rst("- .. note::\n\n     .. image:: x.png\n        :alt: A useful description.\n"),
        [item("A useful description.")]
    );
    assert_eq!(
        rst(
            "- A list item.\n\n  .. rubric:: An inner title.\n\n  .. only:: html\n\n     Inner heading\n     =============\n"
        ),
        [item("A list item."), item("An inner title."), item("Inner heading")]
    );
    assert_eq!(
        rst("- .. figure:: x.png\n\n     Caption words.\n\n     Legend words.\n"),
        [item("Caption words."), item("Legend words.")]
    );
    assert_eq!(rst("  .. rubric:: In a quote\n"), [block_quote("In a quote")]);
    assert_eq!(rst(".. note::\n\n   .. rubric:: In a note\n"), [head(1, "In a note")]);
}

// The ordinal of an enumerator saturates at the largest `i128`.
// A run of docutils 0.23.1 produces an item for each of these lists, and no check of the order panics.
#[test]
fn an_enumerator_at_the_largest_ordinal_checks_the_next_one_without_overflow() {
    assert_eq!(rst("170141183460469231731687303715884105727. A\n\n2. B\n"), [item("A"), item("B")]);
    assert_eq!(
        rst("170141183460469231731687303715884105727. First.\n\n170141183460469231731687303715884105728. Second.\n"),
        [item("First."), item("Second.")]
    );
}

// This case follows the test `test_line_blocks` of docutils 0.23.1.
// A bar with no text is an empty line.
#[test]
fn a_bar_with_no_text_between_two_lines_of_a_line_block_is_an_empty_line() {
    let output = read_document("| First.\n|\n| Last.\n", &empty_tags(), None);
    assert_eq!(output.blocks.len(), 1);
    assert_eq!(render(&output.blocks[0], true), "First.||Last.");
    assert_eq!(output.blocks[0].runs.iter().filter(|run| run.kind.is_break()).count(), 2);
}

// `:literal:` is a generic role of docutils 0.23.1, which removes the escapes from its text.
// The double backquotes of the inline literal remove none.
#[test]
fn an_escape_in_the_text_of_a_role_that_is_code_is_markup() {
    assert_eq!(
        rst(":literal:`re\\ Structured` and ``re\\ Structured``.\n"),
        [p("`re``Structured` and `re\\ Structured`.")]
    );
}

// A run of docutils 0.23.1 on `One\<tab>Two.` produces three spaces between the words.
#[test]
fn an_escape_before_a_tab_removes_one_column_of_it() {
    assert_eq!(rst("One\\\tTwo.\n"), [p("One   Two.")]);
}

// `sphinx_domains.role` of Sphinx 9.2.0 looks for the name in the domain and then in `std`.
// It finds neither `emphasis` nor `abbr` there, and docutils has no role `c:emphasis`.
#[test]
fn a_qualified_role_has_the_kind_of_the_role_that_sphinx_resolves() {
    assert_eq!(
        rst("Use :py:ref:`A title <object>`, :c:emphasis:`Words go here` and :std:ref:`A title <object>`.\n"),
        [p("Use A title, `Words go here` and A title.")]
    );
    assert_eq!(rst(":py:abbr:`LIFO (last in)` and :py:class:`A title <x>`.\n"), [p("`LIFO (last in)` and A title.")]);
}

#[test]
fn an_auto_numbered_and_a_symbolic_reference_are_markup_and_a_substitution_with_two_underscores_is_code() {
    assert_eq!(rst("[#]_, [#label]_, [*]_ and |sub|__\n"), [p(",, and `sub`")]);
}

/// Returns a file that nests `levels` levels of `opener` on one line after `lead`, with a body at the deepest level.
fn nested_on_one_line(opener: &str, lead: &str, levels: usize) -> String {
    format!("{lead}{}Body.\n", opener.repeat(levels))
}

/// Each row is a kind, its opener and the text before its first opener.
const ONE_LINE_KINDS: [(&str, &str, &str); 8] = [
    ("note", ".. note:: ", ""),
    ("epigraph", ".. epigraph:: ", ""),
    ("bullet", "- ", ""),
    ("enumerated", "1. ", ""),
    ("field", ":a: ", "Intro.\n\n"),
    ("option", "-a  ", ""),
    ("footnote", ".. [1] ", ""),
    ("citation", ".. [a] ", ""),
];

/// Returns a file that nests `levels` levels of `line` with one more space of indent for each.
/// The first level has the indent `first`.
fn nested_by_indent(first: usize, line: &str, levels: usize) -> String {
    let mut text = String::new();
    for level in 0..levels {
        text.push_str(&" ".repeat(level + first));
        text.push_str(line);
    }
    text.push_str(&" ".repeat(levels));
    text.push_str("Body.\n");
    text
}

/// Each row is a kind, the indent of its first level and its line.
/// A block quote needs an indent at its first level.
const INDENT_KINDS: [(&str, usize, &str); 5] = [
    ("quote", 1, "x\n\n"),
    ("definition", 0, "term\n"),
    ("only", 0, ".. only:: x\n\n"),
    ("py:function", 0, ".. py:function:: f()\n\n"),
    ("figure", 0, ".. figure:: x.png\n\n"),
];

// `nesting::MAX_LEVELS` limits a reader to at most 100 nested levels.
// A file that nests more produces no block and a finding at the opener of the level past the limit.
// The stack of a worker thread of the checker is 2 MiB, which this test thread has too.
#[test]
fn a_file_that_nests_100_levels_is_read_and_one_that_nests_more_produces_a_finding() {
    for (kind, opener, lead) in ONE_LINE_KINDS {
        let output = read_document(&nested_on_one_line(opener, lead, 100), &empty_tags(), None);
        assert!(output.findings.is_empty(), "{kind}");
        assert!(!output.blocks.is_empty(), "{kind}");
        let output = read_document(&nested_on_one_line(opener, lead, 101), &empty_tags(), None);
        assert!(output.blocks.is_empty() && output.lists.is_empty(), "{kind}");
        assert_eq!(output.findings.len(), 1, "{kind}");
        assert_eq!(output.findings[0].rule_id, "nesting-depth", "{kind}");
        assert_eq!(output.findings[0].line.get(), if lead.is_empty() { 1 } else { 3 }, "{kind}");
    }
    for (kind, first, line) in INDENT_KINDS {
        let output = read_document(&nested_by_indent(first, line, 100), &empty_tags(), None);
        assert!(output.findings.is_empty(), "{kind}");
        let output = read_document(&nested_by_indent(first, line, 101), &empty_tags(), None);
        assert!(output.blocks.is_empty(), "{kind}");
        assert_eq!(output.findings.len(), 1, "{kind}");
    }
}

#[test]
fn the_finding_for_a_file_that_nests_too_deep_points_at_the_opener_of_the_first_level_past_the_limit() {
    let output = read_document(&nested_on_one_line(".. note:: ", "", 101), &empty_tags(), None);
    // Each `.. note:: ` occupies 10 columns, so the opener of the 101st is the column 1001.
    assert_eq!((output.findings[0].line.get(), output.findings[0].column.get()), (1, 1001));
    let output = read_document(&nested_by_indent(1, "x\n\n", 101), &empty_tags(), None);
    // The 101st block quote starts on the line 201 with 101 spaces before its text.
    assert_eq!((output.findings[0].line.get(), output.findings[0].column.get()), (201, 102));
}

// A line that nests 10,000 levels is longer than the default limit of docutils for the line length.
// So a run of docutils 0.23.1 stops at it.
// The reader reads the 10,000 levels of one line as it reads 101, and it returns the finding at once.
#[test]
fn a_file_that_nests_10000_levels_on_one_line_returns_a_finding() {
    for (kind, opener, lead) in ONE_LINE_KINDS {
        let output = read_document(&nested_on_one_line(opener, lead, 10_000), &empty_tags(), None);
        assert!(output.blocks.is_empty(), "{kind}");
        assert_eq!(output.findings.len(), 1, "{kind}");
    }
}

// A level that the indent opens needs one more space of indent.
// So a file of 10,000 levels contains 50 million characters.
// Each of the 100 open levels retains a copy of its lines, so this test reads 300 levels, three times the limit.
#[test]
fn a_file_that_nests_300_levels_by_indent_returns_a_finding() {
    for (kind, first, line) in INDENT_KINDS {
        let output = read_document(&nested_by_indent(first, line, 300), &empty_tags(), None);
        assert!(output.blocks.is_empty(), "{kind}");
        assert_eq!(output.findings.len(), 1, "{kind}");
    }
}
