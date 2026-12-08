// SPDX-License-Identifier: MIT
//! The prose segments, the units, and the mapping of bytes to source columns for parsed prose blocks live here.

use std::collections::{BTreeMap, HashSet};
use std::io;
use std::num::NonZeroU32;
use std::sync::{Arc, LazyLock};

use regex::Regex;

use crate::error::{Error, Result};

/// A piece is one line of a document that a format reads, with the 0-based byte offset in the source line of each byte.
/// Every byte of a character holds the offset of that character, so `columns.len() == text.len()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Piece {
    pub(crate) line: usize,
    pub(crate) text: String,
    pub(crate) columns: Vec<Option<u32>>,
}

/// This enum tells how a project tag begins a segment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tag {
    #[default]
    None,
    /// A paragraph tag begins the segment, and prose follows it on its line.
    Paragraph,
    /// A paragraph tag begins the segment, and its line, which the field gives, holds no prose.
    Header(usize),
}

impl Tag {
    pub(crate) fn is_tagged(self) -> bool {
        self != Self::None
    }
}

/// A segment is a run of lines that Tersely reads as one Markdown document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Segment {
    pub(crate) pieces: Vec<Piece>,
    pub(crate) tag: Tag,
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

/// Returns `value` as the `u32` of a place, which `ensure_placeable` has checked for the text of the place.
pub(crate) fn narrow(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

pub(crate) fn widen(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// Checks that a text of `len` bytes fits the `u32` of a place, for each line number and each byte offset.
/// A text that does not fit is an error that names `path`.
pub(crate) fn ensure_placeable(path: &str, len: usize) -> Result<()> {
    if u32::try_from(len).is_ok() {
        Ok(())
    } else {
        Err(Error::io(path, io::Error::new(io::ErrorKind::InvalidData, "file is larger than 4 GiB")))
    }
}

/// A source place holds the 1-based line and the byte offset in that line.
/// The line is never 0, so an `Option<Place>` takes 8 bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Place {
    pub(crate) line: NonZeroU32,
    pub(crate) offset: u32,
}

impl Place {
    pub(crate) fn new(line: NonZeroU32, offset: u32) -> Self {
        Self { line, offset }
    }

    /// Builds a place on a line that a test names, where 0 means the first line.
    #[cfg(test)]
    pub(crate) fn on(line: u32, offset: u32) -> Self {
        Self { line: NonZeroU32::new(line).unwrap_or(NonZeroU32::MIN), offset }
    }

    pub(crate) fn line(self) -> usize {
        widen(self.line.get())
    }

    pub(crate) fn offset(self) -> usize {
        widen(self.offset)
    }
}

/// A span is a range of a text, from `start` to `end`.
/// The bounds are byte offsets of the text of a unit, unless the type says otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Span<T = usize> {
    pub(crate) start: T,
    pub(crate) end: T,
}

impl<T> Span<T> {
    pub(crate) fn new(start: T, end: T) -> Self {
        Self { start, end }
    }
}

/// A raw line is one source line of a unit, with the byte offset in the line where its text starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RawLine {
    pub(crate) text: String,
    pub(crate) first_offset: usize,
}

/// A line span is the part of one source line that a unit covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LineSpan {
    pub(crate) line: usize,
    /// This field is the byte offset in `line` of the first character of the unit on it.
    pub(crate) first: usize,
    /// This field is the byte offset in `line` after the last character of the unit on it.
    pub(crate) end: usize,
}

/// These are the closing marks that can follow the stop of a sentence.
const CLOSERS: &str = r#"["')\]`*_]*"#;

static SENTENCE_STOP_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(&format!(r"[.!?:]{CLOSERS}\z")));

static LINE_STOP_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(&format!(r"[.!?]{CLOSERS}\z")));

static URL_END_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"<?[a-z][a-z0-9+.-]*://\S+\z"));

/// Returns the lines that `places` cover, in order of line number, from one pass over `text`.
fn line_table(text: &str, places: &[Option<Place>]) -> Vec<LineSpan> {
    let mut table: Vec<LineSpan> = Vec::new();
    for (at, place) in places.iter().enumerate() {
        let Some(place) = place else {
            continue;
        };
        let end = if text.is_char_boundary(at) {
            text.get(at..).and_then(|rest| rest.chars().next()).map(|ch| place.offset() + ch.len_utf8())
        } else {
            None
        };
        // The bytes of one line come one after another, so a check of the last line skips the binary search for them.
        let index = match table.last() {
            Some(last) if last.line == place.line() => table.len() - 1,
            _ => match table.binary_search_by_key(&place.line(), |span| span.line) {
                Ok(index) => index,
                Err(index) => {
                    table.insert(index, LineSpan { line: place.line(), first: place.offset(), end: 0 });
                    index
                }
            },
        };
        let span = &mut table[index];
        span.first = span.first.min(place.offset());
        span.end = span.end.max(end.unwrap_or(0));
    }
    table
}

