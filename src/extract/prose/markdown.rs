// SPDX-License-Identifier: MIT
//! This module reads Markdown with `comrak`, which parses CommonMark with the extensions of GFM.
//!
//! It reads a Markdown file and the segments of a comment.
//! `comrak` gives the source range of each node, so each byte of a unit maps to its source byte without a search.

use std::collections::HashMap;

use comrak::nodes::{LineColumn, ListType, Node, NodeValue, TableAlignment};

use crate::extract::document::{Place, ProseList, Unit, View};

use super::{Format, Source, html};
use crate::extract::document::Scope;

/// This struct is the format of Markdown.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Markdown {
    /// Whether a `---` block at the start of the text is front matter, which a file has and a comment has not.
    pub(crate) front_matter: bool,
}

impl Markdown {
    /// Returns the format of a Markdown file.
    pub(crate) const fn file() -> Self {
        Self { front_matter: true }
    }

    /// Returns the format of a comment, which has no front matter.
    pub(crate) const fn comment() -> Self {
        Self { front_matter: false }
    }

    fn options(self) -> comrak::Options<'static> {
        let mut options = comrak::Options::default();
        options.extension.table = true;
        options.extension.strikethrough = true;
        options.extension.autolink = true;
        options.extension.tasklist = true;
        options.extension.math_dollars = true;
        if self.front_matter {
            options.extension.front_matter_delimiter = Some("---".to_string());
        }
        options
    }
}

impl Format for Markdown {
    fn read(&self, source: &Source, view: &mut View) {
        let arena = comrak::Arena::new();
        let root = comrak::parse_document(&arena, &source.text, &self.options());
        let mut starts = vec![0];
        starts.extend(source.text.match_indices('\n').map(|(at, _)| at + 1));
        let mut reader = Reader { source, starts, view, owner: HashMap::new() };
        reader.block(root, None);
    }
}

/// The text of a block with the place of each byte.
#[derive(Default)]
pub(super) struct Buffer {
    pub(super) text: String,
    places: Vec<Option<Place>>,
    /// Whether a character of the text is not a mask and not a space, so the text is prose.
    prose: bool,
}

impl Buffer {
    /// Adds `ch` with `place` for each of its bytes.
    pub(super) fn push(&mut self, ch: char, place: Option<Place>) {
        self.prose |= !ch.is_whitespace();
        self.text.push(ch);
        self.places.extend(std::iter::repeat_n(place, ch.len_utf8()));
    }

    /// Adds the byte `byte` of ASCII with `place`.
    pub(super) fn push_byte(&mut self, byte: u8, place: Option<Place>) {
        self.text.push(char::from(byte));
        self.places.push(place);
    }
}

struct Reader<'a> {
    source: &'a Source,
    /// The byte offset of the start of each line of the text.
    starts: Vec<usize>,
    view: &'a mut View,
    /// The unit of each paragraph, by the address of its node, for the lists that follow and open with it.
    owner: HashMap<usize, usize>,
}

fn key(node: Node<'_>) -> usize {
    std::ptr::from_ref(node).addr()
}

