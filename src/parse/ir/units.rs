// SPDX-License-Identifier: MIT
//! This module converts the blocks from a reader into the units that the rules read.
//! After the reader, no parser reads the text again.
//!
//! The reader provides the blocks of a comment, the lists, and the kind of each byte of a block: prose, code or markup.
//! The comment layer decides whether each row is prose, where a tag or a directive cuts it and what a directive blanks.
//! `units` converts the output of the reader and the decisions of the comment layer into the units of a `ProseMap`.
//! Two rows join with one line feed that has no place.
//! The blanks around that line feed disappear.
//! A byte of prose retains the place of its first source byte.
//! Each byte of code becomes `*` with its place.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::{Arc, LazyLock};

use regex::Regex;

use crate::text::position::{ByteInLine, LineNumber};

use super::blocks::{Block, Break, CodeMark, Kind, ReaderOutput, Run, Syntax};
use super::map::{HtmlTag, Place, ProseList, ProseMap, RawLine, Scope, Tag, Unit};
use super::sentences::sentences;

/// This struct is what the comment layer decides for a row of prose.
/// A row without a `LineDecision` contains no prose, so the unit step skips its bytes and ends the unit there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LineDecision {
    /// This is the index of the segment that the row belongs to.
    /// A unit ends where this index changes.
    /// A tag or a directive that opens a row ends the segment, and so does a license marker.
    pub(crate) segment: usize,
    /// The bytes of the row before this byte offset in the source line are absent from the text.
    /// The head of a tag or of a directive of another tool is such a part.
    pub(crate) prose_start: ByteInLine,
    /// The bytes at these byte offsets in the source line become spaces, such as those of a directive of another tool.
    pub(crate) blanked_offsets: Vec<ByteInLine>,
}

/// These are the decisions of the comment layer for the rows of one text.
pub(crate) struct Decisions<'a> {
    /// Each entry is the `LineDecision` of a row of prose, by line number.
    pub(crate) lines: &'a BTreeMap<LineNumber, LineDecision>,
    /// Each entry is the tag of a segment, which attaches to the first unit of the segment that contains sentences.
    pub(crate) segment_tags: &'a [Tag],
    /// All units of the comment share these source lines.
    pub(crate) raw_lines: Arc<BTreeMap<LineNumber, RawLine>>,
    /// This is how the format marks code in a block that no parser of CommonMark or GFM read.
    pub(crate) code_mark: Option<CodeMark>,
}

/// This struct pairs a text with the source place of each of its bytes.
#[derive(Default)]
struct PlacedText {
    text: String,
    places: Vec<Option<Place>>,
}

impl PlacedText {
    /// Adds `ch` with `place` for each of its bytes.
    fn push(&mut self, ch: char, place: Option<Place>) {
        self.text.push(ch);
        self.places.extend(std::iter::repeat_n(place, ch.len_utf8()));
    }

    /// Adds the ASCII byte `byte` with `place`.
    fn push_byte(&mut self, byte: u8, place: Option<Place>) {
        self.text.push(char::from(byte));
        self.places.push(place);
    }
}

struct UnitBuilder {
    placed: PlacedText,
    /// This field records, for each byte of `placed.text`, whether the byte masks code.
    is_code_byte: Vec<bool>,
    /// These are the ranges of `placed.text` that literal runs produced, in order.
    literal_ranges: Vec<Range<usize>>,
    segment: Option<usize>,
    /// This is true at the start of a unit and right after a line feed, where a blank is absent from the text.
    is_at_line_start: bool,
}

impl UnitBuilder {
    fn new() -> Self {
        Self {
            placed: PlacedText::default(),
            is_code_byte: Vec::new(),
            literal_ranges: Vec::new(),
            segment: None,
            is_at_line_start: true,
        }
    }

    fn push_line_break(&mut self) {
        if self.placed.text.is_empty() {
            return;
        }
        self.trim(|text| text.trim_end_matches([' ', '\t']).len());
        self.placed.push('\n', None);
        self.is_code_byte.push(false);
        self.is_at_line_start = true;
    }

    fn push_char(&mut self, ch: char, place: Option<Place>) {
        self.placed.push(ch, place);
        self.is_code_byte.resize(self.placed.text.len(), false);
        self.is_at_line_start = false;
    }

