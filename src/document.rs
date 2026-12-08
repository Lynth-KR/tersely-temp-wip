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

/// Returns the source places of `text` for a first character at the byte `first` of its line, one for each byte.
/// Every byte of a character holds the offset of that character.
pub(crate) fn places_of(text: &str, first: usize) -> Vec<Option<usize>> {
    let mut found = Vec::with_capacity(text.len());
    for (at, ch) in text.char_indices() {
        found.extend(std::iter::repeat_n(Some(first + at), ch.len_utf8()));
    }
    found
}

/// Returns the source place of each byte of the text of `segment`, with no place for a line feed between two pieces.
fn doc_places_of(segment: &Segment) -> Vec<Option<(usize, usize)>> {
    let mut found = Vec::new();
    for (index, piece) in segment.pieces.iter().enumerate() {
        for offset in 0..piece.text.len() {
            let col = piece.columns.get(offset).copied().flatten();
            found.push(col.map(|c| (piece.line, c)));
        }
        if index + 1 < segment.pieces.len() {
            found.push(None);
        }
    }
    found
}

/// Builds a `Unit` from one prose block, taking the source places of its bytes from `doc_places`.
///
/// Vale gives each position as a byte offset in the text of the block or in the document, so no offset changes unit.
fn unit_of(block: &ProseBlock, doc_text: &str, doc_places: &[Option<(usize, usize)>]) -> Unit {
    let len = block.text.len();
    let mut places: Vec<Option<(usize, usize)>> = vec![None; len];
    let mut sources: Vec<Option<usize>> = vec![None; len];

    for &[at, src, length] in &block.map {
        for step in 0..length {
            let (byte, doc_byte) = (at + step, src + step);
            if byte < len && doc_byte < doc_places.len() {
                places[byte] = doc_places[doc_byte];
                sources[byte] = Some(doc_byte);
            }
        }
    }

    place_code(&block.text, &mut places, &sources, doc_text, doc_places);
    fill_masks(&block.text, &mut places);

    let sentences = block.sentences.iter().map(|&[start, end]| (start.min(len), end.min(len))).collect();
    let bare = block.scope.strip_suffix(".md").unwrap_or(&block.scope);
    let holds_sentences = matches!(bare, "text" | "text.list" | "text.blockquote");
    Unit::new(holds_sentences, block.text.clone(), places, sentences)
}

fn closing_of(ch: u8) -> Option<u8> {
    match ch {
        b'`' => Some(b'`'),
        b'<' => Some(b'>'),
        _ => None,
    }
}

