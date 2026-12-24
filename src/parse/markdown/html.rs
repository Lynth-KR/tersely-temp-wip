// SPDX-License-Identifier: MIT
//! This module reads the text of an HTML block as plain text, with `html5gum` as the tokenizer.
//!
//! CommonMark parses no Markdown inside such a block, so its text has no emphasis, code spans or links.
//! The elements decide the blocks: a block element ends a block, and an inline element does not.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;

use html5gum::{DefaultEmitter, Token, Tokenizer};

use crate::parse::ir::blocks::{Block, Break, Kind, Syntax, push};
use crate::parse::ir::map::{HtmlTag, Place, Scope};
use crate::text::position::LineNumber;

use super::Source;

/// These elements end a unit.
const BLOCK_ELEMENTS: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "body",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hgroup",
    "hr",
    "html",
    "legend",
    "li",
    "main",
    "menu",
    "nav",
    "ol",
    "optgroup",
    "option",
    "p",
    "pre",
    "search",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "ul",
];

/// These elements have no end tag.
const VOID_ELEMENTS: &[&str] =
    &["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];

/// In every format, the text of these elements is not prose.
/// The text of `script` and `style` is a script and a style sheet, as the HTML standard defines them.
/// A table produces no block by the shared rules of the readers.
/// The text of every other element is prose, also that of an obsolete element such as `xmp` or `plaintext`.
/// The text of `pre` is prose too.
/// The HTML standard calls it preformatted text and not code.
const SKIPPED_ELEMENTS: &[&str] = &["table", "script", "style"];

/// These elements occur only inside a `table`.
const TABLE_PARTS: &[&str] = &["thead", "tbody", "tfoot", "tr", "th", "td"];

/// The text of these elements is code, because HTML defines them as code, keyboard input and sample output.
/// HTML names `tt` only as obsolete.
pub(crate) const CODE: &[&str] = &["code", "kbd", "samp"];

/// Reports whether the element `name` has no end tag.
pub(crate) fn is_void(name: &str) -> bool {
    VOID_ELEMENTS.contains(&name)
}

/// This struct is a tag of inline HTML, such as `<br>`, `</code>` or `<kbd class="x">`.
struct InlineTag {
    /// This is the name of the element in lowercase.
    name: String,
    is_end_tag: bool,
    is_self_closing: bool,
}

/// Returns the tag that the inline HTML `literal` is, or `None` for other HTML, such as a comment or a declaration.
fn parse_inline_tag(literal: &str) -> Option<InlineTag> {
    let rest = literal.strip_prefix('<')?;
    let (rest, is_end_tag) = rest.strip_prefix('/').map_or((rest, false), |after| (after, true));
    let length = rest.find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '-')).unwrap_or(rest.len());
    rest.starts_with(|ch: char| ch.is_ascii_alphabetic()).then(|| InlineTag {
        name: rest[..length].to_ascii_lowercase(),
        is_end_tag,
        is_self_closing: literal.ends_with("/>"),
    })
}

/// This struct tracks the elements with code or non-prose text that inline HTML opens within one paragraph.
/// Every reader of Markdown maintains one for each paragraph.
/// So the text of `<code>` is code and that of `<script>` produces no prose in a paragraph, as in an HTML block.
/// An end tag closes the last open element of its name and all that it contains.
/// The end of the paragraph closes all open elements.
/// The alt text of an image can have its own tracker, which `for_alt_text` returns.
#[derive(Debug, Default)]
pub(crate) struct OpenInline {
    /// This is the state of the text outside every element of `open_elements`.
    outer_state: InlineTextState,
    open_elements: Vec<OpenInlineElement>,
    /// This counts the open elements of each name, so an end tag that closes nothing needs no search of the stack.
    open_counts: HashMap<String, usize>,
    /// This is the element of raw text that is open, such as `script`, inside which only its own end tag is a tag.
    /// The tokenizer of an HTML block switches to raw text after the same names (`naive_next_state` of html5gum).
    raw_element: Option<String>,
    tags: TagsInProse,
}

