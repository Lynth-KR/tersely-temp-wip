// SPDX-License-Identifier: MIT AND Apache-2.0 WITH Swift-exception
//! This module walks the `comrak` tree of one DocC Markdown run and produces blocks, callouts, asides, and alt text.
//!
//! This file ports code of Swift, swift-markdown and swift-docc (Apache License 2.0), and Tersely changed it.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use ::comrak::arena_tree::NodeEdge;
use ::comrak::nodes::{ListType, Node, NodeValue};

use super::super::ProjectTags;
use super::callout::{self, classify};
use super::{Content, DocumentLevel};
use crate::parse::ir::blocks::{Block, BlockLead, BlockList, Break, Kind, ReaderOutput, Skip, assign_lead, push};
use crate::parse::ir::map::Scope;
use crate::parse::markdown::lead::{BlockOpener, ContainerKind, ContainerStack, TextLines};
use crate::parse::markdown::{self as parse_markdown, LiteralChar, Source};
use crate::parse::markdown::{gfm, html, levels, node_source};
use crate::parse::nesting::NestingOverflow;

/// This struct specifies the scope that a paragraph receives under a Markdown node.
#[derive(Clone, Copy, Debug)]
pub(super) struct BlockContext {
    /// This is the scope that the outermost list item or block quote assigns to the paragraphs inside it.
    pub(super) outer_scope: Option<Scope>,
    /// This is the scope of a paragraph that no list item or block quote contains.
    /// The description of a callout sets this scope.
    pub(super) direct_scope: Scope,
    /// This marks whether the parent is the document root, where the callouts appear.
    pub(super) level: DocumentLevel,
}

/// Reads the Markdown of one run with `comrak` and adds its blocks to `output`.
/// A run that nests past the limit produces an error, which names the opener of the first level past the limit.
/// `outer_depth` is the number of directives around the run.
/// They count with the block quotes and the lists of the run against the limit of nesting.
pub(super) fn read_run(
    source: &Source,
    ctx: BlockContext,
    outer_depth: usize,
    tags: &ProjectTags,
    output: &mut ReaderOutput,
) -> Result<(), NestingOverflow> {
    let arena = ::comrak::Arena::new();
    let root = ::comrak::parse_document(&arena, &source.text, &options());
    let mut walk = Walk {
        source,
        starts: parse_markdown::commonmark_line_starts(&source.text),
        tags,
        output,
        alt_blocks: Vec::new(),
        paragraph_block_by_node: HashMap::new(),
        markup_ranges_by_paragraph: HashMap::new(),
        is_code_callout: false,
        open_inline: html::OpenInline::default(),
        containers: ContainerStack::new(),
    };
    // The walk below recurses once for each level of nesting.
    // So `levels::gfm_overflow_offset` counts the levels first, and it does not recurse.
    if let Some(offset) = levels::gfm_overflow_offset(root, &walk.text_lines(), outer_depth) {
        return Err(NestingOverflow { place: source.place_near(offset) });
    }
    walk.children(root, ctx);
    Ok(())
}

/// Returns the options of `MarkupParser.parseString` in `CommonMarkConverter.swift` of swift-markdown.
/// They are tables, strikethrough and task lists, and nothing else.
/// The footnotes, the bare autolinks and the heading attributes of other tools stay text.
/// `CMARK_OPT_TABLE_SPANS` changes the cells of a table, which produce no block.
/// Smart punctuation changes the text that the reader shows and moves no block, so the reader omits it.
fn options() -> ::comrak::Options<'static> {
    let mut options = ::comrak::Options::default();
    options.extension.table = true;
    options.extension.strikethrough = true;
    options.extension.tasklist = true;
    options
}

/// This enum selects whether a callout or aside label requires a non-empty name before its colon.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LabelRequirement {
    RequireName,
    AllowEmptyName,
}

/// This enum marks whether inline walking is inside normal content or image alt text.
#[derive(Clone, Copy, PartialEq, Eq)]
enum InlineContext {
    Normal,
    AltText,
}

