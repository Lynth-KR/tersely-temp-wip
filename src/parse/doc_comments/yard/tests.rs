// SPDX-License-Identifier: MIT

use std::fmt::Write as _;

use super::*;
use crate::outcome::diagnostic::Severity;
use crate::parse::comments_of;
use crate::parse::extract::DocValuePosition;
use crate::parse::extract::{Comment, CommentKind};
use crate::parse::ir::blocks::{Block, Kind, Skip};
use crate::parse::ir::map::Scope;
use crate::text::position::LineNumber;

fn read_ruby(source: &str, tags: &ProjectTags) -> ReaderOutput {
    let comments = comments_of("test.rb", source).unwrap_or_default();
    let doc = comments.into_iter().find(|c| c.kind == CommentKind::Doc).unwrap_or_else(|| Comment {
        kind: CommentKind::Doc,
        form: crate::parse::extract::CommentForm::Line(crate::parse::language::LineCommentKind::Hash),
        doc_marker: None,
        follows_code: false,
        split: None,
        doc_value_position: DocValuePosition::None,
        ends_switch_case: false,
        code_kind: crate::parse::FileKind::with_id("ruby"),
        lines: Vec::new(),
    });
    read(&doc, tags)
}

fn render_block(block: &Block) -> String {
    let mut out = String::new();
    for run in &block.runs {
        match run.kind {
            Kind::Break(_) => out.push('|'),
            Kind::Prose => out.push_str(&run.text),
            Kind::Masked => {
                out.push('`');
                out.push_str(&run.text);
                out.push('`');
            }
            Kind::Dropped => {}
        }
    }
    out
}

fn scoped_blocks(output: &ReaderOutput) -> Vec<(Scope, String)> {
    output.blocks.iter().map(|b| (b.scope, render_block(b))).collect()
}

#[test]
fn comment_prefix_stripping_and_embedded_delimiters() {
    let tags = ProjectTags::default();
    let hash_output = read_ruby("## First line\n###  Second line\ndef f; end\n", &tags);
    assert_eq!(scoped_blocks(&hash_output), [(Scope::Paragraph, "First line|Second line".into())]);

    let embedded_output = read_ruby("=begin\n  Indented body.\n=end\ndef g; end\n", &tags);
    assert_eq!(scoped_blocks(&embedded_output), [(Scope::Paragraph, "Indented body.".into())]);
}

#[test]
fn tag_boundaries_blank_runs_fences_and_body_trimming() {
    let tags = ProjectTags::default();
    let src = "\
#   Body start.
#
#   ```ruby
# @note Inside fence still splits.
#   ```
#
# @param a [String]
#     line one
#
#
#     line two
#   @visibility private
#   @group Helpers
def foo; end
";
    let output = read_ruby(src, &tags);
    assert_eq!(
        scoped_blocks(&output),
        [
            (Scope::Paragraph, "Body start.".into()),
            (Scope::Paragraph, "Inside fence still splits.".into()),
            (Scope::Paragraph, "line one".into()),
            (Scope::Paragraph, "line two".into()),
        ]
    );
    // The opening triple backtick in the body has no closer left before `@note`.
    // `output.skips` marks the line of the fence opener as code.
    assert!(output.skips.values().all(|&s| s == Skip::Code));
}

