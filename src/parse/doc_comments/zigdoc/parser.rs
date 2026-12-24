// SPDX-License-Identifier: MIT
//! This module ports the Markdown parser of Autodoc in Zig 0.17.1, `lib/docs/wasm/markdown/Parser.zig`.
//!
//! The parser accepts the lines of a text one by one and builds the blocks, as `Parser.zig` does.
//! Each function retains the name and the order of the function that it ports.
//! In place of the nodes and the strings of `Document.zig`, the parser retains the source place of each byte.
//! `feedLine` copies each trimmed line into `scratch_string`, which loses the place of its bytes.
//! The parser produces each block of prose as runs, with the kind of each byte.
//!
//! The port drops the data that only the renderer reads.
//! It drops the start number and the tightness of a list, the cells of a table and the tag of a code block.
//! A table produces no block, so the parser decides which lines are rows and produces no run for a cell.

use std::ops::Range;

use crate::parse::ir::blocks::{BlockLead, Kind, Run, push};
use crate::parse::ir::map::Place;
use crate::parse::ir::units::bare_autolinks;
use crate::text::position::LineNumber;

use crate::parse::nesting::{MAX_LEVELS, NestingOverflow};

/// `max_table_columns` is the maximum number of cells that a row of a table contains.
/// A line with more cells is not a row.
const MAX_TABLE_COLUMNS: usize = 128;

/// This struct is a line that the parser accepts.
/// This struct contains the text of the line and the source place of each byte.
pub(crate) struct Line<'a> {
    pub(crate) text: &'a str,
    pub(crate) places: &'a [Option<Place>],
    /// This is the number of the source line, which a line of a code block records.
    pub(crate) number: LineNumber,
}

/// This struct is the text and the places of the inline content of a block, and the alt text of each image in it.
#[derive(Debug, Default)]
pub(crate) struct Content {
    pub(crate) runs: Vec<Run>,
    /// This field contains the alt text of each outermost image, in the order of the source.
    pub(crate) alts: Vec<Vec<Run>>,
    pub(crate) lead: BlockLead,
}

/// This enum is a node of the document that the parser produces.
#[derive(Debug)]
pub(crate) enum Node {
    Paragraph(Content),
    Heading(u8, Content),
    List(Vec<Node>),
    ListItem(Vec<Node>),
    BlockQuote(Vec<Node>),
    CodeBlock,
    Table,
    TableRow,
    ThematicBreak,
}

/// This enum is `Block.Data.ListMarker`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ListMarker {
    Dash,
    Star,
    Plus,
    NumberDot,
    NumberParen,
}

/// This enum is `Block.Tag` with the content of each tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tag {
    List(ListMarker),
    ListItem { continuation_indent: usize },
    Table,
    TableRow,
    Heading(u8),
    CodeBlock { fence_len: usize, indent: usize },
    Blockquote,
    Paragraph,
    ThematicBreak,
}

/// This enum is `Block.ContentType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ContentType {
    Blocks,
    Inlines,
    RawInlines,
    Nothing,
}

/// This struct is `Block`, a block that still accepts children.
#[derive(Clone, Copy, Debug)]
struct Block {
    tag: Tag,
    /// This is `extra_start`, the first of its children in `Parser::scratch_extra`.
    extra_start: usize,
    /// This is `string_start`, the first byte of its text in `Parser::scratch_string`.
    string_start: usize,
}

impl Block {
    /// Ports `Block.canAccept`.
    fn can_accept(self) -> ContentType {
        match self.tag {
            Tag::List(_) | Tag::ListItem { .. } | Tag::Table | Tag::Blockquote => ContentType::Blocks,
            Tag::Heading(_) | Tag::Paragraph => ContentType::Inlines,
            Tag::CodeBlock { .. } => ContentType::RawInlines,
            Tag::TableRow | Tag::ThematicBreak => ContentType::Nothing,
        }
    }

    /// Returns the offset in `line` of the part that continues the block, or `None`.
    /// This function ports `Block.match`.
    fn matches(self, line: &[u8]) -> Option<usize> {
        let unindented = trim_start(line);
        let indent = line.len() - unindented.len();
        match self.tag {
            Tag::List(_) => Some(0),
            Tag::ListItem { continuation_indent } => {
                if indent >= continuation_indent {
                    Some(continuation_indent)
                } else if unindented.is_empty() {
                    // More indented content can follow a blank line.
                    Some(line.len())
                } else {
                    None
                }
            }
            Tag::Table | Tag::Paragraph => (!unindented.is_empty()).then_some(0),
            Tag::TableRow | Tag::Heading(_) | Tag::ThematicBreak => None,
            Tag::CodeBlock { fence_len, indent: fence_indent } => {
                let trimmed = trim_end(unindented);
                if trimmed.iter().any(|&byte| byte != b'`') || trimmed.len() != fence_len {
                    Some(indent.min(fence_indent))
                } else {
                    None
                }
            }
            Tag::Blockquote => unindented.starts_with(b">").then_some(indent + 1),
        }
    }
}

/// This enum is `BlockStart.Tag` with the content of each tag.
#[derive(Clone, Debug, PartialEq, Eq)]
enum StartTag {
    ListItem {
        marker: ListMarker,
        continuation_indent: usize,
    },
    /// The field contains the byte ranges of the cells in the line.
    TableRow(Vec<Range<usize>>),
    Heading(u8),
    CodeBlock {
        fence_len: usize,
        indent: usize,
    },
    Blockquote,
    Paragraph,
    ThematicBreak,
}