#[derive(Debug, Default)]
struct TagsInProse {
    tags: Vec<HtmlTag>,
    /// This counts, by the name in lowercase, the start tags whose end tag has not occurred.
    unclosed_counts: HashMap<String, usize>,
}

impl TagsInProse {
    /// Adds the tag `literal` at `place`.
    /// It adds no HTML comment, and it adds an end tag only if no start tag of its name is unclosed.
    fn record(&mut self, literal: &str, place: Option<Place>, syntax: Syntax) {
        let Some(rest) = literal.strip_prefix('<').filter(|rest| !rest.starts_with("!--")) else {
            return;
        };
        let (rest, is_end_tag) = rest.strip_prefix('/').map_or((rest, false), |after| (after, true));
        let name_len = rest.find(|ch: char| ch.is_whitespace() || matches!(ch, '/' | '>')).unwrap_or(rest.len());
        let name = &rest[..name_len];
        let unclosed_count = self.unclosed_counts.entry(name.to_ascii_lowercase()).or_default();
        if is_end_tag && *unclosed_count > 0 {
            *unclosed_count -= 1;
            return;
        }
        if !is_end_tag {
            *unclosed_count += 1;
        }
        if let Some(place) = place {
            self.tags.push(HtmlTag { name: name.to_string(), is_end_tag, place, syntax });
        }
    }
}

/// This struct states how the elements around a text of a paragraph classify it.
#[derive(Clone, Copy, Debug, Default)]
struct InlineTextState {
    /// This is true inside an element whose text is not prose, such as `script`.
    is_hidden: bool,
    is_code: bool,
}

/// This struct is an open element of a paragraph.
/// Its state includes that of the elements around it, so the state of a text needs no walk of the stack.
#[derive(Debug)]
struct OpenInlineElement {
    name: String,
    state: InlineTextState,
}

impl OpenInline {
    /// Closes every element, as the end of a paragraph does.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// Returns the tracker for the alt text of an image that starts here.
    /// The alt text is a block of its own, so a tag in it closes no element outside the image.
    /// The tracker starts with the state of the text around the image and with any open element of raw text.
    /// It does not copy `open_elements`, because a paragraph can contain many images inside many open elements.
    pub(crate) fn for_alt_text(&self) -> Self {
        Self { outer_state: self.state(), raw_element: self.raw_element.clone(), ..Self::default() }
    }

    fn state(&self) -> InlineTextState {
        self.open_elements.last().map_or(self.outer_state, |element| element.state)
    }

    /// Returns the tags in the sentences of `block`, whose text ends here.
    /// A text without prose, such as a logo that consists of an image in a link, contains no sentence.
    pub(crate) fn take_tags(&mut self, block: &Block) -> Vec<HtmlTag> {
        let tags = std::mem::take(&mut self.tags).tags;
        if block.contains_prose() { tags } else { Vec::new() }
    }

    /// Reads the inline HTML `literal` (one tag or comment) at `place` with `elements`.
    /// The result states whether `literal` is a `<br>`.
    pub(crate) fn read(&mut self, literal: &str, place: Option<Place>, elements: ElementPolicy) -> bool {
        if !self.is_hidden() && !self.is_code() && self.raw_element.is_none() {
            self.tags.record(literal, place, Syntax::CommonMark);
        }
        let Some(tag) = parse_inline_tag(literal) else {
            return false;
        };
        if let Some(raw_element) = &self.raw_element {
            if !(tag.is_end_tag && tag.name == *raw_element) {
                return false;
            }
            self.raw_element = None;
        }
        if tag.is_end_tag {
            if self.open_counts.get(&tag.name).is_some_and(|&count| count > 0)
                && let Some(index) = self.open_elements.iter().rposition(|element| element.name == tag.name)
            {
                for element in self.open_elements.drain(index..) {
                    if let Some(count) = self.open_counts.get_mut(&element.name) {
                        *count -= 1;
                    }
                }
            }
            return false;
        }
        if tag.name == "br" {
            return true;
        }
        // The tokenizer also switches to raw text after a start tag that closes itself, such as `<script/>`.
        if html5gum::naive_next_state(tag.name.as_bytes()).is_some() {
            self.raw_element = Some(tag.name.clone());
        }
        let (is_hidden, is_code) = (elements.is_hidden(&tag.name), elements.is_code(&tag.name));
        if !tag.is_self_closing && !is_void(&tag.name) && (is_hidden || is_code) {
            let outer = self.state();
            let state = InlineTextState { is_hidden: outer.is_hidden || is_hidden, is_code: outer.is_code || is_code };
            *self.open_counts.entry(tag.name.clone()).or_default() += 1;
            self.open_elements.push(OpenInlineElement { name: tag.name, state });
        }
        false
    }

