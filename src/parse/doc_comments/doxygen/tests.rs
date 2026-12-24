// SPDX-License-Identifier: MIT
use super::*;
use crate::parse::comments_of;
use crate::parse::extract::CommentKind;
use crate::text::position::{ByteInLine, LineNumber};

fn first_comment_output(source: &str) -> ReaderOutput {
    read(&comments_of("a.hpp", source).unwrap_or_default().remove(0), &ProjectTags::default())
}

/// Returns the scope and the text of each block of the doc comments of the C++ source `source`, with `aliases`.
/// Code is in backticks, markup is removed, and a break is `|`.
fn read_with(source: &str, aliases: &ProjectTags) -> Vec<(Scope, String)> {
    let comments = comments_of("a.hpp", source).unwrap_or_default();
    let mut blocks = Vec::new();
    for comment in comments.iter().filter(|comment| comment.kind == CommentKind::Doc) {
        for block in read(comment, aliases).blocks {
            let mut text = String::new();
            for run in &block.runs {
                match run.kind {
                    Kind::Prose => text.push_str(&run.text),
                    Kind::Masked => {
                        text.push('`');
                        text.push_str(&run.text);
                        text.push('`');
                    }
                    Kind::Dropped => {}
                    Kind::Break(_) => text.push('|'),
                }
            }
            blocks.push((block.scope, text.trim_matches([' ', '|']).to_string()));
        }
    }
    blocks
}

fn read_all(text: &str) -> Vec<(Scope, String)> {
    read_with(text, &ProjectTags::default())
}

fn paragraph(text: &str) -> (Scope, String) {
    (Scope::Paragraph, text.to_string())
}

#[test]
fn a_verbatim_body_is_code() {
    let text = "/**\n *  Text.\n *  @code\n *  x();\n *  @endcode\n */\nint f();\n";
    let comment = comments_of("a.hpp", text).unwrap_or_default().remove(0);
    let output = read(&comment, &ProjectTags::default());
    assert_eq!(
        output.skips,
        BTreeMap::from([
            (LineNumber::new(3), Skip::Code),
            (LineNumber::new(4), Skip::Code),
            (LineNumber::new(5), Skip::Code),
        ])
    );
    assert_eq!(read_all(text), [paragraph("Text.")]);
}

#[test]
fn the_paragraph_of_a_block_command_is_prose_and_its_arguments_and_a_value_are_not() {
    let text = "/**\n * Returns the \\c size of the buffer.\n *\n * @param[in] buf the buffer to read.\n * @return the size.\n * @version 1.2\n */\nint f(char *buf);\n";
    assert_eq!(
        read_all(text),
        [paragraph("Returns the `size` of the buffer."), paragraph("the buffer to read."), paragraph("the size.")]
    );
    assert_eq!(
        read_all("/// @throws std::vector<int, long> when it fails.\nint f();\n"),
        [paragraph("when it fails.")]
    );
    assert_eq!(
        read_all("/// @tparam T the type.\n/// @retval 0 on success.\nint f();\n"),
        [paragraph("the type."), paragraph("on success.")]
    );
    assert_eq!(
        read_all("/// \\li one\n/// \\arg two\nint f();\n"),
        [(Scope::ListItem, "one".to_string()), (Scope::ListItem, "two".to_string())]
    );
}

#[test]
fn a_block_command_ends_the_paragraph_also_inside_a_line() {
    let text = "/// Brief text. \\note A note.\n/// \\see other\nint f();\n";
    assert_eq!(read_all(text), [paragraph("Brief text."), paragraph("A note.")]);
}

#[test]
fn the_body_of_a_verbatim_block_and_a_code_span_hide_their_commands() {
    let text =
        "/// Text before.\n/// \\code\n/// int x = 1; // @param y\n/// \\endcode\n/// Use `@param x` here.\nint x;\n";
    assert_eq!(read_all(text), [paragraph("Text before."), paragraph("Use `@param x` here.")]);
    let text = "/// Write `\\code` and\n///\n/// ```\n/// \\code\n/// ```\n///\n/// then text.\nint x;\n";
    assert_eq!(read_all(text), [paragraph("Write `\\code` and"), paragraph("then text.")]);
}

