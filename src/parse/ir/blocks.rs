// SPDX-License-Identifier: MIT
//! A reader produces the blocks of a text, the lists, and the kind of each byte of a block.
//! It also records each line of code, of a table or of a judged shape, for the rules that read such a line.
//! For each line, it produces the markup that can contain a directive too.
//! It also produces the findings on the comment itself.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use crate::outcome::diagnostic::Finding;
use crate::text::position::{ByteInLine, LineNumber};

use super::map::{HtmlTag, Place, Scope};

/// This enum is the kind of the bytes of a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// The reader reads the bytes as prose, as the author wrote them.
    /// A character reference that the reader decodes is the one exception.
    /// The comment layer can still remove such bytes, such as the head of a tag or a directive of another tool.
    Prose,
    /// The bytes stay in the text as a placeholder that hides them, so a sentence retains a word in their place.
    Masked,
    /// The bytes are absent from the text that the rules read.
    Dropped,
    /// The grammar ends a line of the block here.
    /// The field says whether the format preserves the break in its output.
    Break(Break),
}

/// This enum says whether a format preserves a line break in its output.
/// The grammar of each format decides it, so its reader marks each break.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Break {
    /// The format joins the two lines with a blank, as at a line end inside a paragraph.
    Soft,
    /// The output preserves the break.
    /// Examples are a hard line break of Markdown, an HTML `<br>` and a line end in a reStructuredText line block.
    Hard,
}

/// A run is a part of a block whose bytes have one kind, with the source place of each byte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Run {
    pub(crate) kind: Kind,
    pub(crate) text: String,
    /// This stores one place for each byte of `text`, and every byte of a character stores the place of that character.
    /// A byte that no source byte produces, such as the line feed of a break, has no place.
    pub(crate) places: Vec<Option<Place>>,
    /// This is true for prose that the format accepts as written, so no markup can occur in it.
    /// Examples are the label of a `{@see}` tag of `phpDocumentor` and the option `alt` in reStructuredText.
    pub(crate) is_literal: bool,
}

impl Kind {
    #[must_use]
    pub(crate) fn is_break(self) -> bool {
        matches!(self, Self::Break(_))
    }
}

impl Run {
    pub(crate) fn new(kind: Kind, text: String, places: Vec<Option<Place>>) -> Self {
        Self { kind, text, places, is_literal: false }
    }

    /// Returns a soft break, the end of a line that the format joins with the next line.
    pub(crate) fn soft_break() -> Self {
        Self::new(Kind::Break(Break::Soft), "\n".to_string(), vec![None])
    }

    pub(crate) fn hard_break() -> Self {
        Self::new(Kind::Break(Break::Hard), "\n".to_string(), vec![None])
    }

    /// Reports whether text with `kind` and `is_literal` can extend this run.
    /// Each break is a run of its own.
    pub(crate) fn accepts(&self, kind: Kind, is_literal: bool) -> bool {
        self.kind == kind && self.is_literal == is_literal && !kind.is_break()
    }
}

/// Marks the prose of `runs` as text that the format accepts as written.
pub(crate) fn mark_literal(runs: &mut [Run]) {
    for run in runs.iter_mut().filter(|run| run.kind == Kind::Prose) {
        run.is_literal = true;
    }
}

/// Adds `ch` with `place` to the last run of `runs` when that run accepts it, and to a new run otherwise.
/// The format can read markup in this text.
pub(crate) fn push(runs: &mut Vec<Run>, kind: Kind, ch: char, place: Option<Place>) {
    extend_runs(runs, kind, false, ch, place);
}

/// Adds the character `ch` of literal prose with `place` to the last run of `runs` when that run accepts it.
/// Otherwise, this function adds the character to a new run.
pub(crate) fn push_literal(runs: &mut Vec<Run>, ch: char, place: Option<Place>) {
    extend_runs(runs, Kind::Prose, true, ch, place);
}

