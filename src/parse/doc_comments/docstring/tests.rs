// SPDX-License-Identifier: MIT
//! The inputs and the expected structure derive from the tests of docutils 0.23.1 and from napoleon of Sphinx 9.2.0.
//! They also derive from a run of docutils or of Sphinx 9.2.0 on the same input.

use super::*;
use crate::parse::ir::map::Scope;
use crate::parse::rst::tests::{block_quote, head, item, p, render, shown};

/// Returns the blocks of the docstring that the Python source `source` contains, read in the style `style`.
fn docstring(source: &str, style: Style) -> ReaderOutput {
    let comments = crate::parse::comments_of("a.py", source).unwrap_or_default();
    let comment = comments.iter().find(|comment| comment.kind == crate::parse::extract::CommentKind::Doc);
    let file: Vec<&str> = source.lines().collect();
    comment.map(|comment| read(comment, style, &file, None)).unwrap_or_default()
}

#[test]
fn the_quotes_of_a_docstring_and_its_prefix_are_markup_and_each_byte_retains_its_place() {
    let output = docstring("def f():\n    r\"\"\"Text *here*.\n\n    More.\n    \"\"\"\n", Style::Sphinx);
    assert_eq!(shown(&output), [p("Text here."), p("More.")]);
    let first_run = &output.blocks[0].runs[0];
    assert_eq!(first_run.places[0].map(|place| (place.line.get(), place.offset.get())), Some((2, 8)));
}

#[test]
fn the_first_line_loses_its_whitespace_and_a_later_line_the_margin() {
    let output =
        docstring("def f():\n    \"\"\"  Summary.\n\n      Indented.\n    Margin.\n    \"\"\"\n", Style::Sphinx);
    assert_eq!(shown(&output), [p("Summary."), block_quote("Indented."), p("Margin.")]);
}

#[test]
fn a_whitespace_line_has_no_part_in_the_margin_and_a_line_shorter_than_the_margin_is_empty() {
    let output = docstring("def f():\n    \"\"\"Summary.\n  \n        Quoted.\n\n    \"\"\"\n", Style::Sphinx);
    assert_eq!(shown(&output), [p("Summary."), p("Quoted.")]);
}

// Python decodes the escapes and joins the parts of a literal.
// The expected texts derive from the values that `ast.parse` of Python 3.15.2 produces for the same sources.
#[test]
fn the_reader_reads_the_value_of_the_string_and_not_its_text() {
    let cases = [
        // The value is `A \ and <line feed> here.`, so the backslash is the escape of reStructuredText.
        ("def f():\n    \"\"\"A \\\\ and \\n here.\"\"\"\n", "A {\\ }and|here."),
        ("def f():\n    \"\"\"a tab.\\tThen\"\"\"\n", "a tab.\tThen"),
        ("def f():\n    \"\"\"join it.\\\n This line\"\"\"\n", "join it. This line"),
        ("def f():\n    \"\"\"the \\N{BULLET} list\"\"\"\n", "the \u{2022} list"),
        (
            "(\"This docstring is split in two parts. \"\n \"Python joins them into one string.\")\n",
            "This docstring is split in two parts. Python joins them into one string.",
        ),
        ("def f():\n    \"\"\"\\x41\\101\\u0042\\U00000043 \\d \\\\ \\' \\\"\"\"\"\n", "AABC {\\}d {\\ }' \""),
    ];
    for (source, expected) in cases {
        let output = docstring(source, Style::Sphinx);
        assert_eq!(render(&output.blocks[0], true), expected, "{source:?}");
    }
}

#[test]
fn a_raw_string_retains_its_backslashes() {
    let output = docstring("def f():\n    r\"\"\"a\\tb \\N{BULLET}\"\"\"\n", Style::Sphinx);
    assert_eq!(render(&output.blocks[0], true), "a{\\}tb {\\}N{BULLET}");
}

#[test]
fn a_raw_part_retains_its_backslashes_beside_non_raw_parts() {
    let output = docstring("(\"a\\tb \" r\"c\\td\" \"e\\tf\")\n", Style::Sphinx);
    // The value is `a<tab>b c\td` and `e<tab>f`, and the backslash of the raw part escapes `t` for reStructuredText.
    assert_eq!(render(&output.blocks[0], true), "a\tb c{\\}tde\tf");
}

#[test]
fn a_decoded_character_uses_the_place_of_its_escape() {
    let output = docstring("def f():\n    \"\"\"the \\N{BULLET} list\\\n joined\"\"\"\n", Style::Sphinx);
    let run = &output.blocks[0].runs[0];
    let bullet_offset = run.text.find('\u{2022}').unwrap_or(0);
    assert_eq!(run.places[bullet_offset].map(|place| (place.line.get(), place.offset.get())), Some((2, 11)));
    let list_offset = run.text.find(" list").unwrap_or(0);
    assert_eq!(run.places[list_offset].map(|place| (place.line.get(), place.offset.get())), Some((2, 21)));
    let joined_offset = run.text.find("joined").unwrap_or(0);
    assert_eq!(run.places[joined_offset].map(|place| (place.line.get(), place.offset.get())), Some((3, 1)));
}