#[test]
fn all_styles_builtin_prose_and_value_tags_and_directives() {
    let tags = ProjectTags::default();
    let src = "\
# (see Other#m)
# Main summary.
#
# @abstract Implement in subclasses.
# @deprecated Use {#bar}.
# @note Watch edge cases.
# @todo Clean this up.
# @param x [Integer] the count
# @attr a [String] attribute prose
# @attr_reader r [Symbol] reader prose
# @attr_writer w [Symbol] writer prose
# @option opts [Boolean] :flag (true) toggle behavior
# @raise [ArgumentError] when invalid
# @return [Boolean] whether ok
# @yield [item] gives item
# @yieldparam item [Object] yielded item
# @yieldreturn [void] ignored result
# @example Basic use
#   foo(1)
# @overload foo(name)
#   Named overload.
#   @param name [String] label
# @!method bar(id)
#   Generated method.
#   @return [Integer] id value
# @!attribute [r] prop
#   Readonly property.
# @!macro [attach] decl
#   Macro doc.
#   @return [Object] macro return
# @!parse attr_reader :hidden
# @api private
# @author Alice
# @private
# @see https://example.com More info
# @since 1.0
# @version 2.0
# @return (see Other#m)
# @!group Helpers
# @!scope class
# @!visibility public
# @!endgroup
def foo; end
";
    let output = read_ruby(src, &tags);
    assert_eq!(
        scoped_blocks(&output),
        [
            (Scope::Paragraph, "Main summary.".into()),
            (Scope::Paragraph, "Implement in subclasses.".into()),
            (Scope::Paragraph, "Use `#bar`.".into()),
            (Scope::Paragraph, "Watch edge cases.".into()),
            (Scope::Paragraph, "Clean this up.".into()),
            (Scope::Paragraph, "the count".into()),
            (Scope::Paragraph, "attribute prose".into()),
            (Scope::Paragraph, "reader prose".into()),
            (Scope::Paragraph, "writer prose".into()),
            (Scope::Paragraph, "toggle behavior".into()),
            (Scope::Paragraph, "when invalid".into()),
            (Scope::Paragraph, "whether ok".into()),
            (Scope::Paragraph, "gives item".into()),
            (Scope::Paragraph, "yielded item".into()),
            (Scope::Paragraph, "ignored result".into()),
            (Scope::Heading(1), "Basic use".into()),
            (Scope::Paragraph, "Named overload.".into()),
            (Scope::Paragraph, "label".into()),
            (Scope::Paragraph, "Generated method.".into()),
            (Scope::Paragraph, "id value".into()),
            (Scope::Paragraph, "Readonly property.".into()),
            (Scope::Paragraph, "Macro doc.".into()),
            (Scope::Paragraph, "macro return".into()),
            (Scope::Paragraph, "More info".into()),
            (Scope::Paragraph, "Helpers".into()),
        ]
    );
    // Lines 19 (`foo(1)`) and 31 (`attr_reader :hidden`) are `Skip::Code`.
    assert_eq!(output.skips.get(&LineNumber::new(19)), Some(&Skip::Code));
    assert_eq!(output.skips.get(&LineNumber::new(31)), Some(&Skip::Code));
}

#[test]
fn see_consumes_a_name_and_then_a_description() {
    // `extract_name_from_text` of YARD 0.9.47 splits at the first run of whitespace, also a line break.
    let tags = ProjectTags::default();
    let src = "# Main.\n# @see Foo#bar\n# @see Baz\n#   the guide of it\ndef foo; end\n";
    let output = read_ruby(src, &tags);
    assert_eq!(
        scoped_blocks(&output),
        [(Scope::Paragraph, "Main.".into()), (Scope::Paragraph, "the guide of it".into())]
    );
}

#[test]
fn malformed_built_in_tag_continues_reading_and_emits_finding() {
    // YARD 0.9.47 warns with `TagFormatError` and discards `@return Foo[Bar] ...` and an empty `@example`.
    // The reader reads the text of the description and reports `malformed-doc-comment`.
    let tags = ProjectTags::default();
    let src = "# Intro.\n# @return Foo[Bar] broken return text\n# @example\ndef f; end\n";
    let output = read_ruby(src, &tags);
    assert_eq!(
        scoped_blocks(&output),
        [(Scope::Paragraph, "Intro.".into()), (Scope::Paragraph, "broken return text".into())]
    );
    assert_eq!(output.findings.len(), 2);
    assert_eq!(output.findings[0].rule_id, "malformed-doc-comment");
    assert_eq!(output.findings[0].severity, Severity::Error);
    assert_eq!(output.findings[0].line.get(), 2);
    assert_eq!(output.findings[0].column.get(), 3);
    assert_eq!(output.findings[1].rule_id, "malformed-doc-comment");
    assert_eq!(output.findings[1].line.get(), 3);
    assert_eq!(output.findings[1].column.get(), 3);
}