fn extend_runs(runs: &mut Vec<Run>, kind: Kind, is_literal: bool, ch: char, place: Option<Place>) {
    match runs.last_mut() {
        Some(run) if run.accepts(kind, is_literal) => {
            run.text.push(ch);
            run.places.extend(std::iter::repeat_n(place, ch.len_utf8()));
        }
        _ => {
            let run = Run::new(kind, ch.to_string(), vec![place; ch.len_utf8()]);
            runs.push(Run { is_literal, ..run });
        }
    }
}

/// A block is a paragraph, a heading, a list item, a block quote or the alt text of an image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Block {
    pub(crate) scope: Scope,
    pub(crate) runs: Vec<Run>,
    /// This is the syntax that the parser of the block read, for the rules that report the markup of another syntax.
    pub(crate) syntax: Syntax,
    /// This is what leads the lines of the block.
    /// Several blocks can share it, such as a paragraph and the alt text of its images.
    pub(crate) lead: Arc<BlockLead>,
}

/// This struct says where the text of a block starts on each of its source lines.
/// The parser of the format knows the markers of a list item or a block quote before the text.
/// So no rule needs to find those markers again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct BlockLead {
    /// This is the byte offset in the first line where the text that the parser of the block read starts.
    /// Without a head, the markers of the containers follow this byte offset.
    /// In a comment, the comment syntax precedes it.
    /// If the block has a head, such as `@param x` or `- Returns:`, the head also precedes this byte offset.
    /// The markers before that head precede this byte offset too.
    pub(crate) start: ByteInLine,
    /// Each entry is the byte offset in a source line after the markers, by line number.
    /// Markup such as `**`, `[` or the rest of a link from the line before is part of the text.
    pub(crate) content_starts: BTreeMap<LineNumber, ByteInLine>,
}

/// This struct is the marker of a list item on the line where the text of the item starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ListMarker {
    pub(crate) start: Place,
    /// This is the byte offset in the source line after the marker and its blanks.
    pub(crate) end: ByteInLine,
}

impl BlockLead {
    /// Returns the lead of a block whose `runs` contain each byte of its lines, and that no container contains.
    pub(crate) fn of_runs(runs: &[Run]) -> Self {
        let content_starts = content_starts_of(runs, |_| true);
        let start = content_starts.values().next().copied().unwrap_or_default();
        Self { start, content_starts }
    }

    /// Returns the lead of a block of a list item, whose `runs` can contain `marker` as markup.
    /// If other text, such as the name of a directive, separates the block from the marker, `marker` does not lead it.
    pub(crate) fn of_item_runs(runs: &[Run], marker: &ListMarker) -> Self {
        let content_starts =
            content_starts_of(runs, |place| place.line != marker.start.line || place.offset >= marker.end);
        if content_starts.first_key_value() != Some((&marker.start.line, &marker.end)) {
            return Self::of_runs(runs);
        }
        Self { start: marker.start.offset, content_starts }
    }

    /// Returns this lead for the block whose text starts at `text_start`, right after a head such as `@param x`.
    /// The lines before the head belong to another block.
    pub(crate) fn skip_head(&self, text_start: Place) -> Self {
        let mut content_starts = self.content_starts.clone().split_off(&text_start.line);
        content_starts.insert(text_start.line, text_start.offset);
        Self { start: text_start.offset, content_starts }
    }

    /// Moves the start of the content of each line back to the start of the blanked text right before that content.
    /// The parser reads that text as blanks, but it is content that the author wrote, and not a marker.
    fn include_blanked_text(&mut self, blanked_ranges: &BlankedRanges) {
        for (line_number, content_start) in &mut self.content_starts {
            let mut ranges = blanked_ranges.get(line_number).into_iter().flatten();
            if let Some(range) = ranges.find(|range| range.start < *content_start && *content_start <= range.end) {
                *content_start = range.start;
            }
        }
        if let Some(&first_content_start) = self.content_starts.values().next() {
            self.start = self.start.min(first_content_start);
        }
    }
}