impl Reader<'_> {
    fn offset(&self, at: LineColumn) -> usize {
        let start = self.starts.get(at.line.saturating_sub(1)).copied().unwrap_or(self.source.text.len());
        (start + at.column.saturating_sub(1)).min(self.source.text.len())
    }

    /// Returns the byte range of the source that `node` covers.
    fn span(&self, node: Node<'_>) -> (usize, usize) {
        let pos = node.data.borrow().sourcepos;
        let start = self.source.text.floor_char_boundary(self.offset(pos.start));
        let end = self.source.text.ceil_char_boundary((self.offset(pos.end) + 1).min(self.source.text.len()));
        (start, end.max(start))
    }

    /// Walks the blocks under `node`, with the scope that the nearest enclosing quote or list item gives.
    fn block(&mut self, node: Node<'_>, held: Option<Scope>) {
        let value = node.data.borrow().value.clone();
        match value {
            NodeValue::BlockQuote => self.children(node, held.or(Some(Scope::Quote))),
            NodeValue::Item(_) | NodeValue::TaskItem(_) => self.children(node, held.or(Some(Scope::ListItem))),
            NodeValue::List(_) => {
                self.children(node, held);
                self.list(node);
            }
            NodeValue::Paragraph => {
                if let Some(index) = self.unit(node, held.unwrap_or(Scope::Paragraph)) {
                    self.owner.insert(key(node), index);
                }
            }
            NodeValue::Heading(heading) => {
                self.unit(node, Scope::Heading(heading.level.clamp(1, 6)));
            }
            NodeValue::TableRow(row) => {
                let scope = if row.header { Scope::TableHeader } else { Scope::TableCell };
                for cell in node.children() {
                    self.unit(cell, scope);
                }
            }
            NodeValue::HtmlBlock(html) => {
                let (start, _) = self.span(node);
                if let Some(line) = self.source.line_from(start) {
                    self.view.html.insert(line, html.literal.trim_end_matches('\n').to_string());
                }
                if matches!(html.block_type, 6 | 7) {
                    self.html(node, &html.literal, held);
                }
            }
            NodeValue::FrontMatter(_) => self.front_matter(node),
            _ => self.children(node, held),
        }
    }

    /// Adds the units of the text of the HTML block at `node`, which holds `literal`.
    fn html(&mut self, node: Node<'_>, literal: &str, held: Option<Scope>) {
        let places = self.html_places(node, literal);
        for (scope, text) in html::units(literal, &places, held) {
            self.push(scope, text);
        }
    }

    /// Returns the source place of each byte of the `literal` of the HTML block at `node`.
    /// Each line of the literal ends the line of the source, because the markers of the containers come before it.
    fn html_places(&self, node: Node<'_>, literal: &str) -> Vec<Option<Place>> {
        let first = node.data.borrow().sourcepos.start.line.saturating_sub(1);
        let text = &self.source.text;
        let mut places = Vec::with_capacity(literal.len());
        for (index, line) in literal.split_inclusive('\n').enumerate() {
            let line = line.strip_suffix('\n').unwrap_or(line);
            let start = self.starts.get(first + index).copied().unwrap_or(text.len());
            let end = self.starts.get(first + index + 1).map_or(text.len(), |next| next - 1).max(start);
            let source = &text[start..end];
            let base = source.strip_suffix(line).map(|before| start + before.len());
            places.extend((0..line.len()).map(|offset| base.and_then(|base| self.source.place(base + offset))));
            places.push(None);
        }
        places
    }

    fn children(&mut self, node: Node<'_>, held: Option<Scope>) {
        for child in node.children() {
            self.block(child, held);
        }
    }

    /// Records the list at `node`: the unit of the paragraph before it and the first unit of each item.
    /// The items that open with no paragraph have no unit.
    fn list(&mut self, node: Node<'_>) {
        let lead = node
            .previous_sibling()
            .filter(|prev| matches!(prev.data.borrow().value, NodeValue::Paragraph))
            .and_then(|prev| self.owner.get(&key(prev)).copied());
        let items = node
            .children()
            .filter_map(comrak::arena_tree::Node::first_child)
            .filter(|first| matches!(first.data.borrow().value, NodeValue::Paragraph))
            .filter_map(|first| self.owner.get(&key(first)).copied())
            .collect();
        self.view.lists.push(ProseList { lead, items });
    }

    /// Adds the unit of the inline content of `node`, and the units of the alt text of its images.
    /// Returns the index of the unit of the text, which is none when the text is blank.
    fn unit(&mut self, node: Node<'_>, scope: Scope) -> Option<usize> {
        let mut text = Buffer::default();
        let mut alts = Vec::new();
        self.inline(node, &mut text, &mut alts);
        let index = self.push(scope, text);
        for alt in alts {
            self.push(Scope::AltText, alt);
        }
        index
    }

    fn push(&mut self, scope: Scope, mut text: Buffer) -> Option<usize> {
        text.text.truncate(text.text.trim_end().len());
        text.places.truncate(text.text.len());
        // A block of code alone is no prose, as a block of spaces is none.
        if text.text.is_empty() || !text.prose {
            return None;
        }
        let mut unit = Unit::new(scope, text.text, text.places, Vec::new());
        unit.raw = std::sync::Arc::clone(&self.source.raw);
        self.view.units.push(unit);
        Some(self.view.units.len() - 1)
    }

    /// Adds the text of the inline nodes under `node` to `out`.
    fn inline(&mut self, node: Node<'_>, out: &mut Buffer, alts: &mut Vec<Buffer>) {
        for child in node.children() {
            let value = child.data.borrow().value.clone();
            match value {
                NodeValue::Text(literal) => {
                    let (start, end) = self.span(child);
                    for (ch, at) in literal.chars().zip(self.sources(&literal, start, end)) {
                        out.push(ch, self.source.place(at));
                    }
                }
                NodeValue::Code(code) => {
                    let (start, end) = self.span(child);
                    let width = code.num_backticks;
                    self.mask(start + width, end.saturating_sub(width).max(start + width), out);
                }
                NodeValue::Math(math) => {
                    let (start, end) = self.span(child);
                    let width = if math.display_math { 2 } else { 1 };
                    self.mask(start + width, end.saturating_sub(width).max(start + width), out);
                }
                NodeValue::SoftBreak | NodeValue::LineBreak => out.push('\n', None),
                NodeValue::HtmlInline(literal) => {
                    let (start, _) = self.span(child);
                    if let Some(line) = self.source.line_from(start) {
                        self.view.inline_html.entry(line).or_default().push(literal);
                    }
                }
                NodeValue::Link(_) => {
                    let (start, end) = self.span(child);
                    match self.source.text.as_bytes().get(start) {
                        Some(b'<') => self.mask(start + 1, end.saturating_sub(1).max(start + 1), out),
                        Some(b'[') => self.inline(child, out, alts),
                        _ => self.mask(start, end, out),
                    }
                }
                NodeValue::Image(_) => {
                    let mut alt = Buffer::default();
                    self.inline(child, &mut alt, &mut Vec::new());
                    alts.push(alt);
                }
                _ => self.inline(child, out, alts),
            }
        }
    }

    /// Adds `*` for each byte of the source from `start` to `end`, with the place of that byte.
    /// A line feed stays one, and the markers of a container and the indent after it go.
    fn mask(&self, start: usize, end: usize, out: &mut Buffer) {
        let bytes = self.source.text.as_bytes();
        let mut at = start;
        while at < end.min(bytes.len()) {
            if bytes[at] == b'\n' {
                out.push('\n', None);
                at += 1;
                while at < end && matches!(bytes[at], b' ' | b'\t' | b'>') {
                    at += 1;
                }
            } else {
                out.push_byte(b'*', self.source.place(at));
                at += 1;
            }
        }
    }

    /// Returns, for each character of `literal`, the byte of the source from `start` to `end` that it comes from.
    /// An escape and an entity read as one character from their first byte, and so does a character that the source
    /// does not hold.
    fn sources(&self, literal: &str, start: usize, end: usize) -> Vec<usize> {
        let source = self.source.text.get(start..end).unwrap_or_default();
        let mut found = Vec::with_capacity(literal.len());
        let mut at = 0;
        for ch in literal.chars() {
            let rest = &source[at..];
            if rest.starts_with(ch) {
                found.push(start + at);
                at += ch.len_utf8();
            } else if let Some(after) = rest.strip_prefix('\\').filter(|after| after.starts_with(ch)) {
                found.push(start + at + 1);
                at += 1 + after.len().min(ch.len_utf8());
            } else if rest.starts_with('&')
                && let Some(semicolon) = rest.find(';').filter(|&semicolon| semicolon <= 32)
            {
                found.push(start + at);
                at += semicolon + 1;
            } else {
                found.push(start + at.min(source.len()));
            }
        }
        found
    }

    /// Adds a unit for each value of a field of the front matter at `node` that holds a string on its line.
    fn front_matter(&mut self, node: Node<'_>) {
        let (start, end) = self.span(node);
        let text = &self.source.text;
        let mut at = start;
        let mut first = true;
        while at < end {
            let line_end = text[at..end].find('\n').map_or(end, |found| at + found);
            let line = &text[at..line_end];
            if !std::mem::take(&mut first)
                && let Some((from, to)) = field_value(line)
            {
                let mut value = Buffer::default();
                for (offset, ch) in line[from..to].char_indices() {
                    value.push(ch, self.source.place(at + from + offset));
                }
                self.push(Scope::FrontMatter, value);
            }
            at = line_end + 1;
        }
    }
}

