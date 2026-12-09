// SPDX-License-Identifier: MIT
//! This module reads the doc comments of Java: the block comments `/** */` and the Markdown comments `///` (JEP 467).
//!
//! The grammar `tree-sitter-javadoc` reads the tags of the comment, and the rules of HTML (`html.rs`) read the text
//! that the grammar leaves.
//! The reader gives each byte of the comment one of four kinds: prose, code, markup and the syntax of an inline tag.
//! The kinds of the bytes of a row decide its role, where its prose starts, and the text that the reader gets.
//! The documentation of the standard doclet, "Documentation Comment Specification for the Standard Doclet", names the
//! tags and the escape sequences.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::sync::LazyLock;

use fancy_regex::Regex as FancyRegex;
use tree_sitter::{Node, Parser, Tree};

use crate::extract::comments::doc_formats::cmark::{Tool, read_body};
use crate::extract::comments::doc_formats::commonmark::unindent;
use crate::extract::comments::doc_formats::html::{self, MarkupKind};
use crate::extract::comments::doc_formats::inline::{Edit, close_brace, outside_spans};
use crate::extract::comments::doc_formats::{DocFormat, DocStyle, Edited, Row};
use crate::extract::comments::extract::{Comment, Language};
use crate::extract::document::places_of;
use crate::extract::text::{Tags, span_ranges};

/// The kind of one byte of a doc comment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// No node of the grammar holds the byte: white space, or text that the reader does not know.
    None,
    Prose,
    Code,
    Markup,
    /// The syntax of an inline tag (`{@`, its name and `}`), which decides no role.
    Neutral,
}

/// The nodes of the grammar that are inline tags.
const INLINE_TAGS: &[&str] = &[
    "code_tag",
    "custom_inline_tag",
    "doc_root_tag",
    "index_tag",
    "inherit_doc_tag",
    "link_tag",
    "literal_tag",
    "return_tag",
    "snippet_tag",
    "summary_tag",
    "system_property_tag",
    "value_tag",
];

/// The nodes of the grammar that are block tags.
const BLOCK_TAGS: &[&str] = &[
    "author_tag",
    "custom_tag",
    "deprecated_tag",
    "hidden_tag",
    "param_tag",
    "provides_tag",
    "return_tag",
    "see_tag",
    "serial_data_tag",
    "serial_field_tag",
    "serial_tag",
    "since_tag",
    "spec_tag",
    "throws_tag",
    "uses_tag",
    "version_tag",
];

/// Returns the field of a block tag that holds its description.
/// The other tags of the grammar hold a value, a name or a reference, which is markup.
fn description_field(kind: &str) -> Option<&'static str> {
    match kind {
        "param_tag" | "provides_tag" | "return_tag" | "throws_tag" | "uses_tag" | "custom_tag" => Some("description"),
        "deprecated_tag" => Some("deprecated_text"),
        "serial_data_tag" => Some("data_description"),
        "serial_tag" | "serial_field_tag" => Some("field_description"),
        _ => None,
    }
}

/// Reports whether the first line of the block tag `name` is markup.
/// The description of `@apiNote`, `@implSpec` and `@implNote` is a text.
/// The first line of any other tag that the grammar does not know is the value of the tag.
fn first_line_is_markup(name: &str) -> bool {
    !matches!(name, "apiNote" | "implSpec" | "implNote")
}

thread_local! {
    static PARSER: RefCell<Option<Parser>> = const { RefCell::new(None) };
}

fn parse(src: &str) -> Option<Tree> {
    PARSER.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            let mut parser = Parser::new();
            parser.set_language(&tree_sitter_javadoc::LANGUAGE.into()).ok()?;
            *slot = Some(parser);
        }
        slot.as_mut()?.parse(src, None)
    })
}

/// The text that the grammar reads, with the offset of each row in it.
struct Feed {
    src: String,
    /// The byte of `src` where the text of each row starts.
    offsets: Vec<usize>,
    /// The bytes of `src` that open an escape sequence: the `@` of `@@` and `@*` at the start of a row, and of `*@/`.
    escapes: Vec<usize>,
}

impl Feed {
    /// Builds the text of a block comment: the opener, the rows, and the closer.
    fn block(rows: &[Row]) -> Self {
        let mut feed = Self { src: String::from("/**"), offsets: Vec::new(), escapes: Vec::new() };
        for row in rows {
            feed.push(row);
            feed.src.push('\n');
        }
        feed.src.push_str("*/");
        feed.finish()
    }

    /// Builds the text of Markdown comment lines: each row after `///`.
    fn lines(rows: &[Row]) -> Self {
        let mut feed = Self { src: String::new(), offsets: Vec::new(), escapes: Vec::new() };
        for row in rows {
            feed.src.push_str("/// ");
            feed.push(row);
            feed.src.push('\n');
        }
        feed.finish()
    }

    /// Appends the text of `row`, and masks what the grammar must not read.
    /// A star is the margin of a line for the grammar, so each star becomes a plus sign, which has the same length.
    /// The `@` of an escape sequence at the start of a row starts a tag, so it becomes a plus sign too.
    fn push(&mut self, row: &Row) {
        let base = self.src.len();
        self.offsets.push(base);
        let text = &row.text;
        let mut masked = text.replace('*', "+");
        let lead = text.len() - text.trim_start().len();
        if text[lead..].starts_with("@@") || text[lead..].starts_with("@*") {
            masked.replace_range(lead..=lead, "+");
            self.escapes.push(base + lead);
        }
        for (at, _) in text.match_indices("*@/") {
            self.escapes.push(base + at + 1);
        }
        self.src.push_str(&masked);
    }

