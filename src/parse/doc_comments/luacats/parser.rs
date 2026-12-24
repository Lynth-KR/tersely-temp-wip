// SPDX-License-Identifier: MIT
//! This module ports the parser of the annotations of `LuaLS` 3.19.4, `script/parser/luadoc.lua`.
//!
//! The port retains the state of the original.
//! That state consists of the tokens of one line and a cursor.
//! The port retains the slide of a type to the next line, and the `---|` lines after a type.
//! It retains no tree.
//! For each line that an annotation consumes, it returns the end of the bytes that the parse consumed there.
//! A function here names the function of the original that it follows.
//!
//! This file ports code of `LuaLS` (MIT License), and Tersely changed it.

use std::collections::BTreeMap;
use std::ops::Range;

/// These are the names of the cases of `docSwitch`, the annotations that `LuaLS` reads.
/// The list of the wiki lacks `public`, but its page of `@field` names `public` as a scope beside `private`,
/// `protected` and `package`.
pub(super) const NAMES: [&str; 26] = [
    "class",
    "type",
    "alias",
    "param",
    "return",
    "field",
    "generic",
    "vararg",
    "overload",
    "deprecated",
    "meta",
    "version",
    "see",
    "diagnostic",
    "module",
    "async",
    "nodiscard",
    "as",
    "cast",
    "operator",
    "source",
    "enum",
    "private",
    "protected",
    "public",
    "package",
];

/// This enum is the kind of a token of the rule `Token` of `Parser`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Name,
    Integer,
    Str,
    Code,
    Symbol,
}

/// This struct is one token, with the byte range of its text in its line.
#[derive(Clone, Debug)]
struct Token {
    kind: Kind,
    range: Range<usize>,
}

/// Reports whether `byte` is a blank of the rule `Sp` of `Parser`, which reads `%s` as the set `s`: `' \t\v\f'`.
fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | 0x0b | 0x0c)
}

/// Reports whether `byte` is a blank of `%s` in a pattern of Lua, which `isspace` decides in the C locale.
fn is_lua_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// Reports whether `byte` starts a name of `Parser`: `m.R('az', 'AZ', '09', '\x80\xff') + m.S('_')`.
fn name_start(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80
}

/// Reports whether `byte` continues a name of `Parser`.
/// A name continuation is either a byte that starts a name or a byte in `m.S('_.*-')`.
fn name_part(byte: u8) -> bool {
    name_start(byte) || matches!(byte, b'.' | b'*' | b'-')
}

/// Reports whether `name` is one name token of `Parser` and nothing else.
pub(super) fn is_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.first().is_some_and(|&byte| name_start(byte)) && bytes.iter().all(|&byte| name_part(byte))
}

/// Returns the length of the escape that `EChar` of `Parser` reads in `rest`, the bytes after a backslash.
fn escape_len(rest: &[u8]) -> Option<usize> {
    match *rest.first()? {
        b'a' | b'b' | b'f' | b'n' | b'r' | b't' | b'v' | b'\\' | b'"' | b'\'' | b'\n' | b'\r' => Some(1),
        b'z' => Some(1 + rest[1..].iter().take_while(|&&byte| is_space(byte)).count()),
        b'x' => (rest.len() >= 3 && rest[1].is_ascii_hexdigit() && rest[2].is_ascii_hexdigit()).then_some(3),
        b'0'..=b'9' => Some(rest.iter().take(3).take_while(|byte| byte.is_ascii_digit()).count()),
        b'u' => {
            if rest.get(1) != Some(&b'{') {
                return None;
            }
            let digits = rest[2..].iter().take_while(|byte| byte.is_ascii_hexdigit()).count();
            (rest.get(2 + digits) == Some(&b'}')).then_some(3 + digits)
        }
        _ => None,
    }
}

/// Returns the end of the quoted string at `start` of `StringDef`, whose closing quotation mark can be missing.
fn quoted_end(text: &str, start: usize) -> usize {
    let bytes = text.as_bytes();
    let quote = bytes[start];
    let mut at = start + 1;
    while at < bytes.len() {
        if bytes[at] == b'\\'
            && let Some(len) = escape_len(&bytes[at + 1..])
        {
            at += 1 + len;
            continue;
        }
        if bytes[at] == quote {
            return at + 1;
        }
        at += 1;
    }
    bytes.len()
}