#[test]
fn brace_references_escapes_backticks_and_character_references() {
    // On these inputs, YARD 0.9.47 separates brace references from escaped and literal braces as the test expects.
    let tags = ProjectTags::default();
    let src = "\
# Uses {Foo}, {Foo Title}, {include:Other}, {render:View},
# !{Esc}, \\\\{Esc2}, {Foo *lit*}, {|x| x}, {Foo}bar, `code`, A &amp; B.
def f; end
";
    let output = read_ruby(src, &tags);
    assert_eq!(
        scoped_blocks(&output),
        [(Scope::Paragraph, "Uses `Foo`, Title, , ,|{Esc}, {Esc2}, lit, {|x| x}, `Foo`bar, `code`, A & B.".into(),)]
    );
    // A backslash-escaped brace `\{Foo}` in Markdown becomes the literal `{Foo}`, which YARD `resolve_links` links.
    let unescaped_output = read_ruby("# See \\{Foo}.\ndef g; end\n", &tags);
    assert_eq!(scoped_blocks(&unescaped_output), [(Scope::Paragraph, "See `Foo`.".into())]);
}

#[test]
fn the_marker_of_an_alert_is_prose() {
    let output = read_ruby("# > [!NOTE]\n# > Body.\ndef f; end\n", &ProjectTags::default());
    assert_eq!(scoped_blocks(&output), [(Scope::BlockQuote, "[!NOTE]|Body.".into())]);
}

#[test]
fn brace_references_resolve_before_trailing_text_and_code_in_commonmark() {
    // YARD 0.9.47 with a CommonMark provider resolves a `{Foo}` that precedes `bar` or `` `x` `` (`resolve_links`).
    let tags = ProjectTags::default();
    let output = read_ruby("# a {Foo}bar b\n# {Foo}`x`\ndef f; end\n", &tags);
    assert_eq!(scoped_blocks(&output), [(Scope::Paragraph, "a `Foo`bar b|`Foo``x`".into())]);
}

#[test]
fn the_text_after_a_comment_on_the_line_of_its_end_is_prose() {
    // The HTML block ends with the line that contains `-->`, so `hello there.` is text of that block.
    let tags = ProjectTags::default();
    let src = "# Lead.\n#\n# <!-- a\n# note --> hello there.\ndef f; end\n";
    let output = read_ruby(src, &tags);
    let texts: Vec<String> = scoped_blocks(&output).into_iter().map(|(_, text)| text).collect();
    assert_eq!(texts, ["Lead.", "hello there."]);
}

#[test]
fn the_html_of_yard_reads_as_the_shared_rules_of_html_say() {
    // The text of `script` and `style` in a paragraph produces no prose, as in an HTML block.
    let tags = ProjectTags::default();
    let src = "# Run <script>alert(1)</script> now and <code>x</code>.\n#\n# <?pi x?> Tail.\n#\n# <script>bad()</script> After.\ndef f; end\n";
    assert_eq!(
        scoped_blocks(&read_ruby(src, &tags)),
        [
            (Scope::Paragraph, "Run  now and `x`.".into()),
            (Scope::Paragraph, "Tail.|".into()),
            (Scope::Paragraph, "After.".into()),
        ]
    );
    // A `<br>` at the end of a line and the line end produce one break, as in the GFM layer.
    let src = "# One<br>\n# two.\ndef f; end\n";
    assert_eq!(scoped_blocks(&read_ruby(src, &tags)), [(Scope::Paragraph, "One|two.".into())]);
}

