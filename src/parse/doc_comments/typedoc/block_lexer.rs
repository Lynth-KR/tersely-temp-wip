// SPDX-License-Identifier: MIT AND Apache-2.0
//! This module splits the text of a TypeDoc comment into tokens: text, line feeds, code, tags, type annotations and
//! braces.
//!
//! The manual says little about the boundaries of these tokens.
//! So each rule names the place of `lexBlockComment2` in `src/lib/converter/comments/blockLexer.ts` of TypeDoc 0.28.20
//! that decides it.
//! The code spans and the fences are those that `comrak` finds.
//! The text has no margins (`text.rs`), so the positions are byte offsets into it.
//!
//! This file ports code of TypeDoc (Apache License 2.0), and Tersely changed it.

use std::ops::Range;

use super::MARKDOWN;
use super::parser::MODIFIER_TAGS;
use super::text::{Body, first_on_line, is_space};
use crate::parse::markdown::gfm;

/// This enum is the kind of a token, as `TokenSyntaxKind` of TypeDoc names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tok {
    Text,
    NewLine,
    Code,
    Tag,
    Type,
    Open,
    Close,
}

/// This struct is a token: its kind, its bytes in the text, and the bytes that the lexer drops from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Token {
    pub(super) kind: Tok,
    pub(super) range: Range<usize>,
    /// These are the backslashes that the lexer drops: that of each escape of text, and that of `\/` in code.
    pub(super) dropped: Vec<usize>,
}

/// This struct is a character of the text that TypeDoc retains from a token, with its byte in the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Cell {
    pub(super) ch: char,
    /// This is the byte of the character in the text, or none for a character that the parser adds.
    pub(super) at: Option<usize>,
}

impl Token {
    /// Returns the characters that TypeDoc retains from the token: its bytes without the dropped backslashes.
    pub(super) fn cells(&self, text: &str) -> Vec<Cell> {
        let mut cells = Vec::new();
        for (offset, ch) in text[self.range.clone()].char_indices() {
            let at = self.range.start + offset;
            if !self.dropped.contains(&at) {
                cells.push(Cell { ch, at: Some(at) });
            }
        }
        cells
    }
}

/// Returns the tokens of `body`, in order, with adjacent text tokens joined into one, as `lexBlockComment` joins them.
pub(super) fn tokens(body: &Body) -> Vec<Token> {
    let code_ranges = code_ranges(body);
    let mut lexer = Lexer {
        body,
        bytes: body.source.text.as_bytes(),
        pos: body.range.start,
        end: body.range.end,
        tokens: Vec::new(),
        code_ranges,
    };
    lexer.run();
    lexer.tokens
}

/// Returns the byte ranges of the code spans and of the fenced code blocks that `comrak` finds in the text.
/// A fence that no closing fence ends runs to the end of the text, as in CommonMark.
/// A fence of tildes protects its text too.
/// The manual says that TypeDoc supports "fenced code blocks", and CommonMark has two kinds of fence.
/// `lexBlockComment2` in TypeDoc 0.28.20 knows only a fence of backticks, so it reads the tags in a fence of tildes.
/// The manual is right and the tool does not match it, so the reader follows the manual.
/// An indented code block is not code here: the manual says that it does not protect a tag.
fn code_ranges(body: &Body) -> Vec<Range<usize>> {
    let mut ranges: Vec<Range<usize>> = Vec::new();
    let begin = body.range.start;
    for range in gfm::code_ranges(&body.source.text[body.range.clone()], &MARKDOWN, gfm::IndentedCode::Exclude) {
        let mut end = range.end + begin;
        // The line feed that ends a fence is not part of the code.
        while end > range.start + begin && body.source.text.as_bytes()[end - 1] == b'\n' {
            end -= 1;
        }
        let range = range.start + begin..end;
        if ranges.last().is_none_or(|last| range.start >= last.end) {
            ranges.push(range);
        }
    }
    ranges
}

struct Lexer<'a> {
    body: &'a Body,
    bytes: &'a [u8],
    pos: usize,
    end: usize,
    tokens: Vec<Token>,
    code_ranges: Vec<Range<usize>>,
}

