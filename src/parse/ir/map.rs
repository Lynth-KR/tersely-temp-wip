// SPDX-License-Identifier: MIT
//! This module defines the units of prose that the rules read and the source place of each of their bytes.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ops::Range;
use std::sync::{Arc, LazyLock};

use regex::Regex;

use crate::text::position::{ByteInLine, ByteOffset, LineNumber};

use super::blocks::{BlockLead, CodeMark, Syntax};

/// This marker type names the text of a `Unit` for `ByteOffset<UnitBytes>`.
pub(crate) struct UnitBytes;

/// This enum states whether a tag or a directive of another tool begins a segment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tag {
    #[default]
    None,
    AtStart,
}

impl Tag {
    #[must_use]
    pub(crate) fn is_tagged(self) -> bool {
        self != Self::None
    }
}

/// A source place contains the 1-based line number and the byte offset in that line.
/// `LineNumber` is never 0, so an `Option<Place>` occupies 8 bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Place {
    pub(crate) line: LineNumber,
    pub(crate) offset: ByteInLine,
}

impl Place {
    #[must_use]
    pub(crate) fn new(line: LineNumber, offset: ByteInLine) -> Self {
        Self { line, offset }
    }

    /// Builds a place from a 1-based line number and a byte offset in tests.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn on(line: usize, offset: usize) -> Self {
        Self { line: LineNumber::new(line), offset: ByteInLine::new(offset) }
    }
}

/// A span is a range of a text, from `start` to `end`.
/// The bounds are byte offsets into `Unit::text`, unless the type specifies otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Span<T = ByteOffset<UnitBytes>> {
    pub(crate) start: T,
    pub(crate) end: T,
}

impl<T> Span<T> {
    pub(crate) fn new(start: T, end: T) -> Self {
        Self { start, end }
    }
}

impl<T> Span<ByteOffset<T>> {
    /// Builds a byte span from raw `usize` bounds at a boundary with another crate or string slice.
    #[must_use]
    pub(crate) const fn from_bytes(start: usize, end: usize) -> Self {
        Self { start: ByteOffset::new(start), end: ByteOffset::new(end) }
    }

    #[must_use]
    pub(crate) const fn byte_range(self) -> Range<usize> {
        self.start.get()..self.end.get()
    }
}

/// A raw line is the source text of one line that contains prose.
/// In a comment, it is the uncommented text of the line without a head of a tag.
/// It retains the blanks at its end, because they can replace an ignored token.
/// In a document, it is the whole line.
/// For the reason of a directive, it is the rest of the line from the start of the reason.
/// The markers of a list or a block quote are part of it, and `Unit::content_of_line` returns the text after them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RawLine {
    pub(crate) text: String,
    /// This is the byte offset in the source line where `text` starts.
    pub(crate) start: ByteInLine,
}

/// This struct is the source text of one line of a unit after what leads the line, such as the marker of a list item.
/// The layout rules measure it.
/// It retains the markup that the unit omits, such as the marks of emphasis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LineContent<'a> {
    pub(crate) text: &'a str,
    /// This is the byte offset in the source line where `text` starts.
    pub(crate) start: ByteInLine,
}

/// A line span is the part of one source line that a unit covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LineSpan {
    pub(crate) line_number: LineNumber,
    pub(crate) start: ByteInLine,
    /// This field is the byte offset in the line after the last character of the unit on it.
    /// It adds the width of that character in the unit to the place of the character.
    /// So a decoded character reference or a masked character outside ASCII ends before the end of its source.
    pub(crate) end: ByteInLine,
}

/// These are the closing marks that can follow the stop of a sentence.
const CLOSERS: &str = r#"["')\]`*_]*"#;

static SENTENCE_STOP_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(&format!(r"[.!?:]{CLOSERS}\z")));

