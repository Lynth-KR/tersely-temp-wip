// SPDX-License-Identifier: MIT
//! The comment layer reads the lines of a comment after its reader, and decides what `units` derives from each line.
//!
//! It reads the bytes of prose and of code on each source line, in the order of the source.
//! The text of a code span opens no directive and no tag.
//! It divides the lines of prose into segments, and no unit extends past the end of its segment.
//! The comment layer decides four things for each line:
//!
//! - A line that opens with `tersely-` and a kind, such as `tersely-ignore`, contains a directive of Tersely.
//!   The line produces no unit here, and the parse layer adds the reason of the directive as a unit after this layer.
//! - A line that contains a license marker, such as `SPDX-License-Identifier:`, contains no prose.
//! - A directive of another tool, such as `noqa: E501`, becomes blanks.
//!   If the directive needs no reason, such as `fmt: on`, its whole line contains no prose instead.
//!   A directive of another tool that opens the line ends the segment before it.
//!   The text after such a directive opens a paragraph with a tag.
//! - A tag that opens the line ends the segment before it.
//!   A tag is a tag of the project, a comment annotation or the marker of a note of `go/doc`.
//!   A line tag also consumes the rest of its line.
//!   The content of a paragraph tag opens a paragraph with the tag.

mod tools;

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use crate::text::position::{ByteInLine, LineNumber};

use super::extract::Comment;
use super::ir::blocks::{CodeMark, Kind, ReaderOutput};
use super::ir::map::{RawLine, Tag};
use super::ir::units::{Decisions, LineDecision};
use super::line_opening::{AnnotationCandidate, CODE, Opening, Tags, annotation_candidate, opening};
use super::tool_directives::{LineToolDirectives, ToolDirectiveMatches};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum DirectivePlacement {
    /// The directive occupies its line without preceding prose.
    #[default]
    Standalone,
    /// The directive follows prose on the same line.
    /// `trailing_range` is the source-line byte range that line-width measurement removes.
    /// It is `None` when the directive starts below its `<!--`, or when other text follows the directive.
    /// A block comment closer and the backslash of a hard line break are not such text.
    Inline { trailing_range: Option<Range<ByteInLine>> },
}

/// This is a directive of Tersely, such as `tersely-off[modals]: the text quotes a style guide`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Directive {
    /// This is the 1-based number of its source line.
    pub(crate) number: LineNumber,
    /// This is the text of the directive from `tersely`, without the blanks at its ends.
    /// In the text of a comment line, it runs to the end of the prose of the line.
    /// In the markup of a doc comment, such as `<!-- tersely-… -->`, it ends before the closer of the markup.
    pub(crate) text: String,
    pub(crate) placement: DirectivePlacement,
}

impl Directive {
    #[must_use]
    pub(crate) fn standalone(number: LineNumber, text: String) -> Self {
        Self { number, text, placement: DirectivePlacement::Standalone }
    }

    #[must_use]
    pub(crate) const fn is_inline(&self) -> bool {
        matches!(self.placement, DirectivePlacement::Inline { .. })
    }

    /// Returns the byte range in the source line to remove when measuring line width for an inline directive.
    #[must_use]
    pub(crate) fn trailing_range(&self) -> Option<Range<ByteInLine>> {
        match &self.placement {
            DirectivePlacement::Standalone => None,
            DirectivePlacement::Inline { trailing_range } => trailing_range.clone(),
        }
    }
}

/// This enum describes what follows the head of a comment annotation on its line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AnnotationSeparator {
    /// A colon and non-whitespace text follow the head, such as `TODO: text` or `TODO:text`.
    ColonWithText { has_blank_after: bool },
    /// A colon follows the head with no text after it on this line, such as `TODO:`.
    ColonAlone,
    /// Whitespace and text follow the head with no colon, such as `TODO retry`.
    Whitespace {
        /// This is true when the text after the whitespace starts with an alphanumeric character.
        starts_with_alphanumeric: bool,
    },
    /// Neither a colon nor non-whitespace text follows the head on its line, such as `TODO`.
    None,
}