#[test]
fn a_verbatim_block_ends_at_the_end_command_of_its_marker_or_at_the_end_of_the_comment() {
    let text = "/// A \\code x @endcode y \\endcode z.\nint x;\n";
    assert_eq!(read_all(text), [paragraph("A"), paragraph("z.")]);
    assert_eq!(read_all("/// A \\f[x^2\\f] B.\nint x;\n"), [paragraph("A"), paragraph("B.")]);
    assert_eq!(read_all("/// A \\internal x\n///\n/// y.\nint x;\n"), [paragraph("A")]);
}

#[test]
fn a_link_ends_at_the_end_command_of_clang_or_of_doxygen() {
    for link in ["\\link x \\endlink", "@link x \\endlink", "\\link x @endlink", "@link x @/link"] {
        let text = format!("/// A {link} y.\nint x;\n");
        assert_eq!(read_all(&text), [paragraph(&format!("A `{link}` y."))], "{text}");
    }
    assert_eq!(read_all("/// A \\link x\n///\n/// y.\nint x;\n"), [paragraph("A")]);
}

#[test]
fn a_link_and_an_inline_formula_are_code_in_their_sentence() {
    for (comment, expected) in [
        (
            "The \\f$ a_1 * b \\f$ and *the* \\f(c * d_1\\f) end.",
            "The `\\f$ a_1 * b \\f$` and the `\\f(c * d_1\\f)` end.",
        ),
        ("\\f$x\\f$ grows.", "`\\f$x\\f$` grows."),
        ("The \\link Foo the\n * class \\endlink ends.", "The `\\link Foo the`|`class \\endlink` ends."),
        ("\\param x The \\f$ a\n *   + b \\f$ ends.", "The `\\f$ a`|`+ b \\f$` ends."),
        ("The \\f$ 5\\% a\n * b \\f$ ends.", "The `\\f$ 5\\% a`|`b \\f$` ends."),
        ("The \\f$ \\code \\f$ ends.", "The `\\f$ \\code \\f$` ends."),
    ] {
        let text = format!("/**\n * {comment}\n */\nint f(int x);\n");
        assert_eq!(read_all(&text), [paragraph(expected)], "{text}");
    }
    assert_eq!(
        read_all("/**\n * > The \\f$ a\n * > b \\f$ ends.\n */\nint f();\n"),
        [(Scope::BlockQuote, "The `\\f$ a`|`b \\f$` ends.".to_string())]
    );
    assert_eq!(read_all("/** \\f$ x \\f$ */\nint f();\n"), []);
}

#[test]
fn a_link_or_a_formula_with_a_blank_line_separates_two_paragraphs() {
    let text = "/**\n * A \\f$ a\n *\n * b \\f$ B.\n */\nint f();\n";
    assert_eq!(read_all(text), [paragraph("A"), paragraph("B.")]);
}

#[test]
fn a_title_is_a_heading_and_a_value_runs_to_the_end_of_its_paragraph() {
    let text =
        "/// \\section intro The introduction\n/// Some text.\n/// \\author Jane Doe\n/// \\date 2026-12-11\nint x;\n";
    assert_eq!(read_all(text), [(Scope::Heading(1), "The introduction".to_string()), paragraph("Some text.")]);
    assert_eq!(read_all("/// \\mainpage The library\nint x;\n"), [(Scope::Heading(1), "The library".to_string())]);
}

#[test]
fn the_heading_of_par_is_the_rest_of_its_token() {
    let text = "/// \\par Thread safety\n/// Call it from one thread.\nint x;\n";
    assert_eq!(
        read_all(text),
        [(Scope::Heading(4), "Thread safety".to_string()), paragraph("Call it from one thread.")]
    );
    // The heading ends where the next token starts, as at a command.
    assert_eq!(
        read_all("/// \\par Uses \\c x here\nint x;\n"),
        [(Scope::Heading(4), "Uses".to_string()), paragraph("`x` here")]
    );
    assert_eq!(
        read_all("/// \\par The area \\f$ x \\f$ here\n/// Some text.\nint x;\n"),
        [(Scope::Heading(4), "The area `\\f$ x \\f$` here".to_string()), paragraph("Some text.")]
    );
    // A `\par` with no heading on its line uses the next line as its heading only if no comment marker is between them.
    assert_eq!(read_all("/// \\par\n/// Text.\nint x;\n"), [paragraph("Text.")]);
    assert_eq!(
        read_all("/** \\par\n   Title\n   Text. */\nint x;\n"),
        [(Scope::Heading(4), "Title".to_string()), paragraph("Text.")]
    );
}