// `ambiguous-sentence-boundary` accepts a break after a line that ends with one of these stops.
// Unlike `SENTENCE_STOP_RE`, the set excludes `:`, because a sentence can continue after a colon.
// With `:` in the set, the rule misses the sentences that continue after a colon on the next line.
// The comments of 85 open-source projects contain 2,533 candidate pairs of that form.
// A sample of 15 such pairs contains 7 such sentences.
// A label of a section of a Python docstring, such as `Args:`, never reaches this set.
// The reader of docstrings drops it, and without a style a docstring is not a comment.
static LINE_STOP_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(&format!(r"[.!?]{CLOSERS}\z")));

/// Reports whether `text` ends with a stop of `LINE_STOP_RE`.
pub(crate) fn ends_with_line_stop(text: &str) -> bool {
    LINE_STOP_RE.is_match(text.trim_end())
}

static URL_END_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"<?[a-z][a-z0-9+.-]*://\S+\z"));

/// Returns the lines that `places` cover, in order of line number, from one pass over `text`.
fn line_table(text: &str, places: &[Option<Place>]) -> Vec<LineSpan> {
    let mut table: Vec<LineSpan> = Vec::new();
    for (byte_index, place) in places.iter().enumerate() {
        let Some(place) = place else {
            continue;
        };
        let char_end = if text.is_char_boundary(byte_index) {
            text.get(byte_index..).and_then(|rest| rest.chars().next()).map(|ch| place.offset + ch.len_utf8())
        } else {
            None
        };
        // The bytes of one line are consecutive, so a check of the last line skips the binary search for them.
        let index = match table.last() {
            Some(last) if last.line_number == place.line => table.len() - 1,
            _ => match table.binary_search_by_key(&place.line, |span| span.line_number) {
                Ok(index) => index,
                Err(index) => {
                    table.insert(
                        index,
                        LineSpan { line_number: place.line, start: place.offset, end: ByteInLine::ZERO },
                    );
                    index
                }
            },
        };
        let span = &mut table[index];
        span.start = span.start.min(place.offset);
        span.end = span.end.max(char_end.unwrap_or(ByteInLine::ZERO));
    }
    table
}

/// A scope is the kind of block that a unit of prose originates from, and it decides the rules that read the unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Scope {
    Paragraph,
    /// This variant is a heading, and its field is the level of the heading, from 1 to 6.
    Heading(u8),
    ListItem,
    BlockQuote,
    AltText,
    FrontMatter,
}

/// A unit is a block of prose that a format reads, or a part of one, with source places and sentence byte spans.
///
/// `places` contains one place per byte of `text`, and every byte of a character has the place of that character.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Unit {
    pub(crate) scope: Scope,
    pub(crate) text: String,
    places: Vec<Option<Place>>,
    lines: Vec<LineSpan>,
    pub(crate) sentences: Vec<Span>,
    pub(crate) raw_lines: Arc<BTreeMap<LineNumber, RawLine>>,
    pub(crate) lead: Arc<BlockLead>,
    pub(crate) tag: Tag,
    /// This is the syntax that the parser of the block of the unit read.
    pub(crate) syntax: Syntax,
    /// This is how the text of the unit marks code, or `None` if its syntax has no such mark.
    /// A rule calls `code_mark_at`, because a part of the text can be literal.
    pub(super) code_mark: Option<CodeMark>,
    /// These are the ordered ranges of `text` that the format accepts as written, so no markup can occur in them.
    pub(super) literal_ranges: Vec<Range<usize>>,
    /// This is true for a unit that is the reason of a directive of Tersely, which stays on the line of its directive.
    pub(crate) is_directive_reason: bool,
}

impl Unit {
    #[must_use]
    pub(crate) fn new(scope: Scope, text: String, places: Vec<Option<Place>>, sentences: Vec<Span>) -> Self {
        let lines = line_table(&text, &places);
        Self {
            scope,
            text,
            places,
            lines,
            sentences,
            raw_lines: Arc::new(BTreeMap::new()),
            lead: Arc::default(),
            tag: Tag::None,
            syntax: Syntax::Other,
            code_mark: None,
            literal_ranges: Vec::new(),
            is_directive_reason: false,
        }
    }