    fn finish(mut self) -> Self {
        self.escapes.sort_unstable();
        self.escapes.dedup();
        self
    }
}

/// A block tag holds the bytes that it covers and its name.
struct Block {
    start: usize,
    end: usize,
    name: String,
    /// Whether the tag has a description, so that the text after it is a text.
    text: bool,
    /// Whether the tag is a `@see` of a string or of a link, which holds no text after it.
    quoted: bool,
}

/// A heading that opens and closes in one description.
struct Heading {
    start: usize,
    open_end: usize,
    close_start: usize,
    end: usize,
    level: usize,
}

/// The elements that hold the text of a description.
#[derive(Clone, Default)]
struct State {
    pre: usize,
    code: usize,
    table: usize,
    /// The start tag of a heading that no end tag has closed: the bytes where it starts and ends, and its level.
    heading: Option<(usize, usize, usize)>,
}

impl State {
    /// Returns the kind of the text here: code in `<pre>` and `<code>`, markup in a table, and prose elsewhere.
    fn text(&self) -> Kind {
        if self.table > 0 {
            Kind::Markup
        } else if self.pre + self.code > 0 {
            Kind::Code
        } else {
            Kind::Prose
        }
    }

    /// Returns the kind of a text that an inline tag shows as it is.
    fn code(&self) -> Kind {
        if self.table > 0 { Kind::Markup } else { Kind::Code }
    }
}

/// The kind of each byte of a comment, and the places that the HTML gives.
struct Analysis {
    kinds: Vec<Kind>,
    blocks: Vec<Block>,
    headings: Vec<Heading>,
    /// The bytes where a tag of a block element starts: text after it starts a paragraph.
    marks: Vec<usize>,
}

impl Analysis {
    fn of(src: &str, tree: &Tree) -> Self {
        let mut found =
            Self { kinds: vec![Kind::None; src.len()], blocks: Vec::new(), headings: Vec::new(), marks: Vec::new() };
        found.document(tree.root_node(), src);
        found.marks.sort_unstable();
        found
    }

    /// Reads the children of the root of a tree: the main description, the block tags and the text after them.
    fn document(&mut self, root: Node<'_>, src: &str) {
        let mut cursor = root.walk();
        for child in root.children(&mut cursor) {
            match child.kind() {
                "description" | "markdown_description" | "ERROR" => {
                    // The text after a block tag belongs to the tag.
                    // It is a text if the tag has a description, and a part of the value of the tag otherwise.
                    // A line that opens with an `@` that names no tag is a text, as a tag with a bad name is.
                    let stray_tag = src[child.start_byte()..child.end_byte()].trim_start().starts_with('@');
                    if self.blocks.last().is_some_and(|block| block.quoted) {
                        // The text after the string of `@see` makes the whole tag a text.
                        let (from, to) = self.blocks.last().map_or((0, 0), |block| (block.start, block.end));
                        self.scan(src, from, to, to, &mut State::default());
                        self.text_list(child, src, child.start_byte(), State::default());
                    } else if !stray_tag && self.blocks.last().is_some_and(|block| !block.text) {
                        self.fill(child.start_byte(), child.end_byte(), Kind::Markup);
                    } else {
                        self.text_list(child, src, child.start_byte(), State::default());
                    }
                }
                "markdown_fenced_code_block" => self.fill(child.start_byte(), child.end_byte(), Kind::Code),
                kind if BLOCK_TAGS.contains(&kind) => self.block(child, src),
                _ => {}
            }
        }
    }

    /// Reads `src[from..to]` as a document of its own, at its place.
    /// A block tag that the grammar read with the tags after it leaves these to the new tree.
    fn rest(&mut self, src: &str, from: usize, to: usize) {
        if from < 3 {
            return;
        }
        let mut again = String::with_capacity(to + 3);
        again.push_str("/**");
        again.extend(std::iter::repeat_n(' ', from - 3));
        again.push_str(&src[from..to]);
        again.push_str("\n*/");
        if let Some(tree) = parse(&again) {
            self.document(tree.root_node(), &again);
        }
    }

    fn fill(&mut self, from: usize, to: usize, kind: Kind) {
        let to = to.min(self.kinds.len());
        if from < to {
            self.kinds[from..to].fill(kind);
        }
    }

    /// Takes the white space after the name of an inline tag out of its text.
    fn trim_start_of(&mut self, node: Node<'_>, field: &str, src: &str) {
        if let Some(child) = node.child_by_field_name(field) {
            let from = child.start_byte();
            let text = &src[from..child.end_byte()];
            self.fill(from, from + text.len() - text.trim_start().len(), Kind::Neutral);
        }
    }

    fn fill_field(&mut self, node: Node<'_>, field: &str, kind: Kind) {
        let mut cursor = node.walk();
        let ranges: Vec<(usize, usize)> = node
            .children_by_field_name(field, &mut cursor)
            .map(|child| (child.start_byte(), child.end_byte()))
            .collect();
        for (from, to) in ranges {
            self.fill(from, to, kind);
        }
    }

