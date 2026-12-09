// SPDX-License-Identifier: MIT
//! This module reads the HTML that a doc comment holds, by the rules of the HTML Living Standard.
//!
//! The readers of Javadoc and Scaladoc share it.
//! It finds tags, comments and character references, and it knows which elements are blocks and which are headings.
//! A doc tool shows the HTML as markup and the text between the tags as prose.

use std::sync::LazyLock;

use regex::Regex;

use crate::extract::comments::doc_formats::Edited;
use crate::extract::comments::doc_formats::inline::{Edit, Line, close_brace, in_span};

/// Matches the end tag of a `<pre>` element.
pub(crate) static END_PRE_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"(?i:</pre\s*>)"));

/// The kind of a piece of markup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MarkupKind {
    Start,
    End,
    Comment,
}

/// A tag or a comment that starts at a `<`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Markup {
    pub(crate) kind: MarkupKind,
    /// The byte after the `>` that ends the markup.
    pub(crate) end: usize,
    /// The name of the element in lowercase, or an empty string for a comment.
    pub(crate) name: String,
}

/// Reads the tag or the comment that starts with the `<` at byte `at` of `text`.
/// The tokenizer of the standard reads a tag name up to white space, `/` or `>`.
/// Then it reads attributes, and a quoted value can span lines.
/// It returns `None` when `<` starts no tag: another character follows it, or the text ends before the `>`.
pub(crate) fn markup_at(text: &str, at: usize) -> Option<Markup> {
    let bytes = text.as_bytes();
    if bytes.get(at) != Some(&b'<') {
        return None;
    }
    if text[at..].starts_with("<!--") {
        let end = if text[at..].starts_with("<!-->") {
            at + 5
        } else if text[at..].starts_with("<!--->") {
            at + 6
        } else {
            at + 4 + text[at + 4..].find("-->")? + 3
        };
        return Some(Markup { kind: MarkupKind::Comment, end, name: String::new() });
    }
    let closing = bytes.get(at + 1) == Some(&b'/');
    let name_start = at + 1 + usize::from(closing);
    if !bytes.get(name_start)?.is_ascii_alphabetic() {
        return None;
    }
    let is_space = |byte: u8| matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0c);
    let mut pos = name_start;
    while pos < bytes.len() && !is_space(bytes[pos]) && !matches!(bytes[pos], b'/' | b'>') {
        pos += 1;
    }
    let name = text[name_start..pos].to_ascii_lowercase();
    loop {
        while pos < bytes.len() && (is_space(bytes[pos]) || bytes[pos] == b'/') {
            pos += 1;
        }
        if *bytes.get(pos)? == b'>' {
            let kind = if closing { MarkupKind::End } else { MarkupKind::Start };
            return Some(Markup { kind, end: pos + 1, name });
        }
        // The first character of an attribute name can be `=`, as the standard has it.
        pos += 1;
        while pos < bytes.len() && !is_space(bytes[pos]) && !matches!(bytes[pos], b'/' | b'>' | b'=') {
            pos += 1;
        }
        while pos < bytes.len() && is_space(bytes[pos]) {
            pos += 1;
        }
        if bytes.get(pos) == Some(&b'=') {
            pos += 1;
            while pos < bytes.len() && is_space(bytes[pos]) {
                pos += 1;
            }
            match bytes.get(pos)? {
                quote @ (b'"' | b'\'') => {
                    pos += 1 + text[pos + 1..].find(char::from(*quote))? + 1;
                }
                _ => {
                    while pos < bytes.len() && !is_space(bytes[pos]) && bytes[pos] != b'>' {
                        pos += 1;
                    }
                }
            }
        }
    }
}

/// Reads the character reference that starts with the `&` at byte `at` of `text`.
/// It returns the byte after the `;` and the character.
/// It reads the five predefined names and the numeric references.
pub(crate) fn reference_at(text: &str, at: usize) -> Option<(usize, char)> {
    let rest = text.get(at + 1..)?;
    let end = rest.find(';')?;
    let name = &rest[..end];
    let found = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        _ => {
            let digits = name.strip_prefix('#')?;
            let number = match digits.strip_prefix(['x', 'X']) {
                Some(hex) if !hex.is_empty() && hex.bytes().all(|byte| byte.is_ascii_hexdigit()) => {
                    u32::from_str_radix(hex, 16).ok()?
                }
                None if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) => {
                    digits.parse().ok()?
                }
                _ => return None,
            };
            char::from_u32(number).filter(|&found| found != '\0')?
        }
    };
    Some((at + 1 + end + 1, found))
}

