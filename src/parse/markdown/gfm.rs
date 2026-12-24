// SPDX-License-Identifier: MIT
//! This module reads Markdown with `comrak`, a port of `cmark-gfm`, with the extensions of GFM, and produces blocks.
//!
//! A reader of a format whose tool reads GFM, such as the reader of plain comments, calls `blocks`.
//! A text that nests past the limit of `nesting.rs` produces an error and no block, so no caller can omit the check.
//! `blocks_up_to_limit` is the exception.
//! It returns the error with the blocks before the opener of the first level past the limit.
//! `comrak` provides the source range of each node, so each byte of a run maps to its source byte without a search.
//! A table and a code block produce no block.
//! An HTML block of `script`, `style`, a declaration or a processing instruction produces no block either.
//! The text after the end of such an HTML block on the same line is prose.

use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::sync::Arc;

use ::comrak::ResolvedReference;
use ::comrak::nodes::{Node, NodeValue};
use ::comrak::options::BrokenLinkReference;

use super::alert::AlertMarker;
use super::lead::{BlockOpener, ContainerKind, ContainerStack, TextLines};
use super::node_source::{block_opener_of, break_of, line_indices_of};
use super::{LiteralChar, Source, front_matter, html, levels};
use crate::parse::ir::blocks::{Block, BlockLead, BlockList, Break, Kind, ReaderOutput, Run, Skip, assign_lead, push};
use crate::parse::ir::map::{Place, Scope};
use crate::parse::nesting::NestingOverflow;
use crate::text::position::LineNumber;

pub(crate) fn options() -> ::comrak::Options<'static> {
    let mut options = spec_options();
    // GFM does not specify footnotes, and GitHub supports them.
    // `comrak` moves each footnote definition to the end of the document and drops one that nothing refers to.
    // With `leave_footnote_definitions`, each definition stays where the author wrote it, and its text is prose.
    options.extension.footnotes = true;
    options.parse.leave_footnote_definitions = true;
    // GitHub reads `$x_1$` as math, which GFM does not specify, and math is not prose.
    options.extension.math_dollars = true;
    options
}

/// Returns the options of `comrak` for the extensions that the spec of GFM defines.
fn spec_options() -> ::comrak::Options<'static> {
    let mut options = ::comrak::Options::default();
    options.extension.table = true;
    options.extension.strikethrough = true;
    options.extension.autolink = true;
    options.extension.tasklist = true;
    options
}

/// This struct contains what a format sets for the Markdown that it reads.
#[derive(Clone, Copy)]
pub(crate) struct Format {
    pub(crate) extensions: ExtensionSet,
    /// This is true if the parser of the doc tool reads the marker of an alert, such as `[!NOTE]`, as syntax.
    /// GFM does not specify alerts, so the marker is prose in every other format.
    pub(crate) reads_alerts: bool,
    /// These are the HTML elements whose text is code or not prose.
    pub(crate) elements: html::ElementPolicy,
    /// This accepts the text of each character reference in an HTML block that the format decodes.
    pub(crate) decodes: fn(&str) -> bool,
    /// This accepts the label of a reference with no definition, as written, when the label names a program element.
    /// The name of such a link is code, as in `[Name]`, and the text of `[text][Name]` is prose.
    pub(crate) names: Option<fn(&str) -> bool>,
}

/// This enum is the set of the extensions of GFM that a format reads.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExtensionSet {
    Tables,
    /// These are the extensions that the spec of GFM defines: tables, task lists, strikethrough and autolinks.
    Spec,
    /// These are extensions that GitHub supports: those of the spec, footnotes and math.
    GitHub,
}

/// This is the format of a Markdown file.
/// It is GFM with the elements of HTML, and it decodes every character reference.
pub(crate) const GFM: Format = Format {
    extensions: ExtensionSet::GitHub,
    reads_alerts: true,
    elements: html::HTML,
    decodes: decodes_all,
    names: None,
};

fn decodes_all(_: &str) -> bool {
    true
}

/// Reports that the format decodes no character reference in an HTML block, as `html::parse_blocks` expects it.
pub(crate) fn decodes_nothing(_: &str) -> bool {
    false
}

/// This enum selects whether `code_ranges` includes indented code blocks besides fenced blocks and code spans.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IndentedCode {
    Include,
    Exclude,
}

/// This is the destination that the reader assigns to a link to a program element.
/// No link of the text can have this destination.
const PROGRAM_NAME_URL: &str = "\u{0}name";