    /// Returns this unit of a text of one line as the reason on `line_number`, where the reason text starts at `start`.
    #[must_use]
    pub(crate) fn reason_at(&self, line_number: LineNumber, start: ByteInLine) -> Self {
        let places = self
            .places
            .iter()
            .map(|place| place.map(|place| Place::new(line_number, place.offset + start.get())))
            .collect();
        let mut relocated = Self::new(self.scope, self.text.clone(), places, self.sentences.clone());
        relocated.syntax = self.syntax;
        relocated.code_mark = self.code_mark;
        relocated.literal_ranges.clone_from(&self.literal_ranges);
        relocated.is_directive_reason = true;
        relocated
    }

    /// Reports whether the scope of this unit contains sentences: a paragraph, a list item or a block quote.
    /// It reads only the scope, so it is true before the sentences of the unit are split.
    #[must_use]
    pub(crate) fn has_sentence_scope(&self) -> bool {
        matches!(self.scope, Scope::Paragraph | Scope::ListItem | Scope::BlockQuote)
    }

    /// Returns the source place of each byte of `self.text`.
    #[must_use]
    pub(crate) fn places(&self) -> &[Option<Place>] {
        &self.places
    }

    /// Returns the width of the character that starts at byte `offset` of `self.text`.
    fn char_width_at(&self, offset: usize) -> usize {
        self.text.get(offset..).and_then(|rest| rest.chars().next()).map_or(1, char::len_utf8)
    }

    /// Returns the place after the character at byte `last_index`, which has a place.
    fn place_after(&self, last_index: usize) -> Option<Place> {
        let place = self.places[last_index]?;
        let width = self.char_width_at(self.text.floor_char_boundary(last_index));
        Some(Place::new(place.line, place.offset + width))
    }

    /// Returns how the text at `offset` marks code, or `None` if the format has no mark there.
    pub(crate) fn code_mark_at(&self, offset: ByteOffset<UnitBytes>) -> Option<CodeMark> {
        let is_literal = self.literal_ranges.iter().any(|range| range.contains(&offset.get()));
        self.code_mark.filter(|_| !is_literal)
    }

    /// Returns the source place of the character at `offset` in `self.text`.
    /// A character without a place receives the place of the next character that has one.
    /// The end of the unit receives the offset after the last placed character.
    /// A unit without a place has no place for any character.
    pub(crate) fn place(&self, offset: ByteOffset<UnitBytes>) -> Option<Place> {
        let index = offset.get();
        if index < self.places.len()
            && let Some(place) = self.places[index..].iter().flatten().next().copied()
        {
            return Some(place);
        }
        self.place_after(self.places.iter().rposition(Option::is_some)?)
    }

    /// Returns the source place after the last placed character before `offset`.
    /// Without such a character, it returns `place(offset)`.
    pub(crate) fn end_place(&self, offset: ByteOffset<UnitBytes>) -> Option<Place> {
        let stop = offset.get().min(self.places.len());
        if let Some(last_index) = self.places[..stop].iter().rposition(Option::is_some) {
            return self.place_after(last_index);
        }
        self.place(offset)
    }

    /// Returns the text of `source_lines` from the first to the last character of `range` in `self.text`.
    /// A line feed separates two lines, and the comment syntax between them is absent.
    /// A message shows this text, because `self.text` has masks in place of code and of ignored tokens.
    /// If the source has no such text, the result is the text of `range` in `self.text`.
    #[must_use]
    pub(crate) fn source_text(&self, range: Range<usize>, source_lines: &[String]) -> String {
        let mut line_ranges: Vec<(LineNumber, Range<ByteInLine>)> = Vec::new();
        for (offset, ch) in self.text[range.clone()].char_indices() {
            let Some(place) = self.places[range.start + offset] else {
                continue;
            };
            let char_end = place.offset + ch.len_utf8();
            match line_ranges.last_mut() {
                Some((number, line_range)) if *number == place.line => line_range.end = char_end,
                _ => line_ranges.push((place.line, place.offset..char_end)),
            }
        }
        // Markup next to a line break and an ignored token before the break have no character in `self.text`.
        let last_index = line_ranges.len().saturating_sub(1);
        for (index, (number, line_range)) in line_ranges.iter_mut().enumerate() {
            if let Some(content) = self.content_of_line(*number) {
                if index > 0 {
                    line_range.start = line_range.start.min(content.start);
                }
                if index < last_index {
                    line_range.end = line_range.end.max(content.start + content.text.len());
                }
            }
        }
        let source_parts: Option<Vec<&str>> = line_ranges
            .iter()
            .map(|(number, line_range)| {
                let line = source_lines.get(number.index())?;
                // A mask of one byte replaces a character of several bytes, so the range can end inside the character.
                line.get(line_range.start.get()..line.ceil_char_boundary(line_range.end.get()))
            })
            .collect();
        source_parts
            .filter(|parts| !parts.is_empty())
            .map_or_else(|| self.text[range].to_string(), |parts| parts.join("\n"))
    }