#[test]
fn an_escaped_tab_expands_like_a_source_tab() {
    let escape_output = docstring("def f():\n    \"\"\"ab\\tcd\"\"\"\n", Style::Sphinx);
    let source_output = docstring("def f():\n    \"\"\"ab\tcd\"\"\"\n", Style::Sphinx);
    assert_eq!(render(&escape_output.blocks[0], false), "ab\tcd");
    assert_eq!(render(&source_output.blocks[0], false), "ab\tcd");
    // The tab of the escape is at the backslash.
    let place = escape_output.blocks[0].runs[0].places[2];
    assert_eq!(place.map(|place| (place.line.get(), place.offset.get())), Some((2, 9)));
}

#[test]
fn an_escaped_line_break_starts_a_new_line() {
    // The value has a line feed, so the text continues in a new line, and the margin is that of the later lines.
    let output = docstring("def f():\n    \"\"\"One\\n    Two\\n\\n    Three\"\"\"\n", Style::Sphinx);
    assert_eq!(shown(&output), [p("One|Two"), p("Three")]);
    let max_offset =
        output.blocks[0].runs.iter().flat_map(|run| run.places.iter().flatten()).map(|place| place.offset.get()).max();
    assert_eq!(max_offset, Some(18));
}

#[test]
fn a_docstring_of_a_variable_reads_the_value_too() {
    for style in [Style::Sphinx, Style::Google] {
        let output = docstring("x = 1\n\"\"\"the \\N{BULLET} list\\tof it\"\"\"\n", style);
        assert_eq!(render(&output.blocks[0], false), "the \u{2022} list\tof it", "{style:?}");
    }
}

// `prepare_docstring` splits the value with `str.splitlines`.
#[test]
fn the_value_splits_at_each_line_end_of_python() {
    // A form feed, a vertical tab and a `\r` alone each end a line, and `\r\n` is one line end.
    let output = docstring("def f():\n    \"\"\"one\\x0ctwo\\x0bthree\\r\\nfour\\rfive\"\"\"\n", Style::Sphinx);
    assert_eq!(render(&output.blocks[0], false), "one|two|three|four|five");
}

// The parser of docutils 0.23.1 links the URLs of `Inliner.implicit_inline`, so the reader produces them as code and
// the unit step masks none.
// `www.` is not a scheme there, so it stays prose.
#[test]
fn a_bare_url_is_code_where_docutils_links_it_and_the_unit_step_masks_none() {
    for style in [Style::Sphinx, Style::Google, Style::Numpy] {
        let output =
            docstring("def f():\n    \"\"\"See ssh://git@host.org/p and www.example.org/q now.\"\"\"\n", style);
        assert!(output.links_bare_urls, "{style:?}");
        assert_eq!(shown(&output), [p("See `ssh://git@host.org/p` and www.example.org/q now.")], "{style:?}");
    }
}

// The default role of docutils is `title-reference`, whose text is words.
// Napoleon converts the Google style into reStructuredText.
// The style guide of numpydoc instructs the author to enclose a name in single backquotes, so a name is code there.
#[test]
fn text_in_one_pair_of_backquotes_is_words_in_the_sphinx_and_google_styles_and_a_name_in_the_numpy_style() {
    let source = "def f():\n    \"\"\"Takes `title` and :kbd:`key` and ``literal`` and :emphasis:`words`.\"\"\"\n";
    for style in [Style::Sphinx, Style::Google] {
        assert_eq!(
            shown(&docstring(source, style)),
            [p("Takes title and `key` and `literal` and words.")],
            "{style:?}"
        );
    }
    assert_eq!(shown(&docstring(source, Style::Numpy)), [p("Takes `title` and `key` and `literal` and words.")]);
}

// A project that sets `default_role` in `conf.py` sets it for every docstring, whatever its style.
#[test]
fn the_declared_default_role_applies_to_each_style_of_docstring() {
    let source = "def f():\n    \"\"\"Takes `name` and `Title <target>` and ``literal``.\"\"\"\n";
    for style in [Style::Sphinx, Style::Google, Style::Numpy] {
        let read_as = |role: &str| {
            let comments = crate::parse::comments_of("a.py", source).unwrap_or_default();
            let comment = comments.iter().find(|comment| comment.kind == crate::parse::extract::CommentKind::Doc);
            let file: Vec<&str> = source.lines().collect();
            comment.map(|comment| shown(&read(comment, style, &file, Some(role)))).unwrap_or_default()
        };
        assert_eq!(read_as("code"), [p("Takes `name` and `Title <target>` and `literal`.")], "{style:?}");
        assert_eq!(read_as("emphasis"), [p("Takes name and Title <target> and `literal`.")], "{style:?}");
        assert_eq!(read_as("autolink"), [p("Takes `name` and Title and `literal`.")], "{style:?}");
    }
}

