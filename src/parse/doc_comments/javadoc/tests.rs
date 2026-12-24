// SPDX-License-Identifier: MIT

use super::*;
use crate::outcome::diagnostic::Severity;
use crate::parse::comments_of;
use crate::parse::extract::CommentKind;
use crate::text::position::{CharColumn, LineNumber};

/// Reads the doc comments of the Java source `text` with `tags`, and returns the scope and the text of each block.
/// Masked text is in backticks, dropped text is absent, and a break is `|`.
fn read_with(text: &str, tags: &ProjectTags) -> Vec<(Scope, String)> {
    let mut blocks = Vec::new();
    for comment in
        comments_of("A.java", text).unwrap_or_default().iter().filter(|comment| comment.kind == CommentKind::Doc)
    {
        for block in read(comment, tags).blocks {
            blocks.push((block.scope, format_runs(&block.runs)));
        }
    }
    blocks
}

fn format_runs(runs: &[Run]) -> String {
    let mut result = String::new();
    for run in runs {
        match run.kind {
            Kind::Prose => result.push_str(&run.text),
            Kind::Masked => {
                result.push('`');
                result.push_str(&run.text);
                result.push('`');
            }
            Kind::Dropped => {}
            Kind::Break(_) => result.push('|'),
        }
    }
    result.trim_matches([' ', '|']).to_string()
}

/// Returns the scope and the runs of each block of the doc comments of the Java source `text`.
/// Each run shows its kind and its text: `p:` for prose, `c:` for code and `m:` for markup, and a break is `|`.
fn run_summaries(text: &str) -> Vec<(Scope, String)> {
    let tags = ProjectTags::default();
    let mut summaries = Vec::new();
    for comment in
        comments_of("A.java", text).unwrap_or_default().iter().filter(|comment| comment.kind == CommentKind::Doc)
    {
        for block in read(comment, &tags).blocks {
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
            summaries.push((block.scope, runs.join(" ")));
        }
    }
    summaries
}

/// Returns the runs of each block of a traditional comment whose lines after ` * ` are `lines`, as `run_summaries`
/// shows them.
fn doc_kinds(lines: &[&str]) -> Vec<String> {
    run_summaries(&traditional(lines)).into_iter().map(|(_, summary)| summary).collect()
}

/// Returns the runs of each block of a Markdown comment whose lines after `/// ` are `lines`, as `run_summaries` shows
/// them.
fn md_kinds(lines: &[&str]) -> Vec<String> {
    run_summaries(&markdown(lines)).into_iter().map(|(_, summary)| summary).collect()
}

/// Returns what the reader produces for the first doc comment of the Java source `text`.
fn read_source(text: &str) -> ReaderOutput {
    let tags = ProjectTags::default();
    let comments = comments_of("A.java", text).unwrap_or_default();
    comments
        .iter()
        .find(|comment| comment.kind == CommentKind::Doc)
        .map(|comment| read(comment, &tags))
        .unwrap_or_default()
}

/// Returns the source of a traditional comment whose lines after ` * ` are `lines`, before a class.
fn traditional(lines: &[&str]) -> String {
    let mut text = "/**\n".to_string();
    for line in lines {
        text.push_str(" * ");
        text.push_str(line);
        text.push('\n');
    }
    text.push_str(" */\nclass A {}\n");
    text
}

/// Returns the source of a Markdown comment whose lines after `/// ` are `lines`, before a class.
fn markdown(lines: &[&str]) -> String {
    let mut text = String::new();
    for line in lines {
        text.push_str("/// ");
        text.push_str(line);
        text.push('\n');
    }
    text.push_str("class A {}\n");
    text
}

fn read_all(text: &str) -> Vec<(Scope, String)> {
    read_with(text, &ProjectTags::default())
}

/// Returns the text of each block of a traditional comment whose lines after ` * ` are `lines`.
fn doc(lines: &[&str]) -> Vec<String> {
    texts(&traditional(lines))
}

/// Returns the text of each block of a Markdown comment whose lines after `/// ` are `lines`.
fn md(lines: &[&str]) -> Vec<String> {
    texts(&markdown(lines))
}

// The expected values are from runs of `javadoc` 25.0.5.1 on the same inputs.

#[test]
fn the_openers_of_a_doc_comment_and_of_a_plain_comment() {
    let comment_kinds = |text: &str| -> Vec<(CommentKind, bool)> {
        comments_of("A.java", text)
            .unwrap_or_default()
            .iter()
            .map(|comment| (comment.kind, comment.follows_code))
            .collect()
    };
    assert_eq!(comment_kinds("/** A. */\n/*** B. ***/\n/// C.\n/// D.\n"), [(CommentKind::Doc, false); 3]);
    assert_eq!(
        read_all("/*** Stars on the first line. ***/\nint m01;\n"),
        [(Scope::Paragraph, "Stars on the first line.".into())]
    );
    assert_eq!(md(&["One.", "Two."]), ["One.|Two."]);
    assert_eq!(comment_kinds("/**/\n/*! B. */\n// C.\n"), [(CommentKind::Plain, false); 3]);
    // A doc comment marker after code starts a doc comment after code, which the reader of Javadoc reads too.
    assert_eq!(
        comment_kinds("int a; /** B. */ int b;\nint c; /// D.\n"),
        [(CommentKind::Doc, true), (CommentKind::Doc, true)]
    );
}

#[test]
fn a_line_that_opens_with_more_than_three_slashes_is_a_line_of_a_markdown_comment() {
    // javadoc 25.0.5.1 reads `//// Four slashes line.` as the doc comment `/ Four slashes line.`.
    // The spec says each line of a Markdown comment begins with optional whitespace followed by `///`.
    let comment_shapes = |text: &str| -> Vec<(CommentKind, bool, usize)> {
        comments_of("A.java", text)
            .unwrap_or_default()
            .iter()
            .map(|comment| (comment.kind, comment.follows_code, comment.lines.len()))
            .collect()
    };
    assert_eq!(comment_shapes("//// Four.\nclass A {}\n"), [(CommentKind::Doc, false, 1)]);
    assert_eq!(comment_shapes("////////////////////\nclass A {}\n"), [(CommentKind::Doc, false, 1)]);
    // The lines of `///` and of a longer run of slashes are one comment.
    // javadoc 25.0.5.1 reads `/// three` and `//// four` as one comment.
    assert_eq!(comment_shapes("/// Three.\n//// Four.\nclass A {}\n"), [(CommentKind::Doc, false, 2)]);
    assert_eq!(
        comment_shapes("/// Three.\n// Four.\nclass A {}\n"),
        [(CommentKind::Doc, false, 1), (CommentKind::Plain, false, 1)]
    );
    assert_eq!(comment_shapes("int c; //// D.\n/// E.\nclass A {}\n"), [(CommentKind::Doc, true, 2)]);
    // The text of such a line is what follows `///`, so the fourth slash is prose.
    // javadoc 25.0.5.1 produces the same text, `MARKDOWN [/ four slashes]`.
    assert_eq!(md(&["/ Four slashes line."]), ["/ Four slashes line."]);
    assert_eq!(read_all("//// Four slashes line.\nclass A {}\n"), [(Scope::Paragraph, "/ Four slashes line.".into())]);
    assert_eq!(
        read_all("/// Three.\n//// Four joined?\nclass A {}\n"),
        [(Scope::Paragraph, "Three.|/ Four joined?".into())]
    );
    // A banner is a line of prose that the author can remove.
    assert_eq!(read_all("////////////////////\nclass A {}\n"), [(Scope::Paragraph, "/////////////////".into())]);
}

