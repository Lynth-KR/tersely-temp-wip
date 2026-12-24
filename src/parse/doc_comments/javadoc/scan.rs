// SPDX-License-Identifier: MIT
//! This module finds the parts of a Javadoc comment and its inline tags, by the grammar of tags in the doc comment
//! spec.
//! It reads the text of a comment after its margin, and it skips the code of a Markdown comment.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use crate::parse::nesting::MAX_LEVELS;

/// Reports whether `byte` is a blank of a line.
pub(super) fn is_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\x0c')
}

/// Reports whether `ch` starts the name of a tag of javadoc 25.0.5.1.
/// A check of each code point produces the class of `Character.isUnicodeIdentifierStart(char)` of Java 25.
/// A `char` of Java cannot represent a code point beyond the Basic Multilingual Plane.
/// So such a code point starts no name.
/// The class is the letters, the letter numbers and the six characters of `Other_ID_Start`.
fn is_name_start(ch: char) -> bool {
    static START: LazyLock<Regex> =
        LazyLock::new(|| crate::compile_regex(r"^[\p{L}\p{Nl}\x{1885}\x{1886}\x{2118}\x{212E}\x{309B}\x{309C}]$"));
    // Handle ASCII directly to avoid UTF-8 encoding and regex matching for common input.
    if ch.is_ascii() {
        return ch.is_ascii_alphabetic();
    }
    u32::from(ch) <= 0xFFFF && START.is_match(ch.encode_utf8(&mut [0; 4]))
}

/// Reports whether `ch` continues the name of a tag of javadoc 25.0.5.1 after its first character.
/// A check of each code point produces the class of `Character.isUnicodeIdentifierPart(char)` of Java 25.
/// It adds the digits, the connecting punctuation such as `_`, the combining marks and the format characters.
/// It adds the control characters that a name ignores, and the characters of `Other_ID_Continue`.
/// Like `is_name_start`, it contains no code point beyond the Basic Multilingual Plane.
fn is_name_part(ch: char) -> bool {
    static PART: LazyLock<Regex> = LazyLock::new(|| {
        crate::compile_regex(
            r"^[\p{L}\p{Nl}\p{Mn}\p{Mc}\p{Nd}\p{Pc}\p{Cf}\x{0}-\x{8}\x{E}-\x{1B}\x{7F}-\x{9F}\x{B7}\x{387}\x{1369}-\x{1371}\x{19DA}\x{30FB}\x{FF65}\x{1885}\x{1886}\x{2118}\x{212E}\x{309B}\x{309C}]$",
        )
    });
    // Handle ASCII directly to avoid UTF-8 encoding and regex matching for common input.
    if ch.is_ascii() {
        return ch.is_ascii_alphanumeric() || ch == '_' || matches!(ch, '\0'..='\x08' | '\x0e'..='\x1b' | '\x7f');
    }
    u32::from(ch) <= 0xFFFF && PART.is_match(ch.encode_utf8(&mut [0; 4]))
}

/// Returns the end of the name of a tag that starts at the byte `start` of `text`, or `None` when no name starts there.
/// A name starts like a name of javadoc 25.0.5.1.
/// It continues with the characters of a name of javadoc 25.0.5.1 and with `.`, `-` and `:`.
/// The spec says only "identifier" and defines no character, so the runs of javadoc 25.0.5.1 decide.
/// They produce `@my.tag`, `@foo-bar`, `@a:b` and `@a\u{b7}` as one name each.
/// They produce `@a$b` as the name `a` and the text `$b`.
pub(super) fn name_end(text: &str, start: usize) -> Option<usize> {
    let rest = text.get(start..)?;
    if !is_name_start(rest.chars().next()?) {
        return None;
    }
    let length = rest.find(|ch: char| !(is_name_part(ch) || ".-:".contains(ch))).unwrap_or(rest.len());
    Some(start + length)
}

/// Reports whether `ch` is a letter or a decimal digit, the class of Unicode `Nd`.
/// A character such as `²` is numeric but not a digit, and javadoc 25.0.5.1 ends a value before it.
fn is_letter_or_digit(ch: char) -> bool {
    static DIGIT: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"^\p{Nd}$"));
    // Check ASCII digits first to avoid regex matching for ASCII characters.
    ch.is_alphabetic() || ch.is_ascii_digit() || (!ch.is_ascii() && DIGIT.is_match(ch.encode_utf8(&mut [0; 4])))
}

