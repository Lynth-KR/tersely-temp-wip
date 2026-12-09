// SPDX-License-Identifier: MIT
//! This module ports the annotation parser of `LuaLS`, `script/parser/luadoc.lua`.
//!
//! The port keeps the state machine of the original.
//! It has a token list with a cursor, the slide of a type to the next comment line, and the `---|` lines after a type.
//! It gives the consumed end of each comment line, and the reader decides the roles from it.
//! A function here carries the name of the function of the original that it follows.

use std::sync::LazyLock;

use regex::Regex;

/// A token kind of the `Token` rule of `Parser` in `luadoc.lua`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Name,
    Integer,
    Str,
    Code,
    Symbol,
}

#[derive(Clone, Debug)]
struct Token {
    kind: Kind,
    text: String,
    start: usize,
    end: usize,
}

/// Reports whether `byte` is a space of the `s` set of `Parser`: `m.S' \t\v\f'`.
fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | 0x0b | 0x0c)
}

/// Reports whether `byte` is a Lua `%s` character, which `trimTailComment` and `util.trim` use.
fn is_lua_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// Reports whether `byte` can start a `name` of `Parser`: `m.R('az', 'AZ', '09', '\x80\xff') + m.S('_')`.
fn name_start(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80
}

/// Reports whether `byte` can continue a `name` of `Parser`: the start set and `m.S('_.*-')`.
fn name_part(byte: u8) -> bool {
    name_start(byte) || matches!(byte, b'.' | b'*' | b'-')
}

/// Returns the length of the escape that `Esc` and `EChar` of `Parser` read after a backslash, or `None`.
fn escape_len(rest: &[u8]) -> Option<usize> {
    match rest.first()? {
        b'a' | b'b' | b'f' | b'n' | b'r' | b't' | b'v' | b'\\' | b'"' | b'\'' => Some(1),
        b'z' => Some(1 + rest[1..].iter().take_while(|&&b| is_space(b)).count()),
        b'x' => (rest.len() >= 3 && rest[1].is_ascii_hexdigit() && rest[2].is_ascii_hexdigit()).then_some(3),
        b'0'..=b'9' => Some(rest.iter().take(3).take_while(|b| b.is_ascii_digit()).count()),
        b'u' => {
            if rest.get(1) != Some(&b'{') {
                return None;
            }
            let digits = rest[2..].iter().take_while(|b| b.is_ascii_hexdigit()).count();
            (rest.get(2 + digits) == Some(&b'}')).then_some(3 + digits)
        }
        _ => None,
    }
}

/// Returns the end of the quoted string at `start`: the `StringDef` rule reads a closing quote when there is one.
fn quoted_end(text: &str, start: usize) -> usize {
    let bytes = text.as_bytes();
    let quote = bytes[start];
    let mut at = start + 1;
    while at < bytes.len() {
        if bytes[at] == b'\\'
            && let Some(length) = escape_len(&bytes[at + 1..])
        {
            at += 1 + length;
            continue;
        }
        if bytes[at] == quote {
            return at + 1;
        }
        at += 1;
    }
    bytes.len()
}

/// Returns the end of the long string at `start`, or `None` when no `[` `=`* `[` opens there.
fn long_end(text: &str, start: usize) -> Option<usize> {
    let rest = &text[start..];
    let equals = rest[1..].bytes().take_while(|&b| b == b'=').count();
    if rest.as_bytes().get(1 + equals) != Some(&b'[') {
        return None;
    }
    let close = format!("]{}]", "=".repeat(equals));
    let body = start + 2 + equals;
    Some(text[body..].find(&close).map_or(text.len(), |at| body + at + close.len()))
}