/// This struct is `BlockStart`, the start of a new block in a line.
#[derive(Clone, Debug)]
struct BlockStart {
    tag: StartTag,
    /// This is the offset in the line of `rest`, the part of the line after the start.
    rest: usize,
    /// This is the offset in the line of the marker of a list item or of a block quote.
    marker: usize,
}

/// This struct is the inline content that the blocks collect, `scratch_string`, with the place of each byte.
#[derive(Default)]
struct Scratch {
    bytes: Vec<u8>,
    places: Vec<Option<Place>>,
}

#[derive(Default)]
pub(crate) struct Parser {
    scratch_extra: Vec<Node>,
    scratch_string: Scratch,
    /// This is what leads the lines of the paragraph or the heading that is open.
    /// Such a block contains no other block, so at most one is open.
    inline_lead: BlockLead,
    pending_blocks: Vec<Block>,
    pub(crate) code_lines: Vec<LineNumber>,
    pub(crate) table_lines: Vec<LineNumber>,
    /// When a list item or a block quote opens past `MAX_LEVELS` levels, the parser sets this field.
    /// The parser accepts no line afterward.
    pub(crate) nesting_overflow: Option<NestingOverflow>,
}

impl Parser {
    /// Accepts the line `line`, which has no line end.
    /// This function ports `feedLine`.
    pub(crate) fn feed_line(&mut self, line: &Line<'_>) {
        if self.nesting_overflow.is_some() {
            return;
        }
        let bytes = line.text.as_bytes();
        let mut rest = 0;
        let mut first_unmatched = self.pending_blocks.len();
        for (index, block) in self.pending_blocks.iter().enumerate() {
            if let Some(offset) = block.matches(&bytes[rest..]) {
                rest += offset;
            } else {
                first_unmatched = index;
                break;
            }
        }

        let count = self.pending_blocks.len();
        let in_code_block = self.last_is(|tag| matches!(tag, Tag::CodeBlock { .. }));
        let code_block_end = in_code_block && first_unmatched + 1 == count;
        // A new block cannot start inside a code block or at its end, so a closing fence opens no block.
        let mut maybe_block_start =
            if !in_code_block || first_unmatched + 2 <= count { start_block(bytes, rest) } else { None };
        if in_code_block && first_unmatched + 1 >= count {
            self.code_lines.push(line.number);
        }

        // When the line starts no block and the last open block is a paragraph, it lazily continues that paragraph.
        if maybe_block_start.is_none() && !is_blank(&bytes[rest..]) && self.last_is(|tag| tag == Tag::Paragraph) {
            self.add_scratch_string_line(line, rest + leading_blanks(&bytes[rest..]));
            return;
        }

        // A new block closes a paragraph, though the paragraph does not match the line as a closing condition.
        if maybe_block_start.is_some() && self.last_is(|tag| tag == Tag::Paragraph) {
            self.close_last_block();
        }

        while self.pending_blocks.len() > first_unmatched {
            self.close_last_block();
        }

        while let Some(block_start) = maybe_block_start.take() {
            let tag = &block_start.tag;
            rest = block_start.rest;
            self.append_block_start(&block_start, line);
            if self.nesting_overflow.is_some() {
                return;
            }
            if matches!(tag, StartTag::TableRow(_)) {
                self.table_lines.push(line.number);
            }
            // A heading contains only inline content.
            if matches!(tag, StartTag::Heading(_)) {
                break;
            }
            // An opening fence contains no other content.
            if matches!(tag, StartTag::CodeBlock { .. }) {
                self.code_lines.push(line.number);
                return;
            }
            maybe_block_start = start_block(bytes, rest);
        }

        // The closing fence of a code block is not text of the block.
        if code_block_end {
            return;
        }

        let can_accept = self.pending_blocks.last().map_or(ContentType::Blocks, |block| block.can_accept());
        let trimmed = rest + leading_blanks(&bytes[rest..]);
        match can_accept {
            ContentType::Blocks => {
                if trimmed < bytes.len() {
                    self.append_block_start(
                        &BlockStart { tag: StartTag::Paragraph, rest: trimmed, marker: trimmed },
                        line,
                    );
                    self.add_scratch_string_line(line, trimmed);
                }
            }
            ContentType::Inlines => self.add_scratch_string_line(line, trimmed),
            ContentType::RawInlines => self.add_scratch_string_line(line, rest),
            ContentType::Nothing => {}
        }
    }

    /// Closes every block and returns the nodes of the document.
    /// This function ports `endInput`.
    pub(crate) fn end_input(mut self) -> Vec<Node> {
        if self.nesting_overflow.is_some() {
            return Vec::new();
        }
        while !self.pending_blocks.is_empty() {
            self.close_last_block();
        }
        self.scratch_extra
    }

    fn last_is(&self, test: impl Fn(Tag) -> bool) -> bool {
        self.pending_blocks.last().is_some_and(|block| test(block.tag))
    }