pub(crate) fn options_of(format: &Format) -> ::comrak::Options<'static> {
    let mut options = match format.extensions {
        ExtensionSet::GitHub => options(),
        ExtensionSet::Spec => spec_options(),
        ExtensionSet::Tables => ::comrak::Options::default(),
    };
    options.extension.table = true;
    if let Some(names) = format.names {
        // A link label of CommonMark contains a character that is not a space, tab or line ending.
        // So `[]` and `[ ]` are not a reference in cmark-gfm.
        // `comrak` 1.4.0 still passes such a label to the callback.
        options.parse.broken_link_callback = Some(Arc::new(move |link: BrokenLinkReference<'_>| {
            let is_blank = link.original.trim_matches([' ', '\t', '\n', '\r']).is_empty();
            (!is_blank && names(link.original))
                .then(|| ResolvedReference::new(PROGRAM_NAME_URL.to_string(), String::new()))
        }));
    }
    options
}

/// Returns the blocks of `source`, read as GFM, which recognizes no front matter.
pub(crate) fn blocks(source: &Source) -> Result<ReaderOutput, NestingOverflow> {
    read(source, None, &options(), GFM, 0)
}

/// This struct contains what the reader produces for a text that can nest past the limit.
pub(crate) struct OutputUpToLimit {
    /// If the text nests past the limit, this is the output of the Markdown blocks that start before the opener in
    /// `overflow`.
    /// The reader reads each of them whole, so the output can contain text after that opener.
    pub(crate) output: ReaderOutput,
    pub(crate) overflow: Option<NestingOverflow>,
    /// This contains the place of the first character of each table row after the header, in the order of the text.
    /// GFM reads each line after a table as a row, up to a blank line or another block.
    /// So a row can be a line that opens a block only in the format of the caller.
    pub(crate) table_body_row_starts: Vec<Place>,
    /// These are the blocks of the text of HTML that is not prose, such as the cells of a `<table>`.
    pub(crate) hidden_blocks: Vec<Block>,
}

/// Returns the blocks of `source`, read as GFM, up to the opener of the first level past the limit of nesting.
/// If these blocks can show that the opener is not Markdown, a caller needs them.
pub(crate) fn blocks_up_to_limit(source: &Source) -> OutputUpToLimit {
    read_up_to_limit(source, None, &options(), GFM, 0, OverflowResponse::ReadBlocksBefore)
}

/// Returns the blocks of `source`, read as GFM with front matter at the start of the text.
/// `comrak` reads the text with the front matter blanked, which preserves each byte in its place.
pub(crate) fn blocks_with_front_matter(source: &Source) -> Result<ReaderOutput, NestingOverflow> {
    read(source, front_matter::find(&source.text).as_ref(), &options(), GFM, 0)
}

pub(crate) fn blocks_of(source: &Source, format: Format) -> Result<ReaderOutput, NestingOverflow> {
    blocks_inside(source, format, 0)
}

/// Returns the blocks of `source`, a text inside `outer_depth` levels that the reader counted, such as elements of XML.
pub(crate) fn blocks_inside(
    source: &Source,
    format: Format,
    outer_depth: usize,
) -> Result<ReaderOutput, NestingOverflow> {
    read(source, None, &options_of(&format), format, outer_depth)
}

/// Returns the byte ranges of the code spans and the code blocks of `text`, which a format reads as `format` sets.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the enum belongs to the pinned comrak, so a new variant arrives only with a deliberate update"
)]
pub(crate) fn code_ranges(text: &str, format: &Format, indented_code: IndentedCode) -> Vec<Range<usize>> {
    let arena = ::comrak::Arena::new();
    let root = ::comrak::parse_document(&arena, text, &options_of(format));
    let source = Source { text: text.to_string(), places: Vec::new() };
    let reader = Reader::new(&source, *format);
    root.descendants()
        .filter(|node| match &node.data.borrow().value {
            NodeValue::Code(_) => true,
            NodeValue::CodeBlock(block) => indented_code == IndentedCode::Include || block.fenced,
            _ => false,
        })
        .map(|node| reader.text_lines().byte_range_of(node))
        .collect()
}