/// This struct records a comment annotation that the comment layer found in the prose of a comment.
/// Each range contains bytes of the source line.
/// It is `None` when inline markup or escapes break contiguity between the parsed text and the source bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Annotation {
    pub(crate) number: LineNumber,
    pub(crate) keyword_start: ByteInLine,
    pub(crate) keyword: String,
    /// This is the end of the keyword and its optional `(owner)` suffix, without any trailing colon.
    pub(crate) head_end: ByteInLine,
    pub(crate) separator: AnnotationSeparator,
    /// This is true when the next line continues this annotation in the same prose segment.
    pub(crate) has_continuation_line: bool,
    /// This is true when `keyword` is uppercase and a non-empty `(owner)` suffix follows it on a line where `go/doc`
    /// reads a note marker.
    pub(crate) is_go_note: bool,
    pub(crate) keyword_range: Option<Range<ByteInLine>>,
    pub(crate) head_range: Option<Range<ByteInLine>>,
    /// This is also `None` when no colon follows the head.
    pub(crate) head_with_colon_range: Option<Range<ByteInLine>>,
}

/// This struct stores an annotation captured during `decide_line` until `decide` resolves continuation lines.
struct PendingAnnotation {
    annotation: Annotation,
    segment_index: usize,
}

/// This struct stores what the comment layer decides for the comments that one reader reads as one text.
#[derive(Clone, Debug, Default)]
pub(crate) struct CommentLayer {
    /// This stores the `LineDecision` of each line of prose, by line number.
    lines: BTreeMap<LineNumber, LineDecision>,
    segment_tags: Vec<Tag>,
    raw_lines: Arc<BTreeMap<LineNumber, RawLine>>,
    pub(crate) directives: Vec<Directive>,
    pub(crate) annotations: Vec<Annotation>,
}

impl CommentLayer {
    /// Returns the decisions that `units` reads for a format that marks code with `code_mark`.
    pub(crate) fn decisions(&self, code_mark: Option<CodeMark>) -> Decisions<'_> {
        Decisions {
            lines: &self.lines,
            segment_tags: &self.segment_tags,
            raw_lines: Arc::clone(&self.raw_lines),
            code_mark,
        }
    }
}

/// This struct is the text of the prose and the code of one source line, with the offset in the line of each byte.
#[derive(Default)]
struct LineText {
    text: String,
    offsets: Vec<ByteInLine>,
    /// This is the offset after the last byte of prose or of code on the line.
    end: ByteInLine,
}

impl LineText {
    /// Returns the offset in the line of the byte `byte_offset` of `text`.
    fn offset(&self, byte_offset: usize) -> ByteInLine {
        self.offsets.get(byte_offset).copied().unwrap_or(self.end)
    }
}

fn line_texts(output: &ReaderOutput) -> BTreeMap<LineNumber, LineText> {
    let mut chars_by_line: BTreeMap<LineNumber, Vec<(ByteInLine, char, Kind)>> = BTreeMap::new();
    for run in output.blocks.iter().flat_map(|block| &block.runs) {
        for (byte_offset, ch) in run.text.char_indices() {
            if let Some(place) = run.places.get(byte_offset).copied().flatten() {
                chars_by_line.entry(place.line).or_default().push((place.offset, ch, run.kind));
            }
        }
    }
    let mut lines = BTreeMap::new();
    for (line_number, mut chars) in chars_by_line {
        chars.sort_by_key(|&(offset, _, _)| offset);
        let mut line = LineText::default();
        for (offset, ch, kind) in chars {
            let ch = match kind {
                Kind::Prose => ch,
                Kind::Masked => CODE,
                Kind::Dropped | Kind::Break(_) => continue,
            };
            line.text.push(ch);
            line.offsets.resize(line.text.len(), offset);
            line.end = offset + ch.len_utf8();
        }
        lines.insert(line_number, line);
    }
    lines
}

