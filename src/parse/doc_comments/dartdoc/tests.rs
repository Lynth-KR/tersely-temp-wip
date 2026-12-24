// SPDX-License-Identifier: MIT

use super::*;
use crate::parse::comments_of;
use crate::parse::extract::CommentKind;
use crate::parse::ir::map::Scope;
use crate::parse::parse_named;

/// Returns the blocks of each doc comment of the Dart source `text`, with the directives `tags`.
fn read_with(text: &str, tags: &ProjectTags) -> Vec<ReaderOutput> {
    comments_of("a.dart", text)
        .unwrap_or_default()
        .iter()
        .filter(|comment| comment.kind == CommentKind::Doc)
        .map(|comment| read(comment, tags))
        .collect()
}

/// Returns the scope and the text of each block.
/// Masked text is in backticks.
/// Dropped text is absent.
/// A break appears as `|`.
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

/// Returns the texts of a run of `///` lines `lines` before a declaration.
fn comment_texts(lines: &[&str]) -> Vec<String> {
    let mut text = String::new();
    for line in lines {
        text.push_str("/// ");
        text.push_str(line);
        text.push('\n');
    }
    text.push_str("int x;\n");
    texts(&text)
}

/// Returns the text of the first doc comment of `source` before the reader rewrites its directives.
fn stripped_text(source: &str) -> String {
    let comments = comments_of("a.dart", source).unwrap_or_default();
    comments
        .iter()
        .find(|comment| comment.kind == CommentKind::Doc)
        .map(|comment| text_of(comment).text)
        .unwrap_or_default()
}

fn strings(names: &[&str]) -> Vec<String> {
    names.iter().map(ToString::to_string).collect()
}

#[test]
fn a_line_loses_its_slashes_and_all_its_blanks_but_inside_a_fence() {
    assert_eq!(stripped_text("///      Indented text.\n///   - item\nint x;\n"), "Indented text.\n- item");
    assert_eq!(
        stripped_text("/// ```dart\n///   void main() {}\n///   ```\n///   After.\nint x;\n"),
        "```dart\n   void main() {}\n```\nAfter."
    );
    // A `////` starts with `///`, so its text starts with the fourth slash.
    assert_eq!(stripped_text("//// The text.\nint x;\n"), "/ The text.");
}

#[test]
fn a_line_of_a_block_comment_loses_its_blanks_one_star_and_the_blanks_after_it() {
    // The last line contains no star before `*/`, so it retains its blank.
    assert_eq!(
        stripped_text("/** First.\n *     Second.\n **  Third.\n    Fourth.\n */\nint x;\n"),
        " First.\nSecond.\n*  Third.\n    Fourth.\n "
    );
    assert_eq!(stripped_text("/** One line. */\nint x;\n"), " One line. ");
    assert_eq!(stripped_text("/**/\nint x;\n"), "");
}

#[test]
fn a_comment_produces_markdown_with_the_extensions_of_gfm() {
    assert_eq!(
        comment_texts(&["# Title", "", "Some *text* and `code`.", "", "- item", "", "> quote"]),
        ["Title", "Some text and `code`.", "item", "quote"]
    );
    // A task marker and a table are GFM.
    assert_eq!(comment_texts(&["- [x] Done."]), ["Done."]);
    assert_eq!(comment_texts(&["| a | b |", "|---|---|", "| 1 | 2 |"]), Vec::<String>::new());
    assert_eq!(comment_texts(&["> [!NOTE]", "> Body."]), ["Body."]);
    // A footnote and math are not part of GFM, so they are text.
    assert_eq!(comment_texts(&["Text[^1].", "", "[^1]: The note."]), ["Text[^1].", "[^1]: The note."]);
    assert_eq!(comment_texts(&["Costs $x$ here."]), ["Costs $x$ here."]);
    // The old form of code is not a form that the documentation names.
    assert_eq!(comment_texts(&["Use [:x + 1:] here."]), ["Use [:x + 1:] here."]);
}

#[test]
fn a_name_in_brackets_is_a_reference_and_other_brackets_are_text() {
    assert_eq!(
        comment_texts(&["See [Foo.bar] and [Foo.new] and [operator ==]."]),
        ["See `Foo.bar` and `Foo.new` and `operator ==`."]
    );
    assert_eq!(comment_texts(&["See [the docs] and [1, 2]."]), ["See [the docs] and [1, 2]."]);
    // A label of blanks is not a name, so the brackets of an operator stay text.
    assert_eq!(comment_texts(&["Use [] and [operator []] and [[]]."]), ["Use [] and [operator []] and [[]]."]);
    assert_eq!(comment_texts(&["See [the class][Foo]."]), ["See the class."]);
    assert_eq!(comment_texts(&["See [docs](https://dart.dev)."]), ["See docs."]);
}