/// Returns the token that starts at `at`, which follows the rule `Token` of `Parser` in `luadoc.lua`.
fn token_at(text: &str, at: usize) -> Option<(Kind, usize)> {
    let bytes = text.as_bytes();
    let byte = bytes[at];
    // `Integer <- {'-'? [0-9]+} !'.'`
    let digits_at = at + usize::from(byte == b'-');
    let digits = bytes[digits_at..].iter().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0 && bytes.get(digits_at + digits) != Some(&b'.') {
        return Some((Kind::Integer, digits_at + digits));
    }
    // `Name <- {%name}`
    if name_start(byte) {
        let length = bytes[at..].iter().take_while(|&&b| name_part(b)).count();
        return Some((Kind::Name, at + length));
    }
    // `String <- StringDef`
    if byte == b'"' || byte == b'\'' {
        return Some((Kind::Str, quoted_end(text, at)));
    }
    if byte == b'['
        && let Some(end) = long_end(text, at)
    {
        return Some((Kind::Str, end));
    }
    // `Code <- '`' (!'`' .)* '`'`
    if byte == b'`' {
        return text[at + 1..].find('`').map(|close| (Kind::Code, at + 1 + close + 1));
    }
    // `Symbol`
    let rest = &text[at..];
    let length = match byte {
        b':' | b'|' | b',' | b';' | b'<' | b'>' | b'(' | b')' | b'?' | b'+' | b'#' | b'{' | b'}' | b'*' | b']' => 1,
        b'[' => {
            if rest.starts_with("[]") {
                2
            } else {
                1
            }
        }
        b'.' => {
            if rest.starts_with("...") {
                3
            } else if rest.starts_with("..") {
                return None;
            } else {
                1
            }
        }
        b'-' => {
            if rest.starts_with("--") {
                return None;
            }
            1
        }
        _ => return None,
    };
    Some((Kind::Symbol, at + length))
}

/// Splits `text` from `from` into tokens as `Main <- (Token / Sp)*` does.
/// It stops at the first character that no token starts with.
fn tokenize(text: &str, from: usize) -> Vec<Token> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut at = from;
    while at < bytes.len() {
        if is_space(bytes[at]) {
            at += 1;
            continue;
        }
        let Some((kind, end)) = token_at(text, at) else {
            break;
        };
        tokens.push(Token { kind, text: text[at..end].to_string(), start: at, end });
        at = end;
    }
    tokens
}

/// Returns the name of the annotation that starts after the `@` in `text`, as `convertTokens` reads it.
pub(super) fn tag_name(text: &str) -> Option<String> {
    let first = tokenize(text, 0).into_iter().next()?;
    (first.kind == Kind::Name).then_some(first.text)
}

static HEAD_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A-[ \t\x0b\x0c\r]*@"));
static RESUME_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A-[ \t\x0b\x0c\r]*\|"));

/// Returns the length of the head of an annotation in `text`.
/// `text` is the comment text with its first dash, and `headPos` in `buildLuaDoc` matches it as `^%-%s*@`.
pub(super) fn head_len(text: &str) -> Option<usize> {
    HEAD_RE.find(text).map(|found| found.end())
}

/// What the parse of one annotation consumed.
pub(super) struct Parsed {
    /// The name of the annotation that `docSwitch` got, whether it has a case or not.
    pub(super) name: String,
    /// `docSwitch` gave a result.
    /// When it did not, `buildLuaDoc` makes a plain comment of the line.
    pub(super) ok: bool,
    /// The annotation `source` takes the rest of its line as the path.
    pub(super) whole: bool,
    /// The end of the consumed text in the line of each row, `None` for a row that the parse did not reach.
    /// `buildLuaDoc` keeps no tail comment: the finish of the annotation is not in its first line.
    pub(super) dropped: bool,
    pub(super) ends: Vec<Option<usize>>,
    /// The rows that hold a `---|` value.
    pub(super) values: Vec<bool>,
}

struct Parser<'a> {
    lines: &'a [String],
    numbers: &'a [usize],
    tokens: Vec<Token>,
    /// This is `Ci`, the count of tokens that the parse consumed.
    cursor: usize,
    row: usize,
    /// This is `Offset`.
    base: usize,
    /// This is `ci` of `luadoc`: the index of the next comment.
    next: usize,
    /// This is `lockResume`.
    lock: bool,
    /// This is the `firstFinish` of the last type that `parseType` parsed.
    first_finish: Place,
    /// This is the finish that `buildLuaDoc` reads from `firstFinish` when the annotation has one.
    finish_at: Option<Place>,
    ends: Vec<Option<usize>>,
    values: Vec<bool>,
}