#[test]
fn a_word_runs_to_the_next_blank_and_loses_a_colon_at_its_end() {
    assert_eq!(read_all("/// Set \\c size. Then go.\nint x;\n"), [paragraph("Set `size.` Then go.")]);
    // The colon is removed from the text with the word, as `lexWord` consumes it.
    assert_eq!(read_all("/// @param x: the x.\nint f(int x);\n"), [paragraph("the x.")]);
    // The word of an inline command can be on the next line.
    assert_eq!(read_all("/// Ends with @ref\n/// target here.\nint x;\n"), [paragraph("Ends with |`target` here.")]);
    // An HTML tag ends a word, and so does a command.
    assert_eq!(read_all("/// The \\c x<b>y</b> and \\c a\\b b.\nint x;\n"), [paragraph("The `x`y and `a`b.")]);
}

#[test]
fn a_command_in_a_double_quotation_on_one_line_is_text() {
    assert_eq!(read_all("/// Splits on \"\\n\" and \\c x.\nint x;\n"), [paragraph("Splits on \"\\n\" and `x.`")]);
    assert_eq!(read_all("/// A \" quote \\c x.\nint x;\n"), [paragraph("A \" quote `x.`")]);
}

#[test]
fn a_name_that_the_table_lacks_is_text_and_escapes_are_their_marks() {
    assert_eq!(
        read_all("/// Uses \\important and \\paramm x.\nint x;\n"),
        [paragraph("Uses \\important and \\paramm x.")]
    );
    assert_eq!(read_all("/// Mail @@ or \\\\c or @\\c.\nint x;\n"), [paragraph("Mail @ or \\c or \\c.")]);
}

#[test]
fn member_groups_and_property_commands_are_dropped() {
    let text = "/// @{\n/// The group. \\static\n/// \\}\nint x;\n";
    assert_eq!(read_all(text), [paragraph("The group.")]);
}

#[test]
fn inline_commands_assign_their_word_its_kind() {
    let text = "/// See \\ref foo \"the foo page\", \\b bold, \\anchor here and \\p arg.\nint x;\n";
    assert_eq!(read_all(text), [paragraph("See `foo` \"the foo page\", bold,  and `arg.`")]);
}

#[test]
fn the_text_of_a_command_of_a_line_is_no_prose_and_the_next_line_opens_a_paragraph() {
    let text = "/// Before \\ingroup core \\code x\n/// After.\nint x;\n";
    assert_eq!(read_all(text), [paragraph("Before"), paragraph("After.")]);
    let text = "/// \\image html a.png \"A picture\"\n///\n/// \\subpage intro The intro\nint x;\n";
    assert_eq!(read_all(text), [(Scope::AltText, "A picture".to_string()), paragraph("The intro")]);
}

#[test]
fn markers_banners_and_comments_after_code() {
    assert_eq!(read_all("//// Banner.\n/// One.\n//! Two.\nint x;\n"), [paragraph("One.|Two.")]);
    assert_eq!(read_all("int x; ///< The count.\n"), [paragraph("The count.")]);
    assert_eq!(read_all("int x; /** The size. */\nint y;\n"), [paragraph("The size.")]);
    let text = "int x; /// After x.\n/// Under x.\nint y;\n";
    assert_eq!(read_all(text), [paragraph("After x."), paragraph("Under x.")]);
}

#[test]
fn the_text_is_gfm_with_the_indent_of_its_first_text() {
    // A comment indented as a whole contains no indented code.
    let text = "    /*!\n    @brief Brief.\n\n    Details.\n    */\n    int x;\n";
    assert_eq!(read_all(text), [paragraph("Brief."), paragraph("Details.")]);
    // Markdown reads four columns past the first text as indented code.
    let text = "/**\n * Text.\n *\n *     code here\n */\nint x;\n";
    assert_eq!(read_all(text), [paragraph("Text.")]);
    // HTML is part of CommonMark, and a bare URL is part of GFM.
    assert_eq!(
        read_all("/// A Result<U> and www.example.com here.\nint x;\n"),
        [paragraph("A Result and `www.example.com` here.")]
    );
    // The unit step masks a bare URL also where GFM links none, such as in the text of a link, as in a Markdown file.
    let comment = comments_of("a.hpp", "/// See [https://a.example](https://b.example).\nint x;\n").unwrap_or_default();
    assert!(!read(&comment[0], &ProjectTags::default()).links_bare_urls);
    // `-#` is not a list of CommonMark.
    assert_eq!(read_all("/// -# one\nint x;\n"), [paragraph("-# one")]);
}

