// SPDX-License-Identifier: MIT
//! This module finds where the text of each line of a Markdown block starts, after the markers of its containers.
//!
//! A parser reports the position of a block and of its inline nodes, but not the start of each line of the block.
//! The first inline node of a line does not mark that start.
//! A link, an HTML tag or a code span can continue from the line before, and the next node then starts after it.
//! So this module matches the containers of the block on each line, as the block structure of CommonMark 0.31.2 does.

use std::collections::BTreeMap;
use std::ops::{Add, AddAssign, Range, RangeInclusive, Sub};

use super::Source;
use crate::parse::ir::blocks::{BlockLead, Kind, Run, push};
use crate::parse::ir::map::Place;
use crate::text::position::ByteOffset;

/// This is a count of the columns of a line, where a tab reaches the next multiple of `TAB_STOP`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct ColumnCount(usize);

impl ColumnCount {
    const ZERO: Self = Self(0);
    const ONE: Self = Self(1);
    const MAX: Self = Self(usize::MAX);

    /// Returns the columns of `byte_count` bytes that contain no tab, such as the bytes of a marker.
    /// Each byte is one column.
    const fn of_bytes(byte_count: usize) -> Self {
        Self(byte_count)
    }

    /// Returns the columns of a tab that follows this number of columns.
    const fn next_tab_columns(self) -> Self {
        Self(TAB_STOP - self.0 % TAB_STOP)
    }
}

impl Add for ColumnCount {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self(self.0 + other.0)
    }
}

impl AddAssign for ColumnCount {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

impl Sub for ColumnCount {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self(self.0 - other.0)
    }
}

/// A tab reaches the next multiple of this number of columns.
const TAB_STOP: usize = 4;

/// CommonMark defines an indented code block by this number of columns before its text.
/// So a line with such an indent opens no container and continues no block quote.
const CODE_INDENT: ColumnCount = ColumnCount(4);

/// cmark and `comrak` skip this character at the start of a text, where it states only the encoding of the file.
const BYTE_ORDER_MARK: &str = "\u{feff}";

/// This enum is a construct that contains blocks and that leads each of their lines with a marker or an indent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ContainerKind {
    BlockQuote,
    ListItem,
    FootnoteDefinition,
}

/// This enum is the syntax that opens the text of a block after the markers of its containers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlockOpener {
    None,
    /// The run of `#` opens an ATX heading.
    AtxHeading,
    /// The marker `[ ]` or `[x]` opens the first paragraph of an item of a task list.
    TaskMarker,
    /// The marker of an alert, such as `[!NOTE]`, opens the first paragraph of a block quote.
    AlertMarker,
}

/// This enum is what a container requires on a line after its first.
#[derive(Clone, Copy)]
enum Continuation {
    QuoteMarker,
    Indent { columns: ColumnCount },
}

struct Container {
    /// This is the index of the line that contains the marker of the container.
    first_line_index: usize,
    /// This is the byte length of the marker, without the blanks after it.
    marker_len: usize,
    /// This is the largest number of columns after the marker that belong to the container on its first line.
    /// The blanks after them belong to the content, such as the indent of the marker of a nested container.
    padding: ColumnCount,
    continuation: Continuation,
}

/// This marker type names a line of the text that a parser of Markdown reads.
/// The text has lost the comment syntax, so its offsets differ from those of the source line.
struct MarkdownLine;

/// This struct is a position in a line, whose column counts each tab to its tab stop.
struct LineCursor<'a> {
    line: &'a [u8],
    offset: ByteOffset<MarkdownLine>,
    /// A container can consume a part of a tab, so the column can be inside the tab at `offset`.
    column: ColumnCount,
}

impl<'a> LineCursor<'a> {
    fn new(line_index: usize, line: &'a str) -> Self {
        let has_byte_order_mark = line_index == 0 && line.starts_with(BYTE_ORDER_MARK);
        let offset = ByteOffset::new(if has_byte_order_mark { BYTE_ORDER_MARK.len() } else { 0 });
        Self { line: line.as_bytes(), offset, column: ColumnCount::ZERO }
    }

    /// Moves past at most `columns` columns of blanks, and returns how many columns it passed.
    fn skip_blank_columns(&mut self, columns: ColumnCount) -> ColumnCount {
        let mut skipped_columns = ColumnCount::ZERO;
        while skipped_columns < columns {
            match self.line.get(self.offset.get()) {
                Some(b' ') => {
                    self.offset += 1;
                    self.column += ColumnCount::ONE;
                    skipped_columns += ColumnCount::ONE;
                }
                Some(b'\t') => {
                    let tab_columns = self.column.next_tab_columns();
                    let consumed_columns = tab_columns.min(columns - skipped_columns);
                    self.offset += usize::from(consumed_columns == tab_columns);
                    self.column += consumed_columns;
                    skipped_columns += consumed_columns;
                }
                _ => break,
            }
        }
        skipped_columns
    }

