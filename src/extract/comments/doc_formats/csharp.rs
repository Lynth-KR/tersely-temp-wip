// SPDX-License-Identifier: MIT
//! This module reads C# XML documentation comments (`///` and `/** */`) as Roslyn reads them.
//!
//! The comment is XML, and the parser of Roslyn accepts any text and builds one tree from it.
//! The parser is `DocumentationCommentParser.cs`, with the lexer in `Lexer.cs`.
//! This module ports its rules for the extent of tags, attributes, comments, CDATA and entities.
//! The tool gives the elements no meaning for the prose.
//! So the roles follow the recommended tags of the C# specification, annex D (`documentation-comments.md`).
//! The text of `<code>` is code, and the text of `<c>` is inline code.

use std::ops::Range;

use crate::extract::comments::doc_formats::{DocFormat, DocStyle, Row};
use crate::extract::comments::extract::Language;
use crate::extract::text::Tags;

/// The order ranks the attributes that name the target of a link, so `<see href="x" cref="Y"/>` shows the `cref`.
/// The attribute names are `cref`, `href` and `langword` of `<see>` (spec D.3.14), and `name` of `<paramref>` and
/// `<typeparamref>` (spec D.3.10 and D.3.18).
const NAMING: &[&str] = &["cref", "langword", "name", "href"];

/// This enum gives how the text of an element reads, by the spec of its recommended tags.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// The text is prose.
    Prose,
    /// The text is inline code (`<c>`, spec D.3.2).
    Inline,
    /// The text is source code or program output (`<code>`, spec D.3.3).
    Code,
}

/// A tag that Roslyn parsed, as the name and the side of the tag.
struct Tag {
    /// The name in lower case, because `DocumentationCommentXmlNames.ElementEquals` ignores case for C#.
    name: String,
    open: bool,
}

impl Tag {
    /// Reports whether the tag opens or closes an element that holds a paragraph of its own (spec D.3).
    fn block(&self) -> bool {
        matches!(
            self.name.as_str(),
            "param"
                | "typeparam"
                | "returns"
                | "value"
                | "exception"
                | "permission"
                | "summary"
                | "remarks"
                | "example"
                | "para"
                | "description"
                | "term"
        )
    }

    /// Reports whether the tag opens an element with a subject, so a description follows it (spec D.3.5, D.3.9, D.3.11,
    /// D.3.13, D.3.17 and D.3.19).
    fn field(&self) -> bool {
        self.open
            && matches!(self.name.as_str(), "param" | "typeparam" | "returns" | "value" | "exception" | "permission")
    }

    /// Reports whether the tag, as an empty element, shows the name that one of its attributes holds (spec D.3.10,
    /// D.3.14 and D.3.18).
    fn reference(&self) -> bool {
        matches!(self.name.as_str(), "see" | "paramref" | "typeparamref")
    }
}

/// What a span of the comment is for Roslyn.
enum Kind {
    /// This span is XML syntax: a tag, a comment, or a processing instruction.
    /// Roslyn gives no text to it.
    Markup(Option<Tag>),
    /// This span is text that Roslyn reads.
    /// The flag `literal` marks the text of a CDATA section and of a remainder, where Roslyn reads no entity.
    Text { mode: Mode, literal: bool },
    /// This span is an empty element that names a code element.
    /// The range is the value of the attribute that holds the name.
    Reference(Range<usize>),
}

struct Piece {
    range: Range<usize>,
    kind: Kind,
}

/// Reports whether `ch` is whitespace for the lexer in the mode of a tag, where a line break is whitespace too.
/// `SyntaxFacts.IsWhitespace` and `SyntaxFacts.IsNewLine` give this.
fn blank(ch: char) -> bool {
    ch.is_whitespace()
}

/// `IsXmlNameStartChar` in `Lexer.cs` follows `XmlCharType.IsStartNCNameCharXml4e`: a letter or `_`, and no colon.
fn name_start(ch: char) -> bool {
    ch.is_alphabetic() || ch == '_'
}

/// `IsXmlNameChar` in `Lexer.cs` follows `XmlCharType.IsNCNameCharXml4e`, and `ScanXmlName` excludes the colon.
fn name_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '.' | '-' | '\u{b7}')
}

/// This scanner walks the bytes of the whole comment, with the rows joined by a line break.
struct Scanner<'a> {
    text: &'a str,
}

/// The extent of one tag in the mode of a tag.
struct Scanned {
    end: usize,
    name: String,
    /// The tag ended with `/>`.
    empty: bool,
    /// The tag ended with `>`.
    closed: bool,
    attributes: Vec<(String, Range<usize>)>,
}

