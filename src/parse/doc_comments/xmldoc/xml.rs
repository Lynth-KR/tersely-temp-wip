// SPDX-License-Identifier: MIT
//! This module checks that the text of a doc comment is well-formed XML, and parses it with `roxmltree`.
//!
//! A comment can contain several elements at its top level, so `Fragment::new` wraps the text in one root element.
//! The author never sees that element.
//! The compiler drops a comment whose XML is not well-formed (CS1570, as a run of `csc` 4.8 shows).
//! So the parser recovers nothing.
//! The first error produces the finding.
//!
//! The only references that XML defines are the five names `lt`, `gt`, `amp`, `apos` and `quot`, and the numeric
//! references.
//! `roxmltree` 0.21.2 knows exactly those, so another name, such as `&nbsp;`, is an error, as it is for `csc` 4.8.
//!
//! `roxmltree` accepts a processing instruction that XML 1.0 rejects.
//! One has the target `xml` in a case other than `<?xml `, which `PITarget` excludes in any case.
//! Another has data that no blank separates from its target.
//! `invalid_instruction` reports both.
//!
//! `csc` 4.8 reads the XML with the lexer of Roslyn, and then with `XmlReader` of System.Xml.
//! The second step is `ParseAndGetException` in `DocumentationCommentCompiler.cs`.
//! The reader retains `roxmltree` 0.21.2, and these inputs produce a different result than for `csc` 4.8.
//! The version of `csc` is that of .NET SDK 8.0.100.
//!
//! - One such input is an element name that is valid for XML 1.0 fifth edition and invalid for the fourth edition.
//!   `Lexer.cs` uses the tables of the fourth edition (`IsXmlNameStartChar`, `XmlCharType.IsStartNCNameCharXml4e`).
//!   `csc` 4.8 drops the comment (CS1570) for a name with `U+2070`, `U+200C`, `U+203F` or a code point past `U+FFFF`.
//!   Examples are `<⁰a/>`, `<a⁰/>`, `<𐀀a/>` and `<😀/>`.
//!   It drops the comment for a name that starts with a colon too (`<:a/>`).
//!   The reader finds no fault.
//! - Another such input is a numeric reference to a number that is not a Unicode scalar value.
//!   `csc` 4.8 drops the comment, and `roxmltree` 0.21.2 reads each such number as `U+FFFD` (`tokenizer.rs`).
//! - The reader and `csc` 4.8 also differ on the namespace rules of `XmlReader`.
//!   `csc` 4.8 drops the comment for `<a xmlns:x=""/>`, `<a xmlns:p=""/>` and `<a xmlns:xmlns="u"/>`.
//!   It drops the comment for a processing instruction with a colon in its target too (`<?p:i data?>`, `<?x:ml d?>`).
//!   The reader finds no fault.
//! - The reader and `csc` 4.8 also differ on the prefixes `xml` and `xmlns` on an element.
//!   `csc` 4.8 accepts `<xml:a/>` and `<xmlns:a/>`, and the reader reports a fault.

use roxmltree::{Document, Error, ParsingOptions, TextPos};

use crate::parse::nesting::MAX_LEVELS;

/// This constant contains the name of the element that wraps the text, which no author writes.
const WRAPPER_NAME: &str = "x-tersely-wrapper";
const WRAPPER_OPEN: &str = "<x-tersely-wrapper>";
const WRAPPER_CLOSE: &str = "</x-tersely-wrapper>";

/// This struct is the first fault of a fragment that is not well-formed.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Fault {
    /// This is the byte offset in the text of the comment where the fault is.
    pub(super) offset: usize,
    pub(super) message: String,
}

/// This struct pairs a byte offset inside the wrapped XML text with a fault description before `parse` appends the
/// compiler-drop suffix.
struct ParseFault {
    wrapped_offset: usize,
    message: String,
}

/// This struct is the text of a comment as the parser reads it, which is the text inside the wrapper.
pub(super) struct Fragment {
    wrapped_text: String,
    /// This is the byte length of the text of the comment.
    source_len: usize,
}

impl Fragment {
    /// Wraps `text` in the root element.
    pub(super) fn new(text: &str) -> Self {
        let mut wrapped_text = String::with_capacity(text.len() + WRAPPER_OPEN.len() + WRAPPER_CLOSE.len());
        wrapped_text.push_str(WRAPPER_OPEN);
        wrapped_text.push_str(text);
        wrapped_text.push_str(WRAPPER_CLOSE);
        Self { wrapped_text, source_len: text.len() }
    }

    /// Returns the byte offset in the text of the comment for `wrapped_offset` in the text that the parser read.
    /// An offset in the wrapper clamps to the start or the end of the text.
    pub(super) fn source_offset(&self, wrapped_offset: usize) -> usize {
        wrapped_offset.saturating_sub(WRAPPER_OPEN.len()).min(self.source_len)
    }