/// Returns the end of the long string at `start` of `StringDef`, or `None` where no `[`, `=`* and `[` open one.
/// Its closing bracket can be missing.
fn long_end(text: &str, start: usize) -> Option<usize> {
    let rest = &text.as_bytes()[start + 1..];
    let equals = rest.iter().take_while(|&&byte| byte == b'=').count();
    if rest.get(equals) != Some(&b'[') {
        return None;
    }
    let close = format!("]{}]", "=".repeat(equals));
    let body = start + 2 + equals;
    Some(text[body..].find(&close).map_or(text.len(), |at| body + at + close.len()))
}

/// Returns the token at `at`, by the rule `Token` of `Parser`: `Integer / Name / String / Code / Symbol`.
fn token_at(text: &str, at: usize) -> Option<Token> {
    let bytes = text.as_bytes();
    let byte = bytes[at];
    // `{'-'? [0-9]+} !'.'`
    let digits_at = at + usize::from(byte == b'-');
    let digits = bytes[digits_at..].iter().take_while(|byte| byte.is_ascii_digit()).count();
    if digits > 0 && bytes.get(digits_at + digits) != Some(&b'.') {
        return Some(Token { kind: Kind::Integer, range: at..digits_at + digits });
    }
    if name_start(byte) {
        let end = at + bytes[at..].iter().take_while(|&&byte| name_part(byte)).count();
        return Some(Token { kind: Kind::Name, range: at..end });
    }
    if byte == b'"' || byte == b'\'' {
        return Some(Token { kind: Kind::Str, range: at..quoted_end(text, at) });
    }
    if byte == b'['
        && let Some(end) = long_end(text, at)
    {
        return Some(Token { kind: Kind::Str, range: at..end });
    }
    if byte == b'`' {
        return text[at + 1..].find('`').map(|close| Token { kind: Kind::Code, range: at..at + 1 + close + 1 });
    }
    let rest = &text[at..];
    let len = match byte {
        b'[' if rest.starts_with("[]") => 2,
        b'.' if rest.starts_with("...") => 3,
        b'-' if rest.starts_with("--") => return None,
        // `'.' !'..'` fails only before `..`, where `'...'` matched first.
        b':' | b'|' | b',' | b';' | b'<' | b'>' | b'(' | b')' | b'?' | b'+' | b'#' | b'{' | b'}' | b'*' | b']'
        | b'[' | b'.' | b'-' => 1,
        _ => return None,
    };
    Some(Token { kind: Kind::Symbol, range: at..at + len })
}

/// Returns the tokens of `text` from the byte `from`, as `Main <- (Token / Sp)*` matches them.
/// The match stops at the first byte that starts no token and no blank.
fn tokens(text: &str, from: usize) -> Vec<Token> {
    let bytes = text.as_bytes();
    let mut parsed_tokens = Vec::new();
    let mut at = from;
    while at < bytes.len() {
        if is_space(bytes[at]) {
            at += 1;
            continue;
        }
        let Some(token) = token_at(text, at) else {
            break;
        };
        at = token.range.end;
        parsed_tokens.push(token);
    }
    parsed_tokens
}

/// Returns the byte after the `@` of the head of an annotation on the line `text`, which starts with `---`.
/// `buildLuaDoc` matches `^%-%s*@()` on the text after `--`.
pub(super) fn head(text: &str) -> Option<usize> {
    line_mark_end(text, b'@')
}

/// Returns the byte after the `|` of the head of a value line `text`, which starts with `---`.
/// `pushResume` matches `^%-%s*%|` on the text after `--`.
fn resume_head(text: &str) -> Option<usize> {
    line_mark_end(text, b'|')
}

/// Returns the byte after `mark` when `---`, Lua blanks and `mark` open `text`.
fn line_mark_end(text: &str, mark: u8) -> Option<usize> {
    let rest = text.strip_prefix("---")?.as_bytes();
    let blanks = rest.iter().take_while(|&&byte| is_lua_space(byte)).count();
    (rest.get(blanks) == Some(&mark)).then_some(3 + blanks + 1)
}

/// Returns the range of the name of an annotation in `text`, whose head ends at `after`.
/// `convertTokens` selects the first token, and a token that is not a name produces no annotation.
pub(super) fn name(text: &str, after: usize) -> Option<Range<usize>> {
    let first = tokens(text, after).into_iter().next()?;
    (first.kind == Kind::Name).then_some(first.range)
}