impl Scanner<'_> {
    fn peek(&self, at: usize) -> Option<char> {
        self.text.get(at..).and_then(|rest| rest.chars().next())
    }

    /// Returns the place of the first non-whitespace character at or after `at`.
    /// In the mode of a tag, `LexXmlDocCommentLeadingTriviaWithWhitespace` of `Lexer.cs` reads whitespace and line
    /// breaks as trivia.
    fn skip_blank(&self, mut at: usize) -> usize {
        while let Some(ch) = self.peek(at).filter(|ch| blank(*ch)) {
            at += ch.len_utf8();
        }
        at
    }

    /// Returns the end of the name token that starts at `at`, or `at` when no name starts there.
    /// `ScanXmlName` of `Lexer.cs` reads the name characters.
    fn name_end(&self, at: usize) -> usize {
        let mut end = at;
        if self.peek(end).is_some_and(name_start) {
            while let Some(ch) = self.peek(end).filter(|ch| name_char(*ch)) {
                end += ch.len_utf8();
            }
        }
        end
    }

    /// Reads a name with an optional prefix, as `ParseXmlName` of `DocumentationCommentParser.cs` does.
    /// It returns the place after the name, and the name as written.
    fn name(&self, at: usize) -> (usize, String) {
        let from = self.skip_blank(at);
        let first = self.name_end(from);
        if first == from {
            return (at, String::new());
        }
        let mut end = first;
        let colon = self.skip_blank(first);
        if self.peek(colon) == Some(':') {
            // The prefix and the local name are two tokens with a colon between them.
            end = colon + 1;
            let local = self.skip_blank(end);
            let local_end = self.name_end(local);
            if local_end > local {
                end = local_end;
            }
        }
        let written: String = self.text[from..end].chars().filter(|ch| !blank(*ch)).collect();
        (end, written)
    }

    /// Reads a start tag from the place after its `<`.
    /// `ParseXmlElement` and `ParseXmlAttributes` of `DocumentationCommentParser.cs` give the rules.
    /// Only a name starts an attribute.
    /// Any other token makes `SkipBadTokens` skip every token up to a `>`, a `/>`, a `<` or the end of the comment.
    /// The tag ends at `>` or `/>`.
    /// Before a `<`, or at the end of the comment, it is an empty element without its `/>`.
    fn start_tag(&self, at: usize) -> Scanned {
        let (mut end, name) = self.name(at);
        let mut attributes = Vec::new();
        let mut skipping = false;
        let (mut empty, mut closed) = (false, false);
        loop {
            let at = self.skip_blank(end);
            let Some(ch) = self.peek(at) else {
                break;
            };
            if ch == '>' {
                end = at + 1;
                closed = true;
                break;
            }
            if self.text[at..].starts_with("/>") {
                end = at + 2;
                empty = true;
                break;
            }
            if ch == '<' {
                // `ScanXmlTagStart` makes a token of these starts, and `SkipBadTokens` aborts only at the start of an
                // element or an end tag.
                if let Some(token) =
                    ["<!--", "<![CDATA[", "<?"].iter().find(|token| self.text[at..].starts_with(**token))
                {
                    end = at + token.len();
                    skipping = true;
                    continue;
                }
                break;
            }
            if !skipping && name_start(ch) {
                end = self.attribute(at, &name.to_lowercase(), &mut attributes);
            } else {
                skipping = true;
                end = at + ch.len_utf8();
            }
        }
        Scanned { end, name, empty, closed, attributes }
    }

    /// Reads one attribute from its name at `at`, as `ParseXmlAttribute` does, and returns the place after it.
    /// Only a name starts an attribute, and `=` or a quote after the name starts the value.
    /// `ScanXmlCrefToken` lexes the value of `cref`, and the value of `name` on the elements that take it, as C#.
    /// A `<` ends such a value before its quote, and the `<` starts a tag.
    /// `IsVerbatimCref` keeps the value of a `cref` such as `T:Name` as plain text.
    fn attribute(&self, at: usize, element: &str, attributes: &mut Vec<(String, Range<usize>)>) -> usize {
        let (end, name) = self.name(at);
        let next = self.skip_blank(end);
        let code_attribute =
            name == "cref" || name == "name" && matches!(element, "param" | "paramref" | "typeparam" | "typeparamref");
        let mut quote = next;
        if self.peek(next) == Some('=') {
            quote = self.skip_blank(next + 1);
            if !matches!(self.peek(quote), Some('"' | '\'')) {
                return next + 1;
            }
        } else if !matches!(self.peek(quote), Some('"' | '\'')) {
            return end;
        }
        let Some(mark) = self.peek(quote) else {
            return end;
        };
        let from = quote + 1;
        let mut chars = self.text[from..].chars();
        let verbatim = name == "cref"
            && chars.next().is_some_and(|first| first != mark && first != ':')
            && chars.next() == Some(':');
        let lexed_as_code = code_attribute && !verbatim;
        let stops = if lexed_as_code { &[mark, '<'][..] } else { &[mark][..] };
        // `ScanXmlAttributeText` ends the value only at the same quote or at the end of the comment.
        let (to, after) = match self.text[from..].find(stops) {
            Some(found) if self.peek(from + found) == Some('<') => (from + found, from + found),
            Some(found) => (from + found, from + found + 1),
            None => (self.text.len(), self.text.len()),
        };
        attributes.push((name, from..to));
        after
    }

    /// Reads an end tag from the place after its `</`.
    /// `ParseXmlElement` takes the name, and then `SkipBadTokens` skips every token up to a `>`.
    /// It stops at the start of a node, at `/>` and at the end of the comment.
    fn end_tag(&self, at: usize) -> usize {
        let (mut end, _) = self.name(at);
        loop {
            let at = self.skip_blank(end);
            let Some(ch) = self.peek(at) else {
                return end;
            };
            if ch == '>' {
                return at + 1;
            }
            if ch == '<' || self.text[at..].starts_with("/>") {
                return end;
            }
            let word = self.name_end(at);
            end = if word > at { word } else { at + ch.len_utf8() };
        }
    }
}