    /// Ports `appendBlockStart`.
    fn append_block_start(&mut self, block_start: &BlockStart, line: &Line<'_>) {
        if let Some(last) = self.pending_blocks.last() {
            let should_close_list = match (last.tag, &block_start.tag) {
                (Tag::List(marker), StartTag::ListItem { marker: new, .. }) => marker != *new,
                (Tag::List(_), _) => true,
                _ => false,
            };
            // A row is the only child of a table.
            let should_close_table = last.tag == Tag::Table && !matches!(block_start.tag, StartTag::TableRow(_));
            if should_close_list || should_close_table {
                self.close_last_block();
            }
        }

        if let StartTag::ListItem { marker, .. } = block_start.tag
            && !self.last_is(|tag| matches!(tag, Tag::List(_)))
        {
            self.push_block(Tag::List(marker));
        }

        if let StartTag::TableRow(cells) = &block_start.tag {
            if !self.last_is(|tag| tag == Tag::Table) {
                self.push_block(Tag::Table);
            }
            let table_start = self.pending_blocks.last().map_or(0, |table| table.extra_start);
            let current_row = self.scratch_extra.len() - table_start;
            // The first or the second row can be the header delimiter row, which produces no row.
            if current_row <= 1 {
                let text = line.text.as_bytes();
                if parse_table_header_delimiter(cells.iter().map(|cell| &text[cell.clone()])) {
                    return;
                }
            }
        }

        let tag = match block_start.tag {
            StartTag::ListItem { continuation_indent, .. } => Tag::ListItem { continuation_indent },
            StartTag::TableRow(_) => Tag::TableRow,
            StartTag::Heading(level) => Tag::Heading(level),
            StartTag::CodeBlock { fence_len, indent } => Tag::CodeBlock { fence_len, indent },
            StartTag::Blockquote => Tag::Blockquote,
            StartTag::Paragraph => Tag::Paragraph,
            StartTag::ThematicBreak => Tag::ThematicBreak,
        };
        if matches!(tag, Tag::ListItem { .. } | Tag::Blockquote) {
            let levels = self
                .pending_blocks
                .iter()
                .filter(|block| matches!(block.tag, Tag::ListItem { .. } | Tag::Blockquote))
                .count();
            if levels >= MAX_LEVELS {
                let place = line.places.get(block_start.marker).copied().flatten();
                self.nesting_overflow = Some(NestingOverflow { place });
                return;
            }
        }
        if matches!(tag, Tag::Heading(_) | Tag::Paragraph) {
            let start = line.places.iter().flatten().next().map(|place| place.offset).unwrap_or_default();
            self.inline_lead = BlockLead { start, ..BlockLead::default() };
        }
        self.push_block(tag);
    }

    fn push_block(&mut self, tag: Tag) {
        self.pending_blocks.push(Block {
            tag,
            extra_start: self.scratch_extra.len(),
            string_start: self.scratch_string.bytes.len(),
        });
    }

    /// Ports `closeLastBlock`.
    fn close_last_block(&mut self) {
        let Some(block) = self.pending_blocks.pop() else {
            return;
        };
        let node = match block.tag {
            Tag::List(_) => Node::List(self.scratch_extra.split_off(block.extra_start)),
            Tag::ListItem { .. } => Node::ListItem(self.scratch_extra.split_off(block.extra_start)),
            Tag::Blockquote => Node::BlockQuote(self.scratch_extra.split_off(block.extra_start)),
            Tag::Table => Node::Table,
            Tag::TableRow => Node::TableRow,
            Tag::Heading(level) => Node::Heading(level, self.parse_inlines(block.string_start)),
            Tag::CodeBlock { .. } => Node::CodeBlock,
            Tag::Paragraph => Node::Paragraph(self.parse_inlines(block.string_start)),
            Tag::ThematicBreak => Node::ThematicBreak,
        };
        self.scratch_string.bytes.truncate(block.string_start);
        self.scratch_string.places.truncate(block.string_start);
        self.scratch_extra.truncate(block.extra_start);
        self.scratch_extra.push(node);
    }

    /// Adds the part of `line` from `from`, and a line feed.
    /// This function ports `addScratchStringLine`.
    fn add_scratch_string_line(&mut self, line: &Line<'_>, from: usize) {
        if let Some(place) = line.places.get(from).copied().flatten() {
            self.inline_lead.content_starts.insert(place.line, place.offset);
        }
        let scratch = &mut self.scratch_string;
        scratch.bytes.extend_from_slice(&line.text.as_bytes()[from..]);
        scratch.places.extend(line.places.get(from..).unwrap_or_default().iter().copied());
        // `parse_inlines` slices `places` by byte offsets, so `places` must match `bytes` in length.
        scratch.places.resize(scratch.bytes.len(), None);
        scratch.bytes.push(b'\n');
        scratch.places.push(None);
    }

    /// Reads the text of the block from the byte `start` of `scratch_string`.
    /// This function ports `parseInlines`.
    fn parse_inlines(&mut self, start: usize) -> Content {
        let bytes = &self.scratch_string.bytes[start..];
        let places = &self.scratch_string.places[start..];
        let begin = bytes.iter().position(|&byte| !matches!(byte, b' ' | b'\t' | b'\n')).unwrap_or(bytes.len());
        let end = bytes.iter().rposition(|&byte| !matches!(byte, b' ' | b'\t' | b'\n')).map_or(begin, |at| at + 1);
        let mut parser = InlineParser::new(&bytes[begin..end], &places[begin..end]);
        parser.parse();
        Content { lead: std::mem::take(&mut self.inline_lead), ..parser.encode() }
    }
}

struct ListItemStart {
    marker: ListMarker,
    marker_len: usize,
}

struct HeadingStart {
    level: u8,
    text_offset: usize,
}