    fn skip_non_blank_bytes(&mut self, byte_count: usize) {
        // If a parser reports a wrong position, the limit prevents an offset in a later line.
        self.offset = (self.offset + byte_count).min(ByteOffset::new(self.line.len()));
        self.column += ColumnCount::of_bytes(byte_count);
    }

    fn line_tail(&self) -> &'a [u8] {
        self.line.get(self.offset.get()..).unwrap_or_default()
    }

    /// Moves past the marker or the indent of `container` on the line `line_index`.
    /// If the line does not continue the container, `enter` returns `false` and does not move.
    /// A lazy line does not continue the container.
    fn enter(&mut self, container: &Container, line_index: usize) -> bool {
        let (start_offset, start_column) = (self.offset, self.column);
        match container.continuation {
            Continuation::QuoteMarker => {
                let indent = self.skip_blank_columns(ColumnCount::MAX);
                if indent >= CODE_INDENT || self.line.get(self.offset.get()) != Some(&b'>') {
                    (self.offset, self.column) = (start_offset, start_column);
                    return false;
                }
                self.skip_non_blank_bytes(container.marker_len);
                self.skip_blank_columns(container.padding);
                true
            }
            Continuation::Indent { .. } if line_index == container.first_line_index => {
                self.skip_blank_columns(ColumnCount::MAX);
                self.skip_non_blank_bytes(container.marker_len);
                self.skip_blank_columns(container.padding);
                true
            }
            Continuation::Indent { columns } => {
                if self.skip_blank_columns(columns) < columns {
                    (self.offset, self.column) = (start_offset, start_column);
                    return false;
                }
                true
            }
        }
    }

    /// Moves past the syntax of `opener` and the blanks after it.
    fn skip_opener(&mut self, opener: BlockOpener) {
        let opener_len = match opener {
            BlockOpener::None => return,
            BlockOpener::AtxHeading => self.line_tail().iter().take_while(|&&byte| byte == b'#').count(),
            BlockOpener::TaskMarker => "[x]".len(),
            BlockOpener::AlertMarker => self.line_tail().iter().take_while(|&&byte| byte != b']').count() + "]".len(),
        };
        self.skip_non_blank_bytes(opener_len);
        self.skip_blank_columns(ColumnCount::MAX);
    }
}

/// This struct contains the containers that are open at the block that a reader visits, outermost first.
pub(crate) struct ContainerStack {
    containers: Vec<Container>,
}

impl ContainerStack {
    pub(crate) const fn new() -> Self {
        Self { containers: Vec::new() }
    }

    /// Opens a container of `kind` whose marker is on the line `line_index` of `lines`.
    pub(crate) fn open(&mut self, kind: ContainerKind, line_index: usize, lines: &TextLines<'_>) {
        let mut cursor = self.cursor_in_containers(line_index, lines);
        let indent = cursor.skip_blank_columns(ColumnCount::MAX);
        let line_tail = cursor.line_tail();
        let container = match kind {
            // One column of blanks after the `>` belongs to the marker on each line.
            ContainerKind::BlockQuote => Container {
                first_line_index: line_index,
                marker_len: ">".len(),
                padding: ColumnCount::ONE,
                continuation: Continuation::QuoteMarker,
            },
            ContainerKind::ListItem => {
                let digit_count = line_tail.iter().take_while(|byte| byte.is_ascii_digit()).count();
                // A bullet is one byte, and one delimiter follows the digits of an ordered marker.
                let marker_len = digit_count + 1;
                cursor.skip_non_blank_bytes(marker_len);
                let blank_columns = cursor.skip_blank_columns(ColumnCount::MAX);
                let is_blank_after = cursor.line_tail().first().is_none_or(|byte| matches!(byte, b'\n' | b'\r'));
                // Five columns of blanks or more open indented code in the item, so only one belongs to the marker.
                // If no text follows the marker, CommonMark starts the content one column after it.
                let padding =
                    if is_blank_after || blank_columns > CODE_INDENT { ColumnCount::ONE } else { blank_columns };
                Container {
                    first_line_index: line_index,
                    marker_len,
                    padding,
                    continuation: Continuation::Indent {
                        columns: indent + ColumnCount::of_bytes(marker_len) + padding,
                    },
                }
            }
            ContainerKind::FootnoteDefinition => Container {
                first_line_index: line_index,
                marker_len: line_tail.windows(2).position(|pair| pair == b"]:").map_or(0, |offset| offset + 2),
                // comrak 1.4.0 and pulldown-cmark 0.11.3 read all blanks after the marker as a part of it.
                padding: ColumnCount::MAX,
                // Both parsers require this indent on the other lines, whatever the width of the marker.
                continuation: Continuation::Indent { columns: CODE_INDENT },
            },
        };
        self.containers.push(container);
    }

    /// Closes the innermost container.
    pub(crate) fn close(&mut self) {
        self.containers.pop();
    }