/// This struct is the label that opens the first paragraph of a callout or a block quote.
struct Label<'n> {
    name: String,
    /// This is the byte of the run where the text starts after the label, when only spaces follow the colon.
    spaces: usize,
    /// This is the byte where the text starts when blanks follow the colon.
    blanks: usize,
    paragraph: Node<'n>,
}

/// This struct contains the leading text characters of a paragraph and the byte offset where they end.
struct LeadingText {
    chars: Vec<LiteralChar>,
    end_offset: usize,
}

/// This enum is an inline node of a paragraph, as a term list item reads it.
enum Inline {
    /// This contains the characters of a text with the byte of each in the run, and the byte where the text ends.
    Text {
        chars: Vec<LiteralChar>,
        end_offset: usize,
    },
    Soft,
    Other,
}

fn key(node: Node<'_>) -> usize {
    std::ptr::from_ref(node).addr()
}

/// This struct reads the tree of one run.
struct Walk<'a> {
    source: &'a Source,
    /// This contains the byte offset of the start of each line of the run.
    starts: Vec<usize>,
    tags: &'a ProjectTags,
    output: &'a mut ReaderOutput,
    alt_blocks: Vec<Block>,
    /// This stores the block of each paragraph, by the address of its node, for the lists that follow and open with it.
    paragraph_block_by_node: HashMap<usize, usize>,
    /// This contains, by the address of a paragraph, the bytes of the run that are markup (a label and a colon).
    markup_ranges_by_paragraph: HashMap<usize, Vec<Range<usize>>>,
    /// This is true in the description of a callout that the project reads as code.
    is_code_callout: bool,
    /// This contains the code and non-prose elements that inline HTML has opened in the paragraph and not closed.
    open_inline: html::OpenInline,
    containers: ContainerStack,
}