/// Returns the block that starts at the offset `at` of `line`, or `None`.
/// This function ports `startBlock`.
fn start_block(line: &[u8], at: usize) -> Option<BlockStart> {
    let rest = &line[at..];
    let unindented = trim_start(rest);
    let indent = rest.len() - unindented.len();
    let marker = at + indent;
    if is_thematic_break(rest) {
        // A thematic break has precedence over a list item.
        return Some(BlockStart { tag: StartTag::ThematicBreak, rest: line.len(), marker });
    }
    if let Some(item) = start_list_item(unindented) {
        let tag = StartTag::ListItem { marker: item.marker, continuation_indent: indent + item.marker_len };
        return Some(BlockStart { tag, rest: marker + item.marker_len, marker });
    }
    if let Some(cells) = start_table_row(unindented) {
        // The cells contain offsets in `unindented`, after its `|`.
        let cells = cells.into_iter().map(|cell| marker + 1 + cell.start..marker + 1 + cell.end).collect();
        return Some(BlockStart { tag: StartTag::TableRow(cells), rest: line.len(), marker });
    }
    if let Some(heading) = start_heading(unindented) {
        return Some(BlockStart { tag: StartTag::Heading(heading.level), rest: marker + heading.text_offset, marker });
    }
    if let Some(fence_len) = start_code_block(unindented) {
        return Some(BlockStart { tag: StartTag::CodeBlock { fence_len, indent }, rest: line.len(), marker });
    }
    // This is `startBlockquote`.
    if unindented.starts_with(b">") {
        return Some(BlockStart { tag: StartTag::Blockquote, rest: marker + 1, marker });
    }
    None
}

/// Returns the list marker and its length, including the space after the list marker.
/// This function ports `startListItem`.
fn start_list_item(unindented: &[u8]) -> Option<ListItemStart> {
    for (prefix, marker) in [(b"- ", ListMarker::Dash), (b"* ", ListMarker::Star), (b"+ ", ListMarker::Plus)] {
        if unindented.starts_with(prefix) {
            return Some(ListItemStart { marker, marker_len: 2 });
        }
    }
    let number_end = unindented.iter().position(|byte| !byte.is_ascii_digit())?;
    let after_number = &unindented[number_end..];
    let marker = if after_number.starts_with(b". ") {
        ListMarker::NumberDot
    } else if after_number.starts_with(b") ") {
        ListMarker::NumberParen
    } else {
        return None;
    };
    // `std.fmt.parseInt` into a `u30` fails on no digit and on a number greater than the maximum of `u30`.
    // The parser also accepts no number greater than 999,999,999.
    let digits = std::str::from_utf8(&unindented[..number_end]).ok()?;
    let number: u32 = digits.parse().ok()?;
    if number > 999_999_999 {
        return None;
    }
    Some(ListItemStart { marker, marker_len: number_end + 2 })
}

/// Returns the byte ranges of the cells after the first `|` of `unindented`.
/// This function ports `startTableRow`.
fn start_table_row(unindented: &[u8]) -> Option<Vec<Range<usize>>> {
    if unindented.len() < 2
        || !unindented.starts_with(b"|")
        || unindented.ends_with(b"\\|")
        || !unindented.ends_with(b"|")
    {
        return None;
    }
    let content = &unindented[1..unindented.len() - 1];
    let mut cells = Vec::new();
    let append =
        |cells: &mut Vec<Range<usize>>, cell: Range<usize>| (cells.len() < MAX_TABLE_COLUMNS).then(|| cells.push(cell));
    let mut cell_start = 0;
    let mut i = 0;
    while i < content.len() {
        match content[i] {
            b'\\' => i += 1,
            b'|' => {
                append(&mut cells, cell_start..i)?;
                cell_start = i + 1;
            }
            b'`' => {
                // A pipe in a code span splits no cell, so a cell can contain `||`.
                let open_start = i;
                i = find_none_pos(content, i, b'`')?;
                let open_len = i - open_start;
                loop {
                    let close_start = find_scalar_pos(content, i, b'`')?;
                    i = find_none_pos(content, close_start, b'`')?;
                    if i - close_start == open_len {
                        break;
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    append(&mut cells, cell_start..content.len())?;
    Some(cells)
}

/// Reports whether each cell is a cell of the header delimiter row.
/// This function ports `parseTableHeaderDelimiter`.
fn parse_table_header_delimiter<'a>(mut cells: impl Iterator<Item = &'a [u8]>) -> bool {
    cells.all(|cell| parse_table_header_delimiter_cell(cell).is_some())
}

/// This enum is `Node.TableCellAlignment`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Alignment {
    Unset,
    Left,
    Center,
    Right,
}

/// Ports `parseTableHeaderDelimiterCell`.
fn parse_table_header_delimiter_cell(content: &[u8]) -> Option<Alignment> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum State {
        BeforeRule,
        AfterLeftAnchor,
        InRule,
        AfterRightAnchor,
        AfterRule,
    }
    let mut state = State::BeforeRule;
    let mut left_anchor = false;
    let mut right_anchor = false;
    for &c in content {
        state = match (state, c) {
            (State::BeforeRule | State::AfterRule, b' ') | (State::InRule, b'-') => state,
            (State::BeforeRule, b':') => {
                left_anchor = true;
                State::AfterLeftAnchor
            }
            (State::BeforeRule | State::AfterLeftAnchor, b'-') => State::InRule,
            (State::InRule, b':') => {
                right_anchor = true;
                State::AfterRightAnchor
            }
            (State::InRule | State::AfterRightAnchor, b' ') => State::AfterRule,
            _ => return None,
        };
    }
    if matches!(state, State::BeforeRule | State::AfterLeftAnchor) {
        return None;
    }
    Some(match (left_anchor, right_anchor) {
        (true, true) => Alignment::Center,
        (true, false) => Alignment::Left,
        (false, true) => Alignment::Right,
        (false, false) => Alignment::Unset,
    })
}

/// Returns the heading level and the offset in `unindented` of the text after the space.
/// This function ports `startHeading`.
fn start_heading(unindented: &[u8]) -> Option<HeadingStart> {
    let mut level = 0u8;
    for (i, &c) in unindented.iter().enumerate() {
        match c {
            b'#' => {
                if level == 6 {
                    return None;
                }
                level += 1;
            }
            // `unindented` has no space before the first `#`, so the loop has counted a level here.
            b' ' => return Some(HeadingStart { level, text_offset: i + 1 }),
            _ => return None,
        }
    }
    None
}

/// Returns the length of the fence.
/// This function ports `startCodeBlock`.
fn start_code_block(unindented: &[u8]) -> Option<usize> {
    let fence_len = unindented.iter().take_while(|&&byte| byte == b'`').count();
    // The tag of a code block contains no backtick, so that a code span on one line opens no code block.
    if fence_len < 3 || unindented[fence_len..].contains(&b'`') {
        return None;
    }
    Some(fence_len)
}

/// Ports `isThematicBreak`.
fn is_thematic_break(line: &[u8]) -> bool {
    let mut char = None;
    let mut count = 0;
    for &c in line {
        match c {
            b' ' => {}
            b'-' | b'_' | b'*' => {
                if char.is_some_and(|seen| seen != c) {
                    return false;
                }
                char = Some(c);
                count += 1;
            }
            _ => return false,
        }
    }
    count >= 3
}

/// This enum is the kind that the inline parser assigns to a byte of the content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    /// The byte is in a text node, which `TextIterator` reads.
    Text,
    Markup,
    Code,
}

/// This enum is `PendingInline.Tag` with the data of emphasis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    Emphasis { underscore: bool, run_len: usize },
    Link,
    Image,
}