/// Reports whether the byte `offset` of `text` opens its line: only blanks precede it on the line.
pub(super) fn opens_line(text: &str, offset: usize) -> bool {
    text.as_bytes()[..offset].iter().rev().take_while(|&&byte| byte != b'\n').all(|&byte| is_blank(byte))
}

/// This enum is how `find_tag_close` reads the content of an inline tag, which decides the brace that closes the tag.
/// Runs of javadoc 25.0.5.1 show each case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TagBodyKind {
    /// The content is HTML or Markdown, as in the label of `{@link}`, in `{@summary}`, `{@return}` and `{@index}`.
    /// An HTML comment of a traditional comment and a code span of a Markdown comment hide a brace, and a tag nests.
    Text,
    /// The content is text as written, as in `{@code}`, `{@literal}`, an unknown tag and the content of `{@snippet}`.
    /// Only its braces count.
    Literal,
    /// The content is the attributes of `{@snippet}` up to their colon, and a quoted value hides a brace.
    Attributes,
}

fn tag_body_kind(name: &str) -> TagBodyKind {
    match name {
        "link" | "linkplain" | "summary" | "return" | "index" => TagBodyKind::Text,
        "snippet" => TagBodyKind::Attributes,
        _ => TagBodyKind::Literal,
    }
}

/// This struct is one level of the inline tags that the search for a closing brace is in.
struct TagLevel {
    body_kind: TagBodyKind,
    /// This is the count of open braces within the level, such as the `{` of `{@code {x}}`.
    open_brace_depth: usize,
    /// This is the quotation mark that opens the value of an attribute of a snippet, until its end.
    open_quote: Option<u8>,
}

/// This enum is the end of an inline tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TagClose {
    /// The tag closes at this brace.
    At(usize),
    /// No brace before the end of the text closes the tag.
    Missing,
    /// A tag inside nests past `MAX_LEVELS`, and it opens at this byte.
    NestingOverflow(usize),
}

/// This struct is an inline tag that opens at `{@` and a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct InlineTag {
    /// This is the byte offset of `{`.
    pub(super) start: usize,
    pub(super) name_range: Range<usize>,
    /// This is the byte offset of the closing brace, which an unclosed tag lacks.
    pub(super) close_offset: Option<usize>,
}

/// This enum is an item of a text that the reader extracts before it reads the HTML or the Markdown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ScanPiece {
    Tag(InlineTag),
    /// This is an HTML comment of a traditional comment, from `<!--` to its `-->`.
    Comment(Range<usize>),
}

/// This enum distinguishes traditional `/** */` comments from Markdown `///` comments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CommentSyntax {
    Traditional,
    Markdown,
}

/// This struct contains the top-level part ranges of a comment and the byte offset of any unclosed inline tag.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct CommentScan {
    pub(super) parts: Vec<Range<usize>>,
    pub(super) unclosed_tag_start: Option<usize>,
}

/// This struct is the text of a comment after its margin, with what hides a tag in it.
pub(super) struct Scanner<'a> {
    pub(super) text: &'a str,
    /// These are the code spans and the code blocks of a Markdown comment.
    pub(super) code_ranges: &'a [Range<usize>],
    /// This determines whether HTML comments hide tags, which applies only to traditional comments.
    pub(super) syntax: CommentSyntax,
}