    fn block(&mut self, node: Node<'_>, src: &str) {
        let name = node
            .child_by_field_name("name")
            .map_or("", |name| src[name.start_byte()..name.end_byte()].trim().trim_start_matches('@'))
            .to_string();
        let mut start = node.start_byte();
        while src[start..].starts_with(char::is_whitespace) {
            start += src[start..].chars().next().map_or(1, char::len_utf8);
        }
        let end = start + src[start..node.end_byte().max(start)].trim_end().len();
        let kind = node.kind();
        if is_erroneous(node) {
            // A tag with a name or a reference that is no name is text, as it stands.
            // The tag ends where the next line that opens with an `@` starts.
            let cut = src[start..end]
                .match_indices('\n')
                .map(|(at, _)| start + at + 1)
                .find(|&line| src[line..].trim_start().starts_with('@') && line < end);
            let stop = cut.unwrap_or(end);
            self.scan(src, start, stop, stop, &mut State::default());
            self.blocks.push(Block { start, end: stop, name, text: true, quoted: false });
            if let Some(line) = cut {
                self.rest(src, line, end);
            }
            return;
        }
        if let Some(field) = description_field(kind) {
            let mut cursor = node.walk();
            let descriptions: Vec<Node<'_>> = node.children_by_field_name(field, &mut cursor).collect();
            for description in descriptions {
                let mut from = description.start_byte();
                if kind == "serial_field_tag" {
                    // The grammar reads the type up to a bracket, so the brackets of an array type open the text.
                    let rest = &src[from..description.end_byte()];
                    let mut length = rest.len() - rest.trim_start().len();
                    while rest[length..].starts_with("[]") {
                        length += 2;
                    }
                    self.fill(from, from + length, Kind::Markup);
                    from += length;
                }
                self.text_list(description, src, from, State::default());
            }
        }
        if kind == "custom_tag" && first_line_is_markup(&name) {
            let line_end = src[start..].find('\n').map_or(src.len(), |at| start + at);
            self.fill(start, line_end, Kind::Markup);
        }
        self.blocks.push(Block {
            start,
            end,
            name,
            text: description_field(kind).is_some(),
            quoted: kind == "see_tag"
                && (node.child_by_field_name("string").is_some() || node.child_by_field_name("url_title").is_some()),
        });
    }

    /// Reads a description from byte `from`: the text between the inline tags is HTML, and each inline tag has its own
    /// rule.
    fn text_list(&mut self, node: Node<'_>, src: &str, from: usize, mut state: State) {
        let end = node.end_byte();
        let spans = inline_spans(node, src);
        // An HTML tag can hold an inline tag, as in `<a href="{@docRoot}/x">`.
        // So the HTML reads a text where each inline tag is a run of underscores.
        let mut masked = String::with_capacity(src.len());
        let mut copied = 0;
        for span in &spans {
            masked.push_str(&src[copied..span.start]);
            masked.extend(std::iter::repeat_n('_', span.end - span.start));
            copied = span.end;
        }
        masked.push_str(&src[copied..]);
        let mut at = from;
        for span in &spans {
            if span.start < at {
                continue;
            }
            at = self.scan(&masked, at, span.start, end, &mut state);
            if span.start < at {
                continue;
            }
            match span.node {
                Some(tag) => self.inline(tag, src, span.start, span.end, &state),
                None => self.erroneous(src, span.start, span.end, &state),
            }
            at = span.end;
        }
        self.scan(&masked, at, end, end, &mut state);
    }

    /// Reads the text of `src[from..gap_end]` as HTML and prose.
    /// A tag that starts in the text can end after `gap_end`, up to `limit`.
    /// It returns the byte where the reading stopped.
    fn scan(&mut self, src: &str, from: usize, gap_end: usize, limit: usize, state: &mut State) -> usize {
        let text = &src[..limit];
        let mut at = from;
        while at < gap_end {
            let next = text[at..gap_end].find('<').map_or(gap_end, |found| at + found);
            self.fill(at, next, state.text());
            if next >= gap_end {
                return gap_end;
            }
            let Some(markup) = html::markup_at(text, next) else {
                self.fill(next, next + 1, state.text());
                at = next + 1;
                continue;
            };
            self.fill(next, markup.end, Kind::Markup);
            at = markup.end;
            if markup.kind == MarkupKind::Comment {
                continue;
            }
            let opening = markup.kind == MarkupKind::Start;
            let count = |value: &mut usize| {
                if opening {
                    *value += 1;
                } else {
                    *value = value.saturating_sub(1);
                }
            };
            match markup.name.as_str() {
                "pre" => count(&mut state.pre),
                "code" => count(&mut state.code),
                "table" => count(&mut state.table),
                _ => {}
            }
            if html::is_block(&markup.name) {
                self.marks.push(next);
            }
            if let Some(level) = html::heading_level(&markup.name) {
                if opening {
                    state.heading = Some((next, markup.end, level));
                } else if let Some((start, open_end, open_level)) = state.heading.take()
                    && open_level == level
                {
                    self.headings.push(Heading { start, open_end, close_start: next, end: markup.end, level });
                }
            }
        }
        at
    }

    /// Reads the text of a field of an inline tag, which can hold inline tags of its own.
    fn nested_field(&mut self, node: Node<'_>, field: &str, src: &str, state: &State) {
        let mut cursor = node.walk();
        let ranges: Vec<(usize, usize)> = node
            .children_by_field_name(field, &mut cursor)
            .map(|child| (child.start_byte(), child.end_byte()))
            .collect();
        for (from, to) in ranges {
            self.nested(src, from, to, state);
        }
    }