#[derive(Clone, Copy, Debug)]
struct PendingInline {
    tag: Pending,
    start: usize,
}

struct DecodedChar {
    ch: char,
    next_offset: usize,
}

/// This struct is `InlineParser`.
///
/// `Parser.zig` builds a node for each inline that completes, and a text node for each gap between them.
/// Every node that completes is part of the document, so the port marks the bytes of each one as it completes.
/// A byte that no inline marks is in a text node.
/// The alt text of an image belongs to a block of its own, as in each reader of Markdown.
struct InlineParser<'a> {
    content: &'a [u8],
    places: &'a [Option<Place>],
    pos: usize,
    pending_inlines: Vec<PendingInline>,
    marks: Vec<Mark>,
    /// This contains the range of the text of each image that completes.
    images: Vec<Range<usize>>,
    /// This contains the range of the text of each link and of each image that completes.
    link_texts: Vec<Range<usize>>,
}

impl<'a> InlineParser<'a> {
    fn new(content: &'a [u8], places: &'a [Option<Place>]) -> Self {
        Self {
            content,
            places,
            pos: 0,
            pending_inlines: Vec::new(),
            marks: vec![Mark::Text; content.len()],
            images: Vec::new(),
            link_texts: Vec::new(),
        }
    }

    fn mark(&mut self, range: Range<usize>, mark: Mark) {
        let end = range.end.min(self.marks.len());
        if range.start < end {
            self.marks[range.start..end].fill(mark);
        }
    }

    /// Ports `InlineParser.parse`.
    fn parse(&mut self) {
        while self.pos < self.content.len() {
            match self.content[self.pos] {
                b'\\' => self.pos += 1,
                b'[' => self.pending_inlines.push(PendingInline { tag: Pending::Link, start: self.pos }),
                b'!' => {
                    if self.content.get(self.pos + 1) == Some(&b'[') {
                        self.pending_inlines.push(PendingInline { tag: Pending::Image, start: self.pos });
                        self.pos += 1;
                    }
                }
                b']' => self.parse_link(),
                b'<' => self.parse_autolink(),
                b'*' | b'_' => self.parse_emphasis(),
                b'`' => self.parse_code_span(),
                b'h' if self.pos == 0 || is_pre_text_autolink(self.content[self.pos - 1]) => self.parse_text_autolink(),
                _ => {}
            }
            self.pos += 1;
        }
    }

    /// Ports `parseLink`, from the `]` at the end of the text of a link.
    /// `pos` stays at the `)` that closes the target, or at the `]` when there is none.
    fn parse_link(&mut self) {
        let Some(i) =
            self.pending_inlines.iter().rposition(|opener| matches!(opener.tag, Pending::Link | Pending::Image))
        else {
            return;
        };
        let opener = self.pending_inlines[i];
        self.pending_inlines.truncate(i);
        let text_start = if opener.tag == Pending::Image { opener.start + 2 } else { opener.start + 1 };

        if self.content.get(self.pos + 1) != Some(&b'(') {
            return;
        }
        let text_end = self.pos;
        let target_start = text_end + 2;
        let mut target_end = target_start;
        let mut nesting_level = 1usize;
        loop {
            if target_end >= self.content.len() {
                return;
            }
            match self.content[target_end] {
                b'\\' => target_end += 1,
                b'(' => nesting_level += 1,
                b')' => {
                    if nesting_level == 1 {
                        break;
                    }
                    nesting_level -= 1;
                }
                _ => {}
            }
            target_end += 1;
        }
        self.pos = target_end;
        self.mark(opener.start..text_start, Mark::Markup);
        self.mark(text_end..target_end + 1, Mark::Markup);
        self.link_texts.push(text_start..text_end);
        if opener.tag == Pending::Image {
            self.images.push(text_start..text_end);
        }
    }

