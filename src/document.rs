// SPDX-License-Identifier: MIT
//! Prose segments, units, and byte-to-source-column mapping from parsed prose blocks.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use regex::Regex;

/// One line of a document passed to Vale, with the 0-based source column of each character.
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

/// A block of prose returned by Vale, with source places and sentence character spans.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Unit {
    holds_sentences: bool,
    pub(crate) text: String,
    pub(crate) places: Vec<Option<(usize, usize)>>,
    pub(crate) sentences: Vec<(usize, usize)>,
    pub(crate) raw: Arc<BTreeMap<usize, (String, usize)>>,
    pub(crate) tagged: bool,
    pub(crate) tag_line: Option<usize>,
    char_to_byte: Option<Vec<usize>>,
}

impl Unit {
    /// Builds a unit, where `holds_sentences` tells whether its block is text, a list item or a quotation.
    pub(crate) fn new(
        holds_sentences: bool,
        text: String,
        places: Vec<Option<(usize, usize)>>,
        sentences: Vec<(usize, usize)>,
    ) -> Self {
        let char_to_byte = if text.is_ascii() {
            None
        } else {
            let mut offsets: Vec<usize> = text.char_indices().map(|(b, _)| b).collect();
            offsets.push(text.len());
            Some(offsets)
        };
        Self {
            holds_sentences,
            text,
            places,
            sentences,
            raw: Arc::new(BTreeMap::new()),
            tagged: false,
            tag_line: None,
            char_to_byte,
        }
    }

    /// Slices `self.text` using Unicode character indices `[start..end]`.
    pub(crate) fn slice_chars(&self, start: usize, end: usize) -> &str {
        match &self.char_to_byte {
            None => &self.text[start..end],
            Some(map) => &self.text[map[start]..map[end]],
        }
    }

    /// Returns the Unicode character index of the character that starts at `byte` of `self.text`.
    pub(crate) fn char_of_byte(&self, byte: usize) -> usize {
        match &self.char_to_byte {
            None => byte,
            Some(map) => map.partition_point(|&start| start < byte),
        }
    }

    /// Reports whether this block holds sentences (`text`, `text.list`, or `text.blockquote`).
    pub(crate) fn holds_sentences(&self) -> bool {
        self.holds_sentences
    }

    /// Returns the 1-based `(line, column)` of character `index` in `self.text`.
    pub(crate) fn place(&self, index: usize) -> (usize, usize) {
        if index < self.places.len()
            && let Some(place) = self.places[index..].iter().flatten().next().copied()
        {
            return (place.0, place.1 + 1);
        }
        if let Some(last) = self.places.iter().rev().flatten().next().copied() {
            return (last.0, last.1 + 2);
        }
        (0, 1)
    }

    /// Returns the 1-based `(line, column)` of the last placed character before `index`.
    pub(crate) fn end_place(&self, index: usize) -> (usize, usize) {
        let stop = index.min(self.places.len());
        if let Some(place) = self.places[..stop].iter().rev().flatten().next().copied() {
            return (place.0, place.1 + 1);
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

    /// Returns the 1-based source column of the first character of this unit on `line`.
    pub(crate) fn first_column(&self, line: usize) -> usize {
        self.places.iter().flatten().filter(|&&(l, _)| l == line).map(|&(_, col)| col).min().unwrap_or(0) + 1
    }

    /// Returns the 1-based source column of the last character of this unit on `line`.
    pub(crate) fn last_column(&self, line: usize) -> usize {
        self.places.iter().flatten().filter(|&&(l, _)| l == line).map(|&(_, col)| col).max().unwrap_or(0) + 1
    }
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

/// Parsed prose block from a prose backend.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ProseBlock {
    pub(crate) scope: String,
    pub(crate) text: String,
    pub(crate) map: Vec<[usize; 3]>,
    pub(crate) sentences: Vec<[usize; 2]>,
}

/// Parsed list structure indexing blocks in a `ProseDoc`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ProseList {
    pub(crate) lead: Option<usize>,
    pub(crate) items: Vec<usize>,
}

/// Backend-neutral parsed prose document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ProseDoc {
    pub(crate) blocks: Vec<ProseBlock>,
    pub(crate) lists: Vec<ProseList>,
    pub(crate) html: Vec<[usize; 2]>,
    pub(crate) inline_html: Vec<[usize; 2]>,
}

/// Returns the Unicode character index at each UTF-8 byte of `text`, plus `char_len` at the end.
pub(crate) fn byte_chars(text: &str) -> Vec<usize> {
    let mut found = Vec::with_capacity(text.len() + 1);
    let mut char_idx = 0usize;
    for ch in text.chars() {
        for _ in 0..ch.len_utf8() {
            found.push(char_idx);
        }
        char_idx += 1;
    }
    found.push(char_idx);
    found
}

/// Converts UTF-8 byte spans `(start, end)` in `text` into Unicode character spans.
pub(crate) fn byte_spans_to_char(text: &str, spans: &[(usize, usize)]) -> Vec<(usize, usize)> {
    if spans.is_empty() {
        return Vec::new();
    }
    if text.is_ascii() {
        return spans.to_vec();
    }
    let map = byte_chars(text);
    let last = map.len() - 1;
    spans.iter().map(|&(start, end)| (map[start.min(last)], map[end.min(last)])).collect()
}