#[test]
fn a_traditional_comment_loses_its_margin() {
    // javadoc 25.0.5.1 shows "no star line", "star line" and "two stars **b**" for this input.
    let text = "/**\n   no star line\n * star line\n ** two stars **b**\n ***/\nint m02;\n";
    assert_eq!(texts(text), ["no star line|star line|two stars **b**"]);
    let comment = comments_of("A.java", text).unwrap_or_default().remove(0);
    let output = read(&comment, &ProjectTags::default());
    let first_place = output.blocks[0].runs[0].places[0];
    assert_eq!(first_place, Some(Place::on(2, 3)));
}

#[test]
fn a_markdown_comment_loses_its_marker_and_the_shared_indent() {
    // javadoc 25.0.5.1 produces these texts, because a line of blanks decides no indent.
    let text = "///    Indented\n///\n///    common\n///      more\nint m02;\n";
    assert_eq!(texts(text), ["Indented", "common|more"]);
    // The indent beyond the shared one stays, so a line with four more blanks after a blank line is code.
    assert_eq!(md(&["Text.", "", "    code"]), ["Text."]);
}

fn texts(text: &str) -> Vec<String> {
    read_all(text).into_iter().map(|(_, block_text)| block_text).collect()
}

#[test]
fn a_block_tag_opens_a_line_and_ends_at_the_next() {
    // An `@` that does not open a line, an `@` with no letter, and `@@` start no tag.
    assert_eq!(
        doc(&["Main a@b.com is no tag.", "@ no letter", "@1 no", "@return the size"]),
        ["Main a@b.com is no tag.|@ no letter|@1 no", "the size"]
    );
    assert_eq!(doc(&["Main.", "@@ escaped"]), ["Main.|@ escaped"]);
    // A line that starts inside an inline tag starts no tag, also when the inline tag has no balancing brace.
    assert_eq!(doc(&["A {@code x", "@return} b.", "@return c"]), ["A `x`|` @return` b.", "c"]);
    assert_eq!(doc(&["A {@code x", "@return y"]), ["A x|@return y"]);
    // A block tag starts inside `<pre>`, and the `<pre>` element stays open only in its own part.
    // javadoc 25.0.5.1 shows the same behavior.
    assert_eq!(doc(&["After.", "<pre>", "@return the code", "</pre>"]), ["After.", "the code"]);
    // A tag name can contain `.`, `-`, `_` and `:`.
    assert_eq!(texts("/** @return r */\nint f();\n"), ["r"]);
    let tags = ProjectTags::new(vec!["my.tag-x".into()], Vec::new(), Vec::new());
    assert_eq!(read_with("/**\n * @my.tag-x text\n */\nint f();\n", &tags), [(Scope::Paragraph, "text".into())]);
}

#[test]
fn a_block_tag_in_markdown_starts_outside_code_at_any_indent() {
    // javadoc 25.0.5.1 starts no tag at the line `@Override` of a fence, and it starts one at an indented `@param`.
    let blocks =
        md(&["Text `a", "@return` b.", "", "```", "@Override", "```", "", "- item", "  @param x the x", "@return r"]);
    assert_eq!(blocks, ["Text `a`|`@return` b.", "item", "the x", "r"]);
}

#[test]
fn the_values_of_the_block_tags_are_markup() {
    // javadoc 25.0.5.1 produces these parts for this input.
    // The title of `@spec` is prose, and so are the string, the HTML element and the label of `@see`.
    let blocks = doc(&[
        "Main.",
        "@param x the x value",
        "@param <T> the type",
        "@param x, y the values",
        "@param 1x not a name",
        "@throws IllegalArgumentException if bad",
        "@throws {@code Foo} if it fails",
        "@exception java.io.IOException. trailing",
        "@provides a.B the service",
        "@uses a.B the use",
        "@return the size",
        "@deprecated use g",
        "@serialData the data",
        "@serial include",
        "@serial exclude",
        "@serial the field",
        "@serialField name String the name",
        "@serialField name",
        "@serialField name 1x the rest",
        "@since 11",
        "@author Ann",
        "@version 2",
        "@spec https://example.com/x The X spec",
        "@see \"Effective Java\"",
        "@see <a href=\"https://example.com\">The site</a>",
        "@see java.util.List list label",
        "  that continues",
        "@hidden",
        "@custom first line of custom",
        "  second line",
    ]);
    assert_eq!(
        blocks,
        [
            "Main.",
            "the x value",
            "the type",
            ", y the values",
            "1x not a name",
            "if bad",
            "`Foo` if it fails",
            ". trailing",
            "the service",
            "the use",
            "the size",
            "use g",
            "the data",
            "the field",
            "the name",
            "1x the rest",
            "The X spec",
            "Effective Java",
            "The site",
            "list label|that continues",
            "first line of custom|second line",
        ]
    );
}

#[test]
fn the_tags_of_the_project() {
    // `prose-tags` overrides `code-tags`, and `code-tags` overrides `ignore-tags`.
    let tags = ProjectTags::new(
        vec!["note".into(), "both".into()],
        vec!["jls".into(), "both".into(), "codeTag".into()],
        vec!["jls".into(), "gone".into(), "param".into()],
    );
    let text = "/**\n * Main {@jls 3.7 Comments} {@note a &lt; b} {@gone x} {@both y}.\n * @note the note\n * @both the both\n * @codeTag the code\n * @gone the gone\n * @param x the x\n * @contract the thing\n *   holds.\n */\nint f();\n";
    let block_texts: Vec<String> = read_with(text, &tags).into_iter().map(|(_, block_text)| block_text).collect();
    assert_eq!(
        block_texts,
        ["Main `3.7 Comments` a &lt; b  y.", "the note", "the both", "`the code`|` `", "the x", "the thing|holds."]
    );
}