    /// Ports `parseAutolink`, from the `<`.
    /// `pos` stays at the `>`, or returns to the `<` when there is none.
    fn parse_autolink(&mut self) {
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum State {
            Start,
            Scheme,
            Target,
        }
        let start = self.pos;
        self.pos += 1;
        let mut state = State::Start;
        while self.pos < self.content.len() {
            let c = self.content[self.pos];
            match state {
                State::Start if c.is_ascii_alphabetic() => state = State::Scheme,
                State::Scheme if c.is_ascii_alphanumeric() || matches!(c, b'+' | b'.' | b'-') => {}
                State::Scheme if c == b':' => state = State::Target,
                State::Target if matches!(c, b'<' | b' ' | b'\t' | b'\n') => break,
                State::Target if c == b'>' => {
                    // A `\` does not escape any character in the target of an autolink.
                    self.mark(start..start + 1, Mark::Markup);
                    self.mark(start + 1..self.pos, Mark::Code);
                    self.mark(self.pos..self.pos + 1, Mark::Markup);
                    return;
                }
                State::Target => {}
                State::Start | State::Scheme => break,
            }
            self.pos += 1;
        }
        self.pos = start;
    }

    /// Ports `parseTextAutolink`, from its `h`.
    /// `pos` stays at the last byte of the link, or at its start when there is no link.
    fn parse_text_autolink(&mut self) {
        #[derive(Clone, Copy)]
        enum State {
            /// The field is the number of the bytes of `http` that matched.
            Http(usize),
            AfterHttp,
            AfterHttps,
            /// The field is the number of the bytes of `//` that matched.
            Authority(usize),
            Content {
                start: usize,
                paren_nesting: usize,
            },
        }
        let start = self.pos;
        let mut state = State::Http(0);
        while self.pos < self.content.len() {
            let c = self.content[self.pos];
            state = match state {
                State::Http(matched) => {
                    if c != b"http"[matched] {
                        break;
                    }
                    if matched + 1 < 4 { State::Http(matched + 1) } else { State::AfterHttp }
                }
                State::AfterHttp => match c {
                    b's' => State::AfterHttps,
                    b':' => State::Authority(0),
                    _ => break,
                },
                State::AfterHttps => match c {
                    b':' => State::Authority(0),
                    _ => break,
                },
                State::Authority(matched) => {
                    if c != b'/' {
                        break;
                    }
                    if matched + 1 < 2 {
                        State::Authority(matched + 1)
                    } else {
                        State::Content { start: self.pos + 1, paren_nesting: 0 }
                    }
                }
                State::Content { start, paren_nesting } => match c {
                    b' ' | b'\t' | b'\n' => break,
                    b'(' => State::Content { start, paren_nesting: paren_nesting + 1 },
                    b')' if paren_nesting == 0 => break,
                    b')' => State::Content { start, paren_nesting: paren_nesting - 1 },
                    _ => state,
                },
            };
            self.pos += 1;
        }
        let State::Content { start: content_start, .. } = state else {
            self.pos = start;
            return;
        };
        while self.pos > content_start && is_post_text_autolink(self.content[self.pos - 1]) {
            self.pos -= 1;
        }
        if self.pos == content_start {
            self.pos = start;
            return;
        }
        self.mark(start..self.pos, Mark::Code);
        self.pos -= 1;
    }

    /// Ports `parseEmphasis`, from the start of a run of `*` or `_`.
    /// `pos` stays at the last byte of the run.
    fn parse_emphasis(&mut self) {
        let char = self.content[self.pos];
        let mut start = self.pos;
        while self.pos + 1 < self.content.len() && self.content[self.pos + 1] == char {
            self.pos += 1;
        }
        let mut len = self.pos - start + 1;
        let underscore = char == b'_';
        let before = start.checked_sub(1).map(|at| self.content[at]);
        let after = self.content.get(start + len).copied();
        let space_before = before.is_none_or(is_whitespace);
        let space_after = after.is_none_or(is_whitespace);
        let punct_before = before.is_none_or(is_punctuation);
        let punct_after = after.is_none_or(is_punctuation);
        // A word in `snake_case` contains no emphasis.
        let can_open = if underscore { !space_after && (space_before || punct_before) } else { !space_after };
        let can_close = if underscore { !space_before && (space_after || punct_after) } else { !space_before };

        if can_close && !self.pending_inlines.is_empty() {
            let mut i = self.pending_inlines.len();
            while i > 0 && len > 0 {
                i -= 1;
                let opener = self.pending_inlines[i];
                let Pending::Emphasis { underscore: opener_underscore, run_len } = opener.tag else {
                    continue;
                };
                if opener_underscore != underscore {
                    continue;
                }
                let close_len = run_len.min(len);
                let opener_end = opener.start + run_len;
                self.mark(opener_end - close_len..opener_end, Mark::Markup);
                self.mark(start..start + close_len, Mark::Markup);
                // Other emphasis openers below can close too, or the rest of this run can open.
                start += close_len;
                len -= close_len;
                // The pending inlines above this emphasis opener can no longer close.
                let run_len = run_len - close_len;
                self.pending_inlines[i].tag = Pending::Emphasis { underscore, run_len };
                self.pending_inlines.truncate(if run_len == 0 { i } else { i + 1 });
            }
        }

        if can_open && len > 0 {
            self.pending_inlines.push(PendingInline { tag: Pending::Emphasis { underscore, run_len: len }, start });
        }
    }

