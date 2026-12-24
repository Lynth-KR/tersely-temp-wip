// SPDX-License-Identifier: MIT AND Apache-2.0
//! This module is the reader of the KDoc comments of Kotlin.
//!
//! `lexer.rs` splits the whole comment into tokens, as the lexer of the Kotlin compiler 2.5.0 does.
//! This module splits the tokens into the main description and the block tags, as `KDocParser.java` does.
//! It extracts the content of each part as `getContent` of `KDocTag.kt` does.
//! It then passes that content to `comrak`, which reads it as Markdown.
//!
//! The text below, from `kdoc/README.md`, states the places of prose that the reader extracts and how it reads them.
//!
//! This file ports code of the Kotlin compiler (Apache License 2.0), and Tersely changed it.
#![doc = include_str!("kdoc/README.md")]

mod lexer;

use std::ops::Range;

use crate::parse::extract::Comment;
use crate::parse::ir::blocks::{ReaderOutput, Skip};
use crate::parse::markdown::{Source, gfm, html};
use crate::parse::nesting;

use super::{MatchCase, ProjectTags, TagList};
use lexer::{Token, TokenKind};

/// This enum specifies what the content of a comment part becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PartRole {
    Prose,
    Code,
    Nothing,
}

/// Returns how the project classifies the tag `name`, without its `@`.
fn project_tag_role(tags: &ProjectTags, name: &str) -> Option<PartRole> {
    tags.list_of(name, MatchCase::Exact).map(|list| match list {
        TagList::Prose => PartRole::Prose,
        TagList::Code => PartRole::Code,
        TagList::Ignore => PartRole::Nothing,
    })
}

/// This struct pairs a known KDoc tag name with whether it requires a subject reference (`isReferenceRequired`).
#[derive(Clone, Copy)]
struct KnownTag {
    name: &'static str,
    is_reference_required: bool,
}

/// These are the tags of `KDocKnownTag.kt`, each with `isReferenceRequired`: whether a name follows it.
const KNOWN_TAGS: [KnownTag; 12] = [
    KnownTag { name: "author", is_reference_required: false },
    KnownTag { name: "throws", is_reference_required: true },
    KnownTag { name: "exception", is_reference_required: true },
    KnownTag { name: "param", is_reference_required: true },
    KnownTag { name: "receiver", is_reference_required: false },
    KnownTag { name: "return", is_reference_required: false },
    KnownTag { name: "see", is_reference_required: true },
    KnownTag { name: "since", is_reference_required: false },
    KnownTag { name: "constructor", is_reference_required: false },
    KnownTag { name: "property", is_reference_required: true },
    KnownTag { name: "sample", is_reference_required: true },
    KnownTag { name: "suppress", is_reference_required: false },
];

/// Returns the known tag `name`, with or without its `@`.
/// `findByTagName` matches the name in ASCII uppercase, so the case of an ASCII letter does not count.
fn known_tag(name: &str) -> Option<KnownTag> {
    let bare = name.strip_prefix('@').unwrap_or(name);
    KNOWN_TAGS.into_iter().find(|tag| tag.name.eq_ignore_ascii_case(bare))
}

/// Reports whether KDoc knows the tag `name`.
/// A tag of the project with such a name is an error of the configuration.
pub(crate) fn reads(name: &str) -> bool {
    known_tag(name).is_some()
}

/// Reports whether `name` has the form of a tag name without its `@`: `{PLAIN_IDENTIFIER}` of `KDoc.flex`.
pub(crate) fn is_tag_name(name: &str) -> bool {
    lexer::is_tag_name(name)
}

fn accepts_subject(name: &str) -> bool {
    known_tag(name).is_some_and(|tag| tag.is_reference_required)
}

/// This is the Markdown of each part.
/// It uses the extensions of the spec of GFM, and a name in brackets is a link.
/// A block of raw HTML passes as written, so the shared HTML grammar decodes no character reference in it.
/// Dokka 2.3.1 parses the text with `GFMFlavourDescriptor` of intellij-markdown 0.7.10, which reads an alert.
/// Dokka has no code for the node of an alert, so its page shows the marker.
/// But a reader follows no rendering.
/// The page "Inline markup" names regular Markdown, which has no math or footnote.
/// So their marks stay prose as written.
/// The page names no inline tag either, so a Javadoc tag such as `{@link Other}` stays prose as written.
const MARKDOWN: gfm::Format = gfm::Format {
    extensions: gfm::ExtensionSet::Spec,
    reads_alerts: true,
    elements: html::HTML,
    decodes: gfm::decodes_nothing,
    names: Some(lexer::is_name),
};

