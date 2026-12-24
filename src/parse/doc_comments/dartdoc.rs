// SPDX-License-Identifier: MIT AND BSD-3-Clause
//! This module is the reader of the doc comments of Dart.
//!
//! It removes the margin of each line as the spec of dartdoc says.
//! It drops `@docImport` and `@nodoc` where analyzer 14.7.0 reads them.
//! Then it drops each directive by the patterns of `documentation_comment.dart` of dartdoc 9.0.11, in their order.
//! It passes the rest to `comrak`, which reads it as Markdown.
//!
//! The text below, from `dartdoc/README.md`, states the places of prose that the reader extracts and how it reads them.
//!
//! This file ports code of dartdoc and of the analyzer of Dart (BSD 3-Clause License), and Tersely changed it.
#![doc = include_str!("dartdoc/README.md")]

mod names;

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use super::{MatchCase, ProjectTags, TagList};
use crate::parse::extract::{Comment, CommentLineOffset, comment_line_range};
use crate::parse::ir::blocks::{BlockLead, Kind, ReaderOutput, Run};
use crate::parse::ir::map::Place;
use crate::parse::markdown::placeholder::{fill_placeholders, push_placeholder};
use crate::parse::markdown::{Source, gfm, html};
use crate::parse::nesting;

/// This enum specifies what a project-configured directive becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProjectTagRole {
    Prose,
    Code,
    Nothing,
}

/// Returns how the project treats the directive `name`.
fn project_tag_role(tags: &ProjectTags, name: &str) -> Option<ProjectTagRole> {
    tags.list_of(name, MatchCase::Exact).map(|list| match list {
        TagList::Prose => ProjectTagRole::Prose,
        TagList::Code => ProjectTagRole::Code,
        TagList::Ignore => ProjectTagRole::Nothing,
    })
}

/// These are the names that dartdoc 9.0.11 and analyzer 14.7.0 read.
/// They are the directives of the patterns below, `nodoc` and `docImport`.
const BUILTIN_DIRECTIVES: [&str; 15] = [
    "macro",
    "youtube",
    "animation",
    "example",
    "category",
    "subCategory",
    "canonicalFor",
    "template",
    "endtemplate",
    "tool",
    "end-tool",
    "inject-html",
    "end-inject-html",
    "nodoc",
    "docImport",
];

/// Reports whether dartdoc reads the directive `name`.
/// A directive of the project with such a name is an error of the configuration.
pub(crate) fn reads(name: &str) -> bool {
    BUILTIN_DIRECTIVES.contains(&name)
}

/// Reports whether `name` has the form of the name of a directive: no blank, no brace and no `@`.
pub(crate) fn is_tag_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(|ch: char| ch.is_whitespace() || matches!(ch, '{' | '}' | '@'))
}

/// This is the Markdown format of a comment.
/// This format has the extensions of the spec of GFM.
/// In this format, a name in brackets is a link.
/// Dartdoc 9.0.11 adds `AlertBlockSyntax` to its parser (`_markdownBlockSyntaxes` in `markdown_processor.dart`).
/// A block of raw HTML passes as written, so the shared HTML grammar decodes no character reference in it.
const MARKDOWN: gfm::Format = gfm::Format {
    extensions: gfm::ExtensionSet::Spec,
    reads_alerts: true,
    elements: html::HTML,
    decodes: gfm::decodes_nothing,
    names: Some(names::is_reference),
};

/// These are the characters that `\s` matches in a regular expression of Dart, which follows JavaScript.
const SPACE: &str = r"\t\n\x0B\x0C\r \u{A0}\u{1680}\u{2000}-\u{200A}\u{2028}\u{2029}\u{202F}\u{205F}\u{3000}\u{FEFF}";

/// These are the characters that `.` matches in a regular expression of Dart: all but the line terminators.
const DOT: &str = r"[^\n\r\u{2028}\u{2029}]";

/// This is one pattern of a directive of dartdoc 9.0.11, with the groups whose bytes stay in the text.
struct Directive {
    pattern: Regex,
    retains: &'static [usize],
}