    /// Returns the lines that this unit covers, in order of line number.
    #[must_use]
    pub(crate) fn lines(&self) -> &[LineSpan] {
        &self.lines
    }

    /// Returns the 1-based source line numbers that this unit covers, in order.
    pub(crate) fn line_numbers(&self) -> impl ExactSizeIterator<Item = LineNumber> + '_ {
        self.lines.iter().map(|span| span.line_number)
    }

    /// Returns the largest source line number of this unit, or `None` when no character has a place.
    #[must_use]
    pub(crate) fn last_line(&self) -> Option<LineNumber> {
        self.lines.last().map(|span| span.line_number)
    }

    /// Returns the smallest source line number of this unit, or `None` when no character has a place.
    #[must_use]
    pub(crate) fn first_line(&self) -> Option<LineNumber> {
        self.lines.first().map(|span| span.line_number)
    }

    /// Returns where the content of the line `line_number` starts, or `None` for a line without a raw line.
    /// The head of a tag of the project can follow the start of the block on the line, so the later of the two applies.
    #[must_use]
    pub(crate) fn content_start_of_line(&self, line_number: LineNumber) -> Option<ByteInLine> {
        let raw_start = self.raw_lines.get(&line_number)?.start;
        Some(self.lead.content_starts.get(&line_number).map_or(raw_start, |&start| start.max(raw_start)))
    }

    /// Returns the content of the line `line_number`, or `None` for a line without a raw line.
    /// The text has masks in place of the ignored tokens.
    /// So a rule that measures the text of the author reads the source line.
    #[must_use]
    pub(crate) fn content_of_line(&self, line_number: LineNumber) -> Option<LineContent<'_>> {
        let start = self.content_start_of_line(line_number)?;
        let raw_line = &self.raw_lines[&line_number];
        Some(LineContent { text: raw_line.text.get(start - raw_line.start..).unwrap_or_default(), start })
    }

    /// Reports whether a head, such as `@param x` or a tag of the project, precedes this unit on its first line.
    #[must_use]
    pub(crate) fn follows_head(&self) -> bool {
        self.tag.is_tagged()
            || self.lead.content_starts.keys().next().copied() == self.first_line()
                && self.first_line().and_then(|line_number| self.raw_lines.get(&line_number)).is_some_and(|raw_line| {
                    let text_before = raw_line.text.get(..self.lead.start - raw_line.start);
                    text_before.is_none_or(|text| !text.trim().is_empty())
                })
    }

    fn span_of(&self, line_number: LineNumber) -> Option<&LineSpan> {
        self.lines.binary_search_by_key(&line_number, |span| span.line_number).ok().map(|index| &self.lines[index])
    }

    /// Returns the byte offset in the line `line_number` of the first character of this unit on it.
    /// It returns 0 if the unit has no character on that line.
    #[must_use]
    pub(crate) fn first_byte_on_line(&self, line_number: LineNumber) -> ByteInLine {
        self.span_of(line_number).map_or(ByteInLine::ZERO, |span| span.start)
    }

    /// Returns the byte offset in the line `line_number` after the last character of this unit on it.
    /// It returns 0 if the unit has no character on that line.
    /// `LineSpan::end` states how the offset counts a character.
    #[must_use]
    pub(crate) fn end_byte_on_line(&self, line_number: LineNumber) -> ByteInLine {
        self.span_of(line_number).map_or(ByteInLine::ZERO, |span| span.end)
    }

    /// Reports whether this unit ends with a stop of `SENTENCE_STOP_RE` or a URL in its last source line `last_line`.
    /// The method reads the source only up to the last character of the unit.
    /// A format drops the destination of a link of Markdown, so `[text](https://x)` ends with `text`.
    pub(crate) fn ends_with_sentence_stop(&self, last_line: LineNumber) -> bool {
        if SENTENCE_STOP_RE.is_match(self.text.trim_end()) {
            return true;
        }
        let raw_text = self.raw_lines.get(&last_line).map_or("", |raw_line| {
            let end = self.end_byte_on_line(last_line) - raw_line.start;
            raw_line.text.get(..end).unwrap_or(&raw_line.text)
        });
        URL_END_RE.is_match(raw_text.trim_end())
    }

    /// Returns the source line numbers of this unit whose text ends with a stop of `LINE_STOP_RE`.
    #[must_use]
    pub(crate) fn lines_ending_with_line_stop(&self) -> HashSet<LineNumber> {
        // The places of a unit follow its source lines in order, so the characters of a line are next to each other.
        let mut line_texts: Vec<(LineNumber, String)> = Vec::new();
        for (byte_index, ch) in self.text.char_indices() {
            if let Some(place) = self.places[byte_index] {
                match line_texts.last_mut() {
                    Some((line_number, text)) if *line_number == place.line => text.push(ch),
                    _ => line_texts.push((place.line, ch.to_string())),
                }
            }
        }
        line_texts
            .into_iter()
            .filter(|(_, text)| ends_with_line_stop(text))
            .map(|(line_number, _)| line_number)
            .collect()
    }

    /// Returns the places of the start and of the end of each sentence that has them.
    #[must_use]
    pub(crate) fn sentence_spans(&self) -> Vec<Span<Place>> {
        self.sentences
            .iter()
            .filter_map(|span| Some(Span::new(self.place(span.start)?, self.end_place(span.end)?)))
            .collect()
    }
}

