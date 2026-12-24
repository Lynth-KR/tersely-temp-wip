// SPDX-License-Identifier: MIT
//! This module produces the value of a Python docstring: the string that Python builds from its literal.
//!
//! The rest of the extraction produces the text of a comment as the author wrote it, and each byte retains its place.
//! A Python docstring is not such a text.
//! Python decodes the escapes of each part of the literal and joins the parts.
//! Sphinx autodoc and docutils read the resulting string.
//! For them `\t` is a tab, `\` before a line break joins two lines, and `\N{BULLET}` is a bullet.
//! A reader of the literal text reads `t` and `N{BULLET}`, and it joins no lines.
//!
//! So the extraction passes the value to the reader, and the reader never sees an escape.
//! This is an exception to the rule that a prose character equals the source character at its place.
//! The decoding of a character reference is another exception.
//! Each character of the value has the bytes of the source that form it.
//! A character that the author wrote has its own bytes, and a decoded character has the bytes of its whole escape.
//! The place of a decoded character is the first byte of its escape, as a decoded reference has the place of its `&`.
//! The check of the invariant (`invariant.rs`) accepts a prose character at an escape when the escape decodes to it.
//! It does so only for the reader of Python docstrings.
//!
//! The rules of the decoding are the table of escapes in "String and Bytes literals" of the Python language reference.
//! Where the reference is silent, `CPython` 3.15 decides.
//! The functions of `CPython` that decide where the reference is silent are `_PyUnicode_DecodeUnicodeEscapeInternal2`
//! in `Objects/unicodeobject.c` and `decode_unicode_with_escapes` in `Parser/string_parser.c`.
//! Python rejects some escapes and causes a `SyntaxError` in the file, so no docstring has a value then.
//! Such an escape stays as written.

use crate::text::position::{ByteInLine, LineNumber};

use super::{Comment, CommentLineOffset};

mod unicode_names;

/// This struct is one character of the value of a Python docstring and the bytes of the source that form it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ValueChar {
    pub(crate) ch: char,
    /// This is the source line of the first byte.
    pub(crate) line: LineNumber,
    pub(crate) start: ByteInLine,
    /// This is the byte offset in that line after the last byte.
    /// An escape spans at most one line, so it ends in that line.
    pub(crate) end: ByteInLine,
}

/// Returns the value of the Python docstring `comment`, one character after another, with the line breaks as `\n`.
/// `comment` contains the whole literal, with its prefix and its quotation marks.
/// A literal of several parts, such as `"A " "B"`, produces one value.
/// What appears between the parts produces no character of the value.
/// Python normalizes each line break of the source to `\n` before it reads the literal.
pub(crate) fn docstring_value(comment: &Comment) -> Vec<ValueChar> {
    let source = source_chars(comment);
    let mut value = Vec::with_capacity(source.len());
    let mut index = 0;
    while index < source.len() {
        index = read_part(&source, index, &mut value);
        index = skip_between_parts(&source, index);
    }
    value
}

/// Returns the characters of the lines of `comment` with a `\n` between the lines.
/// A `\r` that no `\n` follows is a line break too.
fn source_chars(comment: &Comment) -> Vec<ValueChar> {
    let mut chars = Vec::new();
    let last_index = comment.lines.len().saturating_sub(1);
    for (line_index, line) in comment.lines.iter().enumerate() {
        for (byte_offset, ch) in line.text_with_syntax.char_indices() {
            let start = line.source_offset_of(CommentLineOffset::new(byte_offset));
            let ch = if ch == '\r' { '\n' } else { ch };
            chars.push(ValueChar { ch, line: line.number, start, end: start + ch.len_utf8() });
        }
        if line_index < last_index {
            let end = line.end();
            chars.push(ValueChar { ch: '\n', line: line.number, start: end, end });
        }
    }
    chars
}

/// Returns the character that the escape at the start of `text` produces, or `None` when `text` starts with no escape.
/// The check of the invariant uses the character of a decoded escape for the text of the source with it.
#[cfg(test)]
pub(crate) fn escape_at(text: &str) -> Option<char> {
    // The longest escape is `\N{name}` with the longest name of the table.
    let source: Vec<ValueChar> = text
        .char_indices()
        .take(128)
        .map(|(byte_offset, ch)| {
            let start = ByteInLine::new(byte_offset);
            ValueChar { ch, line: LineNumber::FIRST, start, end: start + ch.len_utf8() }
        })
        .collect();
    if source.first()?.ch != '\\' {
        return None;
    }
    let mut value = Vec::new();
    read_escape(&source, 0, &mut value);
    match value.as_slice() {
        [decoded] => Some(decoded.ch),
        _ => None,
    }
}

/// Skips what Python ignores between two parts of a literal: blanks, line breaks, a `\` before a line break and
/// comments.
fn skip_between_parts(source: &[ValueChar], mut index: usize) -> usize {
    while let Some(next) = source.get(index) {
        match next.ch {
            ' ' | '\t' | '\u{c}' | '\n' => index += 1,
            '\\' if source.get(index + 1).is_some_and(|after| after.ch == '\n') => index += 2,
            '#' => {
                while source.get(index).is_some_and(|comment| comment.ch != '\n') {
                    index += 1;
                }
            }
            _ => break,
        }
    }
    index
}