type Place = (usize, usize);

impl Parser<'_> {
    /// Ports `parseTokens`.
    fn parse_tokens(&mut self, row: usize, from: usize, until: Option<usize>) {
        self.flush();
        let line = &self.lines[row];
        let line = &line[..until.unwrap_or(line.len())];
        self.tokens = tokenize(line, from);
        self.cursor = 0;
        self.row = row;
        self.base = from;
        let end = &mut self.ends[row];
        *end = Some(end.map_or(from, |old| old.max(from)));
    }

    /// Records the end of the last consumed token of the row.
    fn flush(&mut self) {
        if self.cursor > 0
            && let Some(token) = self.tokens.get(self.cursor - 1)
        {
            let end = &mut self.ends[self.row];
            *end = Some(end.map_or(token.end, |old| old.max(token.end)));
        }
    }

    /// Ports `peekToken` for the token at `offset`.
    fn peek(&self, offset: usize) -> Option<&Token> {
        self.tokens.get((self.cursor + offset).checked_sub(1)?)
    }

    /// Ports `nextToken`.
    fn next_token(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.cursor)?.clone();
        self.cursor += 1;
        Some(token)
    }

    /// Ports `checkToken('symbol', symbol, 1)`.
    fn symbol(&self, symbol: &str) -> bool {
        self.peek(1).is_some_and(|token| token.kind == Kind::Symbol && token.text == symbol)
    }

    /// Ports `checkToken('name', name, 1)`.
    fn name(&self, name: &str) -> bool {
        self.peek(1).is_some_and(|token| token.kind == Kind::Name && token.text == name)
    }

    /// Ports `nextSymbolOrError`.
    fn symbol_or_error(&mut self, symbol: &str) -> bool {
        if self.symbol(symbol) {
            self.next_token();
            return true;
        }
        false
    }

    fn eat(&mut self, symbol: &str) -> bool {
        self.symbol_or_error(symbol)
    }

    fn finish(&self) -> Place {
        match self.cursor.checked_sub(1).and_then(|index| self.tokens.get(index)) {
            Some(token) => (self.row, token.end),
            None => (self.row, self.base),
        }
    }

    /// Ports `try`.
    fn attempt(&mut self, callback: impl FnOnce(&mut Self) -> bool) -> bool {
        let save = self.cursor;
        let found = callback(self);
        if !found {
            self.cursor = save;
        }
        found
    }

    /// Ports `parseName`.
    fn parse_name(&mut self) -> Option<Token> {
        if self.peek(1)?.kind != Kind::Name {
            return None;
        }
        self.next_token()
    }

    /// Ports `parseDots`.
    fn parse_dots(&mut self) -> bool {
        self.eat("...")
    }

    /// Ports `parseDocAttr`.
    fn parse_doc_attr(&mut self) -> bool {
        if !self.eat("(") {
            return false;
        }
        loop {
            if self.eat(",") {
                continue;
            }
            if self.parse_name().is_none() {
                break;
            }
        }
        self.symbol_or_error(")");
        true
    }

    /// Ports `parseIndexField`, which returns the type that it parses.
    fn parse_index_field(&mut self) -> bool {
        if !self.eat("[") {
            return false;
        }
        let found = self.parse_type();
        self.symbol_or_error("]");
        found
    }

    /// Ports `slideToNextLine`.
    fn slide_to_next_line(&mut self) {
        if self.peek(1).is_some() {
            return;
        }
        let Some(next_number) = self.numbers.get(self.next) else {
            return;
        };
        let Some(current) = self.next.checked_sub(1) else {
            return;
        };
        if self.numbers[current] + 1 != *next_number {
            return;
        }
        let row = self.next;
        let line = &self.lines[row];
        if !line.starts_with('-') || head_len(line).is_some() {
            return;
        }
        self.next += 1;
        self.parse_tokens(row, 1, None);
    }

    /// Ports `parseTable`.
    fn parse_table(&mut self) -> bool {
        if !self.eat("{") {
            return false;
        }
        loop {
            self.slide_to_next_line();
            if self.eat("}") {
                break;
            }
            let need_close_paren = self.eat("(");
            if self.parse_name().is_none() && !self.parse_index_field() {
                break;
            }
            self.eat("?");
            if !self.symbol_or_error(":") {
                break;
            }
            if !self.parse_type() {
                break;
            }
            if need_close_paren {
                self.symbol_or_error(")");
            }
            if !self.eat(",") && !self.eat(";") {
                self.symbol_or_error("}");
                break;
            }
        }
        true
    }

    /// Ports `parseTuple`.
    fn parse_tuple(&mut self) -> bool {
        if !self.eat("[") {
            return false;
        }
        loop {
            self.slide_to_next_line();
            if self.eat("]") {
                break;
            }
            let need_close_paren = self.eat("(");
            if !self.parse_type() {
                break;
            }
            if need_close_paren {
                self.symbol_or_error(")");
            }
            if !self.eat(",") && !self.eat(";") {
                self.symbol_or_error("]");
                break;
            }
        }
        true
    }

    /// Ports `parseSigns`.
    fn parse_signs(&mut self) -> bool {
        if !self.eat("<") {
            return false;
        }
        loop {
            if self.parse_name().is_none() {
                break;
            }
            if !self.eat(",") {
                break;
            }
        }
        self.symbol_or_error(">");
        true
    }

    /// Ports `parseTypeUnitFunction`.
    fn parse_type_unit_function(&mut self) -> bool {
        if !self.name("fun") {
            return false;
        }
        self.next_token();
        self.parse_signs();
        if !self.symbol_or_error("(") {
            return false;
        }
        loop {
            self.slide_to_next_line();
            if self.eat(")") {
                break;
            }
            if self.parse_name().is_none() && !self.parse_dots() {
                break;
            }
            self.eat("?");
            if self.eat(":") {
                self.parse_type();
            }
            if !self.eat(",") {
                self.symbol_or_error(")");
                break;
            }
        }
        self.slide_to_next_line();
        if self.eat(":") {
            self.slide_to_next_line();
            let need_close_paren = self.eat("(");
            loop {
                self.slide_to_next_line();
                self.attempt(|parser| {
                    if parser.parse_name().is_none() && !parser.parse_dots() {
                        return false;
                    }
                    parser.eat(":")
                });
                if !self.parse_type() {
                    break;
                }
                self.eat("?");
                if !self.eat(",") {
                    break;
                }
            }
            if need_close_paren {
                self.symbol_or_error(")");
            }
        }
        true
    }

    /// Ports `parseFunction`.
    fn parse_function(&mut self) -> bool {
        let content = self.peek(1).map(|token| token.text.clone());
        if self.name("async") {
            self.next_token();
            if self.name("fun") && self.parse_type_unit() {
                return true;
            }
        }
        if content.as_deref() == Some("fun") {
            return self.parse_type_unit_function();
        }
        false
    }

    /// Ports `parseTypeUnitArray`.
    fn parse_type_unit_array(&mut self) -> bool {
        self.eat("[]")
    }

    /// Ports `parseTypeUnitSign`.
    fn parse_type_unit_sign(&mut self) -> bool {
        if !self.eat("<") {
            return false;
        }
        loop {
            if !self.parse_type() {
                break;
            }
            if !self.eat(",") {
                break;
            }
        }
        self.symbol_or_error(">");
        true
    }

    /// Ports `parseString`, `parseInteger` and `parseBoolean`.
    fn parse_literal(&mut self) -> bool {
        let Some(token) = self.peek(1) else {
            return false;
        };
        let found = match token.kind {
            Kind::Str | Kind::Integer => true,
            Kind::Name => token.text == "true" || token.text == "false",
            _ => false,
        };
        if found {
            self.next_token();
        }
        found
    }

    /// Ports `parseParen`, which returns the type that it parses.
    fn parse_paren(&mut self) -> bool {
        if !self.eat("(") {
            return false;
        }
        let found = self.parse_type();
        self.symbol_or_error(")");
        found
    }

    /// Ports `parseCodePattern`.
    fn parse_code_pattern(&mut self) -> bool {
        let Some(first) = self.peek(1) else {
            return false;
        };
        if first.kind != Kind::Name && first.kind != Kind::Code {
            return false;
        }
        let mut has_code = first.kind == Kind::Code;
        let mut index = 1;
        loop {
            index += 1;
            let (Some(previous), Some(following)) = (self.peek(index - 1), self.peek(index)) else {
                break;
            };
            if previous.end != following.start {
                break;
            }
            match following.kind {
                Kind::Name => {}
                Kind::Code => {
                    if has_code {
                        break;
                    }
                    has_code = true;
                }
                _ if has_code => {
                    let joins = following.kind == Kind::Integer
                        || (following.kind == Kind::Symbol && matches!(following.text.as_str(), "." | "*" | "-"));
                    if !joins {
                        break;
                    }
                }
                _ => break,
            }
        }
        if !has_code {
            return false;
        }
        for _ in 0..index - 1 {
            self.next_token();
        }
        true
    }

    /// Ports `parseTypeUnit`.
    fn parse_type_unit(&mut self) -> bool {
        let found = self.parse_function()
            || self.parse_table()
            || self.parse_tuple()
            || self.parse_literal()
            || self.parse_paren()
            || self.parse_code_pattern();
        if !found && self.parse_name().is_none() && !self.parse_dots() {
            return false;
        }
        while self.parse_type_unit_sign() {}
        while self.parse_type_unit_array() {}
        true
    }

    /// Ports `parseResume`.
    fn parse_resume(&mut self) -> bool {
        self.eat(">");
        self.eat("+");
        self.parse_type_unit()
    }

    /// Ports `pushResume`, the closure inside `parseType`.
    /// `line` is the line number of the end of the type.
    fn push_resume(&mut self, line: &mut usize, count: &mut usize) -> bool {
        for offset in 0..=100 {
            let index = self.next + offset;
            let Some(text) = self.lines.get(index) else {
                return false;
            };
            if *line + offset + 1 < self.numbers[index] {
                return false;
            }
            if head_len(text).is_some() {
                return false;
            }
            let Some(head) = RESUME_RE.find(text).map(|found| found.end()) else {
                continue;
            };
            self.next = index + 1;
            *line += offset + 1;
            // `nextComm.text:find('#', #resumeHead + 1)` cuts the substring at the `#`, and the substring holds it.
            let until = text[head..].find('#').map_or(text.len(), |at| head + at + 1);
            self.values[index] = true;
            self.parse_tokens(index, head, Some(until));
            if self.parse_resume() {
                *count += 1;
            } else {
                // The value is no type, so the row holds no comment and the parse drops the rest of it.
                self.values[index] = false;
                self.ends[index] = Some(text.len());
            }
            return true;
        }
        false
    }

    /// Ports `parseType`, which returns whether the type has a unit.
    fn parse_type(&mut self) -> bool {
        let mut count = 0;
        while self.parse_type_unit() {
            count += 1;
            if !self.eat("|") {
                break;
            }
        }
        self.eat("?");
        let (row, _) = self.finish();
        self.first_finish = self.finish();
        let mut line = self.numbers[row];
        if !self.lock {
            self.lock = true;
            while self.push_resume(&mut line, &mut count) {}
            self.lock = false;
        }
        count > 0
    }

    /// Ports the `case` `class` of `docSwitch`.
    fn tag_class(&mut self) -> bool {
        self.parse_doc_attr();
        if self.parse_name().is_none() {
            return false;
        }
        self.parse_signs();
        if !self.eat(":") {
            return true;
        }
        loop {
            let is_name = self.parse_name().is_some();
            if !is_name && !self.parse_table() && !self.parse_tuple() {
                return true;
            }
            if is_name {
                self.parse_type_unit_sign();
            }
            if !self.eat(",") {
                return true;
            }
        }
    }

    /// Ports the `case` `return` of `docSwitch`.
    fn tag_return(&mut self) -> bool {
        let mut count = 0;
        loop {
            let dots = self.symbol("...");
            if !self.parse_type() {
                break;
            }
            self.eat("?");
            if !dots && self.parse_name().is_none() {
                self.parse_dots();
            }
            count += 1;
            if !self.eat(",") {
                break;
            }
        }
        count > 0
    }

    /// Ports the `case` `field` of `docSwitch`.
    fn tag_field(&mut self) -> bool {
        self.attempt(|parser| {
            let Some(token) = parser.next_token() else {
                return false;
            };
            if token.kind != Kind::Name
                || !matches!(token.text.as_str(), "public" | "protected" | "private" | "package")
            {
                return false;
            }
            let second = parser.peek(1).map(|token| token.kind);
            let third = parser.peek(2);
            !(second == Some(Kind::Name) && third.is_none())
        });
        if self.parse_name().is_none() && !self.parse_index_field() {
            return false;
        }
        self.eat("?");
        self.parse_type()
    }

    /// Ports the `case` `version` of `docSwitch`.
    fn tag_version(&mut self) -> bool {
        let mut versions = 0;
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
            versions += 1;
            if !self.eat(",") {
                break;
            }
        }
        versions > 0
    }

    /// Ports the `case` `cast` of `docSwitch`.
    fn tag_cast(&mut self) -> bool {
        if self.parse_name().is_none() {
            return true;
        }
        loop {
            if !self.eat("+") {
                self.eat("-");
            }
            if !self.eat("?") {
                self.parse_type();
            }
            if !self.eat(",") {
                return true;
            }
        }
    }

    /// Ports the `case` `operator` of `docSwitch`.
    fn tag_operator(&mut self) -> bool {
        if self.parse_name().is_none() {
            return false;
        }
        if self.eat("(") && !self.eat(")") {
            self.parse_type();
            self.symbol_or_error(")");
        }
        self.symbol_or_error(":");
        self.parse_type();
        true
    }

    /// Ports the `case` `diagnostic` of `docSwitch`.
    fn tag_diagnostic(&mut self) -> bool {
        if self.next_token().is_none_or(|token| token.kind != Kind::Name) {
            return false;
        }
        if self.eat(":") {
            loop {
                if self.parse_name().is_none() || !self.eat(",") {
                    break;
                }
            }
        }
        true
    }

    /// Ports the other `case`s of `docSwitch`.
    fn tag(&mut self, name: &str) -> bool {
        match name {
            "class" => self.tag_class(),
            "type" => {
                if !self.parse_type() {
                    return false;
                }
                self.finish_at = Some(self.first_finish);
                while self.eat(",") {
                    if self.parse_type() {
                        self.finish_at = Some(self.first_finish);
                    }
                }
                true
            }
            "alias" => {
                self.parse_doc_attr();
                if self.parse_name().is_none() {
                    return false;
                }
                self.parse_signs();
                self.parse_type()
            }
            "param" => {
                if self.parse_name().is_none() && !self.parse_dots() {
                    return false;
                }
                self.eat("?");
                let typed = self.parse_type();
                self.finish_at = Some(if typed { self.first_finish } else { self.finish() });
                true
            }
            "return" => self.tag_return(),
            "field" => self.tag_field(),
            "generic" => loop {
                if self.parse_name().is_none() {
                    return false;
                }
                if self.eat(":") {
                    self.parse_type();
                }
                if !self.eat(",") {
                    return true;
                }
            },
            "vararg" => self.parse_type(),
            "overload" => {
                let Some(token) = self.peek(1) else {
                    return false;
                };
                if token.kind != Kind::Name || (token.text != "fun" && token.text != "async") {
                    return false;
                }
                self.parse_function()
            }
            "deprecated" | "async" | "nodiscard" | "private" | "protected" | "public" | "package" => true,
            "meta" => {
                self.parse_name();
                true
            }
            "version" => self.tag_version(),
            "see" => self.parse_name().is_some(),
            "diagnostic" => self.tag_diagnostic(),
            "module" => {
                if self.peek(1).is_some_and(|token| token.kind == Kind::Str) {
                    self.next_token();
                }
                true
            }
            "as" => {
                self.parse_type();
                true
            }
            "cast" => self.tag_cast(),
            "operator" => self.tag_operator(),
            "enum" => {
                self.parse_doc_attr();
                self.parse_name().is_some()
            }
            _ => false,
        }
    }
}

