// SPDX-License-Identifier: MIT
//! This module converts the elements of a doc comment into blocks.
//!
//! `roxmltree` builds the tree and records the byte range of each element, comment and instruction.
//! It joins adjacent text and CDATA into one text node, retains only the first range, and decodes the references
//! (`append_text` and `merge_text` in `roxmltree-0.21.2/src/parse.rs`).
//! So no text originates from a text node.
//! The reader reads the text from the gaps between the other children of an element, in the comment itself.
//! There the CDATA delimiters and the references remain as the author wrote them.
//!
//! Each element has a role that `xmldoc/README.md` specifies.
//! An element opens a block of prose, marks words inside a block, is code, or contains nothing to read.
//! The tags are markup in a block.
//! Except for top-level unknown elements and labeled `seealso` elements, no block contains the tags of an element that
//! opens it.

use std::ops::Range;
use std::sync::Arc;

use roxmltree::{Document, Node, NodeType};

use super::ProjectTags;
use super::entities;
use super::xml::Fragment;
use crate::parse::doc_comments::{MatchCase, TagList};
use crate::parse::ir::blocks::{Block, BlockLead, BlockList, Break, Kind, ReaderOutput, Skip, push, push_literal};
use crate::parse::ir::map::{Place, Scope};
use crate::parse::markdown::{Source, gfm, html};
use crate::parse::nesting::NestingOverflow;

/// This constant specifies the Markdown of a CDATA section in a `remarks` as CommonMark with the tables of GFM.
/// docfx 2.82.0 reads an alert with a block parser of its own (`QuoteSectionNoteParser.cs`).
/// docfx decodes no reference in an HTML block, so the shared HTML grammar decodes none.
const MARKDOWN: gfm::Format = gfm::Format {
    extensions: gfm::ExtensionSet::Tables,
    reads_alerts: true,
    elements: html::HTML,
    decodes: gfm::decodes_nothing,
    names: None,
};

/// Returns the blocks of the elements of `document`, which `fragment` parsed from `source`.
/// The Markdown of a CDATA section can nest past the limit.
/// This function then returns the opener of the first level past that limit.
pub(super) fn project(
    source: &Source,
    fragment: &Fragment,
    document: &Document<'_>,
    tags: &ProjectTags,
) -> Result<ReaderOutput, NestingOverflow> {
    let mut projector = Projector {
        source,
        fragment,
        tags,
        output: ReaderOutput::default(),
        open_block: None,
        lead_block_index: None,
        nesting_overflow: None,
    };
    // No documentation describes the text at the top level, so `xmldoc/README.md` reads it as a place of prose of its
    // own.
    // The elements that mark words, such as `b` or `see`, are not places of prose of their own there either.
    // They stay in the block of the text around them, as inside a sentence.
    let top_ctx = ElementContext {
        scope: Scope::Paragraph,
        is_in_list_item: false,
        kind: Kind::Prose,
        is_top_level: true,
        depth: 0,
        text_syntax: TextSyntax::Xml,
    };
    if let Some(root) = document.root().first_child() {
        projector.children(&root, 0..source.text.len(), top_ctx, ChildContext::Anywhere);
    }
    match projector.nesting_overflow {
        Some(overflow) => Err(overflow),
        None => Ok(projector.finish()),
    }
}

/// This struct is what an element passes to its children.
#[derive(Clone, Copy)]
struct ElementContext {
    /// This is the scope of the blocks that the children open.
    scope: Scope,
    /// This is true inside the `item` of a list, where a `para` is a list item.
    is_in_list_item: bool,
    /// This is `Kind::Prose`, and `Kind::Masked` inside a code element or an unlabeled link target.
    kind: Kind,
    /// This is true at the top level of the comment, outside every element.
    is_top_level: bool,
    /// This is the number of elements around the children.
    depth: usize,
    text_syntax: TextSyntax,
}

/// This enum specifies what the parsers read in the text of an element.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TextSyntax {
    /// The text is XML, and a CDATA section in it is text as written.
    Xml,
    /// The text is that of a `remarks`, where Learn passes a CDATA section to a Markdown reader.
    XmlWithMarkdown,
    /// The text is that of a CDATA section that is not Markdown.
    Literal,
}