impl Lexer<'_> {
    fn byte(&self, at: usize) -> Option<u8> {
        (at < self.end).then(|| self.bytes[at])
    }

    fn char_at(&self, at: usize) -> Option<char> {
        if at >= self.end { None } else { self.body.source.text[at..].chars().next() }
    }

    fn push(&mut self, kind: Tok, range: Range<usize>, dropped: Vec<usize>) {
        if kind == Tok::Text
            && let Some(last) = self.tokens.last_mut()
            && last.kind == Tok::Text
            && last.range.end == range.start
        {
            last.range.end = range.end;
            last.dropped.extend(dropped);
            return;
        }
        self.tokens.push(Token { kind, range, dropped });
    }

    /// Adds a token of `size` bytes at the position, and moves past it, as `makeToken` does.
    fn make(&mut self, kind: Tok, size: usize) {
        let start = self.pos;
        self.pos += size;
        self.push(kind, start..self.pos, Vec::new());
    }

    fn run(&mut self) {
        // A `{` after a tag opens a type annotation until text clears this state (`braceStartsType`).
        let mut brace_starts_type = false;
        while self.pos < self.end {
            if let Some(range) =
                self.code_ranges.iter().find(|range| range.start <= self.pos && self.pos < range.end).cloned()
            {
                brace_starts_type = false;
                let dropped = escaped_slashes(self.bytes, range.clone());
                self.push(Tok::Code, self.pos..range.end, dropped);
                self.pos = range.end;
                continue;
            }
            match self.bytes[self.pos] {
                b'\n' => self.make(Tok::NewLine, 1),
                b'{' => {
                    // Emit `{@` as `Tok::Open` so the parser reads an inline tag after a block tag, such as
                    // `@see {@link Foo}`.
                    if brace_starts_type && self.next_non_space(self.pos + 1) != Some('@') {
                        let size = self.end_of_type(self.pos) - self.pos;
                        self.make(Tok::Type, size);
                        brace_starts_type = false;
                    } else {
                        self.make(Tok::Open, 1);
                    }
                }
                b'}' => {
                    self.make(Tok::Close, 1);
                    brace_starts_type = false;
                }
                b'@' if let Some(size) = self.tag_size() => {
                    // A tag that is not first on its line is not a block tag, so no type annotation follows it.
                    // A modifier tag still counts as a tag anywhere on its line, so a following brace can open a type
                    // annotation.
                    let name = &self.body.source.text[self.pos..self.pos + size];
                    brace_starts_type =
                        first_on_line(&self.body.source.text, self.pos) || MODIFIER_TAGS.contains(&name);
                    self.make(Tok::Tag, size);
                }
                _ => {
                    if self.text_run() {
                        brace_starts_type = false;
                    }
                }
            }
        }
    }

    /// Returns the size of the tag at the position, which is an `@`, or `None` when no tag starts there.
    /// A name is an ASCII letter and then ASCII letters, digits and dashes, and whitespace, `}` or the end follows it.
    /// So `@scope/package` and `a@b.c` contain no tag.
    fn tag_size(&self) -> Option<usize> {
        let mut look = self.pos + 1;
        while self.byte(look).is_some_and(|byte| byte.is_ascii_alphabetic()) {
            look += 1;
        }
        if look == self.pos + 1 {
            return None;
        }
        while self.byte(look).is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'-') {
            look += 1;
        }
        let is_boundary = look == self.end || self.char_at(look).is_some_and(|ch| is_space(ch) || ch == '}');
        is_boundary.then_some(look - self.pos)
    }

    /// Adds the text token at the position, and reports whether it contains a character other than whitespace.
    /// The text ends before `{`, `}`, a line feed, a code span or a fence, and an `@` after whitespace.
    /// That `@` can start a tag.
    /// A backslash before `{`, `}`, `@` or `/` escapes that character, and the lexer drops the backslash.
    /// The manual says that TypeDoc escapes `{}@/` and passes all other escapes to Markdown.
    /// So a backslash before a backtick stays in the text for the Markdown, which reads it as an escape.
    /// `lexBlockComment2` in TypeDoc 0.28.20 drops that backslash too, because its set of escapes is `{}@/` and the
    /// backtick.
    /// The manual names four characters, so the reader follows the manual.
    fn text_run(&mut self) -> bool {
        let start = self.pos;
        let mut look = start;
        let mut dropped = Vec::new();
        let mut has_non_space = false;
        while look < self.end {
            let byte = self.bytes[look];
            if matches!(byte, b'{' | b'}' | b'\n')
                || look != start && self.code_ranges.iter().any(|range| range.start == look)
            {
                break;
            }
            if look != start && byte == b'@' && self.body.source.text[..look].chars().next_back().is_some_and(is_space)
            {
                break;
            }
            if byte == b'\\' && self.byte(look + 1).is_some_and(|next| b"{}@/".contains(&next)) {
                dropped.push(look);
                look += 1;
            }
            let ch = self.body.source.text[look..].chars().next().unwrap_or(' ');
            has_non_space |= !is_space(ch);
            look += ch.len_utf8();
        }
        self.pos = look;
        self.push(Tok::Text, start..look, dropped);
        has_non_space
    }

    fn next_non_space(&self, from: usize) -> Option<char> {
        self.body.source.text.get(from..self.end)?.chars().find(|&ch| !is_space(ch))
    }

    /// Returns the end of the type annotation that opens at `at`, as `findEndOfType` does.
    /// Braces nest, a string shields its braces, and an annotation with no closer runs to the end of the comment.
    fn end_of_type(&self, at: usize) -> usize {
        let mut pos = at;
        let mut open = 0usize;
        while pos < self.end {
            match self.bytes[pos] {
                b'{' => open += 1,
                b'}' => {
                    open = open.saturating_sub(1);
                    if open == 0 {
                        break;
                    }
                }
                b'`' | b'\'' | b'"' => pos = self.end_of_string(pos),
                _ => {}
            }
            pos += 1;
        }
        if pos < self.end && self.bytes[pos] == b'}' {
            pos += 1;
        }
        pos.min(self.end)
    }

    /// Returns the offset of the quotation mark that closes the string at `at`, or an offset at or past `self.end`
    /// (`findEndOfString`).
    /// In a template string, the search skips the text of each `${` up to the next `}`, with the strings in that text.
    fn end_of_string(&self, at: usize) -> usize {
        let quote = self.bytes[at];
        let mut pos = at + 1;
        while pos < self.end {
            let byte = self.bytes[pos];
            if byte == quote {
                break;
            } else if byte == b'\\' {
                pos += 1;
            } else if quote == b'`' && byte == b'$' && self.bytes.get(pos + 1) == Some(&b'{') {
                while pos < self.end && self.bytes[pos] != b'}' {
                    if matches!(self.bytes[pos], b'`' | b'\'' | b'"') {
                        pos = self.end_of_string(pos) + 1;
                    } else {
                        pos += 1;
                    }
                }
            }
            pos += 1;
        }
        pos
    }
}

/// Returns the backslashes of `\/` in the code at `range`, which the lexer drops: a comment contains `*\/` for `*/`.
/// No other backslash is an escape in code.
fn escaped_slashes(bytes: &[u8], range: Range<usize>) -> Vec<usize> {
    range.clone().filter(|&at| bytes[at] == b'\\' && at + 1 < range.end && bytes[at + 1] == b'/').collect()
}