#[test]
fn an_alias_of_the_project_opens_prose_represents_code_or_hides_its_line() {
    let aliases =
        ProjectTags::new(vec!["thread_safety".to_string()], vec!["true".to_string()], vec!["library".to_string()]);
    let text = "/**\n * Returns @true if it works.\n *\n * @library{wxcore}\n * @thread_safety{x} Call it from the main thread.\n */\nint x;\n";
    assert_eq!(
        read_with(text, &aliases),
        [paragraph("Returns `@true` if it works."), paragraph("Call it from the main thread.")]
    );
}

#[test]
fn the_reader_reads_the_names_of_the_table_and_the_braces() {
    assert!(reads("param") && reads("overload") && reads("{") && reads("}") && reads("endcode"));
    assert!(!reads("important") && !reads("mermaid"));
}

#[derive(Debug, PartialEq, Eq)]
struct NestingReport {
    block_count: usize,
    finding_locations: Vec<(usize, usize)>,
}

/// Returns the block count of the first doc comment of the C++ source `text`, and the line and column of each finding.
fn nesting_report(text: &str) -> NestingReport {
    let comment = comments_of("a.hpp", text).unwrap_or_default().remove(0);
    let output = read(&comment, &ProjectTags::default());
    NestingReport {
        block_count: output.blocks.len(),
        finding_locations: output.findings.iter().map(|finding| (finding.line.get(), finding.column.get())).collect(),
    }
}

#[test]
fn a_comment_nests_100_levels_and_the_level_past_the_limit_is_a_finding_at_its_opener() {
    let quotes = |levels: usize| format!("/// {}x\nint x;\n", "> ".repeat(levels));
    assert_eq!(nesting_report(&quotes(100)), NestingReport { block_count: 1, finding_locations: Vec::new() });
    assert_eq!(nesting_report(&quotes(101)), NestingReport { block_count: 0, finding_locations: vec![(1, 205)] });
    let html = |levels: usize| format!("/// {}x\nint x;\n", "<blockquote>".repeat(levels));
    assert_eq!(nesting_report(&html(100)).finding_locations, Vec::new());
    assert_eq!(nesting_report(&html(101)).finding_locations, vec![(1, 5 + 100 * 12)]);
    assert_eq!(nesting_report(&quotes(10_000)).block_count, 0);
}

#[test]
fn a_level_in_the_body_of_a_verbatim_block_does_not_count() {
    let quotes = format!("{}x", "> ".repeat(101));
    let lists = format!("{}x", "- ".repeat(101));
    let html = "<ul>".repeat(101);
    let inline_html = format!("text {html}");
    // The levels of this body span an HTML block and the paragraph after it.
    let html_after_dash = format!("{}\n\n-<ul>", "<ul>".repeat(100));
    for body in [&quotes, &lists, &html, &inline_html, &html_after_dash] {
        let text = format!("/**\n| a |\n|---|\n\\code\n{body}\n\\endcode\nText.\n*/\nint f();\n");
        assert_eq!(read_all(&text), [paragraph("Text.")], "{text}");
        for (begin_command, end_command) in
            [("\\code", "\\endcode"), ("@verbatim", "@endverbatim"), ("\\htmlonly", "\\endhtmlonly")]
        {
            let verbatim = format!("{begin_command}\n{body}\n{end_command}");
            let text = format!("/**\nOne.\n{verbatim}\n\nTwo.\n\n{verbatim}\nThree.\n*/\nint f();\n");
            assert_eq!(read_all(&text), [paragraph("One."), paragraph("Two."), paragraph("Three.")], "{text}");
            assert_eq!(nesting_report(&text).finding_locations, Vec::new(), "{text}");
        }
    }
}