/// The kind of block that a unit of prose comes from, which decides the rules that read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Scope {
    Paragraph,
    /// A heading, with its level from 1 to 6.
    Heading(u8),
    ListItem,
    Quote,
    TableHeader,
    TableCell,
    AltText,
    FrontMatter,
}

/// A unit is a block of prose that a format reads, with source places and sentence byte spans.
///
/// `places` holds one place for each byte of `text`, and every byte of a character holds the place of that character.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Unit {
    pub(crate) scope: Scope,
    pub(crate) text: String,
    places: Vec<Option<Place>>,
    lines: Vec<LineSpan>,
    pub(crate) sentences: Vec<Span>,
    pub(crate) raw: Arc<BTreeMap<usize, RawLine>>,
    pub(crate) tag: Tag,
}

impl Unit {
    /// Builds a unit of the block kind `scope`.
    pub(crate) fn new(scope: Scope, text: String, places: Vec<Option<Place>>, sentences: Vec<Span>) -> Self {
        let lines = line_table(&text, &places);
        Self { scope, text, places, lines, sentences, raw: Arc::new(BTreeMap::new()), tag: Tag::None }
    }

    /// Reports whether this block holds sentences: a paragraph, a list item or a quote.
    pub(crate) fn holds_sentences(&self) -> bool {
        matches!(self.scope, Scope::Paragraph | Scope::ListItem | Scope::Quote)
    }

    /// Returns the source place of each byte of `self.text`.
    pub(crate) fn places(&self) -> &[Option<Place>] {
        &self.places
    }

    /// Returns the width of the character that starts at the byte `at` of `self.text`.
    fn width_at(&self, at: usize) -> usize {
        self.text.get(at..).and_then(|rest| rest.chars().next()).map_or(1, char::len_utf8)
    }

    /// Returns the place after the character at the byte `last`, which has a place.
    fn after(&self, last: usize) -> Option<Place> {
        let place = self.places[last]?;
        Some(Place::new(place.line, place.offset + narrow(self.width_at(self.text.floor_char_boundary(last)))))
    }

    /// Returns the source place of the character at byte `index` of `self.text`.
    /// A character without a place takes the place of the next character that has one.
    /// The end of the unit takes the offset after the last placed character.
    /// A unit without a place has no place for any character.
    pub(crate) fn place(&self, index: usize) -> Option<Place> {
        if index < self.places.len()
            && let Some(place) = self.places[index..].iter().flatten().next().copied()
        {
            return Some(place);
        }
        self.after(self.places.iter().rposition(Option::is_some)?)
    }

    /// Returns the source place after the last placed character before byte `index`.
    pub(crate) fn end_place(&self, index: usize) -> Option<Place> {
        let stop = index.min(self.places.len());
        if let Some(last) = self.places[..stop].iter().rposition(Option::is_some) {
            return self.after(last);
        }
        self.place(index)
    }

    /// Returns the lines that this unit covers, in order of line number.
    pub(crate) fn lines(&self) -> &[LineSpan] {
        &self.lines
    }

    /// Returns the 1-based source line numbers that this unit covers, in order.
    pub(crate) fn line_numbers(&self) -> impl ExactSizeIterator<Item = usize> + '_ {
        self.lines.iter().map(|span| span.line)
    }

    /// Returns the largest source line number of this unit, or 0 when no character has a place.
    pub(crate) fn last_line(&self) -> usize {
        self.lines.last().map_or(0, |span| span.line)
    }

    /// Returns the smallest source line number of this unit, or 0 when no character has a place.
    pub(crate) fn first_line(&self) -> usize {
        self.lines.first().map_or(0, |span| span.line)
    }

    fn span_of(&self, line: usize) -> Option<&LineSpan> {
        self.lines.binary_search_by_key(&line, |span| span.line).ok().map(|index| &self.lines[index])
    }

    /// Returns the byte offset in `line` of the first character of this unit on `line`.
    pub(crate) fn first_offset(&self, line: usize) -> usize {
        self.span_of(line).map_or(0, |span| span.first)
    }

    /// Returns the byte offset in `line` after the last character of this unit on `line`.
    pub(crate) fn end_offset(&self, line: usize) -> usize {
        self.span_of(line).map_or(0, |span| span.end)
    }

    /// Reports whether this unit ends with a sentence stop or a URL in its last source line `last_line`.
    pub(crate) fn ends_with_stop(&self, last_line: usize) -> bool {
        if SENTENCE_STOP_RE.is_match(self.text.trim_end()) {
            return true;
        }
        let raw = self.raw.get(&last_line).map_or("", |line| line.text.as_str());
        URL_END_RE.is_match(raw.trim_end())
    }

    /// Returns the source lines of this unit whose text ends with a sentence stop.
    pub(crate) fn lines_ending_with_stop(&self) -> HashSet<usize> {
        // The places of a unit follow its source lines in order, so the characters of a line are next to each other.
        let mut texts: Vec<(usize, String)> = Vec::new();
        for (at, ch) in self.text.char_indices() {
            if let Some(place) = self.places[at] {
                match texts.last_mut() {
                    Some((line, text)) if *line == place.line() => text.push(ch),
                    _ => texts.push((place.line(), ch.to_string())),
                }
            }
        }
        texts.into_iter().filter(|(_, text)| LINE_STOP_RE.is_match(text.trim_end())).map(|(line, _)| line).collect()
    }

    /// Returns the places of the start and of the end of each sentence that has them.
    pub(crate) fn sentence_spans(&self) -> Vec<Span<Place>> {
        self.sentences
            .iter()
            .filter_map(|span| Some(Span::new(self.place(span.start)?, self.end_place(span.end)?)))
            .collect()
    }
}