fn char_places(segment: &Segment) -> Vec<Option<(usize, usize)>> {
    let mut found = Vec::new();
    for (index, piece) in segment.pieces.iter().enumerate() {
        for (offset, _) in piece.text.chars().enumerate() {
            let col = piece.columns.get(offset).copied().flatten();
            found.push(col.map(|c| (piece.line, c)));
        }
        if index + 1 < segment.pieces.len() {
            found.push(None);
        }
    }
    found
}

/// Builds a `Unit` from one prose block, mapping UTF-8 byte offsets to source char places.
fn unit_of(
    block: &ProseBlock,
    doc_chars: &[usize],
    doc_places: &[Option<(usize, usize)>],
    doc_text_chars: &[char],
) -> Unit {
    let chars = byte_chars(&block.text);
    let text_chars: Vec<char> = block.text.chars().collect();
    let char_len = text_chars.len();
    let mut places: Vec<Option<(usize, usize)>> = vec![None; char_len];
    let mut sources: Vec<Option<usize>> = vec![None; char_len];

    for &[at, src, length] in &block.map {
        for step in 0..length {
            let byte = at + step;
            if byte > 0 && byte < chars.len() && chars[byte] == chars[byte - 1] {
                continue;
            }
            let doc_byte = src + step;
            if doc_byte + 1 < doc_chars.len() && byte < chars.len() - 1 {
                let c_idx = chars[byte];
                let d_idx = doc_chars[doc_byte];
                places[c_idx] = doc_places[d_idx];
                sources[c_idx] = Some(d_idx);
            }
        }
    }

    place_code(&text_chars, &mut places, &sources, doc_text_chars, doc_places);
    fill_masks(&text_chars, &mut places);

    let sentences = block
        .sentences
        .iter()
        .map(|&[start, end]| (chars[start.min(chars.len() - 1)], chars[end.min(chars.len() - 1)]))
        .collect();
    let bare = block.scope.strip_suffix(".md").unwrap_or(&block.scope);
    let holds_sentences = matches!(bare, "text" | "text.list" | "text.blockquote");
    Unit::new(holds_sentences, block.text.clone(), places, sentences)
}

fn closing_of(ch: char) -> Option<char> {
    match ch {
        '`' => Some('`'),
        '<' => Some('>'),
        _ => None,
    }
}

fn place_code(
    text_chars: &[char],
    places: &mut [Option<(usize, usize)>],
    sources: &[Option<usize>],
    doc_chars: &[char],
    doc_places: &[Option<(usize, usize)>],
) {
    let mut i = 0usize;
    while i < text_chars.len() {
        if text_chars[i] != '*' {
            i += 1;
            continue;
        }
        let run_start = i;
        while i < text_chars.len() && text_chars[i] == '*' {
            i += 1;
        }
        let count = i - run_start;
        if places[run_start..i].iter().any(Option::is_some) {
            continue;
        }
        let Some(before) = sources[..run_start].iter().rev().flatten().next().copied() else {
            continue;
        };
        let high = sources[i..].iter().flatten().next().copied().unwrap_or(doc_chars.len());
        let mut start = before + 1;
        while start < high && doc_chars[start].is_whitespace() {
            start += 1;
        }
        if !doc_chars[before + 1..start].contains(&'\n') {
            continue;
        }
        let skip = if let Some(opening) = doc_chars.get(start).copied()
            && let Some(close) = closing_of(opening)
        {
            let width = doc_chars[start..high].iter().take_while(|&&c| c == opening).count();
            (1..=width)
                .rev()
                .find(|&s| {
                    start + 2 * s + count <= doc_chars.len()
                        && doc_chars[start + s + count..start + 2 * s + count].iter().all(|&c| c == close)
                })
                .unwrap_or(0)
        } else {
            0
        };
        if start + skip + count > high {
            continue;
        }
        for step in 0..count {
            places[run_start + step] = doc_places[start + skip + step];
        }
    }
}

fn fill_masks(text: &[char], places: &mut [Option<(usize, usize)>]) {
    let mut index = 0usize;
    while index < text.len() {
        if places[index].is_some() || text[index] == '\n' {
            index += 1;
            continue;
        }
        let mut end = index;
        while end < text.len() && places[end].is_none() && text[end] != '\n' {
            end += 1;
        }
        let mut start = index;
        let mut stop = end;
        while start < stop && text[start] == ' ' && start > 0 {
            if let Some(prev) = places[start - 1] {
                places[start] = Some((prev.0, prev.1 + 1));
                start += 1;
            } else {
                break;
            }
        }
        while stop > start && text[stop - 1] == ' ' && stop < text.len() {
            if let Some(following) = places[stop] {
                places[stop - 1] = Some((following.0, following.1.saturating_sub(1)));
                stop -= 1;
            } else {
                break;
            }
        }
        let before = if start > 0 { places[start - 1] } else { None };
        let after = if stop < text.len() { places[stop] } else { None };
        let count = stop - start;
        if count > 0 {
            match (before, after) {
                (Some(b), Some(a)) if b.0 == a.0 => {
                    let gap = a.1.saturating_sub(b.1).saturating_sub(1);
                    let extra = gap.saturating_sub(count) / 2;
                    let first = b.1 + 1 + extra;
                    for step in 0..count {
                        places[start + step] = Some((b.0, first + step));
                    }
                }
                (_, Some(a)) => {
                    for step in 0..count {
                        places[start + step] = Some((a.0, (a.1 + step).saturating_sub(1 + count)));
                    }
                }
                (Some(b), None) => {
                    let first = b.1 + 2;
                    for step in 0..count {
                        places[start + step] = Some((b.0, first + step));
                    }
                }
                (None, None) => {}
            }
        }
        index = end;
    }
}

