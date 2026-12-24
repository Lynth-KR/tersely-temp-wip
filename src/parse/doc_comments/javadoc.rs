// SPDX-License-Identifier: MIT
//! This module is the reader of the Javadoc comments of Java: the traditional comments `/** */` and the Markdown
//! comments `///`.
//!
//! Java projects, also projects that start today, write their doc comments as `/** */` with HTML.
//! Java projects also write them in the newer form, `///` with Markdown (JEP 467), so the reader reads both.
//!
//! It ports no tool, because the license of javac and of javadoc forbids it, and nobody read their source.
//! A scanner of its own finds the margin, the parts, the block tags and the inline tags.
//! It follows the grammar of tags in the doc comment spec of the standard doclet.
//! Where the spec does not decide a case, a run of javadoc 25.0.5.1 on a small input decides it.
//! Where the spec describes a case and javadoc 25.0.5.1 differs, the reader follows the spec, and a comment says so.
//! A comment names what javadoc 25.0.5.1 produces, and a test contains the input.
//!
//! The reader replaces each inline tag with U+FFFC.
//! It passes the text of each part to the HTML grammar or to `comrak`.
//! JEP 467, section "API and implementation", passes a Markdown text to its parser in the same way.
//! The documentation of the module `placeholder` says why a parser needs a character in the place of a tag.
//! U+FFFC is the one character that the author did not write.
//! Two conditions constrain it.
//! After parsing, the bytes of each tag return to the place of the placeholder, with their places in the source.
//! Each byte of prose equals the byte of the source at its place, which the invariant test of the parse layer checks.
//! A character reference that `comrak` decodes in Markdown is the one exception: its character has the place of `&`.
//!
//! The text below, from `javadoc/README.md`, lists the places of prose that the reader recognizes.
//! That text also states why the reader recognizes them.
#![doc = include_str!("javadoc/README.md")]

mod reference;
mod scan;
mod text;

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use super::malformed_finding;
use crate::outcome::diagnostic::Finding;
use crate::parse::extract::Comment;
use crate::parse::ir::blocks::{
    Block, BlockLead, BlockList, Kind, ReaderOutput, Run, Skip, Syntax, assign_lead, mark_literal, push,
};
use crate::parse::ir::map::{Place, Scope};
use crate::parse::markdown::placeholder::{fill_placeholders, push_placeholder};
use crate::parse::markdown::{Source, gfm, html, levels};
use crate::parse::nesting::{self, NestingOverflow};
use crate::text::position::{ByteInLine, LineNumber};

use super::{MatchCase, ProjectTags, TagList};
use scan::{CommentSyntax, InlineTag, ScanPiece, Scanner, is_blank, skip_blanks};

/// These are the HTML elements of Javadoc: the text of `pre` is not prose here, unlike in every other format.
/// The HTML standard calls the text of `pre` preformatted text, not code.
/// But Javadoc comments have put code in `pre` for so long that the practice works as a standard, so the reader treats
/// it as one.
const HTML: html::ElementPolicy = html::ElementPolicy { code: html::CODE, hidden: &["pre"] };

/// This enum is what the content of a tag becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TagContent {
    Prose,
    Code,
    Markup,
}

/// Returns how the project classifies the content of the tag `name`.
fn project_tag_content(tags: &ProjectTags, name: &str) -> Option<TagContent> {
    tags.list_of(name, MatchCase::Exact).map(|list| match list {
        TagList::Prose => TagContent::Prose,
        TagList::Code => TagContent::Code,
        TagList::Ignore => TagContent::Markup,
    })
}

/// These are the inline tags of the standard doclet, from the section "Standard Tags" of the spec.
/// A project cannot change their reading, because the tool reads them this way whatever the build adds.
const INLINE_TAGS: &[&str] = &[
    "code",
    "docRoot",
    "index",
    "inheritDoc",
    "link",
    "linkplain",
    "literal",
    "return",
    "snippet",
    "summary",
    "systemProperty",
    "value",
];

/// This enum is the value that opens the content of a block tag of the standard doclet.
/// A value is a name, a version or a reference, and is not a sentence, so it is markup.
/// The spec names each of them as a name, a version, a reference or a document, and not a sentence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BlockTagValue {
    /// The content is all prose.
    None,
    /// The value is an identifier, or `<` an identifier `>`, as after `@param`.
    Parameter,
    /// The value is a qualified name, as after `@throws`.
    Qualified,
    /// The value is an identifier and then a type, as after `@serialField`.
    Field,
    /// The value is the word `include` or `exclude` as the whole content, as after `@serial`.
    Serial,
    /// The content is all markup.
    All,
    /// The content is a reference or a string or an HTML element, and a label that is prose, as after `@see`.
    See,
    /// The content is a URL, and a title that is prose, as after `@spec`.
    Spec,
}