/// This struct records the lines and byte offsets that an annotation consumes.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct AnnotationExtent {
    /// This maps each line that the annotation consumes to the end byte of the parsed tokens there.
    /// The text after that end is the tail of the line.
    pub(super) line_ends: BTreeMap<usize, usize>,
    /// This maps each value line to the end of its value, or `None` when it contains no type.
    pub(super) value_ends: BTreeMap<usize, Option<usize>>,
    /// These are the lines between the type and a value line, which `pushResume` records as the comment of the value.
    pub(super) description_lines: Vec<usize>,
    /// This is the first line after the lines that the annotation consumes.
    pub(super) next_line_index: usize,
}

/// Returns the extent that the annotation `name` on the line `row` of `rows` consumes.
/// It returns `None` when `docSwitch` returns no result.
/// The tokens of the annotation start at the byte `after` of the line, the byte after the name.
/// Each line of `rows` starts with `---`, except a single long-comment line from `long_parts`.
pub(super) fn parse(rows: &[&str], row: usize, after: usize, name: &str) -> Option<AnnotationExtent> {
    let mut parser = Parser {
        rows,
        tokens: Vec::new(),
        cursor: 0,
        row,
        next: row + 1,
        lock_resume: false,
        extent: AnnotationExtent::default(),
    };
    if name == "source" {
        // The case `source` consumes the rest of the line after its name as the path, and no path produces no result.
        let text = rows[row];
        if text[after..].bytes().all(is_lua_space) {
            return None;
        }
        parser.extent.line_ends.insert(row, text.len());
        parser.extent.next_line_index = row + 1;
        return Some(parser.extent);
    }
    parser.parse_tokens(row, after, None);
    let has_match = parser.case(name);
    parser.flush();
    parser.extent.next_line_index = parser.next;
    has_match.then_some(parser.extent)
}

struct Parser<'a> {
    rows: &'a [&'a str],
    tokens: Vec<Token>,
    /// This is `Ci`, the count of the tokens of the line that the parse consumed.
    cursor: usize,
    /// This is the line of the tokens.
    row: usize,
    /// This is `ci` of `luadoc`, the index of the next comment.
    next: usize,
    /// This is `lockResume`.
    lock_resume: bool,
    extent: AnnotationExtent,
}

