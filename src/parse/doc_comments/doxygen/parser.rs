// SPDX-License-Identifier: MIT AND Apache-2.0 WITH LLVM-exception
//! This module finds the commands of the text of a block and reads their arguments, as the comment parser of Clang
//! does.
//!
//! This file ports `Lexer::lexCommentText` and `Lexer::skipTextToken` of `clang/lib/AST/CommentLexer.cpp` of LLVM
//! 23.1.7.
//! It also ports `TextTokenRetokenizer` of `clang/lib/AST/CommentParser.cpp`.
//! The original files are under the Apache License v2.0 with LLVM Exceptions, and Tersely changed them.
//! The lexer reads the characters of a block that the Markdown grammar provides, and not the raw comment.
//! So a command in code is code.
//! A mark that the grammar consumes, such as the `\` of a Markdown escape, is not a character of the text.
//! The source text retains the bytes that the grammar consumed, and the lexer looks there for what Clang sees in them.
//! It reads no HTML of its own: an HTML tag of Markdown ends a word as a tag of Clang does.

use std::collections::BTreeMap;
use std::ops::Range;

use crate::parse::ir::blocks::Kind;
use crate::parse::ir::map::Place;
use crate::text::position::LineNumber;

use super::lines::Lead;

/// This struct is a character of a block of the Markdown grammar, with its kind, its place and its byte in the text.
#[derive(Clone, Copy, Debug)]
pub(super) struct Cell {
    pub(super) ch: char,
    pub(super) kind: Kind,
    pub(super) place: Option<Place>,
    /// This is the byte of the text of the comment where the character starts, when it originates from there.
    pub(super) source_offset: Option<usize>,
}

/// This enum is a token of the lexer of Clang, over a range of cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Token {
    /// This variant represents text, with escapes and quotation marks.
    Text { range: Range<usize> },
    /// This variant represents a command that the reader knows, whose command marker and name occupy `range`.
    /// The name of `\{` is `{`, and the `\` is not a cell, because the Markdown grammar consumes it as an escape.
    Command { range: Range<usize>, name: String },
    /// This variant represents a name that no command has after a command marker.
    /// Such a name is an unknown command to Clang.
    Unknown { range: Range<usize> },
    /// This variant represents an HTML tag before the cell `cell_index`, which the Markdown grammar consumed.
    Html { cell_index: usize },
    /// This variant represents the end of a line, at the cell `cell_index`.
    Break { cell_index: usize },
}

impl Token {
    /// Returns the first cell of the token, or the cell after a token that has no cell.
    pub(super) fn first_cell(&self) -> usize {
        match self {
            Self::Text { range } | Self::Command { range, .. } | Self::Unknown { range } => range.start,
            Self::Html { cell_index } | Self::Break { cell_index } => *cell_index,
        }
    }
}

struct ScannedCommandName {
    end: usize,
    name: String,
}

/// These bytes are the marks after a `\` or an `@` that form an escape, as `lexCommentText` lists them.
const ESCAPED: &[u8] = b"\\@&$#<>%\".:";

/// This struct reads the cells of one block.
pub(super) struct Lexer<'a> {
    pub(super) cells: &'a mut [Cell],
    /// This is the text of the comment, which contains the bytes that the Markdown grammar consumed.
    pub(super) text: &'a str,
}

