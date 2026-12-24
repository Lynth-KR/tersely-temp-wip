// SPDX-License-Identifier: MIT
//! These are the tests of the reader of KDoc comments.
//! The tokens and the contents that a test expects are those of `KDocLexer` and `getContent` of the Kotlin compiler
//! 2.5.0 for its input.
//! A comment of the test states each exception.

use super::*;
use crate::parse::comments_of;
use crate::parse::extract::CommentKind;
use crate::parse::ir::blocks::Kind;
use crate::parse::ir::map::Scope;
use crate::text::position::LineNumber;

/// Returns the blocks of each doc comment of the Kotlin source `text`, with the tags `tags`.
fn read_with(text: &str, tags: &ProjectTags) -> Vec<ReaderOutput> {
    comments_of("a.kt", text)
        .unwrap_or_default()
        .iter()
        .filter(|comment| comment.kind == CommentKind::Doc)
        .map(|comment| read(comment, tags))
        .collect()
}

/// Returns the scope and the text of each block.
/// Masked text is in backticks, dropped text is absent, and a break is `|`.
fn scoped_texts(outputs: &[ReaderOutput]) -> Vec<(Scope, String)> {
    let mut blocks = Vec::new();
    for output in outputs {
        for block in &output.blocks {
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

fn texts(text: &str) -> Vec<String> {
    scoped_texts(&read_with(text, &ProjectTags::default())).into_iter().map(|(_, text)| text).collect()
}

/// Returns the texts of a comment whose lines are `lines`, each after ` * `.
fn comment_texts(lines: &[&str]) -> Vec<String> {
    texts(&comment(lines))
}

fn comment(lines: &[&str]) -> String {
    let mut text = "/**\n".to_string();
    for line in lines {
        text.push_str(" * ");
        text.push_str(line);
        text.push('\n');
    }
    text.push_str(" */\nfun f() {}\n");
    text
}

fn strings(names: &[&str]) -> Vec<String> {
    names.iter().map(ToString::to_string).collect()
}

fn tokens_of(text: &str) -> Vec<(TokenKind, &str)> {
    lexer::tokens(text, accepts_subject).into_iter().map(|token| (token.kind, &text[token.range])).collect()
}

/// Returns the name and the content of each part of the comment `text`, as `getContent` builds them.
fn contents(text: &str) -> Vec<(String, String)> {
    let raw = Source { text: text.to_string(), places: vec![None; text.len()] };
    let tokens = lexer::tokens(text, accepts_subject);
    comment_parts(&tokens)
        .into_iter()
        .map(|part| {
            let name = part.tag_index.map_or(String::new(), |at| text[tokens[at].range.clone()].to_string());
            let subject = if accepts_subject(&name) { TagSubject::Reference } else { TagSubject::Absent };
            let content = content_of(&raw, &tokens[part.token_range], subject);
            (name, content.text)
        })
        .collect()
}

#[test]
fn two_stars_open_a_doc_comment_and_a_third_star_is_text() {
    let source =
        "/** A. */\nval a = 1\n/*** B. */\nval b = 1\n/***/\nval c = 1\n/**/\nval d = 1\n/* E. */\nval e = 1\n";
    // The third star of `/***` is the marker of a list item.
    assert_eq!(texts(source), ["A.", "B."]);
    assert_eq!(read_with(source, &ProjectTags::default()).len(), 3);
}

#[test]
fn a_doc_comment_after_code_and_each_of_two_in_a_row_are_read() {
    // Dokka documents a declaration with the last of two doc comments, and the reader reads both.
    assert_eq!(
        texts("val a = 1 /** After code. */\n/** First. */\n/** Second. */\nfun f() {}\n"),
        ["After code.", "First.", "Second."]
    );
}

#[test]
fn a_nested_comment_stays_in_the_text() {
    assert_eq!(texts("/** Outer /* inner */ still doc. */\nfun f() {}\n"), ["Outer /* inner */ still doc."]);
}

#[test]
fn the_margin_of_blanks_and_stars_is_stripped_and_each_byte_retains_its_place() {
    let source = "class A {\n    /**\n     ** Two stars.\n     *  Three blanks.\n     */\n    fun f() {}\n}\n";
    let outputs = read_with(source, &ProjectTags::default());
    assert_eq!(scoped_texts(&outputs), [(Scope::Paragraph, "Two stars.|Three blanks.".to_string())]);
    let first = &outputs[0].blocks[0].runs[0];
    assert_eq!(first.places[0].map(|place| (place.line.get(), place.offset.get())), Some((3, 8)));
}

#[test]
fn the_first_text_of_a_line_loses_its_blanks_unless_it_is_indented_four_blanks() {
    let text = "/**\n * - Item\n *     - Nested\n *\n *   Next paragraph.\n */";
    assert_eq!(contents(text), [(String::new(), "- Item\n     - Nested\n\nNext paragraph.".to_string())]);
    // The nested item stays in the outer item, and the second paragraph is outside the list.
    assert_eq!(texts(&format!("{text}\nfun f() {{}}\n")), ["Item", "Nested", "Next paragraph."]);
}

#[test]
fn a_line_without_a_star_retains_no_blank_at_its_start() {
    let text = "/**\n First.\n      Indented.\n */";
    assert_eq!(contents(text), [(String::new(), "First.\nIndented.".to_string())]);
}

#[test]
fn a_code_block_loses_the_indent_of_its_lines_and_an_indented_one_receives_four_blanks() {
    let text = "/**\n * Text.\n *\n *     code\n *       more\n *\n * ```kotlin\n *   val x = 1\n * ```\n */";
    assert_eq!(
        contents(text),
        [(String::new(), "Text.\n\n    code\n      more\n\n```kotlin\nval x = 1\n```".to_string())]
    );
    assert_eq!(texts(&format!("{text}\nfun f() {{}}\n")), ["Text."]);
}

#[test]
fn an_indented_code_block_after_a_paragraph_requires_a_blank_line() {
    let text = "/**\n * Text.\n *     not code\n *\n *     code\n */";
    let code: Vec<&str> = tokens_of(text)
        .into_iter()
        .filter(|(kind, _)| *kind == TokenKind::CodeBlockText)
        .map(|(_, text)| text)
        .collect();
    assert_eq!(code, ["     code"]);
}

#[test]
fn a_fence_closes_at_the_same_character_and_length_and_a_span_needs_a_close_before_a_blank_line() {
    let text = "/**\n * ````\n * ```\n * ````\n * `c` d\n * `a\n *\n * b\n */";
    let kinds: Vec<(TokenKind, &str)> = tokens_of(text)
        .into_iter()
        .filter(|(kind, _)| matches!(kind, TokenKind::CodeBlockText | TokenKind::CodeSpanText | TokenKind::Text))
        .collect();
    assert_eq!(
        kinds,
        [
            (TokenKind::Text, " ````"),
            (TokenKind::CodeBlockText, " ```"),
            (TokenKind::Text, " ````"),
            (TokenKind::Text, " `"),
            (TokenKind::CodeSpanText, "c"),
            (TokenKind::Text, "` d"),
            (TokenKind::Text, " `a"),
            (TokenKind::Text, " b"),
        ]
    );
}

#[test]
fn a_link_of_a_name_is_one_token_unless_a_bracket_or_a_parenthesis_follows() {
    let text = "/** [a.b] [`x y`][c] [d](e) \\[f\\] (g) */";
    let kinds: Vec<(TokenKind, &str)> =
        tokens_of(text).into_iter().filter(|(kind, _)| *kind != TokenKind::Text).collect();
    assert_eq!(
        kinds,
        [
            (TokenKind::Start, "/**"),
            (TokenKind::MarkdownLink, "[a.b]"),
            (TokenKind::CodeSpanText, "x y"),
            (TokenKind::MarkdownLink, "[c]"),
            (TokenKind::LeftParen, "("),
            (TokenKind::RightParen, ")"),
            (TokenKind::EscapedChar, "\\["),
            (TokenKind::EscapedChar, "\\]"),
            (TokenKind::LeftParen, "("),
            (TokenKind::RightParen, ")"),
            (TokenKind::End, "*/"),
        ]
    );
}

#[test]
fn a_block_tag_starts_a_line_and_ends_the_part_before_it() {
    let text = "/**\n * Main @param x here.\n * @param x The x,\n *   more.\n * @return The sum.\n */";
    // The star and the blank before the next tag stay in the main description, so it ends with a line feed.
    assert_eq!(
        contents(text),
        [
            (String::new(), "Main @param x here.\n".to_string()),
            ("@param".to_string(), "The x,\nmore.".to_string()),
            ("@return".to_string(), "The sum.".to_string()),
        ]
    );
}

#[test]
fn a_tag_right_after_the_opener_leaves_the_main_description_empty() {
    assert_eq!(
        contents("/**@param x The x. */"),
        [(String::new(), String::new()), ("@param".to_string(), "The x.".to_string())]
    );
}

#[test]
fn the_name_of_a_tag_starts_with_a_letter_of_java() {
    // `[:jletter:]` contains the letter U+00E9 and does not contain the symbol U+221A.
    assert_eq!(
        contents("/**\n * @\u{e9}t\u{e9} First.\n * @\u{221a}x Second.\n */"),
        [(String::new(), String::new()), ("@\u{e9}t\u{e9}".to_string(), "First.\n@\u{221a}x Second.".to_string())]
    );
}

#[test]
fn a_tag_on_a_line_without_a_star_starts_a_part() {
    // The lexer reads such a line as text, and the page "KDoc syntax" says that a block tag begins a line.
    assert_eq!(
        contents("/**\n Main.\n @param x The x.\n */"),
        [(String::new(), "Main.".to_string()), ("@param".to_string(), "The x.".to_string())]
    );
}

#[test]
fn a_line_of_a_fence_starts_no_tag_with_and_without_a_star() {
    for margin in [" ", " * "] {
        let lines = ["Main.", "```", "@Test", "fun x() {}", "```", "After.", "@param x The x."];
        let text = format!("/**\n{}\n */", lines.map(|line| format!("{margin}{line}")).join("\n"));
        let parts = contents(&text);
        assert_eq!(parts.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["", "@param"]);
        assert_eq!(parts[0].1.trim_end(), "Main.\n```\n@Test\nfun x() {}\n```\nAfter.");
        assert_eq!(parts[1].1, "The x.");
    }
}

#[test]
fn the_subject_of_a_tag_with_a_reference_is_stripped_and_other_tags_retain_their_first_link() {
    assert_eq!(
        comment_texts(&[
            "@param x The x.",
            "@param [y] The y.",
            "@PARAM `a b`.c The c.",
            "@throws IllegalStateException When it fails.",
            "@see Other.call For more.",
            "@sample com.example.sample Shows it.",
            "@property p The p.",
            "@return[label] The label.",
            "@receiver The receiver.",
            "@constructor Makes one.",
            "@suppress Hidden.",
        ]),
        [
            "The x.",
            "The y.",
            "The c.",
            "When it fails.",
            "For more.",
            "Shows it.",
            "The p.",
            "`label` The label.",
            "The receiver.",
            "Makes one.",
            "Hidden."
        ]
    );
}

#[test]
fn a_tag_on_its_own_line_reads_no_subject_from_the_next_line() {
    assert_eq!(comment_texts(&["@param", "x The x."]), ["x The x."]);
}

#[test]
fn author_and_since_produce_no_block_and_an_unknown_tag_is_prose() {
    assert_eq!(
        comment_texts(&["@author Jane Doe", "@since 1.2", "@Since 1.3", "@deprecated Use g.", "@custom Text."]),
        ["Use g.", "Text."]
    );
}

#[test]
fn a_tag_in_code_is_code() {
    assert_eq!(comment_texts(&["Text.", "", "```", "@param x", "```", "", "    @return y"]), ["Text."]);
}

#[test]
fn a_name_in_a_cell_of_an_html_table_is_not_part_of_the_paragraph() {
    assert_eq!(comment_texts(&["Text <table><tr><td>[Foo] is.</td></tr></table> ends."]), ["Text  ends."]);
}

#[test]
fn a_name_in_brackets_is_code_and_other_brackets_stay() {
    assert_eq!(
        comment_texts(&["See [Foo.bar], [text][Foo], [not a name!], [`weird name`] and [a link](https://a.b)."]),
        ["See `Foo.bar`, text, [not a name!], ``weird name`` and a link."]
    );
}

#[test]
fn math_and_footnotes_are_prose_and_alert_markers_tables_and_autolinks_are_no_prose() {
    assert_eq!(
        comment_texts(&[
            "> [!NOTE]",
            "> Body.",
            "",
            "Math $x$, ~~struck~~ and www.example.com.",
            "",
            "Note[^1].",
            "",
            "[^1]: The note.",
            "",
            "| A | B |",
            "|---|---|",
            "| c | d |",
            "",
            "- [x] Done.",
        ]),
        ["Body.", "Math $x$, struck and `www.example.com`.", "Note[^1].", "[^1]: The note.", "Done."]
    );
}

#[test]
fn a_comment_past_the_limit_of_nesting_produces_no_block_and_a_finding_at_the_opener() {
    let quotes = "> ".repeat(101);
    let outputs = read_with(&comment(&[&format!("{quotes}Deep.")]), &ProjectTags::default());
    assert_eq!(outputs[0].blocks, []);
    let findings: Vec<(usize, usize, &str)> =
        outputs[0].findings.iter().map(|finding| (finding.line.get(), finding.column.get(), finding.rule_id)).collect();
    assert_eq!(findings, [(2, 4 + 2 * 100, "nesting-depth")]);
    assert_eq!(texts(&comment(&[&format!("{}Deep.", "> ".repeat(100))])), ["Deep."]);
}

#[test]
fn the_three_lists_of_the_project_read_tags_that_kdoc_does_not_know() {
    let tags = ProjectTags::new(strings(&["both"]), strings(&["code", "both"]), strings(&["ignore", "Custom"]));
    let source = comment(&["Main.", "@code val x = 1", "@both Both.", "@ignore Gone.", "@custom Case.", "@param x X."]);
    let outputs = read_with(&source, &tags);
    assert_eq!(
        scoped_texts(&outputs).into_iter().map(|(_, text)| text).collect::<Vec<_>>(),
        ["Main.", "Both.", "Case.", "X."]
    );
    assert_eq!(outputs[0].skips.get(&LineNumber::new(3)), Some(&Skip::Code));
    assert_eq!(outputs[0].skips.get(&LineNumber::new(5)), None);
}