impl Scanner<'_> {
    /// Returns the byte after the HTML comment that opens at the byte `start`, when it closes before the byte `end`.
    /// Javadoc 25.0.5.1 reads a comment of a traditional comment from `<!--` to the first `-->` after it.
    /// So `<!-->` and `--!>` end no comment, and a `<!--` with no `-->` is text.
    fn comment_end(&self, start: usize, end: usize) -> Option<usize> {
        if self.syntax != CommentSyntax::Traditional || !self.text[start..end].starts_with("<!--") {
            return None;
        }
        self.text[start + 4..end].find("-->").map(|offset| start + 4 + offset + 3)
    }

    /// Returns the name of the inline tag that opens at the byte `start`, before the byte `end`.
    /// `{@` with no valid tag-name start character after it opens no tag.
    fn tag_name_at(&self, start: usize, end: usize) -> Option<Range<usize>> {
        if !self.text[start..end].starts_with("{@") {
            return None;
        }
        name_end(&self.text[..end], start + 2).map(|name_end| start + 2..name_end)
    }

    /// Returns the end of the inline tag whose `{` is at `start` and whose name is `name_range`, before `end`.
    /// The section "Inline Tags" of the spec closes a tag at the brace that balances its opening brace.
    /// Javadoc 25.0.5.1 also allows an HTML comment, a code span or a quoted attribute to hide a brace, as
    /// `TagBodyKind` says.
    /// The search maintains a stack of levels, so a tag nests in another with no recursion.
    fn find_tag_close(&self, start: usize, name_range: Range<usize>, end: usize) -> TagClose {
        let bytes = self.text.as_bytes();
        let new_level = |range: Range<usize>| TagLevel {
            body_kind: tag_body_kind(&self.text[range]),
            open_brace_depth: 0,
            open_quote: None,
        };
        let mut levels = vec![new_level(name_range.clone())];
        let mut cursor = name_range.end;
        debug_assert_eq!(bytes[start], b'{', "a tag starts at its brace");
        while cursor < end {
            let Some(top) = levels.last_mut() else { break };
            let byte = bytes[cursor];
            let counts_braces = match top.body_kind {
                TagBodyKind::Attributes => match top.open_quote {
                    Some(quote) => {
                        if byte == quote {
                            top.open_quote = None;
                        }
                        false
                    }
                    None if matches!(byte, b'"' | b'\'') => {
                        top.open_quote = Some(byte);
                        false
                    }
                    None if byte == b':' => {
                        top.body_kind = TagBodyKind::Literal;
                        false
                    }
                    None => true,
                },
                TagBodyKind::Text if is_in_code(self.code_ranges, cursor) => false,
                TagBodyKind::Text => {
                    if byte == b'<'
                        && let Some(after) = self.comment_end(cursor, end)
                    {
                        cursor = after;
                        continue;
                    }
                    if byte == b'{'
                        && let Some(inner_name_range) = self.tag_name_at(cursor, end)
                    {
                        if levels.len() == MAX_LEVELS {
                            return TagClose::NestingOverflow(cursor);
                        }
                        cursor = inner_name_range.end;
                        levels.push(new_level(inner_name_range));
                        continue;
                    }
                    true
                }
                TagBodyKind::Literal => true,
            };
            if counts_braces {
                match byte {
                    b'{' => top.open_brace_depth += 1,
                    b'}' if top.open_brace_depth > 0 => top.open_brace_depth -= 1,
                    b'}' => {
                        levels.pop();
                        if levels.is_empty() {
                            return TagClose::At(cursor);
                        }
                    }
                    _ => {}
                }
            }
            cursor += 1;
        }
        TagClose::Missing
    }

    /// Returns the inline tags and the HTML comments of `range` that no other tag contains, in order.
    /// A tag with no balancing brace in `range` ends the list, because the text after its name hides the rest.
    /// No tag opens inside a range of `code_ranges`.
    pub(super) fn pieces(&self, range: Range<usize>) -> Vec<ScanPiece> {
        let mut pieces = Vec::new();
        let mut cursor = range.start;
        while cursor < range.end {
            let byte = self.text.as_bytes()[cursor];
            if byte == b'<'
                && let Some(after) = self.comment_end(cursor, range.end)
            {
                pieces.push(ScanPiece::Comment(cursor..after));
                cursor = after;
                continue;
            }
            if byte == b'{'
                && !is_in_code(self.code_ranges, cursor)
                && let Some(name_range) = self.tag_name_at(cursor, range.end)
            {
                // `parts` finds a level past the limit first, and then the reader reads no part.
                let close_offset = match self.find_tag_close(cursor, name_range.clone(), range.end) {
                    TagClose::At(close_offset) => Some(close_offset),
                    TagClose::Missing | TagClose::NestingOverflow(_) => None,
                };
                pieces.push(ScanPiece::Tag(InlineTag { start: cursor, name_range, close_offset }));
                match close_offset {
                    Some(close_offset) => cursor = close_offset + 1,
                    None => break,
                }
                continue;
            }
            cursor += self.text[cursor..].chars().next().map_or(1, char::len_utf8);
        }
        pieces
    }

    /// Returns the parts of the text: the main description, and then one part for each block tag, as byte ranges.
    /// A block tag starts at an `@` and a name that open a line, as the section "Block Tags" of the spec says.
    /// A line that starts inside an inline tag starts no tag, as the section "Inline Tags" says.
    /// A line that starts inside a range of `code_ranges` starts no tag, as JEP 467 says for Markdown.
    /// A line inside an HTML comment of a traditional comment starts no tag, as javadoc 25.0.5.1 shows.
    /// A tag starts inside `<pre>` too, and javadoc 25.0.5.1 shows such a `@since` as a tag.
    /// An inline tag with no balancing brace hides the rest of the comment, so no tag starts after it.
    /// Javadoc 25.0.5.1 shows that rest as text in the part where the tag opens.
    /// `unclosed_tag_start` records the `{` of that inline tag.
    /// For an inline tag that nests past `MAX_LEVELS`, `parts` returns the byte of its `{` as the error.
    pub(super) fn parts(&self) -> Result<CommentScan, usize> {
        let text = self.text;
        let mut part_starts = vec![0];
        let mut unclosed_tag_start = None;
        let mut cursor = 0;
        while cursor < text.len() {
            let byte = text.as_bytes()[cursor];
            if is_in_code(self.code_ranges, cursor) {
                cursor += text[cursor..].chars().next().map_or(1, char::len_utf8);
                continue;
            }
            if byte == b'<'
                && let Some(after) = self.comment_end(cursor, text.len())
            {
                cursor = after;
                continue;
            }
            if byte == b'{'
                && let Some(name_range) = self.tag_name_at(cursor, text.len())
            {
                match self.find_tag_close(cursor, name_range, text.len()) {
                    TagClose::At(close_offset) => cursor = close_offset + 1,
                    TagClose::Missing => {
                        unclosed_tag_start = Some(cursor);
                        break;
                    }
                    TagClose::NestingOverflow(overflow_offset) => return Err(overflow_offset),
                }
                continue;
            }
            if byte == b'@' && name_end(text, cursor + 1).is_some() && opens_line(text, cursor) {
                part_starts.push(cursor);
            }
            cursor += text[cursor..].chars().next().map_or(1, char::len_utf8);
        }
        let mut part_ends: Vec<usize> = part_starts[1..].to_vec();
        part_ends.push(text.len());
        let parts = part_starts.into_iter().zip(part_ends).map(|(start, end)| start..end).collect();
        Ok(CommentScan { parts, unclosed_tag_start })
    }
}