#[test]
fn markdown_and_html() {
    // `comrak` shows these blocks and this order of inline emphasis for this input.
    let tags = ProjectTags::default();
    let src = "\
# # Top
#
# Para *em* `c` <https://ex.test> [ref][r] {Foo *em2*} <tt>inline_tt</tt> <br> <b>bold</b>.
#
# - item
#
# > quote
#
# ![alt](i.png)
#
# [r]: https://ref.test
#
# <pre>ignored</pre>
# <!-- hidden -->
def f; end
";
    let output = read_ruby(src, &tags);
    assert_eq!(
        scoped_blocks(&output),
        [
            (Scope::Heading(1), "Top".into()),
            (Scope::Paragraph, "Para em `c` `https://ex.test` ref em2 inline_tt | bold.".into(),),
            (Scope::ListItem, "item".into()),
            (Scope::BlockQuote, "quote".into()),
            // A paragraph of an image alone is a block with no text, which becomes no unit.
            (Scope::Paragraph, String::new()),
            (Scope::AltText, "alt".into()),
            // The text of `pre` is prose, as the shared rules of HTML say.
            (Scope::Paragraph, "ignored".into()),
        ]
    );
    assert!(output.markup.values().any(|v| v.iter().any(|m| m.contains("<!-- hidden -->"))));
}

#[test]
fn inline_img_alt_text_is_extracted_outside_code() {
    let tags = ProjectTags::default();
    let src = "# t <img src=\"a.png\" alt=\"inl &amp; ok\"> u\ndef f; end\n";
    let output = read_ruby(src, &tags);
    assert_eq!(scoped_blocks(&output), [(Scope::Paragraph, "t  u".into()), (Scope::AltText, "inl &amp; ok".into())]);
    let code_output = read_ruby("# <code><img alt=\"skip\"></code>\ndef g; end\n", &tags);
    assert_eq!(scoped_blocks(&code_output), [(Scope::Paragraph, String::new())]);
}

#[test]
fn kbd_and_samp_inline_are_code_as_html_defines_them() {
    // The shared HTML grammar treats `code`, `kbd` and `samp` as code, and HTML names `tt` only as obsolete.
    let tags = ProjectTags::default();
    let src = "# inline <kbd>kk</kbd> and <samp>ss</samp> and <code>cc</code> and <tt>tt</tt>.\n#\n# <kbd>kb</kbd> first\ndef f; end\n";
    let output = read_ruby(src, &tags);
    assert_eq!(
        scoped_blocks(&output),
        [(Scope::Paragraph, "inline `kk` and `ss` and `cc` and tt.".into()), (Scope::Paragraph, "`kb` first".into())]
    );
}

#[test]
fn raw_html_decodes_no_character_reference() {
    // `comrak` retains raw HTML unchanged, so each character reference in it stays as written.
    // Markdown text still decodes a character reference, also between two inline tags.
    let tags = ProjectTags::default();
    let src = "# &amp; here\n#\n# <div>a &amp; b &copy;</div>\n#\n# t <span>c &lt; d</span> &amp; e\ndef f; end\n";
    assert_eq!(
        scoped_blocks(&read_ruby(src, &tags)),
        [
            (Scope::Paragraph, "& here".into()),
            (Scope::Paragraph, "a &amp; b &copy;".into()),
            (Scope::Paragraph, "t c < d & e".into()),
        ]
    );
}

#[test]
fn a_macro_variable_is_code_and_an_escaped_one_is_prose() {
    // `MacroDirective` (YARD 0.9.47) names `$0`, `$1`, `${N-M}` and `$&`.
    // `MacroObject::MACRO_MATCH` names `$*`.
    // `\$` escapes a variable.
    // The text of the docstring of a macro contains the variables, and the text of any other docstring is prose.
    let tags = ProjectTags::default();
    let src = "\
# Plain $1 text.
# @!macro [attach] dm.property
#   @return [$2] the $1 $0 of the post
#   I have \\$2.00 USD, $& and $* and ${2-3}.
def f; end
";
    assert_eq!(
        scoped_blocks(&read_ruby(src, &tags)),
        [
            (Scope::Paragraph, "Plain $1 text.".into()),
            (Scope::Paragraph, "I have $2.00 USD, `$&` and `$*` and `$``2-3`.".into()),
            (Scope::Paragraph, "the `$1` `$0` of the post".into()),
        ]
    );
}

