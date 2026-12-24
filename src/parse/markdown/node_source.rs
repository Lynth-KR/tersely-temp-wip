// SPDX-License-Identifier: MIT
//! This module finds the source of the nodes of `comrak`, for each reader that walks its tree.
//!
//! `comrak` reports a line and a column of a node, and the literal of an HTML block without a position for each line.
//! The functions here map both to the bytes of the text.
//! They read the syntax that opens or ends a line.
//! So they change only with `comrak`.
//! What a node means to a doc format belongs to the reader of that format.

use std::ops::{Range, RangeInclusive};

use ::comrak::nodes::{LineColumn, Node, NodeValue};

use super::lead::{BlockOpener, TextLines};
use crate::parse::ir::blocks::Break;
use crate::parse::ir::map::Place;

impl TextLines<'_> {
    pub(super) fn offset_of(&self, position: LineColumn) -> usize {
        (self.start(position.line.saturating_sub(1)) + position.column.saturating_sub(1)).min(self.source.text.len())
    }

    pub(crate) fn byte_range_of(&self, node: Node<'_>) -> Range<usize> {
        let sourcepos = node.data.borrow().sourcepos;
        let text = &self.source.text;
        // comrak 1.4.0 counts columns in UTF-8 bytes, so each offset falls on a character boundary.
        // If comrak reports a wrong position, the rounding prevents a panic in a caller that slices the text there.
        let start = text.floor_char_boundary(self.offset_of(sourcepos.start));
        let end = text.ceil_char_boundary((self.offset_of(sourcepos.end) + 1).min(text.len()));
        start..end.max(start)
    }

    /// Returns the byte range between the delimiters of `node`, such as a code span.
    /// Each delimiter is `delimiter_len` bytes long.
    pub(crate) fn content_range_of(&self, node: Node<'_>, delimiter_len: usize) -> Range<usize> {
        let range = self.byte_range_of(node);
        let content_start = range.start + delimiter_len;
        content_start..range.end.saturating_sub(delimiter_len).max(content_start)
    }

    /// Returns the byte range of the address of the link `node`, or `None` when the link has a text in `[]`.
    /// An autolink, in `<>` or bare, is its own address.
    pub(crate) fn autolink_range_of(&self, node: Node<'_>) -> Option<Range<usize>> {
        let range = self.byte_range_of(node);
        match self.source.text.as_bytes().get(range.start) {
            Some(b'[') => None,
            Some(b'<') => Some(self.content_range_of(node, "<".len())),
            _ => Some(range),
        }
    }

    /// Returns the byte of the text for each byte of `literal`, the literal of the HTML block `node`.
    ///
    /// Each line of the block produces one line of the literal, but the two lines can start differently.
    /// comrak 1.4.0 omits the prefix of each container from the literal, such as `> ` or the indent of a list item
    /// (`add_line` in `parser/mod.rs`).
    /// It also expands into spaces a tab that a container consumes in part.
    /// Both changes are at the start of the line, so the rest of the line is the same in both lines.
    /// So the function compares the two lines from their ends.
    /// A space of an expanded tab originates from no byte of its own, and neither does a line feed of the literal.
    pub(crate) fn html_block_offsets(&self, node: Node<'_>, literal: &str) -> Vec<Option<usize>> {
        let first_line_index = *line_indices_of(node).start();
        let mut offsets = Vec::with_capacity(literal.len());
        for (index, literal_line) in literal.split_inclusive('\n').enumerate() {
            let literal_text = literal_line.strip_suffix('\n').unwrap_or(literal_line);
            let line_index = first_line_index + index;
            // comrak ends each line of the literal with a line feed, also where the text has a carriage return.
            let source_text = self.line(line_index).trim_end_matches(['\n', '\r']);
            let common_len = common_suffix_len(literal_text, source_text);
            let common_start = self.start(line_index) + source_text.len() - common_len;
            offsets.extend(std::iter::repeat_n(None, literal_text.len() - common_len));
            offsets.extend((common_start..common_start + common_len).map(Some));
            offsets.extend(std::iter::repeat_n(None, literal_line.len() - literal_text.len()));
        }
        offsets
    }

    /// Returns the source place of each byte of `literal`, the literal of the HTML block `node`.
    pub(crate) fn html_block_places(&self, node: Node<'_>, literal: &str) -> Vec<Option<Place>> {
        let offsets = self.html_block_offsets(node, literal);
        offsets.into_iter().map(|offset| offset.and_then(|offset| self.source.place(offset))).collect()
    }
}

/// Returns the byte length of the longest text that ends both `left` and `right`.
fn common_suffix_len(left: &str, right: &str) -> usize {
    let char_pairs = left.chars().rev().zip(right.chars().rev());
    char_pairs.take_while(|(left_char, right_char)| left_char == right_char).map(|(ch, _)| ch.len_utf8()).sum()
}

pub(crate) fn line_indices_of(node: Node<'_>) -> RangeInclusive<usize> {
    let sourcepos = node.data.borrow().sourcepos;
    let first_line_index = sourcepos.start.line.saturating_sub(1);
    first_line_index..=sourcepos.end.line.saturating_sub(1).max(first_line_index)
}

/// Returns the syntax that opens the text of the paragraph or the heading `node`.
pub(crate) fn block_opener_of(node: Node<'_>) -> BlockOpener {
    let is_atx_heading = matches!(&node.data.borrow().value, NodeValue::Heading(heading) if !heading.setext);
    if is_atx_heading {
        return BlockOpener::AtxHeading;
    }
    let first_line = node.data.borrow().sourcepos.start.line;
    // comrak 1.4.0 removes a paragraph that contains only a task marker.
    // So the first child of the task item can be a later paragraph.
    let follows_task_marker = node.previous_sibling().is_none()
        && node.parent().is_some_and(|parent| {
            matches!(&parent.data.borrow().value, NodeValue::TaskItem(task) if task.symbol_sourcepos.start.line == first_line)
        });
    if follows_task_marker { BlockOpener::TaskMarker } else { BlockOpener::None }
}

/// Returns the kind of the break of `value`, a soft or a hard line break of comrak.
pub(crate) fn break_of(value: &NodeValue) -> Break {
    if matches!(value, NodeValue::LineBreak) { Break::Hard } else { Break::Soft }
}