/// This struct holds the blocks of one list, as indices into `View::units`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ProseList {
    pub(crate) lead: Option<usize>,
    pub(crate) items: Vec<usize>,
}

/// A view is the prose of a file as its format reads it.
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
pub(crate) fn places_of(text: &str, first: usize) -> Vec<Option<u32>> {
    let mut found = Vec::with_capacity(text.len());
    for (at, ch) in text.char_indices() {
        found.extend(std::iter::repeat_n(Some(narrow(first + at)), ch.len_utf8()));
    }
    found
}

/// Converts Markdown source lines into a single `Segment`, and an owned line moves into its piece.
///
/// The reader of Markdown ends a line at a lone `\r`, so each lone `\r` becomes a space, which keeps the columns.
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
    Segment { pieces, tag: Tag::None }
}

pub(crate) fn sentence_words(text: &str) -> usize {
    static WORD_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"[\p{L}\p{N}_*]"));
    let re = &*WORD_RE;
    text.split_whitespace()
        .filter(|word| {
            // An ASCII word needs no Unicode regex, so a scan of its bytes is enough.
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

    fn unit_on(line: u32, text: &str) -> Unit {
        let places =
            places_of(text, 0).into_iter().map(|column| column.map(|column| Place::on(line, column))).collect();
        Unit::new(Scope::Paragraph, text.to_string(), places, Vec::new())
    }

    #[test]
    fn an_optional_place_takes_8_bytes() {
        assert_eq!(size_of::<Option<Place>>(), 8);
    }

    #[test]
    fn a_text_that_does_not_fit_the_places_is_an_error_that_names_the_path() {
        assert!(ensure_placeable("a.md", 0).is_ok());
        assert!(ensure_placeable("a.md", widen(u32::MAX)).is_ok());
        let too_long = widen(u32::MAX).checked_add(1);
        if let Some(len) = too_long {
            let err = ensure_placeable("dir/a.md", len).err().map(|err| err.to_string());
            assert_eq!(err.as_deref(), Some("dir/a.md: file is larger than 4 GiB"));
        }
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

    #[test]
    fn the_line_table_gives_the_offsets_of_each_line_of_a_unit() {
        let text = "a\u{e9}b\nc d";
        let mut places: Vec<Option<Place>> = vec![None; text.len()];
        // `a` and `\u{e9}` (two bytes) are on line 3 from offset 4, `b` is on line 3, and `c d` is on line 5.
        places[0] = Some(Place::on(3, 4));
        places[1..3].fill(Some(Place::on(3, 5)));
        places[3] = Some(Place::on(3, 7));
        places[5..].fill(Some(Place::on(5, 2)));
        places[6] = Some(Place::on(5, 3));
        places[7] = Some(Place::on(5, 4));
        let unit = Unit::new(Scope::Paragraph, text.to_string(), places, vec![Span::new(0, text.len())]);
        assert_eq!(unit.line_numbers().collect::<Vec<_>>(), [3, 5]);
        assert_eq!((unit.first_line(), unit.last_line()), (3, 5));
        assert_eq!((unit.first_offset(3), unit.end_offset(3)), (4, 8));
        assert_eq!((unit.first_offset(5), unit.end_offset(5)), (2, 5));
        assert_eq!((unit.first_offset(4), unit.end_offset(4)), (0, 0));
        assert_eq!(unit.place(4), Some(Place::on(5, 2)));
        assert_eq!(unit.end_place(text.len()), Some(Place::on(5, 5)));
    }

    #[test]
    fn a_unit_without_places_has_no_place_and_no_line() {
        let unit = Unit::new(Scope::Paragraph, "Text.".to_string(), vec![None; 5], vec![Span::new(0, 5)]);
        assert_eq!(unit.place(0), None);
        assert_eq!(unit.end_place(5), None);
        assert_eq!(unit.line_numbers().count(), 0);
        assert_eq!((unit.first_line(), unit.last_line(), unit.first_offset(1)), (0, 0, 0));
    }
}