pub(super) fn is_in_code(code_ranges: &[Range<usize>], offset: usize) -> bool {
    code_ranges.iter().any(|range| range.contains(&offset))
}

/// Returns the end of the Java identifier at the byte `start` of `text`, or `None` when none starts there.
/// An identifier starts with a letter, `_` or `$` and continues with letters, digits, `_` and `$`.
pub(super) fn identifier_end(text: &str, start: usize) -> Option<usize> {
    let rest = text.get(start..)?;
    let first = rest.chars().next()?;
    if !(first.is_alphabetic() || first == '_' || first == '$') {
        return None;
    }
    let length = rest.find(|ch: char| !(is_letter_or_digit(ch) || ch == '_' || ch == '$')).unwrap_or(rest.len());
    Some(start + length)
}

/// Returns the end of the qualified name at the byte `start` of `text`: identifiers that `.` joins.
pub(super) fn qualified_end(text: &str, start: usize) -> Option<usize> {
    let mut end = identifier_end(text, start)?;
    while text[end..].starts_with('.')
        && let Some(next_end) = identifier_end(text, end + 1)
    {
        end = next_end;
    }
    Some(end)
}

/// Returns the first byte from `start` that is neither a blank nor a line feed, before `end`.
pub(super) fn skip_blanks(text: &str, start: usize, end: usize) -> usize {
    let bytes = text.as_bytes();
    let mut cursor = start;
    while cursor < end && (is_blank(bytes[cursor]) || bytes[cursor] == b'\n') {
        cursor += 1;
    }
    cursor
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_accepts_the_characters_of_a_java_identifier_and_three_marks() {
        // javadoc 25.0.5.1 reads `@my.tag-x_y:z` as one name and ends the name before `$`.
        assert_eq!(name_end("@my.tag-x_y:z$1 rest", 1), Some(13));
        assert_eq!(name_end("@1x", 1), None);
        assert_eq!(name_end("@ x", 1), None);
        assert_eq!(name_end("@caf\u{e9} x", 1), Some(6));
        // The name continues through `\u{b7}`, a combining mark, `\u{200d}` and an Arabic-Indic digit.
        let name = "a\u{b7}\u{301}\u{200d}\u{660}b";
        assert_eq!(name_end(&format!("@{name} x"), 1), Some(1 + name.len()));
        // The name ends before `\u{2019}`, `\u{b2}`, `$` and a code point beyond the Basic Multilingual Plane.
        for end in ["\u{2019}", "\u{b2}", "$", "\u{1d49c}", "#", "/", "(", ","] {
            assert_eq!(name_end(&format!("@ab{end}c"), 1), Some(3), "{end}");
        }
        // A name starts with a letter, a letter number or an `Other_ID_Start`, and with no `_`, `$`, `\u{b7}` or digit.
        for start in ["\u{2167}", "\u{2118}", "\u{e9}"] {
            assert_eq!(name_end(&format!("@{start}x"), 1), Some(1 + start.len() + 1), "{start}");
        }
        for start in ["_", "$", "\u{b7}", "\u{660}", "-", ".", ":", "\u{1d49c}"] {
            assert_eq!(name_end(&format!("@{start}x"), 1), None, "{start}");
        }
    }

    fn scan_parts(text: &str, code_ranges: &[Range<usize>]) -> CommentScan {
        Scanner { text, code_ranges, syntax: CommentSyntax::Traditional }.parts().unwrap_or_default()
    }

    #[test]
    fn a_part_starts_at_an_at_sign_and_a_name_that_open_a_line() {
        let text = "Main a@b.com.\n @param x the x\n@@ no\n@ no\n@1 no\n@return y";
        let part_texts: Vec<&str> = scan_parts(text, &[]).parts.into_iter().map(|range| &text[range]).collect();
        assert_eq!(part_texts, ["Main a@b.com.\n ", "@param x the x\n@@ no\n@ no\n@1 no\n", "@return y"]);
    }

    #[test]
    fn a_line_inside_an_inline_tag_or_code_starts_no_part() {
        let text = "A {@code x\n@param} b\n@return c";
        assert_eq!(scan_parts(text, &[]), CommentScan { parts: vec![0..21, 21..30], unclosed_tag_start: None });
        // A tag with no balancing brace hides the rest of the comment, as javadoc 25.0.5.1 shows.
        let text = "A {@code x\n@param y\n{@code z}";
        let scan = scan_parts(text, &[]);
        assert_eq!((scan.parts.len(), scan.parts[0].clone(), scan.unclosed_tag_start), (1, 0..text.len(), Some(2)));
        let text = "```\n@param\n```\n@return";
        assert_eq!(scan_parts(text, &[0..14, 14..14]).parts.len(), 2);
    }

    #[test]
    fn an_inline_tag_ends_at_its_balancing_brace() {
        let text = "a {@link Foo {@code x}} b {@code {y}} {@ z} {@1x} {@code open";
        let scanner = Scanner { text, code_ranges: &[], syntax: CommentSyntax::Traditional };
        let tag_summaries: Vec<(&str, Option<&str>)> = scanner
            .pieces(0..text.len())
            .into_iter()
            .filter_map(|piece| match piece {
                ScanPiece::Tag(tag) => Some((
                    &text[tag.name_range.clone()],
                    tag.close_offset.map(|close_offset| &text[tag.start..=close_offset]),
                )),
                ScanPiece::Comment(_) => None,
            })
            .collect();
        assert_eq!(
            tag_summaries,
            [("link", Some("{@link Foo {@code x}}")), ("code", Some("{@code {y}}")), ("code", None)]
        );
    }

    #[test]
    fn the_names_of_a_value() {
        assert_eq!(identifier_end("x, y", 0), Some(1));
        assert_eq!(identifier_end("$_a1 b", 0), Some(4));
        assert_eq!(identifier_end("{@code", 0), None);
        assert_eq!(qualified_end("java.io.IOException. if", 0), Some(19));
    }
}