#[test]
fn the_inline_tags_produce_their_kinds() {
    // javadoc 25.0.5.1 produces these parts for this input.
    let blocks = doc(&[
        "Reads {@code a < b &lt;} and {@literal <i>x</i> &lt;} twice.",
        "Use {@link #m01 the field} or {@link A}, {@linkplain A#m03(int, int) its <i>label</i>}.",
        "Value {@value} and {@value #m01} and {@value \"%d\" #m01} and {@systemProperty a.b}.",
        "Index {@index term some description} and {@index \"hash table\" a map}.",
        "{@summary The summary.} {@inheritDoc} <a href=\"{@docRoot}/x.html\">root</a>.",
        "Unknown {@jls 3.7 Comments} and {@Code x} and {@ x} and {@1x} and a } brace.",
        "Link {@link java.util.Map<String, Integer> label two} and {@link Foo.Bar<} and {@link}.",
        "Return {@return the {@code r} value}.",
    ]);
    assert_eq!(
        blocks,
        [
            [
                "Reads `a < b &lt;` and <i>x</i> &lt; twice.",
                "Use the field or `A`, its label.",
                "Value `value` and `#m01` and `\"%d\" #m01` and `a.b`.",
                "Index term and hash table.",
                "The summary.  root.",
                "Unknown 3.7 Comments and x and {@ x} and {@1x} and a } brace.",
                "Link Integer> label two and `Foo.Bar<` and .",
                "Return the `r` value.",
            ]
            .join("|"),
            "some description".to_string(),
            "a map".to_string(),
        ]
    );
}

#[test]
fn a_tag_with_no_balancing_brace_hides_the_rest_of_the_comment() {
    // javadoc 25.0.5.1 shows the rest as text, including the block tags.
    assert_eq!(
        doc(&["Opens {@code abc and <b>bold</b> &amp; {@link A the class} on.", "<p>Next.", "@return the rest"]),
        ["Opens abc and <b>bold</b> &amp; {@link A the class} on.|<p>Next.|@return the rest"]
    );
    // javadoc 25.0.5.1 retains the rest in the part where the tag opens.
    assert_eq!(
        doc(&["Main.", "@param x the x {@code y and on", "@return the rest"]),
        ["Main.", "the x y and on|@return the rest"]
    );
    let tags = ProjectTags::default();
    let text = "/**\n * Main.\n *  \u{e9} {@code y\n */\nclass A {}\n";
    let comments = comments_of("A.java", text).unwrap_or_default();
    let findings = read(&comments[0], &tags).findings;
    let message = "the inline tag `{@code` has no closing brace, so nothing marks the end of its text: close it";
    assert_eq!(
        findings,
        [Finding::new(LineNumber::new(3), "malformed-doc-comment", message, Severity::Error, CharColumn::new(7))]
    );
}

#[test]
fn a_snippet_has_markup_attributes_and_a_body_of_code() {
    // javadoc 25.0.5.1 produces these parts for this input.
    let blocks = doc(&[
        "One {@snippet",
        "  lang=java",
        "  file=\"x:y.txt\"} two.",
        "Three {@snippet lang=java :",
        "  int x = 1;",
        "  if (a) { b(); }",
        "} four.",
        "Five {@snippet lang=java : int a;",
        "  int b;",
        "} six.",
        "Seven {@snippet id='a:b' :",
        "x}.",
    ]);
    assert_eq!(
        blocks,
        [[
            "One  two.",
            "Three `   int x = 1;`|`   if (a) { b(); }`|` ` four.",
            "Five int a;`   int b;`|` ` six.",
            "Seven ` x`.",
        ]
        .join("|")]
    );
}

#[test]
fn each_line_feed_of_the_body_of_a_snippet_is_a_break() {
    // javadoc 25.0.5.1 retains the blank lines of the body in its code, which is `"\n\t  x();\n\n\n"`.
    // The line feed after the colon is markup, and each line feed of the body is a break, also the last one.
    assert_eq!(
        doc_kinds(&["Before {@snippet :", "", "\t  x();", "", "", "} afterwards."]),
        ["p:Before  c:  | c: \t  x(); | c:  | c:  | c:  p: afterwards. |"]
    );
}

#[test]
fn the_escapes_apply_outside_the_tags_of_literal_text() {
    // javadoc 25.0.5.1 produces these texts for this input.
    let blocks = doc(&[
        "Main.",
        "@@ escaped at, @* and a *@/ here, and {@@code x}, mid @@ and @* and @/ as written.",
        "@*star line {@code *@/ @@} {@literal *@/}.",
    ]);
    assert_eq!(
        blocks,
        [
            "Main.|@ escaped at, @* and a */ here, and {@code x}, mid @@ and @* and @/ as written.|*star line `*@/ @@` *@/."
        ]
    );
    // A Markdown comment has no escape sequences.
    assert_eq!(md(&["Main @@ and *@/."]), ["Main @@ and *@/."]);
}

#[test]
fn the_html_of_a_traditional_comment_produces_the_blocks() {
    // javadoc 25.0.5.1 produces these parts for this input.
    let text = concat!(
        "/**\n",
        " * <h2>The title</h2>\n",
        " * <p>Reads &amp; <i>more</i> &bogus; &lbrace;.\n",
        " * <ul>\n",
        " * <li>An item\n",
        " * </ul>\n",
        " * <blockquote>A quote</blockquote>\n",
        " * Line<br>break and <img src=\"i.png\" alt=\"the alt\"> image, <code>x {@link A}</code>, <tt>t</tt>, <kbd>k</kbd>, <samp>s</samp>.\n",
        " * <pre>{@code\n",
        " *   x = 1;\n",
        " * }</pre>\n",
        " * <table><tr><td>cell {@link A}</td></tr></table>\n",
        " * <script>no()</script>\n",
        " * <!-- tersely-off: -->\n",
        " * After.\n",
        " */\nint m09;\n",
    );
    assert_eq!(
        read_all(text),
        [
            (Scope::Heading(2), "The title".into()),
            (Scope::Paragraph, "Reads &amp; more &bogus; &lbrace;.".into()),
            (Scope::ListItem, "An item".into()),
            (Scope::BlockQuote, "A quote".into()),
            (Scope::Paragraph, "Line|break and  image, `x A`, t, `k`, `s`.".into()),
            (Scope::AltText, "the alt".into()),
            (Scope::Paragraph, "After.".into()),
        ]
    );
    let comment = comments_of("A.java", text).unwrap_or_default().remove(0);
    let output = read(&comment, &ProjectTags::default());
    assert_eq!(
        output.markup.get(&LineNumber::new(14)).map(Vec::as_slice),
        Some(["<!-- tersely-off: -->".to_string()].as_slice())
    );
    assert_eq!(output.lists, []);
}