#[test]
fn a_docstring_has_info_fields_and_a_file_has_none() {
    let output = docstring(
        "def f():\n    \"\"\"Summary.\n\n    :param x: The x.\n    :type x: int\n    \"\"\"\n",
        Style::Sphinx,
    );
    assert_eq!(shown(&output), [p("Summary."), p("The x.")]);
}

/// Returns the blocks of `text` as the docstring of a function, read in the style `style`.
fn doc(text: &str, style: Style) -> Vec<(Scope, String)> {
    shown(&docstring(&wrap(text), style))
}

/// Returns a Python function whose docstring contains `text`, with the first line after the quotation marks.
fn wrap(text: &str) -> String {
    let mut source = String::from("def f():\n    \"\"\"");
    for (index, line) in text.lines().enumerate() {
        if index > 0 {
            source.push('\n');
            if !line.is_empty() {
                source.push_str("    ");
            }
        }
        source.push_str(line);
    }
    source.push_str("\n    \"\"\"\n");
    source
}

#[test]
fn a_google_field_produces_its_description_as_prose_and_its_name_and_type_are_markup() {
    let text = "Fetch a page.\n\nArgs:\n    url (str): The address.\n    retries: How many times\n        to retry.\n    flag\n\nReturns:\n    bytes: The body.\n    More text.\n";
    assert_eq!(
        doc(text, Style::Google),
        [p("Fetch a page."), p("The address."), p("How many times|to retry."), p("The body.|More text.")]
    );
}

#[test]
fn the_other_google_sections_of_fields_produce_their_descriptions() {
    let text = "Summary.\n\nOther Parameters:\n    a: Other a.\n\nKeyword Args:\n    k (int): Kw.\n\nAttributes:\n    attr: An attribute.\n\nMethods:\n    run(): Runs it.\n\nWarns:\n    UserWarning: When odd.\n\nRaises:\n    ValueError: When bad,\n        really bad.\n\nYields:\n    int: Each value.\n";
    assert_eq!(
        doc(text, Style::Google),
        [
            p("Summary."),
            p("Other a."),
            p("Kw."),
            p("An attribute."),
            p("Runs it."),
            p("When odd."),
            p("When bad,|really bad."),
            p("Each value.")
        ]
    );
}

// The text before the first colon of Returns is the type, as napoleon reads it.
#[test]
fn the_text_before_the_first_colon_of_a_returns_section_is_its_type() {
    let text = "Summary.\n\nReturns:\n    The result. Note: be careful\n\nRaises:\n    :class:`a:b`: Role colon.\n    Plain: Text.\n";
    assert_eq!(doc(text, Style::Google), [p("Summary."), p("be careful"), p("Role colon."), p("Text.")]);
    assert_eq!(
        doc("Summary.\n\nReturns:\n    The whole text.\n", Style::Google),
        [p("Summary."), p("The whole text.")]
    );
}

#[test]
fn the_body_of_an_admonition_section_is_prose() {
    let text = "Summary.\n\nNote:\n    One line note.\n\nWarning:\n    First para.\n\n    Second para.\n\nSee Also:\n    other_function: Does it.\n\nTodo:\n    * one\n    * two\n";
    assert_eq!(
        doc(text, Style::Google),
        [
            p("Summary."),
            p("One line note."),
            p("First para."),
            p("Second para."),
            p("other_function: Does it."),
            item("one"),
            item("two")
        ]
    );
}

// The word of a rubric header is markup, as the word of every other header is.
// The heading that `_parse_generic_section` writes is the rendering of napoleon.
#[test]
fn the_header_of_a_rubric_section_is_markup_and_its_body_is_prose() {
    let text = "Summary.\n\nExample:\n    Run it twice.\n\n    Then again.\n\nNotes:\n    A note body.\n\nReferences:\n    A reference.\n";
    assert_eq!(
        doc(text, Style::Google),
        [p("Summary."), p("Run it twice."), p("Then again."), p("A note body."), p("A reference.")]
    );
    assert_eq!(doc("Summary.\n\nEXAMPLES:\n    Body.\n", Style::Google), [p("Summary."), p("Body.")]);
}

#[test]
fn a_description_contains_lists_literal_blocks_and_doctests() {
    let text = "Summary.\n\nArgs:\n    x: Intro:\n\n        - item one\n        - item two\n\n    y: Literal::\n\n        code here\n\n    z: Text.\n\n        >>> doctest\n        1\n\n        Another para.\n";
    let output = docstring(&wrap(text), Style::Google);
    assert_eq!(
        shown(&output),
        [p("Summary."), p("Intro:"), item("item one"), item("item two"), p("Literal:"), p("Text."), p("Another para.")]
    );
    assert_eq!(output.skips.keys().map(|line_number| line_number.get()).collect::<Vec<_>>(), [12, 16, 17]);
}

// `_consume_field` of `GoogleDocstring` reads each description as a docstring of its own (`docstring.py`, line 481).
#[test]
fn a_description_can_contain_a_section() {
    let text = "Summary.\n\nArgs:\n    x: Item:\n\n        Returns:\n            int: Inner.\n";
    assert_eq!(doc(text, Style::Google), [p("Summary."), p("Item:"), p("Inner.")]);
}