    /// Reads `src[from..to]` as a description with the elements of `state` open.
    /// The grammar reads the text of an inline tag as it is, so this function parses the text again.
    fn nested(&mut self, src: &str, from: usize, to: usize, state: &State) {
        let from = from + src[from..to].len() - src[from..to].trim_start().len();
        if from >= to {
            return;
        }
        if src[from..to].contains("{@") && from >= 3 {
            // The text keeps its place: the bytes before it are blank, so the offsets of the new tree are the old ones.
            let mut again = String::with_capacity(to + 3);
            again.push_str("/**");
            again.extend(std::iter::repeat_n(' ', from - 3));
            again.push_str(&src[from..to]);
            again.push_str("\n*/");
            if let Some(tree) = parse(&again) {
                let root = tree.root_node();
                let mut cursor = root.walk();
                let descriptions: Vec<Node<'_>> =
                    root.children(&mut cursor).filter(|child| child.kind() == "description").collect();
                for description in descriptions {
                    self.text_list(description, &again, from, state.clone());
                }
                return;
            }
        }
        let mut inside = state.clone();
        self.scan(src, from, to, to, &mut inside);
    }

    /// Reads an inline tag that the grammar cannot read.
    /// A reference such as `walkFileTree(Path, Set<FileVisitOption>)` has a form that the grammar misses.
    /// A link still has its reference and its label, and any other tag is markup.
    fn erroneous(&mut self, src: &str, start: usize, end: usize, state: &State) {
        self.fill(start, end, Kind::Neutral);
        let body = &src[start + 2..end - 1];
        let name_end = body.find(char::is_whitespace).unwrap_or(body.len());
        if !matches!(&body[..name_end], "link" | "linkplain") {
            return;
        }
        let reference_start = start + 2 + name_end + (body[name_end..].len() - body[name_end..].trim_start().len());
        let mut depth = 0usize;
        let mut reference_end = end - 1;
        for (at, ch) in src[reference_start..end - 1].char_indices() {
            match ch {
                '(' | '<' => depth += 1,
                ')' | '>' => depth = depth.saturating_sub(1),
                _ if ch.is_whitespace() && depth == 0 => {
                    reference_end = reference_start + at;
                    break;
                }
                _ => {}
            }
        }
        let label = !src[reference_end..end - 1].trim().is_empty();
        self.fill(reference_start, reference_end, if label { Kind::Markup } else { state.code() });
        self.nested(src, reference_end, end - 1, state);
    }

    /// Gives the kinds of an inline tag that spans `[start, end)`, with its braces.
    fn inline(&mut self, node: Node<'_>, src: &str, start: usize, end: usize, state: &State) {
        self.fill(start, end, Kind::Neutral);
        let text = state.text();
        let code = state.code();
        match node.kind() {
            "code_tag" => self.fill_field(node, "text", code),
            "literal_tag" => {
                self.fill_field(node, "text", text);
                self.trim_start_of(node, "text", src);
            }
            "link_tag" => {
                let labeled = node.child_by_field_name("label").is_some();
                self.fill_field(node, "reference", if labeled { Kind::Markup } else { code });
                self.nested_field(node, "label", src, state);
            }
            "index_tag" => {
                self.fill_field(node, "indexword", text);
                self.nested_field(node, "description", src, state);
                if let Some(phrase) = node.child_by_field_name("phrase") {
                    let mut cursor = phrase.walk();
                    let ranges: Vec<(usize, usize)> = phrase
                        .children(&mut cursor)
                        .filter(|child| child.kind() == "quoted_value")
                        .map(|child| (child.start_byte(), child.end_byte()))
                        .collect();
                    for (from, to) in ranges {
                        self.fill(from, to, text);
                    }
                }
            }
            "summary_tag" => self.nested_field(node, "text", src, state),
            "return_tag" => self.nested_field(node, "description", src, state),
            "custom_inline_tag" => {
                self.fill_field(node, "description", text);
                self.trim_start_of(node, "description", src);
            }
            "snippet_tag" => {
                self.fill_field(node, "attributes", Kind::Markup);
                self.fill_field(node, "body", code);
            }
            "value_tag" => {
                self.fill_field(node, "format", code);
                self.fill_field(node, "field_reference", code);
            }
            "system_property_tag" => self.fill_field(node, "property_name", code),
            _ => {}
        }
    }
}

/// Reports whether the grammar found no name where a tag that names an exception or a service needs one.
/// A reference of `@see` can have a form that the grammar misses and the tag is valid, so `@see` is no such tag.
fn is_erroneous(node: Node<'_>) -> bool {
    if !matches!(node.kind(), "throws_tag" | "provides_tag" | "uses_tag" | "param_tag" | "serial_field_tag") {
        return false;
    }
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .any(|child| child.kind() == "ERROR" || (child.is_named() && child.start_byte() == child.end_byte()))
}

/// An inline tag in a description: the bytes that it covers with its braces, and its node.
/// A tag that the grammar cannot read has no node.
struct Span<'tree> {
    start: usize,
    end: usize,
    node: Option<Node<'tree>>,
}