    /// Adds the text from the byte `start` to the end of `placed.text` to the literal ranges.
    fn extend_literal_range(&mut self, start: usize) {
        let end = self.placed.text.len();
        match self.literal_ranges.last_mut() {
            Some(range) if range.end == start => range.end = end,
            _ => self.literal_ranges.push(start..end),
        }
    }

    fn push_code_byte(&mut self, place: Option<Place>) {
        self.placed.push_byte(b'*', place);
        self.is_code_byte.push(true);
        self.is_at_line_start = false;
    }

    fn trim(&mut self, retained_len: impl Fn(&str) -> usize) {
        let len = retained_len(&self.placed.text);
        self.placed.text.truncate(len);
        self.placed.places.truncate(len);
        self.is_code_byte.truncate(len);
        self.literal_ranges.retain(|range| range.start < len);
        if let Some(range) = self.literal_ranges.last_mut() {
            range.end = range.end.min(len);
        }
    }

    /// Masks as code each bare URL and email address that the extended autolinks of GFM find in the prose.
    fn mask_bare_urls(&mut self) {
        let ranges = bare_autolinks(&self.placed.text);
        if !ranges.is_empty() {
            let mut masked_text = String::with_capacity(self.placed.text.len());
            for (offset, ch) in self.placed.text.char_indices() {
                if ranges.iter().any(|range| range.contains(&offset)) {
                    masked_text.extend(std::iter::repeat_n('*', ch.len_utf8()));
                    self.is_code_byte[offset..offset + ch.len_utf8()].fill(true);
                } else {
                    masked_text.push(ch);
                }
            }
            self.placed.text = masked_text;
        }
    }

    /// Reports whether a byte that is not a blank and masks no code remains.
    fn contains_prose(&self) -> bool {
        self.placed.text.char_indices().any(|(offset, ch)| !ch.is_whitespace() && !self.is_code_byte[offset])
    }
}

/// This struct contains the indices of the first and the last unit that one block produced.
struct BlockUnitRange {
    first: Option<usize>,
    last: Option<usize>,
}

struct UnitConverter<'a> {
    decisions: &'a Decisions<'a>,
    prose_map: ProseMap,
    claimed_segment_tags: Vec<bool>,
    /// This is true when the unit step masks bare URLs, because the parser of the format links none.
    /// A reader whose parser links bare URLs only in some places masks the others itself, as those of Go and Zig do.
    masks_bare_urls: bool,
}