    /// Reports whether the text here is inside an element whose text is not prose, such as `script`.
    pub(crate) fn is_hidden(&self) -> bool {
        self.state().is_hidden
    }

    /// Reports whether the text here is inside an element whose text is code, such as `code`.
    pub(crate) fn is_code(&self) -> bool {
        self.state().is_code
    }
}

/// This struct names the HTML elements that a format reads in its own way.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ElementPolicy {
    /// The text of these elements is code.
    pub(crate) code: &'static [&'static str],
    /// The text of these elements is not prose.
    /// In every format, the text of the elements of `SKIPPED_ELEMENTS` is not prose either.
    pub(crate) hidden: &'static [&'static str],
}

impl ElementPolicy {
    /// Returns the element policy of a format whose code is the text of the elements of `code`.
    /// The format hides no elements except the elements of `SKIPPED_ELEMENTS`.
    pub(crate) const fn code(code: &'static [&'static str]) -> Self {
        Self { code, hidden: &[] }
    }

    pub(crate) fn is_code(&self, name: &str) -> bool {
        self.code.contains(&name)
    }

    /// Reports whether the text of the element `name` is not prose.
    pub(crate) fn is_hidden(&self, name: &str) -> bool {
        SKIPPED_ELEMENTS.contains(&name) || self.hidden.contains(&name)
    }
}

/// This is the element policy of a format that reads HTML as the HTML standard defines it.
pub(crate) const HTML: ElementPolicy = ElementPolicy::code(CODE);

pub(crate) struct ParsedHtml {
    pub(crate) blocks: Vec<Block>,
    pub(crate) table_line_numbers: BTreeSet<LineNumber>,
    /// These are the comments of the HTML by the line where each one starts, because a comment can contain a directive.
    pub(crate) comments: BTreeMap<LineNumber, Vec<String>>,
    /// These are the blocks of the text that is not prose, such as the cells of a `table`.
    /// Only a format whose commands can occur in such a text reads them.
    pub(crate) hidden_blocks: Vec<Block>,
    /// These are the tags that no element with code or non-prose text contains.
    pub(crate) tags: Vec<HtmlTag>,
}

/// Returns the byte offset in `literal`, an HTML block or inline HTML of Markdown, where its text can start.
/// A processing instruction, a declaration and a CDATA section end at their own closing marker.
/// The rest of the line is text.
/// The tokenizer ends each of them at the first `>`.
/// So it can end a processing instruction or a CDATA section too early.
/// For a comment, `script` or `style`, the result is 0, because the tokenizer ends them where HTML does.
pub(crate) fn text_start(literal: &str) -> usize {
    let leading_whitespace = literal.len() - literal.trim_start().len();
    let rest = &literal[leading_whitespace..];
    let closing_marker = if rest.starts_with("<?") {
        "?>"
    } else if rest.starts_with("<![CDATA[") {
        "]]>"
    } else if rest.starts_with("<!") && !rest.starts_with("<!--") {
        ">"
    } else {
        return 0;
    };
    rest.find(closing_marker).map_or(literal.len(), |offset| leading_whitespace + offset + closing_marker.len())
}