/// Returns the inline tags of a description in order.
/// The grammar leaves an error node where a tag has a form that it does not read.
/// A reference with a generic type is such a form, and the tag still ends at its balanced brace.
fn inline_spans<'tree>(node: Node<'tree>, src: &str) -> Vec<Span<'tree>> {
    let end = node.end_byte();
    let mut cursor = node.walk();
    let children: Vec<Node<'tree>> = node.children(&mut cursor).collect();
    let mut found: Vec<Span<'tree>> = Vec::new();
    let mut errors: Vec<(usize, usize)> = children
        .iter()
        .filter(|child| child.kind() == "ERROR")
        .map(|child| (child.start_byte(), child.end_byte()))
        .collect();
    if node.kind() == "ERROR" {
        errors.push((node.start_byte(), end));
    }
    for (from, to) in errors {
        let mut at = from;
        while at < to
            && let Some(open) = src[at..to].find("{@").map(|rel| at + rel)
        {
            let named = src[open + 2..].starts_with(|ch: char| ch.is_ascii_alphabetic());
            let mut depth = 1;
            let close = if named { close_brace(&src[..end], open + 1, &mut depth) } else { None };
            match close {
                Some(close) => {
                    found.push(Span { start: open, end: close + 1, node: None });
                    at = close + 1;
                }
                None => at = open + 2,
            }
        }
    }
    for (index, child) in children.iter().enumerate() {
        if !INLINE_TAGS.contains(&child.kind()) {
            continue;
        }
        let mut start = child.start_byte();
        let mut stop = child.end_byte();
        if index > 0 && children[index - 1].kind() == "{" && children[index - 1].end_byte() == start {
            // The token of the brace takes the white space before it, so the brace is its last byte.
            start = children[index - 1].end_byte() - 1;
        }
        if let Some(next) = children.get(index + 1)
            && next.kind() == "}"
            && src[stop..next.start_byte()].trim().is_empty()
        {
            stop = next.end_byte();
        }
        found.push(Span { start, end: stop, node: Some(*child) });
    }
    found.sort_by_key(|span| span.start);
    let mut kept: Vec<Span<'tree>> = Vec::with_capacity(found.len());
    for span in found {
        if kept.last().is_none_or(|last| last.end <= span.start) {
            kept.push(span);
        }
    }
    kept
}

/// What a row is in the comment.
/// It tells whether the row lies in a block tag, whether it starts one, and whether the project owns the tag.
#[derive(Clone, Copy, Default)]
struct RowInfo {
    tagged: bool,
    head: bool,
    project: bool,
}

/// Finds which rows lie in a block tag.
fn row_infos(analysis: &Analysis, feed: &Feed, rows: &[Row], tags: &Tags) -> Vec<RowInfo> {
    let mut infos = vec![RowInfo::default(); rows.len()];
    for block in &analysis.blocks {
        let project = tags.contains(&block.name);
        for (index, row) in rows.iter().enumerate() {
            let from = feed.offsets[index];
            let to = from + row.text.len();
            if to >= block.start && from <= block.end {
                let info = &mut infos[index];
                info.tagged = true;
                info.project |= project;
                info.head |= block.start >= from && block.start <= to;
            }
        }
    }
    infos
}

/// The first and the last byte of a row of `text` that is no white space.
fn extent(text: &str) -> Option<(usize, usize)> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| (text.len() - text.trim_start().len(), text.trim_end().len()))
}

/// How a byte of a row goes into the text that the reader of Markdown reads.
#[derive(PartialEq)]
enum Class {
    Keep,
    Code,
    Drop,
}

impl Analysis {
    /// Decides the role of `row`, where its prose starts, and the text that the reader of Markdown reads.
    fn apply(&self, feed: &Feed, info: RowInfo, row: &mut Row, index: usize) {
        let Some((first, last)) = extent(&row.text) else {
            return;
        };
        if info.project {
            return;
        }
        let base = feed.offsets[index];
        let mut prose = false;
        let mut code = false;
        let mut leading = None;
        let mut first_prose = 0;
        for (at, byte) in row.text.bytes().enumerate() {
            if byte.is_ascii_whitespace() {
                continue;
            }
            let kind = match self.kinds[base + at] {
                Kind::None => Kind::Markup,
                kind => kind,
            };
            if kind == Kind::Neutral {
                continue;
            }
            leading.get_or_insert(kind);
            match kind {
                Kind::Prose if !prose => {
                    prose = true;
                    first_prose = at;
                }
                Kind::Code => code = true,
                _ => {}
            }
        }
        if !prose {
            match (code, info.tagged) {
                (true, true) => row.tag_code(),
                (true, false) => row.code(),
                (false, true) => row.tag_markup(),
                (false, false) => row.markup(),
            }
            return;
        }
        if let Some(heading) = self.headings.iter().find(|heading| {
            heading.start == base + first && heading.end == base + last && heading.close_start >= heading.open_end
        }) {
            self.rewrite_heading(feed, heading, row, base);
            return;
        }
        let start = if leading == Some(Kind::Prose) { 0 } else { first_prose };
        let mut edit = Edit::new(&row.text, &row.columns);
        edit.keep(start);
        self.edit_span(&mut edit, feed, row, base, start, row.text.len());
        if let Some((text, columns)) = edit.done() {
            row.text = text;
            row.columns = columns;
        }
        if start == 0 {
            let lead = row.indent();
            row.trim_leading(lead);
        } else if info.head {
            row.prose_from(start, true);
        } else if self.marks.iter().any(|&mark| mark >= base && mark < base + start) {
            row.prose_from(start, info.tagged);
        } else {
            row.prose_at(start);
        }
    }

