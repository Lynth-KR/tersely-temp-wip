// SPDX-License-Identifier: MIT AND Apache-2.0 WITH Swift-exception
//! This module produces the text that DocC reads from a doc comment, with the source place of each byte.
//!
//! The text reaches DocC in three steps, and each removed byte is markup.
//! In Swift, the Swift compiler splits the comment into lines and removes the comment markers and the margin.
//! It does so in `MarkupContext::getLineList` of `lib/Markup/LineList.cpp`.
//! Second, that compiler drops from each line the indent of the first line that contains any byte, up to its own.
//! `LineList::str` does so, and the slice of `Symbol::serializeDocComment` in `lib/SymbolGraphGen/Symbol.cpp` provides
//! the symbol graph with its lines the same way.
//! In Objective-C and Objective-C++, `RawComment::getFormattedLines` of Clang (LLVM 23.1.7) performs the first two
//! steps.
//! Third, DocC drops the least indent of its lines of text.
//! That is `linesWithoutLeadingWhitespace` in `Sources/SwiftDocC/Model/DocumentationNode.swift` of swift-docc.
//! A run of the compiler on such an input shows what the first two steps do.
//!
//! This file ports code of Swift, swift-markdown and swift-docc (Apache License 2.0), and Tersely changed it.

use std::ops::Range;

use crate::parse::doc_comments::clang_lines;
use crate::parse::extract::{Comment, CommentLineOffset, Line, comment_line_range};
use crate::parse::kind::FileKind;
use crate::parse::language::Language;
use crate::parse::markdown::Source;

/// This struct is the text that DocC reads from one comment.
pub(super) struct Text {
    /// This field contains the lines of the comment joined with a line feed that has no place.
    pub(super) source: Source,
    /// This field contains the byte range in `source.text` of each line, without its line feed.
    pub(super) lines: Vec<Range<usize>>,
}

/// This struct is the part of a source line that a line of the text includes.
#[derive(Clone, Debug)]
struct Part {
    /// This is the index of the source line in the comment.
    index: usize,
    range: Range<CommentLineOffset>,
}

/// This enum records whether a line of a block comment has a following line ending.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LineEnding {
    HasFollowingLine,
    LastLine,
}

/// The compiler counts a space, a tab, a vertical tab and a form feed as indent, one byte each.
/// `measureIndentation` of `LineList.cpp` has this set.
const INDENT: [char; 4] = [' ', '\u{b}', '\u{c}', '\t'];

/// Returns the text of the doc comment `comment`.
/// It opens with `///` or `/**`, or with `//!` or `/*!` in Objective-C or Objective-C++.
/// The compiler removes the comment markers, the margin and its indent for the language of `comment`.
/// Then DocC removes the least indent over the lines of the comment.
/// In Swift, the compiler cuts three bytes from a line comment whatever follows.
/// There `////` leaves a `/`, and `///*` leaves a `*`.
/// `getLineList` removes `2 + !isOrdinary` bytes, and `getCommentKind` in `lib/AST/RawComment.cpp` calls each such
/// comment a doc comment.
/// A run of the compiler on such a comment shows it.
pub(super) fn text_of(comment: &Comment) -> Text {
    let lines: Vec<&Line> = comment.lines.iter().collect();
    let mut parts: Vec<Part> = if comment.code_kind.and_then(FileKind::language) == Some(Language::ObjectiveC) {
        clang_lines::formatted_line_ranges(comment)
            .into_iter()
            .enumerate()
            .map(|(index, range)| Part { index, range })
            .collect()
    } else {
        let mut parts: Vec<Part> = if comment.form.is_c_block() { block_parts(&lines) } else { line_parts(&lines) };
        drop_indent(&lines, &mut parts);
        parts
    };
    drop_least_indent(&lines, &mut parts);
    let mut source = Source::default();
    let mut line_ranges = Vec::with_capacity(parts.len());
    for (index, line) in lines.iter().enumerate() {
        let Some(part) = parts.iter().find(|part| part.index == index) else {
            continue;
        };
        if !line_ranges.is_empty() {
            source.text.push('\n');
            source.places.push(None);
        }
        let begin = source.text.len();
        source.places.extend(line.places_in(&part.range));
        source.text.push_str(line.text_in(&part.range));
        line_ranges.push(begin..source.text.len());
    }
    Text { source, lines: line_ranges }
}

/// Returns the part of each line of a run of `///` comments after its comment marker.
/// `getLineList` drops the comment marker and then the line ending of the line (`rtrim("\n\r")`).
fn line_parts(lines: &[&Line]) -> Vec<Part> {
    lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let text = &line.text_with_syntax;
            Part { index, range: comment_line_range(3.min(text.len())..text.trim_end_matches(['\n', '\r']).len()) }
        })
        .collect()
}