impl ReaderOutput {
    /// Adds the output `part`, which a parser read from another part of the same text, after this output.
    /// The lists of `part` retain their blocks.
    /// If both outputs contain a skip for one line, the skip of `part` replaces the other.
    ///
    /// A caller that places the blocks of `part` itself removes the blocks and the lists from `part` first.
    pub(crate) fn append(&mut self, part: Self) {
        let Self { blocks, lists, skips, markup, html_tags, findings, links_bare_urls, judged_rows } = part;
        debug_assert_eq!(self.links_bare_urls, links_bare_urls, "one parser reads the bare URLs of the whole text");
        debug_assert!(
            lists.iter().flat_map(|list| list.lead_block_index.iter().chain(&list.item_block_indices)).max()
                < Some(&blocks.len()),
            "each list of the part contains only blocks of the part"
        );
        let index_shift = self.blocks.len();
        self.blocks.extend(blocks);
        self.lists.extend(lists.into_iter().map(|list| BlockList {
            lead_block_index: list.lead_block_index.map(|lead| lead + index_shift),
            item_block_indices: list.item_block_indices.into_iter().map(|item| item + index_shift).collect(),
        }));
        self.skips.extend(skips);
        self.extend_markup(markup);
        self.html_tags.extend(html_tags);
        self.findings.extend(findings);
        self.judged_rows.extend(judged_rows);
    }

    /// Adds `markup`, which can contain a directive, after the markup of the same lines.
    pub(crate) fn extend_markup(&mut self, markup: BTreeMap<LineNumber, Vec<String>>) {
        for (line_number, line_markup) in markup {
            self.markup.entry(line_number).or_default().extend(line_markup);
        }
    }

    /// Adds each line of `text`, whose bytes are at `places`, to the markup, because the line can be a directive.
    /// A reader passes the content that its format reads as a value, such as the version of `@since`.
    /// Such content produces no block, so without this call a directive below the tag has no effect.
    pub(crate) fn add_value_lines(&mut self, text: &str, places: &[Option<Place>]) {
        let mut line_start = 0;
        for line in text.split('\n') {
            let line_end = line_start + line.len();
            if let Some(place) = places[line_start..line_end].iter().flatten().next() {
                self.markup.entry(place.line).or_default().push(line.to_string());
            }
            line_start = line_end + 1;
        }
    }

    /// Removes `Skip::Code` from each line that contains prose, because `line-length` measures no line of that skip.
    ///
    /// A reader marks each line of code, and prose of another part of the text can occur on the same line.
    /// Only the whole output shows such a line, so `parse` calls this method and no reader does.
    pub(crate) fn remove_code_skips_of_prose_lines(&mut self) {
        for run in self.blocks.iter().flat_map(|block| &block.runs).filter(|run| run.kind == Kind::Prose) {
            for (offset, _) in run.text.char_indices().filter(|(_, ch)| !ch.is_whitespace()) {
                if let Some(place) = run.places[offset]
                    && self.skips.get(&place.line) == Some(&Skip::Code)
                {
                    self.skips.remove(&place.line);
                }
            }
        }
    }

    /// Moves the content starts of the blocks back to the text in `blanked_ranges`, which the reader read as blanks.
    pub(crate) fn include_blanked_text(&mut self, blanked_ranges: &BlankedRanges) {
        // `Arc::make_mut` copies each lead that several blocks share, so the loop runs only if a line has blanked text.
        if !blanked_ranges.is_empty() {
            for block in &mut self.blocks {
                Arc::make_mut(&mut block.lead).include_blanked_text(blanked_ranges);
            }
        }
    }