/// This enum specifies which context-specific child elements `Projector::role` recognizes inside the current element.
#[derive(Clone, Copy)]
enum ChildContext {
    /// `Projector::role` recognizes only elements valid anywhere.
    Anywhere,
    /// Inside a `list` (`BlockList` index), `Projector::role` recognizes `item` and `listheader`.
    List(usize),
    /// Inside an `item` or a `listheader`, `Projector::role` recognizes `term` and `description`.
    ListEntry,
}

/// This enum is what an element does to the blocks.
#[derive(Clone, Copy)]
enum ElementRole {
    /// The element opens a place of prose, such as `summary`.
    PlaceOfProse,
    Para,
    Br,
    List,
    /// The element is an `item` of the list with this index.
    Item(usize),
    /// The element is the `description` or the `term` of an item, or the `listheader` of a list that is not a table.
    /// Its content is a block of its own, and a `term` or a `description` in a `listheader` is one too.
    ListPart(ChildContext),
    /// The element is a `code` block.
    CodeBlock,
    /// The element marks words in its place, such as `b`.
    Inline,
    /// The documentation does not define the element, or the project classifies it as prose.
    /// It marks words in its place, and at the top level it is a place of prose of its own.
    Unknown,
    /// The content of the element is code, such as `c`.
    Code,
    /// The element names a target.
    /// The field lists the attributes that can contain it, by rank.
    /// For `see`, the rank is the order in which Learn lists its attributes, which are `cref`, `href` and `langword`.
    Link(&'static [&'static str]),
    /// The element is a `seealso`: its label is prose as that of `see`, and without a label it produces no block.
    SeeAlso,
    /// The element and its whole content produce no block.
    Skip,
}

struct Projector<'a> {
    source: &'a Source,
    fragment: &'a Fragment,
    tags: &'a ProjectTags,
    output: ReaderOutput,
    open_block: Option<Block>,
    /// This is the index of the last block that ended, which a `list` right after it uses as its lead.
    lead_block_index: Option<usize>,
    /// This marks the opener of the first level past the limit of nesting in the Markdown of a CDATA section.
    nesting_overflow: Option<NestingOverflow>,
}

/// This struct contains the opening and closing tag byte ranges of an element in the text of the comment.
/// The closing range is empty for an element that ends with `/>`.
struct TagPair {
    open: Range<usize>,
    close: Range<usize>,
}