#[test]
fn a_level_outside_the_body_of_a_verbatim_block_counts() {
    let quotes = format!("{}x", "> ".repeat(101));
    let html = "<ul>".repeat(101);
    for (text, location) in [
        (format!("/**\n\\code\n{quotes}\n\\endcode\n\n{quotes}\n*/\nint f();\n"), (6, 201)),
        // The command is in a code span, so no body starts there.
        (format!("/**\n`a\n\\code\nb` {html}\n*/\nint f();\n"), (4, 4 + 100 * 4)),
        (format!("/**\n```\n\\code\n```\n{quotes}\n*/\nint f();\n"), (5, 201)),
        // The command is in the cell of a table, which the reader does not read.
        (format!("/**\n| \\code | {html} |\n|---|---|\n*/\nint f();\n"), (2, 11 + 100 * 4)),
        // The command is after the opener of the level past the limit, so that opener is not in its body.
        (format!("/**\n{quotes}\n\\code\n\\endcode\n*/\nint f();\n"), (2, 201)),
        (format!("/**\n{html} \\code\n\\endcode\n*/\nint f();\n"), (2, 1 + 100 * 4)),
    ] {
        assert_eq!(
            nesting_report(&text),
            NestingReport { block_count: 0, finding_locations: vec![location] },
            "{text}"
        );
    }
}

#[test]
fn the_levels_of_each_stretch_between_verbatim_blocks_count_from_zero() {
    let html = "<ul>".repeat(60);
    let text = format!("/**\n{html}One.\n\\code\nx\n\\endcode\n{html}Two.\n*/\nint f();\n");
    assert_eq!(nesting_report(&text), NestingReport { block_count: 2, finding_locations: Vec::new() });
    let text = format!("/**\n{html}One.\n{html}Two.\n*/\nint f();\n");
    assert_eq!(nesting_report(&text).block_count, 0);
}

#[test]
fn a_command_that_opens_a_block_ends_the_table_before_it() {
    let read_after_table =
        |lines: &str| read_all(&format!("/**\n| a | b |\n|---|---|\n| c | d |\n{lines}\n*/\nint f();\n"));
    assert_eq!(read_after_table("\\code\nint x;\n> y\n\\endcode\nText."), [paragraph("Text.")]);
    assert_eq!(read_after_table("\\param x The value.\n@note Look."), [paragraph("The value."), paragraph("Look.")]);
    assert_eq!(read_after_table("\\section name The title."), [(Scope::Heading(1), "The title.".to_string())]);
    assert_eq!(
        read_after_table("\\note One.\n\n| a |\n|---|\n\\note Two.\n\\code\n| a |\n|---|\n\\note x\n\\endcode"),
        [paragraph("One."), paragraph("Two.")]
    );
}

#[test]
fn a_command_ends_a_table_after_each_line_ending_of_commonmark() {
    for line_ending in ["\n", "\r\n", "\r"] {
        let text = ["/**", "| a |", "|---|", "| b |", "\\note Look.", "*/", "int f();", ""].join(line_ending);
        assert_eq!(read_all(&text), [paragraph("Look.")], "{text:?}");
    }
}

#[test]
fn a_table_row_that_starts_with_another_command_remains_a_row() {
    for row in [
        "\\ref f | d",
        "\\f$x\\f$ | d",
        "\\f(x\\f) | d",
        "\\link f \\endlink | d",
        "\\if A\n| c | d |\n\\endif\n| e | f |",
        "이름 | d",
        "\\subpage name | d",
        "\\\\note | d",
        "`\\note` | d",
        "| \\note d |",
        "\\unknown d",
    ] {
        let text = format!("/**\n| a | b |\n|---|---|\n{row}\n*/\nint f();\n");
        assert_eq!(read_all(&text), [], "{text}");
    }
}

#[test]
fn a_command_after_a_table_remains_in_the_container_of_the_table() {
    // Outside the list, four spaces open a code block.
    let list = "1.  Item.\n\n    | a |\n    |---|\n    | b |\n    \\note One\n    two.\n\n    Three.";
    for prefix in ["", "> ", "> > "] {
        let lines: Vec<String> = list.lines().map(|line| format!("{prefix}{line}")).collect();
        let text = format!("/**\n{}\n*/\nint f();\n", lines.join("\n"));
        let scope = if prefix.is_empty() { Scope::ListItem } else { Scope::BlockQuote };
        assert_eq!(
            read_all(&text),
            [(scope, "Item.".to_string()), paragraph("One|two."), (scope, "Three.".to_string())],
            "{text}"
        );
    }
}

#[test]
fn a_verbatim_block_that_the_end_of_a_table_reveals_starts_a_new_stretch() {
    // With the table, the last line defines the label of the link.
    // Without the table, that line is text, so the `\code` in the label is a command.
    let text = "/**\nSee [text][\\code].\n\n```\n\\endcode\n\n| a |\n|---|\n\\note One.\n```\n\n| b |\n|---|\n\\note Two.\n2. [\\code]: /u\n*/\nint f();\n";
    assert_eq!(read_all(text)[0], paragraph("See [text]["));
}