#[test]
fn the_text_outside_the_sections_follows_the_rules_of_the_sphinx_style() {
    let text = "Summary.\n\nMore text that is no section:\n\n    indented text\n\nTitle\n=====\n\nBody.\n";
    assert_eq!(
        doc(text, Style::Google),
        [p("Summary."), p("More text that is no section:"), block_quote("indented text"), head(1, "Title"), p("Body.")]
    );
}

#[test]
fn a_google_header_needs_its_exact_name_a_deeper_next_line_and_no_indent() {
    assert_eq!(doc("Summary.\n\nCustom:\n    text here\n", Style::Google), [p("Summary."), p("text here")]);
    assert_eq!(doc("Summary.\n\nArgs:\nx: not deeper\n", Style::Google), [p("Summary."), p("Args:|x: not deeper")]);
    let indented = "Summary.\n\nBase text.\n\n    Args:\n        x: indented header\n";
    assert_eq!(doc(indented, Style::Google), [p("Summary."), p("Base text."), block_quote("x: indented header")]);
}

#[test]
fn a_numpy_field_produces_its_description_as_prose_and_its_header_and_underline_are_markup() {
    let text = "Fetch a page.\n\nParameters\n----------\nurl : str\n    The address.\nretries : int, optional\n    How many times\n    to retry.\nflag\n\nReturns\n-------\nbytes\n    The body.\n";
    assert_eq!(
        doc(text, Style::Numpy),
        [p("Fetch a page."), p("The address."), p("How many times|to retry."), p("The body.")]
    );
}

#[test]
fn only_a_directive_of_tersely_at_the_indent_of_the_fields_is_no_field() {
    let text =
        "Summary.\n\nArgs:\n    a: The name.\n    .. tersely-on\n    b: The size.\n    .. note: It is a field.\n";
    assert_eq!(doc(text, Style::Google), [p("Summary."), p("The name."), p("The size."), p("It is a field.")]);
}

#[test]
fn a_directive_of_tersely_does_not_change_the_fields_around_it() {
    let below_name = "Summary.\n\nArgs:\n    a:\n    .. tersely-on\n        The name.\n    b: The size.\n";
    assert_eq!(doc(below_name, Style::Google), [p("Summary."), p("The name."), p("The size.")]);
    let between_blank_lines =
        "Summary.\n\nParameters\n----------\na : int\n    The name.\n\n.. tersely-on\n\nb : int\n    The size.\n";
    assert_eq!(doc(between_blank_lines, Style::Numpy), [p("Summary."), p("The name."), p("The size.")]);
    let before_blank_line = "Summary.\n\nArgs:\n    .. tersely-on\n\n    a: The name.\n    b: The size.\n";
    assert_eq!(doc(before_blank_line, Style::Google), [p("Summary."), p("The name."), p("The size.")]);
}

#[test]
fn the_other_numpy_sections_produce_their_descriptions() {
    let text = "Summary.\n\nOther Parameters\n----------------\na : int\n    Other a.\n\nAttributes\n----------\nattr : int\n    An attribute.\n\nRaises\n------\nValueError\n    When bad.\n\nYields\n------\nint\n    Each value.\n";
    assert_eq!(
        doc(text, Style::Numpy),
        [p("Summary."), p("Other a."), p("An attribute."), p("When bad."), p("Each value.")]
    );
}

#[test]
fn a_numpy_rubric_header_and_its_underline_are_markup() {
    let text = "Summary.\n\nNotes\n-----\nA note body.\n\nExamples\n--------\n>>> x = 1\n\nText after.\n";
    assert_eq!(doc(text, Style::Numpy), [p("Summary."), p("A note body."), p("Text after.")]);
}

#[test]
fn the_names_of_a_numpy_see_also_item_are_markup_and_its_description_is_prose() {
    let text = "Summary.\n\nSee Also\n--------\nfunc_a : Does a.\n    More a.\nfunc_b, func_c\n";
    // Napoleon joins the lines of the description with a space (`' '.join(desc)`), so the paragraph has no break.
    assert_eq!(doc(text, Style::Numpy), [p("Summary."), p("Does a. More a.")]);
    // A run of Sphinx 9.2.0 produces one line `A *phrase across lines*.`, so the emphasis spans the line end.
    let phrase = "Summary.\n\nSee Also\n--------\nf : A *phrase\n    across lines*.\n";
    assert_eq!(doc(phrase, Style::Numpy), [p("Summary."), p("A phrase across lines.")]);
    // If a line contains no name, the body is an admonition, whose text is prose.
    assert_eq!(
        doc("Summary.\n\nSee Also\n--------\n!!! not an item\n", Style::Numpy),
        [p("Summary."), p("!!! not an item")]
    );
}

#[test]
fn an_index_line_of_the_numpy_style_is_markup() {
    assert_eq!(
        doc("Summary.\n\n.. index:: single: word\n\nParameters\n----------\nx : int\n    The x.\n", Style::Numpy),
        [p("Summary."), p("The x.")]
    );
}