/// Returns the blocks of the doc comment `comment` of Kotlin.
/// A comment that nests more than 100 levels of lists or block quotes produces no block and a finding.
pub(crate) fn read(comment: &Comment, tags: &ProjectTags) -> ReaderOutput {
    let raw = raw_text(comment);
    let tokens = lexer::tokens(&raw.text, accepts_subject);
    let mut output = ReaderOutput::default();
    for part in comment_parts(&tokens) {
        let name = part.tag_index.map(|at| &raw.text[tokens[at].range.clone()]);
        let role = match name {
            None => PartRole::Prose,
            // The page "Block tags" assigns `@author` an author and `@since` a version, which are values.
            Some(name) if known_tag(name).is_some_and(|tag| matches!(tag.name, "author" | "since")) => {
                PartRole::Nothing
            }
            // The pages of `@see`, `@sample` and `@suppress` are silent on the content after the name.
            // Text in a place that no documentation describes is prose.
            Some(name) if known_tag(name).is_some() => PartRole::Prose,
            // The page "Block tags" says that `@deprecated` is unsupported, and it is silent on other names.
            Some(name) => project_tag_role(tags, &name[1..]).unwrap_or(PartRole::Prose),
        };
        let subject = if name.is_some_and(accepts_subject) { TagSubject::Reference } else { TagSubject::Absent };
        let text = content_of(&raw, &tokens[part.token_range], subject);
        if role == PartRole::Nothing {
            output.add_value_lines(&text.text, &text.places);
            continue;
        }
        if role == PartRole::Code {
            for (at, ch) in text.text.char_indices() {
                if let Some(place) = text.places[at].filter(|_| !ch.is_whitespace()) {
                    output.skips.insert(place.line, Skip::Code);
                }
            }
            continue;
        }
        let part_output = match gfm::blocks_of(&text, MARKDOWN) {
            Ok(part_output) => part_output,
            Err(overflow) => return nesting::comment_output(&comment.lines, overflow, "block quotes or lists"),
        };
        output.append(part_output);
    }
    output
}

/// Returns the text of `comment` from `/**` to `*/`, with a line feed between two lines.
/// A line feed has no place.
/// The first line retains its stars after `/**`, which the lexer reads as text.
fn raw_text(comment: &Comment) -> Source {
    let mut raw = Source::default();
    for (index, line) in comment.lines.iter().enumerate() {
        if index > 0 {
            raw.text.push('\n');
            raw.places.push(None);
        }
        raw.places.extend(line.places());
        raw.text.push_str(&line.text_with_syntax);
    }
    raw
}

/// This struct is one part of a comment: the main description, or a block tag and its content.
struct CommentPart {
    /// This is the index of the token of the tag name, and none for the main description.
    tag_index: Option<usize>,
    /// These are the indexes of the tokens of the part, after its tag name.
    token_range: Range<usize>,
}

/// This enum specifies whether a KDoc tag expects a leading subject reference link.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TagSubject {
    Reference,
    Absent,
}

/// This enum specifies whether `trim_common_indent` prepends four spaces to each non-blank code line
/// (`prepend4WhiteSpaces`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum IndentPrefix {
    FourSpaces,
    Unprefixed,
}

/// Returns the parts of the comment of `tokens`, as `KDocParser.java` groups them.
///
/// - The main description runs from `/**` to the first tag name, and `KDocSection.getContent` stops there.
/// - A tag ends before the leading star of the line of the next tag, with the text before that tag on its line.
///   That star and that text belong to no tag (`isAtEndOfTag`).
/// - A tag on a line without the star ends at its tag name.
fn comment_parts(tokens: &[Token]) -> Vec<CommentPart> {
    let end = tokens.iter().rposition(|token| token.kind == TokenKind::End).unwrap_or(tokens.len());
    let start = usize::from(tokens.first().is_some_and(|token| token.kind == TokenKind::Start));
    let tags: Vec<usize> = (start..end).filter(|&at| tokens[at].kind == TokenKind::TagName).collect();
    // The edge binder of `PsiBuilder` excludes the whitespace at the end of a part from it.
    let trim = |from: usize, to: usize| {
        (from..to).rev().find(|&at| tokens[at].kind != TokenKind::WhiteSpace).map_or(from, |at| at + 1)
    };
    let first_tag_index = tags.first().copied().unwrap_or(end);
    let mut parts = vec![CommentPart { tag_index: None, token_range: start..trim(start, first_tag_index) }];
    for (index, &at) in tags.iter().enumerate() {
        let stop = tags.get(index + 1).map_or(end, |&next| tag_start(tokens, at, next));
        parts.push(CommentPart { tag_index: Some(at), token_range: at + 1..trim(at + 1, stop.max(at + 1)) });
    }
    parts
}

/// Returns the index where the tag before the tag name at `next` ends, and `after` is the index of its own name.
/// `PsiBuilder.lookAhead` skips whitespace.
fn tag_start(tokens: &[Token], after: usize, next: usize) -> usize {
    let previous_token_index = |at: usize| (after + 1..at).rev().find(|&at| tokens[at].kind != TokenKind::WhiteSpace);
    let mut at = previous_token_index(next);
    if let Some(text) = at.filter(|&at| tokens[at].kind == TokenKind::Text) {
        at = previous_token_index(text);
    }
    at.filter(|&at| tokens[at].kind == TokenKind::LeadingAsterisk).unwrap_or(next)
}