/// Adds what a prose backend parsed from `segment` to `view`.
pub(crate) fn view_of(segment: &Segment, read: &ProseDoc, view: &mut View) {
    let text = segment.text();
    let doc_chars = byte_chars(&text);
    let text_chars: Vec<char> = text.chars().collect();
    let doc_places = char_places(segment);
    let mut raw = BTreeMap::new();
    for piece in &segment.pieces {
        let first_col = piece.columns.iter().flatten().next().copied().unwrap_or(0);
        raw.insert(piece.line, (piece.text.clone(), first_col));
    }

    let mut units: Vec<Unit> =
        read.blocks.iter().map(|block| unit_of(block, &doc_chars, &doc_places, &text_chars)).collect();
    let raw = Arc::new(raw);
    let first_idx = units.iter().position(Unit::holds_sentences);
    for (idx, unit) in units.iter_mut().enumerate() {
        unit.raw = Arc::clone(&raw);
        if Some(idx) == first_idx {
            unit.tagged = segment.tagged;
            unit.tag_line = segment.tag_line;
        }
    }

    let base = view.units.len();
    for found in &read.lists {
        let lead = found.lead.filter(|&idx| idx < units.len()).map(|idx| base + idx);
        let items: Vec<usize> =
            found.items.iter().copied().filter(|&idx| idx < units.len()).map(|idx| base + idx).collect();
        view.lists.push(ProseList { lead, items });
    }
    view.units.extend(units);

    for &[start, end] in &read.html {
        let first_char = doc_chars[start.min(doc_chars.len() - 1)];
        let last_char = doc_chars[end.min(doc_chars.len() - 1)];
        if let Some(place) = doc_places[first_char..last_char].iter().flatten().next() {
            let slice: String = text_chars[first_char..last_char].iter().collect();
            view.html.insert(place.0, slice);
        }
    }
    for &[start, end] in &read.inline_html {
        let first_char = doc_chars[start.min(doc_chars.len() - 1)];
        let last_char = doc_chars[end.min(doc_chars.len() - 1)];
        if let Some(place) = doc_places[first_char..last_char].iter().flatten().next() {
            let slice: String = text_chars[first_char..last_char].iter().collect();
            view.inline_html.entry(place.0).or_default().push(slice);
        }
    }
}

/// Converts Markdown source lines into a single `Segment`, and an owned line moves into its piece.
pub(crate) fn markdown_segment<S: Into<String>>(lines: impl IntoIterator<Item = S>) -> Segment {
    let pieces = lines
        .into_iter()
        .enumerate()
        .map(|(idx, line)| {
            let text: String = line.into();
            let columns = (0..text.chars().count()).map(Some).collect();
            Piece { line: idx + 1, text, columns }
        })
        .collect();
    Segment { pieces, tagged: false, tag_line: None }
}

/// Splits `text` on line endings without emitting a trailing empty line.
pub(crate) fn splitlines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    let bytes = text.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            lines.push(&text[start..i]);
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 2;
            } else {
                i += 1;
            }
            start = i;
        } else if bytes[i] == b'\n' {
            lines.push(&text[start..i]);
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    if start < bytes.len() {
        lines.push(&text[start..]);
    }
    lines
}

pub(crate) fn sentence_words(text: &str) -> usize {
    static WORD_RE: OnceLock<Regex> = OnceLock::new();
    let re = WORD_RE.get_or_init(|| crate::compile_regex(r"[\p{L}\p{N}_*]"));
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

    #[test]
    fn char_of_byte_maps_the_start_of_each_character() {
        let ascii = Unit::new(true, "abc".to_string(), Vec::new(), Vec::new());
        assert_eq!((0..=3).map(|byte| ascii.char_of_byte(byte)).collect::<Vec<_>>(), [0, 1, 2, 3]);
        let text = "aé€b";
        let unit = Unit::new(true, text.to_string(), Vec::new(), Vec::new());
        let starts: Vec<(usize, usize)> =
            text.char_indices().map(|(byte, _)| (byte, unit.char_of_byte(byte))).collect();
        assert_eq!(starts, [(0, 0), (1, 1), (3, 2), (6, 3)]);
        assert_eq!(unit.char_of_byte(text.len()), 4);
    }

    fn unit_on(line: usize, text: &str) -> Unit {
        let places = text.chars().enumerate().map(|(column, _)| Some((line, column))).collect();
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