/// Returns the blocks of alt text of the `<img>` tags in the inline HTML `literal`.
/// The bytes `range` of `source` produce `literal`.
/// An `<img>` in an HTML block produces its alt text through `parse_blocks`.
/// An `<img>` in a paragraph is the same tag.
/// So the same grammar reads it, and the function returns only the resulting blocks of alt text.
pub(crate) fn inline_alt_blocks(
    source: &Source,
    literal: &str,
    range: Range<usize>,
    elements: ElementPolicy,
    decodes: fn(&str) -> bool,
) -> Vec<Block> {
    // html5gum 0.9.2 lower-cases only ASCII in an attribute name, so an attribute `alt` needs these three letters.
    // A literal without them produces no alt text, and this test skips the tokenizer.
    if !literal.as_bytes().windows(3).any(|word| word.eq_ignore_ascii_case(b"alt")) {
        return Vec::new();
    }
    let places = source.html_places(literal, range);
    let mut alt_blocks = parse_blocks(literal, &places, None, elements, decodes).blocks;
    alt_blocks.retain(|block| block.scope == Scope::AltText);
    alt_blocks
}

/// Returns the blocks of the HTML block `literal` that contain prose, in order, and the lines of its tables.
/// A line of a table can also contain prose of the block, before or after the table.
/// `places` contains the source place of each byte of `literal`.
/// `outer_scope` is the scope that the Markdown containers of the block provide.
/// `elements` names the elements whose text is code and those whose text is not prose.
/// The standard table of HTML decodes each character reference that `decodes` accepts.
/// Every other character reference stays as written.
/// A format whose parser decodes no reference in HTML passes a test that accepts none, so that each stays as written.
/// A format whose parser decodes some, such as Doxygen, passes the test of its table.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the enum belongs to the pinned html5gum, so a new variant arrives only with a deliberate update"
)]
pub(crate) fn parse_blocks(
    literal: &str,
    places: &[Option<Place>],
    outer_scope: Option<Scope>,
    elements: ElementPolicy,
    decodes: fn(&str) -> bool,
) -> ParsedHtml {
    let mut emitter = DefaultEmitter::<usize>::new_with_span();
    // No tree builder switches the tokenizer to raw text after `<script>`, `<style>` or `<textarea>`, so the tokenizer
    // switches on its own.
    emitter.naively_switch_states(true);
    let mut reader = Reader {
        literal,
        places,
        outer_scope,
        elements,
        starts_inside_table: parse_inline_tag(literal.trim_start())
            .is_some_and(|tag| TABLE_PARTS.contains(&tag.name.as_str())),
        decodes,
        open_elements: Vec::new(),
        open_counts: HashMap::new(),
        current_block: html_block(Scope::Paragraph),
        current_hidden_block: html_block(Scope::Paragraph),
        alt_blocks: Vec::new(),
        blocks: Vec::new(),
        hidden_blocks: Vec::new(),
    };
    let mut table_line_numbers = BTreeSet::new();
    let mut comments: BTreeMap<LineNumber, Vec<String>> = BTreeMap::new();
    let mut tags_in_prose = TagsInProse::default();
    for token in Tokenizer::new_with_emitter(literal, emitter).flatten() {
        let was_in_table = reader.is_in_table();
        let span = match token {
            Token::StartTag(tag) => {
                if !reader.is_hidden() && !reader.is_code() {
                    tags_in_prose.record(&literal[tag.span.start..tag.span.end], places[tag.span.start], Syntax::Html);
                }
                let alt_attribute_start = tag.attributes.get(b"alt".as_slice()).map(|attribute| attribute.span.start);
                reader.handle_start_tag(&String::from_utf8_lossy(&tag.name), tag.self_closing, alt_attribute_start);
                Some(tag.span)
            }
            Token::EndTag(tag) => {
                if !reader.is_hidden() && !reader.is_code() {
                    tags_in_prose.record(&literal[tag.span.start..tag.span.end], places[tag.span.start], Syntax::Html);
                }
                reader.handle_end_tag(&String::from_utf8_lossy(&tag.name));
                Some(tag.span)
            }
            Token::String(string) => {
                reader.append_text(string.span.start..string.span.end);
                Some(string.span)
            }
            Token::Comment(comment) => {
                let range = comment.span.start..comment.span.end;
                // The tokenizer also returns a processing instruction as a comment, such as the `<?>` of `List<?>`.
                if !reader.is_hidden() && !reader.is_code() {
                    tags_in_prose.record(&literal[range.clone()], places[range.start], Syntax::Html);
                }
                if let Some(place) = places.get(range.clone()).and_then(|places| places.iter().flatten().next()) {
                    comments.entry(place.line).or_default().push(literal[range].to_string());
                }
                None
            }
            _ => None,
        };
        if let Some(span) = span
            // The end tag `</table>` closes the table before the test after the token.
            // So only the test before the token counts the line of that end tag.
            && (was_in_table || reader.is_in_table())
        {
            table_line_numbers
                .extend(places.get(span.start..span.end).unwrap_or_default().iter().flatten().map(|place| place.line));
        }
    }
    reader.flush_block();
    reader.blocks.retain(Block::contains_prose);
    ParsedHtml {
        blocks: reader.blocks,
        table_line_numbers,
        comments,
        hidden_blocks: reader.hidden_blocks,
        tags: tags_in_prose.tags,
    }
}