#[test]
fn a_numpy_section_ends_at_two_blank_lines() {
    let text = "Summary.\n\nParameters\n----------\nx : int\n    The x.\n\n\nTrailing text after two blank lines.\n";
    assert_eq!(doc(text, Style::Numpy), [p("Summary."), p("The x."), p("Trailing text after two blank lines.")]);
}

// This test covers the setting `[doc-formats] python`.
#[test]
fn each_value_of_the_setting_names_its_own_style() {
    let styles: Vec<Option<Style>> = Style::NAMES.iter().map(|name| Style::named(name)).collect();
    let expected = [
        Style::Google,
        Style::Numpy,
        Style::Sphinx,
        Style::MkdocstringsGoogle,
        Style::MkdocstringsNumpy,
        Style::MkdocstringsSphinx,
    ];
    assert_eq!(styles, expected.map(Some));
    assert_eq!(Style::named("Google"), None);
}

#[test]
fn the_sphinx_style_reads_no_section_and_each_style_reads_its_own_headers() {
    let text = "Summary.\n\nArgs:\n    x: Not a section.\n\n:param x: A field.\n";
    assert_eq!(doc(text, Style::Sphinx), [p("Summary."), p("x: Not a section."), p("A field.")]);
    assert_eq!(doc(text, Style::Google), [p("Summary."), p("Not a section."), p("A field.")]);
    assert_eq!(doc(text, Style::Numpy), [p("Summary."), p("x: Not a section."), p("A field.")]);
    let numpy = "Summary.\n\nParameters\n----------\nx : int\n    The x.\n";
    assert_eq!(doc(numpy, Style::Google), [p("Summary."), head(1, "Parameters"), p("The x.")]);
}

#[test]
fn a_description_retains_the_source_places() {
    let output = docstring(&wrap("Summary.\n\nArgs:\n    x (int): The x\n        and more.\n"), Style::Google);
    let block = &output.blocks[1];
    let places: Vec<(usize, usize)> =
        block.runs[0].places.iter().flatten().map(|place| (place.line.get(), place.offset.get())).collect();
    assert_eq!(places.first(), Some(&(5, 17)));
    assert_eq!(block.runs.iter().map(|run| run.text.as_str()).collect::<Vec<_>>(), ["The x", "\n", "and more."]);
}

/// Returns the blocks of the first doc comment of the Python source `source`.
fn doc_comment(source: &str) -> ReaderOutput {
    docstring(source, Style::Google)
}

#[test]
fn a_hash_colon_comment_loses_its_marker_and_one_space_and_each_byte_retains_its_place() {
    let output = doc_comment("#: Before *y*.\n#:\n#:Indented.\n#:\n#:  Quoted.\ny = 2\n");
    assert_eq!(shown(&output), [p("Before y."), p("Indented."), block_quote("Quoted.")]);
    let place = output.blocks[0].runs[0].places[0];
    assert_eq!(place.map(|place| (place.line.get(), place.offset.get())), Some((1, 3)));
    let after_output = doc_comment("z = 3  #: After z.\n");
    assert_eq!(shown(&after_output), [p("After z.")]);
}

// `_collect_doc_comment` of Sphinx 9.2.0 passes the run of `#:` lines before a variable to `dedent_docstring`.
// The first line loses its whitespace, and the later lines lose the margin that they share.
// A run of Sphinx 9.2.0 on `#: First::`, `#:`, `#:     code` produces `First::`, an empty line and `code`.
#[test]
fn a_hash_colon_run_before_a_variable_loses_its_margin_as_a_docstring_does() {
    let output = docstring("#: First::\n#:\n#:     code\n#:     more\nx = 1\n", Style::Sphinx);
    assert_eq!(shown(&output), [p("First:"), p("code|more")]);
    let output = docstring("#:   Lead.\n#:\n#:     Quoted.\n#:   Margin.\nx = 1\n", Style::Sphinx);
    assert_eq!(shown(&output), [p("Lead."), block_quote("Quoted."), p("Margin.")]);
}

// Only `comment_re` applies to a `#:` comment after the code of a variable, so the indent of the comment stays.
#[test]
fn a_hash_colon_comment_after_a_variable_retains_its_indent() {
    let output = docstring("x = 1  #:   Quoted.\n", Style::Sphinx);
    assert_eq!(shown(&output), [block_quote("Quoted.")]);
}

#[test]
fn an_attribute_docstring_and_an_additional_docstring_are_docstrings() {
    let output = doc_comment("x = 1\n\"\"\"Attribute of x.\"\"\"\n");
    assert_eq!(shown(&output), [p("Attribute of x.")]);
}