    /// Writes the heading that opens and closes on `row` as a Markdown heading, and keeps the columns.
    fn rewrite_heading(&self, feed: &Feed, heading: &Heading, row: &mut Row, base: usize) {
        let inner = &row.text[heading.open_end - base..heading.close_start - base];
        let Some((first, last)) = extent(inner) else {
            row.markup();
            return;
        };
        let from = heading.open_end - base + first;
        let to = heading.open_end - base + last;
        let mut edit = Edit::new(&row.text, &row.columns);
        edit.put(&format!("{} ", "#".repeat(heading.level)), None);
        edit.drop(from);
        self.edit_span(&mut edit, feed, row, base, from, to);
        edit.drop(row.text.len());
        if let Some((text, columns)) = edit.done() {
            row.text = text;
            row.columns = columns;
        }
        row.prose();
    }

    /// Edits `text[from..to]`.
    /// Markup goes, and code gets backticks.
    /// The escape sequences and the character references of the prose become the characters that they name.
    fn edit_span(&self, edit: &mut Edit<'_>, feed: &Feed, row: &Row, base: usize, from: usize, to: usize) {
        let (text, columns) = (row.text.as_str(), row.columns.as_slice());
        let bytes = text.as_bytes();
        let class_of = |at: usize| match self.kinds[base + at] {
            Kind::Prose => Class::Keep,
            Kind::Code => Class::Code,
            Kind::None if bytes[at].is_ascii_whitespace() => Class::Keep,
            _ => Class::Drop,
        };
        let mut at = from;
        while at < to {
            let class = class_of(at);
            let mut end = at + 1;
            while end < to && class_of(end) == class {
                end += 1;
            }
            edit.keep(at);
            match class {
                Class::Drop => edit.drop(end),
                Class::Code => edit.code(at, end, end),
                Class::Keep => {
                    let mut pos = at;
                    while pos < end {
                        if bytes[pos] == b'&'
                            && let Some((stop, found)) = html::reference_at(text, pos)
                            && stop <= end
                        {
                            edit.keep(pos);
                            edit.put(found.encode_utf8(&mut [0; 4]), columns[pos]);
                            edit.drop(stop);
                            pos = stop;
                            continue;
                        }
                        if feed.escapes.binary_search(&(base + pos)).is_ok() {
                            edit.keep(pos);
                            edit.drop(pos + 1);
                        }
                        pos += 1;
                    }
                    edit.keep(end);
                }
            }
            at = end;
        }
    }
}

/// Reads the rows of a block comment.
fn read_javadoc(rows: &mut [Row], tags: &Tags) {
    let feed = Feed::block(rows);
    let Some(tree) = parse(&feed.src) else {
        return;
    };
    let analysis = Analysis::of(&feed.src, &tree);
    let infos = row_infos(&analysis, &feed, rows, tags);
    for (index, row) in rows.iter_mut().enumerate() {
        if row.role.is_none() {
            analysis.apply(&feed, infos[index], row, index);
        }
    }
}

/// Reads the rows of a Markdown comment.
/// The parser of Markdown decides the code and the definitions, and the grammar decides the tags and the HTML of the
/// other rows.
fn read_markdown_javadoc(rows: &mut [Row], tags: &Tags) {
    unindent(rows);
    let feed = Feed::lines(rows);
    let analysis = parse(&feed.src).map(|tree| Analysis::of(&feed.src, &tree));
    let infos = analysis.as_ref().map(|analysis| row_infos(analysis, &feed, rows, tags));
    let places: HashMap<usize, usize> = rows.iter().enumerate().map(|(index, row)| (row.number, index)).collect();
    read_body(rows, Tool::JavadocMarkdown, |row| {
        if let (Some(analysis), Some(infos), Some(&index)) = (&analysis, &infos, places.get(&row.number)) {
            analysis.apply(&feed, infos[index], row, index);
        }
    });
}

static LINK_RE: LazyLock<FancyRegex> = LazyLock::new(|| {
    crate::extract::compile_fancy_regex(
        r"\[(?P<text>[^\[\]]+)\]\[[^\[\]]*\]|(?<![\w\]])\[(?P<name>[A-Za-z_$#][^\[\]\s]*)\](?![(\[:])",
    )
});

/// Turns the links of Markdown to a program element into inline code: `[Map]`, `[String#chars()]`, `[#size()]`.
/// The text of `[text][Name]` is prose.
fn clean_markdown_javadoc(text: &str, columns: &[Option<u32>]) -> Option<Edited> {
    let mut edit = Edit::new(text, columns);
    let spans = span_ranges(text);
    for caps in outside_spans(text, &spans, &LINK_RE) {
        let Some(full) = caps.get(0) else {
            continue;
        };
        edit.keep(full.start());
        if let Some(name) = caps.name("name") {
            edit.code(name.start(), name.end(), full.end());
        } else if let Some(link_text) = caps.name("text") {
            edit.drop(link_text.start());
            edit.keep(link_text.end());
            edit.drop(full.end());
        }
    }
    edit.done()
}