#[test]
fn the_markdown_of_a_markdown_comment_produces_the_blocks() {
    // javadoc 25.0.5.1 produces these parts for this input.
    let lines = [
        "Returns [String#chars()] for [the text][String] and `x {@code no}`, but not [the docs].",
        "Also [String#copyValueOf(char\\[\\])], [A][], [java.base/] and [sic].",
        "A {@code y} and {@link A the *label*} here.",
        "",
        "# Heading",
        "",
        "Setext",
        "------",
        "",
        "- item one",
        "> quote",
        "",
        "![alt text](i.png) and <https://x.org> and \\*esc\\*.",
        "",
        "```",
        "@Override",
        "int size() {}",
        "```",
        "",
        "| a | b |",
        "|---|---|",
        "| c | d |",
        "",
        "<!-- note -->",
        "",
        "[the docs]: https://example.com",
        "  @since 9",
        "@param x the `x` value, see [String#chars()]",
        "@see A",
    ];
    let mut text = String::new();
    for line in lines {
        text.push_str("/// ");
        text.push_str(line);
        text.push('\n');
    }
    text.push_str("int m01(int x);\n");
    assert_eq!(read_all(&text), [
        (
            Scope::Paragraph,
            "Returns `String#chars()` for the text and `x {@code no}`, but not the docs.|Also `String#copyValueOf(char\\[\\])`, `A`, `java.base/` and `sic`.|A `y` and the label here.".into()
        ),
        (Scope::Heading(1), "Heading".into()),
        (Scope::Heading(2), "Setext".into()),
        (Scope::ListItem, "item one".into()),
        (Scope::BlockQuote, "quote".into()),
        (Scope::Paragraph, "and `https://x.org` and *esc*.".into()),
        (Scope::AltText, "alt text".into()),
        (Scope::Paragraph, "the `x` value, see `String#chars()`".into()),
    ]);
    let comment = comments_of("A.java", &text).unwrap_or_default().remove(0);
    let output = read(&comment, &ProjectTags::default());
    assert_eq!(
        output.markup.get(&LineNumber::new(24)).map(Vec::as_slice),
        Some(["<!-- note -->".to_string()].as_slice())
    );
    assert_eq!(
        output.skips.keys().map(|line_number| line_number.get()).collect::<Vec<_>>(),
        [15, 16, 17, 18, 20, 21, 22]
    );
    assert_eq!(output.lists.len(), 1);
}

#[test]
fn a_link_definition_applies_only_in_its_own_part() {
    // In javadoc 25.0.5.1, the definition of `[def]` in the part of `@return` resolves `[def]` only in that part.
    let blocks = md(&[
        "Text {@summary the `sum`} end [def].",
        "",
        "@return the [link][String] and [def]",
        "",
        "[def]: https://def.example",
    ]);
    assert_eq!(blocks, ["Text the `sum` end `def`.", "the link and def"]);
}

#[test]
fn a_prose_tag_in_code_is_code_and_a_tag_in_an_element_with_no_block_produces_none() {
    assert_eq!(doc(&["A <code>{@link Foo the label}</code> b <code>{@literal x}</code>."]), ["A `the label` b `x`."]);
    assert_eq!(
        doc(&["A.", "<pre>{@link Foo the label}</pre>", "<table><tr><td>{@summary s}</td></tr></table>"]),
        ["A."]
    );
}

#[test]
fn the_places_of_an_inline_tag_are_those_of_the_source() {
    let text = "/**\n * A {@link Foo the\n *   label} b.\n */\nint f();\n";
    let comment = comments_of("A.java", text).unwrap_or_default().remove(0);
    let output = read(&comment, &ProjectTags::default());
    let block_text: String = output.blocks[0].runs.iter().map(|run| run.text.as_str()).collect();
    let places: Vec<Option<Place>> = output.blocks[0].runs.iter().flat_map(|run| run.places.iter().copied()).collect();
    let place_of = |word: &str| block_text.find(word).map(|offset| places[offset]);
    assert_eq!(place_of("the"), Some(Some(Place::on(2, 16))));
    assert_eq!(place_of("label"), Some(Some(Place::on(3, 5))));
    assert_eq!(place_of("b."), Some(Some(Place::on(3, 12))));
}

#[test]
fn an_inline_tag_nests_only_in_a_label_a_summary_and_a_return() {
    assert_eq!(
        doc(&["A {@code {@link B}} and {@literal {@code c}} and {@summary s {@code d}}."]),
        ["A `{@link B}` and {@code c} and s `d`."]
    );
}

#[test]
fn the_rest_of_the_markdown_of_a_comment() {
    // Two trailing blanks end a line, and an unclosed backtick is text.
    // If a label has no definition and does not have the shape of a reference, the label is text.
    // A `<pre>` block of raw HTML produces no block.
    assert_eq!(md(&["One  ", "two `open and [the docs] [Map<K, V>]."]), ["One|two `open and [the docs] [Map<K, V>]."]);
    assert_eq!(md(&["Text.", "", "<pre>", "raw", "</pre>"]), ["Text."]);
}

#[test]
fn an_html_comment_of_a_traditional_comment_hides_its_tags() {
    // javadoc 25.0.5.1 reads `<!--` to the first `-->` after it as one comment, across lines, `{@` and `@return`.
    assert_eq!(doc(&["Head <!-- {@code oops --> tail.", "@return returned."]), ["Head  tail.", "returned."]);
    assert_eq!(read_source(&traditional(&["Head <!-- {@code oops --> tail."])).findings, []);
    assert_eq!(doc(&["Head <!--", "@return no tag here", "--> tail."]), ["Head  tail."]);
    assert_eq!(doc(&["Head <!--> {@code x} --> tail.", "@return r"]), ["Head  tail.", "r"]);
    // The reader stores the text of the comment as written in `markup`, where a directive can occur.
    let output = read_source(&traditional(&["Head <!-- {@literal keep} tersely-off: --> tail."]));
    assert_eq!(
        output.markup.get(&LineNumber::new(2)),
        Some(&vec!["<!-- {@literal keep} tersely-off: -->".to_string()])
    );
    // A `<!--` with no `-->` after it extends to the end of its part in the HTML Standard, which the spec follows.
    // javadoc 25.0.5.1 shows it as text, and the reader follows the spec.
    assert_eq!(doc(&["Head <!-- no end {@code x} here.", "@return r"]), ["Head", "r"]);
    // A comment hides a brace in the label of a link, in `{@summary}`, in `{@return}` and in `{@index}`.
    // The text of `{@code}`, `{@literal}` and an unknown tag is not HTML, so the first balancing brace closes the tag.
    assert_eq!(
        doc(&["A {@link A x <!-- } --> y} and {@summary b <!-- c}", "@return in comment --> d} tail."]),
        ["A x  y and b  d tail."]
    );
    assert_eq!(doc(&["A {@code x <!-- } --> y} tail."]), ["A `x <!-- ` --> y} tail."]);
    assert_eq!(doc(&["A {@foo x <!-- } --> y} tail."]), ["A x <!--  --> y} tail."]);
    // A Markdown comment has no such rule: javadoc 25.0.5.1 opens the tag inside the comment.
    assert_eq!(read_source(&markdown(&["Head <!-- {@code oops --> tail.", "@return r"])).findings.len(), 1);
}

#[test]
fn a_brace_in_a_code_span_of_a_markdown_text_closes_no_tag() {
    // javadoc 25.0.5.1 reads the first `}` as part of a code span of the summary and the second as the end of the tag.
    assert_eq!(md_kinds(&["See {@summary Text `}` after.} Next."]), ["p:See Text  c:} p: after. Next."]);
    assert_eq!(md_kinds(&["A {@link A `}` b} tail."]), ["p:A  c:} p: b tail."]);
    // The body of `{@code}` is not Markdown, so the brace in backticks closes the tag, as in javadoc 25.0.5.1.
    assert_eq!(md_kinds(&["A {@code a `}` b} tail."]), ["p:A  c:a ` p:` b} tail."]);
}