/// Returns the byte ranges of the code blocks and the HTML blocks of `text`, which a format reads as `format` sets.
/// Markdown reads no syntax inside them.
pub(crate) fn literal_block_ranges(text: &str, format: &Format) -> Vec<Range<usize>> {
    let arena = ::comrak::Arena::new();
    let root = ::comrak::parse_document(&arena, text, &options_of(format));
    let source = Source { text: text.to_string(), places: Vec::new() };
    let reader = Reader::new(&source, *format);
    root.descendants()
        .filter(|node| matches!(node.data.borrow().value, NodeValue::CodeBlock(_) | NodeValue::HtmlBlock(_)))
        .map(|node| reader.text_lines().byte_range_of(node))
        .collect()
}

/// Returns the byte ranges of the paragraphs and the headings of `text`, which a format reads as `format` sets.
/// These are the blocks whose text `comrak` reads as inline text, except the cells of a table, which is not prose.
pub(crate) fn inline_ranges(text: &str, format: &Format) -> Vec<Range<usize>> {
    let arena = ::comrak::Arena::new();
    let root = ::comrak::parse_document(&arena, text, &options_of(format));
    let source = Source { text: text.to_string(), places: Vec::new() };
    let reader = Reader::new(&source, *format);
    root.descendants()
        .filter(|node| matches!(node.data.borrow().value, NodeValue::Paragraph | NodeValue::Heading(_)))
        .filter(|node| !node.ancestors().any(|above| matches!(above.data.borrow().value, NodeValue::Table(_))))
        .map(|node| reader.text_lines().byte_range_of(node))
        .collect()
}

/// Returns the blocks of `source`, where a reference link with no definition is a link.
/// mkdocstrings writes a cross-reference as a reference link with no definition, and the text of such a link is prose.
/// `comrak` 1.4.0 passes the label of a footnote reference, such as `^1`, to the callback before it reads the footnote.
/// So the callback resolves no label that starts with `^`.
pub(crate) fn blocks_cross_referencing(source: &Source) -> Result<ReaderOutput, NestingOverflow> {
    let mut options = options();
    options.parse.broken_link_callback = Some(Arc::new(|link: BrokenLinkReference<'_>| {
        (!link.original.starts_with('^')).then(|| ResolvedReference::new(String::new(), String::new()))
    }));
    read(source, None, &options, GFM, 0)
}

/// Returns the blocks of `source`, or the opener of the first level past the limit of nesting.
/// `outer_depth` is the number of levels around `source`.
fn read(
    source: &Source,
    front_matter: Option<&front_matter::FrontMatter>,
    options: &::comrak::Options<'_>,
    format: Format,
    outer_depth: usize,
) -> Result<ReaderOutput, NestingOverflow> {
    let OutputUpToLimit { output, overflow, .. } =
        read_up_to_limit(source, front_matter, options, format, outer_depth, OverflowResponse::ReadNothing);
    overflow.map_or(Ok(output), Err)
}

/// This enum states what the reader reads of a text that nests past the limit.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OverflowResponse {
    /// The caller discards the blocks, so the reader spends no time on them.
    ReadNothing,
    ReadBlocksBefore,
}

/// Returns the blocks of `source` up to the opener of the first level past the limit of nesting.
/// `outer_depth` is the number of levels around `source`.
/// If `overflow_response` is `ReadNothing`, a text past the limit produces no block.
fn read_up_to_limit(
    source: &Source,
    front_matter: Option<&front_matter::FrontMatter>,
    options: &::comrak::Options<'_>,
    format: Format,
    outer_depth: usize,
    overflow_response: OverflowResponse,
) -> OutputUpToLimit {
    let text = front_matter.map_or_else(|| source.text.clone(), |matter| blank_prefix(&source.text, matter.end_offset));
    let arena = ::comrak::Arena::new();
    let root = ::comrak::parse_document(&arena, &text, options);
    let mut reader = Reader::new(source, format);
    reader.overflow_offset = levels::gfm_overflow_offset(root, &reader.text_lines(), outer_depth);
    let overflow = reader.overflow_offset.map(|offset| NestingOverflow { place: source.place_near(offset) });
    if overflow.is_some() && overflow_response == OverflowResponse::ReadNothing {
        return OutputUpToLimit {
            output: ReaderOutput::default(),
            overflow,
            table_body_row_starts: Vec::new(),
            hidden_blocks: Vec::new(),
        };
    }
    reader.task_marker_offsets = task_marker_offsets(&text, &reader.text_lines(), options);
    if let Some(front_matter) = front_matter {
        reader.append_front_matter(front_matter);
    }
    reader.visit_blocks(root);
    OutputUpToLimit {
        output: reader.output,
        overflow,
        table_body_row_starts: reader.table_body_row_starts,
        hidden_blocks: reader.hidden_blocks,
    }
}

