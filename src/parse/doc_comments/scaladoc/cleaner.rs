// SPDX-License-Identifier: MIT AND Apache-2.0
//! This module ports `Cleaner.scala` of Scaladoc 3.10.1.
//! It also ports the patterns `JavadocTags` and `CleanCommentLine` of `CommentRegex.scala`.
//!
//! The cleaner removes the delimiters of the comment, rewrites the inline tags of Javadoc, and splits the comment into
//! lines without their margins.
//! A byte that the cleaner adds has no place, so it never becomes prose.
//!
//! The guide of Scaladoc says that the text is CommonMark.
//! But `cleanHtml` of Scaladoc 3.10.1 removes or rewrites most HTML tags before Markdown reads the text.
//! This module follows the guide, so it does not port `cleanHtml`, and `comrak` reads each HTML tag.
//!
//! This file ports code of Scaladoc (Apache License 2.0), and Tersely changed it.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use super::copy_source;
use super::macros::is_java_space;
use crate::parse::markdown::Source;

/// This matches an inline tag of Javadoc that the cleaner rewrites (`JavadocTags`).
/// `\p{Zs}` and `[^}]` match as in Java.
/// `[^}]` also matches a line feed.
static JAVADOC_TAGS: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\{@(code|docRoot|linkplain|link|literal|value)\p{Zs}*([^}]*)\}"));

/// Returns the lines of the comment `comment`, from `/**` to `*/`, as `Cleaner.clean` returns them apart from HTML.
pub(super) fn clean(comment: &Source) -> Vec<Source> {
    clean_text(&strip_delimiters(comment))
}

/// Returns the lines of the comment `comment` without their margins, and with the inline tags of the author.
pub(super) fn lines_without_margins(comment: &Source) -> Vec<Source> {
    lines(&strip_delimiters(comment)).iter().map(clean_line).collect()
}

/// Returns `comment` without the characters at or below U+0020 at each end, and then without the `/*` and the `*/`.
fn strip_delimiters(comment: &Source) -> Source {
    let text = comment.text.as_str();
    let start = text.len() - text.trim_start_matches(|ch: char| ch <= ' ').len();
    let end = text.trim_end_matches(|ch: char| ch <= ' ').len().max(start);
    let mut from = start;
    let mut to = end;
    if text[from..to].starts_with("/*") {
        from += 2;
    }
    if text[from..to].ends_with("*/") {
        to -= 2;
    }
    let mut stripped = Source::default();
    copy_source(comment, from..to, &mut stripped);
    stripped
}

/// Returns the lines that the cleaner returns for `text`.
/// `text` is a definition of a variable, or a comment without its delimiters.
/// A definition receives the same cleaning as the comment that contains it.
pub(super) fn clean_text(text: &Source) -> Vec<Source> {
    lines(&rewrite_javadoc_tags(text)).iter().map(clean_line).collect()
}

/// Adds `text` to `target` as bytes that have no place.
fn push_synthetic(target: &mut Source, text: &str) {
    target.text.push_str(text);
    target.places.extend(std::iter::repeat_n(None, text.len()));
}

/// Copies `range` of `text` to `target` with a character reference, such as `&#60;`, for each ASCII punctuation mark.
/// The `&` of the reference has the place of that mark.
fn copy_without_markup(text: &Source, range: Range<usize>, target: &mut Source) {
    let mut start = range.start;
    for (offset, punctuation) in text.text[range.clone()].match_indices(|ch: char| ch.is_ascii_punctuation()) {
        let punctuation_start = range.start + offset;
        copy_source(text, start..punctuation_start, target);
        target.text.push('&');
        target.places.push(text.places[punctuation_start]);
        push_synthetic(target, &format!("#{};", punctuation.as_bytes()[0]));
        start = punctuation_start + 1;
    }
    copy_source(text, start..range.end, target);
}