#[test]
fn a_quoted_value_of_a_snippet_contains_a_brace() {
    // javadoc 25.0.5.1 reads the attribute `id` as `x}y`, and `a();` as the body.
    assert_eq!(doc(&["Before {@snippet id=\"x}y\" :", " a();", "} afterwards."]), ["Before `  a();`|` ` afterwards."]);
    assert_eq!(doc_kinds(&["Before {@snippet id=\"a}b\"} afterwards."]), ["p:Before  afterwards. |"]);
    // A quoted value contains a line feed, and javadoc 25.0.5.1 reads `b();` as the body.
    assert_eq!(
        doc(&["Before {@snippet id=\"x", "y\" :", " b();", "} afterwards."]),
        ["Before `  b();`|` ` afterwards."]
    );
    // A quotation mark in the body has no meaning, so the brace in the string closes the tag, as in javadoc 25.0.5.1.
    assert_eq!(doc(&["Before {@snippet :", " s = \"}\";", "} afterwards."]), ["Before `  s = \"`\";|} afterwards."]);
    // An unclosed quotation mark hides the rest of the comment.
    // javadoc 25.0.5.1 reports the tag as invalid input.
    let output = read_source(&traditional(&["Before {@snippet id=\"x :", " a();", "} afterwards.", "@return r"]));
    assert_eq!(output.findings.len(), 1);
    assert_eq!(output.blocks.len(), 1);
}

#[derive(Debug, PartialEq, Eq)]
struct NestingOutcome {
    findings: Vec<(CharColumn, String)>,
    block_count: usize,
}

fn nesting_outcome(text: &str) -> NestingOutcome {
    let output = read_source(text);
    let findings = output.findings.iter().map(|finding| (finding.column, finding.message.to_string())).collect();
    NestingOutcome { findings, block_count: output.blocks.len() }
}

#[test]
fn inline_tags_nest_100_levels_and_the_level_past_the_limit_is_a_finding_at_its_opener() {
    let nested = |levels: usize| format!("/// {}x{}\nclass A {{}}\n", "{@summary ".repeat(levels), "}".repeat(levels));
    assert_eq!(nesting_outcome(&nested(100)), NestingOutcome { findings: vec![], block_count: 1 });
    // Level 101 opens at byte `4 + 100 * 10` of the line, and its column is one more than that number.
    let message =
        "the text nests more than 100 levels of inline tags, so the reader extracts no block from it: flatten it";
    assert_eq!(
        nesting_outcome(&nested(101)),
        NestingOutcome { findings: vec![(CharColumn::new(1005), message.to_string())], block_count: 0 }
    );
}

#[test]
fn a_comment_of_10000_levels_of_inline_tags_returns() {
    for open in ["{@summary ", "{@return ", "{@link A ", "{@index ", "{@code ", "{"] {
        let levels = 10_000;
        for text in [
            format!("/// {}x{}\nclass A {{}}\n", open.repeat(levels), "}".repeat(levels)),
            format!("/** {}x{} */\nclass A {{}}\n", open.repeat(levels), "}".repeat(levels)),
        ] {
            let outcome = nesting_outcome(&text);
            let is_nesting_tag = matches!(open, "{@summary " | "{@return " | "{@link A " | "{@index ");
            assert_eq!(outcome.findings.len(), usize::from(is_nesting_tag), "{open}");
        }
    }
}

#[test]
fn a_tag_in_an_attribute_or_a_link_title_is_markup_with_its_tag() {
    // javadoc 25.0.5.1 leaves the text of `{@literal}` in the attribute `title`, which is markup.
    assert_eq!(md_kinds(&["Reads <a title=\"{@literal attribute text}\">here</a> now."]), ["p:Reads here now."]);
    assert_eq!(md_kinds(&["Reads [this](x \"{@literal attribute text}\") now."]), ["p:Reads this now."]);
}

#[test]
fn the_alt_text_of_an_image_in_the_body_of_a_tag_is_alt_text() {
    // javadoc 25.0.5.1 retains the image in the label of the link, with its `alt`.
    let alt = (Scope::AltText, "description here".to_string());
    let label = (Scope::Paragraph, "See the  label now.".to_string());
    assert_eq!(
        read_all(&traditional(&["See {@link A the <img src=x alt=\"description here\"> label} now."])),
        [label.clone(), alt.clone()]
    );
    assert_eq!(read_all(&markdown(&["See {@link A the ![description here](x.png) label} now."])), [label, alt]);
    // An image inside the alt text of an image contributes its own alt text.
    // javadoc 25.0.5.1 shows "outer inner end".
    assert_eq!(
        read_all(&markdown(&["Before ![outer ![inner](inner.png) end](outer.png) after."])),
        [(Scope::Paragraph, "Before  after.".into()), (Scope::AltText, "outer inner end".into())]
    );
}

#[test]
fn a_tag_in_an_html_code_element_of_markdown_is_code() {
    // javadoc 25.0.5.1 shows `a &lt; b` as written inside `<code>`.
    assert_eq!(md_kinds(&["Before <code>{@literal a &lt; b}</code> now."]), ["p:Before  c:a &lt; b p: now."]);
    assert_eq!(
        md(&["A <code>x {@link A the label}</code> and <KBD>k</KBD> and <samp>s</samp>."]),
        ["A `x the label` and `k` and `s`."]
    );
}

#[test]
fn quotes_and_lists_nest_100_levels_and_the_level_past_the_limit_is_a_finding_at_its_opener() {
    let message = "the text nests more than 100 levels of block quotes or lists, so the reader extracts no block from it: flatten it";
    let html =
        |levels: usize| format!("/** {}x{} */\nclass A {{}}\n", "<ul><li>".repeat(levels), "</ul>".repeat(levels));
    assert_eq!(nesting_outcome(&html(100)), NestingOutcome { findings: vec![], block_count: 1 });
    // The list of level 101 opens at byte `4 + 100 * 8` of the line, and its column is one more than that number.
    assert_eq!(
        nesting_outcome(&html(101)),
        NestingOutcome { findings: vec![(CharColumn::new(805), message.to_string())], block_count: 0 }
    );
    let quotes = |levels: usize| format!("/// {}x\nclass A {{}}\n", "> ".repeat(levels));
    assert_eq!(nesting_outcome(&quotes(100)), NestingOutcome { findings: vec![], block_count: 1 });
    assert_eq!(
        nesting_outcome(&quotes(101)),
        NestingOutcome { findings: vec![(CharColumn::new(205), message.to_string())], block_count: 0 }
    );
    // Other elements do not count toward the limit, because an element such as `<p>` stays open with no end tag.
    assert_eq!(nesting_outcome(&format!("/** {}x */\nclass A {{}}\n", "<p>a".repeat(200))).findings, []);
}