/// This struct contains one list, as indices into `ProseMap::units`.
/// The lead is the last unit of the paragraph before the list.
/// Each item is the first unit of an item that opens with a paragraph.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ProseList {
    pub(crate) lead_unit_index: Option<usize>,
    pub(crate) item_unit_indices: Vec<usize>,
}

/// A prose map is the prose of one file as its format reads it.
/// Each unit has its masked text, its scope, its sentences, and the source place of each byte.
#[derive(Clone, Debug, Default)]
pub(crate) struct ProseMap {
    pub(crate) units: Vec<Unit>,
    pub(crate) lists: Vec<ProseList>,
    /// This contains the numbers of the source lines that end in a hard break.
    /// The output of the format retains the line ends of these lines.
    /// A hard break inside a line, such as `One<br>two`, ends no source line.
    pub(crate) hard_break_line_numbers: BTreeSet<LineNumber>,
    /// These are the HTML tags in the prose.
    /// No unit contains them.
    pub(crate) html_tags: Vec<HtmlTag>,
}

/// This struct is an HTML tag that a parser read in prose.
/// If the same text contains the start tag of an end tag, that start tag already represents the element.
/// So the end tag is not an `HtmlTag`.
/// In inline HTML, a processing instruction, a declaration and a CDATA section count as start tags, because a parser
/// reads each as markup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HtmlTag {
    /// This is the text between `<` or `</` and the first whitespace, `/` or `>`, as the source writes it.
    pub(crate) name: String,
    pub(crate) is_end_tag: bool,
    /// This is the place of the `<` of the tag.
    pub(crate) place: Place,
    /// This is the syntax of the text around the tag.
    pub(crate) syntax: Syntax,
}

impl HtmlTag {
    pub(crate) fn opener(&self) -> &'static str {
        if self.is_end_tag { "</" } else { "<" }
    }

    /// Returns the byte range of the name in the line of `place`.
    pub(crate) fn name_range(&self) -> Range<ByteInLine> {
        let name_start = self.place.offset + self.opener().len();
        name_start..name_start + self.name.len()
    }
}