/// This struct is an open element, with the state of the text inside it.
/// Each element inherits the state of the one that contains it and adds its own.
/// Because of this, the state needs no walk of the stack.
/// A text can nest thousands of elements that no limit counts, such as tables.
struct OpenElement {
    name: String,
    /// This is true inside an element whose text is not prose, such as `script` or `table`.
    is_hidden: bool,
    is_code: bool,
    /// This is the scope of the text: a heading, else the Markdown scope, else the outermost block quote or item.
    scope: Option<Scope>,
}

/// This struct contains the decoded characters and source byte width of one HTML character reference.
struct DecodedReference {
    characters: Vec<(char, Option<Place>)>,
    source_width: usize,
}

struct Reader<'a> {
    literal: &'a str,
    places: &'a [Option<Place>],
    outer_scope: Option<Scope>,
    elements: ElementPolicy,
    /// This is true if the first tag of the HTML is a part of a table.
    /// CommonMark ends an HTML block at a blank line, so the `<table>` of these parts can be in an earlier block.
    /// In other HTML, a `<tr>` outside a `<table>` can be a name in a sentence, so the text after it stays prose.
    starts_inside_table: bool,
    /// This accepts the text of each character reference, such as `&amp;`, that the reader decodes.
    decodes: fn(&str) -> bool,
    /// These are the open elements.
    /// An end tag closes an element together with all that the element contains.
    open_elements: Vec<OpenElement>,
    /// This counts the open elements of each name, so an end tag that closes nothing needs no search of the stack.
    open_counts: HashMap<String, usize>,
    current_block: Block,
    /// This contains the non-prose text since the last block element.
    current_hidden_block: Block,
    alt_blocks: Vec<Block>,
    blocks: Vec<Block>,
    hidden_blocks: Vec<Block>,
}