/// Returns the byte range of the string that the line `key: value` of a front matter holds, without its quotes.
/// A value that is no string, such as a number, a list or a block, has none.
fn field_value(line: &str) -> Option<(usize, usize)> {
    if line.starts_with([' ', '\t', '#', '-']) {
        return None;
    }
    let colon = line.find(':')?;
    let rest = &line[colon + 1..];
    let value = rest.trim_start();
    let from = line.len() - value.len();
    let value = value.trim_end();
    let first = value.chars().next()?;
    if matches!(first, '[' | '{' | '|' | '>' | '&' | '*' | '!' | '#') {
        return None;
    }
    if matches!(first, '"' | '\'') {
        let inner = value[1..].strip_suffix(first)?;
        return Some((from + 1, from + 1 + inner.len()));
    }
    let value = value.split(" #").next().unwrap_or(value).trim_end();
    let lowered = value.to_ascii_lowercase();
    let number = value.bytes().all(|byte| byte.is_ascii_digit() || b"+-._eE,".contains(&byte));
    if lowered.is_empty() || number || matches!(lowered.as_str(), "~" | "null" | "true" | "false") {
        return None;
    }
    Some((from, from + value.len()))
}

/// Returns the structure of the Markdown `text` without its prose, as the line and the key of each part, in order.
///
/// A key names a block with its depth and its kind, and the text of a block of code or of HTML.
/// It also names the inline parts that a rewrite of the prose must keep.
/// These are inline code, the targets of links and images, inline HTML and hard line breaks.
/// The key of a block ends with its inline parts, sorted, because a rewrite can move them within the block.
/// Plain text, emphasis, the text of a link and soft line breaks are prose, so they are not in the structure.
pub(crate) fn shape(text: &str) -> Vec<(usize, String)> {
    let arena = comrak::Arena::new();
    let root = comrak::parse_document(&arena, text, &Markdown::file().options());
    let mut marks: Vec<(usize, String)> = Vec::new();
    let mut inline: Vec<String> = Vec::new();
    for child in root.children() {
        shape_block(child, 0, &mut marks, &mut inline);
    }
    flush(&mut marks, &mut inline);
    marks
}