    /// Masks the prose in `masked_ranges` as code, so the rules read it as they read a code span of the same length.
    /// If the name of an HTML tag contains a mask, the name receives the text of `source_lines` again.
    /// If a range covers the whole name, the function removes the tag.
    /// It also removes the tag if the source has no tag name of CommonMark there.
    pub(crate) fn apply_masked_ranges(&mut self, masked_ranges: &MaskedRanges, source_lines: &[&str]) {
        // The loop copies the runs of each block, so it runs only if a line has a masked token.
        if masked_ranges.is_empty() {
            return;
        }
        let is_masked = |place: Place| {
            let line_ranges = masked_ranges.get(&place.line);
            line_ranges.is_some_and(|ranges| ranges.iter().any(|range| range.contains(&place.offset)))
        };
        for block in &mut self.blocks {
            let mut runs = Vec::with_capacity(block.runs.len());
            for run in std::mem::take(&mut block.runs) {
                if run.kind != Kind::Prose {
                    runs.push(run);
                    continue;
                }
                for (offset, ch) in run.text.char_indices() {
                    let place = run.places[offset];
                    if place.is_some_and(is_masked) {
                        push(&mut runs, Kind::Masked, ch, place);
                    } else {
                        extend_runs(&mut runs, Kind::Prose, run.is_literal, ch, place);
                    }
                }
            }
            block.runs = runs;
        }
        self.html_tags.retain_mut(|tag| {
            let name_range = tag.name_range();
            let line_ranges = masked_ranges.get(&tag.place.line).map_or(&[][..], Vec::as_slice);
            if !line_ranges.iter().any(|range| range.start < name_range.end && name_range.start < range.end) {
                return true;
            }
            if line_ranges.iter().any(|range| range.start <= name_range.start && name_range.end <= range.end) {
                return false;
            }
            let source_line = source_lines.get(tag.place.line.index());
            let source_name = source_line.and_then(|line| line.get(name_range.start.get()..name_range.end.get()));
            // A mask of letters converts text such as `<{{env}}-bucket>` into a tag.
            let Some(source_name) = source_name.filter(|name| is_html_tag_name(name)) else {
                return false;
            };
            tag.name = source_name.to_string();
            true
        });
    }

    /// Copies the message of each finding of `source_output` to the finding of the same rule at the same place.
    /// `source_output` is what the reader produces for the same comment without the masks of the ignore patterns.
    pub(crate) fn copy_messages_of(&mut self, source_output: &Self) {
        for finding in &mut self.findings {
            let source_finding = source_output.findings.iter().find(|source_finding| {
                (source_finding.line, source_finding.column, source_finding.rule_id)
                    == (finding.line, finding.column, finding.rule_id)
            });
            if let Some(source_finding) = source_finding {
                finding.message = source_finding.message.clone();
            }
        }
    }
}

/// Reports whether `text` is a tag name of CommonMark 0.31.2 (6.6).
fn is_html_tag_name(text: &str) -> bool {
    text.starts_with(|ch: char| ch.is_ascii_alphabetic())
        && text.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
}

/// For each line, these ranges contain the text that an ignore pattern replaced with blanks before the reader ran.
/// Each range starts at that text, and ends at the next byte that the reader sees as text.
pub(crate) type BlankedRanges = BTreeMap<LineNumber, Vec<Range<ByteInLine>>>;

/// For each line, these ranges contain the text that `token-ignores` replaced with a word before the reader ran.
pub(crate) type MaskedRanges = BTreeMap<LineNumber, Vec<Range<ByteInLine>>>;

/// Returns, for each line of `runs`, the offset of its first non-blank character whose place `is_content` accepts.
fn content_starts_of(runs: &[Run], is_content: impl Fn(Place) -> bool) -> BTreeMap<LineNumber, ByteInLine> {
    let mut content_starts: BTreeMap<LineNumber, ByteInLine> = BTreeMap::new();
    for run in runs {
        for (offset, _) in run.text.char_indices().filter(|(_, ch)| !matches!(ch, ' ' | '\t')) {
            if let Some(place) = run.places.get(offset).copied().flatten().filter(|&place| is_content(place)) {
                let content_start = content_starts.entry(place.line).or_insert(place.offset);
                *content_start = place.offset.min(*content_start);
            }
        }
    }
    content_starts
}

pub(crate) fn assign_lead(blocks: &mut [Block], lead: &Arc<BlockLead>) {
    for block in blocks {
        block.lead = Arc::clone(lead);
    }
}