impl Parser<'_> {
    /// Ports `parseTokens` for the line `row` from the byte `from` to the byte `until`.
    fn parse_tokens(&mut self, row: usize, from: usize, until: Option<usize>) {
        self.flush();
        let text = self.rows[row];
        self.tokens = tokens(&text[..until.unwrap_or(text.len())], from);
        self.cursor = 0;
        self.row = row;
        let end = self.extent.line_ends.entry(row).or_insert(from);
        *end = (*end).max(from);
    }

    /// Records the end of the last token that the parse read in the line.
    /// A rollback of `try` moves the cursor back, so the end follows the cursor and not each token that it passed.
    fn flush(&mut self) {
        if let Some(token) = self.cursor.checked_sub(1).and_then(|at| self.tokens.get(at)) {
            let end = self.extent.line_ends.entry(self.row).or_insert(token.range.end);
            *end = (*end).max(token.range.end);
        }
    }

    /// Ports `peekToken(offset)`.
    fn peek(&self, offset: usize) -> Option<&Token> {
        self.tokens.get((self.cursor + offset).checked_sub(1)?)
    }

    fn text(&self, token: &Token) -> &str {
        &self.rows[self.row][token.range.clone()]
    }

    /// Ports `nextToken`.
    fn next_token(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.cursor).cloned()?;
        self.cursor += 1;
        Some(token)
    }

    /// Ports `checkToken(kind, content, offset)`.
    fn check(&self, kind: Kind, content: &str, offset: usize) -> bool {
        self.peek(offset).is_some_and(|token| token.kind == kind && self.text(token) == content)
    }

    fn symbol(&self, symbol: &str) -> bool {
        self.check(Kind::Symbol, symbol, 1)
    }

    /// Ports `nextSymbolOrError`.
    fn expect(&mut self, symbol: &str) -> bool {
        let matches = self.symbol(symbol);
        if matches {
            self.next_token();
        }
        matches
    }

    /// Ports `try`.
    fn attempt(&mut self, callback: impl FnOnce(&mut Self) -> bool) -> bool {
        let saved_cursor = self.cursor;
        if callback(self) {
            return true;
        }
        self.cursor = saved_cursor;
        false
    }

    /// Ports `parseName`.
    fn parse_name(&mut self) -> bool {
        self.peek(1).is_some_and(|token| token.kind == Kind::Name) && self.next_token().is_some()
    }

    /// Ports `parseDots`.
    fn parse_dots(&mut self) -> bool {
        self.expect("...")
    }

    /// Ports `parseDocAttr`.
    fn parse_doc_attr(&mut self) {
        if !self.expect("(") {
            return;
        }
        loop {
            if self.expect(",") {
                continue;
            }
            if !self.parse_name() {
                break;
            }
        }
        self.expect(")");
    }

    /// Ports `parseIndexField`, which produces the type in its brackets.
    fn parse_index_field(&mut self) -> bool {
        if !self.expect("[") {
            return false;
        }
        let has_type = self.parse_type();
        self.expect("]");
        has_type
    }

    /// Ports `slideToNextLine`.
    /// The lines of a doc comment touch, and each starts with `---`.
    fn slide_to_next_line(&mut self) {
        if self.peek(1).is_some() || self.next >= self.rows.len() || head(self.rows[self.next]).is_some() {
            return;
        }
        let row = self.next;
        self.next += 1;
        // The original reads the text after the first byte of the comment text, which is the third dash.
        self.parse_tokens(row, 3, None);
    }

    /// Ports `parseTable`.
    fn parse_table(&mut self) -> bool {
        if !self.expect("{") {
            return false;
        }
        loop {
            self.slide_to_next_line();
            if self.expect("}") {
                break;
            }
            let need_close_paren = self.expect("(");
            if !self.parse_name() && !self.parse_index_field() {
                break;
            }
            self.expect("?");
            if !self.expect(":") || !self.parse_type() {
                break;
            }
            if need_close_paren {
                self.expect(")");
            }
            if !self.expect(",") && !self.expect(";") {
                self.expect("}");
                break;
            }
        }
        true
    }

    /// Ports `parseTuple`.
    fn parse_tuple(&mut self) -> bool {
        if !self.expect("[") {
            return false;
        }
        loop {
            self.slide_to_next_line();
            if self.expect("]") {
                break;
            }
            let need_close_paren = self.expect("(");
            if !self.parse_type() {
                break;
            }
            if need_close_paren {
                self.expect(")");
            }
            if !self.expect(",") && !self.expect(";") {
                self.expect("]");
                break;
            }
        }
        true
    }

    /// Ports `parseSigns`.
    fn parse_signs(&mut self) {
        if !self.expect("<") {
            return;
        }
        while self.parse_name() && self.expect(",") {}
        self.expect(">");
    }

    /// Ports `parseTypeUnitFunction`.
    fn parse_type_unit_function(&mut self) -> bool {
        if !self.check(Kind::Name, "fun", 1) {
            return false;
        }
        self.next_token();
        self.parse_signs();
        if !self.expect("(") {
            return false;
        }
        loop {
            self.slide_to_next_line();
            if self.expect(")") {
                break;
            }
            if !self.parse_name() && !self.parse_dots() {
                break;
            }
            self.expect("?");
            if self.expect(":") {
                self.parse_type();
            }
            if !self.expect(",") {
                self.expect(")");
                break;
            }
        }
        self.slide_to_next_line();
        if self.expect(":") {
            self.slide_to_next_line();
            let need_close_paren = self.expect("(");
            loop {
                self.slide_to_next_line();
                // A name of a return value counts only before `:`.
                self.attempt(|parser| (parser.parse_name() || parser.parse_dots()) && parser.expect(":"));
                if !self.parse_type() {
                    break;
                }
                self.expect("?");
                if !self.expect(",") {
                    break;
                }
            }
            if need_close_paren {
                self.expect(")");
            }
        }
        true
    }

    /// Ports `parseFunction`.
    /// The original compares the content of the first token with `fun`, so an `async` that no `fun` follows stays
    /// consumed.
    fn parse_function(&mut self) -> bool {
        let starts_with_fun = self.peek(1).is_some_and(|token| self.text(token) == "fun");
        if self.check(Kind::Name, "async", 1) {
            self.next_token();
            if self.check(Kind::Name, "fun", 1) && self.parse_type_unit() {
                return true;
            }
        }
        starts_with_fun && self.parse_type_unit_function()
    }

    /// Ports `parseTypeUnitArray`.
    fn parse_type_unit_array(&mut self) -> bool {
        self.expect("[]")
    }

    /// Ports `parseTypeUnitSign`.
    fn parse_type_unit_sign(&mut self) -> bool {
        if !self.expect("<") {
            return false;
        }
        while self.parse_type() && self.expect(",") {}
        self.expect(">");
        true
    }

    /// Ports `parseString`, `parseInteger` and `parseBoolean`.
    fn parse_literal(&mut self) -> bool {
        let Some(token) = self.peek(1) else {
            return false;
        };
        let is_literal = match token.kind {
            Kind::Str | Kind::Integer => true,
            Kind::Name => matches!(self.text(token), "true" | "false"),
            Kind::Code | Kind::Symbol => false,
        };
        is_literal && self.next_token().is_some()
    }

    /// Ports `parseParen`, which produces the type in its parentheses.
    fn parse_paren(&mut self) -> bool {
        if !self.expect("(") {
            return false;
        }
        let has_type = self.parse_type();
        self.expect(")");
        has_type
    }

    /// Ports `parseCodePattern`.
    /// It parses names and one code token that touch, with integers and `.`, `*` or `-` after the code.
    fn parse_code_pattern(&mut self) -> bool {
        let Some(first) = self.peek(1).filter(|token| matches!(token.kind, Kind::Name | Kind::Code)) else {
            return false;
        };
        let mut has_code = first.kind == Kind::Code;
        let mut index = 1;
        loop {
            index += 1;
            let (Some(before), Some(token)) = (self.peek(index - 1), self.peek(index)) else {
                break;
            };
            if before.range.end != token.range.start {
                break;
            }
            match token.kind {
                Kind::Name => {}
                Kind::Code if has_code => break,
                Kind::Code => has_code = true,
                Kind::Integer if has_code => {}
                Kind::Symbol if has_code && matches!(self.text(token), "." | "*" | "-") => {}
                Kind::Integer | Kind::Str | Kind::Symbol => break,
            }
        }
        if !has_code {
            return false;
        }
        for _ in 1..index {
            self.next_token();
        }
        true
    }

    /// Ports `parseTypeUnit`.
    fn parse_type_unit(&mut self) -> bool {
        let has_unit = self.parse_function()
            || self.parse_table()
            || self.parse_tuple()
            || self.parse_literal()
            || self.parse_paren()
            || self.parse_code_pattern()
            || self.parse_name()
            || self.parse_dots();
        if !has_unit {
            return false;
        }
        while self.parse_type_unit_sign() {}
        while self.parse_type_unit_array() {}
        true
    }

    /// Ports `parseResume`.
    fn parse_resume(&mut self) -> bool {
        self.expect(">");
        self.expect("+");
        self.parse_type_unit()
    }

    /// Ports `parseType`, which reports whether the type has a unit.
    fn parse_type(&mut self) -> bool {
        let mut has_unit = false;
        while self.parse_type_unit() {
            has_unit = true;
            if !self.expect("|") {
                break;
            }
        }
        self.expect("?");
        if !self.lock_resume {
            self.lock_resume = true;
            let mut row = self.row;
            while self.push_resume(&mut row, &mut has_unit) {}
            self.lock_resume = false;
        }
        has_unit
    }

    /// Ports `pushResume`, the closure in `parseType`, with `row` the line of the end of the type.
    /// It reads up to 101 comments after the type, one per line.
    /// It consumes the first `---|` line among them, with the comments before it.
    /// A `---|` line whose value is not a type adds nothing, but the closure consumes it and reads on.
    fn push_resume(&mut self, row: &mut usize, has_unit: &mut bool) -> bool {
        for offset in 0..=100 {
            let index = self.next + offset;
            let Some(&text) = self.rows.get(index) else {
                return false;
            };
            // `pushResume` checks `currentRow < nextCommRow` so scanning stops when a prior slide advanced `self.next`.
            if *row + offset + 1 < index || head(text).is_some() {
                return false;
            }
            let Some(after) = resume_head(text) else {
                continue;
            };
            self.extent.description_lines.extend(self.next..index);
            self.next = index + 1;
            *row += offset + 1;
            // `nextComm.text:find('#', #resumeHead + 1)` ends the text at the `#`, and the text includes it.
            let until = text[after..].find('#').map_or(text.len(), |at| after + at + 1);
            self.parse_tokens(index, after, Some(until));
            let has_value = self.parse_resume();
            if has_value {
                *has_unit = true;
            }
            self.flush();
            let end = has_value.then(|| self.extent.line_ends.get(&index).copied().unwrap_or(after));
            self.extent.value_ends.insert(index, end);
            return true;
        }
        false
    }

    /// Ports the case `name` of `docSwitch`, which reports whether the case returns a result.
    fn case(&mut self, name: &str) -> bool {
        match name {
            "class" => self.class(),
            "type" => {
                if !self.parse_type() {
                    return false;
                }
                while self.expect(",") {
                    self.parse_type();
                }
                true
            }
            "alias" => {
                self.parse_doc_attr();
                if !self.parse_name() {
                    return false;
                }
                self.parse_signs();
                self.parse_type()
            }
            "param" => {
                if !self.parse_name() && !self.parse_dots() {
                    return false;
                }
                self.expect("?");
                self.parse_type();
                true
            }
            "return" => self.returns(),
            "field" => self.field(),
            "generic" => loop {
                if !self.parse_name() {
                    return false;
                }
                if self.expect(":") {
                    self.parse_type();
                }
                if !self.expect(",") {
                    return true;
                }
            },
            "vararg" | "as" => self.parse_type() || name == "as",
            "overload" => {
                self.peek(1)
                    .is_some_and(|token| token.kind == Kind::Name && matches!(self.text(token), "fun" | "async"))
                    && self.parse_function()
            }
            "meta" => {
                self.parse_name();
                true
            }
            "version" => self.version(),
            "see" => self.parse_name(),
            "diagnostic" => self.diagnostic(),
            "module" => {
                if self.peek(1).is_some_and(|token| token.kind == Kind::Str) {
                    self.next_token();
                }
                true
            }
            "cast" => {
                self.cast();
                true
            }
            "operator" => self.operator(),
            "enum" => {
                self.parse_doc_attr();
                self.parse_name()
            }
            "deprecated" | "async" | "nodiscard" | "private" | "protected" | "public" | "package" => true,
            _ => false,
        }
    }

    /// Ports the case `class`.
    fn class(&mut self) -> bool {
        self.parse_doc_attr();
        if !self.parse_name() {
            return false;
        }
        self.parse_signs();
        if !self.expect(":") {
            return true;
        }
        loop {
            if self.parse_name() {
                self.parse_type_unit_sign();
            } else if !self.parse_table() && !self.parse_tuple() {
                return true;
            }
            if !self.expect(",") {
                return true;
            }
        }
    }

    /// Ports the case `return`.
    /// A `...` before the type is the type and the name both, so the cursor returns to the `...`.
    fn returns(&mut self) -> bool {
        let mut has_return = false;
        loop {
            let dots = self.parse_dots();
            if dots {
                self.cursor -= 1;
            }
            if !self.parse_type() {
                break;
            }
            has_return = true;
            self.expect("?");
            if !dots && !self.parse_name() {
                self.parse_dots();
            }
            if !self.expect(",") {
                break;
            }
        }
        has_return
    }

    /// Ports the case `field`.
    /// A scope word counts, unless it is the name of the field and one more name ends the line.
    fn field(&mut self) -> bool {
        self.attempt(|parser| {
            let Some(token) = parser.next_token() else {
                return false;
            };
            if token.kind != Kind::Name
                || !matches!(parser.text(&token), "public" | "protected" | "private" | "package")
            {
                return false;
            }
            let has_next_name = parser.peek(1).is_some_and(|token| token.kind == Kind::Name);
            !(has_next_name && parser.peek(2).is_none())
        });
        if !self.parse_name() && !self.parse_index_field() {
            return false;
        }
        self.expect("?");
        self.parse_type()
    }

    /// Ports the case `version`.
    fn version(&mut self) -> bool {
        let mut has_version = false;
        while let Some(mut token) = self.next_token() {
            if token.kind == Kind::Symbol {
                let Some(after) = self.next_token() else {
                    break;
                };
                token = after;
            }
            if token.kind != Kind::Name {
                break;
            }
            has_version = true;
            if !self.expect(",") {
                break;
            }
        }
        has_version
    }

    /// Ports the case `diagnostic`.
    fn diagnostic(&mut self) -> bool {
        if self.next_token().is_none_or(|token| token.kind != Kind::Name) {
            return false;
        }
        if self.expect(":") {
            while self.parse_name() && self.expect(",") {}
        }
        true
    }

    /// Ports the case `cast`.
    fn cast(&mut self) {
        if !self.parse_name() {
            return;
        }
        loop {
            if !self.expect("+") {
                self.expect("-");
            }
            if !self.expect("?") {
                self.parse_type();
            }
            if !self.expect(",") {
                return;
            }
        }
    }

    /// Ports the case `operator`.
    fn operator(&mut self) -> bool {
        if !self.parse_name() {
            return false;
        }
        if self.expect("(") && !self.expect(")") {
            self.parse_type();
            self.expect(")");
        }
        self.expect(":");
        self.parse_type();
        true
    }
}