#[test]
fn a_comment_of_10000_levels_of_quotes_or_lists_returns() {
    let levels = 10_000;
    let texts = [
        format!("/** {}x{} */\nclass A {{}}\n", "<blockquote>".repeat(levels), "</blockquote>".repeat(levels)),
        format!("/** {}x{} */\nclass A {{}}\n", "<ol><li>".repeat(levels), "</ol>".repeat(levels)),
        format!("/** {}x{} */\nclass A {{}}\n", "<dl><dd>".repeat(levels), "</dl>".repeat(levels)),
        format!("/// {}x\nclass A {{}}\n", "> ".repeat(levels)),
        format!("/// {}x\nclass A {{}}\n", "- ".repeat(levels)),
        format!("/// {}x{}\nclass A {{}}\n", "<blockquote>".repeat(levels), "</blockquote>".repeat(levels)),
    ];
    for text in texts {
        let outcome = nesting_outcome(&text);
        assert_eq!((outcome.findings.len(), outcome.block_count), (1, 0), "{}", &text[..20]);
    }
}

#[test]
fn the_blanks_after_the_name_or_the_value_of_a_block_tag_start_no_code() {
    // In these three comments, javadoc 25.0.5.1 produces `prose on this line.` as the description.
    assert_eq!(md(&["Main.", "@return     prose on this line."]), ["Main.", "prose on this line."]);
    assert_eq!(md(&["Main.", "@param x     prose on this line."]), ["Main.", "prose on this line."]);
    assert_eq!(md(&["Main.", "@custom     prose on this line."]), ["Main.", "prose on this line."]);
    // A body that starts on the next line with an indent of four is code, as javadoc 25.0.5.1 shows it.
    let output = read_source(&markdown(&["@return", "    {@literal words} which show."]));
    assert_eq!(
        (output.blocks.len(), output.skips.keys().map(|line_number| line_number.get()).collect::<Vec<_>>()),
        (0, vec![2])
    );
}

#[test]
fn a_line_of_a_unicode_space_contains_text_in_markdown() {
    // CommonMark treats a line of blanks as a blank line.
    // javadoc 25.0.5.1 retains a line that consists of an em space as text.
    assert_eq!(md(&["  ", "  \u{2003}", "     code", "  plain"]), ["\u{2003}|code|plain"]);
}

#[test]
fn a_name_and_a_value_accept_decimal_digits_only() {
    // javadoc 25.0.5.1 reads `a²` as the name `a` and the description `² text`.
    // It reads `a٣` (an Arabic-Indic digit) as a name.
    assert_eq!(doc(&["Text.", "@param a\u{b2} text", "@param a\u{663} digit"]), ["Text.", "\u{b2} text", "digit"]);
    // A tag name ends the same way: javadoc 25.0.5.1 reads `@x²` as the tag `x` with the description `² no.`.
    let tags = ProjectTags::new(vec!["x".into(), "y\u{663}".into()], Vec::new(), Vec::new());
    let text = traditional(&["Text.", "@x\u{b2} no.", "@y\u{663} yes."]);
    let block_texts: Vec<String> = read_with(&text, &tags).into_iter().map(|(_, block_text)| block_text).collect();
    assert_eq!(block_texts, ["Text.", "\u{b2} no.", "yes."]);
}

#[test]
fn an_empty_alt_attribute_produces_no_alt_text() {
    // In HTML and in javadoc 25.0.5.1, `alt` is empty, and `x` is the value of `src`.
    assert_eq!(
        read_all(&traditional(&["Before <img alt src=x> after."])),
        [(Scope::Paragraph, "Before  after.".into())]
    );
    assert_eq!(
        read_all(&traditional(&["Before <img alt = \"the alt\" src=x> after."])),
        [(Scope::Paragraph, "Before  after.".into()), (Scope::AltText, "the alt".into())]
    );
}

#[test]
fn a_line_break_inside_a_code_element_is_a_break() {
    // javadoc 25.0.5.1 retains the `<br>` inside `<code>`.
    assert_eq!(doc_kinds(&["Before <code>left<br>right</code> after."]), ["p:Before  c:left | c:right p: after. |"]);
}

#[test]
fn a_character_reference_stays_as_written_inside_a_code_element() {
    // javadoc 25.0.5.1 decodes no character reference, so each one stays as written, in `<code>` as in `{@code}`.
    assert_eq!(
        doc(&["Use <code>first &lt; second</code> and <code>&amp;</code> and {@code a &lt; b} now."]),
        ["Use `first &lt; second` and `&amp;` and `a &lt; b` now."]
    );
}

#[test]
fn backticks_of_a_traditional_comment_are_text() {
    // A traditional comment is HTML, whose grammar has no backtick, and javadoc 25.0.5.1 shows the backticks as text.
    assert_eq!(doc_kinds(&["Use `example` here."]), ["p:Use `example` here. |"]);
}

#[test]
fn the_plain_text_of_a_block_tag_is_a_paragraph_and_its_markup_retains_its_scopes() {
    // javadoc 25.0.5.1 renders the description of `@return` as a list.
    // The reader retains the scopes of HTML and Markdown.
    assert_eq!(
        read_all(&markdown(&["Main.", "@return - List item"])),
        [(Scope::Paragraph, "Main.".into()), (Scope::ListItem, "List item".into())]
    );
    assert_eq!(
        read_all(&traditional(&[
            "Main.",
            "@return the text <ul><li>an item</ul> and <blockquote>a quote</blockquote>"
        ])),
        [
            (Scope::Paragraph, "Main.".into()),
            (Scope::Paragraph, "the text".into()),
            (Scope::ListItem, "an item".into()),
            (Scope::Paragraph, "and".into()),
            (Scope::BlockQuote, "a quote".into()),
        ]
    );
}

#[test]
fn the_values_of_hidden_inherit_doc_and_a_system_property() {
    // The spec defines `@hidden` with no content, so the text after it is prose.
    assert_eq!(doc(&["Main.", "@hidden the text of hidden"]), ["Main.", "the text of hidden"]);
    assert_eq!(doc_kinds(&["A {@inheritDoc Supertype} and {@systemProperty a.b} c."]), ["p:A  and  c:a.b p: c. |"]);
}

#[test]
fn the_attributes_of_a_snippet_and_the_escapes_in_tags_of_text_as_written() {
    // A value can be a bare name, an integer, an identifier, or a quoted value over two lines.
    assert_eq!(doc(&["A {@snippet bare id=12 lang=java :", " x();", "} b."]), ["A `  x();`|` ` b."]);
    assert_eq!(doc(&["A {@snippet id='a", "b' :", " x();", "} b."]), ["A `  x();`|` ` b."]);
    // The escapes stay as written in `{@snippet}` and in an unknown inline tag.
    assert_eq!(
        doc(&["A {@snippet :", " a *@/ @@ b", "} and {@foo *@/ @@} c."]),
        ["A `  a *@/ @@ b`|` ` and *@/ @@ c."]
    );
}