impl Lexer<'_> {
    fn byte(&self, at: usize) -> Option<u8> {
        self.cells.get(at)?.source_offset.and_then(|offset| self.text.as_bytes().get(offset).copied())
    }

    /// Reports whether the cell `at` follows the cell before it in the text, with no byte between them.
    fn follows(&self, at: usize) -> bool {
        let (Some(before), Some(cell)) =
            (at.checked_sub(1).and_then(|before| self.cells.get(before)), self.cells.get(at))
        else {
            return false;
        };
        matches!(
            (before.source_offset, cell.source_offset),
            (Some(before_offset), Some(offset)) if before_offset + before.ch.len_utf8() == offset
        )
    }

    /// Returns the bytes of the text that the Markdown grammar consumed between the cell `at` and the cell before it.
    /// The cell before it is the last one that originates from the text.
    fn gap(&self, at: usize) -> &str {
        gap_before(self.cells, self.text, at)
    }

    /// Reports whether the Markdown grammar consumed a `\` right before the cell `at` as an escape.
    fn is_escaped(&self, at: usize) -> bool {
        // `gap` is empty at the first cell of a block, which can also be an escaped character.
        let Some(before_offset) = self.cells[at].source_offset.and_then(|offset| offset.checked_sub(1)) else {
            return false;
        };
        let has_cell = at > 0 && self.cells[at - 1].source_offset == Some(before_offset);
        self.text.as_bytes()[before_offset] == b'\\' && !has_cell
    }

    /// Reports whether the cell `at` is a `\` or an `@` that opens a command or an escape.
    fn is_marker(&self, at: usize) -> bool {
        let Some(cell) = self.cells.get(at) else { return false };
        cell.kind == Kind::Prose
            && matches!(cell.ch, '\\' | '@')
            && self.byte(at) == u8::try_from(cell.ch).ok()
            && !self.is_escaped(at)
    }

    /// Reads the cells into tokens.
    /// `is_known` reports whether a name is a command.
    /// The `@` of an escape becomes `Dropped`.
    pub(super) fn tokens(&mut self, is_known: impl Fn(&str) -> bool) -> Vec<Token> {
        let mut tokens = Vec::new();
        let mut text_start: Option<usize> = None;
        let mut pos = 0;
        while pos < self.cells.len() {
            let flush = |tokens: &mut Vec<Token>, text_start: &mut Option<usize>, end: usize| {
                if let Some(start) = text_start.take() {
                    tokens.push(Token::Text { range: start..end });
                }
            };
            if self.cells[pos].kind.is_break() {
                flush(&mut tokens, &mut text_start, pos);
                tokens.push(Token::Break { cell_index: pos });
                pos += 1;
                continue;
            }
            if is_tag(self.gap(pos)) {
                flush(&mut tokens, &mut text_start, pos);
                tokens.push(Token::Html { cell_index: pos });
            }
            let cell = self.cells[pos];
            if cell.kind == Kind::Prose
                && matches!(cell.ch, '{' | '}')
                && self.is_escaped(pos)
                && is_known(&cell.ch.to_string())
            {
                flush(&mut tokens, &mut text_start, pos);
                tokens.push(Token::Command { range: pos..pos + 1, name: cell.ch.to_string() });
                pos += 1;
                continue;
            }
            if self.is_marker(pos) {
                let brace = self.cells.get(pos + 1).map(|next| next.ch).filter(|&next| {
                    matches!(next, '{' | '}')
                        && self.cells[pos + 1].kind == Kind::Prose
                        && self.follows(pos + 1)
                        && is_known(&next.to_string())
                });
                if let Some(brace) = brace {
                    flush(&mut tokens, &mut text_start, pos);
                    tokens.push(Token::Command { range: pos..pos + 2, name: brace.to_string() });
                    pos += 2;
                    continue;
                }
                if let Some(scanned) = self.name(pos) {
                    flush(&mut tokens, &mut text_start, pos);
                    if is_known(&scanned.name) {
                        tokens.push(Token::Command { range: pos..scanned.end, name: scanned.name });
                    } else {
                        tokens.push(Token::Unknown { range: pos..scanned.end });
                    }
                    pos = scanned.end;
                    continue;
                }
                if self.follows(pos + 1) && self.byte(pos + 1).is_some_and(|byte| ESCAPED.contains(&byte)) {
                    // This is one of `\\`, `\@`, `\&` and the like, and `\::` consumes both colons.
                    self.cells[pos].kind = Kind::Dropped;
                    text_start.get_or_insert(pos);
                    pos += 2;
                    if self.byte(pos - 1) == Some(b':') && self.follows(pos) && self.byte(pos) == Some(b':') {
                        pos += 1;
                    }
                    continue;
                }
            }
            text_start.get_or_insert(pos);
            if cell.kind == Kind::Prose && cell.ch == '"' && self.byte(pos) == Some(b'"') && !self.is_escaped(pos) {
                // Doxygen reads no command in a double quotation on one line, as in `skipTextToken`.
                // With no closing mark on the line, the quotation never began.
                pos = self.quote_end(pos).unwrap_or(pos + 1);
                continue;
            }
            pos += 1;
        }
        let end = self.cells.len();
        if let Some(start) = text_start {
            tokens.push(Token::Text { range: start..end });
        }
        tokens
    }

    /// Returns the cell after the double quotation mark that closes the one at the cell `at` on its line, when one
    /// does.
    fn quote_end(&self, at: usize) -> Option<usize> {
        let offset = self.cells[at].source_offset?;
        let line = &self.text[offset + 1..];
        let close = offset + 1 + line.find(['"', '\n', '\r']).filter(|&end| line.as_bytes()[end] == b'"')?;
        let mut end = at + 1;
        while self.cells.get(end).is_some_and(|cell| {
            !cell.kind.is_break() && cell.source_offset.is_some_and(|source_offset| source_offset <= close)
        }) {
            end += 1;
        }
        Some(end)
    }

    /// Returns the cell after the name of the command whose marker is at the cell `at`, and the name.
    /// The name is a letter and then letters, digits and `_`, or `\f` with one of `$ ( ) [ ] { }`.
    fn name(&self, at: usize) -> Option<ScannedCommandName> {
        let is_name_char = |pos: usize, is_first: bool| {
            self.follows(pos)
                && self.cells[pos].kind == Kind::Prose
                && self.byte(pos).is_some_and(|byte| {
                    if is_first { byte.is_ascii_alphabetic() } else { byte.is_ascii_alphanumeric() || byte == b'_' }
                })
        };
        if at + 1 >= self.cells.len() || !is_name_char(at + 1, true) {
            return None;
        }
        let mut end = at + 2;
        while end < self.cells.len() && is_name_char(end, false) {
            end += 1;
        }
        let mut name: String = self.cells[at + 1..end].iter().map(|cell| cell.ch).collect();
        // The mark after `\f` is from the text, because the Markdown grammar can consume it, as the `$` of math.
        let mark = self.cells[end - 1].source_offset.and_then(|offset| self.text.as_bytes().get(offset + 1).copied());
        if name == "f"
            && let Some(mark) = mark.filter(|mark| b"$()[]{}".contains(mark))
        {
            name.push(char::from(mark));
            if end < self.cells.len() && self.follows(end) && self.byte(end) == Some(mark) {
                end += 1;
            }
        }
        Some(ScannedCommandName { end, name })
    }
}