impl Projector<'_> {
    fn finish(mut self) -> ReaderOutput {
        self.flush();
        self.output
    }

    /// Returns the range of `node` in the text of the comment.
    fn range_of(&self, node: &Node<'_, '_>) -> Range<usize> {
        let range = node.range();
        self.fragment.source_offset(range.start)..self.fragment.source_offset(range.end)
    }

    fn tag_pair_of(&self, element: &Node<'_, '_>) -> TagPair {
        let text = self.fragment.wrapped_text();
        let range = element.range();
        let open_end = open_tag_end(text, &range);
        let close_start = if text[..open_end].ends_with("/>") {
            range.end
        } else {
            text[open_end..range.end].rfind("</").map_or(range.end, |offset| open_end + offset)
        };
        let to_source = |offset| self.fragment.source_offset(offset);
        TagPair {
            open: to_source(range.start)..to_source(open_end),
            close: to_source(close_start)..to_source(range.end),
        }
    }

    /// Returns the byte range in the text of the comment for the value of the attribute `name` of `element`.
    /// An empty value produces `None`.
    fn attribute_value_range(&self, element: &Node<'_, '_>, name: &str) -> Option<Range<usize>> {
        let attribute =
            element.attributes().find(|attribute| attribute.name() == name && attribute.namespace().is_none())?;
        let text = self.fragment.wrapped_text();
        let range = attribute.range();
        let equals_offset = range.start + text[range.clone()].find('=')?;
        let quote_offset = equals_offset + 1 + text[equals_offset + 1..range.end].find(['"', '\''])?;
        let value_range = self.fragment.source_offset(quote_offset + 1)..self.fragment.source_offset(range.end - 1);
        (value_range.start < value_range.end).then_some(value_range)
    }

    fn place_at(&self, offset: usize) -> Option<Place> {
        self.source.places.get(offset).copied().flatten()
    }

    /// Reads the children of `parent`, whose content is `content` in the text of the comment.
    /// The gaps between the non-text children contain the text, the references and the CDATA sections.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the enum belongs to the pinned roxmltree, so a new variant arrives only with a deliberate update"
    )]
    fn children(
        &mut self,
        parent: &Node<'_, '_>,
        content: Range<usize>,
        ctx: ElementContext,
        child_context: ChildContext,
    ) {
        let mut cursor = content.start;
        for child in parent.children().filter(|child| !child.is_text()) {
            let range = self.range_of(&child);
            let start = range.start.max(cursor);
            self.gap(cursor..start, ctx);
            self.end_of_place(child_context);
            match child.node_type() {
                NodeType::Element => self.element(&child, ctx, child_context),
                NodeType::Comment => self.comment(range.clone()),
                NodeType::PI => self.markup(ctx, range.clone()),
                _ => {}
            }
            self.end_of_place(child_context);
            cursor = range.end.max(cursor);
        }
        self.gap(cursor..content.end.max(cursor), ctx);
        self.end_of_place(child_context);
    }

    /// Ends the block where a list contains text or an element outside its items: each is a place of its own.
    /// No documentation describes the text of an item outside its `description`, so `xmldoc/README.md` reads it as
    /// prose.
    /// An item contains its text and its inline elements in one block, as `SingleInitNullable.cs` of Roslyn writes
    /// them.
    fn end_of_place(&mut self, child_context: ChildContext) {
        if matches!(child_context, ChildContext::List(_)) {
            self.flush();
        }
    }

    fn role(&self, element: &Node<'_, '_>, ctx: ElementContext, child_context: ChildContext) -> ElementRole {
        let tag = element.tag_name();
        // A prefixed or namespaced name is another name than the one of the documentation.
        let name = if tag.namespace().is_none() { tag.name() } else { "" };
        // Inside a code element, retain nested block tags as masked inline runs instead of opening prose blocks.
        let is_code = ctx.kind == Kind::Masked;
        match (child_context, name) {
            (ChildContext::List(list_index), "item") => return ElementRole::Item(list_index),
            (ChildContext::List(_), "listheader") => return ElementRole::ListPart(ChildContext::ListEntry),
            (ChildContext::ListEntry, "term" | "description") => return ElementRole::ListPart(ChildContext::Anywhere),
            _ => {}
        }
        match name {
            "summary" | "remarks" | "returns" | "value" | "param" | "typeparam" | "exception" | "permission"
            | "safety" | "example" => {
                if is_code {
                    ElementRole::Inline
                } else {
                    ElementRole::PlaceOfProse
                }
            }
            "para" if !is_code => ElementRole::Para,
            "list" if !is_code => ElementRole::List,
            "code" if !is_code => ElementRole::CodeBlock,
            "br" => ElementRole::Br,
            "c" | "tt" => ElementRole::Code,
            "b" | "i" | "u" => ElementRole::Inline,
            "see" => ElementRole::Link(&["cref", "href", "langword"]),
            "a" => ElementRole::Link(&["href"]),
            "paramref" | "typeparamref" => ElementRole::Link(&["name"]),
            "seealso" => ElementRole::SeeAlso,
            "inheritdoc" | "include" => ElementRole::Skip,
            _ if name.is_empty() => ElementRole::Unknown,
            // A tag of the documentation retains its own reading.
            _ => match self.tags.list_of(name, MatchCase::Exact) {
                Some(TagList::Code) => ElementRole::Code,
                Some(TagList::Ignore) => ElementRole::Skip,
                Some(TagList::Prose) | None => ElementRole::Unknown,
            },
        }
    }

    fn element(&mut self, element: &Node<'_, '_>, ctx: ElementContext, child_context: ChildContext) {
        let tag_pair = self.tag_pair_of(element);
        let content = tag_pair.open.end..tag_pair.close.start.max(tag_pair.open.end);
        let is_top_level = ctx.is_top_level;
        let ctx = ElementContext { is_top_level: false, depth: ctx.depth + 1, ..ctx };
        match self.role(element, ctx, child_context) {
            ElementRole::PlaceOfProse => {
                // Learn assigns each of these elements its own description.
                // So one inside another is a block of its own, and the text on each side of it is a block too.
                self.flush();
                self.lead_block_index = None;
                let tag = element.tag_name();
                let is_remarks = tag.namespace().is_none() && tag.name() == "remarks";
                let inner_ctx = ElementContext {
                    scope: Scope::Paragraph,
                    is_in_list_item: false,
                    kind: Kind::Prose,
                    text_syntax: if is_remarks { TextSyntax::XmlWithMarkdown } else { TextSyntax::Xml },
                    ..ctx
                };
                self.children(element, content, inner_ctx, ChildContext::Anywhere);
                self.flush();
            }
            ElementRole::Para => {
                self.flush();
                let inner_ctx = ElementContext {
                    scope: if ctx.is_in_list_item { Scope::ListItem } else { Scope::Paragraph },
                    ..ctx
                };
                self.children(element, content, inner_ctx, ChildContext::Anywhere);
                self.flush();
            }
            ElementRole::Br => {
                // A `br` ends its line wherever it occurs, also in the code of a `c`, as in HTML.
                self.markup(ctx, tag_pair.open.clone());
                let block = self.open_block.get_or_insert_with(|| Block::new(ctx.scope));
                // A `br` at the start of a block starts no line, as `put` drops a line feed there.
                if block.runs.iter().any(|run| run.kind != Kind::Dropped) {
                    block.end_line(Break::Hard);
                }
            }
            ElementRole::List => self.list(element, &tag_pair, content, ctx),
            ElementRole::Item(list_index) => {
                let first_block_index = self.output.blocks.len();
                self.flush();
                self.lead_block_index = None;
                let inner_ctx =
                    ElementContext { scope: Scope::ListItem, is_in_list_item: true, kind: Kind::Prose, ..ctx };
                self.children(element, content, inner_ctx, ChildContext::ListEntry);
                self.flush();
                if self.output.blocks.len() > first_block_index {
                    self.output.lists[list_index].item_block_indices.push(first_block_index);
                }
            }
            ElementRole::ListPart(inner_context) => {
                self.flush();
                self.children(element, content, ctx, inner_context);
                self.flush();
            }
            ElementRole::CodeBlock => {
                self.flush();
                self.lead_block_index = None;
                let range = tag_pair.open.start..tag_pair.close.end;
                for place in self.source.places.get(range).unwrap_or_default().iter().flatten() {
                    // `table` reports the lines of a table, so a `Skip::Table` on the same line stays.
                    self.output.skips.entry(place.line).or_insert(Skip::Code);
                }
            }
            ElementRole::Inline => self.inline(element, &tag_pair, content, ctx),
            ElementRole::Unknown => {
                // No documentation describes the element, so `xmldoc/README.md` reads its text as prose.
                // Inside a sentence its text is part of the sentence, and at the top level it is a paragraph.
                if is_top_level {
                    self.flush();
                    self.lead_block_index = None;
                }
                self.inline(element, &tag_pair, content, ctx);
                if is_top_level {
                    self.flush();
                }
            }
            ElementRole::Code => self.inline(element, &tag_pair, content, ElementContext { kind: Kind::Masked, ..ctx }),
            ElementRole::Link(attribute_names) => self.link(element, &tag_pair, content, attribute_names, ctx),
            ElementRole::SeeAlso => {
                // At the top level an entry of the list of related links appears alone.
                // In a sentence its label is part of the sentence, as the label of a `see` is.
                if is_top_level {
                    self.flush();
                    self.lead_block_index = None;
                }
                if has_label(element) {
                    self.markup(ctx, tag_pair.open.clone());
                    self.children(element, content, ctx, ChildContext::Anywhere);
                    self.markup(ctx, tag_pair.close.clone());
                }
                if is_top_level {
                    self.flush();
                }
            }
            ElementRole::Skip => {}
        }
    }

    /// Reads an element that marks words in its place: its tags are markup, and `inner_ctx` reads its content.
    fn inline(&mut self, element: &Node<'_, '_>, tag_pair: &TagPair, content: Range<usize>, inner_ctx: ElementContext) {
        self.markup(inner_ctx, tag_pair.open.clone());
        self.children(element, content, inner_ctx, ChildContext::Anywhere);
        self.markup(inner_ctx, tag_pair.close.clone());
    }

    /// Reads a `list`.
    /// A table produces no block, and the description of each item of another list is a list item.
    fn list(&mut self, list: &Node<'_, '_>, tag_pair: &TagPair, content: Range<usize>, ctx: ElementContext) {
        self.flush();
        let lead_block_index = self.lead_block_index.take();
        if list.attribute("type") == Some("table") {
            let range = tag_pair.open.start..tag_pair.close.end;
            let places = self.source.places.get(range).unwrap_or_default().iter().flatten();
            self.output.skips.extend(places.map(|place| (place.line, Skip::Table)));
            return;
        }
        let list_index = self.output.lists.len();
        self.output.lists.push(BlockList { lead_block_index, item_block_indices: Vec::new() });
        // No documentation describes the text of a list outside its items, so `xmldoc/README.md` reads it as a
        // paragraph.
        let inner_ctx = ElementContext { scope: Scope::Paragraph, is_in_list_item: false, ..ctx };
        self.children(list, content, inner_ctx, ChildContext::List(list_index));
        self.flush();
        // Clear `lead_block_index` after flushing so a following list does not attach to the last item of this list.
        self.lead_block_index = None;
    }

    /// Reads `see`, `a`, `paramref` and `typeparamref`.
    /// The label is prose, as the text of a link is in the documentation, and the tags are markup.
    /// An element without a label produces the value of its first attribute in `attribute_names` as a word of code.
    fn link(
        &mut self,
        element: &Node<'_, '_>,
        tag_pair: &TagPair,
        content: Range<usize>,
        attribute_names: &[&str],
        ctx: ElementContext,
    ) {
        if has_label(element) {
            self.markup(ctx, tag_pair.open.clone());
            self.children(element, content, ctx, ChildContext::Anywhere);
            self.markup(ctx, tag_pair.close.clone());
            return;
        }
        match attribute_names.iter().find_map(|name| self.attribute_value_range(element, name)) {
            Some(target_range) => {
                self.markup(ctx, tag_pair.open.start..target_range.start);
                self.gap(target_range.clone(), ElementContext { kind: Kind::Masked, ..ctx });
                self.markup(ctx, target_range.end..tag_pair.open.end);
            }
            None => self.markup(ctx, tag_pair.open.clone()),
        }
        self.markup_content(element, content, ctx);
        self.markup(ctx, tag_pair.close.clone());
    }

    /// Reads the content of an element without a label.
    /// The content consists of blanks, comments and instructions.
    /// The blanks and the instructions are markup, and an XML comment is the markup of its line, as everywhere else.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the enum belongs to the pinned roxmltree, so a new variant arrives only with a deliberate update"
    )]
    fn markup_content(&mut self, element: &Node<'_, '_>, content: Range<usize>, ctx: ElementContext) {
        let mut cursor = content.start;
        for child in element.children().filter(|child| !child.is_text()) {
            let range = self.range_of(&child);
            self.markup(ctx, cursor..range.start.max(cursor));
            match child.node_type() {
                NodeType::Comment => self.comment(range.clone()),
                _ => self.markup(ctx, range.clone()),
            }
            cursor = range.end.max(cursor);
        }
        self.markup(ctx, cursor..content.end.max(cursor));
    }

    /// Records an XML comment as the markup of its first line.
    /// A directive of Tersely in it is a directive of the file, which the parse layer reads from the markup.
    fn comment(&mut self, range: Range<usize>) {
        if let Some(place) = self.place_at(range.start) {
            self.output.markup.entry(place.line).or_default().push(self.source.text[range].to_string());
        }
    }

    /// Reads the references, CDATA sections and characters in `range`, which contains no element.
    fn gap(&mut self, range: Range<usize>, ctx: ElementContext) {
        let source = self.source;
        let mut cursor = range.start;
        while cursor < range.end {
            let rest = &source.text[cursor..range.end];
            if rest.starts_with("<![CDATA[") {
                let body_start = cursor + "<![CDATA[".len();
                let close_start =
                    source.text[body_start..range.end].find("]]>").map_or(range.end, |offset| body_start + offset);
                let section_end = (close_start + "]]>".len()).min(range.end);
                self.markup(ctx, cursor..body_start);
                if ctx.text_syntax == TextSyntax::XmlWithMarkdown && ctx.kind == Kind::Prose {
                    self.markdown(body_start..close_start, ctx);
                } else {
                    // A CDATA section retains its references unchanged (XML 1.0, section 2.7).
                    // XML also reads no element in it, so the text cannot mark code.
                    let literal_ctx = ElementContext { text_syntax: TextSyntax::Literal, ..ctx };
                    for (offset, ch) in source.text[body_start..close_start].char_indices() {
                        self.put(literal_ctx, ch, self.place_at(body_start + offset));
                    }
                }
                self.markup(ctx, close_start..section_end);
                cursor = section_end;
            } else if let Some(semicolon_offset) = rest.find(';').filter(|_| rest.starts_with('&'))
                && let Some(decoded_text) = entities::decode(&rest[..=semicolon_offset])
            {
                let place = self.place_at(cursor);
                for ch in decoded_text.chars() {
                    self.put(ctx, ch, place);
                }
                cursor += semicolon_offset + 1;
            } else if let Some(ch) = rest.chars().next() {
                self.put(ctx, ch, self.place_at(cursor));
                cursor += ch.len_utf8();
            }
        }
    }

    /// Reads the text of `range`, the content of a CDATA section in a `remarks`, as Markdown.
    /// Learn says that tools such as docfx process the Markdown in such a section.
    /// The blocks of the Markdown follow the blocks that are before it, and the text after the section starts a block.
    /// The block quotes and the lists of the section count with the elements around it against the limit of nesting.
    fn markdown(&mut self, range: Range<usize>, ctx: ElementContext) {
        self.flush();
        let section_source = Source {
            text: self.source.text[range.clone()].to_string(),
            places: self.source.places.get(range).map(<[Option<Place>]>::to_vec).unwrap_or_default(),
        };
        // docfx 2.82.0 reads the Markdown with Markdig 1.6.0 and `UseDocfxExtensions` in `MarkdownExtensions.cs`.
        // This reader parses it with `comrak` as CommonMark with the tables of GFM.
        // `UseAutoLinks` links a bare URL by its own grammar.
        // Linking is rendering, and the reader follows no rendering.
        // So the unit step masks a bare URL with the ends that GFM assigns it.
        // Math (`UseMathematics`), strikethrough (`UseEmphasisExtras`) and emoji (`UseEmojiAndSmiley(false)`) read as
        // text here.
        // Except for alerts, the syntax of docfx reads as text too.
        // That syntax is the rest of `UseQuoteSectionNote`, `UseTabGroup`, `UseRow`, `UseNestedColumn`,
        // `UseTripleColon`, `UseMonikerRange`, `UseIncludeFile`, `UseCodeSnippet` and `UsePlantUml`.
        // This reader decodes no reference in an HTML block of a section, because docfx decodes none there.
        let mut markdown_output = match gfm::blocks_inside(&section_source, MARKDOWN, ctx.depth) {
            Ok(markdown_output) => markdown_output,
            Err(overflow) => {
                self.nesting_overflow.get_or_insert(overflow);
                return;
            }
        };
        for block in &mut markdown_output.blocks {
            // A paragraph in an item is a list item, as in the `para` of an item.
            if block.scope == Scope::Paragraph {
                block.scope = ctx.scope;
            }
        }
        let has_blocks = !markdown_output.blocks.is_empty();
        self.output.append(markdown_output);
        if has_blocks {
            self.lead_block_index = Some(self.output.blocks.len() - 1);
        }
    }

    /// Adds the bytes of `range` as markup to the block that is open.
    fn markup(&mut self, ctx: ElementContext, range: Range<usize>) {
        let source = self.source;
        for (offset, ch) in source.text[range.clone()].char_indices() {
            self.put(ElementContext { kind: Kind::Dropped, ..ctx }, ch, self.place_at(range.start + offset));
        }
    }

    /// Adds `ch` to the block that is open, and opens a block with the scope of `ctx` when no block is open.
    /// Blanks and line breaks at the start of a block, and after a line end, start no word, so `put` drops them.
    /// A line feed and a carriage return are a break.
    /// The reason is that the standard (`New_Line_Character`) and `FormatComment` in `DocumentationCommentCompiler.cs`
    /// end a line at a lone `\r` too.
    /// Like the break of a `br`, the break has no place, and its neighbors retain their places.
    /// So a lone `\r` inside a line of the source adds a break to the block there.
    fn put(&mut self, ctx: ElementContext, ch: char, place: Option<Place>) {
        let ElementContext { scope, kind, text_syntax, .. } = ctx;
        let block = self.open_block.get_or_insert_with(|| Block::new(scope));
        if kind == Kind::Dropped {
            push(&mut block.runs, kind, ch, place);
            return;
        }
        let last_content_run = block.runs.iter().rev().find(|run| run.kind != Kind::Dropped);
        let is_after_break = last_content_run.is_some_and(|run| run.kind.is_break());
        match ch {
            '\n' | '\r' => {
                if last_content_run.is_some() && !is_after_break {
                    push(&mut block.runs, Kind::Break(Break::Soft), '\n', None);
                }
            }
            ' ' | '\t' if last_content_run.is_none() || is_after_break => {}
            _ if text_syntax == TextSyntax::Literal && kind == Kind::Prose => push_literal(&mut block.runs, ch, place),
            _ => push(&mut block.runs, kind, ch, place),
        }
    }

    /// Ends the open block, and returns its index when it contains prose.
    fn flush(&mut self) -> Option<usize> {
        let mut block = self.open_block.take()?;
        trim_end(&mut block);
        block.lead = Arc::new(BlockLead::of_runs(&block.runs));
        if !block.runs.iter().any(|run| run.kind == Kind::Prose && run.text.chars().any(|ch| !ch.is_whitespace())) {
            return None;
        }
        self.output.blocks.push(block);
        self.lead_block_index = Some(self.output.blocks.len() - 1);
        self.lead_block_index
    }
}

