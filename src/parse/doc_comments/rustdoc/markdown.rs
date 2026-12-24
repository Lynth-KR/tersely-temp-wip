// SPDX-License-Identifier: MIT
//! This module reads the text of a rustdoc comment with `pulldown-cmark` 0.11.3, the version that rustdoc 1.99.1 uses.
//!
//! A paragraph receives the scope of its outermost list item or block quote, and a heading retains its own.
//! A table, a code block and an HTML block of `script` or `style` produce no block.
//! The alt text of an image and of an `<img>` is a block after the block that contains it.

use std::ops::Range;
use std::sync::Arc;

use pulldown_cmark_0113::{BrokenLink, CowStr, Event, HeadingLevel, LinkType, Options, Parser, Tag, TagEnd};

use super::links::{self, LinkStyle};
use crate::parse::ir::blocks::{Block, BlockList, Break, Kind, ReaderOutput, Run, Skip, assign_lead, push};
use crate::parse::ir::map::{Place, Scope};
use crate::parse::markdown::gfm::decodes_nothing;
use crate::parse::markdown::lead::{BlockOpener, ContainerKind, ContainerStack, TextLines};
use crate::parse::markdown::{LiteralChar, Source, commonmark_line_starts, html};
use crate::text::position::LineNumber;

/// Returns the options of `main_body_opts` in `rustc_resolve/src/rustdoc.rs`, without smart punctuation.
/// Smart punctuation replaces quotation marks and dashes in the text that rustdoc shows, and it moves no block.
/// The reader retains the bytes of the author, so it omits `ENABLE_SMART_PUNCTUATION`.
fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_FOOTNOTES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS
}

/// Returns the events of `text` with their byte ranges.
/// A reference with no definition is a link when `links::is_link` accepts it, because rustdoc links a path.
/// Rustdoc resolves the path against the crate, and the reader reads one file.
/// So the link needs no item that has the path.
pub(super) fn events(text: &str) -> impl Iterator<Item = (Event<'_>, Range<usize>)> {
    Parser::new_with_broken_link_callback(text, options(), Some(resolve_broken_link)).into_offset_iter()
}

pub(super) struct MarkdownOutput {
    pub(super) output: ReaderOutput,
    /// This is the index of the block that text after the source can continue.
    /// Only a paragraph or the last text block of an HTML block that reaches the end of the text can continue.
    /// The blocks after that index are the alt text of its images.
    pub(super) open_ended_block_index: Option<usize>,
}

pub(super) fn blocks(source: &Source) -> MarkdownOutput {
    let mut reader = Reader {
        source,
        line_starts: commonmark_line_starts(&source.text),
        output: ReaderOutput::default(),
        containers: ContainerStack::new(),
        frames: vec![ContainerFrame {
            outer_scope: None,
            last_paragraph_index: None,
            awaits_first_child: false,
            is_list_item: false,
        }],
        open_lists: Vec::new(),
        open_block: None,
        alt_blocks: Vec::new(),
        image_depth: 0,
        skip_mode: EventSkip::Nothing,
        html_block: None,
        event_start: 0,
        cursor: 0,
        is_collapsed_link: false,
        open_inline: html::OpenInline::default(),
        outer_open_elements: None,
        open_ended_block_index: None,
    };
    for (event, range) in events(&source.text) {
        reader.handle_event(event, range);
    }
    reader.close_implicit_paragraph();
    MarkdownOutput { output: reader.output, open_ended_block_index: reader.open_ended_block_index }
}

/// Resolves a reference with no definition as a link when `links::is_link` accepts its text.
fn resolve_broken_link(link: BrokenLink<'_>) -> Option<(CowStr<'_>, CowStr<'_>)> {
    // The parser reports the link type before it determines that no definition exists, so the type is `Shortcut`.
    let style = if link.link_type == LinkType::Shortcut { LinkStyle::Shortcut } else { LinkStyle::Reference };
    links::is_link(&link.reference, style).then_some((link.reference, CowStr::Borrowed("")))
}

/// This struct is a container of blocks: the root, a block quote, a list item or a footnote definition.
struct ContainerFrame {
    /// This is the scope that the outermost list item or block quote assigns to the paragraphs inside.
    outer_scope: Option<Scope>,
    /// This is the last child of the container when it is a paragraph.
    last_paragraph_index: Option<usize>,
    /// This is true in a list item before its first child.
    awaits_first_child: bool,
    is_list_item: bool,
}