/// Returns the place after the `-->` that ends an XML comment whose text starts at `from`, or the end of `text`.
fn comment_end(text: &str, from: usize) -> usize {
    let bytes = text.as_bytes();
    let mut at = from;
    while at + 1 < bytes.len() {
        if bytes[at] == b'-' && bytes[at + 1] == b'-' {
            if bytes.get(at + 2) == Some(&b'>') {
                return at + 3;
            }
            at += 2;
        } else {
            at += 1;
        }
    }
    text.len()
}

/// Returns the pieces of the comment in `text`, in order and without a gap.
/// This is the loop of `ParseXmlNodes` and `ParseXmlNode` of `DocumentationCommentParser.cs`.
/// An end tag closes the innermost open element whatever its name is.
/// A `</` outside any element makes the rest of the comment text (`ParseRemainder`).
fn parse(text: &str) -> Vec<Piece> {
    let lexer = Scanner { text };
    let mut pieces = Vec::new();
    let mut open: Vec<String> = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let mode = |open: &[String]| {
            if open.iter().any(|name| name == "code") {
                Mode::Code
            } else if open.iter().any(|name| name == "c") {
                Mode::Inline
            } else {
                Mode::Prose
            }
        };
        if rest.starts_with("<!--") {
            // `ParseXmlComment` reads the text up to `-->`.
            // `ScanXmlCommentTextToken` reads `--` as one token, so the `--` that ends `--->` is the second pair.
            let end = comment_end(text, at + "<!--".len());
            pieces.push(Piece { range: at..end, kind: Kind::Markup(None) });
            at = end;
        } else if rest.starts_with("<![CDATA[") {
            // `ParseXmlCDataSection` reads the text up to `]]>`.
            let start = at + "<![CDATA[".len();
            let stop = text[start..].find("]]>").map_or(text.len(), |found| start + found);
            let end = (stop + "]]>".len()).min(text.len());
            pieces.push(Piece { range: at..start, kind: Kind::Markup(None) });
            if stop > start {
                pieces.push(Piece { range: start..stop, kind: Kind::Text { mode: mode(&open), literal: true } });
            }
            if end > stop {
                pieces.push(Piece { range: stop..end, kind: Kind::Markup(None) });
            }
            at = end;
        } else if let Some(after) = rest.strip_prefix("<?") {
            // `ParseXmlProcessingInstruction` reads the text up to `?>`.
            let end = after.find("?>").map_or(text.len(), |found| at + 2 + found + 2);
            pieces.push(Piece { range: at..end, kind: Kind::Markup(None) });
            at = end;
        } else if rest.starts_with("</") {
            let Some(name) = open.pop() else {
                // The lexer reads the remainder in the mode of a CDATA section: `ScanXmlCDataSectionTextToken` makes
                // `]]>` a token that is no text.
                for (index, part) in text[at..].split("]]>").enumerate() {
                    if index > 0 {
                        let from = pieces.last().map_or(at, |piece| piece.range.end);
                        pieces.push(Piece { range: from..from + 3, kind: Kind::Markup(None) });
                    }
                    if !part.is_empty() {
                        let from = pieces.last().map_or(at, |piece| piece.range.end);
                        pieces.push(Piece {
                            range: from..from + part.len(),
                            kind: Kind::Text { mode: Mode::Prose, literal: true },
                        });
                    }
                }
                break;
            };
            let end = lexer.end_tag(at + 2);
            pieces.push(Piece { range: at..end, kind: Kind::Markup(Some(Tag { name, open: false })) });
            at = end;
        } else if rest.starts_with('<') {
            let scanned = lexer.start_tag(at + 1);
            let tag = Tag { name: scanned.name.to_lowercase(), open: true };
            let named = (scanned.empty && tag.reference())
                .then(|| {
                    NAMING.iter().find_map(|naming| {
                        scanned.attributes.iter().find(|(name, _)| name == naming).map(|(_, value)| value.clone())
                    })
                })
                .flatten();
            let range = at..scanned.end;
            if let Some(value) = named {
                pieces.push(Piece { range, kind: Kind::Reference(value) });
            } else {
                if scanned.closed {
                    open.push(tag.name.clone());
                }
                pieces.push(Piece { range, kind: Kind::Markup(Some(tag)) });
            }
            at = scanned.end;
        } else {
            // `ScanXmlText` reads the text up to a `<`.
            let end = rest.find('<').map_or(text.len(), |found| at + found);
            pieces.push(Piece { range: at..end, kind: Kind::Text { mode: mode(&open), literal: false } });
            at = end;
        }
    }
    pieces
}