/// These are the patterns of `documentation_comment.dart` of dartdoc 9.0.11, in the order in which `processComment`
/// applies them.
/// That order is tools, examples, videos, animations, templates, injected HTML, categories and `canonicalFor`.
/// The renderer expands a macro, which stays in the text until then, so its pattern appears last.
/// The content of a pair of tags stays, and so does the line feed that the pattern of a template returns.
/// The content of `{@inject-html}` passes to `comrak` as written, which reads its HTML by the shared rules.
///
/// The documentation of dartdoc names the arguments of `{@youtube}` and `{@animation}`, so they are values.
/// A macro has only its name, so the reader removes each of these directives whole.
/// The documentation does not describe the content of a template or of a tool.
/// Text in a place that no documentation describes is prose, so that content stays as prose.
static DIRECTIVES: LazyLock<Vec<Directive>> = LazyLock::new(|| {
    let space = format!("[{SPACE}]");
    let word = format!("[^{SPACE}}}]");
    let directive =
        |pattern: String, retains: &'static [usize]| Directive { pattern: crate::compile_regex(&pattern), retains };
    vec![
        directive(format!(r"[ ]*\{{@tool{space}+({word}[^}}]*)\}}\n?((?s:.)+?)\n?\{{@end-tool\}}[ ]*\n?"), &[2]),
        directive(r"(?m)^[ \t]*\{@example(?:[ \t]+([^}\r\n]*))?\}[ \t]*$".to_string(), &[]),
        directive(format!(r"\{{@youtube{space}+({word}[^}}]*)\}}"), &[]),
        directive(format!(r"\{{@animation{space}+({word}[^}}]*)\}}"), &[]),
        directive(format!(r"[ ]*\{{@template{space}+({word}{DOT}*?)\}}((?s:.)+?)\{{@endtemplate\}}[ ]*(\n?)"), &[2, 3]),
        directive(format!(r"[ ]*\{{@inject-html{space}*\}}((?s:.)+?)\{{@end-inject-html\}}[ ]*\n?"), &[1]),
        directive(format!(r"[ ]*\{{@(category|subCategory) ({DOT}+?)\}}[ ]*\n?"), &[]),
        directive(format!(r"[ ]*\{{@canonicalFor{space}([^}}]+)\}}[ ]*\n?"), &[]),
        directive(format!(r"\{{@macro{space}+({word}[^}}]*)\}}"), &[]),
    ]
});

/// This matches a directive with a name and its arguments, which a project can name in `[doc-comments.dartdoc]`.
static PROJECT_DIRECTIVE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\{@([^\s{}@]+)([^}]*)\}"));

/// This struct contains the comment source after rewriting project directives and the code replacements by place.
struct RewrittenDirectives {
    source: Source,
    code_fills: BTreeMap<Place, Source>,
}

/// This struct contains the marker byte and delimiter length of an open fenced code block.
#[derive(Clone, Copy)]
struct CodeFence {
    marker: u8,
    length: usize,
}

/// Returns the blocks of the doc comment `comment` of Dart, a run of `///` lines or a `/** */` comment.
/// A comment that nests more than 100 levels of lists or block quotes produces no block and a finding.
pub(crate) fn read(comment: &Comment, tags: &ProjectTags) -> ReaderOutput {
    let mut text = text_of(comment);
    let content_starts = BlockLead::of_text(&text).content_starts;
    for directive in DIRECTIVES.iter() {
        text = strip_directive(&text, &directive.pattern, directive.retains);
    }
    let rewritten = rewrite_project_directives(&text, tags);
    let mut output = gfm::blocks_of(&rewritten.source, MARKDOWN)
        .unwrap_or_else(|overflow| nesting::comment_output(&comment.lines, overflow, "block quotes or lists"));
    for block in &mut output.blocks {
        let runs = fill_placeholders(std::mem::take(&mut block.runs), |place, _| {
            let directive = rewritten.code_fills.get(&place)?;
            Some(vec![Run::new(Kind::Masked, directive.text.clone(), directive.places.clone())])
        });
        block.restore_runs(runs, &content_starts);
    }
    output
}

/// Returns the text of `comment` without its comment markers and its margin, with a line feed between two lines.
/// A line feed has no place.
///
/// The spec of dartdoc defines the margin (sections 2.1 and 2.2).
/// A `///` line loses the slashes and all the blanks after them, but a line inside a fenced code block retains its
/// blanks.
/// After the first line of a block comment, a line whose first character after its blanks is `*` loses it and the
/// blanks around it.
/// A line without that `*` retains its blanks.
/// `stripCommentDelimiters` in `utils.dart` of dartdoc 9.0.11 removes less: one space after `///`, and the indent that
/// the lines of a block comment share.
/// Authors write by the spec, so the reader follows it.
///
/// A line outside a fenced block that opens with `@docImport` and an import loses them.
/// `_parseDocImport` of analyzer 14.7.0 reads them, and `_stripDocImports` of dartdoc 9.0.11 removes them.
/// A line outside a fenced block that opens with `@nodoc` and a space or its end loses the six bytes (`_parseNodoc`).
/// The analyzer reads a fence with the margin of one space, and the reader reads it with the margin of the spec.
fn text_of(comment: &Comment) -> Source {
    let is_block_comment = comment.form.is_c_block();
    let last_line_index = comment.lines.len().saturating_sub(1);
    let mut source = Source::default();
    let mut fence: Option<CodeFence> = None;
    for (index, line) in comment.lines.iter().enumerate() {
        if index > 0 {
            source.text.push('\n');
            source.places.push(None);
        }
        let text = line.text_with_syntax.as_str();
        let end = CommentLineOffset::new(if is_block_comment && index == last_line_index {
            text.strip_suffix("*/").map_or(text.len(), str::len)
        } else {
            text.len()
        });
        let before_end = line.text_in(&(CommentLineOffset::ZERO..end));
        let start = CommentLineOffset::new(if is_block_comment {
            if index == 0 {
                comment.syntax_opener().len().min(end.get())
            } else {
                let lead = leading_blank_len(before_end);
                if before_end[lead..].starts_with('*') {
                    lead + 1 + leading_blank_len(&before_end[lead + 1..])
                } else {
                    0
                }
            }
        } else {
            let after = (leading_blank_len(text) + 3).min(end.get());
            let stripped = after + leading_blank_len(&before_end[after..]);
            if fence.is_some_and(|open| !closes_fence(open, &before_end[stripped..])) { after } else { stripped }
        });
        let at = start + leading_blank_len(line.text_in(&(start..end)));
        let rest = line.text_in(&(at..end));
        let is_in_fence = if let Some(open) = fence {
            if closes_fence(open, rest) {
                fence = None;
            }
            true
        } else {
            fence = fence_opener(rest);
            fence.is_some()
        };
        let directive_range =
            if is_in_fence { None } else { directive_at(before_end, at.get()).map(comment_line_range) };
        let mut copy = |range: Range<CommentLineOffset>| {
            source.places.extend(line.places_in(&range));
            source.text.push_str(line.text_in(&range));
        };
        match directive_range {
            Some(range) => {
                copy(start..range.start);
                copy(range.end..end);
            }
            None => copy(start..end),
        }
    }
    source
}

