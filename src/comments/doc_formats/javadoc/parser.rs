// SPDX-License-Identifier: MIT
//! This module ports `DocCommentParser` of javac.
//! The file is `jdk.compiler/com/sun/tools/javac/parser/DocCommentParser.java` of JDK 21.
//!
//! The port keeps the state of the original: `bp`, `ch`, `textStart`, `lastNonWhite` and `newline`.
//! It keeps the control flow of each function.
//! So a decision that depends on the structure of the comment is the decision of javac.
//! Examples are the start of a block tag, the end of an inline tag, the span of an HTML comment, and `<pre>`.
//!
//! The port builds no tree.
//! It marks each character of the comment with what the doclet makes of it: text, markup or code.
//! A mark follows the node that javac builds for the range.
//!
//! `reference.rs` ports `ReferenceParser`, which checks the Java syntax of a reference.
//! The tests of Java identifiers use `char::is_alphabetic` and `char::is_alphanumeric`, with `_` and `$` where Java
//! adds them.

use super::reference::{self, Mode};

/// This sentinel ends the buffer, as `EOI` does in `DocCommentParser`.
const EOI: char = '\u{1a}';

/// This enum says what the doclet makes of a character of the comment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// No node covers the character, as for the whitespace between nodes.
    Unset,
    /// The text of the comment, which the doclet shows as text.
    Prose,
    /// An HTML tag or the syntax of a tag that sits in the middle of a line.
    Markup,
    /// Markup that opens a block: a block tag with its name and its head, or an HTML element that starts a block.
    Head,
    /// Code, which the doclet shows in monospace.
    Code,
}

/// A block tag that starts at the character `at`.
#[derive(Clone, Debug)]
pub(super) struct BlockTag {
    pub(super) at: usize,
}

/// An HTML start tag or end tag.
#[derive(Clone, Debug)]
pub(super) struct Element {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) name: String,
    pub(super) closing: bool,
    /// This flag is true where the element lies inside `<pre>`.
    pub(super) in_pre: bool,
}

/// This struct holds what the parser found, for each character of the comment.
pub(super) struct Parsed {
    pub(super) kinds: Vec<Kind>,
    /// This flag is true for a character of code that the doclet shows as a block.
    /// These are the text inside `<pre>`, the body of `{@snippet}`, and the body of a `{@code}` that spans lines.
    pub(super) block: Vec<bool>,
    /// This flag is true for the target of a link that has a label, which the doclet does not show.
    pub(super) hidden: Vec<bool>,
    /// This holds, at the first character of an entity or an escape, the number of its characters and the text that the doclet shows.
    pub(super) shown: Vec<Option<(usize, String)>>,
    pub(super) tags: Vec<BlockTag>,
    pub(super) elements: Vec<Element>,
}

/// These are the elements that start a block of text in the HTML of the doclet.
/// `HtmlTag.java` of `jdk.javadoc/.../doclint` gives each of them a `BlockType`.
/// The type of each is `BLOCK`, `LIST_ITEM` or `TABLE_ITEM`.
const BLOCK_ELEMENTS: &[&str] = &[
    "article",
    "aside",
    "blockquote",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "div",
    "dl",
    "dt",
    "figcaption",
    "figure",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "li",
    "menu",
    "nav",
    "noscript",
    "ol",
    "p",
    "pre",
    "section",
    "table",
    "tbody",
    "td",
    "template",
    "tfoot",
    "th",
    "thead",
    "tr",
    "ul",
];

/// Reports whether `name` is an element that starts a block, which `BlockType` of `HtmlTag` tells.
fn is_block_element(name: &str) -> bool {
    BLOCK_ELEMENTS.contains(&name)
}

/// This is `Character.isUnicodeIdentifierStart` of Java.
fn is_identifier_start(ch: char) -> bool {
    ch.is_alphabetic()
}

/// This is `Character.isUnicodeIdentifierPart` of Java.
fn is_identifier_part(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// This is `Character.isJavaIdentifierStart` of Java.
pub(super) fn is_java_identifier_start(ch: char) -> bool {
    ch.is_alphabetic() || ch == '_' || ch == '$'
}

/// This is `Character.isJavaIdentifierPart` of Java.
pub(super) fn is_java_identifier_part(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$'
}

/// This is `Character.isWhitespace` of Java, which differs from `char::is_whitespace` for the no-break spaces and the
/// separators U+001C to U+001F.
pub(super) fn is_whitespace(ch: char) -> bool {
    match ch {
        '\u{a0}' | '\u{2007}' | '\u{202f}' => false,
        '\u{1c}'..='\u{1f}' => true,
        _ => ch.is_whitespace(),
    }
}

/// This is `isUnquotedAttrValueTerminator` of `DocCommentParser`.
fn is_unquoted_terminator(ch: char) -> bool {
    matches!(ch, '\x0c' | '\n' | '\r' | '\t' | ' ' | '"' | '\'' | '`' | '=' | '<' | '>')
}

/// This is `isHorizontalWhitespace` of `DocCommentParser`.
fn is_horizontal_whitespace(ch: char) -> bool {
    ch == ' ' || ch == '\t'
}

/// This enum is `WhitespaceRetentionPolicy` of `DocCommentParser`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Retention {
    RetainAll,
    RemoveFirstSpace,
    RemoveAll,
}

/// Returns the character that the entity `text` names, for the five predefined entities and the character references.
fn decode_entity(text: &str) -> Option<char> {
    let name = text.strip_prefix('&')?.strip_suffix(';')?;
    match name {
        "lt" => Some('<'),
        "gt" => Some('>'),
        "amp" => Some('&'),
        "apos" => Some('\''),
        "quot" => Some('"'),
        _ => {
            let digits = name.strip_prefix('#')?;
            let value = match digits.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => digits.parse().ok()?,
            };
            char::from_u32(value).filter(|&ch| ch != '\0')
        }
    }
}

/// Converts a position of the parser, which is `-1` before the first character, to an index.
fn to_index(position: isize) -> usize {
    usize::try_from(position).unwrap_or(0)
}

/// Converts an index to a position of the parser.
fn to_position(index: usize) -> isize {
    isize::try_from(index).unwrap_or(isize::MAX)
}

/// This marks a `ParseException` of `DocCommentParser`.
struct Fail;

type Parse<T = ()> = Result<T, Fail>;