impl ProseMap {
    pub(crate) fn append(&mut self, other: Self) {
        let index_shift = self.units.len();
        self.units.extend(other.units);
        self.hard_break_line_numbers.extend(other.hard_break_line_numbers);
        self.html_tags.extend(other.html_tags);
        self.lists.extend(other.lists.into_iter().map(|list| ProseList {
            lead_unit_index: list.lead_unit_index.map(|lead| lead + index_shift),
            item_unit_indices: list.item_unit_indices.into_iter().map(|item| item + index_shift).collect(),
        }));
    }

    /// Sorts the units by their first source line, and preserves the order of two units with the same line.
    /// The lists continue pointing at the same units.
    /// The readers can produce units out of the order of their first source lines.
    pub(crate) fn sort_units(&mut self) {
        let mut keyed: Vec<(Option<LineNumber>, usize, Unit)> = std::mem::take(&mut self.units)
            .into_iter()
            .enumerate()
            .map(|(old_index, unit)| (unit.first_line(), old_index, unit))
            .collect();
        keyed.sort_by_key(|&(first_line, _, _)| first_line);
        let mut new_indices = vec![0usize; keyed.len()];
        for (new_index, &(_, old_index, _)) in keyed.iter().enumerate() {
            new_indices[old_index] = new_index;
        }
        self.units = keyed.into_iter().map(|(_, _, unit)| unit).collect();
        for list in &mut self.lists {
            if let Some(lead) = &mut list.lead_unit_index {
                *lead = new_indices[*lead];
            }
            for item in &mut list.item_unit_indices {
                *item = new_indices[*item];
            }
        }
    }
}