/// Reads the part of the literal that starts at `start` into `value`, and returns the index after it.
/// The part is a prefix, the quotation marks, the body and the quotation marks again.
/// An `r` or `R` in the prefix leaves the body as written.
/// The reader of the literal never reaches a prefix with `b`, `f` or `t`, because such a string is not a docstring.
fn read_part(source: &[ValueChar], start: usize, value: &mut Vec<ValueChar>) -> usize {
    let mut index = start;
    let mut is_raw = false;
    while let Some(letter) = source.get(index).filter(|item| item.ch.is_ascii_alphabetic()) {
        is_raw |= matches!(letter.ch, 'r' | 'R');
        index += 1;
    }
    let Some(quote) = source.get(index).map(|item| item.ch).filter(|&ch| ch == '"' || ch == '\'') else {
        return source.len();
    };
    let is_quote = |at: usize| source.get(at).is_some_and(|item| item.ch == quote);
    let is_triple_quoted = is_quote(index + 1) && is_quote(index + 2);
    let quote_len = if is_triple_quoted { 3 } else { 1 };
    index += quote_len;
    while index < source.len() {
        if is_quote(index) && (!is_triple_quoted || is_quote(index + 1) && is_quote(index + 2)) {
            return index + quote_len;
        }
        if source[index].ch == '\\' && index + 1 < source.len() {
            if is_raw {
                // The backslash retains the quotation mark after it in the body, and the string continues.
                value.extend_from_slice(&source[index..index + 2]);
                index += 2;
            } else {
                index = read_escape(source, index, value);
            }
            continue;
        }
        value.push(source[index]);
        index += 1;
    }
    index
}

/// Reads the escape that starts with the backslash at `index` into `value`, and returns the index after it.
/// If Python rejects or does not know an escape, `value` retains the backslash of that escape.
/// The characters after the backslash of such an escape are text.
fn read_escape(source: &[ValueChar], index: usize, value: &mut Vec<ValueChar>) -> usize {
    let backslash = source[index];
    let Some(escape_code) = source.get(index + 1).map(|item| item.ch) else {
        value.push(backslash);
        return index + 1;
    };
    let decoded_char = |ch: char, end_index: usize| ValueChar {
        ch,
        line: backslash.line,
        start: backslash.start,
        end: source[end_index - 1].end,
    };
    let simple_char = match escape_code {
        '\n' => {
            // A backslash before a line break removes both.
            return index + 2;
        }
        '\\' | '\'' | '"' => Some(escape_code),
        'a' => Some('\u{7}'),
        'b' => Some('\u{8}'),
        'f' => Some('\u{c}'),
        'n' => Some('\n'),
        'r' => Some('\r'),
        't' => Some('\t'),
        'v' => Some('\u{b}'),
        _ => None,
    };
    if let Some(ch) = simple_char {
        value.push(decoded_char(ch, index + 2));
        return index + 2;
    }
    let decoded_escape = match escape_code {
        '0'..='7' => {
            let digits = source[index + 1..].iter().take(3).take_while(|item| matches!(item.ch, '0'..='7')).count();
            parse_radix_escape(source, index + 1, digits, 8).map(|ch| (ch, index + 1 + digits))
        }
        'x' => parse_radix_escape(source, index + 2, 2, 16).map(|ch| (ch, index + 4)),
        'u' => parse_radix_escape(source, index + 2, 4, 16).map(|ch| (ch, index + 6)),
        'U' => parse_radix_escape(source, index + 2, 8, 16).map(|ch| (ch, index + 10)),
        'N' => parse_named_escape(source, index),
        _ => None,
    };
    if let Some((ch, next_index)) = decoded_escape {
        value.push(decoded_char(ch, next_index));
        return next_index;
    }
    value.push(backslash);
    index + 1
}

/// Returns the character of the `count` digits of `radix` from `from`.
/// It returns `None` when they are not all digits or the number is not a code point.
/// A surrogate is a code point of Python and not a `char` of Rust, so it produces U+FFFD.
fn parse_radix_escape(source: &[ValueChar], from: usize, count: usize, radix: u32) -> Option<char> {
    let digits = source.get(from..from + count)?;
    let mut code_point: u32 = 0;
    for digit in digits {
        code_point = code_point.checked_mul(radix)?.checked_add(digit.ch.to_digit(radix)?)?;
    }
    if count == 0 || code_point > 0x10_FFFF {
        return None;
    }
    Some(char::from_u32(code_point).unwrap_or('\u{FFFD}'))
}

/// Returns the character of the escape `\N{name}` at `index`, and the index after it.
/// A name that Python does not know leaves the escape as written.
fn parse_named_escape(source: &[ValueChar], index: usize) -> Option<(char, usize)> {
    if source.get(index + 2)?.ch != '{' {
        return None;
    }
    let name_len = source[index + 3..].iter().position(|item| item.ch == '}' || item.ch == '\n')?;
    let closer_index = index + 3 + name_len;
    if name_len == 0 || source[closer_index].ch != '}' {
        return None;
    }
    let name: String = source[index + 3..closer_index].iter().map(|item| item.ch).collect();
    unicode_names::character(&name).map(|ch| (ch, closer_index + 1))
}

#[cfg(test)]
mod tests;