#[test]
fn a_link_definition_in_the_body_of_a_markdown_tag_applies_only_there() {
    // The body of `{@summary}` is a Markdown text of its own, with its own link definitions.
    let blocks = md(&["See [the docs] and {@summary the [the docs]", "", "[the docs]: https://x.example}."]);
    assert_eq!(blocks, ["See [the docs] and the the docs."]);
    let blocks = md(&["See [the docs] and {@summary the [the docs]}.", "", "[the docs]: https://x.example"]);
    assert_eq!(blocks, ["See the docs and the [the docs]."]);
}

#[test]
fn a_name_of_the_standard_doclet_retains_its_reading() {
    // The configuration rejects such a name, and the reader retains its reading for an inline tag as for a block tag.
    let tags = ProjectTags::new(vec!["code".into()], Vec::new(), vec!["return".into()]);
    let text = traditional(&["Main {@code x}.", "@return the r"]);
    let block_texts: Vec<String> = read_with(&text, &tags).into_iter().map(|(_, block_text)| block_text).collect();
    assert_eq!(block_texts, ["Main `x`.", "the r"]);
}

#[test]
fn the_markup_of_markdown_retains_its_kinds() {
    // The `\\` of an escape and the angle brackets of an autolink are markup, which produces no run.
    assert_eq!(
        md_kinds(&["A [link](https://x \"T\") and <b class=\"c\">bold</b> and \\*not\\* and <https://x.org>."]),
        ["p:A link and bold and *not* and  c:https://x.org p:."]
    );
    // The brackets, including the `[]` of `[Ref][]`, are markup, which produces no run.
    assert_eq!(
        md_kinds(&["See [String] and [A][] and [the text][String]."]),
        ["p:See  c:String p: and  c:A p: and the text."]
    );
    assert_eq!(md_kinds(&["See [the docs].", "", "[the docs]: https://x.example"]), ["p:See the docs."]);
}

#[test]
fn the_html_headings_and_the_elements_that_end_or_hide_a_block() {
    let lines: Vec<String> = (1..=6).map(|level| format!("<h{level}>Title {level}</h{level}>")).collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let blocks = read_all(&traditional(&lines));
    let expected: Vec<(Scope, String)> =
        (1..=6).map(|level| (Scope::Heading(level), format!("Title {level}"))).collect();
    assert_eq!(blocks, expected);
    let block_enders = "address article aside body caption center col colgroup dd details dialog dir div dl dt \
                        fieldset figcaption figure footer form head header hgroup hr html legend main menu nav ol \
                        optgroup option p search section summary tbody td tfoot th thead title tr ul";
    for name in block_enders.split_whitespace() {
        let blocks = doc(&[&format!("One <{name}>two")]);
        assert_eq!(blocks, ["One", "two"], "{name}");
    }
    for name in ["script", "style"] {
        assert_eq!(doc(&[&format!("One <{name}>two</{name}> three")]), ["One  three"], "{name}");
    }
    // The text of every other element is prose, also that of an obsolete one.
    for name in "textarea template svg math iframe noembed noframes noscript xmp".split(' ') {
        assert_eq!(doc(&[&format!("One <{name}>two</{name}> three")]), ["One two three"], "{name}");
    }
    // `table` is in both `BLOCK_ELEMENTS` and `SKIPPED_ELEMENTS`, so it also ends the block before it.
    assert_eq!(doc(&["One <table><tr><td>two</td></tr></table> three"]), ["One", "three"]);
    // `pre` ends the block before it too, and the reader of Javadoc hides the text of `pre`.
    assert_eq!(doc(&["One:", "<pre>", "two();", "</pre>", "Three."]), ["One:", "Three."]);
    assert_eq!(doc(&["One <plaintext>two"]), ["One two"]);
}

#[test]
fn a_heading_in_a_list_retains_its_scope_and_a_nested_list_uses_the_outermost() {
    // A `Prose` part has the scope of the innermost heading, or else of the outermost list item or block quote.
    assert_eq!(
        read_all(&traditional(&["<ul><li><h3>Head</h3><blockquote>quoted</blockquote></ul>"])),
        [(Scope::Heading(3), "Head".into()), (Scope::ListItem, "quoted".into())]
    );
    assert_eq!(
        read_all(&markdown(&["> - item in a quote", ">", ">   > quote in the item", "", "- # Head"])),
        [
            (Scope::BlockQuote, "item in a quote".into()),
            (Scope::BlockQuote, "quote in the item".into()),
            (Scope::Heading(1), "Head".into()),
        ]
    );
}

#[test]
fn the_html_of_a_traditional_comment_is_tokenized_as_the_html_standard_does() {
    // The spec says HTML 5, so each `<` below has the meaning that the tokenizer of the HTML Standard assigns to it.
    // javadoc 25.0.5.1 reads each of them as text, and the reader follows the spec.
    for (text, expected) in [
        // A tag that opens at `<` and a name extends to its `>`, so `x<y z>` is a tag.
        ("w1 x<y z> w2", "w1 x w2"),
        ("w1 Map<K, V> w2", "w1 Map w2"),
        ("w1 <foo-bar>w2</foo-bar> w3", "w1 w2 w3"),
        // A `<` before a character that is not an ASCII letter, `!`, `/` or `?` is text.
        ("w1 <\u{e9}> w2", "w1 <\u{e9}> w2"),
        ("w1 a < b w2", "w1 a < b w2"),
        ("w1 <> w2", "w1 <> w2"),
        // A comment extends to its end, and `<?`, `<!x`, `</ x` and `<![CDATA[` start a comment.
        ("w1 <?php echo ?> w2", "w1  w2"),
        ("w1 <!x> w2", "w1  w2"),
        ("w1 </ x> w2", "w1  w2"),
        ("w1 <![CDATA[ cdata text ]]> w2", "w1  w2"),
        // A tag with no `>` extends to the end of the input.
        ("w1 <b w2 end", "w1"),
        ("w1 if x<y. w2 after and more.", "w1 if x"),
    ] {
        assert_eq!(doc(&[text]), [expected], "{text}");
    }
    assert_eq!(doc(&["w1 <!-- note --> w2"]), ["w1  w2"]);
    assert_eq!(doc(&["w1 <!-- no end w2", "w3"]), ["w1"]);
    // A tag with an inline tag in an attribute value is whole.
    assert_eq!(doc(&["w1 <a href=\"{@docRoot}/x\">t</a> w2"]), ["w1 t w2"]);
    // A block element ends the block after a `<` that is text.
    assert_eq!(doc(&["w1 a < b.", "<p>w2 after."]), ["w1 a < b.", "w2 after."]);
}

#[test]
fn a_character_reference_is_decoded_in_markdown_text_and_nowhere_in_html() {
    // javadoc 25.0.5.1 decodes no character reference in HTML.
    assert_eq!(
        doc(&["a?x=1&sect=2&para=3&notify=4&copy=5 and &hellip; &amp; &#x41 &amp &foo; &#65;."]),
        ["a?x=1&sect=2&para=3&notify=4&copy=5 and &hellip; &amp; &#x41 &amp &foo; &#65;."]
    );
    // commonmark-java 0.22.0 decodes the character references of the HTML5 table in text.
    // It requires the semicolon.
    assert_eq!(md(&["a &hellip; &amp; &#x41; &foo; &#x41 &amp done."]), ["a \u{2026} & A &foo; &#x41 &amp done."]);
    // An HTML block of a Markdown comment is HTML, so its character references stay as written.
    assert_eq!(md(&["<div>", "a &amp; b", "</div>"]), ["a &amp; b"]);
}