/// Parses the annotation in row `row`, as `buildLuaDoc` and `convertTokens` do.
/// It returns `None` when the row has no `@` after its first dash.
/// `lines` holds the text of each comment row after its comment marker.
/// One char leads each text: the dash or the space that `comment.text` has.
/// `numbers` holds the line numbers.
pub(super) fn annotation(lines: &[String], numbers: &[usize], row: usize) -> Option<Parsed> {
    let from = head_len(&lines[row])?;
    let mut parser = Parser {
        lines,
        numbers,
        tokens: Vec::new(),
        cursor: 0,
        row,
        base: from,
        next: row + 1,
        lock: false,
        first_finish: (row, from),
        finish_at: None,
        ends: vec![None; lines.len()],
        values: vec![false; lines.len()],
    };
    parser.parse_tokens(row, from, None);
    let first = parser.next_token();
    let name = first.as_ref().map_or_else(String::new, |token| token.text.clone());
    let mut whole = false;
    let ok = match first {
        Some(token) if token.kind == Kind::Name => {
            if name == "source" {
                // In the `docSwitch` case `source`, the rest of the line is the path.
                whole = !lines[row][token.end..].trim().is_empty();
                whole
            } else {
                let ok = parser.tag(&name);
                // `see` and `version` take a reference and a version.
                // `LuaLS` shows the text after them as a comment.
                // Tersely reads a tag whose value is a reference, a version or a name as markup (ADR 22).
                whole = ok && matches!(name.as_str(), "see" | "version");
                ok
            }
        }
        _ => false,
    };
    let dropped = parser.finish_at.unwrap_or_else(|| parser.finish()).0 > row;
    parser.flush();
    Some(Parsed { name, ok, whole, dropped, ends: parser.ends, values: parser.values })
}