/// If `options` resolves a broken link, this returns the byte offset of the `[` of each task marker of `text`.
/// `lines` contains the lines of the source of `text`, and each has the same byte length as its line in `text`.
/// cmark-gfm reads a task marker before the inline text of its item, so a marker such as `[x]` is never a link.
/// `comrak` 1.4.0 finds the marker in the first text of the item after it reads the inline text (`process_tasklist`).
/// So a callback that resolves `[x]` hides the marker from it.
/// A parse without the callback finds each marker as cmark-gfm does.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the enum belongs to the pinned comrak, so a new variant arrives only with a deliberate update"
)]
fn task_marker_offsets(text: &str, lines: &TextLines<'_>, options: &::comrak::Options<'_>) -> BTreeSet<usize> {
    if !options.extension.tasklist || options.parse.broken_link_callback.is_none() {
        return BTreeSet::new();
    }
    let mut without_callback = options.clone();
    without_callback.parse.broken_link_callback = None;
    let arena = ::comrak::Arena::new();
    let root = ::comrak::parse_document(&arena, text, &without_callback);
    root.descendants()
        .filter_map(|node| match &node.data.borrow().value {
            // The position is that of the character between the brackets.
            NodeValue::TaskItem(item) => lines.offset_of(item.symbol_sourcepos.start).checked_sub("[".len()),
            _ => None,
        })
        .collect()
}

/// Returns `text` with each character before the byte `end` replaced by blanks of its byte length.
/// The line endings stay.
pub(super) fn blank_prefix(text: &str, end: usize) -> String {
    let mut output = String::with_capacity(text.len());
    for (offset, ch) in text.char_indices() {
        if offset < end && !matches!(ch, '\n' | '\r') {
            output.extend(std::iter::repeat_n(' ', ch.len_utf8()));
        } else {
            output.push(ch);
        }
    }
    output
}

struct Reader<'a> {
    source: &'a Source,
    /// This contains the byte offset of the start of each line of the text.
    line_starts: Vec<usize>,
    output: ReaderOutput,
    /// This maps the address of the node of each paragraph to its block.
    /// `record_list` reads this map for the paragraph before a list and for each paragraph that opens one of its items.
    paragraph_block_by_node: HashMap<usize, usize>,
    /// This tracks the open elements with code or non-prose text in the inline HTML of the paragraph.
    open_inline: html::OpenInline,
    format: Format,
    /// These are the containers of the block that the reader visits.
    containers: ContainerStack,
    /// If a link can cover a task marker, this contains the byte offset of the `[` of each task marker.
    /// `task_marker_offsets` computes these offsets.
    task_marker_offsets: BTreeSet<usize>,
    /// This is the byte offset of the opener of the first level past the limit of nesting.
    /// The reader reads no block that starts there or after it.
    overflow_offset: Option<usize>,
    table_body_row_starts: Vec<Place>,
    /// This contains the blocks of the text of HTML that is not prose.
    hidden_blocks: Vec<Block>,
    /// This is the byte offset after the marker of the alert that opens the block.
    /// The block has no text before that offset.
    /// The offset is 0 for a block without an alert marker.
    alert_marker_end: usize,
}

enum BlockStep<'n> {
    Visit {
        node: Node<'n>,
        /// This is the scope that the outermost list item or block quote assigns to the paragraphs inside it.
        outer_scope: Option<Scope>,
    },
    CloseContainer,
    /// The blocks of the items must exist before the reader records the list.
    RecordList(Node<'n>),
}

/// This enum states how the walk through the inline nodes continues after a node.
enum InlineContinuation {
    NextSibling,
    /// The node is a task marker.
    /// The blank after it belongs to the marker, as `process_tasklist` consumes that blank.
    AfterTaskMarker,
    Children,
    /// The children are the alt text of the image, and the alt text is a block of its own.
    AltTextChildren,
}

/// This struct is the state of the walk through the children of one node.
struct InlineFrame<'n> {
    next_child: Option<Node<'n>>,
    follows_task_marker: bool,
    is_alt_text: bool,
}

impl<'n> InlineFrame<'n> {
    fn of_children(node: Node<'n>) -> Self {
        Self { next_child: node.first_child(), follows_task_marker: false, is_alt_text: false }
    }