#[test]
fn the_name_of_a_group_is_prose_and_the_other_state_directives_contain_values() {
    // `GroupDirective` of YARD 0.9.47 treats the text as the description that names the group.
    let tags = ProjectTags::default();
    let src = "# @!group Public API Helpers\n# @!scope class\n# @!visibility private\n# @!endgroup\ndef f; end\n";
    assert_eq!(scoped_blocks(&read_ruby(src, &tags)), [(Scope::Paragraph, "Public API Helpers".into())]);
}

#[test]
fn a_tag_continues_on_lines_indented_by_more_than_one_space() {
    // The guide of YARD 0.9.47 says that a tag continues on lines indented by more than one space.
    // `DocstringParser#parse_content` continues a tag at an indent of one space.
    // The reader follows the guide, so the line with one space is text of the body.
    let tags = ProjectTags::default();
    let src =
        "# Body.\n# @param a [String] first\n#  one space\n# @param b [String] second\n#   three spaces\ndef f; end\n";
    assert_eq!(
        scoped_blocks(&read_ruby(src, &tags)),
        [
            (Scope::Paragraph, "Body.|one space".into()),
            (Scope::Paragraph, "first".into()),
            (Scope::Paragraph, "second|three spaces".into()),
        ]
    );
    let two = "# @param a [String] first\n#   two more spaces\n#  one space\ndef f; end\n";
    assert_eq!(
        scoped_blocks(&read_ruby(two, &tags)),
        [(Scope::Paragraph, "one space".into()), (Scope::Paragraph, "first|two more spaces".into())]
    );
}

#[test]
fn project_yard_tag_settings_and_comment_layer_tag_passthrough() {
    let tags = ProjectTags::new(
        vec!["xprose".into(), "shared".into()],
        vec!["xcode".into(), "shared".into(), "shared_ci".into(), "return".into()],
        vec!["xignore".into(), "shared_ci".into()],
    );
    let src = "\
# @return [Integer] still prose
# @xprose Custom prose.
# @shared Precedence prose.
# @shared_ci Precedence code.
# @xcode some_ruby_expr
# @xignore Drop completely.
# @unknown Unconfigured prose.
def f; end
";
    let output = read_ruby(src, &tags);
    assert_eq!(
        scoped_blocks(&output),
        [
            (Scope::Paragraph, "still prose".into()),
            (Scope::Paragraph, "Custom prose.".into()),
            (Scope::Paragraph, "Precedence prose.".into()),
            (Scope::Paragraph, "`Precedence code.`".into()),
            (Scope::Paragraph, "`some_ruby_expr`".into()),
            (Scope::Paragraph, "Unconfigured prose.".into()),
        ]
    );
}

#[test]
fn standalone_comment_without_code_helper() {
    let _ = Comment {
        kind: CommentKind::Doc,
        form: crate::parse::extract::CommentForm::Line(crate::parse::language::LineCommentKind::Hash),
        doc_marker: None,
        follows_code: false,
        split: None,
        doc_value_position: DocValuePosition::None,
        ends_switch_case: false,
        code_kind: crate::parse::FileKind::with_id("ruby"),
        lines: Vec::new(),
    };
}

/// Returns the one finding of `output` as its line and column, after checking its rule and its severity.
fn nesting_finding(output: &ReaderOutput) -> (usize, usize) {
    assert!(output.blocks.is_empty() && output.lists.is_empty() && output.skips.is_empty());
    assert_eq!(output.findings.len(), 1);
    let finding = &output.findings[0];
    assert_eq!(finding.rule_id, "nesting-depth");
    assert_eq!(finding.severity, Severity::Error);
    (finding.line.get(), finding.column.get())
}

/// Returns a comment of `levels` tags `head`, each indented two spaces more than the one before, and then `tail`.
/// Each tag nests in the text of the one before it, and two spaces continue a tag, as the guide says.
#[expect(clippy::let_underscore_must_use, reason = "a write to a String cannot fail")]
fn chain(head: &str, levels: usize, tail: &str) -> String {
    let mut src = String::new();
    for level in 0..levels {
        let _ = writeln!(src, "# {}{head}", " ".repeat(2 * level));
    }
    let _ = write!(src, "# {}{tail}\ndef f; end\n", " ".repeat(2 * levels));
    src
}