struct Parser {
    buf: Vec<char>,
    buflen: isize,
    bp: isize,
    ch: char,
    text_start: isize,
    last_non_white: isize,
    newline: bool,
    kinds: Vec<Kind>,
    block: Vec<bool>,
    hidden: Vec<bool>,
    shown: Vec<Option<(usize, String)>>,
    pre_depth: usize,
    tags: Vec<BlockTag>,
    elements: Vec<Element>,
}

/// Parses the text of a doc comment, which is its rows joined with a newline after each row but the last.
pub(super) fn parse(text: &str) -> (Vec<char>, Parsed) {
    let mut buf: Vec<char> = text.chars().collect();
    let buflen = buf.len();
    buf.push(EOI);
    let mut parser = Parser {
        buf,
        buflen: to_position(buflen),
        bp: -1,
        ch: EOI,
        text_start: -1,
        last_non_white: -1,
        newline: true,
        kinds: vec![Kind::Unset; buflen + 1],
        block: vec![false; buflen + 1],
        hidden: vec![false; buflen + 1],
        shown: vec![None; buflen + 1],
        pre_depth: 0,
        tags: Vec::new(),
        elements: Vec::new(),
    };
    parser.next_char();
    // `DocCommentParser.parse`
    parser.block_content();
    while parser.bp < parser.buflen && parser.ch == '@' {
        parser.block_tag();
    }
    let mut chars = parser.buf;
    chars.pop();
    parser.kinds.pop();
    parser.block.pop();
    parser.hidden.pop();
    parser.shown.pop();
    (
        chars,
        Parsed {
            kinds: parser.kinds,
            block: parser.block,
            hidden: parser.hidden,
            shown: parser.shown,
            tags: parser.tags,
            elements: parser.elements,
        },
    )
}

impl Parser {
    fn at(&self, index: isize) -> char {
        usize::try_from(index).ok().and_then(|i| self.buf.get(i)).copied().unwrap_or(EOI)
    }

    /// `nextChar`
    fn next_char(&mut self) {
        if self.bp < self.buflen {
            self.bp += 1;
        }
        self.ch = self.at(self.bp);
        if matches!(self.ch, '\x0c' | '\n' | '\r') {
            self.newline = true;
        }
    }

    /// `peekChar`
    fn peek_char(&self) -> char {
        self.at(if self.bp < self.buflen { self.bp + 1 } else { self.buflen })
    }

    /// `skipWhitespace`
    fn skip_whitespace(&mut self) {
        while self.bp < self.buflen && is_whitespace(self.ch) {
            self.next_char();
        }
    }

    fn fill(&mut self, start: isize, end: isize, kind: Kind) {
        let start = to_index(start);
        let end = to_index(end).min(to_index(self.buflen));
        for index in start..end {
            self.kinds[index] = kind;
        }
    }

    fn fill_unset(&mut self, start: isize, end: isize, kind: Kind) {
        let start = to_index(start);
        let end = to_index(end).min(to_index(self.buflen));
        for index in start..end {
            if self.kinds[index] == Kind::Unset {
                self.kinds[index] = kind;
            }
        }
    }

    fn set_block(&mut self, start: isize, end: isize) {
        let start = to_index(start);
        let end = to_index(end).min(to_index(self.buflen));
        for index in start..end {
            self.block[index] = true;
        }
    }

    /// Marks text, which is code inside `<pre>`.
    fn fill_text(&mut self, start: isize, end: isize) {
        if self.pre_depth > 0 {
            self.fill(start, end, Kind::Code);
            self.set_block(start, end);
        } else {
            self.fill(start, end, Kind::Prose);
            let (from, to) = (to_index(start), to_index(end).min(to_index(self.buflen)));
            self.block[from.min(to)..to].fill(false);
        }
    }

    /// `addPendingText`
    fn add_pending_text(&mut self, text_end: isize) {
        if self.text_start != -1 {
            if self.text_start <= text_end {
                self.fill_text(self.text_start, text_end + 1);
            }
            self.text_start = -1;
        }
    }

    /// Ports `erroneous`, whose node covers the text from `pos` to the last character before `bp` that is no space.
    fn erroneous(&mut self, pos: isize) {
        let mut index = self.bp - 1;
        while index > pos {
            match self.at(index) {
                '\x0c' | '\n' | '\r' => self.newline = true,
                '\t' | ' ' => {}
                _ => break,
            }
            index -= 1;
        }
        self.text_start = -1;
        self.fill_text(pos, index + 1);
        // The text of an erroneous node is the source text as it is.
        for at in to_index(pos)..to_index(index + 1) {
            self.shown[at] = None;
        }
    }

    /// Marks an escape of `DocCommentParser`, where `@@`, `@*` and `*@/` give one character of text.
    fn escape(&mut self, from: isize) {
        self.fill_text(from, from + 2);
        // The tree of the escape holds the second character, which is the text that the doclet shows.
        self.shown[to_index(from)] = Some((2, self.at(from + 1).to_string()));
    }

    /// `blockContent`
    fn block_content(&mut self) {
        self.text_start = -1;
        while self.bp < self.buflen {
            match self.ch {
                '\n' | '\r' | '\x0c' | ' ' | '\t' => self.next_char(),
                '&' => self.entity_in_text(),
                '<' => {
                    self.newline = false;
                    self.add_pending_text(self.bp - 1);
                    self.html();
                    if self.text_start == -1 {
                        self.text_start = self.bp;
                        self.last_non_white = -1;
                    }
                }
                '{' => self.inline_tag_in_text(),
                '@' => {
                    // The escapes after a newline and before the end of a comment.
                    if self.newline {
                        let peek = self.peek_char();
                        if peek == '@' || peek == '*' {
                            self.add_pending_text(self.bp - 1);
                            self.next_char();
                            self.escape(self.bp - 1);
                            self.newline = false;
                            self.next_char();
                            self.text_start = self.bp;
                        } else {
                            self.add_pending_text(self.last_non_white);
                            break;
                        }
                    } else if self.text_start != -1 && self.at(self.bp - 1) == '*' && self.peek_char() == '/' {
                        self.add_pending_text(self.bp - 1);
                        self.next_char();
                        self.escape(self.bp - 1);
                        self.newline = false;
                        self.next_char();
                        self.text_start = self.bp;
                    } else {
                        self.plain_char();
                    }
                }
                _ => self.plain_char(),
            }
        }
        if self.last_non_white != -1 {
            self.add_pending_text(self.last_non_white);
        }
    }