    /// Returns a cursor on the line `line_index` after the marker or the indent of each open container.
    /// The markers of the containers after one that the line does not continue are text.
    fn cursor_in_containers<'a>(&self, line_index: usize, lines: &TextLines<'a>) -> LineCursor<'a> {
        let mut cursor = LineCursor::new(line_index, lines.line(line_index));
        for container in &self.containers {
            if !cursor.enter(container, line_index) {
                break;
            }
        }
        cursor
    }

    /// Returns the byte offset where the text of the line `line_index` starts after the markers of the open containers.
    pub(crate) fn text_offset(&self, line_index: usize, lines: &TextLines<'_>) -> usize {
        let mut cursor = self.cursor_in_containers(line_index, lines);
        cursor.skip_blank_columns(ColumnCount::MAX);
        lines.start(line_index) + cursor.offset.get()
    }

    /// Adds the bytes of the text in `range` to `runs` as code, and a break for each line feed among them.
    /// The markers of the containers after a line feed are not code.
    pub(crate) fn push_code_range(&self, range: Range<usize>, lines: &TextLines<'_>, runs: &mut Vec<Run>) {
        let source = lines.source;
        let bytes = source.text.as_bytes();
        let end = range.end.min(bytes.len());
        let mut offset = range.start;
        while offset < end {
            if bytes[offset] == b'\n' {
                runs.push(Run::soft_break());
                offset = self.text_offset(lines.line_index_of(offset + 1), lines).min(end);
            } else {
                let ch = source.text[offset..].chars().next().unwrap_or(' ');
                push(runs, Kind::Masked, ch, source.place(offset));
                offset += ch.len_utf8();
            }
        }
    }

    /// Returns what leads the lines `line_indices` of a block in the open containers.
    /// `opener` opens the text of that block.
    /// A line without text, such as the first line of a block comment, has no part in the lead.
    pub(crate) fn lead(
        &self,
        mut line_indices: RangeInclusive<usize>,
        opener: BlockOpener,
        lines: &TextLines<'_>,
    ) -> BlockLead {
        let content_place = |line_index: usize| lines.place_from(self.text_offset(line_index, lines), line_index);
        let Some(first_line_index) = line_indices.find(|&line_index| content_place(line_index).is_some()) else {
            return BlockLead::default();
        };
        let mut cursor = self.cursor_in_containers(first_line_index, lines);
        cursor.skip_blank_columns(ColumnCount::MAX);
        cursor.skip_opener(opener);
        let line_start = lines.start(first_line_index);
        let mut content_starts = BTreeMap::new();
        for place in std::iter::once(lines.place_from(line_start + cursor.offset.get(), first_line_index))
            .chain(line_indices.map(content_place))
            .flatten()
        {
            // A lone carriage return splits a source line into lines of CommonMark.
            // The content of the source line starts in the first of them.
            content_starts.entry(place.line).or_insert(place.offset);
        }
        let start = lines.place_from(line_start, first_line_index).map(|place| place.offset).unwrap_or_default();
        BlockLead { start, content_starts }
    }
}

impl BlockLead {
    /// Returns the lead of the blocks of `source`, a text whose format has no marker of a container.
    pub(crate) fn of_text(source: &Source) -> Self {
        let line_starts = super::commonmark_line_starts(&source.text);
        let lines = TextLines { source, line_starts: &line_starts };
        ContainerStack::new().lead(0..=line_starts.len() - 1, BlockOpener::None, &lines)
    }
}

/// This struct pairs the text of a reader with the byte offset of the start of each of its lines.
#[derive(Clone, Copy)]
pub(crate) struct TextLines<'a> {
    pub(crate) source: &'a Source,
    pub(crate) line_starts: &'a [usize],
}

impl<'a> TextLines<'a> {
    pub(super) fn start(&self, line_index: usize) -> usize {
        self.line_starts.get(line_index).copied().unwrap_or(self.source.text.len())
    }

    /// Returns the line `line_index` with its line ending, or an empty text after the last line.
    pub(super) fn line(&self, line_index: usize) -> &'a str {
        self.source.text.get(self.start(line_index)..self.start(line_index + 1)).unwrap_or_default()
    }

    /// Returns the place of the first byte that has one, from `offset` to the end of the line `line_index`.
    pub(crate) fn place_from(&self, offset: usize, line_index: usize) -> Option<Place> {
        (offset..self.start(line_index + 1)).find_map(|offset| self.source.place(offset))
    }

    pub(crate) fn line_index_of(&self, offset: usize) -> usize {
        self.line_starts.partition_point(|&start| start <= offset).saturating_sub(1)
    }

    pub(crate) fn line_indices_of(&self, range: &Range<usize>) -> RangeInclusive<usize> {
        let last_offset = range.end.saturating_sub(1).max(range.start);
        self.line_index_of(range.start)..=self.line_index_of(last_offset)
    }
}

#[cfg(test)]
mod tests;