/// This struct builds the decisions of the comments that the reader read as one, one line at a time.
struct LayerBuilder<'a> {
    /// These are the comments that the reader read as one, such as a group of Go doc comments.
    comments: &'a [&'a Comment],
    /// This is the range of the uncommented text of each line, which bounds the raw text of the line.
    uncommented_ranges: &'a BTreeMap<LineNumber, Range<ByteInLine>>,
    tool_directives: &'a ToolDirectiveMatches,
    layer: CommentLayer,
    raw_lines: BTreeMap<LineNumber, RawLine>,
    pending_annotations: Vec<PendingAnnotation>,
    /// This is the segment that the next line of prose joins, or `None` when that line opens a new one.
    current_segment: Option<usize>,
}

impl LayerBuilder<'_> {
    /// Ends the segment, so the next line of prose opens a new one.
    fn end_segment(&mut self) {
        self.current_segment = None;
    }

    /// Opens a segment with `tag`, and returns its index.
    fn open_segment(&mut self, tag: Tag) -> usize {
        let segment_index = self.layer.segment_tags.len();
        self.layer.segment_tags.push(tag);
        self.current_segment = Some(segment_index);
        segment_index
    }

    /// Adds the line `line_number` to the current segment, without its bytes before `prose_start`.
    /// Returns the index of that segment.
    fn add_prose_line(
        &mut self,
        line_number: LineNumber,
        prose_start: ByteInLine,
        blanked_offsets: Vec<ByteInLine>,
    ) -> usize {
        let segment_index = self.current_segment.unwrap_or_else(|| self.open_segment(Tag::None));
        let decision = LineDecision { segment: segment_index, prose_start, blanked_offsets };
        self.layer.lines.insert(line_number, decision);
        // The raw text of a line is its uncommented text without the head of a tag.
        // Each byte of the reader output is on a line of the comments.
        // So each line that the layer adds has its uncommented text.
        if let Some(uncommented_range) = self.uncommented_ranges.get(&line_number) {
            let raw_start = uncommented_range.start.max(prose_start);
            if let Some(text) = self.comment_text(line_number, raw_start, uncommented_range.end) {
                self.raw_lines.insert(line_number, RawLine { text, start: raw_start });
            }
        }
        segment_index
    }

    /// Returns the text of the comments on the line `line_number` from the offset `start` to `end`.
    /// The text contains the masks of the ignore patterns.
    /// Several comments can share a line, so this function places the text of each comment at its offset in the line.
    /// The bytes between two comments, such as the blanks between `*/` and `/*`, are not part of a comment.
    /// A blank replaces each such byte, so each offset remains the offset in the source line.
    fn comment_text(&self, line_number: LineNumber, start: ByteInLine, end: ByteInLine) -> Option<String> {
        let matching_lines: Vec<&super::extract::Line> =
            self.comments.iter().flat_map(|comment| &comment.lines).filter(|line| line.number == line_number).collect();
        let base = matching_lines.iter().map(|line| line.start.get()).min()?;
        let line_end = matching_lines.iter().map(|line| line.end().get()).max()?;
        let mut bytes = vec![b' '; line_end - base];
        for line in &matching_lines {
            bytes[line.start.get() - base..line.end().get() - base].copy_from_slice(line.text_with_syntax.as_bytes());
        }
        let text = String::from_utf8(bytes).ok()?;
        let slice_start = start.get().checked_sub(base)?;
        let slice_end = end.get().saturating_sub(base);
        text.get(slice_start..slice_end.max(slice_start)).map(str::to_string)
    }

    fn reads_go_note(&self, line_number: LineNumber, tags: &Tags) -> bool {
        self.comments.iter().any(|comment| {
            comment
                .lines
                .iter()
                .position(|row| row.number == line_number)
                .is_some_and(|line_index| tags.reads_note_at(comment, line_index))
        })
    }

    /// Returns the source byte range of `expected_text` from `start`, when the comment text there matches it.
    fn contiguous_range(
        &self,
        line_number: LineNumber,
        start: ByteInLine,
        expected_text: &str,
    ) -> Option<Range<ByteInLine>> {
        let end = start + expected_text.len();
        (self.comment_text(line_number, start, end).as_deref() == Some(expected_text)).then_some(start..end)
    }

    /// Reports whether a standalone keyword at `keyword_start..keyword_start + head_len` appears directly between
    /// matching inline markup delimiters in the uncommented text.
    /// Examples are `[BUG](url)`, `*TODO*`, `_TODO_` and `~~TODO~~`.
    fn is_wrapped_in_inline_markup(&self, line_number: LineNumber, keyword_start: ByteInLine, head_len: usize) -> bool {
        let Some(uncommented_range) = self.uncommented_ranges.get(&line_number) else {
            return false;
        };
        // Only comment syntax, or no text, precedes the uncommented text.
        // Without this test, the two `*` of `/*TODO*/` count as emphasis.
        // The subtraction below also underflows for a keyword in the first column, as in a docstring.
        if keyword_start <= uncommented_range.start {
            return false;
        }
        let preceding_text = self.comment_text(line_number, ByteInLine::new(keyword_start.get() - 1), keyword_start);
        let head_end = keyword_start + head_len;
        let following_text = self.comment_text(line_number, head_end, head_end + 1);
        matches!(
            (preceding_text.as_deref(), following_text.as_deref()),
            (Some("["), Some("]")) | (Some("*"), Some("*")) | (Some("_"), Some("_")) | (Some("~"), Some("~"))
        )
    }

    /// Parses a comment annotation candidate on `line_number` when `line` opens with one.
    fn parse_annotation(
        &self,
        line_number: LineNumber,
        line: &LineText,
        content_start: usize,
        reads_go_note: bool,
    ) -> Option<Annotation> {
        let content = &line.text[content_start..];
        let candidate = annotation_candidate(content)?;
        let keyword_start = line.offset(content_start);
        let head_len = candidate.head.len();
        let separator = parse_annotation_separator(&candidate);
        // Inline markup between the head and whitespace marks link or emphasis prose, not a colonless annotation.
        // Examples are `[BUG](url) explains` and `**NOTE** that ...`.
        if matches!(separator, AnnotationSeparator::Whitespace { .. })
            && line.offset(content_start + head_len) != keyword_start + head_len
        {
            return None;
        }
        // A standalone word wrapped in inline markup, such as `[BUG](url)` or `*TODO*`, is not an empty annotation.
        if separator == AnnotationSeparator::None
            && self.is_wrapped_in_inline_markup(line_number, keyword_start, head_len)
        {
            return None;
        }
        let head_with_colon_range =
            matches!(separator, AnnotationSeparator::ColonWithText { .. } | AnnotationSeparator::ColonAlone)
                .then(|| self.contiguous_range(line_number, keyword_start, &content[..=head_len]))
                .flatten();
        Some(Annotation {
            number: line_number,
            keyword_start,
            keyword: candidate.keyword.to_string(),
            // The last byte of the head is a letter or a `)`.
            head_end: line.offset(content_start + head_len - 1) + 1,
            separator,
            has_continuation_line: false,
            is_go_note: reads_go_note
                && candidate.has_uppercase_keyword
                && candidate.owner.is_some_and(|owner| !owner.is_empty()),
            keyword_range: self.contiguous_range(line_number, keyword_start, candidate.keyword),
            head_range: self.contiguous_range(line_number, keyword_start, candidate.head),
            head_with_colon_range,
        })
    }

    fn decide_line(&mut self, line_number: LineNumber, line: &LineText, tags: &Tags) {
        let text = line.text.as_str();
        let reads_go_note = self.reads_go_note(line_number, tags);
        let tool_ranges = match tools::project_tool_directives(self.tool_directives, line_number, line) {
            LineToolDirectives::SkipLine => return self.end_segment(),
            LineToolDirectives::MaskRanges(ranges) => ranges,
        };
        let content_start = text.len() - text.trim_start().len();
        let starts_with_tool_directive = tool_ranges.iter().any(|range| range.start == content_start);
        let line_opening = opening(text, tags, reads_go_note, tool_ranges);
        // `opening` retains a leading tool directive inside `line.text` and returns `Opening::ProseAfter`.
        // Skipping lines that start with a tool directive prevents `parse_annotation` from reading that directive text.
        let annotation = (!matches!(line_opening.kind, Opening::Directive(_) | Opening::NoProse | Opening::LineTag)
            && !starts_with_tool_directive)
            .then(|| self.parse_annotation(line_number, line, content_start, reads_go_note))
            .flatten();
        let prose_start = match line_opening.kind {
            Opening::Directive(directive_start) => {
                let source_start = line.offset(directive_start);
                let directive_text =
                    self.comment_text(line_number, source_start, line.end).unwrap_or_default().trim().to_string();
                self.layer.directives.push(Directive::standalone(line_number, directive_text));
                return self.end_segment();
            }
            Opening::NoProse | Opening::LineTag => return self.end_segment(),
            Opening::ProseAfter(prose_offset) => {
                let segment_index = self.open_segment(Tag::AtStart);
                if text[prose_offset..].trim().is_empty() {
                    if let Some(annotation) = annotation {
                        self.pending_annotations.push(PendingAnnotation { annotation, segment_index });
                    }
                    return;
                }
                line.offset(prose_offset)
            }
            // A line whose only text is markup that the reader drops, such as `<see>` of XML doc, ends no segment.
            Opening::Prose if text.trim().is_empty() => return,
            Opening::Prose => ByteInLine::ZERO,
        };
        let blanked_offsets =
            line_opening.blanked_ranges.into_iter().flatten().map(|byte_offset| line.offset(byte_offset)).collect();
        let segment_index = self.add_prose_line(line_number, prose_start, blanked_offsets);
        if let Some(annotation) = annotation {
            self.pending_annotations.push(PendingAnnotation { annotation, segment_index });
        }
    }
}