/// Returns the lines of a block comment, as `getLineList` of `LineList.cpp` cuts them.
/// The column of the comment is the byte offset of the `/**` in its line.
/// In `getLineList`, that column is `ColumnIndent - 1`.
///
/// It drops `*/` (or a lone `/`, as `getLineList` does).
/// It drops `/**` too, regardless of what follows it.
/// When a line ending immediately follows `/**`, it drops that ending and then looks for a margin in the next line.
/// The comment has a margin when that line opens with as many spaces as that column and then ` * `.
/// It also has a margin when only ` *` follows those spaces before the line ending.
/// Then each line that opens in either way loses its margin.
fn block_parts(lines: &[&Line]) -> Vec<Part> {
    let column = lines.first().map_or(0, |line| line.start.get());
    let last_index = lines.len().saturating_sub(1);
    let mut parts: Vec<Part> = lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let text = &line.text_with_syntax;
            Part { index, range: comment_line_range((if index == 0 { 3.min(text.len()) } else { 0 })..text.len()) }
        })
        .collect();
    if let Some(part) = parts.get_mut(last_index) {
        let text = lines[last_index].text_in(&part.range);
        if text.ends_with("*/") {
            part.range.end -= 2;
        } else if text.ends_with('/') {
            part.range.end -= 1;
        }
    }
    // `block_parts` removes the line ending right after `/**` along with the comment opener.
    // A comment that has no more bytes after the comment opener and the comment closer has no line at all.
    let is_first_empty = parts.first().is_some_and(|part| part.range.is_empty());
    let mut res = Vec::with_capacity(parts.len());
    let mut start = 0;
    if is_first_empty {
        if lines.len() == 1 {
            return res;
        }
        start = 1;
    }
    // `getLineList` looks for a margin only when a line ending follows the comment opener.
    let second_line_ending = if 1 < last_index { LineEnding::HasFollowingLine } else { LineEnding::LastLine };
    let has_margin =
        is_first_empty && measure_margin(lines[1].text_in(&parts[1].range), column, second_line_ending) != 0;
    for (index, mut part) in parts.into_iter().enumerate().skip(start) {
        // `block_parts` removes a last line that contains nothing before `*/`.
        // The text then ends with a line ending, and `getLineList` stops at the end of the text.
        if index == last_index && part.range.is_empty() {
            continue;
        }
        if has_margin {
            let line_ending = if index < last_index { LineEnding::HasFollowingLine } else { LineEnding::LastLine };
            part.range.start += measure_margin(lines[index].text_in(&part.range), column, line_ending);
        }
        res.push(part);
    }
    res
}

/// Returns the length of the margin that opens `line`, or 0, as `measureASCIIArt` of `LineList.cpp` does.
/// `line_ending` indicates whether a line ending follows the line in the text of the comment.
/// The last line of a block comment has none, because the compiler cuts the comment at its `*/`.
/// So the compiler retains the ` *` of such a last line as text.
fn measure_margin(line: &str, column: usize, line_ending: LineEnding) -> usize {
    let Some(rest) = line.strip_prefix(&" ".repeat(column)) else {
        return 0;
    };
    if rest.starts_with(" * ") {
        column + 3
    } else if line_ending == LineEnding::HasFollowingLine && rest == " *" {
        column + 2
    } else {
        0
    }
}

/// Returns the count of the leading bytes of `text` that the compiler counts as indent.
/// A line of blanks has all its bytes as indent.
fn measure_indent(text: &str) -> usize {
    text.len() - text.trim_start_matches(INDENT).len()
}

/// Drops from each line the indent of the first line that contains any byte, up to the indent that the line has.
/// A line of blanks contains bytes, so it can decide the indent.
/// `LineList::str` and the symbol graph do this.
/// For example, a first line of seven blanks sets an indent of seven for the lines below it.
fn drop_indent(lines: &[&Line], parts: &mut [Part]) {
    let line = |part: &Part| lines[part.index].text_in(&part.range);
    let Some(first) = parts.iter().find(|part| !line(part).is_empty()) else {
        return;
    };
    let indent = measure_indent(line(first));
    for part in parts.iter_mut() {
        part.range.start += indent.min(measure_indent(line(part)));
    }
}

/// Drops the least count of leading whitespace characters among the lines that contain text.
/// A line of blanks supplies no count, and it loses what it has up to that count.
/// A comment of blank lines only stays as it is.
/// `linesWithoutLeadingWhitespace` counts characters, and a character is whitespace as the Unicode property says.
fn drop_least_indent(lines: &[&Line], parts: &mut [Part]) {
    let line = |part: &Part| lines[part.index].text_in(&part.range);
    let count = |text: &str| text.chars().take_while(|ch| ch.is_whitespace()).count();
    let least = parts.iter().map(line).filter(|text| text.chars().any(|ch| !ch.is_whitespace())).map(count).min();
    let Some(least) = least else {
        return;
    };
    for part in parts.iter_mut() {
        let text = line(part);
        let bytes = text.char_indices().nth(least).map_or(text.len(), |(offset, _)| offset);
        part.range.start += bytes;
    }
}