/// This enum is the syntax that a parser read a block in, where the syntax decides a finding or its message.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Syntax {
    /// `markdown-dialect` reads the prose of CommonMark and GFM.
    CommonMark,
    /// `javadoc-markdown-in-html` reads the prose of a traditional Javadoc comment, which is HTML.
    JavadocHtml,
    /// An HTML block of Markdown marks code with an element, because GFM reads no code span in it.
    Html,
    #[default]
    Other,
}

/// This enum states how a format marks a part of a sentence as code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CodeMark {
    /// This is a code span of Markdown.
    Backticks,
    /// This is an inline literal of reStructuredText, where single backticks mark interpreted text.
    DoubleBackticks,
    /// This is the inline tag `{@code}` of Javadoc.
    JavadocTag,
    /// This is the element `<c>` of the XML documentation of C#.
    XmlElement,
    /// This is the element `<code>` of HTML.
    HtmlElement,
    /// This is a doc link of Go, which marks only an exported name, as `isName` of `go/doc/comment` requires.
    /// Go has no mark for other code in a sentence.
    GoDocLink,
}

impl CodeMark {
    /// Returns the notation that marks any text as code, for a message.
    /// It is `None` for a mark that accepts only some names.
    pub(crate) fn text_notation(self) -> Option<&'static str> {
        match self {
            Self::Backticks => Some("backticks"),
            Self::DoubleBackticks => Some("double backticks"),
            Self::JavadocTag => Some("{@code ...}"),
            Self::XmlElement => Some("<c>...</c>"),
            Self::HtmlElement => Some("<code>...</code>"),
            Self::GoDocLink => None,
        }
    }

    /// Returns the notation that marks the name of code `name`, for a message.
    /// It is `None` if the mark does not accept the name.
    pub(crate) fn name_notation(self, name: &str) -> Option<Cow<'static, str>> {
        if self != Self::GoDocLink {
            return self.text_notation().map(Cow::Borrowed);
        }
        let linked_name = name.strip_suffix("()").unwrap_or(name);
        let is_exported_name = linked_name.starts_with(|ch: char| ch.is_ascii_uppercase())
            && linked_name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
        is_exported_name.then(|| Cow::Owned(format!("a doc link, [{linked_name}]")))
    }
}

impl Block {
    pub(crate) fn new(scope: Scope) -> Self {
        Self { scope, runs: Vec::new(), syntax: Syntax::Other, lead: Arc::default() }
    }

    /// Returns a block whose `runs` contain each byte of its lines, and that no container contains.
    pub(crate) fn of_runs(scope: Scope, runs: Vec<Run>) -> Self {
        Self { lead: Arc::new(BlockLead::of_runs(&runs)), runs, ..Self::new(scope) }
    }

    /// Returns a block that a parser of CommonMark or GFM read.
    pub(crate) fn commonmark(scope: Scope) -> Self {
        Self { syntax: Syntax::CommonMark, ..Self::new(scope) }
    }

    /// Replaces the runs of the block with `runs`, which contain the text that the reader removed before the parser.
    ///
    /// Such text can contain a line feed, so the parser reads two source lines as one.
    /// The lead of the parser then has no entry for the second line, and `source_content_starts` provides it.
    /// That map contains the start of each line of the text before the reader removed a part of it.
    /// The doc tool reads the removed text as written, so a marker of a container on the second line is content.
    pub(crate) fn restore_runs(&mut self, runs: Vec<Run>, source_content_starts: &BTreeMap<LineNumber, ByteInLine>) {
        let joined_content_starts: Vec<(LineNumber, ByteInLine)> = runs
            .iter()
            .flat_map(|run| run.places.iter().flatten())
            .filter(|place| !self.lead.content_starts.contains_key(&place.line))
            .filter_map(|place| source_content_starts.get(&place.line).map(|&start| (place.line, start)))
            .collect();
        if !joined_content_starts.is_empty() {
            Arc::make_mut(&mut self.lead).content_starts.extend(joined_content_starts);
        }
        self.runs = runs;
    }

    /// Reports whether a character of a prose run of the block is not whitespace.
    pub(crate) fn contains_prose(&self) -> bool {
        self.runs.iter().any(|run| run.kind == Kind::Prose && run.text.chars().any(|ch| !ch.is_whitespace()))
    }