/// Returns the byte where the prose of a tail comment starts in `line`, after the consumed end `from`.
/// `buildLuaDoc` and `trimTailComment` cut the tail so.
/// It returns `line.len()` when the tail is empty.
pub(super) fn tail_start(line: &str, from: usize) -> usize {
    let bytes = line.as_bytes();
    let skip = |mut at: usize| {
        while at < bytes.len() && is_lua_space(bytes[at]) {
            at += 1;
        }
        at
    };
    let begin = skip(from.min(bytes.len()));
    if begin >= bytes.len() {
        return bytes.len();
    }
    // `trimTailComment` removes one of `@`, `#` and `--` that leads the text.
    let rest = &line[begin..];
    if rest.starts_with("--") {
        skip(begin + 2)
    } else if rest.starts_with(['@', '#']) {
        skip(begin + 1)
    } else {
        begin
    }
}

/// Returns the byte where the comment of a `---|` value starts in `line`.
/// `pushResume` matches `%s*#?%s*(.+)` from the second char after the end of the value.
pub(super) fn value_tail_start(line: &str, from: usize) -> usize {
    let bytes = line.as_bytes();
    let mut at = line[from.min(line.len())..].chars().next().map_or(line.len(), |ch| from + ch.len_utf8());
    while at < bytes.len() && is_lua_space(bytes[at]) {
        at += 1;
    }
    if bytes.get(at) == Some(&b'#') {
        at += 1;
    }
    while at < bytes.len() && is_lua_space(bytes[at]) {
        at += 1;
    }
    at.min(bytes.len())
}

/// Returns the lengths of the opening and the closing quotes of `text` when it is one string literal.
/// `trimTailComment` passes such a comment to `compile` with the type `String`, which removes the quotes.
pub(super) fn quoted_span(text: &str) -> Option<(usize, usize)> {
    let body = text.trim_end_matches(|ch: char| u8::try_from(ch).is_ok_and(is_lua_space));
    let first = *body.as_bytes().first()?;
    if (first == b'"' || first == b'\'')
        && body.len() > 1
        && quoted_end(body, 0) == body.len()
        && body.as_bytes().last() == Some(&first)
    {
        return Some((1, 1));
    }
    if first == b'['
        && let Some(end) = long_end(body, 0)
        && end == body.len()
    {
        let equals = body[1..].bytes().take_while(|&b| b == b'=').count();
        return Some((2 + equals, 2 + equals));
    }
    None
}
