// SPDX-License-Identifier: MIT
//! This module contains what the readers of Markdown share: the text with its source places, and the steps on it.
//!
//! `gfm.rs` reads Markdown with `comrak`, for each format whose tool reads GFM.
//! A format whose tool needs another parser or a pass of its own reads Markdown in its own folder of `doc_comments/`.
//! `placeholder.rs` hides the parts of a text that the grammar of a doc format reads, such as an inline tag.
//! `node_source.rs` finds the source of a node for each reader that walks a tree of `comrak`.

mod alert;
pub(crate) mod front_matter;
pub(crate) mod gfm;
pub(crate) mod html;
pub(crate) mod lead;
pub(crate) mod levels;
pub(crate) mod node_source;
pub(crate) mod placeholder;
pub(crate) mod shape;

use std::ops::Range;

use crate::parse::ir::blocks::{Kind, Run};
use crate::parse::ir::map::Place;

/// This struct is a text that a grammar reads, with the source place of each byte.
/// A byte that no source byte produces, such as the line feed between two lines of a comment, has no place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Source {
    pub(crate) text: String,
    pub(crate) places: Vec<Option<Place>>,
}

impl Source {
    pub(crate) fn place(&self, offset: usize) -> Option<Place> {
        self.places.get(offset).copied().flatten()
    }

    /// Returns the place of the byte `offset`, or of the next byte that has one.
    /// A byte that has no place is the line feed between two lines, or a byte of a markup opener that a reader writes.
    /// An example of such an opener is the `<code>` that the cleaner of Scaladoc writes for `{@code}`.
    /// If no byte from `offset` on has a place, this function returns the first place of the text.
    pub(crate) fn place_near(&self, offset: usize) -> Option<Place> {
        let next_place = self.places.get(offset..).and_then(|rest| rest.iter().flatten().next());
        next_place.or_else(|| self.places.iter().flatten().next()).copied()
    }

    pub(crate) fn places(&self, range: Range<usize>) -> Vec<Option<Place>> {
        self.places.get(range).map(<[Option<Place>]>::to_vec).unwrap_or_default()
    }

    /// Returns the runs of the bytes of this text with the kind `kind`, with a break at each line feed.
    pub(crate) fn runs_of_kind(&self, kind: Kind) -> Vec<Run> {
        let mut runs = Vec::new();
        let mut line_start = 0;
        for (index, line) in self.text.split('\n').enumerate() {
            if index > 0 {
                runs.push(Run::soft_break());
            }
            let line_end = line_start + line.len();
            if !line.is_empty() {
                runs.push(Run::new(kind, line.to_string(), self.places[line_start..line_end].to_vec()));
            }
            line_start = line_end + 1;
        }
        runs
    }

    /// Returns each character of `literal` as `sources` maps that character.
    /// A parser reads `literal` from the bytes `range`.
    pub(crate) fn literal_chars<'a>(
        &self,
        literal: &'a str,
        range: Range<usize>,
    ) -> impl Iterator<Item = LiteralChar> + use<'a> {
        let offsets = sources(literal, self.text.get(range.clone()).unwrap_or_default());
        literal.chars().zip(offsets).map(move |(ch, offset)| LiteralChar { ch, offset: range.start + offset })
    }

    /// Returns the place of each byte of the HTML `literal`, which a parser reads from the bytes `range`.
    /// A line feed has no place.
    /// A character that a container marker or a character reference changed receives the place of its source.
    pub(crate) fn html_places(&self, literal: &str, range: Range<usize>) -> Vec<Option<Place>> {
        self.literal_chars(literal, range)
            .flat_map(|LiteralChar { ch, offset }| {
                let place = if ch == '\n' { None } else { self.place(offset) };
                std::iter::repeat_n(place, ch.len_utf8())
            })
            .collect()
    }
}

/// This struct contains a character of the literal of a parser.
/// It also contains the byte of the text that the character originates from.
#[derive(Clone, Copy)]
pub(crate) struct LiteralChar {
    pub(crate) ch: char,
    pub(crate) offset: usize,
}

/// Returns the byte of `text` where each line starts, for the line numbers of the positions that `comrak` provides.
/// A line of CommonMark ends at a line feed, at a carriage return, or at both, and so does a line of `comrak`.
pub(crate) fn commonmark_line_starts(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    let mut starts = vec![0];
    starts.extend(
        (0..bytes.len())
            .filter(|&offset| {
                bytes[offset] == b'\n' || (bytes[offset] == b'\r' && bytes.get(offset + 1) != Some(&b'\n'))
            })
            .map(|offset| offset + 1),
    );
    starts
}

/// Returns, for each character of `literal`, the byte of `source` that it originates from.
/// A character from an escape originates from the character after the backslash.
/// A character from a named or numeric character reference originates from its `&`.
/// The second character of a character reference that decodes to two receives the place of the first.
/// A character that the source does not contain also receives the place of the character before it.
fn sources(literal: &str, source: &str) -> Vec<usize> {
    // A literal that equals its source decodes nothing.
    // Without this return, the loop below reads an `&amp;` or a `\\` of such a literal as a reference or an escape.
    // Then the characters after it receive wrong places.
    if literal == source {
        return literal.char_indices().map(|(offset, _)| offset).collect();
    }
    let mut offsets = Vec::with_capacity(literal.len());
    let mut cursor = 0;
    let mut last_offset = 0;
    for ch in literal.chars() {
        let rest = &source[cursor..];
        // A backslash before a mark of ASCII punctuation is always an escape, so `\\` is one `\` and not two.
        let escaped_char =
            rest.strip_prefix('\\').and_then(|after| after.chars().next()).filter(char::is_ascii_punctuation);
        let reference =
            character_reference_length(rest).filter(|&length| ch != '&' || decodes_to_ampersand(&rest[1..length - 1]));
        if escaped_char == Some(ch) {
            last_offset = cursor + 1;
            cursor += 2;
        } else if let Some(length) = reference {
            last_offset = cursor;
            cursor += length;
        } else if rest.starts_with(ch) {
            last_offset = cursor;
            cursor += ch.len_utf8();
        }
        offsets.push(last_offset);
    }
    offsets
}

/// Returns the length of the named or numeric character reference at the start of `text`, from its `&` to its `;`.
/// A text in that shape that names no character reference stays as it is in the literal.
/// So a caller checks the character that it receives.
fn character_reference_length(text: &str) -> Option<usize> {
    let name = text.strip_prefix('&')?;
    // The longest name of a named character reference, `CounterClockwiseContourIntegral`, has its `;` 32 bytes after
    // the `&`.
    let semicolon = name.find(';').filter(|&semicolon| (1..32).contains(&semicolon))?;
    name[..semicolon].bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'#').then_some(semicolon + 2)
}

/// Reports whether the name of a character reference, between its `&` and its `;`, decodes to `&`.
/// An `&` in a literal originates from such a character reference as a whole, and any other `&` originates from itself.
fn decodes_to_ampersand(name: &str) -> bool {
    let code_point = match name.strip_prefix('#') {
        None => return matches!(name, "amp" | "AMP"),
        Some(digits) => match digits.strip_prefix(['x', 'X']) {
            // A numeric reference has 1 to 6 hex digits or 1 to 7 decimal digits.
            // pulldown-cmark 0.11.3 (`scan_entity`) and comrak 1.4.0 (`entity` in `scanners.re`) read no numeric
            // reference with another number of digits.
            Some(hex) if (1..=6).contains(&hex.len()) => u32::from_str_radix(hex, 16),
            None if (1..=7).contains(&digits.len()) => digits.parse(),
            _ => return false,
        },
    };
    code_point == Ok(38)
}