/// Reports whether `name` is an element that starts a block: a paragraph, a list item, a heading and the like.
/// The names are the flow elements of the standard that render as blocks, and the parts of a table.
pub(crate) fn is_block(name: &str) -> bool {
    matches!(
        name,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "caption"
            | "col"
            | "colgroup"
            | "details"
            | "dialog"
            | "dd"
            | "div"
            | "dl"
            | "dt"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hgroup"
            | "hr"
            | "li"
            | "main"
            | "menu"
            | "nav"
            | "ol"
            | "p"
            | "pre"
            | "search"
            | "section"
            | "summary"
            | "table"
            | "tbody"
            | "td"
            | "tfoot"
            | "th"
            | "thead"
            | "tr"
            | "ul"
    )
}

/// Returns the level of a heading element: 1 for `h1` to 6 for `h6`.
pub(crate) fn heading_level(name: &str) -> Option<usize> {
    let digit = name.strip_prefix('h')?;
    match digit.as_bytes() {
        [level @ b'1'..=b'6'] => Some(usize::from(level - b'0')),
        _ => None,
    }
}

/// Reports whether `text` holds tags and comments and white space only, and at least one tag or comment.
pub(crate) fn is_only_html(text: &str) -> bool {
    let mut at = 0;
    let mut found = false;
    while at < text.len() {
        let rest = &text[at..];
        let skipped = rest.len() - rest.trim_start().len();
        at += skipped;
        if at >= text.len() {
            break;
        }
        match markup_at(text, at) {
            Some(markup) => {
                found = true;
                at = markup.end;
            }
            None => return false,
        }
    }
    found
}

/// Returns the byte where the first `</code>` after `from` starts, and the byte after it.
fn close_code(text: &str, from: usize) -> Option<(usize, usize)> {
    let mut at = from;
    while let Some(found) = text[at..].find('<') {
        let start = at + found;
        match markup_at(text, start) {
            Some(markup) if markup.kind == MarkupKind::End && markup.name == "code" => {
                return Some((start, markup.end));
            }
            Some(markup) => at = markup.end,
            None => at = start + 1,
        }
    }
    None
}

/// Splits the body of `{@link}` into the reference and the label.
/// The reference ends at the first white space outside parentheses.
fn split_reference(body: &str) -> (&str, &str) {
    let mut depth = 0usize;
    for (at, ch) in body.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if ch.is_whitespace() && depth == 0 => return (&body[..at], body[at..].trim_start()),
            _ => {}
        }
    }
    (body, "")
}

/// Removes the HTML tags and the inline tags `{@code}`, `{@literal}`, `{@link}` and `{@linkplain}` from one line.
/// The text of `{@code}` and of `<code>` becomes inline code, and the character references of the five names go.
/// Text inside a backtick span stays.
pub(crate) fn clean_line(line: &mut Line<'_>) {
    line.pass(clean_text);
}