/// Decides each line of the comments `comments` with the tags of the project `tags`.
/// The reader of `comments` produced `output` for all of them.
pub(crate) fn decide(
    comments: &[&Comment],
    output: &ReaderOutput,
    tags: &Tags,
    tool_directives: &ToolDirectiveMatches,
) -> CommentLayer {
    // Several comments can share a line, as in a group of Go comments.
    // The range of such a line extends from the uncommented text of its first comment to that of its last.
    // So the raw text of the line contains the prose of each of its comments.
    let mut uncommented_ranges: BTreeMap<LineNumber, Range<ByteInLine>> = BTreeMap::new();
    for comment in comments {
        for line in &comment.lines {
            let Range { start, end } = line.source_range_of(&line.uncommented);
            let hull = uncommented_ranges.entry(line.number).or_insert(start..end);
            hull.start = hull.start.min(start);
            hull.end = hull.end.max(end);
        }
    }
    let mut builder = LayerBuilder {
        comments,
        uncommented_ranges: &uncommented_ranges,
        tool_directives,
        layer: CommentLayer::default(),
        raw_lines: BTreeMap::new(),
        pending_annotations: Vec::new(),
        current_segment: None,
    };
    for (line_number, line) in &line_texts(output) {
        builder.decide_line(*line_number, line, tags);
    }
    let annotation_line_numbers: BTreeSet<LineNumber> =
        builder.pending_annotations.iter().map(|pending| pending.annotation.number).collect();
    for pending in builder.pending_annotations {
        let mut annotation = pending.annotation;
        let next_number = annotation.number.next();
        // A malformed annotation, such as `todo:` or colonless `TODO`, remains in the preceding prose segment.
        // Excluding lines in `annotation_line_numbers` prevents a second annotation from counting as continuation text.
        annotation.has_continuation_line = !annotation_line_numbers.contains(&next_number)
            && builder.layer.lines.get(&next_number).is_some_and(|decision| decision.segment == pending.segment_index);
        builder.layer.annotations.push(annotation);
    }
    let mut layer = builder.layer;
    layer.raw_lines = Arc::new(builder.raw_lines);
    layer
}