#[test]
fn a_directive_is_removed_with_the_blanks_and_the_line_feed_that_its_pattern_matches() {
    assert_eq!(comment_texts(&["Cats. {@category Alpha} text"]), ["Cats.text"]);
    assert_eq!(comment_texts(&["{@category Alpha}", "{@subCategory Beta}", "Text."]), ["Text."]);
    assert_eq!(comment_texts(&["Text {@canonicalFor lib.Foo} here."]), ["Texthere."]);
    assert_eq!(comment_texts(&["Watch {@youtube 320 240 https://www.youtube.com/watch?v=x} it."]), ["Watch  it."]);
    assert_eq!(comment_texts(&["See {@animation 320 240 https://x/a.mp4} it."]), ["See  it."]);
    assert_eq!(comment_texts(&["Before.", "", "{@example /lib/a.dart}", "", "After."]), ["Before.", "After."]);
    assert_eq!(comment_texts(&["Use {@macro shared} here."]), ["Use  here."]);
    // A directive that no pattern matches is text.
    assert_eq!(comment_texts(&["It is {@deprecated} now."]), ["It is {@deprecated} now."]);
    // The patterns run before Markdown, so a directive in a code span is a directive.
    assert_eq!(comment_texts(&["A `{@macro x}` b."]), ["A `` b."]);
}

#[test]
fn the_body_of_a_template_or_a_tool_is_prose_and_inject_html_is_html() {
    assert_eq!(comment_texts(&["{@template shared}", "The shared text.", "{@endtemplate}"]), ["The shared text."]);
    assert_eq!(comment_texts(&["{@tool snippet}", "The tool text.", "{@end-tool}"]), ["The tool text."]);
    assert_eq!(comment_texts(&["{@inject-html}", "<p>Raw words.</p>", "{@end-inject-html}"]), ["Raw words."]);
    // The pattern of a template matches the spaces before and after it too.
    assert_eq!(comment_texts(&["Before {@template t}inside{@endtemplate} after."]), ["Beforeinsideafter."]);
}

#[test]
fn nodoc_and_doc_import_are_removed_at_the_start_of_a_line_outside_a_fence() {
    assert_eq!(comment_texts(&["@nodoc", "Text."]), ["Text."]);
    assert_eq!(comment_texts(&["@nodoc Text."]), ["Text."]);
    assert_eq!(comment_texts(&["@nodocs here.", "Text @nodoc."]), ["@nodocs here.|Text @nodoc."]);
    assert_eq!(comment_texts(&["@docImport 'dart:math';", "", "Text."]), ["Text."]);
    assert_eq!(comment_texts(&["@docImport 'a.dart' show A; After it."]), ["After it."]);
    assert_eq!(comment_texts(&["@docImport no string here."]), ["@docImport no string here."]);
    assert_eq!(
        stripped_text("/// ```\n/// @nodoc\n/// @docImport 'a.dart';\n/// ```\nint x;\n"),
        "```\n @nodoc\n @docImport 'a.dart';\n```"
    );
}

#[test]
fn a_blank_line_or_a_plain_comment_between_two_doc_comments_is_a_split() {
    for text in ["/// A.\n\n/// B.\nint b;\n", "/// A.\n// plain\n/// B.\nint b;\n"] {
        let parsed = parse_named("a.dart", text, &crate::parse::Settings::defaults()).unwrap_or_default();
        let findings: Vec<_> = parsed.findings.iter().map(|finding| (finding.line.get(), finding.rule_id)).collect();
        assert_eq!(findings, [(2, "split-doc-comment")], "{text}");
    }
}

#[test]
fn the_places_follow_the_source() {
    let outputs = read_with("int a;\n  ///   Text here.\nint x;\n", &ProjectTags::default());
    let run = &outputs[0].blocks[0].runs[0];
    assert_eq!((run.text.as_str(), run.places[0]), ("Text here.", Some(Place::on(2, 8))));
}

#[test]
fn a_comment_past_the_nesting_limit_produces_a_finding() {
    let text = format!("/// {}deep\nint x;\n", "> ".repeat(101));
    let outputs = read_with(&text, &ProjectTags::default());
    assert_eq!(outputs[0].blocks.len(), 0);
    let finding = &outputs[0].findings[0];
    assert_eq!((finding.line.get(), finding.column.get(), finding.rule_id), (1, 205, "nesting-depth"));
}

#[test]
fn the_directives_of_the_project_follow_their_configured_role() {
    let tags = ProjectTags::new(strings(&["note"]), strings(&["sig"]), strings(&["draft"]));
    let text = "/// A {@note the words} b {@sig int f()} c {@draft x} d {@other y}.\nint x;\n";
    let blocks = scoped_texts(&read_with(text, &tags));
    assert_eq!(blocks, [(Scope::Paragraph, "A  the words b `{@sig int f()}` c  d {@other y}.".to_string())]);
}

#[test]
fn the_names_of_dartdoc_are_known() {
    assert!(reads("macro") && reads("docImport") && reads("nodoc") && !reads("note"));
    assert!(is_tag_name("note") && !is_tag_name("@note") && !is_tag_name("{@note}") && !is_tag_name("a b"));
}