/// This enum is the kind of the block that the inline events fill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OpenBlockKind {
    /// The block is a heading, which leads no list.
    Heading,
    Paragraph,
    /// The block is the paragraph of a tight list item, which has no events of its own.
    ImplicitParagraph,
}

/// This struct is the block that the inline events fill.
#[derive(Clone, Copy)]
struct OpenBlock {
    index: usize,
    kind: OpenBlockKind,
    /// This is the byte offset of the first event of the block.
    start: usize,
    opener: BlockOpener,
}

struct HtmlBlockBuffer {
    /// This is the byte range of the block in the text.
    range: Range<usize>,
    literal: String,
    places: Vec<Option<Place>>,
}

/// This enum names the events whose text the reader skips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EventSkip {
    Nothing,
    /// The events are in an autolink, whose text the reader has masked.
    Autolink,
    /// The events are in a code block or a table, whose text contains no prose.
    Block,
    /// The events are in the name of a link that has no definition, which the reader treats as the name of an item.
    Name,
}

struct Reader<'a> {
    source: &'a Source,
    /// This contains the byte offset of the start of each line of the text.
    line_starts: Vec<usize>,
    output: ReaderOutput,
    containers: ContainerStack,
    frames: Vec<ContainerFrame>,
    /// This contains the lists that are open, innermost last.
    open_lists: Vec<BlockList>,
    /// This is the block that the inline events fill, with its kind.
    open_block: Option<OpenBlock>,
    /// This contains the alt text of the images and of the `<img>` tags of `open_block`, which become blocks after it.
    alt_blocks: Vec<Block>,
    /// This is the depth of the images that the inline events are in.
    image_depth: usize,
    skip_mode: EventSkip,
    /// This contains the HTML block that the reader is in: its literal and the place of each byte.
    html_block: Option<HtmlBlockBuffer>,
    event_start: usize,
    /// This is the end of the last inline event, where the markup of a link that closes starts.
    cursor: usize,
    /// This is true in a collapsed reference such as `[Name][]`.
    /// `pulldown-cmark` ends its range before the `[]` and produces no event for the `[]`.
    /// So the reader adds it at the end.
    is_collapsed_link: bool,
    /// These are the inline elements of code and of no prose that are open in the block.
    open_inline: html::OpenInline,
    /// These are the open elements before the outermost image around the inline events, or `None` outside an image.
    /// The alt text is a block of its own, so an element that it opens does not contain the text after the image.
    outer_open_elements: Option<html::OpenInline>,
    /// This is `MarkdownOutput::open_ended_block_index` of the text that the reader has read so far.
    open_ended_block_index: Option<usize>,
}