fn clean_text(text: &str, columns: &[Option<u32>], spans: &[(usize, usize)]) -> Option<Edited> {
    let mut edit = Edit::new(text, columns);
    let mut at = 0;
    while let Some(found) = text[at..].find(['<', '{', '&']) {
        let start = at + found;
        at = start + 1;
        if in_span(spans, start) {
            continue;
        }
        match text.as_bytes()[start] {
            b'<' => {
                let Some(markup) = markup_at(text, start) else {
                    continue;
                };
                edit.keep(start);
                if markup.kind == MarkupKind::Start
                    && markup.name == "code"
                    && let Some((close, end)) = close_code(text, markup.end)
                {
                    edit.code(markup.end, close, end);
                    at = end;
                } else {
                    edit.drop(markup.end);
                    at = markup.end;
                }
            }
            b'&' => {
                if let Some((end, decoded)) = reference_at(text, start) {
                    edit.keep(start);
                    edit.put(decoded.encode_utf8(&mut [0; 4]), columns[start]);
                    edit.drop(end);
                    at = end;
                }
            }
            _ => {
                let rest = &text[start + 1..];
                let Some(name_end) =
                    rest.strip_prefix('@').map(|tag| tag.find(char::is_whitespace).unwrap_or(tag.len()))
                else {
                    continue;
                };
                let name = &rest[1..=name_end];
                let body_start = start + 2 + name_end;
                if !matches!(name, "code" | "literal" | "link" | "linkplain") {
                    continue;
                }
                let mut depth = 1;
                let Some(close) = close_brace(text, body_start.min(text.len()), &mut depth) else {
                    continue;
                };
                edit.keep(start);
                let body = &text[body_start..close];
                match name {
                    "code" => edit.code(body_start, close, close + 1),
                    "literal" => {
                        edit.drop(body_start + (body.len() - body.trim_start().len()));
                        edit.keep(close);
                        edit.drop(close + 1);
                    }
                    _ => {
                        let lead = body.len() - body.trim_start().len();
                        let (reference, label) = split_reference(body.trim_start());
                        if label.is_empty() {
                            edit.code(body_start + lead, body_start + lead + reference.len(), close + 1);
                        } else {
                            edit.drop(close - label.len());
                            edit.keep(close);
                            edit.drop(close + 1);
                        }
                    }
                }
                at = close + 1;
            }
        }
    }
    edit.done()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::document::places_of;

    fn kinds(text: &str) -> Vec<(MarkupKind, &str)> {
        let mut found = Vec::new();
        let mut at = 0;
        while let Some(offset) = text[at..].find('<') {
            let start = at + offset;
            match markup_at(text, start) {
                Some(markup) => {
                    found.push((markup.kind, &text[start..markup.end]));
                    at = markup.end;
                }
                None => at = start + 1,
            }
        }
        found
    }

    #[test]
    fn a_tag_has_a_name_and_attributes_that_can_span_lines() {
        let text = "<a\n href=\"x>y\"\n class='z'>link</a> <br/> </P >";
        let found = kinds(text);
        let shown: Vec<_> = found.iter().map(|(kind, tag)| (*kind, tag.len())).collect();
        assert_eq!(
            shown,
            [(MarkupKind::Start, 26), (MarkupKind::End, 4), (MarkupKind::Start, 5), (MarkupKind::End, 5)]
        );
        assert_eq!(markup_at("<P class=a>", 0).map(|markup| markup.name), Some("p".to_string()));
    }

    #[test]
    fn a_less_than_sign_that_starts_no_tag_is_text() {
        for text in ["a < b", "a <3", "<", "<a href=\"x", "<!-- open", "1<2>3"] {
            assert!(kinds(text).is_empty(), "{text}");
        }
        assert_eq!(kinds("List<String>").len(), 1);
    }

    #[test]
    fn a_comment_ends_at_the_dashes() {
        assert_eq!(kinds("a <!-- x\n y --> b"), [(MarkupKind::Comment, "<!-- x\n y -->")]);
        assert_eq!(kinds("<!---->"), [(MarkupKind::Comment, "<!---->")]);
    }

    #[test]
    fn the_five_names_and_the_numbers_are_characters() {
        assert_eq!(reference_at("&amp;", 0), Some((5, '&')));
        assert_eq!(reference_at("x&lt;", 1), Some((5, '<')));
        assert_eq!(reference_at("&#92;", 0), Some((5, '\\')));
        assert_eq!(reference_at("&#x41;", 0), Some((6, 'A')));
        assert_eq!(reference_at("&#X41;", 0), Some((6, 'A')));
        assert_eq!(reference_at("&nbsp;", 0), None);
        assert_eq!(reference_at("&#;", 0), None);
        assert_eq!(reference_at("&#0;", 0), None);
        assert_eq!(reference_at("&#xD800;", 0), None);
        assert_eq!(reference_at("&amp", 0), None);
    }

    #[test]
    fn the_elements_of_a_block_and_the_headings_are_known() {
        assert!(is_block("p") && is_block("li") && is_block("section") && is_block("td"));
        assert!(!is_block("b") && !is_block("br") && !is_block("a") && !is_block("code"));
        assert_eq!(heading_level("h1"), Some(1));
        assert_eq!(heading_level("h6"), Some(6));
        assert_eq!(heading_level("h7"), None);
        assert_eq!(heading_level("hr"), None);
    }

    #[test]
    fn a_line_of_html_has_no_text() {
        assert!(is_only_html("  <ul> <li> "));
        assert!(is_only_html("<!-- x -->"));
        assert!(!is_only_html("<p>text"));
        assert!(!is_only_html("  "));
    }

    fn cleaned(text: &str) -> String {
        let columns = places_of(text, 0);
        let mut line = Line::new(text, &columns);
        clean_line(&mut line);
        line.into_edited().map_or_else(
            || text.to_string(),
            |(text, columns)| {
                assert_eq!(columns.len(), text.len());
                text
            },
        )
    }

    #[test]
    fn a_cleaned_line_has_no_tags_and_its_code_is_in_backticks() {
        assert_eq!(cleaned("Reads {@link Option} twice."), "Reads `Option` twice.");
        assert_eq!(cleaned("Reads {@code key} twice."), "Reads `key` twice.");
        assert_eq!(cleaned("Reads {@link Option the option} twice."), "Reads the option twice.");
        assert_eq!(cleaned("Reads {@literal a<b} twice."), "Reads a<b twice.");
        assert_eq!(
            cleaned("Reads <b>two</b> <code>rows</code> <a href=\"x.html\">here</a>."),
            "Reads two `rows` here."
        );
        assert_eq!(cleaned("a &lt; b &amp; c"), "a < b & c");
        assert_eq!(cleaned("keeps `<b>` and {@x y}"), "keeps `<b>` and {@x y}");
    }
}