/// Returns the value of the block tag `name` of the standard doclet, or `None` for another name.
/// The sections "param", "throws", "`serialField`", "serial", "see" and "since" of the spec define the forms.
/// All of `@since`, `@version` and `@author` is a value: a name, a version or a release.
/// `@see` and `@spec` are a value and a label or a title, and the spec calls the label and the title text.
/// `@hidden` accepts no content, so the spec describes no text after it.
fn block_tag_value(name: &str) -> Option<BlockTagValue> {
    Some(match name {
        "param" => BlockTagValue::Parameter,
        "throws" | "exception" | "provides" | "uses" => BlockTagValue::Qualified,
        "serialField" => BlockTagValue::Field,
        "serial" => BlockTagValue::Serial,
        "return" | "deprecated" | "serialData" | "hidden" => BlockTagValue::None,
        "author" | "since" | "version" => BlockTagValue::All,
        "see" => BlockTagValue::See,
        "spec" => BlockTagValue::Spec,
        _ => return None,
    })
}

/// Reports whether `name` is a whole name of a tag as the scanner reads it, so that a tag of the project can match.
/// The setting `[doc-comments.javadoc]` accepts only such a name.
/// `a$b` matches nothing, because a name contains no `$`.
pub(crate) fn is_tag_name(name: &str) -> bool {
    scan::name_end(name, 0) == Some(name.len())
}

/// Reports whether the standard doclet reads `name` as a block tag or an inline tag of its own.
/// A tag of the project with such a name is an error of the configuration.
pub(crate) fn reads(name: &str) -> bool {
    block_tag_value(name).is_some() || INLINE_TAGS.contains(&name)
}

/// This is the Markdown of a Markdown comment: CommonMark with the tables of GFM, as the spec says in its section
/// "Markdown Content".
/// A reference with no definition is a link to a program element when its label has the shape of a reference.
/// javadoc 25.0.5.1 decodes no character reference in HTML, and commonmark-java does not decode one in an HTML block
/// either.
const MARKDOWN: gfm::Format = gfm::Format {
    extensions: gfm::ExtensionSet::Tables,
    reads_alerts: false,
    elements: HTML,
    decodes: gfm::decodes_nothing,
    names: Some(reference::is_reference),
};

/// Returns the blocks of the doc comment `comment` of Java.
/// Code can precede the comment on its line, as javadoc 25.0.5.1 reads it.
/// The main description and each block tag are separate parts, as the section "Block Tags" of the spec says.
/// So each part is a text of its own.
/// A link definition of Markdown applies only in its part, as the section "Inline tags and block tags" says.
pub(crate) fn read(comment: &Comment, tags: &ProjectTags) -> ReaderOutput {
    let source = text::source_of(comment);
    let syntax = if comment.form.is_line() { CommentSyntax::Markdown } else { CommentSyntax::Traditional };
    let code_ranges = if syntax == CommentSyntax::Markdown { markdown_code_ranges(&source.text) } else { Vec::new() };
    let mut reader = Reader {
        source: &source,
        content_starts: BlockLead::of_text(&source).content_starts,
        syntax,
        code_ranges,
        tags,
        output: ReaderOutput::default(),
        nesting_overflow: None,
    };
    let scan = match reader.scanner().parts() {
        Ok(scan) => scan,
        Err(overflow_offset) => {
            let overflow = NestingOverflow { place: source.place_near(overflow_offset) };
            return nesting::comment_output(&comment.lines, overflow, "inline tags");
        }
    };
    for (index, part) in scan.parts.into_iter().enumerate() {
        if index == 0 {
            reader.read_blocks(part);
        } else {
            reader.read_block_tag(part);
        }
    }
    if let Some(overflow) = reader.nesting_overflow {
        return nesting::comment_output(&comment.lines, overflow, "block quotes or lists");
    }
    let mut output = reader.output;
    if let Some(tag_start) = scan.unclosed_tag_start
        && let Some(place) = source.places[tag_start]
    {
        output.findings.push(unclosed_tag_finding(comment, place, &source.text[tag_start..]));
    }
    output
}