// `_parse_attribute_docstring` of Sphinx 9.2.0 reads the docstring of a variable.
// There, the text before the first colon of the first line of the docstring is the type.
// Runs of napoleon 9.2.0 on `int: The count.` and `Note: this is the count.` produce `:type: int` and `:type: Note`.
#[test]
fn the_type_before_the_first_colon_of_a_variable_docstring_is_markup() {
    for style in [Style::Google, Style::Numpy] {
        let string = docstring("x = 1\n\"\"\"int: The count.\n\n    More text.\n\"\"\"\n", style);
        assert_eq!(shown(&string), [p("The count."), p("More text.")], "{style:?}");
        let note = docstring("x = 1\n\"\"\"Note: this is the count.\"\"\"\n", style);
        assert_eq!(shown(&note), [p("this is the count.")], "{style:?}");
        let comment = docstring("x = 1  #: int: The count.\n", style);
        assert_eq!(shown(&comment), [p("The count.")], "{style:?}");
        let before = docstring("#: int: The count.\n#: More.\nx = 1\n", style);
        assert_eq!(shown(&before), [p("The count.|More.")], "{style:?}");
    }
    let plain = docstring("x = 1\n\"\"\"The count of things.\"\"\"\n", Style::Google);
    assert_eq!(shown(&plain), [p("The count of things.")]);
    let trailing = docstring("x = 1\n\"\"\"The count:\"\"\"\n", Style::Google);
    assert_eq!(shown(&trailing), [p("The count:")]);
    // The Sphinx style reads no napoleon part, and a docstring of a function has no type.
    let sphinx = docstring("x = 1\n\"\"\"int: The count.\"\"\"\n", Style::Sphinx);
    assert_eq!(shown(&sphinx), [p("int: The count.")]);
    let function = docstring("def f():\n    \"\"\"Note: a function.\"\"\"\n", Style::Google);
    assert_eq!(shown(&function), [p("Note: a function.")]);
}

// `dedent_docstring` (`inspect.cleandoc`) splits a value at `\n` and removes the margin.
// `ModuleAnalyzer.analyze` splits the result with `splitlines` afterwards.
// `prepare_docstring` splits with `splitlines` first.
// A run of `ModuleAnalyzer` on `x = 1` and the string `"First\\x0c   indented\n   C line."` produces the lines `First`,
// `   indented` and `C line.`.
// For that string, `prepare_docstring` produces `First`, `indented` and `    C line.`.
#[test]
fn a_string_after_an_assignment_splits_at_a_form_feed_after_its_margin_is_out() {
    let after = docstring("x = 1\n\"\"\"First\\x0c   indented\n   C line.\"\"\"\n", Style::Sphinx);
    assert_eq!(shown(&after), [p("indented"), p("C line.")]);
    let function = docstring("def f():\n    \"\"\"First\\x0c   indented\n       C line.\"\"\"\n", Style::Sphinx);
    assert_eq!(shown(&function), [p("First|indented"), block_quote("C line.")]);
    // A `\r\n` in the value is one boundary, and a `\r` alone is one.
    let crlf = docstring("x = 1\n\"\"\"One\\r\\nTwo\\rThree\"\"\"\n", Style::Sphinx);
    assert_eq!(shown(&crlf), [p("One|Two|Three")]);
}

#[test]
fn a_carriage_return_resets_the_tab_column_in_assigned_and_griffe_docstrings() {
    // Python `inspect.cleandoc` expands tabs before splitting on `\n`, so `\r` resets the tab column to 0.
    let assigned = docstring("x = 1\n\"\"\"First\n  a\\r\\tOne.\n          Two.\"\"\"\n", Style::Sphinx);
    assert_eq!(shown(&assigned), [p("First|a"), block_quote("One.|Two.")]);
    let source = "def f():\n    \"\"\"First\n      a\\r\\tOne.\n      Two.\"\"\"\n";
    let comments = crate::parse::comments_of("a.py", source).unwrap_or_default();
    let lines: Vec<String> = comments
        .iter()
        .find(|comment| comment.kind == crate::parse::extract::CommentKind::Doc)
        .map(|comment| griffe_lines(comment).into_iter().map(|line| line.text).collect())
        .unwrap_or_default();
    assert_eq!(lines, ["First", "a\r        One.", "Two."]);
}

// `filter` of `sphinx/pycode/parser.py` (Sphinx 9.2.0) converts each form feed of the source into a space.
// It does so before Sphinx reads the file.
// So a form feed that the source contains as a character is not a line boundary in a string after an assignment.
// A run of `ModuleAnalyzer` on `x = 1` and a string produces the lines `First    indented` and `C line.`.
// The string contains `First`, a form feed, `   indented`, a line feed and `   C line.`.
// The form feed of an escape is not part of the source text, so it stays a boundary.
#[test]
fn a_form_feed_in_the_source_of_a_string_after_an_assignment_is_no_line_boundary() {
    let literal = docstring("x = 1\n\"\"\"First\u{c}   indented\n   C line.\"\"\"\n", Style::Sphinx);
    assert_eq!(shown(&literal), [p("First\u{c}   indented|C line.")]);
    let escape = docstring("x = 1\n\"\"\"First\\x0c   indented\n   C line.\"\"\"\n", Style::Sphinx);
    assert_eq!(shown(&escape), [p("indented"), p("C line.")]);
    // The docstring of a function retains the boundary, because autodoc reads its value from the module.
    let function = docstring("def f():\n    \"\"\"First\u{c}   indented\n       C line.\"\"\"\n", Style::Sphinx);
    assert_eq!(shown(&function), [p("First|indented"), block_quote("C line.")]);
}