/// Returns the source place on `line_number` for each byte of `text`, starting from `start`.
/// Every byte of a character has the place of that character.
#[must_use]
pub(crate) fn places_on_line(line_number: LineNumber, text: &str, start: ByteInLine) -> Vec<Option<Place>> {
    let mut places = Vec::with_capacity(text.len());
    for (byte_offset, ch) in text.char_indices() {
        places.extend(std::iter::repeat_n(Some(Place::new(line_number, start + byte_offset)), ch.len_utf8()));
    }
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit_on(line: usize, text: &str) -> Unit {
        let places = vec![Some(Place::on(line, 0)); text.len()];
        Unit::new(Scope::Paragraph, text.to_string(), places, Vec::new())
    }

    #[test]
    fn sort_units_orders_by_first_line_and_remaps_the_lists() {
        let mut prose_map = ProseMap {
            units: vec![unit_on(3, "c"), unit_on(1, "a"), unit_on(2, "b"), unit_on(1, "d")],
            lists: vec![
                ProseList { lead_unit_index: Some(0), item_unit_indices: vec![2, 3] },
                ProseList { lead_unit_index: None, item_unit_indices: vec![1] },
            ],
            ..ProseMap::default()
        };
        prose_map.sort_units();
        let texts: Vec<&str> = prose_map.units.iter().map(|unit| unit.text.as_str()).collect();
        assert_eq!(texts, ["a", "d", "b", "c"]);
        assert_eq!(
            prose_map.lists,
            vec![
                ProseList { lead_unit_index: Some(3), item_unit_indices: vec![2, 1] },
                ProseList { lead_unit_index: None, item_unit_indices: vec![0] }
            ]
        );
    }

    #[test]
    fn append_retains_the_lists_on_their_units() {
        let mut prose_map = ProseMap { units: vec![unit_on(1, "a")], ..ProseMap::default() };
        prose_map.append(ProseMap {
            units: vec![unit_on(2, "b"), unit_on(3, "c")],
            lists: vec![ProseList { lead_unit_index: Some(0), item_unit_indices: vec![1] }],
            ..ProseMap::default()
        });
        assert_eq!(prose_map.lists, vec![ProseList { lead_unit_index: Some(1), item_unit_indices: vec![2] }]);
    }

    /// Builds the unit of `text` on line 1, whose byte `i` originates from the source byte `start + i` of `raw`.
    /// The source line starts at byte 2, after the marker of a comment or of a list.
    fn unit_from(raw: &str, start: usize, text: &str) -> Unit {
        let places = (0..text.len()).map(|offset| Some(Place::on(1, 2 + start + offset))).collect();
        let mut unit = Unit::new(Scope::Paragraph, text.to_string(), places, Vec::new());
        Arc::make_mut(&mut unit.raw_lines)
            .insert(LineNumber::FIRST, RawLine { text: raw.to_string(), start: ByteInLine::new(2) });
        unit
    }

    #[test]
    fn a_url_ends_a_unit_only_where_the_unit_ends_with_it() {
        let link = "[Comment style](https://example.com/a)";
        assert!(!unit_from(link, 1, "Comment style").ends_with_sentence_stop(LineNumber::FIRST));
        let bare = "See https://example.com/a";
        assert!(unit_from(bare, 0, &format!("See {}", "*".repeat(21))).ends_with_sentence_stop(LineNumber::FIRST));
        let angle = "See <https://example.com/a>";
        let mut unit = unit_from(angle, 0, &format!("See {}", "*".repeat(21)));
        unit.places.splice(4.., (0..21).map(|offset| Some(Place::on(1, 2 + 5 + offset))));
        unit.lines = line_table(&unit.text, &unit.places);
        assert!(unit.ends_with_sentence_stop(LineNumber::FIRST));
    }

    #[test]
    fn an_optional_place_takes_8_bytes() {
        assert_eq!(size_of::<Option<Place>>(), 8);
    }

    #[test]
    fn the_line_table_reports_the_offsets_of_each_line_of_a_unit() {
        let text = "a\u{e9}b\nc d";
        let mut places: Vec<Option<Place>> = vec![None; text.len()];
        places[0] = Some(Place::on(3, 4));
        places[1..3].fill(Some(Place::on(3, 5)));
        places[3] = Some(Place::on(3, 7));
        places[5..].fill(Some(Place::on(5, 2)));
        places[6] = Some(Place::on(5, 3));
        places[7] = Some(Place::on(5, 4));
        let unit = Unit::new(Scope::Paragraph, text.to_string(), places, vec![Span::from_bytes(0, text.len())]);
        let line_3 = LineNumber::new(3);
        let line_4 = LineNumber::new(4);
        let line_5 = LineNumber::new(5);
        assert_eq!(unit.line_numbers().collect::<Vec<_>>(), [line_3, line_5]);
        assert_eq!((unit.first_line(), unit.last_line()), (Some(line_3), Some(line_5)));
        assert_eq!(
            (unit.first_byte_on_line(line_3), unit.end_byte_on_line(line_3)),
            (ByteInLine::new(4), ByteInLine::new(8))
        );
        assert_eq!(
            (unit.first_byte_on_line(line_5), unit.end_byte_on_line(line_5)),
            (ByteInLine::new(2), ByteInLine::new(5))
        );
        assert_eq!(
            (unit.first_byte_on_line(line_4), unit.end_byte_on_line(line_4)),
            (ByteInLine::ZERO, ByteInLine::ZERO)
        );
        assert_eq!(unit.place(ByteOffset::new(4)), Some(Place::on(5, 2)));
        assert_eq!(unit.end_place(ByteOffset::new(text.len())), Some(Place::on(5, 5)));
    }

    #[test]
    fn a_unit_without_places_has_no_place_and_no_line() {
        let unit = Unit::new(Scope::Paragraph, "Text.".to_string(), vec![None; 5], vec![Span::from_bytes(0, 5)]);
        assert_eq!(unit.place(ByteOffset::ZERO), None);
        assert_eq!(unit.end_place(ByteOffset::new(5)), None);
        assert_eq!(unit.line_numbers().count(), 0);
        assert_eq!(
            (unit.first_line(), unit.last_line(), unit.first_byte_on_line(LineNumber::FIRST)),
            (None, None, ByteInLine::ZERO)
        );
    }
}
