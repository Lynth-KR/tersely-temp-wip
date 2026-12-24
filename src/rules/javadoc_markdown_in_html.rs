// SPDX-License-Identifier: MIT
//! This module implements the `javadoc-markdown-in-html` rule.
//! It reports Markdown in a traditional Javadoc comment, whose text is HTML.

use std::ops::Range;

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope};
use crate::parse::{Syntax, Unit, UnitBytes};
use crate::rules::report::push_unit_finding;
use crate::rules::{CheckContext, Rule};
use crate::text::position::ByteOffset;

/// This rule reports a code span and a fence of Markdown in the prose of a `/** */` comment of Java.
/// The spec reads Markdown only in a `///` comment, so a code span and a fence are plain text in a `/** */` comment.
/// Other Markdown, such as `**bold**` and `[Name]`, can mean other text in HTML, so the rule does not report it.
pub(crate) struct JavadocMarkdownInHtml;

/// This struct pairs a Markdown span inside a Javadoc HTML unit with the Javadoc remedy shown in the finding message.
struct MarkdownSnippet {
    range: Range<usize>,
    javadoc_remedy: &'static str,
}

/// Reports whether `at` in the unit matches the same byte in the source.
/// A masked byte of the unit is a `*`, so the source distinguishes the markup of the author from it.
fn matches_source_byte(ctx: &CheckContext<'_>, unit: &Unit, at: ByteOffset<UnitBytes>) -> bool {
    let Some(place) = unit.places().get(at.get()).copied().flatten() else {
        return false;
    };
    let line = ctx.measured_lines.get(place.line.index());
    line.and_then(|line| line.as_bytes().get(place.offset.get())) == unit.text.as_bytes().get(at.get())
}

/// Reports whether the code span `span` pairs the opening quotation marks of two words that the GNU style encloses.
/// Older Java code, such as BCEL and `javac`, uses a backtick before a word and an apostrophe after it.
/// The first word of such a span then ends with an apostrophe.
/// A span of code such as a character in quotation marks opens with the apostrophe, so it stays code.
fn is_gnu_quote(span: &str) -> bool {
    let word = span.trim_start_matches('`').split_whitespace().next().unwrap_or_default();
    word.len() > 1 && word.ends_with('\'') && !word.starts_with('\'')
}

/// Returns each code span and opening line of a fenced block in `unit`, with its Javadoc HTML remedy.
/// It omits a code span that `is_gnu_quote` accepts, and a snippet whose first byte differs from the source.
/// Each range includes the Markdown markup itself.
/// pulldown-cmark reads the text as CommonMark, as javadoc 25.0.5.1 reads a `///` comment.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the enum belongs to the pinned pulldown-cmark, so a new variant arrives only with a deliberate update"
)]
fn markdown_snippets(ctx: &CheckContext<'_>, unit: &Unit) -> Vec<MarkdownSnippet> {
    let text = unit.text.as_str();
    let mut snippets = Vec::new();
    for (event, range) in Parser::new_ext(text, Options::empty()).into_offset_iter() {
        match event {
            Event::Code(_) if !is_gnu_quote(&text[range.clone()]) => {
                snippets.push(MarkdownSnippet { range, javadoc_remedy: "{@code ...}" });
            }
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(_))) => {
                let line = text[range.start..].lines().next().unwrap_or_default();
                snippets.push(MarkdownSnippet {
                    range: range.start..range.start + line.len(),
                    javadoc_remedy: "<pre>{@code ...}</pre>",
                });
            }
            _ => {}
        }
    }
    snippets.retain(|snippet| matches_source_byte(ctx, unit, ByteOffset::new(snippet.range.start)));
    snippets
}

impl Rule for JavadocMarkdownInHtml {
    fn id(&self) -> &'static str {
        "javadoc-markdown-in-html"
    }

    fn description(&self) -> &'static str {
        "A code span or a fence of Markdown in a `/** */` comment of Java, where Javadoc reads no Markdown."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::CommentsOnly
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "A.java",
            bad_example: "/** Returns the `size`. */\nint size();\n".to_string(),
            good_example: "/// Returns the `size`.\nint size();\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports a code span (`` `x` ``) or a fence of Markdown in a `/** */` comment of Java.",
                    "It reads the file only if `[doc-formats]` contains `java = \"javadoc\"`.",
                    "",
                    "These texts are no findings:",
                    "",
                    "- A word in the form `` `word' ``, as older Java code writes it",
                    "- Other Markdown, such as `**bold**` and `[Name]`, because HTML text can contain such marks for another reason",
                ],
                reason: &[
                    "Javadoc reads Markdown only in a `///` comment, so a code span and a fence are plain text in a `/** */` comment.",
                ],
                resolution: &[
                    "- Write the markup of Javadoc, such as `{@code x}` or `<pre>{@code ...}</pre>`.",
                    "- If the project uses the Javadoc of JDK 23 or later, convert the comment to `///`.",
                ],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        for unit in ctx.prose.units.iter().filter(|unit| unit.syntax == Syntax::JavadocHtml) {
            for snippet in markdown_snippets(ctx, unit) {
                // A code span can contain a line break.
                // The message stays on one line.
                let source_text = unit.source_text(snippet.range.clone(), ctx.measured_lines);
                let markup = source_text.split_whitespace().collect::<Vec<_>>().join(" ");
                let remedy = snippet.javadoc_remedy;
                let message = format!(
                    "'{markup}' is Markdown, which Javadoc does not read in a /** */ comment: write {remedy}, or convert the comment to ///"
                );
                push_unit_finding(self, ctx, findings, unit, ByteOffset::new(snippet.range.start), message);
            }
        }
    }
}