/// Returns the text of the entity at the start of `rest`, and its byte length.
/// `ScanXmlEntity` of `Lexer.cs` reads the five predefined entities and the character references.
/// An entity without a closing `;`, and an unknown name, stay as they are.
fn entity(rest: &str) -> Option<(String, usize)> {
    let body = rest.strip_prefix('&')?;
    let end = body.find(';')?;
    let name = &body[..end];
    let decoded = match name {
        "lt" => '<',
        "gt" => '>',
        "amp" => '&',
        "apos" => '\'',
        "quot" => '"',
        _ => {
            let digits = name.strip_prefix('#')?;
            let value = match digits.strip_prefix('x') {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => digits.parse().ok()?,
            };
            // `MatchesProductionForXmlChar` gives the characters that the XML allows.
            let allowed = matches!(value, 0x9 | 0xA | 0xD | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x1_0000..=0x10_FFFF);
            char::from_u32(value).filter(|_| allowed)?
        }
    };
    Some((decoded.to_string(), 1 + end + 1))
}

/// One row under construction: the text and the source place of each byte.
#[derive(Default)]
struct Built {
    text: String,
    columns: Vec<Option<u32>>,
}

impl Built {
    fn put(&mut self, text: &str, column: Option<u32>) {
        self.text.push_str(text);
        self.columns.resize(self.columns.len() + text.len(), column);
    }

    /// Appends the text of `range` of `row`, with each entity replaced by the character that it names.
    fn text_of(&mut self, row: &Row, range: Range<usize>, literal: bool, wrapped: bool) {
        let mut at = range.start;
        while at < range.end {
            let rest = &row.text[at..range.end];
            if !literal && let Some((decoded, length)) = entity(rest) {
                self.put(&decoded, row.columns[at]);
                at += length;
                continue;
            }
            let Some(ch) = rest.chars().next() else {
                break;
            };
            // An inner backtick closes the inline code early, so it becomes an apostrophe.
            let shown = if wrapped && ch == '`' { '\'' } else { ch };
            let mut buffer = [0; 4];
            let shown = shown.encode_utf8(&mut buffer);
            self.text.push_str(shown);
            for _ in 0..shown.len() {
                self.columns.push(row.columns[at]);
            }
            at += ch.len_utf8();
        }
    }

    /// Appends `range` of `row` in backticks, with its whitespace outside of them.
    fn inline(&mut self, row: &Row, range: Range<usize>, literal: bool) {
        let shown = &row.text[range.clone()];
        let lead = shown.len() - shown.trim_start().len();
        let core = shown.trim_end().len();
        if lead >= core {
            self.text_of(row, range, literal, false);
            return;
        }
        self.text_of(row, range.start..range.start + lead, literal, false);
        self.put("`", None);
        self.text_of(row, range.start + lead..range.start + core, literal, true);
        self.put("`", None);
        self.text_of(row, range.start + core..range.end, literal, false);
    }
}

/// Classifies the rows of a C# XML documentation comment as prose, markup, or code.
fn read_csharp(rows: &mut [Row]) {
    let mut joined = String::new();
    let mut starts = Vec::with_capacity(rows.len());
    for row in rows.iter() {
        starts.push(joined.len());
        joined.push_str(&row.text);
        joined.push('\n');
    }
    let pieces = parse(&joined);
    let mut next = 0;
    for (row, &start) in rows.iter_mut().zip(&starts) {
        let end = start + row.text.len();
        while pieces.get(next).is_some_and(|piece| piece.range.end <= start) {
            next += 1;
        }
        if row.blank() {
            continue;
        }
        let mut built = Built::default();
        let (mut prose, mut inline, mut code) = (false, false, false);
        let mut first: Option<&Tag> = None;
        let mut leading = true;
        let mut fragments = Vec::new();
        for piece in pieces[next..].iter().take_while(|piece| piece.range.start < end) {
            let from = piece.range.start.max(start) - start;
            let to = piece.range.end.min(end) - start;
            let blank_text = row.text[from..to].trim().is_empty();
            match &piece.kind {
                Kind::Markup(tag) if leading => {
                    first = tag.as_ref();
                    leading = false;
                }
                Kind::Text { .. } if leading && !blank_text => leading = false,
                Kind::Reference(_) if leading => leading = false,
                _ => {}
            }
            match &piece.kind {
                Kind::Text { mode, .. } if !blank_text => match mode {
                    Mode::Prose => prose = true,
                    Mode::Inline => inline = true,
                    Mode::Code => code = true,
                },
                Kind::Reference(value) if (start..end).contains(&value.start) => inline = true,
                _ => {}
            }
            fragments.push((from..to, piece));
        }
        if !prose && !inline && code {
            row.code();
            continue;
        }
        if !prose && !inline {
            if first.is_some_and(Tag::field) {
                row.tag_markup();
            } else {
                row.markup();
            }
            continue;
        }
        for (range, piece) in fragments {
            match &piece.kind {
                Kind::Markup(_) => {}
                Kind::Text { mode: Mode::Prose, literal } => built.text_of(row, range, *literal, false),
                Kind::Text { literal, .. } => built.inline(row, range, *literal),
                Kind::Reference(value) => {
                    if (start..end).contains(&value.start) {
                        let value = value.start - start..value.end.min(end) - start;
                        built.put("`", None);
                        built.text_of(row, value, false, true);
                        built.put("`", None);
                    }
                }
            }
        }
        let begins = first.is_some_and(Tag::block);
        let tagged = first.is_some_and(Tag::field);
        row.text = built.text;
        row.columns = built.columns;
        let lead = row.indent();
        row.trim_leading(lead);
        if begins {
            row.prose_from(0, tagged);
        }
    }
}