fn flush(marks: &mut [(usize, String)], inline: &mut Vec<String>) {
    if let Some(last) = marks.last_mut()
        && !inline.is_empty()
    {
        inline.sort();
        last.1.push_str(" | ");
        last.1.push_str(&inline.join(" | "));
    }
    inline.clear();
}

fn shape_block(node: Node<'_>, depth: usize, marks: &mut Vec<(usize, String)>, inline: &mut Vec<String>) {
    let data = node.data.borrow();
    // The line of a fenced block of code is the line of its first line of code, which a change of the code touches.
    let fenced = matches!(&data.value, NodeValue::CodeBlock(code) if code.fenced && !code.literal.is_empty());
    let line = data.sourcepos.start.line + usize::from(fenced);
    let Some(name) = block_key(&data.value) else {
        drop(data);
        shape_inline(node, inline);
        return;
    };
    flush(marks, inline);
    marks.push((line, format!("{depth} {name}")));
    drop(data);
    for child in node.children() {
        shape_block(child, depth + 1, marks, inline);
    }
}

/// Names a block by its kind and by what a rewrite of the prose must keep in it, or returns none for an inline node.
fn block_key(value: &NodeValue) -> Option<String> {
    Some(match value {
        NodeValue::BlockQuote => "BlockQuote".to_string(),
        NodeValue::List(list) => {
            format!("List ordered={} tight={}", list.list_type == ListType::Ordered, list.tight)
        }
        NodeValue::Item(_) => "ListItem".to_string(),
        NodeValue::TaskItem(task) => format!("TaskItem checked={}", task.symbol.is_some()),
        NodeValue::CodeBlock(code) if code.fenced => format!("FencedCodeBlock {:?} {:?}", code.info, code.literal),
        NodeValue::CodeBlock(code) => format!("CodeBlock {:?}", code.literal),
        NodeValue::HtmlBlock(html) => format!("HTMLBlock {:?}", html.literal),
        NodeValue::Paragraph => "Paragraph".to_string(),
        NodeValue::Heading(heading) => format!("Heading {}", heading.level),
        NodeValue::ThematicBreak(_) => "ThematicBreak".to_string(),
        NodeValue::FrontMatter(literal) => format!("FrontMatter {:?}", front_matter_keys(literal)),
        NodeValue::Table(table) => {
            let aligns: Vec<&str> = table
                .alignments
                .iter()
                .map(|align| match align {
                    TableAlignment::None => "none",
                    TableAlignment::Left => "left",
                    TableAlignment::Center => "center",
                    TableAlignment::Right => "right",
                })
                .collect();
            format!("Table {}", aligns.join(","))
        }
        NodeValue::TableRow(row) => format!("TableRow header={}", row.header),
        NodeValue::TableCell => "TableCell".to_string(),
        _ => return None,
    })
}