/// Returns `text` with each inline tag of Javadoc rewritten (`javadocReplacement`).
///
/// `{@code}`, `{@literal}` and `{@value}` become a `code` element of HTML, `{@link}` a link in such an element, and
/// `{@linkplain}` a link.
/// Scaladoc 3.10.1 writes a code span for `{@link}`, `{@literal}` and `{@value}`.
/// An HTML block contains no code span, so this function writes the element for them too.
/// Markdown reads markup in a `code` element, such as the tag of `{@code <script>}` and the backslash of `{@code \}`.
/// The punctuation in the element becomes character references, so the content contains no markup.
/// The cleaner removes `{@docRoot}` entirely.
/// Each byte of the content of a tag retains its place, and the bytes that replace the tag itself have no place.
/// `replaceAllIn` of Scala reads `$` in a replacement as a reference to a group, and `\` as an escape.
/// The reader preserves both as written, because each one in the content is a character of the author.
fn rewrite_javadoc_tags(text: &Source) -> Source {
    let mut result = Source::default();
    let mut at = 0;
    for captures in JAVADOC_TAGS.captures_iter(&text.text) {
        let (Some(whole), Some(name), Some(content)) = (captures.get(0), captures.get(1), captures.get(2)) else {
            continue;
        };
        copy_source(text, at..whole.start(), &mut result);
        let (before, after) = match name.as_str() {
            "link" => ("<code>[[", "]]</code>"),
            "linkplain" => ("[[", "]]"),
            "code" | "literal" | "value" => ("<code>", "</code>"),
            _ => ("", ""),
        };
        if name.as_str() != "docRoot" {
            push_synthetic(&mut result, before);
            if name.as_str() == "linkplain" {
                copy_source(text, content.range(), &mut result);
            } else {
                copy_without_markup(text, content.range(), &mut result);
            }
            push_synthetic(&mut result, after);
        }
        at = whole.end();
    }
    copy_source(text, at..text.text.len(), &mut result);
    result
}

/// Returns the lines of `text`, as `linesIterator` of Scala 2.13 splits a string.
/// A line ends at a line feed, a carriage return, or a carriage return and a line feed.
/// A line terminator at the end of the text starts no line.
fn lines(text: &Source) -> Vec<Source> {
    let bytes = text.text.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0;
    let mut at = 0;
    while at < bytes.len() {
        if matches!(bytes[at], b'\n' | b'\r') {
            let mut line = Source::default();
            copy_source(text, start..at, &mut line);
            lines.push(line);
            at += if bytes[at] == b'\r' && bytes.get(at + 1) == Some(&b'\n') { 2 } else { 1 };
            start = at;
        } else {
            at += 1;
        }
    }
    if start < bytes.len() {
        let mut line = Source::default();
        copy_source(text, start..bytes.len(), &mut line);
        lines.push(line);
    }
    lines
}

/// Returns `line` without its blanks at the end and without its margin (`cleanLine`).
/// The margin is the blanks at the start, one `*`, and at most two blanks after `*`, as `CleanCommentLine` matches it.
/// A line with a character that `.` of Java does not match retains its margin, because the pattern then fails.
fn clean_line(line: &Source) -> Source {
    let bytes = line.text.as_bytes();
    let end = bytes.len() - bytes.iter().rev().take_while(|&&byte| is_java_space(byte)).count();
    let text = &line.text[..end];
    let mut from = 0;
    if !text.contains(['\u{85}', '\u{2028}', '\u{2029}']) {
        let blanks = text.bytes().take_while(|&byte| is_java_space(byte)).count();
        if text[blanks..].starts_with('*') {
            from = blanks + 1;
            for _ in 0..2 {
                if text.as_bytes().get(from).is_some_and(|&byte| is_java_space(byte)) {
                    from += 1;
                }
            }
        }
    }
    let mut cleaned = Source::default();
    copy_source(line, from..end, &mut cleaned);
    cleaned
}