impl Reader<'_> {
    fn handle_start_tag(&mut self, name: &str, is_self_closing: bool, alt_attribute_start: Option<usize>) {
        if BLOCK_ELEMENTS.contains(&name) {
            self.flush_block();
        }
        self.close_open_sibling(name);
        let is_void_element = VOID_ELEMENTS.contains(&name);
        match name {
            // A line break inside code also splits the code, so the code on each side stays apart.
            "br" if !self.is_hidden() && self.is_code() => {
                push(&mut self.current_block.runs, Kind::Break(Break::Hard), '\n', None);
            }
            // A `<br>` at the start of a block shows no line, just as `push_prose_char` discards a line feed there.
            "br" if !self.is_hidden() && !self.current_block.runs.is_empty() => {
                self.current_block.end_line(Break::Hard);
            }
            "img" if !self.is_hidden() && !self.is_code() => {
                if let Some(attribute_start) = alt_attribute_start {
                    self.append_alt_text(attribute_start);
                }
            }
            _ => {}
        }
        if !is_void_element && !is_self_closing {
            self.push_open_element(name);
        }
    }

    fn handle_end_tag(&mut self, name: &str) {
        if BLOCK_ELEMENTS.contains(&name) {
            self.flush_block();
        }
        if self.open_counts.get(name).is_some_and(|&count| count > 0)
            && let Some(index) = self.open_elements.iter().rposition(|open| open.name == name)
        {
            self.close_from_index(index);
        }
    }

    /// Opens the element `name` inside the innermost open one.
    fn push_open_element(&mut self, name: &str) {
        let (is_hidden, is_code, outer_scope) = self
            .open_elements
            .last()
            .map_or((false, false, self.outer_scope), |outer| (outer.is_hidden, outer.is_code, outer.scope));
        let element_scope = match name.as_bytes() {
            [b'h', level @ b'1'..=b'6'] => Some(Scope::Heading(level - b'0')),
            _ => match name {
                "blockquote" => Some(Scope::BlockQuote),
                "li" => Some(Scope::ListItem),
                _ => None,
            },
        };
        let scope = match element_scope {
            Some(heading @ Scope::Heading(_)) => Some(heading),
            Some(container_scope) if !matches!(outer_scope, Some(Scope::Heading(_))) => {
                outer_scope.or(Some(container_scope))
            }
            _ => outer_scope,
        };
        self.open_elements.push(OpenElement {
            name: name.to_string(),
            is_hidden: is_hidden
                || self.elements.is_hidden(name)
                || (self.starts_inside_table && TABLE_PARTS.contains(&name)),
            is_code: is_code || self.elements.is_code(name),
            scope,
        });
        *self.open_counts.entry(name.to_string()).or_default() += 1;
    }

    fn close_from_index(&mut self, start_index: usize) {
        for element in self.open_elements.drain(start_index..) {
            if let Some(count) = self.open_counts.get_mut(&element.name) {
                *count -= 1;
            }
        }
    }

    /// Closes the element that the start tag `name` ends without an end tag.
    /// Such an element is the item of a list, or a row or a cell of a table.
    fn close_open_sibling(&mut self, name: &str) {
        let (siblings, boundaries): (&[&str], &[&str]) = match name {
            "li" => (&["li"], &["ul", "ol", "menu"]),
            "td" | "th" => (&["td", "th"], &["tr", "table"]),
            "tr" => (&["tr", "td", "th"], &["table", "thead", "tbody", "tfoot"]),
            _ => return,
        };
        if siblings.iter().all(|sibling| self.open_counts.get(*sibling).is_none_or(|&count| count == 0)) {
            return;
        }
        // The search starts after the last boundary, so a `<li>` in a nested `<ul>` does not close the outer `<li>`.
        let search_start = self
            .open_elements
            .iter()
            .rposition(|open| boundaries.contains(&open.name.as_str()))
            .map_or(0, |index| index + 1);
        if let Some(offset) =
            self.open_elements[search_start..].iter().position(|open| siblings.contains(&open.name.as_str()))
        {
            self.close_from_index(search_start + offset);
        }
    }

    fn is_in_table(&self) -> bool {
        self.open_counts.get("table").is_some_and(|&count| count > 0)
    }

    fn is_hidden(&self) -> bool {
        self.open_elements.last().is_some_and(|open| open.is_hidden)
    }

    fn is_code(&self) -> bool {
        self.open_elements.last().is_some_and(|open| open.is_code)
    }

    /// Returns the scope of the text now: a heading, else the Markdown scope, else the outermost block quote or item.
    fn current_scope(&self) -> Scope {
        self.open_elements.last().map_or(self.outer_scope, |open| open.scope).unwrap_or(Scope::Paragraph)
    }

    /// Ends the current block and appends the blocks of the alt text collected inside it.
    fn flush_block(&mut self) {
        let mut block = std::mem::replace(&mut self.current_block, html_block(Scope::Paragraph));
        block.scope = self.current_scope();
        self.blocks.push(block);
        self.blocks.append(&mut self.alt_blocks);
        if !self.current_hidden_block.runs.is_empty() {
            self.hidden_blocks.push(std::mem::replace(&mut self.current_hidden_block, html_block(Scope::Paragraph)));
        }
    }

    fn target_block(&mut self) -> &mut Block {
        if self.is_hidden() { &mut self.current_hidden_block } else { &mut self.current_block }
    }

    /// Appends the text of `range` to the current block, or to the current hidden block if the text is not prose.
    fn append_text(&mut self, range: Range<usize>) {
        let mut block = std::mem::replace(self.target_block(), html_block(Scope::Paragraph));
        if self.is_code() {
            self.append_masked_text(range, &mut block);
        } else {
            self.append_decoded_text(range, &mut block);
        }
        *self.target_block() = block;
    }

    /// Appends the text of `range` as code, with its character references decoded as `append_decoded_text` does.
    /// A line feed stays a line feed, and the method removes the indent after it.
    fn append_masked_text(&self, range: Range<usize>, block: &mut Block) {
        let literal = self.literal;
        let mut offset = range.start;
        while let Some(rest) = literal.get(offset..range.end) {
            let Some(ch) = rest.chars().next() else { break };
            match ch {
                '\n' => {
                    push(&mut block.runs, Kind::Break(Break::Soft), '\n', None);
                    offset += 1;
                    while literal.get(offset..range.end).is_some_and(|after| after.starts_with([' ', '\t'])) {
                        offset += 1;
                    }
                }
                '\r' => offset += 1,
                '&' => {
                    let reference = self.decode_reference_at(offset, rest);
                    for (ch, place) in reference.characters {
                        push(&mut block.runs, Kind::Masked, ch, place);
                    }
                    offset += reference.source_width;
                }
                _ => {
                    push(&mut block.runs, Kind::Masked, ch, self.places.get(offset).copied().flatten());
                    offset += ch.len_utf8();
                }
            }
        }
    }

    /// Appends the text of `range`, decoding its character references as `decode_reference_at` returns them.
    fn append_decoded_text(&mut self, range: Range<usize>, block: &mut Block) {
        let literal = self.literal;
        let mut offset = range.start;
        while let Some(rest) = literal.get(offset..range.end) {
            let Some(ch) = rest.chars().next() else { break };
            let place = self.places.get(offset).copied().flatten();
            let width = match ch {
                '&' => {
                    let reference = self.decode_reference_at(offset, rest);
                    for (ch, place) in reference.characters {
                        push_prose_char(block, ch, place);
                    }
                    reference.source_width
                }
                '\r' => {
                    push_prose_char(block, '\n', None);
                    if rest.starts_with("\r\n") { 2 } else { 1 }
                }
                _ => {
                    push_prose_char(block, ch, place);
                    ch.len_utf8()
                }
            };
            offset += width;
        }
    }

    /// Returns the characters of the character reference at `offset`, with their places and source byte width.
    /// The text `rest` of the reference starts with `&`.
    /// Each character that the character reference decodes to receives the place of the `&`.
    /// Text in the shape of a character reference that names none stays as it is.
    /// Each character of such a text retains its own place.
    /// The text after a name with no `;`, such as the `x` of `&ampx`, also stays as it is and retains its places.
    fn decode_reference_at(&self, offset: usize, rest: &str) -> DecodedReference {
        let source_width = character_reference_width(rest);
        let source = &rest[..source_width];
        let decoded_text = if (self.decodes)(source) { decode_character_reference(source) } else { source.to_string() };
        let retained_len = retained_tail_len(&decoded_text, source);
        let place = self.places.get(offset).copied().flatten();
        let mut characters: Vec<(char, Option<Place>)> =
            decoded_text[..decoded_text.len() - retained_len].chars().map(|ch| (ch, place)).collect();
        for (tail_offset, ch) in source[source_width - retained_len..].char_indices() {
            characters
                .push((ch, self.places.get(offset + source_width - retained_len + tail_offset).copied().flatten()));
        }
        DecodedReference { characters, source_width }
    }

    /// Appends the alt text of an `img` whose attribute `alt` starts at `attribute_start`.
    /// An attribute with no `=` after its name has an empty value, so it produces no alt text.
    fn append_alt_text(&mut self, attribute_start: usize) {
        let Some(rest) = self.literal.get(attribute_start..) else { return };
        let Some(value) = rest.get(3..).map(str::trim_start).and_then(|after| after.strip_prefix('=')) else { return };
        let value = value.trim_start();
        let value_start = self.literal.len() - value.len();
        // `html5gum` returns a decoded value and the span of the whole attribute.
        // So this function finds the range of the value in the source.
        let value_range = match value.chars().next() {
            Some(quote @ ('"' | '\'')) => {
                let inner = &value[1..];
                value_start + 1..value_start + 1 + inner.find(quote).unwrap_or(inner.len())
            }
            _ => {
                value_start..value_start + value.find(|ch: char| ch.is_whitespace() || ch == '>').unwrap_or(value.len())
            }
        };
        let mut alt_block = html_block(Scope::AltText);
        self.append_decoded_text(value_range, &mut alt_block);
        self.alt_blocks.push(alt_block);
    }
}