#[test]
fn a_verbatim_block_in_html_that_is_not_prose_does_not_end_the_html() {
    let verbatim = "\\code\nint x;\n\n> y\n\n</td></table>\n\\endcode";
    // An HTML block contains the first table, and a paragraph contains the second one.
    for start in ["", "Text "] {
        // A line that starts with `<tr>` or `</td>` opens an HTML block, so the paragraph has no such line.
        let table = format!("{start}<table><tr><td>{verbatim}</td><td>Cell.{verbatim}</td></tr></table> End.");
        for (first_prefix, prefix) in [("", ""), ("> ", "> "), ("- ", "  ")] {
            let quoted_table = format!("{first_prefix}{}", table.replace('\n', &format!("\n{prefix}")));
            let text = format!("/**\n{quoted_table}\n*/\nint f();\n");
            let word_text = text.replace(&verbatim.replace('\n', &format!("\n{prefix}")), "word");
            assert!(!word_text.contains("code"), "{word_text}");
            assert_eq!(read_all(&text), read_all(&word_text), "{text}");
            assert_eq!(read_all(&text).len(), 1, "{text}");
        }
    }
}

#[test]
fn a_verbatim_block_after_an_html_table_starts_a_new_stretch() {
    let text =
        "/**\n<table><tr><td>\\code\n\nx\n\\endcode</td></tr></table>\n\\code\n\ny\n\\endcode\nText.\n*/\nint f();\n";
    assert_eq!(read_all(text), [paragraph("Text.")]);
}

#[test]
fn a_begin_command_without_an_end_command_in_an_html_table_hides_no_text_after_the_table() {
    for cell in ["\\code x", "@link f g"] {
        let text = format!("/**\n<table><tr><td>{cell}</td></tr></table>\n\nText.\n*/\nint f();\n");
        assert_eq!(read_all(&text), [paragraph("Text.")], "{text}");
    }
}

#[test]
fn the_mention_of_a_begin_command_in_an_html_table_hides_no_text_before_the_next_verbatim_block() {
    let text = "/**\n<table><tr><td>`\\code`</td></tr></table>\n\nText.\n\n\\code\nx\n\\endcode\n*/\nint f();\n";
    assert_eq!(read_all(text), [paragraph("Text.")]);
}

#[test]
fn a_command_in_backticks_in_an_html_block_is_code() {
    for command in ["\\code", "\\note"] {
        let text = format!("/**\n<p>The `{command}` command.</p>\n\nText.\n*/\nint f();\n");
        assert_eq!(read_all(&text), [paragraph(&format!("The `{command}` command.")), paragraph("Text.")]);
    }
    let text = "/**\n<table><tr><td>`\\code`</td></tr></table>\n\nWrite `\\endcode` last.\n*/\nint f();\n";
    assert_eq!(read_all(text), [paragraph("Write `\\endcode` last.")]);
    // Only a run of backticks of the same length closes a code span.
    let text = "/**\n<p>The ``fast'' mode: \\code run `pwd`\nx\n\\endcode</p>\n*/\nint f();\n";
    assert_eq!(read_all(text), [paragraph("The ``fast'' mode:")]);
}

#[test]
fn a_character_in_a_formula_in_an_html_table_pairs_with_none_after_the_formula() {
    for (start, mark) in [("", '"'), ("", '`'), ("Text ", '`')] {
        let cell = format!("\\f$f{mark}\\f$ and {mark}\\code{mark}");
        let text = format!(
            "/**\n{start}<table><tr><td>{cell}</td></tr></table>\n\nText.\n\n\\code\nx\n\\endcode\n*/\nint f();\n"
        );
        assert_eq!(read_all(&text).last(), Some(&paragraph("Text.")), "{text}");
    }
}

#[test]
fn no_mask_is_prose_after_html_that_ends_on_the_line_of_the_begin_command() {
    // A heading and each of these HTML blocks end with their line, so the next line is not in the `<table>`.
    for start in ["# Title ", "<!-- c -->", "<script>x</script>"] {
        let text = format!(
            "/**\n> {start}<table><tr><td>\\code\n>\n> \\endcode</td></tr></table> Text.\n>\n> Last.\n*/\nint f();\n"
        );
        let blocks = read_all(&text);
        assert!(blocks.iter().all(|(_, text)| !text.contains(char::REPLACEMENT_CHARACTER)), "{blocks:?}");
        assert_eq!(blocks.last(), Some(&(Scope::BlockQuote, "Last.".to_string())), "{text}");
    }
}

