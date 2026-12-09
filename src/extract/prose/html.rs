// SPDX-License-Identifier: MIT
//! This module reads the text of an HTML block as a browser shows it, with `html5gum` as the tokenizer.
//!
//! CommonMark parses no Markdown inside such a block, so its text has no emphasis, code spans or links.
//! The elements decide the units: a block element ends a unit, and an inline element does not.

use html5gum::{DefaultEmitter, Token, Tokenizer};

use crate::extract::document::Place;

use super::markdown::Buffer;
use crate::extract::document::Scope;

/// The elements that end a unit.
const BLOCK: &[&str] = &[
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

/// The elements that have no end tag.
const VOID: &[&str] =
    &["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];

/// The elements whose text is no prose, whether it is raw text or markup of another language.
const SKIPPED: &[&str] = &[
    "script",
    "style",
    "pre",
    "textarea",
    "template",
    "svg",
    "math",
    "iframe",
    "noembed",
    "noframes",
    "noscript",
    "xmp",
    "plaintext",
];

/// The elements whose text is code, which a mask replaces.
const CODE: &[&str] = &["code", "kbd", "samp", "tt"];

/// Returns the units of the HTML block `literal`, each with its scope, in order.
/// `places` holds the source place of each byte of `literal`.
/// `held` is the scope that the Markdown containers of the block give.
pub(super) fn units(literal: &str, places: &[Option<Place>], held: Option<Scope>) -> Vec<(Scope, Buffer)> {
    let mut emitter = DefaultEmitter::<usize>::new_with_span();
    emitter.naively_switch_states(true);
    let mut reader = Reader {
        literal,
        places,
        held,
        stack: Vec::new(),
        text: Buffer::default(),
        alts: Vec::new(),
        found: Vec::new(),
    };
    for token in Tokenizer::new_with_emitter(literal, emitter).flatten() {
        match token {
            Token::StartTag(tag) => {
                let alt = tag.attributes.get(b"alt".as_slice()).map(|attribute| attribute.span.start);
                reader.start(&String::from_utf8_lossy(&tag.name), tag.self_closing, alt);
            }
            Token::EndTag(tag) => reader.end(&String::from_utf8_lossy(&tag.name)),
            Token::String(string) => reader.string(string.span.start, string.span.end),
            _ => {}
        }
    }
    reader.flush();
    reader.found
}

struct Reader<'a> {
    literal: &'a str,
    places: &'a [Option<Place>],
    held: Option<Scope>,
    /// The names of the open elements, which an end tag closes with all that it holds.
    stack: Vec<String>,
    text: Buffer,
    alts: Vec<Buffer>,
    found: Vec<(Scope, Buffer)>,
}

impl Reader<'_> {
    fn start(&mut self, name: &str, self_closing: bool, alt: Option<usize>) {
        if BLOCK.contains(&name) {
            self.flush();
        }
        self.close_open_sibling(name);
        let void = VOID.contains(&name);
        match name {
            "br" if !self.is_hidden() && !self.is_code() => self.text.push('\n', None),
            "img" if !self.is_hidden() && !self.is_code() => {
                if let Some(alt) = alt {
                    self.alt(alt);
                }
            }
            _ => {}
        }
        if !void && !self_closing {
            self.stack.push(name.to_string());
        }
    }

    fn end(&mut self, name: &str) {
        if BLOCK.contains(&name) {
            self.flush();
        }
        if let Some(at) = self.stack.iter().rposition(|open| open == name) {
            self.stack.truncate(at);
        }
    }

    /// Closes the element that the start tag `name` ends without an end tag: the item of a list or a cell of a table.
    fn close_open_sibling(&mut self, name: &str) {
        let (closes, bounds): (&[&str], &[&str]) = match name {
            "li" => (&["li"], &["ul", "ol", "menu"]),
            "td" | "th" => (&["td", "th"], &["tr", "table"]),
            "tr" => (&["tr", "td", "th"], &["table", "thead", "tbody", "tfoot"]),
            _ => return,
        };
        let open = self.stack.iter().rposition(|open| bounds.contains(&open.as_str())).map_or(0, |at| at + 1);
        if let Some(at) = self.stack[open..].iter().position(|open| closes.contains(&open.as_str())) {
            self.stack.truncate(open + at);
        }
    }

    fn is_hidden(&self) -> bool {
        self.stack.iter().any(|open| SKIPPED.contains(&open.as_str()))
    }

    fn is_code(&self) -> bool {
        self.stack.iter().any(|open| CODE.contains(&open.as_str()))
    }

    /// Returns the scope of the text now: a heading, else the outermost quote, item or cell, else the Markdown scope.
    fn scope(&self) -> Scope {
        let mut scope = self.held;
        for open in &self.stack {
            let found = match open.as_bytes() {
                [b'h', level @ b'1'..=b'6'] => Some(Scope::Heading(level - b'0')),
                _ => match open.as_str() {
                    "blockquote" => Some(Scope::Quote),
                    "li" => Some(Scope::ListItem),
                    "th" => Some(Scope::TableHeader),
                    "td" => Some(Scope::TableCell),
                    _ => None,
                },
            };
            match found {
                Some(heading @ Scope::Heading(_)) => scope = Some(heading),
                Some(found) if !matches!(scope, Some(Scope::Heading(_))) => scope = scope.or(Some(found)),
                _ => {}
            }
        }
        scope.unwrap_or(Scope::Paragraph)
    }

    /// Ends the unit that the text holds, and adds the units of the alt text that it found.
    fn flush(&mut self) {
        let scope = self.scope();
        let text = std::mem::take(&mut self.text);
        self.found.push((scope, text));
        for alt in std::mem::take(&mut self.alts) {
            self.found.push((Scope::AltText, alt));
        }
    }

    /// Adds the text of the string from `start` to `end` of the block.
    fn string(&mut self, start: usize, end: usize) {
        if self.is_hidden() {
            return;
        }
        let mut out = std::mem::take(&mut self.text);
        if self.is_code() {
            self.mask(start, end, &mut out);
        } else {
            self.decode(start, end, &mut out);
        }
        self.text = out;
    }

    /// Adds `*` for each byte from `start` to `end`, with the place of that byte.
    /// A line feed stays one, and the indent after it goes.
    fn mask(&self, start: usize, end: usize, out: &mut Buffer) {
        let bytes = self.literal.as_bytes();
        let mut at = start;
        while at < end.min(bytes.len()) {
            match bytes[at] {
                b'\n' => {
                    out.push('\n', None);
                    at += 1;
                    while at < end && matches!(bytes[at], b' ' | b'\t') {
                        at += 1;
                    }
                }
                b'\r' => at += 1,
                _ => {
                    out.push_byte(b'*', self.places.get(at).copied().flatten());
                    at += 1;
                }
            }
        }
    }

    /// Adds the text from `start` to `end` with its entities decoded.
    /// Each character of an entity takes the place of the `&`.
    fn decode(&mut self, start: usize, end: usize, out: &mut Buffer) {
        let literal = self.literal;
        let mut at = start;
        while let Some(rest) = literal.get(at..end) {
            let Some(ch) = rest.chars().next() else { break };
            let place = self.places.get(at).copied().flatten();
            let width = match ch {
                '&' => {
                    let width = entity_width(rest);
                    for decoded in decode_entity(&rest[..width]).chars() {
                        add(out, decoded, place);
                    }
                    width
                }
                '\r' => {
                    add(out, '\n', None);
                    if rest.starts_with("\r\n") { 2 } else { 1 }
                }
                _ => {
                    add(out, ch, place);
                    ch.len_utf8()
                }
            };
            at += width;
        }
    }

    /// Adds the alt text of an `img` whose attribute starts at `from`.
    fn alt(&mut self, from: usize) {
        let Some(rest) = self.literal.get(from..) else { return };
        let Some(equals) = rest.find('=') else { return };
        let value = rest[equals + 1..].trim_start();
        let begin = self.literal.len() - value.len();
        let (begin, end) = match value.chars().next() {
            Some(quote @ ('"' | '\'')) => {
                let inner = &value[1..];
                (begin + 1, begin + 1 + inner.find(quote).unwrap_or(inner.len()))
            }
            _ => (begin, begin + value.find(|ch: char| ch.is_whitespace() || ch == '>').unwrap_or(value.len())),
        };
        let mut alt = Buffer::default();
        self.decode(begin, end, &mut alt);
        self.alts.push(alt);
    }
}