impl Reader<'_> {
    fn current_frame(&mut self) -> &mut ContainerFrame {
        let last_index = self.frames.len() - 1;
        &mut self.frames[last_index]
    }

    /// Reports whether no line follows the line of the last text before the byte `block_end`.
    /// A blank line, or a line with only the marker of a block quote, closes the block before it.
    fn is_on_last_line(&self, block_end: usize) -> bool {
        // The range of an HTML block can include the line feed of its last line.
        // Without the trim, the function misses a blank line after such a block.
        let content_end = self.source.text[..block_end].trim_end().len();
        !self.source.text[content_end..].contains('\n')
    }

    fn text_lines(&self) -> TextLines<'_> {
        TextLines { source: self.source, line_starts: &self.line_starts }
    }

    /// Opens the container of `kind` whose event starts at the byte `start`, with the state `frame`.
    fn open_container(&mut self, kind: ContainerKind, start: usize, frame: ContainerFrame) {
        let lines = TextLines { source: self.source, line_starts: &self.line_starts };
        self.containers.open(kind, lines.line_index_of(start), &lines);
        self.frames.push(frame);
    }

    fn close_container(&mut self) {
        self.containers.close();
        self.frames.pop();
    }

    /// Opens a block as the next child of the current container and sets it as `open_block`.
    fn open_child_block(&mut self, scope: Scope, kind: OpenBlockKind, opener: BlockOpener) {
        self.close_implicit_paragraph();
        self.open_inline.clear();
        let index = self.output.blocks.len();
        self.output.blocks.push(Block::commonmark(scope));
        let paragraph_index =
            matches!(kind, OpenBlockKind::Paragraph | OpenBlockKind::ImplicitParagraph).then_some(index);
        self.record_child(paragraph_index);
        self.open_block = Some(OpenBlock { index, kind, start: self.event_start, opener });
    }

    /// Records a child of the current container that is not a paragraph, such as a list or a code block.
    fn record_non_paragraph_child(&mut self) {
        self.close_implicit_paragraph();
        self.record_child(None);
    }

    /// Records the next child of the current container, which is the paragraph `paragraph_index` or another block.
    fn record_child(&mut self, paragraph_index: Option<usize>) {
        let frame = self.current_frame();
        let is_first_item_child = std::mem::take(&mut frame.awaits_first_child) && frame.is_list_item;
        frame.last_paragraph_index = None;
        if is_first_item_child
            && let Some(index) = paragraph_index
            && let Some(list) = self.open_lists.last_mut()
        {
            list.item_block_indices.push(index);
        }
    }

    /// Ends `open_block`, and adds the alt text of its images after it.
    fn close_open_block(&mut self) {
        if let Some(OpenBlock { index, kind, start, opener }) = self.open_block.take() {
            self.output.html_tags.extend(self.open_inline.take_tags(&self.output.blocks[index]));
            if kind != OpenBlockKind::Heading {
                self.current_frame().last_paragraph_index = Some(index);
                self.open_ended_block_index = self.is_on_last_line(self.cursor).then_some(index);
            }
            let lines = self.text_lines();
            let lead = Arc::new(self.containers.lead(lines.line_indices_of(&(start..self.cursor)), opener, &lines));
            assign_lead(&mut self.alt_blocks, &lead);
            self.output.blocks[index].lead = lead;
        }
        self.open_inline.clear();
        self.output.blocks.append(&mut self.alt_blocks);
    }

    fn close_implicit_paragraph(&mut self) {
        if matches!(self.open_block, Some(OpenBlock { kind: OpenBlockKind::ImplicitParagraph, .. })) {
            self.close_open_block();
        }
    }

    /// Opens the implicit paragraph of a tight list item when the reader is outside an image and no block is open.
    fn ensure_open_block(&mut self) {
        if self.image_depth == 0 && self.open_block.is_none() {
            let scope = self.current_frame().outer_scope.unwrap_or(Scope::Paragraph);
            self.open_child_block(scope, OpenBlockKind::ImplicitParagraph, BlockOpener::None);
        }
    }

    /// Returns the block that receives the next inline run, which opens the paragraph of a tight list item.
    /// The reader appends the text of an image inside an image to the alt text of the outer one.
    /// CommonMark provides that alt text as plain text.
    fn active_block_mut(&mut self) -> Option<&mut Block> {
        if self.image_depth > 0 {
            return self.alt_blocks.last_mut();
        }
        self.ensure_open_block();
        self.open_block.map(|block| &mut self.output.blocks[block.index])
    }

    fn push_run(&mut self, run: Run) {
        if let Some(block) = self.active_block_mut() {
            block.runs.push(run);
        }
    }

    fn handle_start_tag(&mut self, tag: &Tag<'_>, range: Range<usize>) {
        let outer_scope = self.current_frame().outer_scope;
        match tag {
            Tag::Paragraph => {
                let scope = outer_scope.unwrap_or(Scope::Paragraph);
                self.open_child_block(scope, OpenBlockKind::Paragraph, BlockOpener::None);
            }
            Tag::Heading { level, .. } => {
                let is_atx_heading = self.source.text[range].starts_with('#');
                let opener = if is_atx_heading { BlockOpener::AtxHeading } else { BlockOpener::None };
                self.open_child_block(Scope::Heading(heading_level(*level)), OpenBlockKind::Heading, opener);
            }
            Tag::BlockQuote(_) => {
                self.record_non_paragraph_child();
                let frame = ContainerFrame {
                    outer_scope: outer_scope.or(Some(Scope::BlockQuote)),
                    last_paragraph_index: None,
                    awaits_first_child: false,
                    is_list_item: false,
                };
                self.open_container(ContainerKind::BlockQuote, range.start, frame);
            }
            Tag::List(_) => {
                // The implicit paragraph of a tight item ends first, so a list nested in the item has it as its lead.
                self.close_implicit_paragraph();
                let lead_block_index = self.current_frame().last_paragraph_index;
                self.record_non_paragraph_child();
                self.open_lists.push(BlockList { lead_block_index, item_block_indices: Vec::new() });
            }
            Tag::Item => {
                let frame = ContainerFrame {
                    outer_scope: outer_scope.or(Some(Scope::ListItem)),
                    last_paragraph_index: None,
                    awaits_first_child: true,
                    is_list_item: true,
                };
                self.open_container(ContainerKind::ListItem, range.start, frame);
            }
            Tag::FootnoteDefinition(_) => {
                self.record_non_paragraph_child();
                let frame = ContainerFrame {
                    outer_scope,
                    last_paragraph_index: None,
                    awaits_first_child: false,
                    is_list_item: false,
                };
                self.open_container(ContainerKind::FootnoteDefinition, range.start, frame);
            }
            Tag::CodeBlock(_) | Tag::Table(_) => {
                self.record_non_paragraph_child();
                self.skip_mode = EventSkip::Block;
                let reason = if matches!(tag, Tag::CodeBlock(_)) { Skip::Code } else { Skip::Table };
                for number in self.line_numbers_in(range) {
                    self.output.skips.insert(number, reason);
                }
            }
            Tag::HtmlBlock => {
                self.record_non_paragraph_child();
                self.html_block = Some(HtmlBlockBuffer { range, literal: String::new(), places: Vec::new() });
            }
            // The angle brackets of an autolink, the `[` of a link and the `![` of an image are syntax.
            // So they are markup, as the rules pages say, and each byte of the text has a kind.
            // A reader or a test that compares the kinds then finds no gap.
            Tag::Link { link_type: LinkType::Autolink | LinkType::Email, .. } => {
                self.push_markup(range.start..range.start + 1);
                let content_start = range.start + 1;
                self.push_code_range(content_start..range.end.saturating_sub(1).max(content_start));
                self.skip_mode = EventSkip::Autolink;
            }
            Tag::Link { link_type, .. } => {
                self.push_markup(range.start..range.start + 1);
                self.is_collapsed_link = matches!(link_type, LinkType::Collapsed | LinkType::CollapsedUnknown);
                if matches!(link_type, LinkType::ShortcutUnknown | LinkType::CollapsedUnknown) {
                    self.skip_mode = EventSkip::Name;
                }
            }
            Tag::Image { .. } => {
                if self.image_depth == 0 {
                    self.ensure_open_block();
                    self.alt_blocks.push(Block::commonmark(Scope::AltText));
                    let alt_text_open_elements = self.open_inline.for_alt_text();
                    self.outer_open_elements = Some(std::mem::replace(&mut self.open_inline, alt_text_open_elements));
                }
                self.push_markup(range.start..range.start + 2);
                self.image_depth += 1;
            }
            Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::TableHead | Tag::TableRow | Tag::TableCell => {}
            Tag::MetadataBlock(_) => self.record_non_paragraph_child(),
        }
    }

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the enum belongs to the pinned pulldown-cmark, so a new variant arrives only with a deliberate update"
    )]
    fn handle_end_tag(&mut self, tag: TagEnd, range: Range<usize>) {
        match tag {
            TagEnd::Paragraph | TagEnd::Heading(_) => self.close_open_block(),
            TagEnd::BlockQuote | TagEnd::FootnoteDefinition => self.close_container(),
            TagEnd::Item => {
                self.close_implicit_paragraph();
                self.close_container();
            }
            TagEnd::List(_) => {
                self.close_implicit_paragraph();
                if let Some(list) = self.open_lists.pop() {
                    self.output.lists.push(list);
                }
            }
            TagEnd::CodeBlock | TagEnd::Table => self.skip_mode = EventSkip::Nothing,
            TagEnd::HtmlBlock => self.flush_html_block(),
            TagEnd::Link if self.skip_mode == EventSkip::Autolink => {
                self.skip_mode = EventSkip::Nothing;
                self.push_markup(range.end.saturating_sub(1)..range.end);
            }
            TagEnd::Link => {
                self.skip_mode = EventSkip::Nothing;
                self.push_markup(self.cursor.max(range.start)..range.end);
                if std::mem::take(&mut self.is_collapsed_link) && self.source.text[range.end..].starts_with("[]") {
                    self.push_markup(range.end..range.end + 2);
                }
            }
            TagEnd::Image => {
                // The destination of the image is markup, and it belongs with the text of the block.
                // The destination of an image inside an image belongs with the alt text, as its `![` does.
                self.image_depth -= 1;
                if self.image_depth == 0
                    && let Some(outer_open_elements) = self.outer_open_elements.take()
                {
                    if let Some(alt_block) = self.alt_blocks.last() {
                        self.output.html_tags.extend(self.open_inline.take_tags(alt_block));
                    }
                    self.open_inline = outer_open_elements;
                }
                let tail = self.cursor.max(range.start)..range.end;
                self.push_markup(tail);
            }
            _ => {}
        }
    }

    fn push_markup(&mut self, range: Range<usize>) {
        if range.is_empty() {
            return;
        }
        let run = Run::new(Kind::Dropped, self.source.text[range.clone()].to_string(), self.source.places(range));
        self.push_run(run);
    }

    /// Adds the bytes in `range` as code, and a line break for each line feed among them.
    /// The markers of the containers after a line feed are not code.
    /// The code inside an element of no prose, such as `script`, produces nothing.
    fn push_code_range(&mut self, range: Range<usize>) {
        if self.open_inline.is_hidden() {
            return;
        }
        let mut runs = Vec::new();
        self.containers.push_code_range(range, &self.text_lines(), &mut runs);
        for run in runs {
            self.push_run(run);
        }
    }

    /// Adds the text `literal` of the bytes `range` as prose, or as code inside an element of `code`.
    /// The `\` of an escape is markup, as the rules pages say, so that each byte of the text has a kind.
    /// The text inside an element of no prose, such as `script`, produces nothing.
    fn push_text(&mut self, literal: &str, range: Range<usize>) {
        if self.open_inline.is_hidden() {
            return;
        }
        let kind = if self.open_inline.is_code() { Kind::Masked } else { Kind::Prose };
        let mut runs = Vec::new();
        // This is the end of the bytes that the events and the characters before produced.
        // `pulldown-cmark` can start an event at the escaped character, so its backslash appears before `range`.
        let mut covered_end = self.cursor;
        for LiteralChar { ch, offset: source_offset } in self.source.literal_chars(literal, range) {
            // `literal_chars` assigns an escaped character the byte after its backslash.
            if source_offset > covered_end && self.source.text.as_bytes()[source_offset - 1] == b'\\' {
                push(&mut runs, Kind::Dropped, '\\', self.source.place(source_offset - 1));
            }
            push(&mut runs, kind, ch, self.source.place(source_offset));
            covered_end = covered_end.max(source_offset + 1);
        }
        for run in runs {
            self.push_run(run);
        }
    }

    /// Reports whether the last run of the open block that is not markup is a break.
    /// A `<br>` at the end of a line produces the break of that line, so its soft line break produces none.
    fn ends_with_break(&self) -> bool {
        let Some(open_block) = self.open_block else {
            return false;
        };
        let runs = &self.output.blocks[open_block.index].runs;
        runs.iter().rev().find(|run| run.kind != Kind::Dropped).is_some_and(|run| run.kind.is_break())
    }

    /// Returns the numbers of the source lines that the bytes of `range` originate from, in order and without repeats.
    fn line_numbers_in(&self, range: Range<usize>) -> Vec<LineNumber> {
        let mut numbers: Vec<LineNumber> = Vec::new();
        for place in self.source.places.get(range).unwrap_or_default().iter().flatten() {
            if numbers.last() != Some(&place.line) {
                numbers.push(place.line);
            }
        }
        numbers
    }

    /// Records the HTML `literal` of `range` as markup of its first line, where a directive can be.
    fn record_markup(&mut self, literal: &str, range: Range<usize>) {
        if let Some(&number) = self.line_numbers_in(range).first() {
            self.output.markup.entry(number).or_default().push(literal.trim_end_matches('\n').to_string());
        }
    }

    /// Adds the indent of a line of an HTML block to the literal of the block.
    /// `pulldown-cmark` 0.11.3 returns the blanks of the indent that no container consumes as text with an empty range.
    /// That range is at the first byte after the indent (`append_html_line` in `firstpass.rs`).
    /// So the bytes before `start` are the indent, and a blank receives the place of its byte if that byte is a space.
    fn append_html_indent(&mut self, literal: &str, start: usize) {
        let places: Vec<_> = (start.saturating_sub(literal.len())..start)
            .map(|offset| if self.source.text.as_bytes()[offset] == b' ' { self.source.place(offset) } else { None })
            .collect();
        if let Some(html_block) = &mut self.html_block {
            html_block.literal.push_str(literal);
            html_block.places.extend(places);
        }
    }

    /// Adds a line of an HTML block to the literal of the block.
    fn append_html_line(&mut self, literal: &str, range: Range<usize>) {
        let places = self.source.html_places(literal, range);
        if let Some(html_block) = &mut self.html_block {
            html_block.literal.push_str(literal);
            html_block.places.extend(places);
        }
    }

    /// Adds the alt text of an `<img>` in the inline HTML `literal` of the bytes `range`, after the open block.
    /// The text of an image is plain text in CommonMark, so an `<img>` inside one produces none.
    fn append_inline_alt_blocks(&mut self, literal: &str, range: Range<usize>) {
        if self.image_depth > 0 {
            return;
        }
        let mut alt_blocks = html::inline_alt_blocks(self.source, literal, range, html::HTML, decodes_nothing);
        if !alt_blocks.is_empty() {
            // The block that the alt text follows is the open one, and a tight list item opens its own here.
            self.ensure_open_block();
            self.alt_blocks.append(&mut alt_blocks);
        }
    }

    /// Adds the blocks of the text of the HTML block that ends, as `html.rs` reads it.
    fn flush_html_block(&mut self) {
        let Some(html_block) = self.html_block.take() else {
            return;
        };
        // The text after the end of the block on its line is prose, as in the reader of `gfm.rs`.
        // The HTML grammar drops the text of `script`, `style` and a comment.
        let text_start = html::text_start(&html_block.literal);
        if text_start < html_block.literal.len() {
            let outer_scope = self.current_frame().outer_scope;
            let literal = &html_block.literal[text_start..];
            let places = &html_block.places[text_start..];
            let mut parsed_html = html::parse_blocks(literal, places, outer_scope, html::HTML, decodes_nothing);
            let lines = self.text_lines();
            let line_indices = lines.line_indices_of(&html_block.range);
            let lead = self.containers.lead(line_indices, BlockOpener::None, &lines);
            assign_lead(&mut parsed_html.blocks, &Arc::new(lead));
            self.output.extend_markup(std::mem::take(&mut parsed_html.comments));
            let is_open_ended = match html_end_marker(&html_block.literal) {
                Some(end_marker) => {
                    // The end of a container also ends the block, and other blocks can follow it.
                    let following_text = &self.source.text[html_block.range.end..];
                    !html_block.literal.contains(end_marker) && following_text.trim().is_empty()
                }
                None => self.is_on_last_line(html_block.range.end),
            };
            if is_open_ended {
                let last_text_index = parsed_html.blocks.iter().rposition(|block| block.scope != Scope::AltText);
                self.open_ended_block_index = last_text_index.map(|index| self.output.blocks.len() + index);
            }
            self.output.blocks.extend(parsed_html.blocks);
            self.output.skips.extend(parsed_html.table_line_numbers.into_iter().map(|number| (number, Skip::Table)));
        }
    }

    fn handle_event(&mut self, event: Event<'_>, range: Range<usize>) {
        if self.skip_mode == EventSkip::Block && !matches!(event, Event::End(TagEnd::CodeBlock | TagEnd::Table)) {
            return;
        }
        self.event_start = range.start;
        // The markup of a link that closes starts after its last inline event, or at its start when it has none.
        let next_cursor = if matches!(event, Event::Start(_)) { range.start } else { range.end };
        match event {
            Event::Start(tag) => self.handle_start_tag(&tag, range),
            Event::End(tag) => self.handle_end_tag(tag, range),
            Event::Html(literal) if self.html_block.is_some() => self.append_html_line(&literal, range),
            Event::Text(literal) if self.html_block.is_some() => self.append_html_indent(&literal, range.start),
            Event::Text(_) if self.skip_mode == EventSkip::Autolink => {}
            Event::Text(_) if self.skip_mode == EventSkip::Name => self.push_code_range(range),
            Event::Text(literal) => self.push_text(&literal, range),
            Event::Code(_) => {
                let delimiter_len = self.source.text[range.clone()].bytes().take_while(|&byte| byte == b'`').count();
                let content_start = range.start + delimiter_len;
                self.push_code_range(content_start..range.end.saturating_sub(delimiter_len).max(content_start));
            }
            Event::SoftBreak | Event::HardBreak if self.open_inline.is_hidden() => {}
            // `ends_with_break` reads the open block, and a soft break inside an image belongs to the alt text.
            Event::SoftBreak if self.image_depth == 0 && self.ends_with_break() => {}
            Event::SoftBreak => self.push_run(Run::soft_break()),
            Event::HardBreak => {
                // The `\` of a hard break is syntax, as the `\` of an escape is.
                if self.source.text.as_bytes().get(range.start) == Some(&b'\\') {
                    self.push_markup(range.start..range.start + 1);
                }
                if self.image_depth > 0 {
                    self.push_run(Run::hard_break());
                } else if let Some(open_block) = self.open_block {
                    self.output.blocks[open_block.index].end_line(Break::Hard);
                }
            }
            // A name of an item can contain type arguments, as `[List<T>]` does.
            // The parser reads those type arguments as inline HTML.
            Event::Html(_) | Event::InlineHtml(_) if self.skip_mode == EventSkip::Name => {
                self.push_code_range(range);
            }
            // Outside an HTML block, `pulldown-cmark` 0.11.3 produces `Html` for an inline tag that spans the lines of
            // an item of a list.
            // A `<br>` breaks its line in HTML, so the words around it stay apart, as at a hard line break.
            Event::Html(literal) | Event::InlineHtml(literal) => {
                self.record_markup(&literal, range.clone());
                // The tag opens the paragraph of a tight list item before it changes the open elements of it.
                self.ensure_open_block();
                let is_hidden = self.open_inline.is_hidden();
                // An `<img>` inside a code or non-prose element produces no alt text, as in an HTML block.
                if !is_hidden && !self.open_inline.is_code() {
                    self.append_inline_alt_blocks(&literal, range.clone());
                }
                let tag_place = self.source.place(range.start);
                let is_break = self.open_inline.read(&literal, tag_place, html::HTML) && !is_hidden;
                self.push_markup(range);
                if is_break && (self.image_depth > 0 || !self.ends_with_break()) {
                    self.push_run(Run::soft_break());
                }
            }
            Event::TaskListMarker(_) => {
                self.push_markup(range);
                if let Some(open_block) = &mut self.open_block {
                    open_block.opener = BlockOpener::TaskMarker;
                }
            }
            Event::FootnoteReference(_) | Event::InlineMath(_) | Event::DisplayMath(_) => {
                self.push_markup(range);
            }
            Event::Rule => self.record_non_paragraph_child(),
        }
        self.cursor = next_cursor;
    }
}