    /// Parses the text, and returns its first fault when it is not well-formed.
    /// The nodes of the tree contain offsets in the text that the parser read, and `source_offset` maps them.
    pub(super) fn parse(&self) -> Result<Document<'_>, Fault> {
        let instruction_fault = invalid_instruction(&self.wrapped_text);
        let options = ParsingOptions { allow_dtd: false, ..ParsingOptions::default() };
        let fault = match (Document::parse_with_options(&self.wrapped_text, options), instruction_fault) {
            (Ok(document), None) => return Ok(document),
            (Ok(_), Some(instruction)) => instruction,
            (Err(err), instruction) => {
                let offset = self.error_offset(&err);
                let message = match (&err, character_reference(&self.wrapped_text[offset..])) {
                    (Error::MalformedEntityReference(_), Some(reference)) => {
                        format!("`{reference}` is a reference to a character that XML does not allow: remove it")
                    }
                    _ => describe(&err),
                };
                let parser_fault = ParseFault { wrapped_offset: offset, message };
                match instruction {
                    Some(instruction) if instruction.wrapped_offset <= parser_fault.wrapped_offset => instruction,
                    _ => parser_fault,
                }
            }
        };
        let message =
            format!("{}, so the compiler drops the whole comment from its documentation: fix the XML", fault.message);
        Err(Fault { offset: self.source_offset(fault.wrapped_offset), message })
    }

    /// Returns the offset in the text that the parser read where `error` is.
    /// An error that has no place, such as a comment that never ends, is at the end of the text.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the enum belongs to the pinned roxmltree, so a new variant arrives only with a deliberate update"
    )]
    fn error_offset(&self, error: &Error) -> usize {
        let end = self.wrapped_text.len() - WRAPPER_CLOSE.len();
        match error {
            Error::NoRootNode
            | Error::UnclosedRootNode
            | Error::UnexpectedEndOfStream
            | Error::DtdDetected
            | Error::NodesLimitReached
            | Error::AttributesLimitReached
            | Error::NamespacesLimitReached => end,
            _ => offset_of(&self.wrapped_text, error.pos()),
        }
    }

    /// Returns the byte offset of the start tag of the first element of `document` that nests deeper than `MAX_LEVELS`.
    /// The walk maintains its own stack and stops at that element.
    /// So a comment of any depth costs no more than its size.
    pub(super) fn nesting_overflow_offset(&self, document: &Document<'_>) -> Option<usize> {
        let mut stack: Vec<(roxmltree::Node<'_, '_>, usize)> = document
            .root_element()
            .children()
            .filter(roxmltree::Node::is_element)
            .map(|node| (node, 1))
            .rev()
            .collect();
        while let Some((node, level)) = stack.pop() {
            if level > MAX_LEVELS {
                return Some(self.source_offset(node.range().start));
            }
            stack.extend(node.children().filter(roxmltree::Node::is_element).map(|child| (child, level + 1)).rev());
        }
        None
    }

    pub(super) fn wrapped_text(&self) -> &str {
        &self.wrapped_text
    }
}

/// Returns the byte offset in `text` of `pos`, a row and a column that count characters, as `roxmltree` counts them.
fn offset_of(text: &str, pos: TextPos) -> usize {
    let mut start = 0;
    for _ in 1..pos.row {
        match text[start..].find('\n') {
            Some(newline_offset) => start += newline_offset + 1,
            None => return text.len(),
        }
    }
    let mut offset = start;
    for _ in 1..pos.col {
        match text[offset..].chars().next() {
            Some(ch) if ch != '\n' => offset += ch.len_utf8(),
            _ => break,
        }
    }
    offset
}

/// Returns the numeric reference, such as `&#1;`, that starts `text`, when it has digits and ends in `;`.
/// `roxmltree` reports such a reference as malformed when its code point is not a character of XML.
/// So the message must say that, and not that the `&` starts no reference.
fn character_reference(text: &str) -> Option<&str> {
    let rest = text.strip_prefix("&#")?;
    let (digits, radix) = rest.strip_prefix('x').map_or((rest, 10), |hex_digits| (hex_digits, 16));
    let end = digits.find(|ch: char| !ch.is_digit(radix)).filter(|&end| end > 0)?;
    digits[end..].starts_with(';').then(|| &text[..=text.len() - digits.len() + end])
}

