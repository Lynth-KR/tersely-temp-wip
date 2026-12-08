// SPDX-License-Identifier: MIT
//! Prose segments, units, and byte-to-source-column mapping from parsed prose blocks.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, LazyLock};

use regex::Regex;

/// One line of a document passed to Vale, with the 0-based source column of each byte.
/// Every byte of a character holds the column of that character, so `columns.len() == text.len()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Piece {
    pub(crate) line: usize,
    pub(crate) text: String,
    pub(crate) columns: Vec<Option<usize>>,
}

/// A run of lines sent to Vale as one Markdown document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Segment {
    pub(crate) pieces: Vec<Piece>,
    pub(crate) tagged: bool,
    pub(crate) tag_line: Option<usize>,
}

impl Segment {
    pub(crate) fn text(&self) -> String {
        let mut out = String::new();
        for (idx, piece) in self.pieces.iter().enumerate() {
            if idx > 0 {
                out.push('\n');
            }
            out.push_str(&piece.text);
        }
        out
    }
}

/// A block of prose returned by Vale, with source places and sentence byte spans.
///
/// `places` holds one place for each byte of `text`, and every byte of a character holds the place of that character.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Unit {
    holds_sentences: bool,
    pub(crate) text: String,
    pub(crate) places: Vec<Option<(usize, usize)>>,
    pub(crate) sentences: Vec<(usize, usize)>,
    pub(crate) raw: Arc<BTreeMap<usize, (String, usize)>>,
    pub(crate) tagged: bool,
    pub(crate) tag_line: Option<usize>,
}

impl Unit {
    /// Builds a unit, where `holds_sentences` tells whether its block is text, a list item or a quotation.
    pub(crate) fn new(
        holds_sentences: bool,
        text: String,
        places: Vec<Option<(usize, usize)>>,
        sentences: Vec<(usize, usize)>,
    ) -> Self {
        Self { holds_sentences, text, places, sentences, raw: Arc::new(BTreeMap::new()), tagged: false, tag_line: None }
    }

    /// Reports whether this block holds sentences (`text`, `text.list`, or `text.blockquote`).
    pub(crate) fn holds_sentences(&self) -> bool {
        self.holds_sentences
    }

    /// Returns the width of the character that starts at the byte `at` of `self.text`.
    fn width_at(&self, at: usize) -> usize {
        self.text.get(at..).and_then(|rest| rest.chars().next()).map_or(1, char::len_utf8)
    }

    /// Returns the source line and the byte offset in it of the character at byte `index` of `self.text`.
    /// A character without a place takes the place of the next character that has one.
    /// The end of the unit takes the offset after the last placed character.
    pub(crate) fn place(&self, index: usize) -> (usize, usize) {
        if index < self.places.len()
            && let Some(place) = self.places[index..].iter().flatten().next().copied()
        {
            return place;
        }
        if let Some(last) = self.places.iter().rposition(Option::is_some) {
            let (line, offset) = self.places[last].unwrap_or_default();
            return (line, offset + self.width_at(self.text.floor_char_boundary(last)));
        }
        (0, 0)
    }

    /// Returns the source line and the byte offset after the last placed character before byte `index`.
    pub(crate) fn end_place(&self, index: usize) -> (usize, usize) {
        let stop = index.min(self.places.len());
        if let Some(last) = self.places[..stop].iter().rposition(Option::is_some) {
            let (line, offset) = self.places[last].unwrap_or_default();
            return (line, offset + self.width_at(self.text.floor_char_boundary(last)));
        }
        self.place(index)
    }

    /// Returns the smallest source line number in `self.places`, or 0 when no character has a place.
    fn first_line(&self) -> usize {
        self.places.iter().flatten().map(|&(line, _)| line).min().unwrap_or(0)
    }

    /// Returns sorted unique 1-based source line numbers appearing in `self.places`.
    pub(crate) fn line_numbers(&self) -> Vec<usize> {
        let lines: BTreeSet<usize> = self.places.iter().flatten().map(|&(line, _)| line).collect();
        lines.into_iter().collect()
    }

    /// Returns the byte offset in `line` of the first character of this unit on `line`.
    pub(crate) fn first_offset(&self, line: usize) -> usize {
        self.places.iter().flatten().filter(|&&(l, _)| l == line).map(|&(_, offset)| offset).min().unwrap_or(0)
    }