/// Reports whether the bytes `gap` that the Markdown grammar consumed contain an HTML tag.
/// The destination and the title of a link appear after `](`, and an autolink contains no letter after its `<`.
fn is_tag(gap: &str) -> bool {
    let gap = gap.find("](").map_or(gap, |link| &gap[..link]);
    gap.as_bytes()
        .windows(2)
        .any(|pair| pair[0] == b'<' && (pair[1].is_ascii_alphabetic() || matches!(pair[1], b'/' | b'!' | b'?')))
}

/// This enum is an item of the text that the retokenizer reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Cell(usize),
    /// This variant represents the blanks at the start of the next line, which the Markdown grammar consumed.
    Blank,
}

/// This struct pairs an item index in the retokenizer with the cell index of a crossed line break.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BreakPoint {
    item_index: usize,
    cell_index: usize,
}

/// This struct reads the arguments of a command from the text tokens after it, as `TextTokenRetokenizer` does.
/// The text crosses a single line end, when a text token follows it.
pub(super) struct Retokenizer<'a> {
    cells: &'a [Cell],
    text: &'a str,
    items: Vec<Item>,
    /// This is the token after the text.
    after: usize,
    /// These are the item and the cell of each line end that the text crosses.
    breaks: Vec<BreakPoint>,
    pos: usize,
}