/// Describes `error` for the author, without the position that `roxmltree` writes in the wrapped text.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the enum belongs to the pinned roxmltree, so a new variant arrives only with a deliberate update"
)]
fn describe(error: &Error) -> String {
    match error {
        Error::UnexpectedCloseTag(expected, actual, _) if actual == WRAPPER_NAME => {
            format!("the element `{expected}` has no end tag")
        }
        Error::UnexpectedCloseTag(expected, actual, _) if expected == WRAPPER_NAME => {
            format!("the end tag `</{actual}>` has no start tag")
        }
        Error::UnexpectedCloseTag(expected, actual, _) => {
            format!("the end tag `</{actual}>` does not match the start tag `<{expected}>`")
        }
        Error::UnknownEntityReference(name, _) => {
            format!(
                "`&{name};` is not a reference of XML, which names only `&lt;`, `&gt;`, `&amp;`, `&apos;` and `&quot;`"
            )
        }
        Error::MalformedEntityReference(_) => "a `&` starts no reference: write `&amp;` for the character".to_string(),
        Error::InvalidAttributeValue(_) => {
            "an attribute value contains a `<`: write `&lt;` for the character".to_string()
        }
        Error::DuplicatedAttribute(name, _) => format!("the attribute `{name}` appears twice in one tag"),
        Error::UnknownNamespace(prefix, _) => format!("the prefix `{prefix}` is not declared"),
        Error::InvalidName(_) => "a name of XML is invalid here: write `&lt;` for a `<` that starts no tag".to_string(),
        Error::NonXmlChar(ch, _) => format!("the character U+{:04X} is not a character of XML", u32::from(*ch)),
        Error::InvalidChar(expected, actual, _) => {
            format!("expected `{}`, found `{}`", char::from(*expected), char::from(*actual))
        }
        Error::InvalidChar2(expected, actual, _) => format!("expected {expected}, found `{}`", char::from(*actual)),
        Error::InvalidString("-->", _) => "the XML comment is not closed: expected `-->`".to_string(),
        Error::InvalidString("]]>", _) => "the CDATA section is not closed: expected `]]>`".to_string(),
        Error::InvalidString("?>", _) => "the processing instruction is not closed: expected `?>`".to_string(),
        Error::InvalidString(expected, _) => format!("expected `{expected}`"),
        Error::InvalidComment(_) => "a comment of XML contains `--` or ends with `-`".to_string(),
        Error::InvalidCharacterData(_) => "`]]>` ends no CDATA section here: write `]]&gt;`".to_string(),
        Error::UnknownToken(_) => {
            "a `<` starts no tag, comment, CDATA section or instruction: write `&lt;` for the character".to_string()
        }
        Error::UnexpectedEndOfStream | Error::UnclosedRootNode => {
            "the comment ends inside an XML construct that is not closed".to_string()
        }
        Error::UnexpectedDeclaration(_) => "an XML declaration has no place in a doc comment".to_string(),
        Error::DtdDetected => "a doc comment does not accept a DOCTYPE".to_string(),
        Error::DuplicatedNamespace(prefix, _) => format!("the namespace `{prefix}` is declared twice in one tag"),
        Error::InvalidElementNamePrefix(_)
        | Error::InvalidXmlPrefixUri(_)
        | Error::UnexpectedXmlUri(_)
        | Error::UnexpectedXmlnsUri(_) => "a reserved namespace prefix or URI is misused".to_string(),
        _ => "the text is not well-formed XML".to_string(),
    }
}

/// Returns the first processing instruction of `text` that XML 1.0 rejects, with its offset.
/// A scan over the literal parts, which are comments, CDATA sections and instructions, finds the instructions.
/// The scan is needed because the text of a comment or of a CDATA section can contain `<?`.
fn invalid_instruction(text: &str) -> Option<ParseFault> {
    let mut cursor = WRAPPER_OPEN.len();
    let end = text.len() - WRAPPER_CLOSE.len();
    while cursor < end {
        let start = cursor + text[cursor..end].find('<')?;
        let rest = &text[start..end];
        if let Some(comment) = rest.strip_prefix("<!--") {
            // The search starts after the comment opener, because `<!-->` contains no `-->`: its `-->` overlaps `<!--`.
            cursor = start + 4 + comment.find("-->").map_or(comment.len(), |close_offset| close_offset + 3);
        } else if let Some(section) = rest.strip_prefix("<![CDATA[") {
            cursor = start + 9 + section.find("]]>").map_or(section.len(), |close_offset| close_offset + 3);
        } else if let Some(instruction) = rest.strip_prefix("<?") {
            let target_len = name_length(instruction);
            let after_target = &instruction[target_len..];
            if instruction[..target_len].eq_ignore_ascii_case("xml") {
                return Some(ParseFault {
                    wrapped_offset: start + 2,
                    message: "`xml` is not a valid target of a processing instruction: XML reserves it".to_string(),
                });
            }
            // `roxmltree` reports an instruction that the text ends inside, as one that never closes.
            if target_len > 0
                && !after_target.is_empty()
                && !after_target.starts_with("?>")
                && !after_target.starts_with([' ', '\t', '\r', '\n'])
            {
                return Some(ParseFault {
                    wrapped_offset: start + 2 + target_len,
                    message: "a processing instruction needs a blank after its target".to_string(),
                });
            }
            cursor = start + 2 + instruction.find("?>").map_or(instruction.len(), |close_offset| close_offset + 2);
        } else {
            cursor = start + 1;
        }
    }
    None
}