impl Walk<'_> {
    fn text_lines(&self) -> TextLines<'_> {
        TextLines { source: self.source, line_starts: &self.starts }
    }

    /// Returns what leads the lines of `node`, whose text `opener` opens after the markers of its containers.
    fn lead_of(&self, node: Node<'_>, opener: BlockOpener) -> BlockLead {
        self.containers.lead(node_source::line_indices_of(node), opener, &self.text_lines())
    }

    /// Returns what leads the lines of `node`, whose text starts after its label.
    /// The range of `markup_ranges` that starts at 0 is that label.
    fn lead_after_label(&self, node: Node<'_>, markup_ranges: &[Range<usize>]) -> BlockLead {
        let lead = self.lead_of(node, node_source::block_opener_of(node));
        let lines = self.text_lines();
        let text_start = markup_ranges
            .iter()
            .find(|range| range.start == 0)
            .and_then(|label| lines.place_from(label.end, lines.line_index_of(label.end)));
        match text_start {
            Some(text_start) => lead.skip_head(text_start),
            None => lead,
        }
    }

    fn walk_container(&mut self, node: Node<'_>, kind: ContainerKind, walk_blocks: impl FnOnce(&mut Self)) {
        let lines = TextLines { source: self.source, line_starts: &self.starts };
        self.containers.open(kind, *node_source::line_indices_of(node).start(), &lines);
        walk_blocks(self);
        self.containers.close();
    }

    fn children(&mut self, node: Node<'_>, ctx: BlockContext) {
        for child in node.children() {
            self.block(child, ctx);
        }
    }

    /// Walks the block `node`, with the scope that its outermost list item or block quote assigns.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the enum belongs to the pinned comrak, so a new variant arrives only with a deliberate update"
    )]
    fn block(&mut self, node: Node<'_>, ctx: BlockContext) {
        let value = node.data.borrow().value.clone();
        let inner = BlockContext { level: DocumentLevel::Nested, ..ctx };
        match value {
            NodeValue::BlockQuote => {
                if !self.aside(node) {
                    let quote_ctx = BlockContext { outer_scope: ctx.outer_scope.or(Some(Scope::BlockQuote)), ..inner };
                    self.walk_container(node, ContainerKind::BlockQuote, |walk| walk.children(node, quote_ctx));
                }
            }
            NodeValue::Item(_) | NodeValue::TaskItem(_) => {
                self.term(node);
                let item_ctx = BlockContext { outer_scope: ctx.outer_scope.or(Some(Scope::ListItem)), ..inner };
                self.walk_container(node, ContainerKind::ListItem, |walk| walk.children(node, item_ctx));
            }
            NodeValue::List(list) if ctx.level == DocumentLevel::Root && list.list_type == ListType::Bullet => {
                self.callouts(node, inner);
            }
            NodeValue::List(_) => {
                self.children(node, inner);
                self.list(node, node.children());
            }
            NodeValue::Paragraph => {
                let scope = ctx.outer_scope.unwrap_or(ctx.direct_scope);
                if let Some(index) = self.unit(node, scope) {
                    self.paragraph_block_by_node.insert(key(node), index);
                }
            }
            NodeValue::Heading(heading) => {
                self.unit(node, Scope::Heading(heading.level.clamp(1, 6)));
            }
            // A table produces no prose, as the shared rules of the readers (`doc_comments/README.md`) say.
            NodeValue::Table(_) => {
                for offset in self.text_lines().byte_range_of(node) {
                    if let Some(line_number) = self.source.place(offset).map(|place| place.line) {
                        self.output.skips.insert(line_number, Skip::Table);
                    }
                }
            }
            NodeValue::ThematicBreak(_) => {}
            NodeValue::CodeBlock(_) => {
                for offset in self.text_lines().byte_range_of(node) {
                    if let Some(line_number) = self.source.place(offset).map(|place| place.line) {
                        self.output.skips.insert(line_number, Skip::Code);
                    }
                }
            }
            NodeValue::HtmlBlock(html) => {
                // The guide describes no HTML, so the text of an element is prose, as the shared grammar reads it.
                self.html(node, &html.literal, ctx);
            }
            _ => self.children(node, inner),
        }
    }

    /// Adds the blocks of the HTML block `node`, whose text is `literal`, as the shared HTML grammar reads it.
    /// swift-cmark decodes no character reference in raw HTML, so each reference stays as written.
    /// The HTML standard defines the text of `code`, `kbd` and `samp` as code, and the guide describes no other.
    /// A processing instruction, a declaration and CDATA end at their own markers, and the grammar reads the text after
    /// them.
    fn html(&mut self, node: Node<'_>, literal: &str, ctx: BlockContext) {
        let places = self.text_lines().html_block_places(node, literal);
        let from = html::text_start(literal);
        if from >= literal.len() {
            return;
        }
        let (literal, places) = (&literal[from..], &places[from..]);
        // A callout assigns its scope to its text, and a list item or a block quote of Markdown assigns its own.
        let outer_scope = ctx.outer_scope.or((ctx.direct_scope != Scope::Paragraph).then_some(ctx.direct_scope));
        let mut html_output = html::parse_blocks(literal, places, outer_scope, html::HTML, gfm::decodes_nothing);
        self.output.skips.extend(html_output.table_line_numbers.into_iter().map(|number| (number, Skip::Table)));
        assign_lead(&mut html_output.blocks, &Arc::new(self.lead_of(node, BlockOpener::None)));
        if self.is_code_callout {
            for run in html_output.blocks.iter_mut().flat_map(|block| &mut block.runs) {
                run.kind = Kind::Masked;
            }
        }
        self.output.blocks.extend(html_output.blocks);
        self.output.extend_markup(html_output.comments);
    }

    /// Records the paragraph before `node` and the first paragraph of each of `items` as the list at `node`.
    fn list<'n>(&mut self, node: Node<'n>, items: impl Iterator<Item = Node<'n>>) {
        let lead = node
            .previous_sibling()
            .filter(|prev| matches!(prev.data.borrow().value, NodeValue::Paragraph))
            .and_then(|prev| self.paragraph_block_by_node.get(&key(prev)).copied());
        let item_block_indices: Vec<usize> = items
            .filter_map(::comrak::arena_tree::Node::first_child)
            .filter(|first| matches!(first.data.borrow().value, NodeValue::Paragraph))
            .filter_map(|first| self.paragraph_block_by_node.get(&key(first)).copied())
            .collect();
        self.output.lists.push(BlockList { lead_block_index: lead, item_block_indices });
    }

    /// Returns the characters of the first text of the paragraph `paragraph`, each with its byte in the run.
    /// It also returns the byte where that text ends.
    /// A paragraph whose first inline node is not text has none.
    /// cmark joins the text nodes that follow each other, such as the text before and after an unmatched `[`.
    /// So the reader treats the nodes that follow each other as one text.
    fn first_text(&self, paragraph: Node<'_>) -> LeadingText {
        let mut chars = Vec::new();
        let mut end_offset = 0;
        for child in paragraph.children() {
            let NodeValue::Text(literal) = child.data.borrow().value.clone() else {
                break;
            };
            let span = self.text_lines().byte_range_of(child);
            chars.extend(self.source.literal_chars(&literal, span.clone()));
            end_offset = span.end;
        }
        LeadingText { chars, end_offset }
    }

    /// Returns the label that opens the first paragraph of `node`.
    /// The label is the text up to the first colon in the first text of the paragraph.
    /// `requirement` specifies whether the label must contain a non-empty name, as the label of a bullet item does.
    fn label<'n>(&self, node: Node<'n>, requirement: LabelRequirement) -> Option<Label<'n>> {
        let paragraph = node.first_child().filter(|child| matches!(child.data.borrow().value, NodeValue::Paragraph))?;
        let leading = self.first_text(paragraph);
        let colon = leading.chars.iter().position(|placed| placed.ch == ':')?;
        // `splitNameAndContent` skips the spaces before the name, and the colon itself ends that skip.
        let start = leading.chars[..=colon].iter().position(|placed| placed.ch != ' ').unwrap_or(0);
        if requirement == LabelRequirement::RequireName && start == colon {
            return None;
        }
        let name: String = leading.chars[start..colon].iter().map(|placed| placed.ch).collect();
        // `splitNameAndContent` drops spaces, and `parseAsideTag` drops blanks.
        let first_offset_after_colon = |blanks: &[char]| {
            leading.chars[colon + 1..]
                .iter()
                .find(|placed| !blanks.contains(&placed.ch))
                .map_or(leading.end_offset, |placed| placed.offset)
        };
        Some(Label {
            name,
            spaces: first_offset_after_colon(&[' ']),
            blanks: first_offset_after_colon(&[' ', '\t']),
            paragraph,
        })
    }

    /// Removes the label from a block quote and reports whether the block quote contains a value.
    /// The guide ("Add Notes and Other Asides" of `other-formatting-options`) names five asides: `Note`, `Important`,
    /// `Warning`, `Tip` and `Experiment`.
    /// The Quick Help reference names the other kinds of the table of `Aside.Kind` in `callout.rs`.
    /// `parseAsideTag` of `Aside.swift` in swift-markdown treats any text before the first colon of the first text as
    /// the kind instead.
    /// So `> See: x` and `> A custom label: x` produce asides there.
    /// The reader follows the guide.
    /// The text before the colon is markup only when it names a kind that a page describes.
    /// Any other text is prose.
    /// The kinds of a value are the same as in the bullet form, because `Aside.init(BlockQuote)` and
    /// `TaggedListItemExtractor.visitDocument` produce the same `Aside.Kind`.
    /// So the block quote and its continuations produce no block.
    /// The guide says that the type of an aside is case insensitive.
    /// `Aside.Kind` compares the raw value exactly, so swift-markdown treats `> author:` as a kind of its own.
    /// The reader follows the guide, so `> author:` is a value, as `- author:` is.
    fn aside(&mut self, quote: Node<'_>) -> bool {
        let Some(label) = self.label(quote, LabelRequirement::AllowEmptyName) else {
            return false;
        };
        if callout::is_value_of_quote(&label.name) {
            self.read_value(quote);
            return true;
        }
        if callout::is_label_of_quote(&label.name) {
            self.markup_ranges_by_paragraph.entry(key(label.paragraph)).or_default().push(0..label.blanks);
        }
        false
    }

    /// Removes the keyword and the colon from a list item that defines a term.
    /// This ports `TermListItem.init?` of `Sources/DocCCommon/TermListItem.swift` in swift-docc.
    /// A bullet item defines a term when its first paragraph opens with a text that starts with `term`.
    /// The keyword ignores the case, and a space or a soft line break follows it.
    /// A text of the paragraph contains the colon.
    /// The keyword and its separator are markup, and so is the colon.
    /// The term and the definition stay prose of the item.
    /// The keyword and the colon count only in text, so code before the colon stays in the term.
    fn term(&mut self, item: Node<'_>) {
        let is_bullet = item.parent().is_some_and(
            |parent| matches!(&parent.data.borrow().value, NodeValue::List(list) if list.list_type == ListType::Bullet),
        );
        let Some(paragraph) =
            item.first_child().filter(|child| matches!(child.data.borrow().value, NodeValue::Paragraph))
        else {
            return;
        };
        if !is_bullet {
            return;
        }
        let inlines = self.inlines(paragraph);
        let Some(Inline::Text { chars: first, end_offset }) = inlines.first() else {
            return;
        };
        let lead = first.iter().position(|placed| !placed.ch.is_whitespace()).unwrap_or(first.len());
        let keyword: String = first[lead..].iter().take(4).map(|placed| placed.ch).collect();
        if keyword.to_lowercase() != "term" {
            return;
        }
        let keyword_end = lead + 4;
        let (separator_end, mut next, rest) = match first.get(keyword_end) {
            Some(&LiteralChar { ch: ' ', offset }) => (offset + 1, 1, &first[keyword_end + 1..]),
            None if matches!(inlines.get(1), Some(Inline::Soft)) => (*end_offset, 2, &first[keyword_end..]),
            _ => return,
        };
        let mut colon = rest.iter().find(|placed| placed.ch == ':').map(|placed| placed.offset);
        while colon.is_none() {
            match inlines.get(next) {
                Some(Inline::Text { chars, .. }) => {
                    colon = chars.iter().find(|placed| placed.ch == ':').map(|placed| placed.offset);
                }
                Some(_) => {}
                None => return,
            }
            next += 1;
        }
        let Some(colon) = colon else {
            return;
        };
        let start = first.first().map_or(0, |placed| placed.offset);
        // A text of blanks only between the keyword and other inline markup is not part of the term.
        let keyword_markup_end =
            if rest.iter().all(|placed| placed.ch.is_whitespace()) { *end_offset } else { separator_end };
        let markup_ranges = self.markup_ranges_by_paragraph.entry(key(paragraph)).or_default();
        markup_ranges.push(start..keyword_markup_end);
        markup_ranges.push(colon..colon + 1);
    }

    /// Returns the inline nodes of `paragraph`, where the nodes of text that follow each other are one text.
    /// cmark joins them, such as the text before and after an unmatched `[`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the enum belongs to the pinned comrak, so a new variant arrives only with a deliberate update"
    )]
    fn inlines(&self, paragraph: Node<'_>) -> Vec<Inline> {
        let mut inlines: Vec<Inline> = Vec::new();
        for child in paragraph.children() {
            let value = child.data.borrow().value.clone();
            match value {
                NodeValue::Text(literal) => {
                    let span = self.text_lines().byte_range_of(child);
                    let chars = self.source.literal_chars(&literal, span.clone());
                    match inlines.last_mut() {
                        Some(Inline::Text { chars: existing, end_offset }) => {
                            existing.extend(chars);
                            *end_offset = span.end;
                        }
                        _ => inlines.push(Inline::Text { chars: chars.collect(), end_offset: span.end }),
                    }
                }
                NodeValue::SoftBreak => inlines.push(Inline::Soft),
                _ => inlines.push(Inline::Other),
            }
        }
        inlines
    }

    /// Reads a list right under the document, whose items can be callouts.
    /// DocC removes the callouts from the list, and the other items stay as its list.
    /// The marker of a task is not text, so `- [x] Note:` is a callout, as swift-docc shows.
    /// An item whose name no table of DocC contains remains an ordinary list item, as swift-docc shows.
    fn callouts(&mut self, list: Node<'_>, ctx: BlockContext) {
        let mut ordinary = Vec::new();
        for item in list.children() {
            let Some(label) = self.label(item, LabelRequirement::RequireName) else {
                self.block(item, ctx);
                ordinary.push(item);
                continue;
            };
            let Some(kind) = classify(&label.name, self.tags) else {
                self.block(item, ctx);
                ordinary.push(item);
                continue;
            };
            // `visitDocument` produces a block quote from an aside, and `parseAsideTag` drops the tabs after its colon.
            // `splitNameAndContent` of the other callouts drops the spaces only.
            let cut = if kind == callout::Kind::Aside { label.blanks } else { label.spaces };
            self.callout(item, kind, cut, label.paragraph);
        }
        // When every item is a callout, DocC retains no list, so the paragraph before the list leads nothing.
        if !ordinary.is_empty() {
            self.list(list, ordinary.into_iter());
        }
    }

    /// Reads the callout `item`, whose label ends at the byte `cut` of its first paragraph `paragraph`.
    /// The label and its colon are markup, and the description retains its blocks.
    /// A heading, a list, a block quote or an image in it retains its own scope.
    /// A callout is not a block quote or a list item to the blocks inside it.
    fn callout(&mut self, item: Node<'_>, kind: callout::Kind, cut: usize, paragraph: Node<'_>) {
        let (scope, is_code_callout) = match kind {
            callout::Kind::Aside => (Scope::BlockQuote, false),
            callout::Kind::Description | callout::Kind::Project(Content::Prose) => (Scope::Paragraph, false),
            callout::Kind::Project(Content::Code) => (Scope::Paragraph, true),
            callout::Kind::Value | callout::Kind::Project(Content::Ignore) => {
                self.read_value(item);
                return;
            }
            callout::Kind::Outline => {
                self.outline(item, cut, paragraph);
                return;
            }
        };
        self.markup_ranges_by_paragraph.entry(key(paragraph)).or_default().push(0..cut);
        let previous_is_code_callout = std::mem::replace(&mut self.is_code_callout, is_code_callout);
        let ctx = BlockContext { outer_scope: None, direct_scope: scope, level: DocumentLevel::Nested };
        self.walk_container(item, ContainerKind::ListItem, |walk| walk.children(item, ctx));
        self.is_code_callout = previous_is_code_callout;
    }

    /// Reads `node`, a callout or an aside that contains a value and no prose.
    fn read_value(&mut self, node: Node<'_>) {
        for index in node_source::line_indices_of(node) {
            let line_end = self.starts.get(index + 1).copied().unwrap_or(self.source.text.len());
            let line = &self.source.text[self.starts[index]..line_end];
            // The marker of a block quote is not a part of the value.
            let value_start = line_end - line.trim_start_matches([' ', '\t', '>']).len();
            self.output
                .add_value_lines(&self.source.text[value_start..line_end], &self.source.places[value_start..line_end]);
        }
    }

    /// Reads an outline of parameters.
    /// The guide ("Describe the parameters of a method") describes a `Parameters:` item that contains nested
    /// `name: description` items.
    /// Those items are the parameters.
    /// The label of each parameter is markup, and its description is a paragraph.
    /// `extractInnerTagOutline` of swift-docc drops three parts.
    /// The first is the text of the item that contains the outline.
    /// The second is each block that is not a bullet list.
    /// The third is each nested item that has no label, such as one whose name is in backticks.
    /// No page describes those parts, so they are prose.
    /// The text of the item is a paragraph, and the other blocks and the unlabeled items retain their own scopes.
    fn outline(&mut self, item: Node<'_>, cut: usize, paragraph: Node<'_>) {
        self.markup_ranges_by_paragraph.entry(key(paragraph)).or_default().push(0..cut);
        let ctx = BlockContext { outer_scope: None, direct_scope: Scope::Paragraph, level: DocumentLevel::Nested };
        self.walk_container(item, ContainerKind::ListItem, |walk| {
            for child in item.children() {
                if matches!(&child.data.borrow().value, NodeValue::List(list) if list.list_type == ListType::Bullet) {
                    walk.parameters(child, ctx);
                } else {
                    walk.block(child, ctx);
                }
            }
        });
    }

    /// Reads a bullet list under the item of an outline.
    /// The items that have a label are the parameters, and the other items are ordinary items.
    fn parameters(&mut self, list: Node<'_>, ctx: BlockContext) {
        let mut ordinary = Vec::new();
        for nested in list.children() {
            if let Some(label) = self.label(nested, LabelRequirement::RequireName) {
                self.markup_ranges_by_paragraph.entry(key(label.paragraph)).or_default().push(0..label.spaces);
                self.walk_container(nested, ContainerKind::ListItem, |walk| walk.children(nested, ctx));
            } else {
                self.block(nested, ctx);
                ordinary.push(nested);
            }
        }
        if !ordinary.is_empty() {
            self.list(list, ordinary.into_iter());
        }
    }

    /// Adds the block of the inline content of `node`, and a block for the alt text of each of its images.
    /// Returns the index of the block of the text.
    /// It returns `None` when the node contains no word.
    /// Examples are a heading with no text and the label of a callout alone.
    fn unit(&mut self, node: Node<'_>, scope: Scope) -> Option<usize> {
        let markup_ranges = self.markup_ranges_by_paragraph.get(&key(node)).cloned().unwrap_or_default();
        let mut text = Block::new(scope);
        self.open_inline.clear();
        self.inline(node, &mut text, &markup_ranges, InlineContext::Normal);
        self.output.html_tags.extend(self.open_inline.take_tags(&text));
        let index = self.output.blocks.len();
        let has_runs = !text.runs.is_empty();
        text.lead = Arc::new(self.lead_after_label(node, &markup_ranges));
        let mut alt_blocks = std::mem::take(&mut self.alt_blocks);
        assign_lead(&mut alt_blocks, &text.lead);
        if has_runs {
            self.output.blocks.push(text);
        }
        self.output.blocks.extend(alt_blocks.into_iter().filter(|alt| !alt.runs.is_empty()));
        has_runs.then_some(index)
    }

    /// Adds the runs of the inline nodes under `node` to `block`.
    /// The bytes in `markup_ranges` are the label of a callout or an aside, a keyword or a colon, which are markup.
    /// `context` is `InlineContext::AltText` for the text of an image, which contains no image of its own.
    /// The walk uses no recursion, because the marks of emphasis and of links nest as deeply as the text extends.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the enum belongs to the pinned comrak, so a new variant arrives only with a deliberate update"
    )]
    fn inline(&mut self, node: Node<'_>, block: &mut Block, markup_ranges: &[Range<usize>], context: InlineContext) {
        let kind = if self.is_code_callout { Kind::Masked } else { Kind::Prose };
        // `skip` identifies the node whose children the walk skips until its end.
        let mut skip: Option<usize> = None;
        for edge in node.traverse() {
            let child = match edge {
                NodeEdge::End(child) => {
                    if skip == Some(key(child)) {
                        skip = None;
                    }
                    continue;
                }
                NodeEdge::Start(child) => child,
            };
            if skip.is_some() || std::ptr::eq(child, node) {
                continue;
            }
            let value = child.data.borrow().value.clone();
            // As in an HTML block, `script` and `style` text is not prose, and `code`, `kbd` and `samp` text is code.
            let is_hidden = self.open_inline.is_hidden();
            match value {
                NodeValue::Text(_)
                | NodeValue::Code(_)
                | NodeValue::SoftBreak
                | NodeValue::LineBreak
                | NodeValue::Image(_)
                    if is_hidden =>
                {
                    skip = Some(key(child));
                }
                NodeValue::Text(literal) => {
                    let span = self.text_lines().byte_range_of(child);
                    let kind = if self.open_inline.is_code() { Kind::Masked } else { kind };
                    for LiteralChar { ch, offset } in self.source.literal_chars(&literal, span) {
                        if !markup_ranges.iter().any(|range| range.contains(&offset)) {
                            push(&mut block.runs, kind, ch, self.source.place(offset));
                        }
                    }
                }
                NodeValue::Code(code) => {
                    self.push_code_range(self.text_lines().content_range_of(child, code.num_backticks), block);
                }
                // A paragraph whose label ends its first line has no words before the break.
                // So the walk omits the break.
                // A `<br>` at the end of a line produces the break of that line, so the line break there produces none.
                NodeValue::SoftBreak | NodeValue::LineBreak if !block.runs.is_empty() => {
                    block.end_line(node_source::break_of(&value));
                }
                // The guide describes no HTML, so a tag is markup and the text between tags stays prose, as the shared
                // HTML grammar reads it.
                NodeValue::HtmlInline(literal) => {
                    let is_html_code = self.open_inline.is_code();
                    let tag_place = self.source.place(self.text_lines().byte_range_of(child).start);
                    let has_line_break = self.open_inline.read(&literal, tag_place, html::HTML) && !is_hidden;
                    // A `<br>` breaks its line in HTML, so the words around it stay apart, as at a hard line break.
                    if has_line_break && !block.runs.is_empty() {
                        block.end_line(Break::Hard);
                    }
                    let span = self.text_lines().byte_range_of(child);
                    if let Some(line_number) = self.source.place(span.start).map(|place| place.line) {
                        self.output.markup.entry(line_number).or_default().push(literal.clone());
                    }
                    // The text of an image is plain text in CommonMark, so an `<img>` inside one produces no alt text.
                    // An `<img>` inside a code or non-prose element produces no alt text, as in an HTML block.
                    if context == InlineContext::Normal && !self.is_code_callout && !is_hidden && !is_html_code {
                        // swift-cmark decodes no character reference in raw HTML, so each reference stays as written.
                        self.alt_blocks.extend(html::inline_alt_blocks(
                            self.source,
                            &literal,
                            span,
                            html::HTML,
                            gfm::decodes_nothing,
                        ));
                    }
                }
                // The address of an autolink is code, and the text of a link in `[]` is prose.
                NodeValue::Link(_) => {
                    // The walk enters a link in `[]` also in hidden text.
                    // The text of the link can contain the end tag of the hidden element.
                    if let Some(address_range) = self.text_lines().autolink_range_of(child) {
                        if !is_hidden {
                            self.push_code_range(address_range, block);
                        }
                        skip = Some(key(child));
                    }
                }
                // CommonMark assigns the alt text of an image inside another image to the outer one.
                // So the reader treats the nodes inside such an image as part of that text.
                NodeValue::Image(_) if context == InlineContext::Normal => {
                    if !self.is_code_callout {
                        let mut alt = Block::new(Scope::AltText);
                        // The alt text is a block of its own.
                        // An element that it opens or closes does not change the text after the image.
                        let alt_text_open_elements = self.open_inline.for_alt_text();
                        let outer_open_elements = std::mem::replace(&mut self.open_inline, alt_text_open_elements);
                        self.inline(child, &mut alt, &[], InlineContext::AltText);
                        self.output.html_tags.extend(self.open_inline.take_tags(&alt));
                        self.open_inline = outer_open_elements;
                        self.alt_blocks.push(alt);
                    }
                    skip = Some(key(child));
                }
                _ => {}
            }
        }
    }

    /// Adds the bytes of the run in `range` to `block` as code.
    fn push_code_range(&self, range: Range<usize>, block: &mut Block) {
        self.containers.push_code_range(range, &self.text_lines(), &mut block.runs);
    }
}