    /// The `default` case of `blockContent`.
    fn plain_char(&mut self) {
        self.newline = false;
        if self.text_start == -1 {
            self.text_start = self.bp;
        }
        self.last_non_white = self.bp;
        self.next_char();
    }

    /// `blockTag`
    fn block_tag(&mut self) {
        self.newline = false;
        let pos = self.bp;
        let pre_depth = self.pre_depth;
        let mut name_end = pos + 1;
        self.tags.push(BlockTag { at: to_index(pos) });
        let done = self.block_tag_inner(pos, &mut name_end);
        if done.is_err() {
            // A tag with an error is text, apart from its name.
            self.pre_depth = pre_depth;
            self.elements.retain(|element| to_position(element.start) < pos);
            self.erroneous(pos);
            self.fill(pos, name_end, Kind::Head);
        }
    }

    fn block_tag_inner(&mut self, pos: isize, name_end: &mut isize) -> Parse {
        self.next_char();
        if is_identifier_start(self.ch) {
            let name = self.read_tag_name();
            *name_end = self.bp;
            // The tags that are inline only are an error at the start of a line, and javac reads no content.
            if matches!(
                name.as_str(),
                "code"
                    | "docRoot"
                    | "index"
                    | "inheritDoc"
                    | "link"
                    | "linkplain"
                    | "literal"
                    | "snippet"
                    | "summary"
                    | "systemProperty"
                    | "value"
            ) {
                return Err(Fail);
            }
            return match self.block_tag_parser(pos, &name) {
                Ok(done) => Ok(done),
                Err(fail) => {
                    self.block_content();
                    Err(fail)
                }
            };
        }
        self.block_content();
        Err(Fail)
    }

    /// The `TagParser` of each block tag in `createTagParsers`, and `UnknownBlockTagTree` for the others.
    fn block_tag_parser(&mut self, pos: isize, name: &str) -> Parse {
        match name {
            // `@author`, `@hidden`, `@since` and `@version` take a text.
            "author" | "hidden" | "since" | "version" => {
                self.block_content();
                self.value_tag(pos);
            }
            // `@deprecated`, `@serialData` and `@return` take a text.
            "deprecated" | "serialData" | "return" => {
                let head = self.bp;
                self.block_content();
                self.head_tag(pos, head);
            }
            // `@serial` takes a text, or the word `include` or `exclude`.
            "serial" => {
                let head = self.bp;
                self.block_content();
                let body: String = self.range_text(head, self.bp);
                if matches!(body.trim(), "include" | "exclude") {
                    let end = self.trimmed_end(pos, self.bp);
                    self.fill(pos, end, Kind::Head);
                } else {
                    self.head_tag(pos, head);
                }
            }
            // `@exception`, `@throws`, `@provides` and `@uses` take a reference and a text.
            "exception" | "throws" | "provides" | "uses" => {
                self.skip_whitespace();
                self.reference(false, Mode::Disallowed)?;
                let head = self.bp;
                self.block_content();
                self.head_tag(pos, head);
            }
            // `@param` takes a name, or a type parameter in `<>`, and a text.
            "param" => {
                self.skip_whitespace();
                let mut type_parameter = false;
                if self.ch == '<' {
                    type_parameter = true;
                    self.next_char();
                }
                self.identifier()?;
                if type_parameter {
                    if self.ch != '>' {
                        return Err(Fail);
                    }
                    self.next_char();
                }
                self.skip_whitespace();
                let head = self.bp;
                self.block_content();
                self.head_tag(pos, head);
            }
            // `@see` takes a reference, a quoted string or HTML.
            "see" => {
                self.see(pos)?;
            }
            // `@serialField` takes a name, a type and a text.
            "serialField" => {
                self.skip_whitespace();
                self.identifier()?;
                self.skip_whitespace();
                self.reference(false, Mode::Disallowed)?;
                let head = self.bp;
                if is_whitespace(self.ch) {
                    self.skip_whitespace();
                    self.block_content();
                }
                self.head_tag(pos, head);
            }
            // `@spec` takes a URL and a title.
            "spec" => {
                self.skip_whitespace();
                let url = self.inline_word();
                let Some((start, end)) = url else {
                    return Err(Fail);
                };
                if self.range_text(start, end).trim().is_empty() {
                    return Err(Fail);
                }
                self.fill_text(start, end);
                self.skip_whitespace();
                let title = self.bp;
                self.block_content();
                if self.range_text(title, self.bp).trim().is_empty() {
                    return Err(Fail);
                }
                self.value_tag(pos);
            }
            // An unknown tag, as `apiNote`, `implSpec` and `implNote` of the JDK build, and any tag of the project.
            _ => {
                let head = self.bp;
                self.block_content();
                if matches!(name, "apiNote" | "implSpec" | "implNote") {
                    self.head_tag(pos, head);
                } else {
                    self.line_tag(pos);
                }
            }
        }
        Ok(())
    }

    /// `@see`
    fn see(&mut self, pos: isize) -> Parse {
        self.skip_whitespace();
        match self.ch {
            '"' => {
                if let Some((start, end)) = self.quoted_string() {
                    self.fill_text(start, end);
                    self.skip_whitespace();
                    if self.ch == '@' || (self.ch == EOI && self.bp == self.buflen) {
                        self.value_tag(pos);
                        return Ok(());
                    }
                }
            }
            '<' => {
                self.block_content();
                self.value_tag(pos);
                return Ok(());
            }
            '@' | EOI => {}
            ch => {
                if is_java_identifier_start(ch) || ch == '#' {
                    self.reference(true, Mode::Optional)?;
                    self.block_content();
                    self.value_tag(pos);
                    return Ok(());
                }
            }
        }
        Err(Fail)
    }

    /// Marks a block tag whose head is markup and whose text is text.
    /// The head ends where `head` says, after the tag name and the words that the tag takes.
    fn head_tag(&mut self, pos: isize, head: isize) {
        let end = self.trimmed_end(pos, head);
        self.fill(pos, end, Kind::Head);
    }

    /// Marks a block tag whose value is a version, a date, a name or a reference, as markup to its end.
    /// This is the rule of Tersely (ADR 22) for `@since`, `@version`, `@author`, `@hidden`, `@spec` and `@see`.
    /// Javadoc shows the value as text.
    fn value_tag(&mut self, pos: isize) {
        let end = self.trimmed_end(pos, self.bp);
        self.fill(pos, end, Kind::Head);
    }