impl UnitConverter<'_> {
    /// Adds the units of `block`, and returns the index of its first unit and of its last unit.
    fn convert_block(&mut self, block: &Block) -> BlockUnitRange {
        let mut unit_range = BlockUnitRange { first: None, last: None };
        let mut builder = UnitBuilder::new();
        // A hard break ends the source line of the bytes before it, unless the next bytes are on the same line.
        let mut last_line_number: Option<LineNumber> = None;
        let mut hard_break_line_number: Option<LineNumber> = None;
        for run in &block.runs {
            match run.kind {
                Kind::Dropped => {}
                Kind::Break(break_kind) => {
                    if break_kind == Break::Hard {
                        hard_break_line_number = last_line_number;
                    }
                    builder.push_line_break();
                }
                Kind::Prose | Kind::Masked => {
                    let mut line_numbers = run.places.iter().flatten().map(|place| place.line);
                    let first_line_number = line_numbers.next();
                    if let Some(next_line_number) = first_line_number
                        && let Some(line_number) = hard_break_line_number.take()
                        && next_line_number > line_number
                    {
                        self.prose_map.hard_break_line_numbers.insert(line_number);
                    }
                    last_line_number = line_numbers.next_back().or(first_line_number).or(last_line_number);
                    self.convert_run(run, block, &mut builder, &mut unit_range);
                }
            }
        }
        if let Some(line_number) = hard_break_line_number {
            self.prose_map.hard_break_line_numbers.insert(line_number);
        }
        self.finish_unit(&mut builder, block, &mut unit_range);
        unit_range
    }

    fn convert_run(&mut self, run: &Run, block: &Block, builder: &mut UnitBuilder, unit_range: &mut BlockUnitRange) {
        for (offset, ch) in run.text.char_indices() {
            let place = run.places.get(offset).copied().flatten();
            let mut is_blanked = false;
            if let Some(place) = place {
                let Some(decision) = self.decisions.lines.get(&place.line) else {
                    self.finish_unit(builder, block, unit_range);
                    continue;
                };
                if builder.segment.is_some_and(|segment| segment != decision.segment) {
                    self.finish_unit(builder, block, unit_range);
                }
                builder.segment = Some(decision.segment);
                if place.offset < decision.prose_start {
                    continue;
                }
                is_blanked = decision.blanked_offsets.contains(&place.offset);
            }
            if run.kind == Kind::Masked {
                for byte_index in offset..offset + ch.len_utf8() {
                    builder.push_code_byte(run.places.get(byte_index).copied().flatten());
                }
                continue;
            }
            let ch = if is_blanked { ' ' } else { ch };
            if builder.is_at_line_start && matches!(ch, ' ' | '\t') {
                continue;
            }
            let start = builder.placed.text.len();
            builder.push_char(ch, place);
            if run.is_literal {
                builder.extend_literal_range(start);
            }
        }
    }

    /// Finishes the unit in `builder`.
    /// The unit contains no prose when it contains only blanks and code.
    fn finish_unit(&mut self, builder: &mut UnitBuilder, block: &Block, unit_range: &mut BlockUnitRange) {
        let mut finished_builder = std::mem::replace(builder, UnitBuilder::new());
        finished_builder.trim(|text| text.trim_end().len());
        if finished_builder.placed.text.is_empty() {
            return;
        }
        if self.masks_bare_urls {
            finished_builder.mask_bare_urls();
        }
        if !finished_builder.contains_prose() {
            return;
        }
        let UnitBuilder { placed, segment, literal_ranges, .. } = finished_builder;
        let mut unit = Unit::new(block.scope, placed.text, placed.places, Vec::new());
        unit.raw_lines = Arc::clone(&self.decisions.raw_lines);
        unit.syntax = block.syntax;
        unit.code_mark = code_mark_of(block, self.decisions.code_mark);
        unit.literal_ranges = literal_ranges;
        unit.lead = Arc::clone(&block.lead);
        if unit.has_sentence_scope() {
            unit.sentences = sentences(&unit.text);
            if let Some(segment) = segment
                && let Some(&tag) = self.decisions.segment_tags.get(segment)
                && tag.is_tagged()
                && !std::mem::replace(&mut self.claimed_segment_tags[segment], true)
            {
                unit.tag = tag;
            }
        }
        self.prose_map.units.push(unit);
        let unit_index = self.prose_map.units.len() - 1;
        unit_range.first.get_or_insert(unit_index);
        unit_range.last = Some(unit_index);
    }
}

/// This matches the start of a bare URL or email address, which `bare_autolinks` then ends as GFM does.
static URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(r"(?:https?://|ftp://|www\.)[^\s<]+|[A-Za-z0-9.+_-]+@[A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+)+")
});

static NAMED_REFERENCE_END_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"&[A-Za-z0-9]+;\z"));

/// Returns the byte ranges of the bare URLs and email addresses of `text`, as the extended autolinks of GFM find them.
/// A URL that opens with `www.` opens the text or follows a blank, `*`, `_`, `~` or `(`.
/// `autolink_delim` of cmark-gfm determines the end of the URL.
/// It excludes trailing punctuation, an unbalanced `)` and a final named character reference.
/// An email address loses a trailing `.`, and a match that ends with `-` or `_` is not an autolink.
pub(crate) fn bare_autolinks(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    for hit in URL_RE.find_iter(text) {
        let mut link = hit.as_str();
        if hit.as_str().contains('@') && !hit.as_str().contains("://") {
            link = link.trim_end_matches('.');
            if link.ends_with(['-', '_']) {
                continue;
            }
        } else {
            let before = text[..hit.start()].chars().next_back();
            if link.starts_with("www.")
                && before.is_some_and(|ch| !ch.is_whitespace() && !matches!(ch, '*' | '_' | '~' | '('))
            {
                continue;
            }
            link = trim_autolink_end(link);
        }
        if !link.is_empty() {
            ranges.push(hit.start()..hit.start() + link.len());
        }
    }
    ranges
}