#[test]
fn a_verbatim_block_that_changes_an_earlier_line_ends_the_search() {
    // The first mask removes the definition of `[l]`, so the image becomes text and reveals an earlier `\code`.
    let lines = [
        "A <table> ![\\code",
        "x | \\endcode a][l] | b",
        "--|--",
        "c | <table> \\code",
        "\\note x",
        "",
        "[l]: /u",
        "\\endcode d",
        "",
        "Text.",
    ];
    assert_eq!(read_all(&format!("/**\n{}\n*/\nint f();\n", lines.join("\n"))).last(), Some(&paragraph("Text.")));
}

#[test]
fn a_formula_in_an_inline_html_table_pairs_no_markup_with_the_text_after_it() {
    for (line, expected) in [
        (
            "Text <table><tr><td>\\f$ x \\f$</td></tr></table> where \\f$ y \\f$ ends.",
            vec!["Text  where `\\f$ y \\f$` ends."],
        ),
        ("Text *a <table><tr><td>\\f(x*y\\f)</td></tr></table> b* c.", vec!["Text a  b c."]),
    ] {
        let text = format!("/**\n{line}\n*/\nint f();\n");
        assert_eq!(read_all(&text), expected.into_iter().map(paragraph).collect::<Vec<_>>(), "{text}");
    }
}

#[test]
fn the_body_of_a_formula_in_an_html_table_contains_no_tag_and_no_command() {
    for cell in ["\\f$a </table> b\\f$", "\\f$ \\code \\f$ \\endcode", "\\f$a\"\\f$ \\code \"\n\nx\n\\endcode"] {
        let text = format!("/**\n<table><tr><td>{cell}</td><td>Cell.</td></tr></table> Text.\n*/\nint f();\n");
        assert_eq!(read_all(&text), [paragraph("Text.")], "{text}");
    }
}

#[test]
fn an_escaped_marker_at_the_start_of_a_text_opens_no_command() {
    assert_eq!(
        read_all("/**\n * \\\\code x.\n *\n * Text.\n */\nint f();\n"),
        [paragraph("\\code x."), paragraph("Text.")]
    );
    let text = "/**\nThe <table><tr><td>\\\\code</td></tr></table> text. `\\endcode` ends it.\n*/\nint f();\n";
    assert_eq!(read_all(text), [paragraph("The  text. `\\endcode` ends it.")]);
}

#[test]
fn the_lines_of_a_verbatim_block_in_an_html_table_are_lines_of_the_table() {
    let table =
        "/**\n * <table><tr><td>\n * \\code\n *\n * int x;\n * \\endcode\n * </td></tr></table>\n */\nint f();\n";
    assert_eq!(
        first_comment_output(table).skips,
        (2..=7).map(|number| (LineNumber::new(number), Skip::Table)).collect()
    );
}

#[test]
fn a_line_inside_a_verbatim_block_in_a_paragraph_is_code() {
    // The first and the last line of the block contain text of the paragraph.
    let text = "/**\n * Text <table><tr><td>\\code\n * int x;\n * int y;\n * \\endcode</td></tr></table> ends.\n */\nint f();\n";
    assert_eq!(first_comment_output(text).skips, [3, 4].map(|number| (LineNumber::new(number), Skip::Code)).into());
}

#[test]
fn the_text_after_a_verbatim_block_in_an_html_table_retains_the_start_of_its_line() {
    for (prefix, content_start) in [("", 3), ("> ", 5)] {
        let lines = ["<table><tr><td>\\code", "int x;", "", "\\endcode</td></tr></table> Text."];
        let text = format!("/**\n{}\n */\nint f();\n", lines.map(|line| format!(" * {prefix}{line}")).join("\n"));
        let output = first_comment_output(&text);
        let content_starts: Vec<_> = output.blocks[0].lead.content_starts.iter().collect();
        assert_eq!(content_starts.last(), Some(&(&LineNumber::new(5), &ByteInLine::new(content_start))), "{text}");
    }
}

#[test]
fn a_character_of_several_bytes_after_a_command_is_whole() {
    assert_eq!(read_all("/** \\param 값*/\nint f();\n"), []);
    assert_eq!(read_all("/** \\param x값 One.*/\nint f();\n"), [paragraph("One.")]);
}