    /// Returns the byte offset in `line` after the last character of this unit on `line`.
    pub(crate) fn end_offset(&self, line: usize) -> usize {
        self.text
            .char_indices()
            .filter_map(|(at, ch)| {
                self.places
                    .get(at)
                    .copied()
                    .flatten()
                    .filter(|&(l, _)| l == line)
                    .map(|(_, offset)| offset + ch.len_utf8())
            })
            .max()
            .unwrap_or(0)
    }
}

/// The blocks of one list, as indices into `View::units`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ProseList {
    pub(crate) lead: Option<usize>,
    pub(crate) items: Vec<usize>,
}

/// Prose view of a file as parsed by Vale.
#[derive(Clone, Debug, Default)]
pub(crate) struct View {
    pub(crate) units: Vec<Unit>,
    pub(crate) lists: Vec<ProseList>,
    pub(crate) html: BTreeMap<usize, String>,
    pub(crate) inline_html: BTreeMap<usize, Vec<String>>,
}

impl View {
    /// Sorts units by first source line while remapping list indices.
    pub(crate) fn sort_units(&mut self) {
        let mut keyed: Vec<(usize, usize, Unit)> = std::mem::take(&mut self.units)
            .into_iter()
            .enumerate()
            .map(|(old, unit)| (unit.first_line(), old, unit))
            .collect();
        keyed.sort_by_key(|&(first, _, _)| first);
        let mut new_pos = vec![0usize; keyed.len()];
        for (dst, &(_, old, _)) in keyed.iter().enumerate() {
            new_pos[old] = dst;
        }
        self.units = keyed.into_iter().map(|(_, _, unit)| unit).collect();
        for list in &mut self.lists {
            if let Some(idx) = &mut list.lead {
                *idx = new_pos[*idx];
            }
            for idx in &mut list.items {
                *idx = new_pos[*idx];
            }
        }
    }
}

/// Returns the source places of `text` for a first character at the byte `first` of its line, one for each byte.
/// Every byte of a character holds the offset of that character.
pub(crate) fn places_of(text: &str, first: usize) -> Vec<Option<usize>> {
    let mut found = Vec::with_capacity(text.len());
    for (at, ch) in text.char_indices() {
        found.extend(std::iter::repeat_n(Some(first + at), ch.len_utf8()));
    }
    found
}

/// Converts Markdown source lines into a single `Segment`, and an owned line moves into its piece.
///
/// Vale ends a line at a lone `\r`, so each lone `\r` becomes a space, which keeps the columns.
pub(crate) fn markdown_segment<S: Into<String>>(lines: impl IntoIterator<Item = S>) -> Segment {
    let pieces = lines
        .into_iter()
        .enumerate()
        .map(|(idx, line)| {
            let mut text: String = line.into();
            if text.contains('\r') {
                text = text.replace('\r', " ");
            }
            let columns = places_of(&text, 0);
            Piece { line: idx + 1, text, columns }
        })
        .collect();
    Segment { pieces, tagged: false, tag_line: None }
}

pub(crate) fn sentence_words(text: &str) -> usize {
    static WORD_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"[\p{L}\p{N}_*]"));
    let re = &*WORD_RE;
    text.split_whitespace()
        .filter(|word| {
            if word.is_ascii() {
                word.bytes().any(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'*')
            } else {
                re.is_match(word)
            }
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentence_words_counts_unicode_word_tokens() {
        assert_eq!(sentence_words("one two * three."), 4);
        assert_eq!(sentence_words("value is ½ plus ⁰ and ¹."), 7);
        assert_eq!(sentence_words("foo া bar"), 2);
        assert_eq!(sentence_words("--- !? ()"), 0);
    }

    fn unit_on(line: usize, text: &str) -> Unit {
        let places = places_of(text, 0).into_iter().map(|column| column.map(|column| (line, column))).collect();
        Unit::new(true, text.to_string(), places, Vec::new())
    }

    #[test]
    fn sort_units_orders_by_first_line_and_remaps_the_lists() {
        let mut view = View {
            units: vec![unit_on(3, "c"), unit_on(1, "a"), unit_on(2, "b"), unit_on(1, "d")],
            lists: vec![ProseList { lead: Some(0), items: vec![2, 3] }, ProseList { lead: None, items: vec![1] }],
            ..View::default()
        };
        view.sort_units();
        let texts: Vec<&str> = view.units.iter().map(|unit| unit.text.as_str()).collect();
        assert_eq!(texts, ["a", "d", "b", "c"]);
        assert_eq!(
            view.lists,
            vec![ProseList { lead: Some(3), items: vec![2, 1] }, ProseList { lead: None, items: vec![0] }]
        );
    }
}