#[test]
fn a_blank_in_the_reference_of_a_link_ends_it_but_in_parentheses() {
    // The spec allows a blank only in a parameter list.
    // So in `Map<K, V> the label`, `Map<K,` is the reference and `V> the label` is the label.
    assert_eq!(doc(&["A {@link java.util.Map<String, Integer> label two} b."]), ["A Integer> label two b."]);
    assert_eq!(doc(&["A {@link Foo#a(int, int) the label} b."]), ["A the label b."]);
    assert_eq!(doc(&["A {@link Foo#a(int, int)} b."]), ["A `Foo#a(int, int)` b."]);
    assert_eq!(doc(&["Main.", "@see Map<K, V> the label"]), ["Main.", "V> the label"]);
}

#[test]
fn a_tag_name_ends_before_a_dollar_and_contains_a_middle_dot() {
    // javadoc 25.0.5.1 reads `@a$b four` as the tag `a` and the text `$b four`, and `@a\u{b7}b` as one tag.
    assert_eq!(doc(&["Main.", "@a$b four"]), ["Main.", "$b four"]);
    assert_eq!(doc(&["Main.", "@a\u{b7}b four"]), ["Main.", "four"]);
    assert_eq!(doc(&["Main {@a$b four} and {@a\u{b7}b five}."]), ["Main $b four and five."]);
}

#[test]
fn the_description_of_an_index_is_a_block_of_prose() {
    assert_eq!(
        doc(&["The {@index JVM Java Virtual Machine} and {@index \"hash table\" a {@code Map} like} run."]),
        ["The JVM and hash table run.", "Java Virtual Machine", "a `Map` like"]
    );
    // A phrase with no closing quotation mark is a word that starts with the quotation mark.
    // The rest is the description.
    assert_eq!(
        doc(&["Then {@index \"unclosed phrase} and {@link Foo the label}."]),
        ["Then \"unclosed and the label.", "phrase"]
    );
    assert_eq!(doc(&["Then {@index word} ends."]), ["Then word ends."]);
    // The word is code inside `<code>`, but the description is a text of its own.
    assert_eq!(doc(&["Then <code>{@index word a description}</code> ends."]), ["Then `word` ends.", "a description"]);
}

#[test]
fn the_label_of_see_and_the_title_of_spec_are_prose_and_the_reference_is_not() {
    assert_eq!(doc(&["Main.", "@see java.util.List"]), ["Main."]);
    assert_eq!(doc(&["Main.", "@see Foo#a(int, int)"]), ["Main."]);
    assert_eq!(
        doc(&["Main.", "@see Foo#a(int, int) the label", "  on two lines"]),
        ["Main.", "the label|on two lines"]
    );
    assert_eq!(doc(&["Main.", "@see \"A string\""]), ["Main.", "A string"]);
    assert_eq!(doc(&["Main.", "@see <a href=\"https://x.example\">The site</a>"]), ["Main.", "The site"]);
    assert_eq!(doc(&["Main.", "@spec https://x.example"]), ["Main."]);
    assert_eq!(doc(&["Main.", "@spec https://x.example The title"]), ["Main.", "The title"]);
    // A URL contains no blank, so the title remains prose after an unclosed parenthesis in the URL.
    assert_eq!(doc(&["Main.", "@spec https://x.example/a(b The title"]), ["Main.", "The title"]);
    assert_eq!(doc(&["Main.", "@spec https://x.example/Foo_(bar) The title"]), ["Main.", "The title"]);
    assert_eq!(md(&["Main.", "@see Foo the *label*"]), ["Main.", "the label"]);
}

#[test]
fn the_text_on_the_line_of_the_colon_of_a_snippet_is_prose() {
    // javadoc 25.0.5.1 reads `{@snippet : text` as an invalid tag and the text after it.
    // The spec starts the body after the first line feed that follows the colon.
    assert_eq!(
        doc_kinds(&["A {@snippet lang=java : on the line", "  int b;", "} six."]),
        ["p:A  p:on the line c:   int b; | c:  p: six. |"]
    );
}

#[test]
fn a_label_that_javadoc_reads_as_a_reference_or_not() {
    // javadoc 25.0.5.1 reads none of these labels as a reference.
    for label in [
        "null",
        "true",
        "false",
        "class",
        "this",
        "new",
        "default",
        "package",
        "Foo.class",
        "Foo.this",
        "java.int",
        "#int",
        "x#class",
        "#this",
        "_",
        "Foo#a(int,)",
        "Foo#a(,)",
    ] {
        assert_eq!(md(&[&format!("See [{label}].")]), [format!("See [{label}].")], "{label}");
    }
    // The spec allows no blank outside a parameter list, so these labels are not references, although javadoc 25.0.5.1
    // reads them as references.
    for label in ["Foo##x y", "Map<K, V>", "List<? extends Number>", "a. b"] {
        assert_eq!(md(&[&format!("See [{label}].")]), [format!("See [{label}].")], "{label}");
    }
    assert_eq!(md(&["See [int], [Foo#a(int x)] and [x##]."]), ["See `int`, `Foo#a(int x)` and `x##`."]);
}

#[test]
fn a_table_after_a_line_of_a_paragraph_ends_the_paragraph_as_in_gfm() {
    // The spec says that tables use the syntax of GFM, and a table of GFM can follow a line of a paragraph.
    // javadoc 25.0.5.1 shows `Para text before` and the three lines after it as one paragraph, as commonmark-java
    // 0.22.0 reads them.
    // The reader follows the spec.
    assert_eq!(md(&["Para text before", "| a | b |", "|---|---|", "| 1 | 2 |"]), ["Para text before"]);
    assert_eq!(md(&["Para.", "", "| a | b |", "|---|---|", "| 1 | 2 |", "", "After."]), ["Para.", "After."]);
    // An emphasis or a setext underline after the rows changes nothing: the rows belong to the table.
    assert_eq!(md(&["Intro *open", "| a |", "|---|", "close* tail."]), ["Intro *open"]);
    assert_eq!(md(&["Intro", "| a |", "|---|", "tail", "=====", "More."]), ["Intro"]);
}

#[test]
fn type_arguments_in_the_name_of_a_reference_are_code() {
    // comrak reads `<T>` as inline HTML, and the whole name of a reference is code.
    assert_eq!(
        md_kinds(&["See [List<T>] and [Map<K,V>#get(Object)] and [A<B>][] and [the text][List<T>]."]),
        ["p:See  c:List<T> p: and  c:Map<K,V>#get(Object) p: and  c:A<B> p: and the text."]
    );
}