#[test]
fn quotes_nest_100_levels_and_no_more() {
    // `nesting::MAX_LEVELS` sets the limit.
    // `doc_comments/README.md` sets the place of the finding.
    // `comrak` ends the nesting of lists at 50 levels, so the test nests block quotes.
    let tags = ProjectTags::default();
    let nested = |levels: usize| format!("# {}leaf\ndef f; end\n", "> ".repeat(levels));
    let at_limit_output = read_ruby(&nested(100), &tags);
    assert_eq!(scoped_blocks(&at_limit_output), [(Scope::BlockQuote, "leaf".into())]);
    assert_eq!(at_limit_output.findings.len(), 0);
    // The `#` and its space occupy two columns, and the opener of the 101st level follows 100 openers of 2 columns.
    assert_eq!(nesting_finding(&read_ruby(&nested(101), &tags)), (1, 203));
}

#[test]
fn a_comment_past_the_limit_produces_no_block_before_the_overflow_either() {
    let tags = ProjectTags::default();
    let src = format!("# First.\n#\n# {}leaf\ndef f; end\n", "> ".repeat(101));
    assert_eq!(nesting_finding(&read_ruby(&src, &tags)), (3, 203));
}

#[test]
fn tags_and_directives_nest_100_levels_and_no_more() {
    let tags = ProjectTags::default();
    let nested = |head: &str, levels: usize| chain(head, levels, "leaf");
    for head in ["@overload m()", "@!method m()", "@!attribute [r] a", "@!macro d"] {
        let at_limit_output = read_ruby(&nested(head, 100), &tags);
        assert_eq!(scoped_blocks(&at_limit_output), [(Scope::Paragraph, "leaf".into())], "{head}");
        assert_eq!(at_limit_output.findings.len(), 0);
        // The `@` of the 101st tag is on line 101 after `# ` and 200 spaces.
        let overflow_output = read_ruby(&nested(head, 101), &tags);
        assert_eq!(nesting_finding(&overflow_output), (101, 203), "{head}");
    }
}

#[test]
fn tags_quotes_and_lists_count_together() {
    let tags = ProjectTags::default();
    let nested = |quotes: usize| chain("@overload m()", 50, &format!("{}leaf", "> ".repeat(quotes)));
    let at_limit_output = read_ruby(&nested(50), &tags);
    assert_eq!(scoped_blocks(&at_limit_output), [(Scope::BlockQuote, "leaf".into())]);
    // The 51st block quote follows `# `, 100 spaces and 50 block quotes on line 51.
    assert_eq!(nesting_finding(&read_ruby(&nested(51), &tags)), (51, 203));
}

#[test]
fn the_title_of_an_example_counts_its_quotes() {
    // The reader of CommonMark reads the title as blocks, so its block quotes count.
    let tags = ProjectTags::default();
    let src = format!("# @example {}Title\n#   code\ndef f; end\n", "> ".repeat(101));
    let overflow_output = read_ruby(&src, &tags);
    assert_eq!(nesting_finding(&overflow_output), (1, 212));
}

#[test]
fn ten_thousand_levels_of_each_kind_return_with_the_finding() {
    let tags = ProjectTags::default();
    let src = format!("# {}leaf\ndef f; end\n", "> ".repeat(10_000));
    assert_eq!(nesting_finding(&read_ruby(&src, &tags)), (1, 203));
    // `comrak` reads the list markers after 50 lists as text, and they count as levels too.
    let src = format!("# {}leaf\ndef f; end\n", "1. ".repeat(10_000));
    assert_eq!(nesting_finding(&read_ruby(&src, &tags)), (1, 303));
    // Each level of a tag or a directive indents by two spaces, so the text grows with the square of the levels.
    // With 300 levels, the debug build stays small, and the limit stops the reader at the 101st level.
    for head in ["@overload m()", "@!method m()", "@!attribute [r] a", "@!macro d"] {
        let src = chain(head, 300, "");
        assert_eq!(nesting_finding(&read_ruby(&src, &tags)), (101, 203), "{head}");
    }
}