    /// Marks a block tag that the parser does not know, whose first line is markup and whose other lines are text.
    fn line_tag(&mut self, pos: isize) {
        let mut end = pos;
        while end < self.bp && !matches!(self.at(end), '\n' | '\r') {
            end += 1;
        }
        let end = self.trimmed_end(pos, end.min(self.bp));
        self.fill(pos, end, Kind::Head);
    }

    /// Returns `end` moved back over the whitespace before it, and not below `start`.
    fn trimmed_end(&self, start: isize, mut end: isize) -> isize {
        while end > start && is_whitespace(self.at(end - 1)) {
            end -= 1;
        }
        end
    }

    fn range_text(&self, start: isize, end: isize) -> String {
        let (start, end) = (to_index(start), to_index(end).min(to_index(self.buflen)));
        self.buf[start.min(end)..end].iter().collect()
    }

    /// `readTagName`
    fn read_tag_name(&mut self) -> String {
        let start = self.bp;
        self.next_char();
        while self.bp < self.buflen && (is_identifier_part(self.ch) || matches!(self.ch, '.' | '-' | ':')) {
            self.next_char();
        }
        self.range_text(start, self.bp)
    }

    /// `readIdentifier`
    fn read_identifier(&mut self) -> String {
        let start = self.bp;
        self.next_char();
        while self.bp < self.buflen && is_identifier_part(self.ch) {
            self.next_char();
        }
        self.range_text(start, self.bp)
    }

    /// `readAttributeName`
    fn read_attribute_name(&mut self) {
        self.next_char();
        while self.bp < self.buflen && (is_identifier_part(self.ch) || self.ch == '-') {
            self.next_char();
        }
    }

    /// `identifier`, which reads a Java identifier.
    fn identifier(&mut self) -> Parse {
        self.skip_whitespace();
        if is_java_identifier_start(self.ch) {
            self.next_char();
            while self.bp < self.buflen && is_java_identifier_part(self.ch) {
                self.next_char();
            }
            return Ok(());
        }
        Err(Fail)
    }

    /// Ports `reference`, which reads the extent of a reference.
    /// `reference::is_valid` checks its Java syntax as `ReferenceParser` does.
    /// It returns `Ok(false)` where javac gives no reference.
    /// It marks the reference as code when `mark` is true.
    fn reference(&mut self, mark: bool, mode: Mode) -> Parse<bool> {
        let pos = self.bp;
        let mut depth: isize = 0;
        while self.bp < self.buflen {
            match self.ch {
                '\n' | '\r' | '\x0c' | ' ' | '\t' => {
                    if depth == 0 {
                        break;
                    }
                }
                '(' | '<' => {
                    self.newline = false;
                    depth += 1;
                }
                ')' | '>' => {
                    self.newline = false;
                    depth -= 1;
                }
                '}' => {
                    if self.bp == pos {
                        return Ok(false);
                    }
                    self.newline = false;
                    break;
                }
                '@' => {
                    if self.newline {
                        break;
                    }
                }
                _ => self.newline = false,
            }
            self.next_char();
        }
        if depth > 0 {
            return Err(Fail);
        }
        if !reference::is_valid(&self.range_text(pos, self.bp), mode) {
            return Err(Fail);
        }
        if mark {
            self.fill(pos, self.bp, Kind::Code);
        }
        Ok(true)
    }

    /// `quotedString`
    fn quoted_string(&mut self) -> Option<(isize, isize)> {
        self.newline = false;
        let pos = self.bp;
        self.next_char();
        while self.bp < self.buflen {
            match self.ch {
                '"' => {
                    self.next_char();
                    return Some((pos, self.bp));
                }
                '@' if self.newline => break,
                _ => {}
            }
            self.next_char();
        }
        None
    }

    /// `inlineWord`
    fn inline_word(&mut self) -> Option<(isize, isize)> {
        let pos = self.bp;
        let mut depth = 0;
        while self.bp < self.buflen {
            match self.ch {
                '\n' | '\r' | '\x0c' | ' ' | '\t' => return Some((pos, self.bp)),
                '@' if self.newline => break,
                '{' => depth += 1,
                '}' => {
                    if depth == 0 {
                        return Some((pos, self.bp));
                    }
                    depth -= 1;
                }
                _ => {}
            }
            self.newline = false;
            self.next_char();
        }
        None
    }