    /// Ends the line of the block with a break of `break_kind`.
    /// If the last run other than `Kind::Dropped` is already a break, this method adds no second break.
    /// A `<br>` before the line feed of its line is such a case.
    /// If either break is hard, the output preserves the break, so this method records a single hard break.
    pub(crate) fn end_line(&mut self, break_kind: Break) {
        match self.runs.iter_mut().rev().find(|run| run.kind != Kind::Dropped) {
            Some(run) if run.kind.is_break() => {
                if break_kind == Break::Hard {
                    run.kind = Kind::Break(Break::Hard);
                }
            }
            _ => self.runs.push(if break_kind == Break::Hard { Run::hard_break() } else { Run::soft_break() }),
        }
    }
}

/// This struct contains the blocks of one list, as indices into `ReaderOutput::blocks`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct BlockList {
    /// This is the paragraph right before the list.
    pub(crate) lead_block_index: Option<usize>,
    /// This contains the first block of each item that starts with a paragraph.
    pub(crate) item_block_indices: Vec<usize>,
}

/// This enum states why text of a line is not prose, for the rules that read such a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Skip {
    /// The line is code, such as a line of a code block, which `line-length` does not measure.
    /// A reader also marks a line that contains both code and prose, and `parse` removes that mark.
    Code,
    /// The line of a plain comment is a banner, which `banner` reports.
    Banner,
    /// The line of a plain comment contains only a short run of a marker character, such as the `*` of `/**`.
    /// No rule reports it.
    Decoration,
    /// The line of a plain comment is in a table, which `aligned` reports.
    Aligned,
    /// The line of a plain comment has the form of code, which `code-like-comment` reports.
    CodeLike,
    /// The line is in a table of a document or a doc comment, which `table` reports.
    /// Prose can precede or follow the table on the line.
    Table,
}

/// This struct contains everything a reader extracts from one text.
/// The text is a comment, a group of comments that a reader reads as one, a document or a commit message.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ReaderOutput {
    /// This contains the blocks in the order that the reader produces them.
    /// This order can differ from the order of the source.
    /// For example, the reader of JSDoc places the alt text of an image after the blocks around it.
    pub(crate) blocks: Vec<Block>,
    pub(crate) lists: Vec<BlockList>,
    /// This stores, for each line number, why text of the line is not prose, where a rule reads that reason.
    pub(crate) skips: BTreeMap<LineNumber, Skip>,
    /// This stores, for each line number, the markup that can contain a directive.
    /// Examples are an HTML comment of Markdown and a line of the value of a tag.
    pub(crate) markup: BTreeMap<LineNumber, Vec<String>>,
    /// These are the HTML tags in prose, because a block retains no trace of a tag.
    /// A reader of Markdown adds no tag of an HTML block, because the text of such a block is HTML.
    pub(crate) html_tags: Vec<HtmlTag>,
    /// This contains the findings of the parse layer on the comment itself, such as a tag that does not close.
    /// The blocks retain no trace of such a fault, so no rule can find it.
    pub(crate) findings: Vec<Finding>,
    /// This is true when the parser of the format links bare URLs or email addresses itself.
    /// The reader then marks each autolink that the grammar of the parser finds as code.
    /// A form that the grammar does not link stays prose.
    /// When this is false, the unit step masks each bare URL and email address as the extended autolinks of GFM do.
    pub(crate) links_bare_urls: bool,
    /// This contains what the judgment of the shape decided for each row of a plain comment, in source order.
    /// `tersely debug judge` prints it, and no rule reads it.
    pub(crate) judged_rows: Vec<JudgedRow>,
}