pub(crate) struct CSharpDoc;

impl DocFormat for CSharpDoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::CSharp]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["///", "/**"]
    }

    fn read(&self, rows: &mut [Row], _tags: &Tags, _style: DocStyle) {
        read_csharp(rows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::comments::classify::NotProseReason;
    use crate::extract::comments::doc_formats::Role;
    use crate::extract::comments::doc_formats::testing::{TestResult, block, prose_of, read, reasons_of};
    use crate::extract::document::Segment;
    use crate::extract::document::narrow;
    use crate::extract::document::places_of;

    fn row(number: usize, text: &str) -> Row {
        let cols = places_of(text, 0);
        Row::new(number, text.to_string(), cols, "///")
    }

    #[test]
    fn classifies_xml_tags_inline_code_and_code_blocks() {
        let mut rows = vec![
            row(1, "<summary>"),
            row(2, "    Fetches \u{03b1}, see <see cref=\"Page\"/> and <c>Get()</c>."),
            row(3, "</summary>"),
            row(4, "<param name=\"url\">The URL.</param>"),
            row(5, "<see href=\"https://example.com\">the site</see>"),
            row(6, "<code>"),
            row(7, "var page = Fetch(url);"),
            row(8, "</code>"),
            row(9, "<seealso cref=\"Other\"/>"),
        ];
        read_csharp(&mut rows);

        assert_eq!(rows[0].role, Some(Role::Markup));
        assert_eq!(rows[0].text, "<summary>");

        assert_eq!(rows[1].role, None);
        assert_eq!(rows[1].text, "Fetches \u{03b1}, see `Page` and `Get()`.");
        assert_eq!(rows[1].columns.len(), rows[1].text.len());

        assert_eq!(rows[2].role, Some(Role::Markup));
        assert_eq!(rows[2].text, "</summary>");

        assert_eq!(rows[3].role, Some(Role::Prose));
        assert!(rows[3].begin);
        assert!(rows[3].tagged);
        assert_eq!(rows[3].text, "The URL.");

        assert_eq!(rows[4].text, "the site");
        assert_eq!(rows[4].role, None);

        assert_eq!(rows[5].role, Some(Role::Markup));
        assert_eq!(rows[6].role, Some(Role::Code));
        assert_eq!(rows[7].role, Some(Role::Markup));

        assert_eq!(rows[8].role, Some(Role::Markup));
        assert_eq!(rows[8].text, "<seealso cref=\"Other\"/>");
    }

    #[test]
    fn preserves_source_columns_for_unicode_attribute_names() -> Result<(), Box<dyn std::error::Error>> {
        let line = "See \u{03b1} <see cref=\"\u{03b2}\u{03b3}\"/> now.";
        let mut rows = vec![row(1, line)];
        read_csharp(&mut rows);
        assert_eq!(rows[0].text, "See \u{03b1} `\u{03b2}\u{03b3}` now.");
        assert_eq!(rows[0].columns.len(), rows[0].text.len());
        let beta_idx = rows[0].text.find('\u{03b2}').ok_or("missing beta")?;
        let src_beta_idx = line.find('\u{03b2}').ok_or("missing source beta")?;
        assert_eq!(rows[0].columns[beta_idx..beta_idx + 2], [Some(narrow(src_beta_idx)); 2]);
        Ok(())
    }

    #[test]
    fn marks_code_tag_with_trailing_text_as_code() {
        let mut rows = vec![row(1, "<code> var x = 1;"), row(2, "</code>")];
        read_csharp(&mut rows);
        assert_eq!(rows[0].role, Some(Role::Code));
        assert_eq!(rows[1].role, Some(Role::Markup));
    }

    fn block_doc(lines: &[&str]) -> String {
        block("/**", lines) + "void Fetch(string url) {}\n"
    }

    const FETCH_LINES: &[&str] = &[
        "<summary>",
        "Fetches a page, see <see cref=\"Page\"/> and <c>Get()</c>.",
        "</summary>",
        "<param name=\"url\">The URL of the page.</param>",
        "<returns>The page body.</returns>",
        "<exception cref=\"IOException\">Thrown if <paramref name=\"url\"/> fails.</exception>",
        "<remarks>",
        "<para>The first paragraph.</para>",
        "</remarks>",
        "<example>",
        "Use it like this:",
        "<code>",
        "var page = Fetch(url);",
        "</code>",
        "</example>",
        "<seealso cref=\"Other\"/>",
    ];

    const FETCH_DOC: &str = concat!(
        "/// <summary>\n/// Fetches a page, see <see cref=\"Page\"/> and <c>Get()</c>.\n/// </summary>\n",
        "/// <param name=\"url\">The URL of the page.</param>\n/// <returns>The page body.</returns>\n",
        "/// <exception cref=\"IOException\">Thrown if <paramref name=\"url\"/> fails.</exception>\n",
        "/// <remarks>\n/// <para>The first paragraph.</para>\n/// <para>\n/// The second paragraph.\n/// </para>\n",
        "/// </remarks>\n/// <example>\n/// Use it like this:\n/// <code>\n/// var page = Fetch(url);\n",
        "/// Console.WriteLine(page);\n",
        "/// </code>\n/// </example>\n/// <seealso cref=\"Other\"/>\nvoid Fetch(string url) {}\n"
    );

    #[test]
    fn block_tags_are_markup_descriptions_are_prose_and_code_is_code() -> TestResult {
        let text = block_doc(FETCH_LINES);
        assert_eq!(
            prose_of("a.cs", &text, &Tags::default())?,
            [
                "Fetches a page, see `Page` and `Get()`.",
                "The URL of the page.",
                "The page body.",
                "Thrown if `url` fails.",
                "The first paragraph.",
                "Use it like this:",
            ]
        );
        assert_eq!(reasons_of("a.cs", &text, &Tags::default())?.get(&14), Some(&NotProseReason::Code));
        assert_eq!(reasons_of("a.cs", &text, &Tags::default())?.get(&15), Some(&NotProseReason::Markup));
        Ok(())
    }

    #[test]
    fn tags_are_markup_descriptions_are_prose_and_code_is_code() -> TestResult {
        let classified = read("a.cs", FETCH_DOC, &Tags::default())?;
        let segments: Vec<String> = classified.segments.iter().map(Segment::text).collect();
        assert_eq!(
            segments,
            [
                "Fetches a page, see `Page` and `Get()`.",
                "The URL of the page.",
                "The page body.",
                "Thrown if `url` fails.",
                "The first paragraph.",
                "The second paragraph.",
                "Use it like this:",
            ]
        );
        for number in [18, 19, 20] {
            assert!(classified.not_prose.contains_key(&number), "line {number}");
        }
        Ok(())
    }

    #[test]
    fn the_text_may_follow_the_opening_on_its_line_in_a_block_comment() -> TestResult {
        let one = "/** <summary>Does a thing.</summary> */\nvoid F() {}\n";
        assert_eq!(prose_of("a.cs", one, &Tags::default())?, ["Does a thing."]);
        let two = "/** <summary>Does a thing,\n * and more.</summary>\n */\nvoid F() {}\n";
        assert_eq!(prose_of("a.cs", two, &Tags::default())?, ["Does a thing,\nand more."]);
        Ok(())
    }

    #[test]
    fn the_indent_of_a_line_means_nothing_in_a_block_comment() -> TestResult {
        let text = block("/**", &["<summary>", "    Does a thing.", "</summary>"]) + "void F() {}\n";
        assert_eq!(prose_of("a.cs", &text, &Tags::default())?, ["Does a thing."]);
        Ok(())
    }

    #[test]
    fn a_block_comment_that_is_no_doc_comment_is_a_comment() -> TestResult {
        let text = "/* <summary>Does a thing.</summary> */\nvoid F() {}\n";
        assert_eq!(prose_of("a.cs", text, &Tags::default())?, ["<summary>Does a thing.</summary>"]);
        Ok(())
    }

    #[test]
    fn the_indent_of_a_line_means_nothing() -> TestResult {
        let text =
            "/// <summary>\n/// \t<c>true</c> if it is found; otherwise, <c>false</c>.\n/// </summary>\nbool F() {}\n";
        assert_eq!(prose_of("a.cs", text, &Tags::default())?, ["`true` if it is found; otherwise, `false`."]);
        Ok(())
    }

    /// Reads `lines` and returns the role and the text of each row.
    fn rows_of(lines: &[&str]) -> Vec<(Option<Role>, String)> {
        let mut rows: Vec<Row> = lines.iter().enumerate().map(|(index, line)| row(index + 1, line)).collect();
        read_csharp(&mut rows);
        rows.into_iter().map(|row| (row.role, row.text)).collect()
    }

    const PROSE: Option<Role> = Some(Role::Prose);
    const MARKUP: Option<Role> = Some(Role::Markup);
    const CODE: Option<Role> = Some(Role::Code);

    #[test]
    fn an_entity_is_the_character_that_it_stands_for() {
        // `ScanXmlEntity` in `Lexer.cs` reads `lt`, `gt`, `amp`, `apos`, `quot` and the character references.
        let got = rows_of(&["Q&amp;A, List&lt;T&gt;, &#65;&#x42;, &quot;x&apos;, &copy; and &amp"]);
        assert_eq!(got[0].1, "Q&A, List<T>, AB, \"x', &copy; and &amp");
    }

    #[test]
    fn an_entity_keeps_the_source_column_of_its_ampersand() {
        let mut rows = vec![row(1, "a &lt; b")];
        read_csharp(&mut rows);
        assert_eq!(rows[0].text, "a < b");
        assert_eq!(
            rows[0].columns,
            places_of("a &lt; b", 0)
                .iter()
                .enumerate()
                .filter(|(i, _)| ![3, 4, 5].contains(i))
                .map(|(_, c)| *c)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_cdata_section_is_literal_text_and_its_delimiters_are_markup() {
        // `ParseXmlCDataSection` reads the text up to `]]>`, and `ScanXmlText` reads no tag and no entity there.
        let got =
            rows_of(&["<code>", "<![CDATA[", "if (a < b && c) {}", "]]>", "</code>", "Say <![CDATA[a < b]]> now."]);
        assert_eq!(got[0].0, MARKUP);
        assert_eq!(got[1].0, MARKUP);
        assert_eq!(got[2].0, CODE);
        assert_eq!(got[3].0, MARKUP);
        assert_eq!(got[4].0, MARKUP);
        assert_eq!(got[5].1, "Say a < b now.");
    }

    #[test]
    fn an_xml_comment_and_a_processing_instruction_are_markup() {
        // `ParseXmlComment` reads up to `-->`, and `ParseXmlProcessingInstruction` reads up to `?>`.
        let got = rows_of(&["<!-- a note", "that spans rows -->Text after.", "<?pi data", "more ?>", "<!-- one -->"]);
        assert_eq!(got[0].0, MARKUP);
        assert_eq!(got[1], (None, "Text after.".to_string()));
        assert_eq!(got[2].0, MARKUP);
        assert_eq!(got[3].0, MARKUP);
        assert_eq!(got[4].0, MARKUP);
    }

    #[test]
    fn a_tag_may_span_rows_and_its_attribute_value_may_hold_a_greater_than_sign() {
        // `ParseXmlElement` and `ParseXmlAttributes` lex a tag in the mode where a line break is trivia.
        // `ScanXmlAttributeText` ends a value only at its quote.
        let got =
            rows_of(&["<param", "  name=\"url\"", "  title='a > b'>The URL.</param>", "<a title=\"x > y\">link</a>"]);
        assert_eq!(got[0].0, MARKUP);
        assert_eq!(got[1].0, MARKUP);
        assert_eq!(got[2].1, "The URL.");
        assert_eq!(got[3].1, "link");
    }

    #[test]
    fn a_reference_shows_the_name_that_its_attribute_holds() {
        let got = rows_of(&["See <see cref=\"List{T}\"/> and <paramref name='x'/> and <see langword=\"null\"/>."]);
        assert_eq!(got[0].1, "See `List{T}` and `x` and `null`.");
    }

    #[test]
    fn a_cref_value_ends_at_a_less_than_sign_and_a_verbatim_one_does_not() {
        // `ScanXmlCrefToken` in `Lexer.cs` reports an error at a `<` in a `cref` value, and the value ends before it.
        // So `<T>` is a tag, and the quote after it is text.
        // `IsVerbatimCref` in `DocumentationCommentParser.cs` reads a value such as `T:Name` as text up to its quote.
        let got = rows_of(&["See <see cref=\"List<T>\"/> end.", "See <see cref=\"T:A<b\"/> end."]);
        assert_eq!(got[0].1, "See \"/> end.");
        assert_eq!(got[1].1, "See `T:A<b` end.");
    }

    #[test]
    fn a_reference_with_content_keeps_its_content() {
        let got = rows_of(&["See <see cref=\"Page\">the page</see> or <see href=\"u\">a link</see>."]);
        assert_eq!(got[0].1, "See the page or a link.");
    }

    #[test]
    fn element_names_ignore_case() {
        // `DocumentationCommentXmlNames.ElementEquals` compares with `OrdinalIgnoreCase` for C#.
        let got = rows_of(&["<SUMMARY>", "Use <C>x</C>.", "</Summary>", "<Code>", "x = 1;", "</CODE>"]);
        assert_eq!(got[1].1, "Use `x`.");
        assert_eq!(got[4].0, CODE);
    }

    #[test]
    fn an_end_tag_closes_the_innermost_element_whatever_its_name_is() {
        // `ParseXmlElement` ends its content at `</` and takes the end tag as the one of the open element.
        // `MatchingXmlNames` only reports a mismatch.
        // A generic type in code opens an element `int`, so the first `</code>` closes `int`.
        // The code continues to the second `</code>`.
        let got = rows_of(&["<code>", "List<int> a;", "</code>", "still code", "</code>", "prose"]);
        assert_eq!(got[1].0, CODE);
        assert_eq!(got[3].0, CODE);
        assert_eq!(got[5], (None, "prose".to_string()));
    }

    #[test]
    fn the_text_after_an_end_tag_outside_any_element_is_text() {
        // `ParseRemainder` reads the rest of the comment as text after a `</` that closes nothing.
        let got = rows_of(&["<summary>One.</summary>", "</oops> and <b>the rest</b>."]);
        assert_eq!(got[1], (None, "</oops> and <b>the rest</b>.".to_string()));
    }

    #[test]
    fn a_bare_less_than_sign_starts_a_tag_that_runs_to_the_next_node() {
        // `ParseXmlElement` takes the `<` as a start tag.
        // `SkipBadTokens` skips every token up to a `>`, a `<` or the end of the comment.
        // So the rest of the row is the tag.
        let got = rows_of(&["if a < b then", "text <b>bold</b>."]);
        assert_eq!(got[0].1, "if a ");
        assert_eq!(got[1].1, "bold.");
    }

    #[test]
    fn a_quote_that_is_never_closed_takes_the_rest_of_the_comment() {
        // `ScanXmlAttributeText` ends at the quote or at the end of the comment.
        let got = rows_of(&["<a title=\"X>", "More text.", "</a>"]);
        assert_eq!(got[0].0, MARKUP);
        assert_eq!(got[1].0, MARKUP);
        assert_eq!(got[2].0, MARKUP);
    }

    #[test]
    fn a_block_tag_that_starts_a_row_starts_the_prose_of_it() {
        let got = rows_of(&["<summary>One.", "</summary> Two.", "<para>Three.", "Four.</para>", "<c>x</c> five."]);
        assert_eq!(got[0], (PROSE, "One.".to_string()));
        assert_eq!(got[1], (PROSE, "Two.".to_string()));
        assert_eq!(got[2], (PROSE, "Three.".to_string()));
        assert_eq!(got[3], (None, "Four.".to_string()));
        assert_eq!(got[4], (None, "`x` five.".to_string()));
    }

    #[test]
    fn code_inside_a_row_of_prose_is_inline_code() {
        let got = rows_of(&["Use <code>x = 1;</code> or <c>  y </c> here.", "<code>solo</code>"]);
        assert_eq!(got[0].1, "Use `x = 1;` or   `y`  here.");
        assert_eq!(got[1].0, CODE);
    }

    #[test]
    fn inline_code_across_rows_is_inline_code_on_each_row() {
        let got = rows_of(&["Call <c>first(", "second)</c> now."]);
        assert_eq!(got[0].1, "Call `first(`");
        assert_eq!(got[1].1, "`second)` now.");
    }

    #[test]
    fn a_tag_with_a_prefix_or_odd_spaces_is_a_tag() {
        let got = rows_of(&["<  summary  >Text.</ summary >", "<x:y a:b='1'>Z.</x:y>"]);
        assert_eq!(got[0].1, "Text.");
        assert_eq!(got[1].1, "Z.");
    }

    #[test]
    fn once_a_tag_holds_a_token_that_is_no_attribute_it_skips_to_its_end() {
        // `ParseXmlAttributes` calls `SkipBadTokens` for a token that is no name.
        // Its loop skips names and quotes up to a `>`, a `/>`, a `<` or the end of the comment, so it reads no value.
        let got = rows_of(&["<* a='x> t1", "t2 'q' <b>z</b>"]);
        assert_eq!(got[0].1, "t1");
        assert_eq!(got[1].1, "t2 'q' z");
    }

    #[test]
    fn the_dashes_of_a_comment_end_are_read_in_pairs() {
        // `ScanXmlCommentTextToken` reads `--` as one token.
        // The `--` that ends `--->` is the second pair, the first `-` is text, and `<!--->` ends no comment.
        let got = rows_of(&["<!-- a --->after", "<!--->", "still comment -->done"]);
        assert_eq!(got[0].0, MARKUP);
        assert_eq!(got[1].0, MARKUP);
        assert_eq!(got[2].1, "done");
    }

    #[test]
    fn a_cdata_end_in_the_remainder_is_markup() {
        // `ScanXmlCDataSectionTextToken` makes `]]>` a token, and `ParseRemainder` reads the remainder in that mode.
        let got = rows_of(&["</x> a ]]> b"]);
        assert_eq!(got[0].1, "</x> a  b");
    }
}