#[test]
fn html_quotes_and_lists_count_and_other_elements_do_not() {
    // The HTML elements `blockquote`, `ul`, `ol` and `dl` are lists and block quotes.
    // So they count with the Markdown ones.
    let tags = ProjectTags::default();
    let nested = |opener: &str, levels: usize| format!("# {}x\ndef f; end\n", opener.repeat(levels));
    for opener in ["<blockquote>", "<ul>", "<ol>", "<dl>"] {
        let at_limit_output = read_ruby(&nested(opener, 100), &tags);
        assert_eq!(at_limit_output.findings.len(), 0, "{opener}");
        assert_eq!(at_limit_output.blocks.len(), 1, "{opener}");
        let overflow_output = read_ruby(&nested(opener, 101), &tags);
        assert_eq!(nesting_finding(&overflow_output), (1, 3 + 100 * opener.len()), "{opener}");
        let deep_output = read_ruby(&nested(opener, 10_000), &tags);
        assert_eq!(nesting_finding(&deep_output), (1, 3 + 100 * opener.len()), "{opener}");
    }
    // In the HTML grammar, an element such as `<div>` remains open without an end tag.
    // So the grammar counts no such element.
    let divs_output = read_ruby(&nested("<div>", 1_000), &tags);
    assert_eq!(divs_output.findings.len(), 0);
    let src = format!("# {}{}x\ndef f; end\n", "> ".repeat(50), "<blockquote>".repeat(51));
    assert_eq!(nesting_finding(&read_ruby(&src, &tags)), (1, 703));
}

#[test]
fn deeply_nested_emphasis_strong_and_images_return() {
    // Commonmarker 3.0.0 raises `NestingDepthExceeded` at 1,000 levels, so YARD 0.9.47 produces nothing to compare.
    // At 900 levels, Commonmarker reads the emphasis and the strong text as one paragraph, as below.
    let tags = ProjectTags::default();
    let read = |text: String| scoped_blocks(&read_ruby(&format!("# {text}\ndef f; end\n"), &tags));
    for levels in [900, 10_000] {
        let words = format!("{}x{}", "a ".repeat(levels), " b".repeat(levels));
        assert_eq!(
            read(format!("{}x{}", "*a ".repeat(levels), " b*".repeat(levels))),
            [(Scope::Paragraph, words.clone())]
        );
        assert_eq!(read(format!("{}x{}", "**a ".repeat(levels), " b**".repeat(levels))), [(Scope::Paragraph, words)]);
        // CommonMark reads the text of an image as plain text, which includes the text of the images in it.
        assert_eq!(
            read(format!("{}leaf{}", "![a".repeat(levels), "](u)".repeat(levels))),
            [(Scope::Paragraph, String::new()), (Scope::AltText, format!("{}leaf", "a".repeat(levels)))]
        );
    }
}

#[test]
fn a_carriage_return_ends_a_line_of_the_text() {
    // A carriage return ends a line for `comrak` and for Commonmarker 3.0.0.
    // So a code span after it retains its place.
    // YARD 0.9.47 shows the code spans of the first two inputs on the same text.
    // It reads the line feed in the code span of the third input as a space, and the test shows a break.
    let tags = ProjectTags::default();
    let read = |text: &str| {
        let src = format!("# {}\ndef f; end\n", text.replace('\n', "\n# "));
        scoped_blocks(&read_ruby(&src, &tags))
    };
    assert_eq!(read("日\r,`x`\n::{α`y`"), [(Scope::Paragraph, "日|,`x`|::{α`y`".into())]);
    assert_eq!(read("a\r`b\ncé`"), [(Scope::Paragraph, "a|`b`|`cé`".into())]);
    assert_eq!(read("日\r,```\n::{α```"), [(Scope::Paragraph, "日|,|`::{α`".into())]);
}