/// This struct is what the judgment of the shape decided for one row of a plain comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct JudgedRow {
    pub(crate) comment_first_line: LineNumber,
    pub(crate) line_number: LineNumber,
    /// This is the byte range in the source line of the text that the judgment reads.
    pub(crate) text_range: Range<ByteInLine>,
    /// This is true for a row of a doc comment that the reader of plain comments reads.
    pub(crate) is_doc_comment: bool,
    /// This is true when the row reached the judgment.
    /// In that case, no earlier test settled the row and the row contains text.
    pub(crate) reached_judgment: bool,
    /// This is true when the projection places the row in a table.
    /// The strata of `tests/judge` read it, and they do not depend on the other tables that `aligned` reports.
    pub(crate) is_in_aligned_table: bool,
    /// The judgment assigned this skip to the row.
    /// A table corresponds to `Aligned` and code to `CodeLike`.
    pub(crate) skip: Option<Skip>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outcome::diagnostic::Severity;
    use crate::text::position::CharColumn;

    #[test]
    fn append_retains_the_lists_on_their_blocks_and_the_markup_of_both_outputs() {
        let output_of = |list: BlockList, skip: Skip, comment: &'static str| ReaderOutput {
            blocks: vec![Block::new(Scope::Paragraph), Block::new(Scope::ListItem)],
            lists: vec![list],
            skips: [(LineNumber::FIRST, skip)].into(),
            markup: [(LineNumber::FIRST, vec![comment.to_string()])].into(),
            findings: vec![Finding::new(LineNumber::FIRST, "table", comment, Severity::Error, CharColumn::FIRST)],
            ..ReaderOutput::default()
        };
        let list = BlockList { lead_block_index: Some(0), item_block_indices: vec![1] };
        let mut output = output_of(list.clone(), Skip::Code, "<!-- a -->");
        output.append(output_of(list.clone(), Skip::Table, "<!-- b -->"));
        assert_eq!(output.blocks.len(), 4);
        assert_eq!(output.lists, [list, BlockList { lead_block_index: Some(2), item_block_indices: vec![3] }]);
        assert_eq!(output.skips, [(LineNumber::FIRST, Skip::Table)].into());
        assert_eq!(output.markup[&LineNumber::FIRST], ["<!-- a -->", "<!-- b -->"]);
        let messages: Vec<&str> = output.findings.iter().map(|finding| finding.message.as_ref()).collect();
        assert_eq!(messages, ["<!-- a -->", "<!-- b -->"]);
    }

    #[test]
    fn each_line_of_a_value_is_the_markup_of_its_source_line() {
        let text = "1.2\n\ntersely-on";
        let mut places = vec![Some(Place::new(LineNumber::new(4), ByteInLine::ZERO)); 3];
        places.extend([None, None]);
        places.extend(vec![Some(Place::new(LineNumber::new(6), ByteInLine::ZERO)); 10]);
        let mut output = ReaderOutput::default();
        output.add_value_lines(text, &places);
        let lines = [(4, "1.2"), (6, "tersely-on")];
        assert_eq!(output.markup, lines.map(|(number, line)| (LineNumber::new(number), vec![line.to_string()])).into());
    }

    #[test]
    fn only_a_line_of_code_with_a_character_of_prose_loses_its_skip() {
        let run_on = |number: usize, kind: Kind, text: &str| {
            let place = Place::new(LineNumber::new(number), ByteInLine::ZERO);
            Run::new(kind, text.to_string(), vec![Some(place); text.len()])
        };
        let runs = vec![
            run_on(1, Kind::Prose, "Text."),
            run_on(2, Kind::Prose, " \t"),
            run_on(3, Kind::Masked, "code"),
            run_on(4, Kind::Prose, "Text."),
        ];
        let skips = [(1, Skip::Code), (2, Skip::Code), (3, Skip::Code), (4, Skip::Table)];
        let mut output = ReaderOutput {
            blocks: vec![Block::of_runs(Scope::Paragraph, runs)],
            skips: skips.map(|(number, skip)| (LineNumber::new(number), skip)).into(),
            ..ReaderOutput::default()
        };
        output.remove_code_skips_of_prose_lines();
        let retained_skips = [(2, Skip::Code), (3, Skip::Code), (4, Skip::Table)];
        assert_eq!(output.skips, retained_skips.map(|(number, skip)| (LineNumber::new(number), skip)).into());
    }
}