// autodoc 9.2.0 passes the docstring of a property of a class to napoleon with `what` set to `property`.
// Then the text before the first colon is the type.
// A run of napoleon on `int: A property docstring.` with `what='property'` produces `:type: int`.
#[test]
fn the_docstring_of_a_property_of_a_class_is_the_docstring_of_a_variable() {
    for decorator in
        ["property", "functools.cached_property", "cached_property", "abc.abstractproperty", "value.getter"]
    {
        let source = format!("class C:\n    @{decorator}\n    def prop(self):\n        \"\"\"int: A property.\"\"\"\n");
        for style in [Style::Google, Style::Numpy] {
            assert_eq!(shown(&docstring(&source, style)), [p("A property.")], "{decorator} {style:?}");
        }
        assert_eq!(shown(&docstring(&source, Style::Sphinx)), [p("int: A property.")], "{decorator}");
    }
    let stacked =
        "class C:\n    @abc.abstractmethod\n    @property\n    def p(self):\n        \"\"\"int: Alpha beta.\"\"\"\n";
    assert_eq!(shown(&docstring(stacked, Style::Google)), [p("Alpha beta.")]);
    // A method, a setter, a property outside a class and an alias are not properties by name.
    for source in [
        "class C:\n    def m(self):\n        \"\"\"int: A method.\"\"\"\n",
        "class C:\n    @value.setter\n    def m(self, v):\n        \"\"\"int: A setter.\"\"\"\n",
        "@property\ndef f(self):\n    \"\"\"int: Outside a class.\"\"\"\n",
        "class C:\n    @prop\n    def m(self):\n        \"\"\"int: An alias.\"\"\"\n",
    ] {
        let output = docstring(source, Style::Google);
        assert_eq!(shown(&output).len(), 1, "{source}");
        assert!(shown(&output)[0].1.contains("int:"), "{source}");
    }
}

#[test]
fn every_character_of_python_whitespace_counts_in_the_indent_of_a_line() {
    // A no-break space counts as an indent of 1 character, which `str.isspace` allows.
    let output = docstring(
        "def f():\n    \"\"\"Summary.\n\n    \u{a0}\u{a0}Quoted.\n    \u{a0}\u{a0}Again.\n    \"\"\"\n",
        Style::Sphinx,
    );
    assert_eq!(shown(&output), [p("Summary."), p("Quoted.|Again.")]);
}

#[test]
fn the_names_of_the_info_fields_decide_which_bodies_are_prose() {
    let prose = [
        "param",
        "parameter",
        "arg",
        "argument",
        "keyword",
        "kwarg",
        "kwparam",
        "var",
        "ivar",
        "cvar",
        "raises",
        "raise",
        "exception",
        "except",
        "returns",
        "return",
        "other",
    ];
    for name in prose {
        let output =
            docstring(&format!("def f():\n    \"\"\"Summary.\n\n    :{name} x: Body.\n    \"\"\"\n"), Style::Sphinx);
        assert_eq!(shown(&output), [p("Summary."), p("Body.")], "{name}");
    }
    for name in ["type", "paramtype", "vartype", "rtype", "meta"] {
        let output =
            docstring(&format!("def f():\n    \"\"\"Summary.\n\n    :{name} x: Body.\n    \"\"\"\n"), Style::Sphinx);
        assert_eq!(shown(&output), [p("Summary.")], "{name}");
    }
}

// `_parse_admonition` does not read the body as a docstring (`sphinx/ext/napoleon/docstring.py`, line 863).
#[test]
fn the_body_of_an_admonition_and_of_a_rubric_section_contains_no_section_of_napoleon() {
    let text = "Summary.\n\nNote:\n    Intro.\n\n    Args:\n        x: Not a field.\n\nExample:\n    Text.\n\n    Returns:\n        int: Not a section.\n";
    assert_eq!(
        doc(text, Style::Google),
        [p("Summary."), p("Intro."), p("x: Not a field."), p("Text."), p("int: Not a section.")]
    );
}

// `_consume_returns_section` of Sphinx 9.2.0 passes the lines after the type to the field as they are.
// A run of napoleon writes `:returns:     The value.`, and docutils reads that text as a paragraph of the field.
#[test]
fn a_returns_section_with_the_description_below_the_type_produces_a_paragraph() {
    let text = "Summary.\n\nReturns:\n    int:\n        The value.\n\nTail.\n";
    assert_eq!(doc(text, Style::Google), [p("Summary."), p("The value."), p("Tail.")]);
}