/// Returns the text and the columns of each row of a block comment.
/// The rows lose the opener, the closer and the white space that ends a line.
/// They lose the white space and the first run of stars that open a line, and the white space after them.
/// A comment that follows code on its first line keeps its text of extraction.
fn source_rows(lines: &[String], comments: &BTreeMap<usize, Comment>, block: &[usize]) -> Option<Vec<Edited>> {
    if block.iter().any(|number| comments.get(number).is_none_or(|comment| comment.after_code.is_some())) {
        return None;
    }
    let source: Vec<&str> =
        block.iter().map(|&number| lines.get(number - 1).map(String::as_str)).collect::<Option<_>>()?;
    let open = source.first()?.find("/**")? + 3;
    let last = source.len() - 1;
    let close_from = if last == 0 { open } else { 0 };
    let close = close_from + source[last][close_from..].find("*/")?;
    let blank = |ch: char| ch.is_ascii_whitespace();
    let mut rows = Vec::with_capacity(source.len());
    for (at, line) in source.iter().enumerate() {
        let from = if at == 0 { open } else { 0 };
        let to = if at == last { close } else { line.len() };
        let mut kept = line[from..to].trim_end_matches(blank);
        if at == last {
            kept = kept.trim_end_matches('*').trim_end_matches(blank);
        }
        let after_blanks = kept.trim_start_matches(blank);
        let after_stars = after_blanks.trim_start_matches('*');
        let text = after_stars.trim_start_matches(blank);
        let start = kept.len() - text.len();
        rows.push((text.to_string(), places_of(text, from + start)));
    }
    Some(rows)
}

/// This format reader reads Java block Javadoc comments (`/** */`).
pub(crate) struct Javadoc;

impl DocFormat for Javadoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::Java]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["/**"]
    }

    fn source_text(
        &self,
        lines: &[String],
        comments: &BTreeMap<usize, Comment>,
        block: &[usize],
    ) -> Option<Vec<Edited>> {
        source_rows(lines, comments, block)
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_javadoc(rows, tags);
    }
}

/// This format reader reads Java Markdown doc comments (`///`, JEP 467).
pub(crate) struct JavadocMarkdown;