impl<'a> Retokenizer<'a> {
    /// Starts at the token `token` of `tokens`, after the name of a command.
    /// `leads` supplies where the lexer of Clang starts each line, which indicates whether blanks start the next line.
    pub(super) fn new(
        cells: &'a [Cell],
        text: &'a str,
        tokens: &[Token],
        token: usize,
        leads: &BTreeMap<LineNumber, Lead>,
    ) -> Self {
        let mut items = Vec::new();
        let mut breaks = Vec::new();
        let mut token_index = token;
        while let Some(current) = tokens.get(token_index) {
            match current {
                Token::Text { range } => items.extend(range.clone().map(Item::Cell)),
                Token::Break { cell_index } if let Some(Token::Text { range }) = tokens.get(token_index + 1) => {
                    // `addToken` skips a single line end between two text tokens.
                    breaks.push(BreakPoint { item_index: items.len(), cell_index: *cell_index });
                    let is_joined = cells[range.start]
                        .place
                        .is_some_and(|place| leads.get(&place.line).is_some_and(|lead| lead.offset == place.offset));
                    if !is_joined {
                        items.push(Item::Blank);
                    }
                }
                Token::Command { .. } | Token::Unknown { .. } | Token::Html { .. } | Token::Break { .. } => break,
            }
            token_index += 1;
        }
        Self { cells, text, items, after: token_index, breaks, pos: 0 }
    }

    fn is_blank(&self, item: Item) -> bool {
        match item {
            Item::Blank => true,
            // `isWhitespace` of Clang knows the blanks and the line ends of ASCII only.
            Item::Cell(at) => matches!(self.cells[at].ch, ' ' | '\t' | '\n' | '\x0B' | '\x0C' | '\r'),
        }
    }

    fn consume_whitespace(&mut self) {
        while self.items.get(self.pos).is_some_and(|&item| self.is_blank(item)) {
            self.pos += 1;
        }
    }

    fn cells_of(&self, range: Range<usize>) -> Vec<usize> {
        self.items[range]
            .iter()
            .filter_map(|item| match item {
                Item::Cell(at) => Some(*at),
                Item::Blank => None,
            })
            .collect()
    }

    /// Reads a run of characters with no blank and without a `:` at its end, as `lexWord` does.
    pub(super) fn word(&mut self) -> Option<Vec<usize>> {
        let saved_pos = self.pos;
        self.consume_whitespace();
        let start = self.pos;
        while self.items.get(self.pos).is_some_and(|&item| !self.is_blank(item)) {
            self.pos += 1;
        }
        let mut word = self.cells_of(start..self.pos);
        if word.last().is_some_and(|&at| self.cells[at].ch == ':') {
            word.pop();
        }
        if word.is_empty() {
            self.pos = saved_pos;
            return None;
        }
        Some(word)
    }