/// Reports whether `element` contains a label, which is an element or non-blank text.
fn has_label(element: &Node<'_, '_>) -> bool {
    element
        .children()
        .any(|child| child.is_element() || child.is_text() && child.text().is_some_and(|text| !text.trim().is_empty()))
}

/// Returns the offset after the start tag that begins at `range.start` in `text`.
/// A `>` inside a quoted value of an attribute ends no tag.
fn open_tag_end(text: &str, range: &Range<usize>) -> usize {
    let mut open_quote = None;
    for (offset, byte) in text.as_bytes()[range.clone()].iter().enumerate() {
        match (open_quote, byte) {
            (None, b'"' | b'\'') => open_quote = Some(*byte),
            (Some(quote), _) if quote == *byte => open_quote = None,
            (None, b'>') => return range.start + offset + 1,
            _ => {}
        }
    }
    range.end
}

/// Removes the line breaks and the blanks at the end of `block`, before the markup that closes it.
fn trim_end(block: &mut Block) {
    while let Some(index) = block.runs.iter().rposition(|run| run.kind != Kind::Dropped) {
        let run = &mut block.runs[index];
        if run.kind.is_break() {
            block.runs.remove(index);
            continue;
        }
        let trimmed_len = run.text.trim_end_matches([' ', '\t']).len();
        if trimmed_len == run.text.len() {
            break;
        }
        run.text.truncate(trimmed_len);
        run.places.truncate(trimmed_len);
        if run.text.is_empty() {
            block.runs.remove(index);
        } else {
            break;
        }
    }
}
