// SPDX-License-Identifier: MIT AND Apache-2.0 WITH LLVM-exception
//! This module extracts the text of a doc comment of C or C++ from its lines, using Clang's line trimming.
//!
//! This file adapts `RawComment::getFormattedLines` of `clang/lib/AST/RawCommentList.cpp` of LLVM 23.1.7.
//! The original file is under the Apache License v2.0 with LLVM Exceptions, and Tersely changed it.
//! The extraction provides the lines, so no lexer walks them.
//! The indent column is the column of the first text of the comment, also when the comment opener line contains none.
//! There `getFormattedLines` counts from column 0, and then the text of an indented comment reads as indented code.

use std::collections::BTreeMap;
use std::ops::Range;

use crate::parse::doc_comments::clang_lines::{CommentLineKind, content_range, leading_blank_len};
use crate::parse::extract::{Comment, CommentLineOffset};
use crate::parse::markdown::Source;
use crate::text::position::{ByteInLine, LineNumber};

/// This struct is where the lexer of Clang starts the text of a line, which the parser of Clang reads raw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Lead {
    /// This is the byte of the source line where the text starts, after the comment marker or the star.
    pub(super) offset: ByteInLine,
    /// This is true for a line of a block comment with no star at its start.
    /// Its text starts at the start of the line.
    pub(super) is_bare: bool,
}

/// This struct is the text of a comment, with the lead of each of its lines by number.
pub(super) struct Text {
    pub(super) source: Source,
    pub(super) leads: BTreeMap<LineNumber, Lead>,
}

/// Returns the text of `line` after its blanks and each `>` that `container_prefix` contains.
/// `container_prefix` starts each masked line of the block after the first.
pub(super) fn content_of<'a>(line: &'a str, container_prefix: &str) -> &'a str {
    let mut content = line.trim_start();
    for _ in container_prefix.matches('>') {
        content = content.strip_prefix('>').map_or(content, str::trim_start);
    }
    content
}

/// Returns the text of `comment`, with a line feed between two lines.
pub(super) fn text_of(comment: &Comment) -> Text {
    let is_block = comment.form.is_c_block();
    let last_index = comment.lines.len().saturating_sub(1);
    let ranges: Vec<Range<CommentLineOffset>> = comment
        .lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            content_range(&line.text_with_syntax, CommentLineKind::for_line(is_block, index, last_index))
        })
        .collect();
    let content_column = |index: usize| {
        let range = &ranges[index];
        let text = comment.lines[index].text_in(range);
        let blank_len = leading_blank_len(text);
        (blank_len < text.len()).then_some(comment.lines[index].source_offset_of(range.start) + blank_len)
    };
    let first_content_line = (0..comment.lines.len()).find(|&index| content_column(index).is_some());
    let indent = first_content_line.and_then(content_column).unwrap_or(ByteInLine::ZERO);
    let mut res = Text { source: Source::default(), leads: BTreeMap::new() };
    for (index, (line, range)) in comment.lines.iter().zip(&ranges).enumerate() {
        if index > 0 {
            res.source.text.push('\n');
            res.source.places.push(None);
        }
        let content = line.text_in(range);
        let skipped_bytes = match first_content_line {
            Some(first) if index > first => leading_blank_len(content).min(indent - line.source_offset_of(range.start)),
            _ => leading_blank_len(content),
        };
        let content_range = range.start + skipped_bytes..range.end;
        res.leads.insert(
            line.number,
            Lead {
                offset: line.source_offset_of(range.start),
                is_bare: is_block && index > 0 && range.start == CommentLineOffset::ZERO,
            },
        );
        res.source.places.extend(line.places_in(&content_range));
        res.source.text.push_str(line.text_in(&content_range));
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::comments_of;

    fn texts(source: &str) -> Vec<String> {
        comments_of("a.hpp", source).unwrap_or_default().iter().map(|comment| text_of(comment).source.text).collect()
    }

    #[test]
    fn the_indent_column_is_the_column_of_the_first_text() {
        assert_eq!(
            texts("/** Creates it.\n    More.\n        code\n */\nint f();\n"),
            ["Creates it.\nMore.\n    code\n"]
        );
        assert_eq!(texts("    /*!\n    @brief foo\n    bar\n    */\nint f();\n"), ["\n@brief foo\nbar\n"]);
        assert_eq!(texts("/**\n *  Foo\n *      code\n */\nint f();\n"), ["\nFoo\n    code\n"]);
        assert_eq!(texts("///  Foo\n///      code\nint f();\n"), ["Foo\n    code"]);
    }
}