/// Returns the byte where the tail starts in `text`, the bytes from the end of the parse on a line.
/// `buildLuaDoc` starts it at the first byte that is not a blank.
/// `trimTailComment` drops one `@`, one `#` or `--` there, and the blanks after it.
/// The wiki names the `#` in its pages of `@return` and `@alias`.
/// It returns the length of `text` for a tail with no text.
pub(super) fn tail_start(text: &str, from: usize) -> usize {
    let skip = |at: usize| at + text[at..].bytes().take_while(|&byte| is_lua_space(byte)).count();
    let at = skip(from);
    let rest = &text[at..];
    if rest.starts_with('@') || rest.starts_with('#') {
        skip(at + 1)
    } else if rest.starts_with("--") {
        skip(at + 2)
    } else {
        at
    }
}

/// Returns the byte where the comment of a value line starts in `text`, after the value that ends at `end`.
/// `pushResume` matches `%s*#?%s*(.+)` from the byte after the one that follows the value.
pub(super) fn value_tail_start(text: &str, end: usize) -> usize {
    let skip = |at: usize| at + text[at..].bytes().take_while(|&byte| is_lua_space(byte)).count();
    let at = skip((end + 1).min(text.len()));
    if text[at..].starts_with('#') { skip(at + 1) } else { at }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns the tokens of `text` as their kinds and texts.
    fn texts(text: &str) -> Vec<(Kind, &str)> {
        tokens(text, 0).into_iter().map(|token| (token.kind, &text[token.range])).collect()
    }

    #[test]
    fn the_tokens_follow_the_grammar_of_parser() {
        use Kind::{Code, Integer, Name, Str, Symbol};
        assert_eq!(texts("a.b-c 12 -3 1.5"), [(Name, "a.b-c"), (Integer, "12"), (Integer, "-3"), (Name, "1.5")]);
        assert_eq!(
            texts(r#""a\"b" 'c' [==[d]==] `T`"#),
            [(Str, r#""a\"b""#), (Str, "'c'"), (Str, "[==[d]==]"), (Code, "`T`")]
        );
        assert_eq!(
            texts("[] [ ] ... .. -x"),
            [
                (Symbol, "[]"),
                (Symbol, "["),
                (Symbol, "]"),
                (Symbol, "..."),
                (Symbol, "."),
                (Symbol, "."),
                (Symbol, "-"),
                (Name, "x")
            ]
        );
        // The match stops at text that starts no token, such as `@`, `=` or `--`.
        assert_eq!(texts("a @b"), [(Name, "a")]);
        assert_eq!(texts("a -- b"), [(Name, "a")]);
        assert_eq!(texts("'open"), [(Str, "'open")]);
    }

    #[test]
    fn the_heads_accept_lua_blanks_after_the_dashes() {
        assert_eq!(head("---@param"), Some(4));
        assert_eq!(head("--- \t@param"), Some(6));
        assert_eq!(head("----@param"), None);
        assert_eq!(resume_head("---| 'a'"), Some(4));
        assert_eq!(name("---@param.x y", 4), Some(4..11));
        assert_eq!(name("---@ 1", 4), None);
    }

    /// Returns the end of the parse on each line that the annotation of the first line of `rows` consumes.
    fn line_ends(rows: &[&str]) -> Option<BTreeMap<usize, usize>> {
        let after = head(rows[0])?;
        let name = name(rows[0], after)?;
        parse(rows, 0, name.end, &rows[0][name]).map(|extent| extent.line_ends)
    }

    #[test]
    fn the_parse_ends_where_the_grammar_of_each_case_ends() {
        let end = |row: &str| line_ends(&[row]).and_then(|ends| ends.get(&0).copied());
        assert_eq!(end("---@param x string The name."), Some(18));
        assert_eq!(end("---@param x? string|nil # The name."), Some(23));
        assert_eq!(end("---@param cb fun(a: integer, ...): boolean, string The callback."), Some(50));
        assert_eq!(end("---@param x async fun() The callback."), Some(23));
        assert_eq!(end("---@param t { a: integer, [string]: boolean } The table."), Some(45));
        assert_eq!(end("---@param t [integer, string] The tuple."), Some(29));
        assert_eq!(end("---@param x `T`.Name The pattern."), Some(20));
        // The name of a return value follows its type.
        assert_eq!(end("---@return string The text."), Some(21));
        assert_eq!(end("---@return string name # The text."), Some(22));
        assert_eq!(end("---@field private x integer The field."), Some(27));
        // `public` is the name of the field here, because one more name ends the line.
        assert_eq!(end("---@field public x"), Some(18));
        assert_eq!(end("---@class (exact) Foo<T>: Bar<T>, { a: T } A class."), Some(42));
        assert_eq!(end("---@meta mymod The module."), Some(14));
        assert_eq!(end("---@version >5.1, JIT The versions."), Some(21));
        assert_eq!(end("---@diagnostic disable-next-line: a, b The reason."), Some(38));
        assert_eq!(end("---@operator add(integer): integer The sum."), Some(34));
        assert_eq!(end("---@cast x +string, -?"), Some(22));
        assert_eq!(end("---@see https://example.com"), Some(13));
        assert_eq!(end("---@source a.lua:3"), Some(18));
        assert_eq!(end("---@deprecated Use other."), Some(14));
        // A case that returns no result produces no annotation.
        assert_eq!(end("---@param"), None);
        assert_eq!(end("---@class"), None);
        assert_eq!(end("---@source  "), None);
        assert_eq!(end("---@overload integer"), None);
        assert_eq!(end("---@unknown x"), None);
    }

    #[test]
    fn a_type_slides_to_the_next_line_inside_its_brackets() {
        assert_eq!(
            line_ends(&["---@param t {", "---  a: integer,", "--- } The table.", "--- More."]),
            Some(BTreeMap::from([(0, 13), (1, 16), (2, 5)]))
        );
        // A line with the head of an annotation stops the slide.
        assert_eq!(line_ends(&["---@param cb fun(", "---@return x"]), Some(BTreeMap::from([(0, 17)])));
    }

    #[test]
    fn the_value_lines_after_a_type_join_it() {
        let rows = ["---@alias Mode", "---| 'a' # The first.", "--- A note.", "---|>'b'", "---| #", "---@type x"];
        let after = head(rows[0]).unwrap_or_default();
        let extent = parse(&rows, 0, after + "alias".len(), "alias").unwrap_or_default();
        assert_eq!(extent.value_ends.into_iter().collect::<Vec<_>>(), [(1, Some(8)), (3, Some(8)), (4, None)]);
        assert_eq!(extent.description_lines, [2]);
        assert_eq!(extent.next_line_index, 5);
        assert_eq!(value_tail_start(rows[1], 8), 11);
    }

    #[test]
    fn a_non_type_value_line_alone_produces_no_type() {
        assert_eq!(line_ends(&["---@type", "---| #"]), None);
        assert_eq!(line_ends(&["---@type", "---| #", "---| 'ok'"]), Some(BTreeMap::from([(0, 8), (1, 4), (2, 9)])));
    }

    #[test]
    fn a_tail_loses_its_mark() {
        assert_eq!(tail_start("---@return x @ The x.", 12), 15);
        assert_eq!(tail_start("---@return x -- The x.", 12), 16);
        assert_eq!(tail_start("---@return x #The x.", 12), 14);
        assert_eq!(tail_start("---@return x  The x.", 12), 14);
        assert_eq!(tail_start("---@return x", 12), 12);
    }
}