fn place_code(
    text: &str,
    places: &mut [Option<(usize, usize)>],
    sources: &[Option<usize>],
    doc_text: &str,
    doc_places: &[Option<(usize, usize)>],
) {
    let bytes = text.as_bytes();
    let doc = doc_text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'*' {
            i += 1;
            continue;
        }
        let run_start = i;
        while i < bytes.len() && bytes[i] == b'*' {
            i += 1;
        }
        let count = i - run_start;
        if places[run_start..i].iter().any(Option::is_some) {
            continue;
        }
        let Some(before) = sources[..run_start].iter().rev().flatten().next().copied() else {
            continue;
        };
        let high = sources[i..].iter().flatten().next().copied().unwrap_or(doc.len());
        let mut start = before + 1;
        while start < high
            && let Some(ch) = doc_text.get(start..).and_then(|rest| rest.chars().next())
            && ch.is_whitespace()
        {
            start += ch.len_utf8();
        }
        if !doc[before + 1..start].contains(&b'\n') {
            continue;
        }
        let skip = if let Some(opening) = doc.get(start).copied()
            && let Some(close) = closing_of(opening)
        {
            let width = doc[start..high].iter().take_while(|&&c| c == opening).count();
            (1..=width)
                .rev()
                .find(|&s| {
                    start + 2 * s + count <= doc.len()
                        && doc[start + s + count..start + 2 * s + count].iter().all(|&c| c == close)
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

/// Gives a place to the bytes of `text` that have none, such as the mask of inline code.
/// A masked character takes one column after the place before it, and every byte of a character holds its place.
fn fill_masks(text: &str, places: &mut [Option<(usize, usize)>]) {
    let bytes = text.as_bytes();
    let width_before = |at: usize| text.get(..at).and_then(|head| head.chars().next_back()).map_or(1, char::len_utf8);
    let mut index = 0usize;
    while index < bytes.len() {
        if places[index].is_some() || bytes[index] == b'\n' {
            index += 1;
            continue;
        }
        let mut end = index;
        while end < bytes.len() && places[end].is_none() && bytes[end] != b'\n' {
            end += 1;
        }
        let mut start = index;
        let mut stop = end;
        while start < stop && bytes[start] == b' ' && start > 0 {
            if let Some(prev) = places[start - 1] {
                places[start] = Some((prev.0, prev.1 + width_before(start)));
                start += 1;
            } else {
                break;
            }
        }
        while stop > start && bytes[stop - 1] == b' ' && stop < bytes.len() {
            if let Some(following) = places[stop] {
                places[stop - 1] = Some((following.0, following.1.saturating_sub(1)));
                stop -= 1;
            } else {
                break;
            }
        }
        let before = if start > 0 { places[start - 1] } else { None };
        let after = if stop < bytes.len() { places[stop] } else { None };
        let masked = text.get(start..stop).unwrap_or_default();
        let count = masked.chars().count();
        if count > 0 {
            // Each masked character takes one column, whatever its width.
            let spread = |places: &mut [Option<(usize, usize)>], line: usize, offset: &dyn Fn(usize) -> usize| {
                for (step, (at, ch)) in masked.char_indices().enumerate() {
                    places[start + at..start + at + ch.len_utf8()].fill(Some((line, offset(step))));
                }
            };
            match (before, after) {
                (Some(b), Some(a)) if b.0 == a.0 => {
                    let after_before = b.1 + width_before(start);
                    let gap = a.1.saturating_sub(after_before);
                    let first = after_before + gap.saturating_sub(count) / 2;
                    spread(places, b.0, &|step| first + step);
                }
                (_, Some(a)) => spread(places, a.0, &|step| (a.1 + step).saturating_sub(1 + count)),
                (Some(b), None) => {
                    let first = b.1 + width_before(start) + 1;
                    spread(places, b.0, &|step| first + step);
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
    let doc_places = doc_places_of(segment);
    let mut raw = BTreeMap::new();
    for piece in &segment.pieces {
        let first_col = piece.columns.iter().flatten().next().copied().unwrap_or(0);
        raw.insert(piece.line, (piece.text.clone(), first_col));
    }

    let mut units: Vec<Unit> = read.blocks.iter().map(|block| unit_of(block, &text, &doc_places)).collect();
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

    let html_of = |start: usize, end: usize| {
        let first = text.floor_char_boundary(start);
        let last = text.floor_char_boundary(end).max(first);
        let line = doc_places[first..last].iter().flatten().next()?.0;
        Some((line, text[first..last].to_string()))
    };
    for &[start, end] in &read.html {
        if let Some((line, slice)) = html_of(start, end) {
            view.html.insert(line, slice);
        }
    }
    for &[start, end] in &read.inline_html {
        if let Some((line, slice)) = html_of(start, end) {
            view.inline_html.entry(line).or_default().push(slice);
        }
    }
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

    #[test]
    fn a_unit_holds_one_place_for_each_byte_of_a_non_ascii_text() {
        let segment = markdown_segment(["\u{e9}\u{20ac} caf\u{e9} `\u{1f600}` end."]);
        let text = segment.text();
        let block = ProseBlock {
            scope: "text".to_string(),
            text: text.clone(),
            map: vec![[0, 0, text.len()]],
            sentences: vec![[0, text.len()]],
        };
        let read = ProseDoc { blocks: vec![block], ..ProseDoc::default() };
        let mut view = View::default();
        view_of(&segment, &read, &mut view);
        let unit = &view.units[0];
        assert_eq!(unit.places.len(), unit.text.len());
        assert_eq!(unit.sentences, [(0, text.len())]);
        for (at, ch) in unit.text.char_indices() {
            let bytes = &unit.places[at..at + ch.len_utf8()];
            assert!(bytes.iter().all(|place| *place == bytes[0]), "{ch:?}: {bytes:?}");
        }
        let end = text.find("end").unwrap_or_default();
        assert_eq!(unit.place(end), (1, end));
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