fn parse_annotation_separator(candidate: &AnnotationCandidate<'_>) -> AnnotationSeparator {
    if let Some(text_after_colon) = candidate.rest.strip_prefix(':') {
        if text_after_colon.trim().is_empty() {
            AnnotationSeparator::ColonAlone
        } else {
            AnnotationSeparator::ColonWithText { has_blank_after: text_after_colon.starts_with(char::is_whitespace) }
        }
    } else if candidate.rest.trim().is_empty() {
        AnnotationSeparator::None
    } else {
        let starts_with_alphanumeric = candidate.rest.trim_start().starts_with(char::is_alphanumeric);
        AnnotationSeparator::Whitespace { starts_with_alphanumeric }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::comments_of;
    use crate::parse::doc_comments::ProjectTags;
    use crate::parse::doc_comments::doxygen;
    use crate::parse::ir::map::{Place, ProseMap, Scope};
    use crate::parse::ir::units::units;

    /// Reads each comment of the C++ source `text` with Doxygen and the comment layer.
    fn read_doxygen_comments(text: &str, tags: &Tags) -> (ProseMap, Vec<Directive>) {
        let mut prose_map = ProseMap::default();
        let mut directives = Vec::new();
        let comments = comments_of("a.hpp", text).unwrap_or_default();
        let tool_directives = crate::parse::tool_directives::read_named("a.hpp", text, &comments);
        for comment in comments {
            let output = doxygen::read(&comment, &ProjectTags::default());
            let layer = decide(&[&comment], &output, tags, &tool_directives);
            prose_map.units.extend(units(&output, &layer.decisions(None)).units);
            directives.extend(layer.directives);
        }
        (prose_map, directives)
    }

    fn unit_texts(prose_map: &ProseMap) -> Vec<(&str, Tag)> {
        prose_map.units.iter().map(|unit| (unit.text.as_str(), unit.tag)).collect()
    }

    fn no_tags() -> Tags {
        Tags::new::<&str>(&[], &[])
    }

    #[test]
    fn a_directive_of_tersely_is_not_prose_and_retains_its_text() {
        let (prose_map, directives) = read_doxygen_comments(
            "/// Does it.\n/// tersely-ignore[modals]: quotes a guide.\n/// It must.\n/** tersely-off*/\nint f();\n",
            &no_tags(),
        );
        assert_eq!(unit_texts(&prose_map), [("Does it.", Tag::None), ("It must.", Tag::None)]);
        assert_eq!(
            directives,
            [
                Directive::standalone(LineNumber::new(2), "tersely-ignore[modals]: quotes a guide.".to_string()),
                Directive::standalone(LineNumber::new(4), "tersely-off".to_string()),
            ]
        );
    }

    #[test]
    fn a_directive_in_a_code_span_is_a_word_of_code() {
        let (prose_map, directives) =
            read_doxygen_comments("/// `tersely-off` turns the rules off.\nint f();\n", &no_tags());
        assert_eq!(unit_texts(&prose_map), [("*********** turns the rules off.", Tag::None)]);
        assert_eq!(directives, []);
    }

    #[test]
    fn a_license_line_contains_no_prose() {
        let (prose_map, _) =
            read_doxygen_comments("/// Does it.\n/// SPDX-License-Identifier: MIT\n/// More.\nint f();\n", &no_tags());
        assert_eq!(unit_texts(&prose_map), [("Does it.", Tag::None), ("More.", Tag::None)]);
    }

    #[test]
    fn a_directive_of_another_tool_becomes_blanks_or_opens_a_tagged_paragraph() {
        let text = "/// Keep NOLINT(x) here.\n/// NOLINT(x): the reason.\n/// Last.\nint f();\n";
        let (prose_map, _) = read_doxygen_comments(text, &no_tags());
        assert_eq!(unit_texts(&prose_map), [("Keep           here.", Tag::None), ("the reason.\nLast.", Tag::AtStart)]);
    }

    #[test]
    fn a_doc_comment_retains_its_prose_before_a_directive_of_another_tool_on_its_line() {
        let (prose_map, _) = read_doxygen_comments("/** Does it. */ // clang-format on\nint f();\n", &no_tags());
        assert_eq!(unit_texts(&prose_map).first(), Some(&("Does it.", Tag::None)));
    }

    #[test]
    fn a_yard_comment_retains_its_prose_around_a_directive_of_rdoc() {
        let text = "# Text g.\n# :nodoc:\n# More g.\n# :stopdoc:\ndef g; end\ndef h; end # :nodoc: all\n";
        let (yard_tags, tags) = (ProjectTags::default(), no_tags());
        let mut prose_map = ProseMap::default();
        let comments = comments_of("a.rb", text).unwrap_or_default();
        let tool_directives = crate::parse::tool_directives::read_named("a.rb", text, &comments);
        for comment in comments {
            let output = crate::parse::doc_comments::yard::read(&comment, &yard_tags);
            prose_map
                .units
                .extend(units(&output, &decide(&[&comment], &output, &tags, &tool_directives).decisions(None)).units);
        }
        assert_eq!(unit_texts(&prose_map), [("Text g.", Tag::None), ("More g.", Tag::None)]);
    }

    #[test]
    fn a_tag_of_the_project_cuts_its_head_and_tags_its_paragraph() {
        let tags = Tags::new(&["Guide:"], &["Safety:", "contract"]);
        let text = "/// Does it.\n/// Safety: the pointer\n/// is valid.\n/// Guide: a/b.md\n/// @contract\n/// x holds.\nint f();\n";
        let (prose_map, _) = read_doxygen_comments(text, &tags);
        assert_eq!(
            unit_texts(&prose_map),
            [("Does it.", Tag::None), ("the pointer\nis valid.", Tag::AtStart), ("x holds.", Tag::AtStart),]
        );
        assert_eq!(prose_map.units[1].places()[0], Some(Place::on(2, 12)));
        let raw_line = &prose_map.units[1].raw_lines[&LineNumber::new(2)];
        assert_eq!((raw_line.text.as_str(), raw_line.start), ("the pointer", ByteInLine::new(12)));
        assert_eq!(prose_map.units[1].scope, Scope::Paragraph);
    }

    #[test]
    fn a_tag_of_the_project_applies_only_to_the_text_that_the_format_leaves() {
        // Doxygen reads `@overload` as its own command, so its line contains no prose to tag.
        let (prose_map, _) = read_doxygen_comments(
            "/// @overload\n/// Returns the value.\nint f();\n",
            &Tags::new::<&str>(&[], &["overload"]),
        );
        assert_eq!(unit_texts(&prose_map), [("Returns the value.", Tag::None)]);
    }

    #[test]
    fn a_line_whose_text_the_reader_drops_ends_no_run() {
        let text = "/// <summary>\n/// The values are in the\n/// <see href=\"https://example.com/guide\">\n/// guide\n\
                    /// </see> of the service.\n/// </summary>\nclass A {}\n";
        let parsed = crate::parse::parse_named("a.cs", text, &crate::parse::Settings::defaults()).unwrap_or_default();
        let unit_texts: Vec<String> = parsed.prose.units.into_iter().map(|unit| unit.text).collect();
        assert_eq!(unit_texts, ["The values are in the\nguide\nof the service."]);
    }
}