/// Adds `ch` to `out`, and drops the spaces that a browser does not show.
/// These are the space at the start of a unit, the indent of a line and a blank line.
fn add(out: &mut Buffer, ch: char, place: Option<Place>) {
    if ch.is_whitespace() && out.text.is_empty() || matches!(ch, ' ' | '\t' | '\n') && out.text.ends_with('\n') {
        return;
    }
    out.push(ch, if ch == '\n' { None } else { place });
}

/// Returns the width of the entity at the start of `rest`, which starts with `&`.
fn entity_width(rest: &str) -> usize {
    let bytes = rest.as_bytes();
    let mut width = 1;
    if bytes.get(1) == Some(&b'#') {
        width = 2;
        let hex = matches!(bytes.get(2), Some(b'x' | b'X'));
        width += usize::from(hex);
        while bytes.get(width).is_some_and(|byte| if hex { byte.is_ascii_hexdigit() } else { byte.is_ascii_digit() }) {
            width += 1;
        }
    } else {
        while bytes.get(width).is_some_and(u8::is_ascii_alphanumeric) {
            width += 1;
        }
    }
    width + usize::from(bytes.get(width) == Some(&b';'))
}

/// Returns the text of the entity `source`, as the tokenizer decodes it.
fn decode_entity(source: &str) -> String {
    let mut text = String::new();
    for token in Tokenizer::new(source).flatten() {
        if let Token::String(string) = token {
            text.push_str(&String::from_utf8_lossy(&string.value));
        }
    }
    if text.is_empty() { source.to_string() } else { text }
}