/// Reports whether `ch` is whitespace for `Char.isWhitespace` of Kotlin.
/// `trimStart`, `isBlank` and the indent of `trimCommonIndent` use it.
/// It adds the no-break spaces to the whitespace of Java.
fn is_kotlin_whitespace(ch: char) -> bool {
    lexer::is_java_whitespace(ch) || matches!(ch, '\u{a0}' | '\u{2007}' | '\u{202f}')
}

/// Returns the content of a part whose tokens after the tag name are `tokens`, as `KDocTag.getContent` builds it.
/// When `subject` is `TagSubject::Reference`, the first link is a subject name and is excluded from the content.
/// A byte that the content drops has no place in it, and a byte that it adds, such as a line feed, has none either.
fn content_of(raw: &Source, tokens: &[Token], subject: TagSubject) -> Source {
    let mut children = tokens.iter().skip_while(|token| token.kind == TokenKind::WhiteSpace).peekable();
    if subject == TagSubject::Reference {
        children.next_if(|token| token.kind == TokenKind::MarkdownLink);
    }
    let mut content = Source::default();
    let mut code = Source::default();
    let mut is_in_code = false;
    let mut is_indented_code = false;
    let mut has_started = false;
    let mut after_asterisk = false;
    for token in children {
        let text = &raw.text[token.range.clone()];
        let is_indented = text.starts_with("    ") || text.starts_with('\t');
        if token.kind == TokenKind::CodeBlockText {
            // An indented code block contains only indented lines.
            is_indented_code = (!is_in_code || is_indented_code) && is_indented;
            is_in_code = true;
        } else if token.kind.is_content() {
            if is_in_code {
                let indent_prefix = if is_indented_code { IndentPrefix::FourSpaces } else { IndentPrefix::Unprefixed };
                trim_common_indent(&mut content, &code, indent_prefix);
                code = Source::default();
                is_in_code = false;
            }
            is_indented_code = false;
        }
        let target = if is_in_code { &mut code } else { &mut content };
        if token.kind.is_content() {
            // The first token of a line loses its leading blanks, unless it is code or it has the indent of a nested
            // list.
            let should_trim = (!has_started || after_asterisk) && !(is_in_code || is_indented);
            let from = if should_trim { text.len() - text.trim_start_matches(is_kotlin_whitespace).len() } else { 0 };
            copy_source(raw, token.range.start + from..token.range.end, target);
            has_started = true;
            after_asterisk = false;
        }
        if token.kind == TokenKind::LeadingAsterisk {
            after_asterisk = true;
        }
        if token.kind == TokenKind::WhiteSpace && has_started {
            for _ in text.matches('\n') {
                target.text.push('\n');
                target.places.push(None);
            }
        }
    }
    if is_in_code {
        let indent_prefix = if is_indented_code { IndentPrefix::FourSpaces } else { IndentPrefix::Unprefixed };
        trim_common_indent(&mut content, &code, indent_prefix);
    }
    let retained_len = content.text.trim_end_matches([' ', '\t']).len();
    content.text.truncate(retained_len);
    content.places.truncate(retained_len);
    content
}

fn copy_source(raw: &Source, range: Range<usize>, target: &mut Source) {
    target.text.push_str(&raw.text[range.clone()]);
    target.places.extend_from_slice(&raw.places[range]);
}

/// Adds `code` to `target` as `trimCommonIndent` does.
/// Each line that is not blank loses the indent that all such lines share, and a blank line loses all its bytes.
/// With `IndentPrefix::FourSpaces`, each line that is not blank receives four spaces before it, which have no place.
fn trim_common_indent(target: &mut Source, code: &Source, indent_prefix: IndentPrefix) {
    let lines: Vec<Range<usize>> = line_ranges(&code.text);
    let is_blank = |range: &Range<usize>| code.text[range.clone()].chars().all(is_kotlin_whitespace);
    // `calcIndent` and `drop` count characters.
    let indent =
        |range: &Range<usize>| code.text[range.clone()].chars().take_while(|&ch| is_kotlin_whitespace(ch)).count();
    let common_indent = lines.iter().filter(|range| !is_blank(range)).map(indent).min().unwrap_or(0);
    for (index, range) in lines.iter().enumerate() {
        if index > 0 {
            target.text.push('\n');
            target.places.push(None);
        }
        if is_blank(range) {
            continue;
        }
        if indent_prefix == IndentPrefix::FourSpaces {
            target.text.push_str("    ");
            target.places.extend([None; 4]);
        }
        let line = &code.text[range.clone()];
        let from = line.char_indices().nth(common_indent).map_or(line.len(), |(at, _)| at);
        copy_source(code, range.start + from..range.end, target);
    }
}

/// Returns the range of each line of `text`, without its line feed.
/// The content contains no carriage return, because the lexer reads one as a line break.
fn line_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = 0;
    for (at, _) in text.match_indices('\n') {
        ranges.push(start..at);
        start = at + 1;
    }
    ranges.push(start..text.len());
    ranges
}

#[cfg(test)]
mod tests;