    /// Ports `parseCodeSpan`, from the start of the run of backticks that opens it.
    /// `pos` stays at the last byte of the run that closes it.
    fn parse_code_span(&mut self) {
        let opener_start = self.pos;
        self.pos = find_none_pos(self.content, self.pos, b'`').unwrap_or(self.content.len());
        let opener_len = self.pos - opener_start;

        let start = self.pos;
        let end = loop {
            if let Some(closer_start) = find_scalar_pos(self.content, self.pos, b'`') {
                self.pos = find_none_pos(self.content, closer_start, b'`').unwrap_or(self.content.len());
                if self.pos - closer_start == opener_len {
                    break closer_start;
                }
            } else {
                self.pos = self.content.len();
                break self.content.len();
            }
        };

        let (mut from, mut to) = if start < self.content.len() { (start, end) } else { (start, start) };
        // A code span can start or end with a backtick.
        if self.content[from..to].starts_with(b" `") {
            from += 1;
        }
        if self.content[from..to].ends_with(b"` ") {
            to -= 1;
        }
        self.mark(opener_start..self.pos, Mark::Markup);
        self.mark(from..to, Mark::Code);
        // `pos` points at the last byte of the closing run of backticks.
        self.pos -= 1;
    }

    /// Returns the runs of the content and of the alt text of each image.
    /// It ports `encodeChildren` and `encodeTextNode`, which build the nodes of the content, as the runs of the bytes
    /// that the marks specify.
    /// It reads the bytes of text as `TextIterator` does.
    fn encode(self) -> Content {
        let mut images = self.images.clone();
        images.sort_by_key(|range| (range.start, std::cmp::Reverse(range.end)));
        // An image in the text of an image adds to the alt text of the outer one.
        let mut outer_images: Vec<Range<usize>> = Vec::new();
        for image in images {
            if outer_images.last().is_none_or(|previous| image.start >= previous.end) {
                outer_images.push(image);
            }
        }
        let mut content = Content { alts: vec![Vec::new(); outer_images.len()], ..Content::default() };
        let mut is_in_link_text = vec![false; self.content.len()];
        for range in &self.link_texts {
            is_in_link_text[range.clone()].fill(true);
        }
        let mut image_index = 0;
        let mut at = 0;
        while at < self.content.len() {
            while image_index < outer_images.len() && outer_images[image_index].end <= at {
                image_index += 1;
            }
            let runs = if image_index < outer_images.len() && outer_images[image_index].start <= at {
                &mut content.alts[image_index]
            } else {
                &mut content.runs
            };
            if is_in_link_text[at] && self.marks[at] == Mark::Text {
                // `InlineParser.parse` of Zig 0.17.1 tries `parseTextAutolink` at an `h` only at the start of the
                // content or after a blank, `*`, `_` or `(` (`isPreTextAutolink`).
                // The `[` that opens the text of a link is none of these, so Autodoc links no URL that starts the text.
                // `doc_comments/README.md` masks a URL in link text as GFM does, because a URL is not prose there.
                // The reader follows `doc_comments/README.md`.
                // The parser of Autodoc still decides every URL that Autodoc links.
                let end = (at..self.content.len())
                    .find(|&i| !is_in_link_text[i] || self.marks[i] != Mark::Text)
                    .unwrap_or(self.content.len());
                let mut link_runs = Vec::new();
                while at < end {
                    at = self.encode_at(at, &mut link_runs);
                }
                mask_bare_urls(link_runs, runs);
            } else {
                at = self.encode_at(at, runs);
            }
        }
        content
    }

    /// Adds the runs of the bytes from `at` to `runs`, and returns the byte after them.
    /// This method encodes a byte of text as `TextIterator.next` reads it: an escape, a line break or a character.
    fn encode_at(&self, at: usize, runs: &mut Vec<Run>) -> usize {
        let place = |at: usize| self.places.get(at).copied().flatten();
        let text_end = |from: usize| {
            self.marks[from..].iter().position(|&mark| mark != Mark::Text).map_or(self.content.len(), |at| from + at)
        };
        match self.marks[at] {
            // Multi-line markup and code spans contain line feeds, which must become soft breaks in the block IR.
            Mark::Markup | Mark::Code if self.content[at] == b'\n' => {
                runs.push(Run::soft_break());
                at + 1
            }
            Mark::Markup => {
                let decoded = self.char_at(at);
                push(runs, Kind::Dropped, decoded.ch, place(at));
                decoded.next_offset
            }
            Mark::Code => {
                let decoded = self.char_at(at);
                push(runs, Kind::Masked, decoded.ch, place(at));
                decoded.next_offset
            }
            Mark::Text if self.content[at] == b'\\' => {
                let end = text_end(at);
                match self.content.get(at + 1).filter(|_| at + 1 < end) {
                    Some(b'\n') => {
                        push(runs, Kind::Dropped, '\\', place(at));
                        runs.push(Run::hard_break());
                        at + 2
                    }
                    Some(&c) if is_punctuation(c) => {
                        push(runs, Kind::Dropped, '\\', place(at));
                        push(runs, Kind::Prose, char::from(c), place(at + 1));
                        at + 2
                    }
                    _ => {
                        push(runs, Kind::Prose, '\\', place(at));
                        at + 1
                    }
                }
            }
            Mark::Text if self.content[at] == b'\n' => {
                runs.push(Run::soft_break());
                at + 1
            }
            Mark::Text if self.content[at] == 0 => {
                // A null byte becomes the replacement character, as in `TextIterator.nextCodepoint`.
                // No line of a comment contains one, because `forbidden_byte_offset` in `zigdoc.rs` rejects it.
                push(runs, Kind::Prose, '\u{FFFD}', place(at));
                at + 1
            }
            Mark::Text => {
                let decoded = self.char_at(at);
                push(runs, Kind::Prose, decoded.ch, place(at));
                decoded.next_offset
            }
        }
    }