fn html_block(scope: Scope) -> Block {
    Block { syntax: Syntax::Html, ..Block::new(scope) }
}

/// Appends `ch` to `block`, unless `ch` is a space of the source layout and not of the text.
/// Such a space is at the start of a block, in the indent of a line or in a blank line.
fn push_prose_char(block: &mut Block, ch: char, place: Option<Place>) {
    let last_run = block.runs.last();
    let is_at_start = last_run.is_none();
    let follows_break = last_run.is_some_and(|run| run.kind.is_break());
    if ch.is_whitespace() && is_at_start || matches!(ch, ' ' | '\t' | '\n') && follows_break {
        return;
    }
    if ch == '\n' {
        push(&mut block.runs, Kind::Break(Break::Soft), ch, None);
    } else {
        push(&mut block.runs, Kind::Prose, ch, place);
    }
}

/// Returns the width of the character reference at the start of `rest`, which starts with `&`.
fn character_reference_width(rest: &str) -> usize {
    let bytes = rest.as_bytes();
    let mut width = 1;
    if bytes.get(1) == Some(&b'#') {
        width = 2;
        let is_hex = matches!(bytes.get(2), Some(b'x' | b'X'));
        width += usize::from(is_hex);
        while bytes.get(width).is_some_and(|byte| if is_hex { byte.is_ascii_hexdigit() } else { byte.is_ascii_digit() })
        {
            width += 1;
        }
    } else {
        while bytes.get(width).is_some_and(u8::is_ascii_alphanumeric) {
            width += 1;
        }
    }
    width + usize::from(bytes.get(width) == Some(&b';'))
}

/// Returns the length of the end of `decoded` that the end of `source` contains as it is.
/// The first character of `decoded` derives from the `&`, so it is never in that end, unless `decoded` is `source`.
fn retained_tail_len(decoded: &str, source: &str) -> usize {
    if decoded == source {
        return source.len();
    }
    let first_len = decoded.chars().next().map_or(0, char::len_utf8);
    decoded[first_len..]
        .chars()
        .rev()
        .zip(source.chars().rev())
        .take_while(|(left, right)| left == right)
        .map(|(ch, _)| ch.len_utf8())
        .sum()
}

/// Returns the text of the character reference `source`, as the tokenizer decodes it.
fn decode_character_reference(source: &str) -> String {
    let mut text = String::new();
    for token in Tokenizer::new(source).flatten() {
        if let Token::String(string) = token {
            text.push_str(&String::from_utf8_lossy(&string.value));
        }
    }
    if text.is_empty() { source.to_string() } else { text }
}