    /// Ports `inlineText`, which reads the text of an inline tag up to its closing brace.
    /// The braces inside the text come in pairs.
    fn inline_text(&mut self, retention: Retention) -> Parse<(isize, isize)> {
        match retention {
            Retention::RemoveAll => self.skip_whitespace(),
            Retention::RemoveFirstSpace => {
                if self.ch == ' ' {
                    self.next_char();
                }
            }
            Retention::RetainAll => {}
        }
        let pos = self.bp;
        let mut depth = 1;
        while self.bp < self.buflen {
            match self.ch {
                '\n' | '\r' | '\x0c' | ' ' | '\t' => {}
                '{' => {
                    self.newline = false;
                    self.last_non_white = self.bp;
                    depth += 1;
                }
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok((pos, self.bp));
                    }
                    self.newline = false;
                    self.last_non_white = self.bp;
                }
                _ => {
                    self.newline = false;
                    self.last_non_white = self.bp;
                }
            }
            self.next_char();
        }
        Err(Fail)
    }

    /// Ports `inlineContent`, which reads the text, the HTML and the inline tags of an inline tag.
    /// It ends at the closing brace of the tag.
    fn inline_content(&mut self) {
        self.skip_whitespace();
        let pos = self.bp;
        let pre_depth = self.pre_depth;
        let mut depth = 1;
        self.text_start = -1;
        while self.bp < self.buflen {
            match self.ch {
                '\n' | '\r' | '\x0c' | ' ' | '\t' => self.next_char(),
                '&' => self.entity_in_text(),
                '<' => {
                    self.newline = false;
                    self.add_pending_text(self.bp - 1);
                    self.html();
                    self.text_start = self.bp;
                    self.last_non_white = -1;
                }
                '{' => {
                    if self.text_start == -1 {
                        self.text_start = self.bp;
                    }
                    self.newline = false;
                    self.next_char();
                    if self.ch == '@' {
                        self.add_pending_text(self.bp - 2);
                        self.inline_tag();
                        self.text_start = self.bp;
                        self.last_non_white = -1;
                    } else {
                        depth += 1;
                    }
                }
                '}' => {
                    self.newline = false;
                    depth -= 1;
                    if depth == 0 {
                        self.add_pending_text(self.bp - 1);
                        self.next_char();
                        return;
                    }
                    self.next_char();
                }
                '@' => {
                    // The escapes after a newline and before the end of a comment, as in `blockContent`.
                    let peek = self.peek_char();
                    let after_newline = self.newline && (peek == '@' || peek == '*');
                    let before_end =
                        !self.newline && self.text_start != -1 && self.at(self.bp - 1) == '*' && peek == '/';
                    if after_newline || before_end {
                        self.add_pending_text(self.bp - 1);
                        self.next_char();
                        self.escape(self.bp - 1);
                        self.newline = false;
                        self.next_char();
                        self.text_start = self.bp;
                    } else {
                        self.content_char();
                    }
                }
                _ => self.content_char(),
            }
        }
        // The content has no end, so javac gives one erroneous node for it.
        self.pre_depth = pre_depth;
        self.erroneous(pos);
    }

    /// The `default` case of `inlineContent`.
    fn content_char(&mut self) {
        if self.text_start == -1 {
            self.text_start = self.bp;
        }
        self.next_char();
    }

    /// `entity(ListBuffer)`, which `blockContent` and `inlineContent` call for `&`.
    fn entity_in_text(&mut self) {
        self.newline = false;
        self.add_pending_text(self.bp - 1);
        self.entity();
        if self.text_start == -1 {
            self.text_start = self.bp;
            self.last_non_white = -1;
        }
    }

    /// Ports `entity()`, which reads `&name;`, `&#digits;` and `&#xhex;`.
    fn entity(&mut self) {
        let pos = self.bp;
        self.next_char();
        let mut named = false;
        if self.ch == '#' {
            self.next_char();
            if self.ch.is_ascii_digit() {
                self.next_char();
                while self.bp < self.buflen && self.ch.is_ascii_digit() {
                    self.next_char();
                }
                named = true;
            } else if self.ch == 'x' || self.ch == 'X' {
                self.next_char();
                if self.ch.is_ascii_hexdigit() {
                    self.next_char();
                    while self.bp < self.buflen && self.ch.is_ascii_hexdigit() {
                        self.next_char();
                    }
                    named = true;
                }
            }
        } else if is_identifier_start(self.ch) {
            self.read_identifier();
            named = true;
        }
        if !named || self.ch != ';' {
            self.erroneous(pos);
            return;
        }
        self.next_char();
        self.fill_text(pos, self.bp);
        // The doclet puts the entity in the HTML, and the browser shows the character that it names.
        if let Some(shown) = decode_entity(&self.range_text(pos, self.bp)) {
            self.shown[to_index(pos)] = Some((to_index(self.bp - pos), shown.to_string()));
        }
    }

    /// `inlineTag(ListBuffer)`, which `blockContent` calls for `{`.
    fn inline_tag_in_text(&mut self) {
        self.newline = false;
        self.next_char();
        if self.ch == '@' {
            // `{@@` gives one `@`.
            if self.peek_char() == '@' {
                if self.text_start == -1 {
                    self.text_start = self.bp - 1;
                }
                self.add_pending_text(self.bp - 1);
                self.next_char();
                self.escape(self.bp - 1);
                self.next_char();
                self.text_start = -1;
                self.last_non_white = self.bp;
            } else {
                self.add_pending_text(self.bp - 2);
                self.inline_tag();
                self.text_start = self.bp;
                self.last_non_white = -1;
            }
        } else {
            if self.text_start == -1 {
                self.text_start = self.bp - 1;
            }
            self.last_non_white = self.bp;
        }
    }

    /// Ports `inlineTag()`, which reads one inline tag from after its `{`.
    fn inline_tag(&mut self) {
        let pos = self.bp - 1;
        let pre_depth = self.pre_depth;
        if self.inline_tag_inner().is_err() {
            self.pre_depth = pre_depth;
            self.elements.retain(|element| to_position(element.start) < pos);
            self.erroneous(pos);
        } else {
            self.fill_unset(pos, self.bp, Kind::Markup);
        }
    }

    fn inline_tag_inner(&mut self) -> Parse {
        self.next_char();
        if !is_identifier_start(self.ch) {
            return Err(Fail);
        }
        let name = self.read_tag_name();
        match name.as_str() {
            // `{@code}` and `{@literal}` take a text.
            "code" | "literal" => self.inline_code(name == "code"),
            // `{@docRoot}` and `{@inheritDoc}` take no content.
            "docRoot" | "inheritDoc" => self.inline_empty(),
            "index" => self.inline_index(),
            "link" | "linkplain" => self.inline_link(),
            // `{@return}` and `{@summary}` take a description.
            "return" | "summary" => {
                self.skip_whitespace();
                self.inline_content();
                Ok(())
            }
            "snippet" => self.inline_snippet(),
            "systemProperty" => self.inline_system_property(),
            "value" => self.inline_value(),
            // An unknown tag, and a block tag in the text: its text is text.
            _ => {
                self.skip_whitespace();
                let (start, end) = self.inline_text(Retention::RemoveAll)?;
                self.next_char();
                self.fill_text(start, end);
                Ok(())
            }
        }
    }

    /// Reads `{@code text}` and `{@literal text}`.
    /// The text of `{@code}` is code, and the text of `{@literal}` is text.
    fn inline_code(&mut self, code: bool) -> Parse {
        let (start, end) = self.inline_text(Retention::RemoveFirstSpace)?;
        self.next_char();
        if code {
            self.fill(start, end, Kind::Code);
            if self.range_text(start, end).contains('\n') {
                self.set_block(start, end);
            }
        } else {
            self.fill_text(start, end);
        }
        Ok(())
    }

    /// `{@docRoot}` and `{@inheritDoc}`, which take no content.
    fn inline_empty(&mut self) -> Parse {
        self.skip_whitespace();
        if self.ch == '}' {
            self.next_char();
            return Ok(());
        }
        self.inline_text(Retention::RemoveAll)?;
        self.next_char();
        Err(Fail)
    }

    /// `{@index search-term options-description}`
    fn inline_index(&mut self) -> Parse {
        self.skip_whitespace();
        if self.ch == '}' {
            return Err(Fail);
        }
        let term = if self.ch == '"' { self.quoted_string() } else { self.inline_word() };
        let Some((start, end)) = term else {
            return Err(Fail);
        };
        self.fill_text(start, end);
        self.skip_whitespace();
        if self.ch == '}' {
            self.next_char();
        } else {
            self.inline_content();
        }
        Ok(())
    }

    /// Reads `{@link reference label}` and `{@linkplain reference label}`.
    fn inline_link(&mut self) -> Parse {
        self.skip_whitespace();
        let target = self.bp;
        let found = self.reference(true, Mode::Optional)?;
        let target_end = self.bp;
        let label = self.skip_to_label();
        self.inline_content();
        if found && label {
            // The doclet shows the label and not the target.
            for at in to_index(target)..to_index(target_end) {
                self.hidden[at] = true;
            }
        }
        Ok(())
    }

    /// `{@snippet attributes : body}`
    fn inline_snippet(&mut self) -> Parse {
        self.skip_whitespace();
        self.tag_attrs();
        if self.ch == '}' {
            self.next_char();
            return Ok(());
        }
        if self.ch != ':' {
            return Err(Fail);
        }
        self.newline = false;
        self.next_char();
        while self.bp < self.buflen && is_horizontal_whitespace(self.ch) {
            self.next_char();
        }
        if !self.newline {
            return Err(Fail);
        }
        self.next_char();
        let (start, end) = self.inline_text(Retention::RetainAll)?;
        self.next_char();
        self.fill(start, end, Kind::Code);
        self.set_block(start, end);
        Ok(())
    }

    /// `{@systemProperty property-name}`
    fn inline_system_property(&mut self) -> Parse {
        self.skip_whitespace();
        if self.ch == '}' {
            return Err(Fail);
        }
        let start = self.bp;
        self.next_char();
        while self.bp < self.buflen && is_identifier_part(self.ch) || self.ch == '.' {
            self.next_char();
        }
        let end = self.bp;
        self.skip_whitespace();
        if self.ch != '}' {
            self.next_char();
            return Err(Fail);
        }
        self.next_char();
        self.fill(start, end, Kind::Code);
        Ok(())
    }

    /// `{@value [format-string] package.class#field}`
    fn inline_value(&mut self) -> Parse {
        self.skip_whitespace();
        match self.ch {
            '%' => {
                self.inline_word();
                self.skip_whitespace();
            }
            '"' => {
                self.quoted_string();
                self.skip_whitespace();
            }
            _ => {}
        }
        self.reference(true, Mode::Required)?;
        self.skip_whitespace();
        let closed = self.ch == '}';
        self.next_char();
        if closed { Ok(()) } else { Err(Fail) }
    }

    /// Skips the whitespace between the reference of a link and its label, and tells whether a label follows.
    fn skip_to_label(&mut self) -> bool {
        let mut index = self.bp;
        while index < self.buflen && is_whitespace(self.at(index)) {
            index += 1;
        }
        self.at(index) != '}' && index < self.buflen
    }

    /// `tagAttrs` of `{@snippet}`.
    fn tag_attrs(&mut self) {
        self.skip_whitespace();
        while self.bp < self.buflen && is_identifier_start(self.ch) {
            self.read_attribute_name();
            self.skip_whitespace();
            if self.ch == '=' {
                self.next_char();
                self.skip_whitespace();
                if self.ch == '\'' || self.ch == '"' {
                    self.newline = false;
                    let quote = self.ch;
                    self.next_char();
                    while self.bp < self.buflen && self.ch != quote {
                        self.next_char();
                    }
                    self.next_char();
                } else {
                    while self.bp < self.buflen && self.ch != '}' && self.ch != ':' && !is_unquoted_terminator(self.ch)
                    {
                        self.next_char();
                    }
                }
                self.skip_whitespace();
            }
        }
    }

    /// Ports `html`, which reads an HTML start tag, an end tag, a comment, a doctype or a CDATA section.
    fn html(&mut self) {
        let pos = self.bp;
        self.next_char();
        if is_identifier_start(self.ch) {
            let name = self.read_identifier();
            if self.html_attrs() {
                let mut self_closing = false;
                if self.ch == '/' {
                    self.next_char();
                    self_closing = true;
                }
                if self.ch == '>' {
                    self.next_char();
                    self.element(pos, &name, false, self_closing);
                    return;
                }
            }
        } else if self.ch == '/' {
            self.next_char();
            if is_identifier_start(self.ch) {
                let name = self.read_identifier();
                self.skip_whitespace();
                if self.ch == '>' {
                    self.next_char();
                    self.element(pos, &name, true, false);
                    return;
                }
            }
        } else if self.ch == '!' {
            self.next_char();
            if self.ch == '-' {
                self.next_char();
                if self.ch == '-' {
                    self.next_char();
                    while self.bp < self.buflen {
                        let mut dash = 0;
                        while self.bp < self.buflen && self.ch == '-' {
                            dash += 1;
                            self.next_char();
                        }
                        if dash >= 2 && self.ch == '>' {
                            self.next_char();
                            // The doclet shows no comment.
                            self.fill(pos, self.bp, Kind::Markup);
                            return;
                        }
                        self.next_char();
                    }
                }
            } else if is_identifier_start(self.ch) && self.peek_name("doctype") {
                self.read_identifier();
                self.next_char();
                self.skip_whitespace();
                while self.bp < self.buflen {
                    if self.ch == '>' {
                        self.next_char();
                        self.fill(pos, self.bp, Kind::Markup);
                        return;
                    }
                    self.next_char();
                }
            } else {
                for expected in "[CDATA[".chars() {
                    if self.ch == expected {
                        self.next_char();
                    } else {
                        self.erroneous(pos);
                        return;
                    }
                }
                while self.bp < self.buflen {
                    if self.ch == ']' {
                        let mut count = 0;
                        while self.bp < self.buflen && self.ch == ']' {
                            count += 1;
                            self.next_char();
                        }
                        if count >= 2 && self.ch == '>' {
                            self.next_char();
                            self.fill_text(pos, self.bp);
                            return;
                        }
                    } else {
                        self.next_char();
                    }
                }
                self.erroneous(pos);
                return;
            }
        }
        // The text is not HTML, so the `<` is text, and the parser reads the text after it again.
        let end = self.bp;
        self.clear(pos, end);
        self.elements.retain(|element| to_position(element.start) < pos);
        self.bp = pos + 1;
        self.ch = self.at(self.bp);
        self.erroneous(pos);
    }

    /// Takes the marks of a range away, where javac drops the nodes that it built in the range.
    fn clear(&mut self, start: isize, end: isize) {
        let start = to_index(start);
        let end = to_index(end).min(to_index(self.buflen));
        for index in start..end {
            self.kinds[index] = Kind::Unset;
            self.block[index] = false;
            self.hidden[index] = false;
            self.shown[index] = None;
        }
    }

    /// Ports `peek(String)`, which tells whether the identifier at the cursor is `name`.
    fn peek_name(&mut self, name: &str) -> bool {
        let (bp, newline) = (self.bp, self.newline);
        let mut found = String::new();
        let mut index = bp;
        if is_identifier_start(self.at(index)) {
            found.push(self.at(index));
            index += 1;
            while index < self.buflen && is_identifier_part(self.at(index)) {
                found.push(self.at(index));
                index += 1;
            }
        }
        self.bp = bp;
        self.newline = newline;
        found.to_lowercase() == name
    }

    /// Records an HTML element and marks it.
    fn element(&mut self, start: isize, name: &str, closing: bool, self_closing: bool) {
        let lower = name.to_lowercase();
        let in_pre = self.pre_depth > 0;
        let kind = if is_block_element(&lower) { Kind::Head } else { Kind::Markup };
        self.clear(start, self.bp);
        self.fill(start, self.bp, kind);
        if lower == "pre" {
            if closing {
                self.pre_depth = self.pre_depth.saturating_sub(1);
            } else if !self_closing {
                self.pre_depth += 1;
            }
        }
        self.elements.push(Element { start: to_index(start), end: to_index(self.bp), name: lower, closing, in_pre });
    }

    /// Ports `htmlAttrs`.
    /// It returns false where the attributes have an error, so the tag is not HTML.
    fn html_attrs(&mut self) -> bool {
        self.skip_whitespace();
        while self.bp < self.buflen && is_identifier_start(self.ch) {
            let name_pos = self.bp;
            self.read_attribute_name();
            self.skip_whitespace();
            if self.ch == '=' {
                self.next_char();
                self.skip_whitespace();
                if self.ch == '\'' || self.ch == '"' {
                    self.newline = false;
                    let quote = self.ch;
                    self.next_char();
                    self.text_start = self.bp;
                    while self.bp < self.buflen && self.ch != quote {
                        if self.newline && self.ch == '@' {
                            // An attribute value ends before the next block tag.
                            self.erroneous(name_pos);
                            return false;
                        }
                        self.attr_value_char();
                    }
                    self.add_pending_text(self.bp - 1);
                    self.next_char();
                } else {
                    self.text_start = self.bp;
                    while self.bp < self.buflen && !is_unquoted_terminator(self.ch) {
                        self.attr_value_char();
                    }
                    self.add_pending_text(self.bp - 1);
                }
                self.skip_whitespace();
            }
        }
        true
    }

    /// `attrValueChar`
    fn attr_value_char(&mut self) {
        match self.ch {
            '&' => self.entity_in_text(),
            '{' => self.inline_tag_in_text(),
            _ => self.next_char(),
        }
    }
}