    /// Reads a word whose template arguments in `<>` can contain blanks, as `lexType` does.
    /// A `<` that nothing closes ends the text, and its characters belong to no argument.
    pub(super) fn type_word(&mut self) -> Option<Vec<usize>> {
        if self.pos >= self.items.len() {
            return None;
        }
        let saved_pos = self.pos;
        self.consume_whitespace();
        let start = self.pos;
        while let Some(&item) = self.items.get(self.pos) {
            if self.is_blank(item) {
                self.pos += 1;
                let word = self.cells_of(start..self.pos - 1);
                return Some(word);
            }
            if let Item::Cell(at) = item
                && self.cells[at].ch == '<'
            {
                let mut depth = 0usize;
                loop {
                    let &item = self.items.get(self.pos)?;
                    self.pos += 1;
                    if let Item::Cell(at) = item {
                        match self.cells[at].ch {
                            '<' => depth += 1,
                            '>' => {
                                depth = depth.saturating_sub(1);
                                if depth == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                }
            } else {
                self.pos += 1;
            }
        }
        let word = self.cells_of(start..self.pos);
        if word.is_empty() {
            self.pos = saved_pos;
            return None;
        }
        Some(word)
    }

    /// Reads the text from `open` up to `close`, such as the direction `[in]` of `\param`, as `lexDelimitedSeq` does.
    pub(super) fn delimited(&mut self, open: char, close: char) -> Option<Vec<usize>> {
        if self.pos >= self.items.len() {
            return None;
        }
        let saved_pos = self.pos;
        self.consume_whitespace();
        let start = self.pos;
        let opens = matches!(self.items.get(self.pos), Some(&Item::Cell(at)) if self.cells[at].ch == open);
        if opens {
            self.pos += 1;
            while let Some(&item) = self.items.get(self.pos) {
                self.pos += 1;
                if matches!(item, Item::Cell(at) if self.cells[at].ch == close) {
                    return Some(self.cells_of(start..self.pos));
                }
            }
        }
        self.pos = saved_pos;
        None
    }

    /// Reads the rest of the text token after the blanks, as `lexParHeading` does.
    /// The heading ends at the line end or at the next token.
    /// The heading is on the next line only when no comment marker or star appears between it and `\par`.
    /// `startsWithParCommand` checks that.
    pub(super) fn heading(&mut self, leads: &BTreeMap<LineNumber, Lead>) -> Option<Vec<usize>> {
        if self.pos >= self.items.len() {
            return None;
        }
        let saved_pos = self.pos;
        self.consume_whitespace();
        let crossed_break =
            self.breaks.iter().any(|point| saved_pos <= point.item_index && point.item_index <= self.pos);
        if crossed_break {
            let is_bare = self.items.get(self.pos).is_some_and(|&item| match item {
                Item::Cell(at) => {
                    self.cells[at].place.is_some_and(|place| leads.get(&place.line).is_some_and(|lead| lead.is_bare))
                }
                Item::Blank => false,
            });
            if !is_bare {
                return None;
            }
        }
        let start = self.pos;
        let line_end = self
            .breaks
            .iter()
            .find(|point| point.item_index > start)
            .map_or(self.items.len(), |point| point.item_index);
        let mut end = start;
        while end < line_end {
            let Item::Cell(at) = self.items[end] else { break };
            let byte = self.cells[at].source_offset.and_then(|offset| self.text.as_bytes().get(offset).copied());
            let gap_starts_token = starts_token(gap_before(self.cells, self.text, at));
            // The lexer reads no token in code.
            let is_code = self.cells[at].kind == Kind::Masked;
            let cell_starts_token = !is_code && byte.is_some_and(|byte| matches!(byte, b'\\' | b'@' | b'&' | b'<'));
            if end > start && (gap_starts_token || cell_starts_token) {
                break;
            }
            end += 1;
            if byte == Some(b'"') {
                // A closed double quotation is part of the token.
                if let Some(close) = (end..line_end).find(|&next| {
                    matches!(
                        self.items[next],
                        Item::Cell(at) if self.cells[at].source_offset.and_then(|offset| self.text.as_bytes().get(offset).copied()) == Some(b'"')
                    )
                }) {
                    end = close + 1;
                }
            }
        }
        if end == start {
            self.pos = saved_pos;
            return None;
        }
        self.pos = end;
        Some(self.cells_of(start..end))
    }

    /// Returns the cells that the arguments consumed, with the blanks between them.
    pub(super) fn consumed_cells(&self) -> Vec<usize> {
        self.cells_of(0..self.pos)
    }

    /// Returns the cells of the line ends that the arguments crossed.
    pub(super) fn line_end_cells(&self) -> Vec<usize> {
        self.breaks.iter().filter(|point| point.item_index < self.pos).map(|point| point.cell_index).collect()
    }

    /// Returns where the text continues after the arguments, as `putBackLeftoverTokens` restores the rest.
    pub(super) fn resume(&self) -> Resume {
        if let Some(point) = self.breaks.iter().find(|point| point.item_index == self.pos) {
            return Resume::Cell(point.cell_index);
        }
        match self.items.get(self.pos) {
            Some(&Item::Cell(at)) => Resume::Cell(at),
            _ => Resume::Token(self.after),
        }
    }
}

/// This enum is where the text continues after the arguments of a command, at a cell or at the start of a token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Resume {
    Cell(usize),
    Token(usize),
}

/// Returns the bytes of `text` that the Markdown grammar consumed between the cell `at` and the last cell before it
/// that originates from `text`.
fn gap_before<'a>(cells: &[Cell], text: &'a str, at: usize) -> &'a str {
    let Some(offset) = cells.get(at).and_then(|cell| cell.source_offset) else { return "" };
    let from = cells[..at]
        .iter()
        .rev()
        .find_map(|before| before.source_offset.map(|before_offset| before_offset + before.ch.len_utf8()))
        .unwrap_or(offset);
    text.get(from.min(offset)..offset).unwrap_or_default()
}

/// Reports whether the bytes that the Markdown grammar consumed start a token of Clang.
/// Such a token is a command, an escape, a character reference or a tag.
fn starts_token(gap: &str) -> bool {
    gap.bytes().any(|byte| matches!(byte, b'\\' | b'@' | b'&' | b'<'))
}