/// Returns the finding of the inline tag at `place` that has no balancing brace, whose text continues as `rest`.
/// Javadoc 25.0.5.1 warns "invalid input" there and shows the rest of the comment as text.
/// The author can fix the comment, so `javadoc/README.md` treats it as an error.
fn unclosed_tag_finding(comment: &Comment, place: Place, rest: &str) -> Finding {
    let name = &rest[..scan::name_end(rest, 2).unwrap_or(rest.len())];
    let message =
        format!("the inline tag `{name}` has no closing brace, so nothing marks the end of its text: close it");
    malformed_finding(&comment.lines, place, message)
}

/// Returns the byte ranges of the code spans and the code blocks of the Markdown text `text`.
/// No tag starts inside them, as JEP 467 says in its section on the tags of Javadoc.
/// The reader finds them in the whole comment, because only the tags determine the parts.
fn markdown_code_ranges(text: &str) -> Vec<Range<usize>> {
    gfm::code_ranges(text, &MARKDOWN, gfm::IndentedCode::Include)
}

/// This struct is what an inline tag produces in place of its placeholder.
struct Expansion {
    runs: Vec<Run>,
    /// These are extra blocks emitted after the enclosing block, such as alt text or an `{@index}` description.
    trailing_blocks: Vec<Block>,
}

impl Expansion {
    fn from_runs(runs: Vec<Run>) -> Self {
        Self { runs, trailing_blocks: Vec::new() }
    }
}

/// These are the expansions of the inline tags of a text, keyed by the place of the `{` of each tag.
type PlaceholderFills = BTreeMap<Place, Expansion>;

/// This enum distinguishes block-level segments from inline tag bodies when parsing HTML or Markdown.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SegmentContext {
    Block,
    Inline,
}

/// This struct pairs the parsed output of a segment with the placeholder fills recorded during its scan.
struct SegmentOutput {
    output: ReaderOutput,
    fills: PlaceholderFills,
}

struct Reader<'a> {
    /// This is the text of the comment without its margin.
    source: &'a Source,
    content_starts: BTreeMap<LineNumber, ByteInLine>,
    syntax: CommentSyntax,
    /// These are the code spans and code blocks of a Markdown comment.
    code_ranges: Vec<Range<usize>>,
    tags: &'a ProjectTags,
    output: ReaderOutput,
    /// This is the first list or block quote that nests past the limit.
    /// After it, the reader parses no HTML or Markdown, and the comment produces no block.
    nesting_overflow: Option<NestingOverflow>,
}