    /// Returns the character at the byte `at` and the byte after it.
    /// The content originates from a `str`, and the parser splits it only at ASCII bytes, so each character is whole.
    fn char_at(&self, at: usize) -> DecodedChar {
        // Bounding the slice to one UTF-8 character prevents `from_utf8` from validating the tail on every character.
        let width = match self.content[at] {
            byte if byte < 0x80 => 1,
            byte if byte >= 0xF0 => 4,
            byte if byte >= 0xE0 => 3,
            _ => 2,
        };
        let next_offset = (at + width).min(self.content.len());
        let ch = std::str::from_utf8(&self.content[at..next_offset]).ok().and_then(|text| text.chars().next());
        DecodedChar { ch: ch.unwrap_or('\u{FFFD}'), next_offset }
    }
}

/// Adds `runs` to `target`, with each bare URL that the extended autolinks of GFM find in their prose as `Masked`.
/// A line end ends a URL, as a blank does, and the bytes that the runs drop are not part of it.
fn mask_bare_urls(runs: Vec<Run>, target: &mut Vec<Run>) {
    let mut text = String::new();
    let mut starts = Vec::with_capacity(runs.len());
    for run in &runs {
        starts.push(text.len());
        match run.kind {
            Kind::Prose => text.push_str(&run.text),
            Kind::Break(_) => text.push('\n'),
            Kind::Masked | Kind::Dropped => {}
        }
    }
    let urls = bare_autolinks(&text);
    for (run, start) in runs.into_iter().zip(starts) {
        if run.kind != Kind::Prose {
            target.push(run);
            continue;
        }
        let piece = |kind, from: usize, to: usize| {
            Run::new(kind, run.text[from..to].to_string(), run.places[from..to].to_vec())
        };
        let end = start + run.text.len();
        let mut from = 0;
        for url in urls.iter().filter(|url| url.start < end && url.end > start) {
            let (mask_start, mask_end) = (url.start.saturating_sub(start), (url.end - start).min(run.text.len()));
            if from < mask_start {
                target.push(piece(Kind::Prose, from, mask_start));
            }
            target.push(piece(Kind::Masked, mask_start, mask_end));
            from = mask_end;
        }
        if from < run.text.len() {
            target.push(piece(Kind::Prose, from, run.text.len()));
        }
    }
}

/// Reports whether a text autolink can follow `c`.
/// This function ports `isPreTextAutolink`.
fn is_pre_text_autolink(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'*' | b'_' | b'(')
}

/// Reports whether `c` after a text autolink is punctuation outside the link.
/// This function ports `isPostTextAutolink`.
fn is_post_text_autolink(c: u8) -> bool {
    matches!(c, b'?' | b'!' | b'.' | b',' | b':' | b'*' | b'_')
}

/// Ports `std.ascii.isWhitespace`.
fn is_whitespace(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C)
}

/// Reports whether `c` is ASCII punctuation.
/// This function ports `isPunctuation`.
fn is_punctuation(c: u8) -> bool {
    c.is_ascii_punctuation()
}

/// Ports `isBlank`.
fn is_blank(line: &[u8]) -> bool {
    line.iter().all(|&byte| matches!(byte, b' ' | b'\t'))
}

fn leading_blanks(line: &[u8]) -> usize {
    line.len() - trim_start(line).len()
}

/// Ports `mem.trimStart(u8, line, " \t")`.
/// A tab never reaches the parser, because `forbidden_byte_offset` in `zigdoc.rs` rejects it in a comment.
fn trim_start(line: &[u8]) -> &[u8] {
    let at = line.iter().position(|&byte| !matches!(byte, b' ' | b'\t')).unwrap_or(line.len());
    &line[at..]
}

/// Ports `mem.trimEnd(u8, line, " \t")`.
fn trim_end(line: &[u8]) -> &[u8] {
    let at = line.iter().rposition(|&byte| !matches!(byte, b' ' | b'\t')).map_or(0, |at| at + 1);
    &line[..at]
}

/// Returns the first byte from `from` that is not `byte`.
/// This function ports `mem.findNonePos`.
fn find_none_pos(bytes: &[u8], from: usize, byte: u8) -> Option<usize> {
    bytes.get(from..)?.iter().position(|&other| other != byte).map(|at| from + at)
}

/// Returns the first `byte` from `from`.
/// This function ports `mem.findScalarPos`.
fn find_scalar_pos(bytes: &[u8], from: usize, byte: u8) -> Option<usize> {
    bytes.get(from..)?.iter().position(|&other| other == byte).map(|at| from + at)
}

#[cfg(test)]
mod tests {
    //! These tests port the tests of `Parser.zig` in Zig 0.17.1.

    use super::*;

    #[test]
    fn a_cell_of_the_header_delimiter_row_produces_its_alignment() {
        let cases: [(&str, Option<Alignment>); 16] = [
            ("", None),
            ("   ", None),
            ("-", Some(Alignment::Unset)),
            (" - ", Some(Alignment::Unset)),
            ("----", Some(Alignment::Unset)),
            (" ---- ", Some(Alignment::Unset)),
            (":", None),
            ("::", None),
            (":-", Some(Alignment::Left)),
            (" :----", Some(Alignment::Left)),
            (":-:", Some(Alignment::Center)),
            (":----:", Some(Alignment::Center)),
            ("   :----:   ", Some(Alignment::Center)),
            ("-:", Some(Alignment::Right)),
            ("----:", Some(Alignment::Right)),
            ("  ----:  ", Some(Alignment::Right)),
        ];
        for (content, expected) in cases {
            assert_eq!(parse_table_header_delimiter_cell(content.as_bytes()), expected, "{content:?}");
        }
    }
}