/// Returns one letter for each character of `chars[start..end]`.
/// The letters are `P` for text, `M` for markup, `B` for the head of a block and `C` for code.
/// A `?` is a character that no node covers, and a space is whitespace.
#[cfg(test)]
pub(super) fn kinds_string(chars: &[char], parsed: &Parsed, start: usize, end: usize) -> String {
    (start..end)
        .map(|index| {
            if is_whitespace(chars[index]) {
                ' '
            } else {
                match parsed.kinds[index] {
                    Kind::Unset => '?',
                    Kind::Prose => 'P',
                    Kind::Markup => 'M',
                    Kind::Head => 'B',
                    Kind::Code => 'C',
                }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each case holds the rows of a doc comment without the stars, and the kind of each character.
    /// The kinds come from the trees that javac 21.0.13 gives through `DocTrees` and `DocSourcePositions`.
    const JAVAC_CASES: &[(&[&str], &[&str])] = &[
        (
            &[
                r" Does a thing with {@link Foo#bar(int) bar} and {@code x < y}.",
                r" <p>More text &amp; more.",
                r" <pre>",
                r"   @Override",
                r"   void f() {}",
                r" </pre>",
                r" @param key   The key.",
                r" @return  the value",
                r" @since 1.2",
            ],
            &[
                "PPPP P PPPPP PPPP MMMMMM CCCCCCCCCCCC PPPM PPP MMMMMM C C CMP",
                "BBBPPPP PPPP PPPPP PPPPP",
                "BBBBB",
                "BBBBBBBBB",
                "CCCC CCC CC",
                "BBBBBB",
                "BBBBBB BBB   PPP PPPP",
                "BBBBBBB  PPP PPPPP",
                "BBBBBB BBB",
            ],
        ),
        (
            &[
                r" <!-- a hidden note,",
                r" across lines -->",
                r" Text {@link Foo#bar",
                r" the label} after.",
                r" Case {@Code x} and {@code_y z} and {@literal a b}.",
                r" <section>",
                r" Section text here.",
                r" </section>",
                r" <br>",
                r" After break.",
            ],
            &[
                "MMMM M MMMMMM MMMMM",
                "MMMMMM MMMMM MMM",
                "PPPP MMMMMM CCCCCCC",
                "PPP PPPPPM PPPPPP",
                "PPPP MMMMMM PM PPP MMMMMMMM PM PPP MMMMMMMMM P PMP",
                "BBBBBBBBB",
                "PPPPPPP PPPP PPPPP",
                "BBBBBBBBBB",
                "MMMM",
                "PPPPP PPPPPP",
            ],
        ),
        (
            &[
                r" See <a href=",
                r#" "x.html">the page</a> and <a href="a>b" title='t'>two</a>."#,
                r" @@Escaped at sign.",
                r" @* star.",
                r" {@@ braces.",
                r" a < b and a <b and &#38; &#x26; &amp &foo;",
                r" @see Foo",
                r" continued text of see",
                r#" @see "A string""#,
                r#" @see <a href="y.html">y</a>"#,
                r" @author Someone Else",
            ],
            &[
                "PPP MM MMMMM",
                "MMMMMMMMMPPP PPPPMMMM PPP MM MMMMMMMMMM MMMMMMMMMMPPPMMMMP",
                "PPPPPPPPP PP PPPPP",
                "PP PPPPP",
                "PPP PPPPPPP",
                "P P P PPP P PP PPP PPPPP PPPPPP PPPP PPPPP",
                "BBBB BBB",
                "BBBBBBBBB BBBB BB BBB",
                "BBBB BB BBBBBBB",
                "BBBB BB BBBBBBBBBBBBBBBBBBB",
                "BBBBBBB BBBBBBB BBBB",
            ],
        ),
        (
            &[
                r#" {@snippet file="X.java" region=r :"#,
                r"   foo(bar { });",
                r" }",
                r" {@snippet :",
                r"   x",
                r" }",
                r#" {@snippet file="Y.java"}"#,
                r#" {@value #MAX} {@value %d #MAX} {@systemProperty user.home} {@index "a term" desc here} {@index word}"#,
                r" {@inheritDoc} {@docRoot}/x {@summary Short {@code sum} text.} {@return the {@code r}}",
                r" @param <T> the type",
                r" @throws java.io.IOException If it fails.",
                r" @exception Foo<A, B> If it fails.",
                r" @serialField name String The field.",
                r" @serial include",
                r" @provides java.sql.Driver The driver.",
                r" @apiNote The note.",
                r" @custom value",
                r" @deprecated Use the new one.",
            ],
            &[
                "MMMMMMMMM MMMMMMMMMMMMM MMMMMMMM M",
                "CCCCCCC C CCC",
                "M",
                "MMMMMMMMM M",
                "C",
                "M",
                "MMMMMMMMM MMMMMMMMMMMMMM",
                "MMMMMMM CCCCM MMMMMMM MM CCCCM MMMMMMMMMMMMMMMM CCCCCCCCCM MMMMMMM PP PPPPP PPPP PPPPM MMMMMMM PPPPM",
                "MMMMMMMMMMMMM MMMMMMMMMMPP MMMMMMMMM PPPPP MMMMMM CCCM PPPPPM MMMMMMMM PPP MMMMMM CMM",
                "BBBBBB BBB PPP PPPP",
                "BBBBBBB BBBBBBBBBBBBBBBBBBB PP PP PPPPPP",
                "BBBBBBBBBB BBBBBB BB PP PP PPPPPP",
                "BBBBBBBBBBBB BBBB BBBBBB PPP PPPPPP",
                "BBBBBBB BBBBBBB",
                "BBBBBBBBB BBBBBBBBBBBBBBB PPP PPPPPPP",
                "BBBBBBBB PPP PPPPP",
                "BBBBBBB BBBBB",
                "BBBBBBBBBBB PPP PPP PPP PPPP",
            ],
        ),
        (
            &[
                r" Bad {@code unterminated and {@link Foo broken",
                r" @param 1x not an identifier",
                r" @throws {@code Foo} if bad.",
                r" @link Foo",
                r" @ nothing",
            ],
            &[
                "PPP PPPPPP PPPPPPPPPPPP PPP PPPPPP PPP PPPPPP",
                "PPPPPP PP PPP PP PPPPPPPPPP",
                "PPPPPPP PPPPPP PPPP PP PPPP",
                "PPPPP PPP",
                "P PPPPPPP",
            ],
        ),
        (
            &[
                r" <pre>{@code",
                r"   int x = 1;",
                r" }</pre>",
                r#" <PRE class="x">"#,
                r" a {@link Foo} b </PRE>",
                r" text <code>x</code> <b>bold</b>",
                r" <table><tr><td>cell</td></tr></table>",
                r" <h2>Heading</h2>",
            ],
            &[
                "BBBBBMMMMMM",
                "CCC C C CC",
                "MBBBBBB",
                "BBBB BBBBBBBBBB",
                "C MMMMMM CCCM C BBBBBB",
                "PPPP MMMMMMPMMMMMMM MMMPPPPMMMM",
                "BBBBBBBBBBBBBBBPPPPBBBBBBBBBBBBBBBBBB",
                "BBBBPPPPPPPBBBBB",
            ],
        ),
        (
            &[
                r" @see Foo",
                r" @see Foo#bar",
                r" @see #bar(int, String)",
                r" @see java.util.Map<K,V>#get(Object)",
                r" @see java.base/java.lang.String",
                r" @see Foo##frag",
                r" @see Foo(",
                r" @see throws",
                r" @see Foo#bar)",
                r" @see Foo#",
                r" @see Foo#bar(int... args)",
                r" @see Foo#bar(List<? extends Number>)",
                r" @see int[]",
                r" @see Foo.Bar<X>.Baz",
                r" @see Foo.",
                r" @see /Foo",
                r" @see Foo/",
                r" @throws Foo#bar x",
                r" @throws int x",
                r" @throws Foo<String>[] x",
                r" @provides Foo.Bar x",
                r" @uses Foo/ x",
            ],
            &[
                "BBBB BBB",
                "BBBB BBBBBBB",
                "BBBB BBBBBBBBB BBBBBBB",
                "BBBB BBBBBBBBBBBBBBBBBBBBBBBBBBBBBB",
                "BBBB BBBBBBBBBBBBBBBBBBBBBBBBBB",
                "BBBB BBBBBBBBB",
                "BBBB PPPP",
                "BBBB PPPPPP",
                "BBBB PPPPPPPP",
                "BBBB PPPP",
                "BBBB BBBBBBBBBBBBBB BBBBB",
                "BBBB BBBBBBBBBBBBBB BBBBBBB BBBBBBBB",
                "BBBB BBBBB",
                "BBBB BBBBBBBBBBBBBB",
                "BBBB PPPP",
                "BBBB PPPP",
                "BBBB BBBB",
                "BBBBBBB PPPPPPP P",
                "BBBBBBB BBB P",
                "BBBBBBB BBBBBBBBBBBBB P",
                "BBBBBBBBB BBBBBBB P",
                "BBBBB BBBB P",
            ],
        ),
    ];

    #[test]
    fn the_kinds_of_each_character_are_what_javac_gives() {
        for (rows, expected) in JAVAC_CASES {
            let (chars, parsed) = parse(&rows.join("\n"));
            let mut start = 0;
            for (row, want) in rows.iter().zip(*expected) {
                let end = start + row.chars().count();
                // javac gives the end of the `{@code}` tag of `}</pre>` one character short, before its brace.
                assert_eq!(kinds_string(&chars, &parsed, start, end).trim(), *want, "{row}");
                start = end + 1;
            }
        }
    }
}