impl<'a> Reader<'a> {
    fn text(&self) -> &'a str {
        &self.source.text
    }

    fn scanner(&self) -> Scanner<'_> {
        Scanner { text: self.text(), code_ranges: &self.code_ranges, syntax: self.syntax }
    }

    /// Reads the part of a block tag at `part`, which opens with `@` and the name of the tag.
    /// The `@` and the name are markup.
    /// The spec does not describe an unknown tag, so its content is prose, as the row of an unknown name says.
    fn read_block_tag(&mut self, part: Range<usize>) {
        let Some(name_end) = scan::name_end(self.text(), part.start + 1) else { return };
        let name = &self.text()[part.start + 1..name_end];
        if let Some(value_kind) = block_tag_value(name) {
            self.read_block_tag_value(value_kind, name_end..part.end);
            return;
        }
        match project_tag_content(self.tags, name) {
            Some(TagContent::Prose) | None => self.read_tag_description(name_end..part.end),
            // A code block alone produces no unit, because the unit step drops a block with no prose.
            Some(TagContent::Code) => {
                let runs = self.literal_runs(self.range_after_blanks(&(name_end..part.end)), Kind::Masked);
                self.output.blocks.push(Block::of_runs(Scope::Paragraph, runs));
            }
            Some(TagContent::Markup) => self.read_value(name_end..part.end),
        }
    }

    /// Reads `content` of a block tag of the standard doclet, whose `value_kind` opens it.
    /// Each valid component of the value is markup, and the first invalid one ends the value.
    /// A component is the longest name at its place, and the text after it is the description.
    /// Javadoc 25.0.5.1 reads `@param x, y the values` as the name `x` and the description `, y the values`.
    fn read_block_tag_value(&mut self, value_kind: BlockTagValue, content: Range<usize>) {
        let text = self.text();
        let value_start = skip_blanks(text, content.start, content.end);
        let end_within_content = |offset: Option<usize>| offset.filter(|&end| end <= content.end);
        let description_start = match value_kind {
            BlockTagValue::None => Some(content.start),
            BlockTagValue::All => None,
            BlockTagValue::See => return self.read_see_tag(content),
            // A URL contains no blank, so the first blank ends it, also after an unclosed parenthesis.
            BlockTagValue::Spec => {
                let rest = &text.as_bytes()[value_start..content.end];
                Some(
                    rest.iter()
                        .position(|&byte| is_blank(byte) || byte == b'\n')
                        .map_or(content.end, |end| value_start + end),
                )
            }
            BlockTagValue::Serial => {
                let word = text[content.clone()].trim();
                (word != "include" && word != "exclude").then_some(content.start)
            }
            BlockTagValue::Parameter => {
                let bracketed_end = text[value_start..]
                    .strip_prefix('<')
                    .and_then(|_| end_within_content(scan::identifier_end(text, value_start + 1)));
                match bracketed_end {
                    Some(close) if text[close..].starts_with('>') && close < content.end => Some(close + 1),
                    _ => Some(end_within_content(scan::identifier_end(text, value_start)).unwrap_or(content.start)),
                }
            }
            BlockTagValue::Qualified => {
                Some(end_within_content(scan::qualified_end(text, value_start)).unwrap_or(content.start))
            }
            BlockTagValue::Field => Some(match end_within_content(scan::identifier_end(text, value_start)) {
                None => content.start,
                Some(name_end) => {
                    // The type is the next word, which starts as an identifier does.
                    let type_start = skip_blanks(text, name_end, content.end);
                    if type_start < content.end && scan::identifier_end(text, type_start).is_some() {
                        text[type_start..content.end]
                            .find(char::is_whitespace)
                            .map_or(content.end, |end| type_start + end)
                    } else {
                        name_end
                    }
                }
            }),
        };
        match description_start {
            Some(description_start) => self.read_tag_description(description_start..content.end),
            None => self.read_value(content),
        }
    }

    /// Reads the content `range` of a block tag that is all markup.
    fn read_value(&mut self, range: Range<usize>) {
        self.output.add_value_lines(&self.source.text[range.clone()], &self.source.places[range]);
    }

    /// Reads `content` of `@see`, which has three forms, as the section "see" of the spec defines them.
    /// `"string"` is a text that the quotation marks enclose, and the quotation marks are markup.
    /// `<a href="url">label</a>` is an HTML element, so the HTML or the Markdown grammar reads it whole.
    /// `reference label` is a reference that is markup, and the label is prose.
    fn read_see_tag(&mut self, content: Range<usize>) {
        let text = self.text();
        let value_start = skip_blanks(text, content.start, content.end);
        let rest = &text[value_start..content.end];
        if let Some(string) = rest.strip_prefix('"') {
            let string = string.trim_end();
            let quoted_range =
                value_start + 1..value_start + 1 + string.strip_suffix('"').map_or(string.len(), str::len);
            self.read_tag_description(quoted_range);
        } else if rest.starts_with('<') {
            self.read_tag_description(value_start..content.end);
        } else {
            let reference_end = self.reference_end(value_start..content.end);
            self.read_tag_description(reference_end..content.end);
        }
    }

    /// Returns the end of the reference that opens `range`.
    /// The section "References" of the spec allows blanks only in a parameter list, so a reference ends at the first
    /// blank outside parentheses.
    fn reference_end(&self, range: Range<usize>) -> usize {
        let mut depth = 0usize;
        for (offset, byte) in self.text().as_bytes()[range.clone()].iter().enumerate() {
            match byte {
                b'(' => depth += 1,
                b')' => depth = depth.saturating_sub(1),
                _ if depth == 0 && (is_blank(*byte) || *byte == b'\n') => return range.start + offset,
                _ => {}
            }
        }
        range.end
    }

    /// Reads the description `range` of a block tag, which follows its name or its value.
    /// The blanks before it on the line of the name separate it, so four of them start no code block in Markdown.
    /// Javadoc 25.0.5.1 treats the whole line as the description.
    /// A description that starts on the next line retains its indent.
    fn read_tag_description(&mut self, range: Range<usize>) {
        self.read_blocks(self.range_after_blanks(&range));
    }

    /// Returns `range` without the blanks at its start on the line, which separate it from the name before it.
    fn range_after_blanks(&self, range: &Range<usize>) -> Range<usize> {
        let bytes = self.text().as_bytes();
        let mut start = range.start;
        while start < range.end && is_blank(bytes[start]) {
            start += 1;
        }
        start..range.end
    }

    /// Reads `range` as HTML or Markdown, and adds its blocks.
    /// Trailing blocks produced by inline tags, such as image alt text or `{@index}` descriptions, follow the block of
    /// the tag.
    fn read_blocks(&mut self, range: Range<usize>) {
        let mut segment = self.parse_segment(range, SegmentContext::Block);
        let segment_blocks = std::mem::take(&mut segment.output.blocks);
        let segment_lists = std::mem::take(&mut segment.output.lists);
        self.output.append(segment.output);
        let mut block_index_map = Vec::with_capacity(segment_blocks.len());
        for mut block in segment_blocks {
            let expansion = expand_placeholders(std::mem::take(&mut block.runs), &segment.fills);
            block.restore_runs(expansion.runs, &self.content_starts);
            block_index_map.push(self.output.blocks.len());
            self.output.blocks.push(block);
            self.output.blocks.extend(expansion.trailing_blocks);
        }
        self.output.lists.extend(segment_lists.into_iter().map(|list| BlockList {
            lead_block_index: list.lead_block_index.map(|lead| block_index_map[lead]),
            item_block_indices: list.item_block_indices.into_iter().map(|item| block_index_map[item]).collect(),
        }));
    }

    /// Returns the runs of `range` as one inline text, such as the label of a link.
    /// The content of a tag is a text of its own for HTML or Markdown, with its own link definitions.
    /// The section "Inline tags and block tags" of the spec says so.
    /// The blocks of the text join with a break, and trailing blocks (such as alt text or `{@index}` descriptions)
    /// remain separate.
    fn read_inline_text(&mut self, range: Range<usize>) -> Expansion {
        let mut segment = self.parse_segment(range, SegmentContext::Inline);
        let segment_blocks = std::mem::take(&mut segment.output.blocks);
        segment.output.lists.clear();
        self.output.append(segment.output);
        let mut runs: Vec<Run> = Vec::new();
        let mut trailing_blocks = Vec::new();
        for mut block in segment_blocks {
            let expansion = expand_placeholders(std::mem::take(&mut block.runs), &segment.fills);
            if block.scope == Scope::AltText {
                block.restore_runs(expansion.runs, &self.content_starts);
                trailing_blocks.push(block);
            } else {
                if !runs.is_empty() {
                    runs.push(Run::soft_break());
                }
                runs.extend(expansion.runs);
            }
            trailing_blocks.extend(expansion.trailing_blocks);
        }
        Expansion { runs, trailing_blocks }
    }

    /// Parses `range` with each inline tag replaced by its placeholder.
    /// It returns the blocks and the runs of each tag by the place of its `{`.
    /// `SegmentContext::Inline` adds a placeholder with no place at the end, so the HTML grammar retains a text of code
    /// only.
    fn parse_segment(&mut self, range: Range<usize>, context: SegmentContext) -> SegmentOutput {
        let mut segment_source = Source::default();
        let mut fills = BTreeMap::new();
        let mut html_comments: BTreeMap<LineNumber, Vec<String>> = BTreeMap::new();
        let mut cursor = range.start;
        for piece in self.scanner().pieces(range.clone()) {
            let tag = match piece {
                ScanPiece::Tag(tag) => tag,
                // The HTML grammar never sees a comment, because `html5gum` ends one where javadoc 25.0.5.1 does not.
                ScanPiece::Comment(comment_range) => {
                    self.copy_range(cursor..comment_range.start, &mut segment_source);
                    if let Some(place) = self.source.places[comment_range.start] {
                        html_comments
                            .entry(place.line)
                            .or_default()
                            .push(self.text()[comment_range.clone()].to_string());
                    }
                    cursor = comment_range.end;
                    continue;
                }
            };
            self.copy_range(cursor..tag.start, &mut segment_source);
            let place = self.source.places[tag.start];
            push_placeholder(&mut segment_source, place);
            let (expansion, next_offset) = if let Some(close_offset) = tag.close_offset {
                (self.expand_inline_tag(&tag, close_offset), close_offset + 1)
            } else {
                // The `{@name` of a tag that does not close is markup, and the rest of the range is prose as written.
                // Javadoc 25.0.5.1 shows that rest as text, with no HTML, no character reference and no inline tag.
                // `scan::parts` ends no part inside it, so the range runs to the end of the comment.
                // The last line feed of the comment ends no line of prose, as for a paragraph of HTML or Markdown.
                let end = self.text()[..range.end].trim_end().len().max(tag.name_range.end);
                (Expansion::from_runs(self.literal_runs(tag.name_range.end..end, Kind::Prose)), range.end)
            };
            if let Some(place) = place {
                fills.insert(place, expansion);
            }
            cursor = next_offset;
            if tag.close_offset.is_none() {
                break;
            }
        }
        self.copy_range(cursor..range.end, &mut segment_source);
        if context == SegmentContext::Inline && self.syntax == CommentSyntax::Traditional {
            push_placeholder(&mut segment_source, None);
        }
        if self.nesting_overflow.is_some() {
            return SegmentOutput { output: ReaderOutput::default(), fills };
        }
        // The spec asks for HTML 5, so `html5gum` tokenizes the HTML of a traditional comment as the HTML Standard
        // does.
        // javadoc 25.0.5.1 reads a `<` that opens no complete tag as text.
        // The tokenizer reads `x<y z` as a tag to the end of the input and `<foo-bar>` as a tag.
        // It reads `<?`, `<!x`, `</ x` and `<![CDATA[` as comments.
        // The reader follows the spec, with no exception.
        // The spec names CommonMark with the tables of GFM only, in its section "Markdown Content".
        // The spec says that tables use the syntax of GFM, where a table can follow a line of a paragraph.
        // javadoc 25.0.5.1 reads them with commonmark-java 0.22.0, which starts a table only at the start of a
        // paragraph.
        // So it shows such a table as lines of the paragraph.
        // The reader follows the spec, and the table produces no prose.
        // javadoc 25.0.5.1 decodes no character reference in HTML.
        // commonmark-java does not decode one in an HTML block either, and it decodes those of Markdown text.
        let segment_output = match self.syntax {
            CommentSyntax::Markdown => gfm::blocks_of(&segment_source, MARKDOWN),
            CommentSyntax::Traditional => html_blocks(&segment_source, html_comments),
        };
        let output = segment_output.unwrap_or_else(|overflow| {
            self.nesting_overflow = Some(overflow);
            ReaderOutput::default()
        });
        SegmentOutput { output, fills }
    }

    /// Copies the bytes of `range` with their places to `destination`, without the `@` of each escape of a traditional
    /// comment.
    fn copy_range(&self, range: Range<usize>, destination: &mut Source) {
        for (relative_offset, ch) in self.text()[range.clone()].char_indices() {
            let offset = range.start + relative_offset;
            if self.syntax == CommentSyntax::Traditional && self.is_escape_at(offset) {
                continue;
            }
            destination.text.push(ch);
            destination.places.extend_from_slice(&self.source.places[offset..offset + ch.len_utf8()]);
        }
    }

    /// Reports whether the byte `offset` is the `@` of an escape sequence of a traditional comment.
    /// `@@` and `@*` escape at the start of a line, `@@` right after `{`, and `*@/` anywhere.
    /// The section "Escape Sequences" of the spec defines these places.
    /// Elsewhere they stay as written, and javadoc 25.0.5.1 shows them so.
    fn is_escape_at(&self, offset: usize) -> bool {
        let bytes = self.text().as_bytes();
        if bytes[offset] != b'@' {
            return false;
        }
        let next_byte = bytes.get(offset + 1).copied();
        let previous_byte = offset.checked_sub(1).map(|previous| bytes[previous]);
        (matches!(next_byte, Some(b'@' | b'*')) && scan::opens_line(self.text(), offset))
            || (previous_byte == Some(b'{') && next_byte == Some(b'@'))
            || (previous_byte == Some(b'*') && next_byte == Some(b'/'))
    }

    /// Returns the runs of the inline tag `tag`, whose closing brace is at `close_offset`.
    /// The `{@`, the name, the blanks after the name and the closing brace are markup.
    /// Javadoc 25.0.5.1 shows the text of `{@code}` and `{@literal}` as written, with no character reference decoded
    /// and no escape.
    /// `{@value}` with no argument retains its name as code.
    /// It means one value in the sentence of the author, so the sentence retains a word there.
    /// An inline tag nests in the label of a link, in the description of `{@index}`, in `{@summary}` and in
    /// `{@return}`, as `javadoc/README.md` says.
    fn expand_inline_tag(&mut self, tag: &InlineTag, close_offset: usize) -> Expansion {
        let text = self.text();
        let name = &text[tag.name_range.clone()];
        let body = skip_blanks(text, tag.name_range.end, close_offset)..close_offset;
        let runs = match name {
            "value" if body.is_empty() => self.literal_runs(tag.name_range.clone(), Kind::Masked),
            "code" | "systemProperty" | "value" => self.literal_runs(body, Kind::Masked),
            "literal" => self.literal_tag_runs(body),
            "link" | "linkplain" => return self.expand_link_tag(body),
            "index" => return self.expand_index_tag(body),
            "summary" | "return" => return self.read_inline_text(body),
            "inheritDoc" | "docRoot" => Vec::new(),
            "snippet" => self.snippet_runs(body),
            // This arm contains no name of the list.
            // It protects a new name of the list from the settings of a project.
            _ if INLINE_TAGS.contains(&name) => Vec::new(),
            _ => match project_tag_content(self.tags, name) {
                // The spec does not describe an unknown tag.
                // So the reader reads the content of that tag as in `{@literal}`, as the row of an unknown name says.
                Some(TagContent::Prose) | None => self.literal_tag_runs(body),
                Some(TagContent::Markup) => Vec::new(),
                Some(TagContent::Code) => self.literal_runs(body, Kind::Masked),
            },
        };
        Expansion::from_runs(runs)
    }

    /// Returns the runs of the content of `{@link}` or `{@linkplain}`.
    /// The reference ends at the first blank outside parentheses, as the section "References" of the spec says.
    /// javadoc 25.0.5.1 reads `{@link java.util.Map<String, Integer> label two}` otherwise.
    /// Its reference is `java.util.Map<String, Integer>`, and its label is `label two`.
    /// The spec allows no blank outside a parameter list, so the reader follows the spec.
    /// By the spec the reference is `java.util.Map<String,` and the label is `Integer> label two`.
    /// Without a label the reference is code.
    /// The spec calls it a reference to a program element, which is not prose.
    /// The author wrote it in the place of a word of the sentence, and the code retains that word.
    /// With a label, the reference is markup and the label is prose.
    fn expand_link_tag(&mut self, body: Range<usize>) -> Expansion {
        let reference_end = self.reference_end(body.clone());
        let label_start = skip_blanks(self.text(), reference_end, body.end);
        if label_start < body.end {
            self.read_inline_text(label_start..body.end)
        } else {
            Expansion::from_runs(self.literal_runs(body.start..reference_end, Kind::Masked))
        }
    }

    /// Returns what the content of `{@index}` produces.
    /// The word or the phrase in quotation marks is prose, in the place of the tag.
    /// The description is prose too, because the spec calls it a short description that the author writes.
    /// It is a text of its own, and it can contain an inline tag.
    /// It follows the block of the tag as a block of its own, so it joins no sentence around the tag.
    /// The spec says nothing of a phrase with no closing quotation mark.
    /// So the quotation mark starts a word, as in `{@index "a}`.
    fn expand_index_tag(&mut self, body: Range<usize>) -> Expansion {
        let text = self.text();
        let closing_quote = text[body.clone()].strip_prefix('"').and_then(|inner| inner.find('"'));
        let (term_range, after_term) = if let Some(closing_quote) = closing_quote {
            (body.start + 1..body.start + 1 + closing_quote, body.start + 2 + closing_quote)
        } else {
            let word_end = text[body.clone()].find(char::is_whitespace).map_or(body.end, |end| body.start + end);
            (body.start..word_end, word_end)
        };
        let mut expansion = Expansion::from_runs(self.literal_runs(term_range, Kind::Prose));
        let description_start = skip_blanks(text, after_term, body.end);
        if description_start < body.end {
            let description = self.read_inline_text(description_start..body.end);
            expansion.trailing_blocks.push(Block::of_runs(Scope::Paragraph, description.runs));
            expansion.trailing_blocks.extend(description.trailing_blocks);
        }
        expansion
    }

    /// Returns the runs of the content of `{@snippet}`, as the section "Inline Snippets" of the spec defines it.
    /// The attributes run to the first colon outside a quoted value, and they are markup.
    /// The body starts after the first line feed after the colon, and that line feed is markup.
    /// The spec says nothing of text on the line of the colon.
    /// javadoc 25.0.5.1 reads it as text after an invalid tag, so it is prose as written, as in `{@literal}`.
    fn snippet_runs(&self, body: Range<usize>) -> Vec<Run> {
        let text = self.text();
        let mut open_quote = None;
        let mut colon_offset = None;
        for (offset, ch) in text[body.clone()].char_indices() {
            match open_quote {
                Some(quote) if ch == quote => open_quote = None,
                None if ch == '"' || ch == '\'' => open_quote = Some(ch),
                None if ch == ':' => {
                    colon_offset = Some(body.start + offset);
                    break;
                }
                _ => {}
            }
        }
        let Some(colon_offset) = colon_offset else { return Vec::new() };
        let line_end = text[colon_offset..body.end].find('\n').map_or(body.end, |offset| colon_offset + offset);
        let mut runs = self.literal_runs(colon_offset + 1..line_end, Kind::Prose);
        if line_end < body.end {
            runs.extend(self.snippet_code_runs(line_end + 1..body.end));
        }
        runs
    }

    /// Returns the lines of `range` as code, with a break for each line feed.
    /// The tool retains a blank line and the last line feed in the code of a snippet, so they produce a break too.
    fn snippet_code_runs(&self, range: Range<usize>) -> Vec<Run> {
        let mut runs = Vec::new();
        let mut start = range.start;
        for (index, line) in self.text()[range].split('\n').enumerate() {
            if index > 0 {
                runs.push(Run::soft_break());
            }
            for (offset, ch) in line.char_indices() {
                push(&mut runs, Kind::Masked, ch, self.source.places[start + offset]);
            }
            start += line.len() + 1;
        }
        runs
    }

    /// Returns the bytes of `body`, the content of `{@literal}` or of an unknown inline tag, as prose.
    /// An author can write `{@code}` in place of the whole tag, so a content of one word is not literal.
    fn literal_tag_runs(&self, body: Range<usize>) -> Vec<Run> {
        if self.text()[body.clone()].contains(char::is_whitespace) {
            self.literal_runs(body, Kind::Prose)
        } else {
            self.runs_as_written(body, Kind::Prose)
        }
    }

    /// Returns `runs_as_written` of `range` for text in which no tag can occur.
    fn literal_runs(&self, range: Range<usize>, kind: Kind) -> Vec<Run> {
        let mut runs = self.runs_as_written(range, kind);
        mark_literal(&mut runs);
        runs
    }

    /// Returns the bytes of `range` as written, in runs of `kind`, with a break for each line feed.
    /// The blanks at the start of each line of prose disappear, as the HTML and Markdown grammars drop the indent.
    fn runs_as_written(&self, range: Range<usize>, kind: Kind) -> Vec<Run> {
        let text = &self.text()[range.clone()];
        let mut runs = Vec::new();
        let mut is_at_line_start = true;
        for (offset, ch) in text.char_indices() {
            if ch == '\n' {
                if !runs.is_empty() {
                    runs.push(Run::soft_break());
                }
                is_at_line_start = true;
            } else if !(kind == Kind::Prose && is_at_line_start && matches!(ch, ' ' | '\t' | '\x0c')) {
                is_at_line_start = false;
                push(&mut runs, kind, ch, self.source.places[range.start + offset]);
            }
        }
        runs
    }
}