/// Returns the lines of a front matter without the string values, which are prose.
fn front_matter_keys(literal: &str) -> String {
    literal
        .lines()
        .map(|line| field_value(line).map_or(line, |(from, to)| &line[..from.min(to)]))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Adds the keys of the inline parts under `node` to `inline`.
fn shape_inline(node: Node<'_>, inline: &mut Vec<String>) {
    let value = node.data.borrow().value.clone();
    match value {
        NodeValue::LineBreak => inline.push("hard break".to_string()),
        NodeValue::Code(code) => inline.push(format!("CodeSpan {:?}", code.literal)),
        NodeValue::Math(math) => inline.push(format!("InlineMath {:?}", math.literal)),
        NodeValue::Link(link) => inline.push(format!("Link {:?} {:?}", link.url, link.title)),
        NodeValue::Image(link) => inline.push(format!("Image {:?} {:?}", link.url, link.title)),
        NodeValue::HtmlInline(html) => inline.push(format!("RawHTML {html:?}")),
        _ => {}
    }
    for child in node.children() {
        shape_inline(child, inline);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::document::{Place, markdown_segment};
    use crate::extract::prose::read_segments;

    fn read(front_matter: bool, text: &str) -> View {
        let segment = markdown_segment(text.split('\n'));
        read_segments(&Markdown { front_matter }, &[segment])
    }

    fn units(view: &View) -> Vec<(Scope, &str)> {
        view.units.iter().map(|unit| (unit.scope, unit.text.as_str())).collect()
    }

    fn place(line: u32, offset: u32) -> Place {
        Place::on(line, offset)
    }

    #[test]
    fn a_block_of_code_alone_is_no_unit_and_a_block_with_a_word_is_one() {
        let view = read(false, "`code only` `more`\n\nText `x`\n\n- `item`\n- Item `y`\n\n# `name`\n");
        assert_eq!(units(&view), [(Scope::Paragraph, "Text *"), (Scope::ListItem, "Item *")]);
        assert_eq!(view.lists, [ProseList { lead: Some(0), items: vec![1] }]);
    }

    #[test]
    fn each_byte_of_a_unit_comes_from_its_source_byte() {
        let doc = "Caf\u{e9} **bold** and [a link](http://x.y) with `c\u{e9}` end.\nSecond \u{20ac} line.\n";
        let view = read(false, doc);
        let lines: Vec<&str> = doc.split('\n').collect();
        let unit = &view.units[0];
        assert_eq!(unit.text, "Caf\u{e9} bold and a link with *** end.\nSecond \u{20ac} line.");
        assert_eq!(unit.places().len(), unit.text.len());
        for (at, ch) in unit.text.char_indices() {
            let Some(found) = unit.places()[at] else {
                assert_eq!(ch, '\n');
                continue;
            };
            let source = &lines[found.line() - 1][found.offset()..];
            assert!(source.starts_with(ch) || ch == '*', "{ch:?} at {at}: {source:?}");
        }
    }

    #[test]
    fn inline_code_and_autolinks_become_one_star_for_each_byte() {
        let view = read(false, "Run `x\u{e9}` or <http://a.b> or http://c.d/e now.");
        assert_eq!(view.units[0].text, "Run *** or ********** or ************ now.");
        assert_eq!(view.units[0].places()[4], Some(place(1, 5)));
    }

    #[test]
    fn inline_math_is_masked_like_code() {
        let view = read(false, "Let $x_1$ be $$y$$ here.");
        assert_eq!(view.units[0].text, "Let *** be * here.");
        assert!(!same("a $x$ b\n", "a $y$ b\n"));
    }

    #[test]
    fn an_escape_and_an_entity_keep_the_place_of_their_first_byte() {
        let view = read(false, "a\\*b &emsp; c");
        let unit = &view.units[0];
        assert_eq!(unit.text, "a*b \u{2003} c");
        assert_eq!(unit.places()[1], Some(place(1, 2)));
        assert_eq!(unit.places()[4..7], [Some(place(1, 5)); 3]);
        assert_eq!(unit.places()[7], Some(place(1, 11)));
        assert_eq!(unit.places()[8], Some(place(1, 12)));
    }

    #[test]
    fn a_unit_has_the_scope_of_its_block() {
        let doc =
            "# One\n\n### Three\n\nText.\n\n- item\n\n> quote\n> - in quote\n\n| h |\n|---|\n| c |\n\n![alt](i.png)\n";
        let view = read(false, doc);
        assert_eq!(
            units(&view),
            [
                (Scope::Heading(1), "One"),
                (Scope::Heading(3), "Three"),
                (Scope::Paragraph, "Text."),
                (Scope::ListItem, "item"),
                (Scope::Quote, "quote"),
                (Scope::Quote, "in quote"),
                (Scope::TableHeader, "h"),
                (Scope::TableCell, "c"),
                (Scope::AltText, "alt"),
            ]
        );
    }

    #[test]
    fn a_list_has_its_lead_and_the_first_unit_of_each_item() {
        let view = read(false, "Lead:\n\n- one\n  - inner\n- ```\n  code\n  ```\n- three\n");
        assert_eq!(units(&view)[0], (Scope::Paragraph, "Lead:"));
        assert_eq!(view.lists.len(), 2);
        let outer = view.lists.iter().find(|list| list.lead == Some(0));
        assert_eq!(outer.map(|list| list.items.clone()), Some(vec![1, 3]));
        let inner = view.lists.iter().find(|list| list.lead == Some(1));
        assert_eq!(inner.map(|list| list.items.clone()), Some(vec![2]));
    }

    #[test]
    fn a_table_and_a_strikethrough_read_as_gfm() {
        let view = read(false, "~~gone~~ text\n\n| a | b |\n|---|---|\n| c | d |\n");
        assert_eq!(view.units[0].text, "gone text");
        assert_eq!(view.units.len(), 5);
    }

    #[test]
    fn code_blocks_are_no_prose() {
        let view = read(false, "```\nnot prose\n```\n\n    also not\n\nprose\n");
        assert_eq!(units(&view), [(Scope::Paragraph, "prose")]);
    }

    #[test]
    fn html_blocks_and_inline_html_are_spans_by_line() {
        let view = read(false, "<!-- tersely: off[X] why -->\n\ntext <!-- tersely: on --> more\n");
        assert_eq!(view.html.get(&1).map(String::as_str), Some("<!-- tersely: off[X] why -->"));
        assert_eq!(view.inline_html.get(&3), Some(&vec!["<!-- tersely: on -->".to_string()]));
        assert_eq!(view.units[0].text, "text  more");
    }

    #[test]
    fn the_string_values_of_a_front_matter_are_units_in_a_file_and_no_prose_in_a_comment() {
        let doc = "---\ntitle: \"A title\"\ncount: 3\nlist: [a]\nname: Bob # c\n---\nBody.\n";
        let file = read(true, doc);
        assert_eq!(
            units(&file),
            [(Scope::FrontMatter, "A title"), (Scope::FrontMatter, "Bob"), (Scope::Paragraph, "Body.")]
        );
        assert_eq!(file.units[0].places()[0], Some(place(2, 8)));
        let comment = read(false, doc);
        assert!(comment.units.iter().all(|unit| unit.scope != Scope::FrontMatter));
    }

    #[test]
    fn the_first_unit_that_holds_sentences_takes_the_tag_of_its_segment() {
        let mut segment = markdown_segment(["# Title", "", "Text."]);
        segment.tag = crate::extract::document::Tag::Paragraph;
        let view = read_segments(&Markdown::comment(), &[segment]);
        let tags: Vec<_> = view.units.iter().map(|unit| unit.tag).collect();
        assert_eq!(tags, [crate::extract::document::Tag::None, crate::extract::document::Tag::Paragraph]);
    }

    #[test]
    fn units_come_in_the_order_of_their_first_line() {
        let view = read(false, "Text ![alt](i.png)\n\nNext.\n");
        assert_eq!(units(&view), [(Scope::Paragraph, "Text"), (Scope::AltText, "alt"), (Scope::Paragraph, "Next.")]);
    }

    #[test]
    fn the_elements_of_an_html_block_decide_the_scope_of_each_unit() {
        let doc = "<div><h2>Head</h2><p>Para.</p><ul><li>one</li><li>two</li></ul><blockquote>quote</blockquote>\n\
                   <table><tr><th>h</th><td>c</td><td>d</td></tr></table>Loose text.</div>\n";
        assert_eq!(
            units(&read(false, doc)),
            [
                (Scope::Heading(2), "Head"),
                (Scope::Paragraph, "Para."),
                (Scope::ListItem, "one"),
                (Scope::ListItem, "two"),
                (Scope::Quote, "quote"),
                (Scope::TableHeader, "h"),
                (Scope::TableCell, "c"),
                (Scope::TableCell, "d"),
                (Scope::Paragraph, "Loose text."),
            ]
        );
        let sloppy = read(false, "<table><tr><th>h<td>c<tr><td>d</table>\n\n<ul><li>a<li><p>b</ul>\n");
        assert_eq!(
            units(&sloppy),
            [
                (Scope::TableHeader, "h"),
                (Scope::TableCell, "c"),
                (Scope::TableCell, "d"),
                (Scope::ListItem, "a"),
                (Scope::ListItem, "b"),
            ]
        );
    }

    #[test]
    fn an_inline_element_of_an_html_block_ends_no_unit() {
        let view =
            read(false, "<p>One <b>bold</b>, <a href=\"x\">a link</a><br>next <sub>2</sub>x\n  and an indent.</p>\n");
        assert_eq!(units(&view), [(Scope::Paragraph, "One bold, a link\nnext 2x\nand an indent.")]);
    }

    #[test]
    fn a_unit_of_an_html_block_ends_at_each_block_element() {
        let view = read(false, "<div>One <p>Two</p> three<hr>four</div>\n");
        assert_eq!(
            units(&view),
            [
                (Scope::Paragraph, "One"),
                (Scope::Paragraph, "Two"),
                (Scope::Paragraph, "three"),
                (Scope::Paragraph, "four")
            ]
        );
    }

    #[test]
    fn code_is_masked_and_raw_elements_are_no_prose_in_an_html_block() {
        let doc = "<div>Run <code>x\u{e9}</code> and <kbd>Ctrl</kbd> <samp><b>a</b></samp> <tt>t</tt>.\n\
                   <script>var Evil = 1;</script><style>.x { color: red }</style><pre>Pre Code</pre>\n\
                   <textarea>Area</textarea><template>Tpl</template><svg><text>Svg</text></svg><math>Mth</math>\n\
                   <span>Kept.</span></div>\n";
        let view = read(false, doc);
        assert_eq!(units(&view), [(Scope::Paragraph, "Run *** and **** * *.\nKept.")]);
        let places = view.units[0].places();
        assert_eq!(places[4], Some(place(1, 15)));
        assert_eq!(places[6], Some(place(1, 16)));
    }

    #[test]
    fn an_entity_of_an_html_block_keeps_the_place_of_its_ampersand() {
        let view = read(false, "<p>a &amp; b &#8212; c&nbsp;d &bogus; \u{e9}&lt;x</p>\n");
        let unit = &view.units[0];
        assert_eq!(unit.text, "a & b \u{2014} c\u{a0}d &bogus; \u{e9}<x");
        assert_eq!(unit.places().len(), unit.text.len());
        let doc = "<p>a &amp; b &#8212; c&nbsp;d &bogus; \u{e9}&lt;x</p>\n";
        let at = |text: &str| u32::try_from(doc.find(text).unwrap_or_default()).unwrap_or_default();
        let found = |text: &str| unit.text.find(text).unwrap_or_default();
        assert_eq!(unit.places()[0], Some(place(1, 3)));
        assert_eq!(unit.places()[found("&")], Some(place(1, at("&amp;"))));
        assert_eq!(unit.places()[found(" b")], Some(place(1, at("&amp;") + 5)));
        assert_eq!(unit.places()[found("\u{2014}")..found("\u{2014}") + 3], [Some(place(1, at("&#8212;"))); 3]);
        assert_eq!(unit.places()[found("\u{a0}")..found("\u{a0}") + 2], [Some(place(1, at("&nbsp;"))); 2]);
        assert_eq!(unit.places()[found("&bogus;")], Some(place(1, at("&bogus;"))));
        assert_eq!(unit.places()[found("<")], Some(place(1, at("&lt;"))));
        assert_eq!(unit.places()[found("x")], Some(place(1, at("x</p>"))));
    }

    #[test]
    fn the_alt_attribute_of_an_html_image_is_an_alt_unit() {
        let view =
            read(false, "<p>A <img src=\"i.png\" alt=\"The &amp; image\"> text <img alt=''><img alt=plain></p>\n");
        assert_eq!(
            units(&view),
            [(Scope::Paragraph, "A  text"), (Scope::AltText, "The & image"), (Scope::AltText, "plain")]
        );
        assert_eq!(view.units[1].places()[0], Some(place(1, 27)));
    }

    #[test]
    fn markdown_resumes_after_the_blank_line_of_an_html_block() {
        let view = read(false, "<div>Html *star* here</div>\nNo `code` here\n\n*Emph* and `code` now\n");
        assert_eq!(
            units(&view),
            [
                (Scope::Paragraph, "Html *star* here"),
                (Scope::Paragraph, "No `code` here"),
                (Scope::Paragraph, "Emph and **** now")
            ]
        );
    }

    #[test]
    fn the_html_blocks_of_types_1_to_5_and_the_comments_of_a_block_are_no_prose() {
        let doc = "<pre>\nPre text\n</pre>\n\n<script>\nvar Name;\n</script>\n\n<!-- tersely: off[X] why -->\n\n\
                   <?php echo 1 ?>\n\n<![CDATA[Cdata text]]>\n\n<div>Kept<!-- Hidden text --> here</div>\n";
        let view = read(false, doc);
        assert_eq!(units(&view), [(Scope::Paragraph, "Kept here")]);
        assert_eq!(view.html.get(&9).map(String::as_str), Some("<!-- tersely: off[X] why -->"));
    }

    #[test]
    fn an_html_block_in_a_quote_has_the_scope_of_the_quote_and_the_places_of_its_lines() {
        let view = read(false, "> <div>Quoted\n>   text</div>\n- <p>Item &amp; more</p>\n");
        assert_eq!(units(&view), [(Scope::Quote, "Quoted\ntext"), (Scope::ListItem, "Item & more")]);
        assert_eq!(view.units[0].places()[0], Some(place(1, 7)));
        assert_eq!(view.units[0].places()[7], Some(place(2, 4)));
        assert_eq!(view.units[1].places()[0], Some(place(3, 5)));
        assert_eq!(view.units[1].places()[5], Some(place(3, 10)));
    }

    fn same(a: &str, b: &str) -> bool {
        shape(a) == shape(b)
    }

    #[test]
    fn the_structure_ignores_prose_and_keeps_the_parts_that_a_rewrite_must_keep() {
        let base = "# Title\n\nA **bold** claim with `code` and a [link](http://a.b).\n";
        assert!(same(base, "# Title\n\nSee [the page](http://a.b) for `code`, a plain claim.\n"));
        assert!(!same(base, "## Title\n\nA **bold** claim with `code` and a [link](http://a.b).\n"));
        assert!(!same(base, "# Title\n\nA **bold** claim with `cod` and a [link](http://a.b).\n"));
        assert!(!same(base, "# Title\n\nA **bold** claim with `code` and a [link](http://c.d).\n"));
        assert!(!same("one\ntwo\n", "one  \ntwo\n"));
        assert!(!same("- a\n- b\n", "1. a\n2. b\n"));
        assert!(!same("- a\n- b\n", "- a\n\n- b\n"));
        assert!(!same("```rs\nx\n```\n", "```rs\ny\n```\n"));
        assert!(!same("| a |\n|---|\n| b |\n", "| a |\n|:--|\n| b |\n"));
    }

    #[test]
    fn the_structure_names_the_line_of_each_block() {
        let marks = shape("# T\n\ntext\n\n- a\n");
        let lines: Vec<usize> = marks.iter().map(|(line, _)| *line).collect();
        assert_eq!(lines, [1, 3, 5, 5, 5]);
    }

    #[test]
    fn a_front_matter_value_is_prose_and_its_key_is_structure() {
        assert!(same("---\ntitle: One\n---\ntext\n", "---\ntitle: Two\n---\ntext\n"));
        assert!(!same("---\ntitle: One\n---\ntext\n", "---\nname: One\n---\ntext\n"));
    }

    #[test]
    fn a_code_span_across_lines_in_a_quote_drops_the_markers() {
        let view = read(false, "> a `b\n> c` d\n");
        assert_eq!(view.units[0].text, "a *\n* d");
    }

    #[test]
    fn a_segment_keeps_the_columns_of_its_pieces() {
        let mut segment = markdown_segment(["Text here."]);
        for column in segment.pieces[0].columns.iter_mut().flatten() {
            *column += 3;
        }
        let view = read_segments(&Markdown::comment(), &[segment]);
        assert_eq!(view.units[0].places()[0], Some(place(1, 3)));
        assert_eq!(view.units[0].places()[5], Some(place(1, 8)));
    }
}