/// Returns `link` without the end that `autolink_delim` of cmark-gfm omits from an autolink.
fn trim_autolink_end(mut link: &str) -> &str {
    loop {
        let Some(last) = link.chars().next_back() else {
            return link;
        };
        if matches!(last, '?' | '!' | '.' | ',' | ':' | '*' | '_' | '~' | '\'' | '"')
            || last == ')' && link.matches(')').count() > link.matches('(').count()
        {
            link = &link[..link.len() - 1];
        } else if last == ';'
            && let Some(reference) = NAMED_REFERENCE_END_RE.find(link)
        {
            link = &link[..reference.start()];
        } else {
            return link;
        }
    }
}

/// Converts the blocks that a reader produces into units, with the decisions of the comment layer for each row.
/// The units appear in the order of the blocks.
/// Each unit of a paragraph, a list item or a block quote contains its sentences.
pub(crate) fn units(output: &ReaderOutput, decisions: &Decisions<'_>) -> ProseMap {
    let mut converter = UnitConverter {
        decisions,
        prose_map: ProseMap::default(),
        claimed_segment_tags: vec![false; decisions.segment_tags.len()],
        masks_bare_urls: !output.links_bare_urls,
    };
    let unit_ranges: Vec<BlockUnitRange> = output.blocks.iter().map(|block| converter.convert_block(block)).collect();
    for list in &output.lists {
        let lead_unit_index = list.lead_block_index.and_then(|block_index| unit_ranges[block_index].last);
        let item_unit_indices =
            list.item_block_indices.iter().filter_map(|&block_index| unit_ranges[block_index].first).collect();
        converter.prose_map.lists.push(ProseList { lead_unit_index, item_unit_indices });
    }
    // The comment layer decides which parts of a line, such as a directive, are not prose.
    // A reader does not know that decision.
    let is_in_prose = |tag: &&HtmlTag| {
        decisions.lines.get(&tag.place.line).is_some_and(|decision| {
            tag.place.offset >= decision.prose_start && !decision.blanked_offsets.contains(&tag.place.offset)
        })
    };
    converter.prose_map.html_tags = output.html_tags.iter().filter(is_in_prose).cloned().collect();
    converter.prose_map
}