/// Returns the byte length of the blanks that open `text`.
fn leading_blank_len(text: &str) -> usize {
    text.len() - text.trim_start_matches([' ', '\t']).len()
}

/// Returns the bytes of `@docImport` and its import, or of `@nodoc`, at the byte `at` of the line `text`.
fn directive_at(text: &str, at: usize) -> Option<Range<usize>> {
    let rest = &text[at..];
    if let Some(after) = rest.strip_prefix("@docImport ") {
        let from = at + "@docImport ".len() + leading_blank_len(after);
        return names::import_len(&text[from..]).map(|len| at..from + len);
    }
    let after = rest.strip_prefix("@nodoc")?;
    (after.is_empty() || after.starts_with(' ')).then(|| at..at + "@nodoc".len())
}

/// Returns the mark and the length of the fence of backticks or tildes that opens `line`, as CommonMark reads it.
fn fence_opener(line: &str) -> Option<CodeFence> {
    let marker = *line.as_bytes().first()?;
    if !matches!(marker, b'`' | b'~') {
        return None;
    }
    let length = line.bytes().take_while(|&byte| byte == marker).count();
    (length >= 3 && !(marker == b'`' && line[length..].contains('`'))).then_some(CodeFence { marker, length })
}

/// Reports whether `line`, without its blanks before it, closes the fence `open`.
fn closes_fence(open: CodeFence, line: &str) -> bool {
    let line = line.trim_start_matches([' ', '\t']);
    let count = line.bytes().take_while(|&byte| byte == open.marker).count();
    count >= open.length && line[count..].trim_matches([' ', '\t']).is_empty()
}

fn copy_source(source: &Source, range: Range<usize>, target: &mut Source) {
    target.text.push_str(&source.text[range.clone()]);
    target.places.extend_from_slice(&source.places[range]);
}

/// Returns `source` without the bytes of each match of `pattern`, retaining the bytes of its groups `retains`.
fn strip_directive(source: &Source, pattern: &Regex, retains: &[usize]) -> Source {
    let mut result = Source::default();
    let mut at = 0;
    for captures in pattern.captures_iter(&source.text) {
        let Some(whole) = captures.get(0) else {
            continue;
        };
        copy_source(source, at..whole.start(), &mut result);
        for group in retains.iter().filter_map(|&group| captures.get(group)) {
            copy_source(source, group.range(), &mut result);
        }
        at = whole.end();
    }
    copy_source(source, at..source.text.len(), &mut result);
    result
}

/// Returns `source` with each directive that the project names in `tags` rewritten.
/// A directive of `prose-tags` loses `{@`, its name and `}`.
/// This function removes a directive of `ignore-tags` whole.
/// A directive of `code-tags` becomes a placeholder, and `code_fills` stores its bytes by the place of the placeholder.
fn rewrite_project_directives(source: &Source, tags: &ProjectTags) -> RewrittenDirectives {
    let mut rewritten = Source::default();
    let mut code_fills = BTreeMap::new();
    let mut at = 0;
    for captures in PROJECT_DIRECTIVE.captures_iter(&source.text) {
        let (Some(whole), Some(name), Some(arguments)) = (captures.get(0), captures.get(1), captures.get(2)) else {
            continue;
        };
        let Some(role) = project_tag_role(tags, name.as_str()) else {
            continue;
        };
        copy_source(source, at..whole.start(), &mut rewritten);
        match role {
            ProjectTagRole::Prose => copy_source(source, arguments.range(), &mut rewritten),
            ProjectTagRole::Code => {
                let place = source.places[whole.start()];
                push_placeholder(&mut rewritten, place);
                if let Some(place) = place {
                    let mut tag = Source::default();
                    copy_source(source, whole.range(), &mut tag);
                    code_fills.insert(place, tag);
                }
            }
            ProjectTagRole::Nothing => {}
        }
        at = whole.end();
    }
    copy_source(source, at..source.text.len(), &mut rewritten);
    RewrittenDirectives { source: rewritten, code_fills }
}

#[cfg(test)]
mod tests;
