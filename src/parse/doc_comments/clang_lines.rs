// SPDX-License-Identifier: MIT AND Apache-2.0 WITH LLVM-exception
//! This module extracts the lines of a doc comment of C, C++, Objective-C or Objective-C++ as Clang extracts them.
//!
//! This file ports `RawComment::getFormattedLines` of `clang/lib/AST/RawCommentList.cpp` of LLVM 23.1.7.
//! It also ports the parts of `Lexer::lex` and `Lexer::skipLineStartingDecorations` that `getFormattedLines` runs, from
//! `clang/lib/AST/CommentLexer.cpp`.
//! The original files are under the Apache License v2.0 with LLVM Exceptions, and Tersely changed them.
//! The extraction provides the lines, so no lexer traverses them.

use std::ops::Range;

use crate::parse::extract::{Comment, CommentLineOffset, comment_line_range};
use crate::text::position::ByteInLine;

/// Returns the count of leading blanks in `text`.
pub(super) fn leading_blank_len(text: &str) -> usize {
    text.len() - text.trim_start_matches([' ', '\t']).len()
}

/// This enum describes whether a line belongs to a line comment or to the opening, middle or closing line of a block
/// comment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CommentLineKind {
    LineComment,
    Block { is_first: bool, is_last: bool },
}

impl CommentLineKind {
    pub(super) const fn for_line(is_block: bool, index: usize, last_index: usize) -> Self {
        if is_block { Self::Block { is_first: index == 0, is_last: index == last_index } } else { Self::LineComment }
    }
}

/// Returns the byte range in each line of `comment` after Clang removes its markers, stars and indent.
/// When the opening line contains no text after its marker, `RawComment::getFormattedLines` counts the indent from
/// column 0.
pub(super) fn formatted_line_ranges(comment: &Comment) -> Vec<Range<CommentLineOffset>> {
    let is_block = comment.form.is_c_block();
    let last_index = comment.lines.len().saturating_sub(1);
    let mut indent = ByteInLine::ZERO;
    comment
        .lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let line_kind = CommentLineKind::for_line(is_block, index, last_index);
            let range = content_range(&line.text_with_syntax, line_kind);
            let line_content = line.text_in(&range);
            let blank_len = leading_blank_len(line_content);
            let trimmed_blanks = if index == 0 {
                if !line_content.is_empty() {
                    indent = line.source_offset_of(range.start) + blank_len;
                }
                blank_len
            } else {
                blank_len.min(indent - line.source_offset_of(range.start))
            };
            range.start + trimmed_blanks..range.end
        })
        .collect()
}

/// Returns the byte range of the text of a line of a comment, as the lexer of Clang starts and ends it.
/// A line comment loses `//`, then `/` or `!`, then a `<`.
/// The first line of a block comment loses `/*`, then `*` or `!`, then a `<`.
/// When a star follows the blanks, each other line of a block comment loses its blanks and one star.
/// The last line of a block comment ends at `*/`.
pub(super) fn content_range(text: &str, line_kind: CommentLineKind) -> Range<CommentLineOffset> {
    let bytes = text.as_bytes();
    let blank_len = leading_blank_len(text);
    let (lead, closer_search_start) = match line_kind {
        CommentLineKind::LineComment | CommentLineKind::Block { is_first: true, .. } => {
            let mut offset = (blank_len + 2).min(text.len());
            match bytes.get(offset) {
                Some(b'/' | b'!') if line_kind == CommentLineKind::LineComment => offset += 1,
                Some(b'!') => offset += 1,
                Some(b'*') if bytes.get(offset + 1) != Some(&b'/') => offset += 1,
                _ => {}
            }
            if bytes.get(offset) == Some(&b'<') {
                offset += 1;
            }
            (offset, offset)
        }
        CommentLineKind::Block { is_first: false, .. } => (0, 0),
    };
    let end = match line_kind {
        CommentLineKind::Block { is_last: true, .. } => {
            text[closer_search_start..].find("*/").map_or(text.len(), |offset| closer_search_start + offset)
        }
        CommentLineKind::LineComment | CommentLineKind::Block { is_last: false, .. } => text.len(),
    };
    let start = match line_kind {
        CommentLineKind::Block { is_first: false, .. } if blank_len < end && bytes[blank_len] == b'*' => blank_len + 1,
        CommentLineKind::LineComment | CommentLineKind::Block { .. } => lead,
    };
    comment_line_range(start.min(end)..end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::comments_of;

    fn formatted_texts(source: &str) -> Vec<String> {
        comments_of("a.mm", source)
            .unwrap_or_default()
            .iter()
            .map(|comment| {
                let ranges = formatted_line_ranges(comment);
                comment
                    .lines
                    .iter()
                    .zip(ranges)
                    .map(|(line, range)| line.text_in(&range))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .collect()
    }

    #[test]
    fn a_line_loses_one_star_and_the_last_line_ends_at_its_closer() {
        assert_eq!(formatted_texts("/**\n ** Foo\n **/\nint f();\n"), ["\n* Foo\n"]);
        assert_eq!(formatted_texts("/**< Foo */\nint f;\n"), ["Foo "]);
        assert_eq!(formatted_texts("int f; //!< Foo\n"), ["Foo"]);
    }

    #[test]
    fn the_indent_column_starts_from_the_opening_line_or_from_column_zero() {
        assert_eq!(
            formatted_texts("/** Creates it.\n    More.\n        code\n */\nint f();\n"),
            ["Creates it.\nMore.\n    code\n"]
        );
        assert_eq!(
            formatted_texts("    /*!\n    @brief foo\n    bar\n    */\nint f();\n"),
            ["\n    @brief foo\n    bar\n    "]
        );
        assert_eq!(formatted_texts("/**\n *  Foo\n *      code\n */\nint f();\n"), ["\n  Foo\n      code\n "]);
        assert_eq!(formatted_texts("///  Foo\n///      code\nint f();\n"), ["Foo\n    code"]);
        assert_eq!(formatted_texts("/**   \n *    Foo\n */\nint f();\n"), ["\nFoo\n"]);
        assert_eq!(formatted_texts("/** \n *    Foo\n */\nint f();\n"), ["\n  Foo\n"]);
    }
}