/// Returns `runs` with each placeholder replaced by the runs of its tag in `fills`.
/// It returns the trailing blocks of those tags too.
/// The alt text of a tag inside `<code>` or a link name disappears, as the HTML grammar discards an image inside code.
/// The description of `{@index}` stays there, because it is a text of its own.
fn expand_placeholders(runs: Vec<Run>, fills: &PlaceholderFills) -> Expansion {
    let mut trailing_blocks = Vec::new();
    let runs = fill_placeholders(runs, |place, outer_kind| {
        let expansion = fills.get(&place)?;
        let retained_blocks =
            expansion.trailing_blocks.iter().filter(|block| outer_kind == Kind::Prose || block.scope != Scope::AltText);
        trailing_blocks.extend(retained_blocks.cloned());
        Some(expansion.runs.clone())
    });
    Expansion { runs, trailing_blocks }
}

/// Returns the blocks of `segment_source`, the HTML of a traditional comment.
/// If a level passes the limit of nesting, the function returns the opener of the first such level instead.
fn html_blocks(
    segment_source: &Source,
    html_comments: BTreeMap<LineNumber, Vec<String>>,
) -> Result<ReaderOutput, NestingOverflow> {
    if let Some(offset) = levels::html_overflow_offset(&segment_source.text, 0) {
        return Err(NestingOverflow { place: segment_source.place_near(offset) });
    }
    let mut parsed_html =
        html::parse_blocks(&segment_source.text, &segment_source.places, None, HTML, gfm::decodes_nothing);
    for block in &mut parsed_html.blocks {
        block.syntax = Syntax::JavadocHtml;
    }
    for tag in &mut parsed_html.tags {
        tag.syntax = Syntax::JavadocHtml;
    }
    assign_lead(&mut parsed_html.blocks, &Arc::new(BlockLead::of_text(segment_source)));
    let skips = parsed_html.table_line_numbers.into_iter().map(|number| (number, Skip::Table)).collect();
    Ok(ReaderOutput {
        blocks: parsed_html.blocks,
        markup: html_comments,
        html_tags: parsed_html.tags,
        skips,
        ..ReaderOutput::default()
    })
}

#[cfg(test)]
mod tests;