/// Returns the length of the name that opens `text`, by the productions `NameStartChar` and `NameChar` of XML 1.0.
fn name_length(text: &str) -> usize {
    let mut length = 0;
    for (offset, ch) in text.char_indices() {
        if !(offset == 0 && is_name_start(ch) || offset > 0 && is_name_char(ch)) {
            break;
        }
        length = offset + ch.len_utf8();
    }
    length
}

fn is_name_start(ch: char) -> bool {
    matches!(ch, ':' | 'A'..='Z' | '_' | 'a'..='z' | '\u{c0}'..='\u{d6}' | '\u{d8}'..='\u{f6}' | '\u{f8}'..='\u{2ff}'
        | '\u{370}'..='\u{37d}' | '\u{37f}'..='\u{1fff}' | '\u{200c}'..='\u{200d}' | '\u{2070}'..='\u{218f}'
        | '\u{2c00}'..='\u{2fef}' | '\u{3001}'..='\u{d7ff}' | '\u{f900}'..='\u{fdcf}' | '\u{fdf0}'..='\u{fffd}'
        | '\u{10000}'..='\u{effff}')
}

fn is_name_char(ch: char) -> bool {
    is_name_start(ch)
        || matches!(ch, '-' | '.' | '0'..='9' | '\u{b7}' | '\u{300}'..='\u{36f}' | '\u{203f}'..='\u{2040}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wrapper_maps_back_to_the_ends_of_the_text() {
        let text = "a &amp; b";
        let fragment = Fragment::new(text);
        assert_eq!(fragment.wrapped_text(), "<x-tersely-wrapper>a &amp; b</x-tersely-wrapper>");
        let wrapped_text = fragment.wrapped_text();
        for (needle, expected_offset) in [("a", 0), ("&amp;", 2), (" b", 7)] {
            assert_eq!(fragment.source_offset(wrapped_text.find(needle).unwrap_or(0)), expected_offset, "{needle}");
        }
        assert_eq!(fragment.source_offset(0), 0);
        assert_eq!(fragment.source_offset(wrapped_text.len()), text.len());
    }

    #[test]
    fn the_first_fault_is_at_its_offset_in_the_text_of_the_comment() {
        let cases = [
            ("&lt;&gt; <a>", "the element `a` has no end tag", 12),
            ("&#65;&#x42;<a b=\"1\" b=\"2\"/>", "the attribute `b` appears twice", 20),
            ("text < x", "a name of XML", 6),
            // An error that has a place in no line is at the end of the text.
            ("<a> <!-- never", "the XML comment is not closed", 14),
            ("<?p never", "the processing instruction is not closed", 9),
        ];
        for (text, message, offset) in cases {
            let fragment = Fragment::new(text);
            let fault = fragment.parse().err();
            assert_eq!(fault.as_ref().map(|fault| fault.offset), Some(offset), "{text:?}");
            assert!(fault.is_some_and(|fault| fault.message.contains(message)), "{text:?}");
        }
    }

    #[test]
    fn only_the_five_names_of_xml_are_references() {
        assert!(Fragment::new("<a b=\"&lt;&gt;&amp;&apos;&quot;\">&lt;&gt;&amp;&apos;&quot;</a>").parse().is_ok());
        // `csc` 4.8 rejects each of these with CS1570, in text and in an attribute value, and so does the reader.
        for text in ["<a>&nbsp;</a>", "<a>&copy;</a>", "<a>&AMP;</a>", "<a b=\"&nbsp;\">t</a>", "<a>&nosuch;</a>"] {
            let fault = Fragment::new(text).parse().err();
            assert!(fault.is_some_and(|fault| fault.message.contains("is not a reference of XML")), "{text}");
        }
    }

    #[test]
    fn a_namespace_that_the_comment_declares_is_no_error() {
        assert!(Fragment::new("<x:a xmlns:x=\"u\">t</x:a><b xmlns=\"d\"/>").parse().is_ok());
    }

    #[test]
    fn a_name_is_a_run_of_the_characters_of_xml() {
        assert_eq!(name_length("a-b.c:d1 rest"), 8);
        assert_eq!(name_length("1a"), 0);
        assert_eq!(name_length("\u{e9}t\u{e9}?>"), 5);
    }
}