    fn of_alt_text(image: Node<'n>) -> Self {
        Self { is_alt_text: true, ..Self::of_children(image) }
    }
}

/// This struct is the alt text of the image that the walk through the inline nodes reads.
struct OpenAltText {
    block: Block,
    /// These are the open elements before the image.
    /// The alt text is a block of its own, so an element that it opens does not contain the text after the image.
    outer_open_elements: html::OpenInline,
}

/// Adds a step for each child of `node` to `steps`, whose last step runs first.
fn add_child_steps<'n>(node: Node<'n>, outer_scope: Option<Scope>, steps: &mut Vec<BlockStep<'n>>) {
    steps.extend(node.reverse_children().map(|child| BlockStep::Visit { node: child, outer_scope }));
}

fn node_address(node: Node<'_>) -> usize {
    std::ptr::from_ref(node).addr()
}

impl<'a> Reader<'a> {
    fn new(source: &'a Source, format: Format) -> Self {
        Reader {
            source,
            line_starts: super::commonmark_line_starts(&source.text),
            output: ReaderOutput::default(),
            paragraph_block_by_node: HashMap::new(),
            open_inline: html::OpenInline::default(),
            format,
            containers: ContainerStack::new(),
            task_marker_offsets: BTreeSet::new(),
            overflow_offset: None,
            table_body_row_starts: Vec::new(),
            hidden_blocks: Vec::new(),
            alert_marker_end: 0,
        }
    }