impl DocFormat for JavadocMarkdown {
    fn languages(&self) -> &'static [Language] {
        &[Language::Java]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["///"]
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_markdown_javadoc(rows, tags);
    }

    fn clean(&self, text: &str, columns: &[Option<u32>]) -> Option<Edited> {
        clean_markdown_javadoc(text, columns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::comments::doc_formats::Role;
    use crate::extract::comments::doc_formats::testing::{TestResult, applied, prose_of, read, tags_of};

    /// Reads `lines` as the rows of one block comment, and returns the rows.
    fn rows_of(lines: &[&str]) -> Vec<Row> {
        let mut rows: Vec<Row> = lines
            .iter()
            .enumerate()
            .map(|(number, text)| Row::new(number + 1, (*text).to_string(), places_of(text, 0), "/**"))
            .collect();
        read_javadoc(&mut rows, &Tags::default());
        rows
    }

    /// Returns the role of each row, with `None` for a plain prose row.
    fn roles(lines: &[&str]) -> Vec<Option<Role>> {
        rows_of(lines).iter().map(|row| row.role).collect()
    }

    const PROSE: Option<Role> = Some(Role::Prose);
    const MARKUP: Option<Role> = Some(Role::Markup);
    const CODE: Option<Role> = Some(Role::Code);

    #[test]
    fn the_tags_of_a_value_are_markup_and_the_description_of_the_others_is_prose() {
        // The specification, section "Block Tags", has a tag start at an `@` that opens a line.
        // ADR 22 makes a version, a date, a name, a reference or a label markup.
        let rows = rows_of(&[
            "Does it.",
            "@param x the x",
            "@return the y",
            "@throws IOException if it fails",
            "@see Map",
            "@since 1.5",
            "@author Ann",
            "@version 2",
            "@hidden",
            "@serial include",
            "@deprecated use g",
            "@apiNote a note",
        ]);
        let roles: Vec<_> = rows.iter().map(|row| row.role).collect();
        assert_eq!(roles, [None, PROSE, PROSE, PROSE, MARKUP, MARKUP, MARKUP, MARKUP, MARKUP, MARKUP, PROSE, PROSE]);
        assert_eq!(&rows[1].text[rows[1].start..], "the x");
        assert_eq!(&rows[3].text[rows[3].start..], "if it fails");
    }

    #[test]
    fn the_first_line_of_an_unknown_tag_is_markup() {
        // The standard doclet reads `@custom` as a tag that it does not know.
        assert_eq!(roles(&["@custom first line", "second line"]), [MARKUP, None]);
    }

    #[test]
    fn a_description_of_a_tag_with_a_bad_name_is_text() {
        // javac reads `@param` with no name, and `@throws` with a name that is no name, as text.
        assert_eq!(roles(&["@param", "@throws {@code Foo} if it fails"]), [None, None]);
    }

    #[test]
    fn pre_and_code_are_code_and_a_table_is_markup() {
        assert_eq!(roles(&["<pre>", "  x = 1; @Override", "</pre>"]), [MARKUP, CODE, MARKUP]);
        assert_eq!(roles(&["<pre>{@code", "  x", "}</pre>"]), [MARKUP, CODE, MARKUP]);
        assert_eq!(roles(&["<code>x</code>"]), [CODE]);
        assert_eq!(roles(&["<table>", "<tr><td>cell</td></tr>", "</table>"]), [MARKUP, MARKUP, MARKUP]);
        assert_eq!(roles(&["<ul>", "<li>item", "</ul>"]), [MARKUP, PROSE, MARKUP]);
    }

    #[test]
    fn a_tag_inside_pre_still_starts_a_block_tag() {
        // The specification, section "Block Tags", has the `@` at the start of a line start a tag, also in `<pre>`.
        assert_eq!(roles(&["<pre>", "@return x", "</pre>"]), [MARKUP, PROSE, MARKUP]);
    }

    #[test]
    fn inline_tags_are_code_or_prose() {
        let cases = [
            ("Reads {@code a < b} twice.", "Reads `a < b` twice."),
            ("Reads {@literal <b>} twice.", "Reads <b> twice."),
            ("Reads {@link Map#get(Object)} twice.", "Reads `Map#get(Object)` twice."),
            ("Reads {@link Map the map} twice.", "Reads the map twice."),
            ("Reads {@linkplain Map <i>the</i> map} twice.", "Reads the map twice."),
            ("Reads {@value #MAX} and {@systemProperty a.b}.", "Reads `#MAX` and `a.b`."),
            ("{@inheritDoc} Reads it.", "Reads it."),
            ("Reads {@summary the sum} {@index term} twice.", "Reads the sum term twice."),
            ("Reads {@Code x} twice.", "Reads x twice."),
        ];
        for (line, expected) in cases {
            let rows = rows_of(&[line]);
            assert_eq!(&rows[0].text[rows[0].start..], expected, "{line}");
        }
    }

    #[test]
    fn the_character_references_and_the_escapes_are_decoded() {
        let rows = rows_of(&["a &lt; b &amp; c &#92; &#x41; &nbsp;", "@@ at", "@* star", "a *@/ b", "a @@ b"]);
        let texts: Vec<_> = rows.iter().map(|row| row.text.as_str()).collect();
        assert_eq!(texts, ["a < b & c \\ A &nbsp;", "@ at", "* star", "a */ b", "a @@ b"]);
    }

    #[test]
    fn a_heading_on_one_line_is_a_markdown_heading() {
        let rows = rows_of(&["<h2>The title</h2>", "<h3>Open", "tail</h3>", "<h2></h2>"]);
        assert_eq!(rows[0].text, "## The title");
        assert_eq!(rows[0].role, PROSE);
        assert_eq!(rows[1].role, PROSE);
        assert_eq!(rows[1].start, "<h3>".len());
        assert_eq!(rows[3].role, MARKUP);
    }

    #[test]
    fn html_that_spans_lines_and_holds_an_inline_tag_is_markup() {
        assert_eq!(roles(&["<a", "  href=\"x\">y</a>"]), [MARKUP, PROSE]);
        assert_eq!(roles(&["<a href=\"{@docRoot}/x\">", "<!-- a", "b -->"]), [MARKUP, MARKUP, MARKUP]);
    }

    #[test]
    fn a_leading_tag_keeps_the_columns_of_the_prose() {
        let rows = rows_of(&["<p>Caf\u{e9} {@code x} ok"]);
        assert_eq!(rows[0].start, 3);
        let (text, columns) = rows[0].apply_start();
        assert_eq!(text, "Caf\u{e9} `x` ok");
        assert_eq!(columns.len(), text.len());
        assert_eq!(columns[0], Some(3));
    }

    #[test]
    fn the_rows_lose_the_margin_of_the_comment() -> TestResult {
        let text = "/** First\n  * * second\n\t** third\n   fourth ***/\nint f() {}\n";
        let tags = Tags::default();
        let classified = read("A.java", text, &tags)?;
        let texts: Vec<String> = classified.segments.iter().map(crate::extract::document::Segment::text).collect();
        // The first run of stars of a line goes, and a star after a space is text.
        assert_eq!(texts, ["First\n* second\nthird\nfourth"]);
        Ok(())
    }

    #[test]
    fn a_tag_of_the_project_keeps_its_rows() -> TestResult {
        let text = "/**\n * Does it.\n * @contract the thing that\n * holds.\n */\nint f() {}\n";
        let tags = tags_of(&[], &["contract"]);
        assert_eq!(prose_of("A.java", text, &tags)?, ["Does it.", "the thing that\nholds."]);
        Ok(())
    }

    #[test]
    fn a_markdown_comment_reads_the_tags_and_the_links() {
        let mut rows: Vec<Row> = ["Does [Map] and {@code x}.", "", "@param x the [x][Name]", "@see Map"]
            .iter()
            .enumerate()
            .map(|(number, text)| Row::new(number + 1, (*text).to_string(), places_of(text, 0), "///"))
            .collect();
        read_markdown_javadoc(&mut rows, &Tags::default());
        assert_eq!(rows[0].role, None);
        assert_eq!(rows[2].role, PROSE);
        assert_eq!(&rows[2].text[rows[2].start..], "the [x][Name]");
        assert_eq!(rows[3].role, MARKUP);
        let (cleaned, out) =
            applied(clean_markdown_javadoc, "Does [Map] and [x][Name].", &places_of("Does [Map] and [x][Name].", 0));
        assert_eq!(cleaned, "Does `Map` and x.");
        assert_eq!(out.len(), cleaned.len());
    }
}