/// Returns the text that ends the HTML block `literal`, or `None` for a block that a blank line ends.
/// This function ports `get_html_end_tag` of `pulldown-cmark` 0.11.3.
/// `get_html_end_tag` covers the start conditions 1 to 5 of CommonMark.
fn html_end_marker(literal: &str) -> Option<&'static str> {
    let text_after_bracket = literal.trim_start().strip_prefix('<')?;
    for (name, end_marker) in
        [("pre", "</pre>"), ("style", "</style>"), ("script", "</script>"), ("textarea", "</textarea>")]
    {
        if text_after_bracket.get(..name.len()).is_some_and(|prefix| prefix.eq_ignore_ascii_case(name))
            && text_after_bracket[name.len()..].chars().next().is_none_or(|ch| ch.is_ascii_whitespace() || ch == '>')
        {
            return Some(end_marker);
        }
    }
    for (prefix, end_marker) in [("!--", "-->"), ("?", "?>"), ("![CDATA[", "]]>")] {
        if text_after_bracket.starts_with(prefix) {
            return Some(end_marker);
        }
    }
    let declaration_text = text_after_bracket.strip_prefix('!')?;
    declaration_text.starts_with(|ch: char| ch.is_ascii_alphabetic()).then_some(">")
}

fn heading_level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

#[cfg(test)]
mod tests;