    fn text_lines(&self) -> TextLines<'_> {
        TextLines { source: self.source, line_starts: &self.line_starts }
    }

    /// Returns the number of the source line of byte `offset`.
    /// If the byte has no place, it has no source line number.
    fn line_number_of(&self, offset: usize) -> Option<LineNumber> {
        self.source.place(offset).map(|place| place.line)
    }

    /// Walks the blocks under `root`.
    /// The walk uses no recursion, because `comrak` nests block quotes without a limit.
    fn visit_blocks(&mut self, root: Node<'_>) {
        let mut steps = vec![BlockStep::Visit { node: root, outer_scope: None }];
        while let Some(step) = steps.pop() {
            match step {
                BlockStep::Visit { node, outer_scope } => self.visit_block(node, outer_scope, &mut steps),
                BlockStep::CloseContainer => self.containers.close(),
                BlockStep::RecordList(node) => self.record_list(node),
            }
        }
    }

    /// Reads the block `node`, and adds the steps for its children to `steps`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the enum belongs to the pinned comrak, so a new variant arrives only with a deliberate update"
    )]
    fn visit_block<'n>(&mut self, node: Node<'n>, outer_scope: Option<Scope>, steps: &mut Vec<BlockStep<'n>>) {
        if self.overflow_offset.is_some_and(|overflow| self.text_lines().byte_range_of(node).start >= overflow) {
            return;
        }
        let value = node.data.borrow().value.clone();
        match value {
            NodeValue::BlockQuote => {
                self.open_container(node, ContainerKind::BlockQuote, steps);
                add_child_steps(node, outer_scope.or(Some(Scope::BlockQuote)), steps);
            }
            NodeValue::Item(_) | NodeValue::TaskItem(_) => {
                self.open_container(node, ContainerKind::ListItem, steps);
                add_child_steps(node, outer_scope.or(Some(Scope::ListItem)), steps);
            }
            NodeValue::FootnoteDefinition(_) => {
                self.open_container(node, ContainerKind::FootnoteDefinition, steps);
                add_child_steps(node, outer_scope, steps);
            }
            NodeValue::List(_) => {
                steps.push(BlockStep::RecordList(node));
                add_child_steps(node, outer_scope, steps);
            }
            NodeValue::Paragraph => {
                let has_linked_marker = self.task_marker_offsets.contains(&self.text_lines().byte_range_of(node).start);
                let opener = if has_linked_marker { BlockOpener::TaskMarker } else { block_opener_of(node) };
                if let Some(block_index) = self.read_inline_block(node, outer_scope.unwrap_or(Scope::Paragraph), opener)
                {
                    self.paragraph_block_by_node.insert(node_address(node), block_index);
                }
            }
            NodeValue::Heading(heading) => {
                self.read_inline_block(node, Scope::Heading(heading.level.clamp(1, 6)), block_opener_of(node));
            }
            NodeValue::Table(_) => {
                for offset in self.text_lines().byte_range_of(node) {
                    if let Some(number) = self.line_number_of(offset) {
                        self.output.skips.insert(number, Skip::Table);
                    }
                }
                let body_rows = node
                    .children()
                    .filter(|child| matches!(&child.data.borrow().value, NodeValue::TableRow(row) if !row.header));
                let row_starts: Vec<Place> =
                    body_rows.filter_map(|row| self.source.place(self.text_lines().byte_range_of(row).start)).collect();
                self.table_body_row_starts.extend(row_starts);
            }
            NodeValue::CodeBlock(_) => {
                for offset in self.text_lines().byte_range_of(node) {
                    if let Some(number) = self.line_number_of(offset) {
                        self.output.skips.insert(number, Skip::Code);
                    }
                }
            }
            NodeValue::HtmlBlock(html_block) => {
                let places = self.text_lines().html_block_places(node, &html_block.literal);
                let text_start = html::text_start(&html_block.literal);
                if text_start < html_block.literal.len() {
                    let (literal, places) = (&html_block.literal[text_start..], &places[text_start..]);
                    let Format { elements, decodes, .. } = self.format;
                    let mut parsed_html = html::parse_blocks(literal, places, outer_scope, elements, decodes);
                    let lead = Arc::new(self.lead_of(node, BlockOpener::None));
                    assign_lead(&mut parsed_html.blocks, &lead);
                    assign_lead(&mut parsed_html.hidden_blocks, &lead);
                    self.output.blocks.extend(parsed_html.blocks);
                    self.output.extend_markup(parsed_html.comments);
                    self.hidden_blocks.extend(parsed_html.hidden_blocks);
                    self.output
                        .skips
                        .extend(parsed_html.table_line_numbers.into_iter().map(|number| (number, Skip::Table)));
                }
            }
            _ => add_child_steps(node, outer_scope, steps),
        }
    }

    /// Opens the container `node` of `kind`, and adds the step that closes it after its children to `steps`.
    fn open_container(&mut self, node: Node<'_>, kind: ContainerKind, steps: &mut Vec<BlockStep<'_>>) {
        let lines = TextLines { source: self.source, line_starts: &self.line_starts };
        self.containers.open(kind, *line_indices_of(node).start(), &lines);
        steps.push(BlockStep::CloseContainer);
    }

    /// Returns what leads the lines of `node`, whose text `opener` opens after the markers of its containers.
    fn lead_of(&self, node: Node<'_>, opener: BlockOpener) -> BlockLead {
        self.containers.lead(line_indices_of(node), opener, &self.text_lines())
    }

    /// Records the list at `node` with the paragraph before it and the first paragraph of each item.
    fn record_list(&mut self, node: Node<'_>) {
        let lead_block_index = node
            .previous_sibling()
            .filter(|previous| matches!(previous.data.borrow().value, NodeValue::Paragraph))
            .and_then(|previous| self.paragraph_block_by_node.get(&node_address(previous)).copied());
        let item_block_indices = node
            .children()
            .filter_map(::comrak::arena_tree::Node::first_child)
            .filter(|first| matches!(first.data.borrow().value, NodeValue::Paragraph))
            .filter_map(|first| self.paragraph_block_by_node.get(&node_address(first)).copied())
            .collect();
        self.output.lists.push(BlockList { lead_block_index, item_block_indices });
    }

    /// Adds the block of the inline content of `node`, and a block for the alt text of each of its images.
    /// `opener` opens the text of `node` after the markers of its containers.
    /// The result is the index of the block of the text, or `None` if `node` contains only the marker of an alert.
    fn read_inline_block(&mut self, node: Node<'_>, scope: Scope, opener: BlockOpener) -> Option<usize> {
        let mut block = Block::commonmark(scope);
        let alert_marker = if self.format.reads_alerts { AlertMarker::of(node, &self.text_lines()) } else { None };
        let line_indices = line_indices_of(node);
        let (first_line_index, opener) = match alert_marker {
            None => (*line_indices.start(), opener),
            Some(AlertMarker::BeforeText { .. }) => (*line_indices.start(), BlockOpener::AlertMarker),
            Some(AlertMarker::Alone { .. }) => (line_indices.start() + 1, opener),
        };
        let lines = self.text_lines();
        block.lead = Arc::new(self.containers.lead(first_line_index..=*line_indices.end(), opener, &lines));
        self.alert_marker_end = alert_marker.map(AlertMarker::end).unwrap_or_default();
        let mut alt_blocks = Vec::new();
        self.open_inline.clear();
        let mut hidden_block = Block { lead: Arc::clone(&block.lead), ..Block::commonmark(scope) };
        self.visit_inline(node, &mut block, &mut hidden_block, &mut alt_blocks);
        self.output.html_tags.extend(self.open_inline.take_tags(&block));
        if !hidden_block.runs.is_empty() {
            self.hidden_blocks.push(hidden_block);
        }
        if matches!(alert_marker, Some(AlertMarker::Alone { .. })) {
            if block.runs.is_empty() {
                return None;
            }
            // The first run is the break at the end of the line of the alert marker, and the block starts after it.
            block.runs.remove(0);
        }
        assign_lead(&mut alt_blocks, &block.lead);
        let block_index = self.output.blocks.len();
        self.output.blocks.push(block);
        self.output.blocks.extend(alt_blocks);
        Some(block_index)
    }

    /// Adds the runs of the inline nodes under `node` to `block`, and the alt text of each image to `alt_blocks`.
    /// The text in HTML that is not prose belongs to `hidden_block`.
    /// The walk uses no recursion, because emphasis, links and images nest as deeply as the text extends.
    fn visit_inline(
        &mut self,
        node: Node<'_>,
        block: &mut Block,
        hidden_block: &mut Block,
        alt_blocks: &mut Vec<Block>,
    ) {
        let mut open_alt_text: Option<OpenAltText> = None;
        let mut frames = vec![InlineFrame::of_children(node)];
        while let Some(frame) = frames.last_mut() {
            let Some(child) = frame.next_child else {
                if frame.is_alt_text
                    && let Some(alt_text) = open_alt_text.take()
                {
                    self.output.html_tags.extend(self.open_inline.take_tags(&alt_text.block));
                    alt_blocks.push(alt_text.block);
                    self.open_inline = alt_text.outer_open_elements;
                }
                frames.pop();
                continue;
            };
            frame.next_child = child.next_sibling();
            let follows_task_marker = std::mem::take(&mut frame.follows_task_marker);
            let target_block = open_alt_text.as_mut().map_or(&mut *block, |alt_text| &mut alt_text.block);
            match self.visit_inline_node(child, follows_task_marker, target_block, hidden_block, alt_blocks) {
                InlineContinuation::NextSibling => {}
                InlineContinuation::AfterTaskMarker => frame.follows_task_marker = true,
                InlineContinuation::Children => frames.push(InlineFrame::of_children(child)),
                InlineContinuation::AltTextChildren => {
                    let alt_text_open_elements = self.open_inline.for_alt_text();
                    open_alt_text = Some(OpenAltText {
                        block: Block::commonmark(Scope::AltText),
                        outer_open_elements: std::mem::replace(&mut self.open_inline, alt_text_open_elements),
                    });
                    frames.push(InlineFrame::of_alt_text(child));
                }
            }
        }
    }

    /// Adds the runs of the inline node `node` itself to `block`, and the alt text of an `<img>` to `alt_blocks`.
    /// If `node` is in HTML that is not prose, its runs belong to `hidden_block`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the enum belongs to the pinned comrak, so a new variant arrives only with a deliberate update"
    )]
    fn visit_inline_node(
        &mut self,
        node: Node<'_>,
        follows_task_marker: bool,
        block: &mut Block,
        hidden_block: &mut Block,
        alt_blocks: &mut Vec<Block>,
    ) -> InlineContinuation {
        let value = node.data.borrow().value.clone();
        let alert_marker_end = self.alert_marker_end;
        // The text of `script` and `style` is not prose, as in an HTML block.
        // The text of `code`, `kbd` and `samp` is code, as in an HTML block.
        let is_hidden = self.open_inline.is_hidden();
        let block = if is_hidden { hidden_block } else { block };
        let kind = if self.open_inline.is_code() { Kind::Masked } else { Kind::Prose };
        match value {
            NodeValue::Image(_) if is_hidden => {}
            NodeValue::Text(literal) => {
                let range = self.text_lines().byte_range_of(node);
                let leading_blank_len = usize::from(follows_task_marker && literal.starts_with([' ', '\t']));
                let chars = self.source.literal_chars(&literal, range).skip(leading_blank_len);
                for LiteralChar { ch, offset } in chars.filter(|literal_char| literal_char.offset >= alert_marker_end) {
                    push(&mut block.runs, kind, ch, self.source.place(offset));
                }
            }
            NodeValue::Code(code) => {
                self.push_code_range(self.text_lines().content_range_of(node, code.num_backticks), block);
            }
            NodeValue::Math(math) => {
                let delimiter_len = if math.display_math { 2 } else { 1 };
                self.push_code_range(self.text_lines().content_range_of(node, delimiter_len), block);
            }
            NodeValue::SoftBreak | NodeValue::LineBreak => block.end_line(break_of(&value)),
            NodeValue::HtmlInline(literal) => {
                let Format { elements, decodes, .. } = self.format;
                let range = self.text_lines().byte_range_of(node);
                if let Some(number) = self.line_number_of(range.start) {
                    self.output.markup.entry(number).or_default().push(literal.clone());
                }
                let tag_place = self.source.place(range.start);
                // As in an HTML block, an `<img>` in an element whose text is code or not prose produces no alt text.
                // CommonMark reads the text of an image as plain text, so an `<img>` inside one produces none either.
                if !is_hidden && kind == Kind::Prose && block.scope != Scope::AltText {
                    alt_blocks.append(&mut html::inline_alt_blocks(self.source, &literal, range, elements, decodes));
                }
                // The tag can close the hidden element, so `read` reads each tag in hidden text too.
                // A `<br>` breaks its line in the output.
                if self.open_inline.read(&literal, tag_place, elements) && !is_hidden {
                    block.end_line(Break::Hard);
                }
            }
            NodeValue::Link(_) if self.task_marker_offsets.contains(&self.text_lines().byte_range_of(node).start) => {
                return InlineContinuation::AfterTaskMarker;
            }
            // A format can resolve each label, such as the `!NOTE` of an alert marker.
            NodeValue::Link(_) if self.text_lines().byte_range_of(node).start < alert_marker_end => {}
            NodeValue::Link(link) if link.url == PROGRAM_NAME_URL => {
                let range = self.text_lines().byte_range_of(node);
                return self.read_program_name_link(range, block);
            }
            // An autolink is a URL or an address, which is code.
            // A link in `[]` contains its text, and the reader drops its destination and its title.
            // The walk enters such a link also in hidden text.
            // The text of the link can contain the end tag of the hidden element.
            NodeValue::Link(_) => match self.text_lines().autolink_range_of(node) {
                None => return InlineContinuation::Children,
                Some(range) => self.push_code_range(range, block),
            },
            // CommonMark represents the alt text of an image as plain text.
            // So an image in an alt text adds its own alt text to that text.
            NodeValue::Image(_) if block.scope != Scope::AltText => return InlineContinuation::AltTextChildren,
            _ => return InlineContinuation::Children,
        }
        InlineContinuation::NextSibling
    }

    /// Adds the link at `range`, which names a program element, and returns how the walk continues.
    /// In `[Name]` and `[Name][]`, the name is code, also where it contains type arguments such as `<T>`.
    /// In `[text][Name]`, the text is prose, and the name is not part of it.
    fn read_program_name_link(&self, range: Range<usize>, block: &mut Block) -> InlineContinuation {
        let source = &self.source.text[range.clone()];
        let shortcut = source.strip_suffix("[]").unwrap_or(source);
        let label = shortcut.strip_prefix('[').and_then(|rest| rest.strip_suffix(']'));
        if label.is_some_and(|label| !label.contains("][")) {
            self.push_code_range(range.start + 1..range.start + shortcut.len() - 1, block);
            InlineContinuation::NextSibling
        } else {
            InlineContinuation::Children
        }
    }

    fn push_code_range(&self, range: Range<usize>, block: &mut Block) {
        self.containers.push_code_range(range, &self.text_lines(), &mut block.runs);
    }

    /// Adds a block for each group of prose in `front_matter`.
    /// A blank line in a string starts another group.
    fn append_front_matter(&mut self, front_matter: &front_matter::FrontMatter) {
        for group in front_matter::prose_line_groups(&self.source.text, front_matter) {
            let mut value_runs = Vec::new();
            for (index, range) in group.into_iter().enumerate() {
                if index > 0 {
                    value_runs.push(Run::soft_break());
                }
                for (offset, ch) in self.source.text[range.clone()].char_indices() {
                    push(&mut value_runs, Kind::Prose, ch, self.source.place(range.start + offset));
                }
            }
            self.output.blocks.push(Block::of_runs(Scope::FrontMatter, value_runs));
        }
    }
}

#[cfg(test)]
mod tests;