// `_parse_raises_section` and `_parse_methods_section` of Sphinx 9.2.0 do not call `_fix_field_desc`.
// Every other section of fields reaches `_fix_field_desc` through `_format_field` or `_format_docutils_params`.
// So the line after `::` at the indent of the description is a paragraph there, and a literal block elsewhere.
#[test]
fn raises_and_methods_do_not_move_the_block_after_a_double_colon() {
    let field = |section: &str, entry: &str| {
        let text = format!("Summary.\n\n{section}:\n    {entry}: bad, e.g.::\n\n        code line\n");
        doc(&text, Style::Google)
    };
    assert_eq!(field("Raises", "ValueError"), [p("Summary."), p("bad, e.g.:"), p("code line")]);
    assert_eq!(field("Methods", "run"), [p("Summary."), p("bad, e.g.:"), p("code line")]);
    for section in ["Args", "Warns", "Attributes", "Keyword Args"] {
        assert_eq!(field(section, "x"), [p("Summary."), p("bad, e.g.:")], "{section}");
    }
    assert_eq!(
        doc("Summary.\n\nReturns:\n    bool: bad, e.g.::\n\n        code line\n", Style::Google),
        [p("Summary."), p("bad, e.g.:")]
    );
    let numpy = |section: &str| format!("Summary.\n\n{section}\n------\nx\n    bad, e.g.::\n\n    code line\n");
    assert_eq!(doc(&numpy("Raises"), Style::Numpy), [p("Summary."), p("bad, e.g.:"), p("code line")]);
    assert_eq!(doc(&numpy("Parameters"), Style::Numpy), [p("Summary."), p("bad, e.g.:")]);
}

// `_parse_receives_section` of Sphinx 9.2.0 reads `Receive` and `Receives` like the other sections of fields.
#[test]
fn a_receives_section_produces_its_description_and_not_its_name_and_type() {
    for header in ["Receives", "Receive"] {
        let text = format!("Summary.\n\n{header}:\n    value (int): The value sent.\n");
        assert_eq!(doc(&text, Style::Google), [p("Summary."), p("The value sent.")], "{header}");
    }
}

// A docstring that nests more than 100 levels (`nesting::MAX_LEVELS`) produces no block.
// It reports a finding at the opener of the level past the limit, in the column of the Python file.
#[test]
fn a_docstring_that_nests_more_than_100_levels_reports_a_finding_at_the_opener() {
    let source = |levels: usize| format!("def f():\n    \"\"\"{}Body.\"\"\"\n", ".. note:: ".repeat(levels));
    for style in [Style::Sphinx, Style::Google, Style::Numpy] {
        let output = docstring(&source(100), style);
        assert!(output.findings.is_empty() && !output.blocks.is_empty(), "{style:?}");
        for levels in [101, 10_000] {
            let output = docstring(&source(levels), style);
            assert!(output.blocks.is_empty(), "{style:?} {levels}");
            assert_eq!(output.findings.len(), 1, "{style:?} {levels}");
            let finding = &output.findings[0];
            assert_eq!(finding.rule_id, "nesting-depth");
            // Four spaces, the quotation marks and 100 openers of 10 columns precede the opener of the 101st level.
            assert_eq!((finding.line.get(), finding.column.get()), (2, 4 + 3 + 1000 + 1), "{style:?} {levels}");
        }
    }
}

#[test]
fn a_docstring_of_mkdocstrings_that_nests_more_than_100_levels_reports_a_finding_at_the_opener() {
    for style in [Style::MkdocstringsGoogle, Style::MkdocstringsNumpy, Style::MkdocstringsSphinx] {
        // Four spaces and the quotation marks precede the first opener.
        for (opener, levels) in [("> ", 101), ("> ", 10_000), ("1. ", 101), ("<ul>", 101)] {
            let source = |levels: usize| format!("def f():\n    \"\"\"{}Body.\"\"\"\n", opener.repeat(levels));
            let output = docstring(&source(100), style);
            assert!(output.findings.is_empty() && !output.blocks.is_empty(), "{style:?} {opener}");
            let output = docstring(&source(levels), style);
            assert!(output.blocks.is_empty(), "{style:?} {opener} {levels}");
            let positions: Vec<(usize, usize)> =
                output.findings.iter().map(|finding| (finding.line.get(), finding.column.get())).collect();
            assert_eq!(positions, [(2, 4 + 3 + 100 * opener.len() + 1)], "{style:?} {opener} {levels}");
        }
    }
}

// A description of the Google style that contains a section contains descriptions again, and each one is a level.
#[test]
fn a_google_docstring_that_nests_sections_in_descriptions_reports_a_finding_past_100_levels() {
    let source = |levels: usize| {
        let mut text = String::from("def f():\n    \"\"\"Summary.\n\n");
        for level in 0..levels {
            let indent = " ".repeat(4 + 8 * level);
            text.extend([&indent, "Args:\n", &indent, "    a:\n"]);
        }
        text.extend([&" ".repeat(12 + 8 * levels), "Body.\n    \"\"\"\n"]);
        text
    };
    let output = docstring(&source(30), Style::Google);
    assert!(output.findings.is_empty() && !output.blocks.is_empty());
    for levels in [150, 250] {
        let output = docstring(&source(levels), Style::Google);
        assert!(output.blocks.is_empty(), "{levels}");
        assert_eq!(output.findings.len(), 1, "{levels}");
    }
}