/// Returns how the text of `block` marks code, where the syntax of its format has the mark `format_mark`.
///
/// A format can contain Markdown beside its own syntax.
/// Examples are a CDATA section of C# and a `///` comment of Java.
fn code_mark_of(block: &Block, format_mark: Option<CodeMark>) -> Option<CodeMark> {
    match (block.syntax, block.scope) {
        // The value of a key of front matter and the value of an HTML attribute contain no markup.
        (_, Scope::FrontMatter) | (Syntax::Html, Scope::AltText) => None,
        (Syntax::CommonMark, _) => Some(CodeMark::Backticks),
        (Syntax::Html, _) => Some(CodeMark::HtmlElement),
        // The parser of Go reads no doc link in a heading.
        (Syntax::JavadocHtml | Syntax::Other, Scope::Heading(_)) => {
            format_mark.filter(|&mark| mark != CodeMark::GoDocLink)
        }
        (Syntax::JavadocHtml | Syntax::Other, _) => format_mark,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::ir::blocks::BlockList;
    use crate::parse::ir::map::Scope;

    fn places(line: usize, start: usize, text: &str) -> Vec<Option<Place>> {
        crate::parse::ir::map::places_on_line(LineNumber::new(line), text, ByteInLine::new(start))
    }

    fn prose_run(line: usize, start: usize, text: &str) -> Run {
        Run::new(Kind::Prose, text.to_string(), places(line, start, text))
    }

    fn code_run(line: usize, start: usize, text: &str) -> Run {
        Run::new(Kind::Masked, text.to_string(), places(line, start, text))
    }

    fn markup_run(line: usize, start: usize, text: &str) -> Run {
        Run::new(Kind::Dropped, text.to_string(), places(line, start, text))
    }

    fn block(scope: Scope, runs: Vec<Run>) -> Block {
        Block { runs, ..Block::new(scope) }
    }

    /// Returns the decisions that classify every row from 1 to `count` as prose, in one segment.
    fn plain_decisions(count: usize) -> BTreeMap<LineNumber, LineDecision> {
        (1..=count).map(|line| (LineNumber::new(line), LineDecision::default())).collect()
    }

    fn convert(blocks: Vec<Block>, lines: &BTreeMap<LineNumber, LineDecision>, tags: &[Tag]) -> ProseMap {
        let decisions = Decisions { lines, segment_tags: tags, raw_lines: Arc::new(BTreeMap::new()), code_mark: None };
        units(&ReaderOutput { blocks, ..ReaderOutput::default() }, &decisions)
    }

    fn unit_texts(prose_map: &ProseMap) -> Vec<(Scope, &str)> {
        prose_map.units.iter().map(|unit| (unit.scope, unit.text.as_str())).collect()
    }

    #[test]
    fn two_rows_join_with_a_line_feed_that_has_no_place() {
        let prose_map = convert(
            vec![block(Scope::Paragraph, vec![prose_run(1, 4, "One"), Run::soft_break(), prose_run(2, 4, "two.")])],
            &plain_decisions(2),
            &[Tag::None],
        );
        assert_eq!(unit_texts(&prose_map), [(Scope::Paragraph, "One\ntwo.")]);
        let unit = &prose_map.units[0];
        assert_eq!(unit.places()[0], Some(Place::on(1, 4)));
        assert_eq!(unit.places()[3], None);
        assert_eq!(unit.places()[4], Some(Place::on(2, 4)));
        assert_eq!(unit.sentences.len(), 1);
    }

    #[test]
    fn each_byte_of_code_becomes_a_star_with_its_place_and_markup_drops() {
        let prose_map = convert(
            vec![block(
                Scope::ListItem,
                vec![
                    prose_run(1, 0, "Run "),
                    code_run(1, 5, "x\u{e9}"),
                    prose_run(1, 9, " or "),
                    prose_run(1, 14, "a link"),
                    markup_run(1, 20, "](http://a.b)"),
                    prose_run(1, 33, "."),
                ],
            )],
            &plain_decisions(1),
            &[Tag::None],
        );
        assert_eq!(unit_texts(&prose_map), [(Scope::ListItem, "Run *** or a link.")]);
        let unit = &prose_map.units[0];
        assert_eq!(unit.places()[4..7], [Some(Place::on(1, 5)), Some(Place::on(1, 6)), Some(Place::on(1, 6))]);
        assert_eq!(unit.places()[17], Some(Place::on(1, 33)));
    }

    #[test]
    fn a_block_of_code_alone_is_no_unit() {
        let prose_map = convert(
            vec![block(Scope::Paragraph, vec![code_run(1, 1, "x"), prose_run(1, 3, " ")])],
            &plain_decisions(1),
            &[],
        );
        assert_eq!(prose_map.units, Vec::<Unit>::new());
    }

    #[test]
    fn a_row_that_is_no_prose_ends_the_unit_and_the_rest_retains_the_scope() {
        let lines: BTreeMap<LineNumber, LineDecision> =
            [(LineNumber::new(1), LineDecision::default()), (LineNumber::new(3), LineDecision::default())].into();
        let prose_map = convert(
            vec![block(
                Scope::ListItem,
                vec![
                    prose_run(1, 2, "One"),
                    Run::soft_break(),
                    prose_run(2, 2, "fn x() {}"),
                    Run::soft_break(),
                    prose_run(3, 2, "two."),
                ],
            )],
            &lines,
            &[Tag::None],
        );
        assert_eq!(unit_texts(&prose_map), [(Scope::ListItem, "One"), (Scope::ListItem, "two.")]);
    }

    #[test]
    fn a_tag_cuts_its_head_and_attaches_to_the_first_unit_of_its_rows() {
        let lines: BTreeMap<LineNumber, LineDecision> = [
            (LineNumber::new(1), LineDecision::default()),
            (
                LineNumber::new(2),
                LineDecision { segment: 1, prose_start: ByteInLine::new(9), blanked_offsets: Vec::new() },
            ),
        ]
        .into();
        let prose_map = convert(
            vec![block(
                Scope::Paragraph,
                vec![prose_run(1, 0, "Does it."), Run::soft_break(), prose_run(2, 0, "Returns: the value.")],
            )],
            &lines,
            &[Tag::None, Tag::AtStart],
        );
        assert_eq!(unit_texts(&prose_map), [(Scope::Paragraph, "Does it."), (Scope::Paragraph, "the value.")]);
        assert_eq!(prose_map.units[1].tag, Tag::AtStart);
        assert_eq!(prose_map.units[1].places()[0], Some(Place::on(2, 9)));
    }

    #[test]
    fn a_directive_becomes_blanks_and_edge_blanks_are_trimmed() {
        let blank_offsets =
            |text: &str, start: usize| (start..start + text.len()).map(ByteInLine::new).collect::<Vec<_>>();
        let lines: BTreeMap<LineNumber, LineDecision> = [
            (
                LineNumber::new(1),
                LineDecision {
                    segment: 0,
                    prose_start: ByteInLine::ZERO,
                    blanked_offsets: [blank_offsets("noqa: E1", 5), blank_offsets("noqa: E1", 19)].concat(),
                },
            ),
            (
                LineNumber::new(2),
                LineDecision {
                    segment: 0,
                    prose_start: ByteInLine::ZERO,
                    blanked_offsets: blank_offsets("noqa: E1", 0),
                },
            ),
        ]
        .into();
        let prose_map = convert(
            vec![block(
                Scope::Paragraph,
                vec![
                    prose_run(1, 0, "Keep noqa: E1 here noqa: E1"),
                    Run::soft_break(),
                    prose_run(2, 0, "noqa: E1 next"),
                ],
            )],
            &lines,
            &[Tag::None],
        );
        assert_eq!(unit_texts(&prose_map), [(Scope::Paragraph, "Keep          here\nnext")]);
    }

    #[test]
    fn a_bare_url_and_an_email_address_are_masked_as_autolinks_of_gfm() {
        let text = "See http://a.b/c_d. or (www.e.f), x.http://g.h and me@i.j now, x.www.k.l.";
        let prose_map = convert(vec![block(Scope::Paragraph, vec![prose_run(1, 0, text)])], &plain_decisions(1), &[]);
        assert_eq!(
            unit_texts(&prose_map),
            [(Scope::Paragraph, "See **************. or (*******), x.********** and ****** now, x.www.k.l.")]
        );
        assert_eq!(prose_map.units[0].places()[4], Some(Place::on(1, 4)));
        let alone =
            convert(vec![block(Scope::Paragraph, vec![prose_run(1, 0, "https://a.b")])], &plain_decisions(1), &[]);
        assert_eq!(alone.units, Vec::<Unit>::new());
    }

    #[test]
    fn a_list_names_the_first_unit_of_each_item_and_the_last_unit_of_its_lead() {
        let lines: BTreeMap<LineNumber, LineDecision> = [
            (LineNumber::new(1), LineDecision::default()),
            (LineNumber::new(3), LineDecision::default()),
            (LineNumber::new(4), LineDecision::default()),
        ]
        .into();
        let output = ReaderOutput {
            blocks: vec![
                block(Scope::Paragraph, vec![prose_run(1, 0, "Lead"), Run::soft_break(), prose_run(2, 0, "x();")]),
                block(Scope::ListItem, vec![code_run(3, 2, "only")]),
                block(Scope::ListItem, vec![prose_run(4, 2, "Item.")]),
            ],
            lists: vec![BlockList { lead_block_index: Some(0), item_block_indices: vec![1, 2] }],
            ..ReaderOutput::default()
        };
        let decisions = Decisions {
            lines: &lines,
            segment_tags: &[Tag::None],
            raw_lines: Arc::new(BTreeMap::new()),
            code_mark: None,
        };
        let prose_map = units(&output, &decisions);
        assert_eq!(unit_texts(&prose_map), [(Scope::Paragraph, "Lead"), (Scope::ListItem, "Item.")]);
        assert_eq!(prose_map.lists, [ProseList { lead_unit_index: Some(0), item_unit_indices: vec![1] }]);
    }

    #[test]
    fn a_hard_break_ends_its_source_line_only_before_bytes_on_a_later_line() {
        let runs = vec![
            prose_run(1, 0, "One"),
            markup_run(1, 3, "<br>"),
            Run::hard_break(),
            prose_run(1, 7, "two"),
            Run::soft_break(),
            prose_run(2, 0, "three"),
            Run::hard_break(),
            prose_run(3, 0, "four"),
            Run::soft_break(),
            prose_run(4, 0, "five."),
        ];
        let prose_map = convert(vec![block(Scope::Paragraph, runs)], &plain_decisions(4), &[Tag::None]);
        assert_eq!(prose_map.hard_break_line_numbers, [LineNumber::new(2)].into());
    }
}
