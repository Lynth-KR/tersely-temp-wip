// SPDX-License-Identifier: MIT AND Apache-2.0 WITH LLVM-exception
//! The lexer of the comment parser of Clang, which cuts the text of a doc comment into tokens.
//!
//! This file ports `CommentLexer.cpp` and `CommentLexer.h` of `clang/lib/AST` and `clang/include/clang/AST` of LLVM at
//! the tag `llvmorg-23.1.7`.
//! The original files are under the Apache License v2.0 with LLVM Exceptions.
//! proseloot changed this port:
//! - The input is the text of the rows of a comment.
//!   `comments/extract` freed it from the markers (`///`, `/**`, `*/`) and from the stars of a C comment.
//!   So `LCS_BeforeComment`, `LCS_BetweenComments`, `findBCPLCommentEnd`, `findCCommentEnd` and
//!   `skipLineStartingDecorations` are out.
//!   The whole text is one comment, and a newline token separates the lines, as in `LCS_InsideCComment`.
//! - A token holds the byte range of its text in the input, and no `SourceLocation` or string.
//! - The unescaped text of `\@` and the resolved character references are out.
//!   These are `resolveHTMLNamedCharacterReference`, `resolveHTMLDecimalCharacterReference`,
//!   `resolveHTMLHexCharacterReference` and `CommentHTMLNamedCharacterReferences.td`.
//!   The text of a row is the same, and a role needs no resolved text.
//!   `&` is a one-byte text token.
//! - A verbatim block ends at its end command with either marker, as Doxygen 1.18.0 does.
//! - `getTypoCorrectCommandInfo` and the reports of the lexer are out.

use super::commands::{CommandInfo, command_named, is_html_tag_name};

/// The kinds of `tok::TokenKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Eof,
    Newline,
    Text,
    UnknownBackslashCommand,
    UnknownAtCommand,
    BackslashCommand,
    AtCommand,
    VerbatimBlockBegin,
    VerbatimBlockLine,
    VerbatimBlockEnd,
    VerbatimLineName,
    VerbatimLineText,
    HtmlStartTag,
    HtmlIdent,
    HtmlEquals,
    HtmlQuotedString,
    HtmlGreater,
    HtmlSlashGreater,
    HtmlEndTag,
}

/// A token of `comments::Token`: its kind, the bytes that it covers, and the command of a known command.
/// A verbatim line token covers its text only, and not the newline that ends it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Token {
    pub(crate) kind: Kind,
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) command: Option<&'static CommandInfo>,
}

/// The states of `Lexer::LexerState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Normal,
    VerbatimBlockFirstLine,
    VerbatimBlockBody,
    VerbatimLineText,
    HtmlStartTag,
    HtmlEndTag,
}

fn is_horizontal_whitespace(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | 0x0c | 0x0b)
}

fn is_vertical_whitespace(byte: u8) -> bool {
    matches!(byte, b'\n' | b'\r')
}

fn is_whitespace(byte: u8) -> bool {
    is_horizontal_whitespace(byte) || is_vertical_whitespace(byte)
}

fn is_command_name_character(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// The lexer reads `src` from the start to the end, and `lex` returns its next token.
pub(crate) struct Lexer<'a> {
    src: &'a [u8],
    ptr: usize,
    state: State,
    /// This holds the marker and the name of the command that ends the verbatim block that the lexer is in.
    verbatim_end: Vec<u8>,
}

impl<'a> Lexer<'a> {
    pub(crate) fn new(src: &'a str) -> Self {
        Self { src: src.as_bytes(), ptr: 0, state: State::Normal, verbatim_end: Vec::new() }
    }

    fn at(&self, index: usize) -> u8 {
        self.src.get(index).copied().unwrap_or(0)
    }

    fn end(&self) -> usize {
        self.src.len()
    }

    /// Follows `formTokenWithChars`: the token covers the bytes up to `tok_end`, and the lexer moves there.
    fn form(&mut self, tok_end: usize, kind: Kind) -> Token {
        let token = Token { kind, start: self.ptr, end: tok_end, command: None };
        self.ptr = tok_end;
        token
    }

    fn form_command(&mut self, tok_end: usize, kind: Kind, command: &'static CommandInfo) -> Token {
        Token { command: Some(command), ..self.form(tok_end, kind) }
    }

    fn skip_horizontal_whitespace(&self, mut at: usize) -> usize {
        while at < self.end() && is_horizontal_whitespace(self.src[at]) {
            at += 1;
        }
        at
    }

    fn skip_whitespace(&self, mut at: usize) -> usize {
        while at < self.end() && is_whitespace(self.src[at]) {
            at += 1;
        }
        at
    }

    fn skip_while(&self, mut at: usize, test: impl Fn(u8) -> bool) -> usize {
        while at < self.end() && test(self.src[at]) {
            at += 1;
        }
        at
    }

    /// Follows `skipNewline`.
    fn skip_newline(&self, at: usize) -> usize {
        if at >= self.end() {
            return at;
        }
        if self.src[at] == b'\r' && self.at(at + 1) == b'\n' { at + 2 } else { at + 1 }
    }

    /// Follows `findNewline`.
    fn find_newline(&self, mut at: usize) -> usize {
        while at < self.end() && !is_vertical_whitespace(self.src[at]) {
            at += 1;
        }
        at
    }

    /// Follows `Lexer::skipTextToken`.
    /// A command does not start inside a double quotation of one line, and a quotation that no quote closes is text.
    fn skip_text_token(&self) -> usize {
        let mut at = self.ptr;
        loop {
            let found = self.src[at..].iter().position(|byte| b"\n\r\\@\"&<".contains(byte));
            let Some(offset) = found else {
                return self.end();
            };
            if self.src[at + offset] != b'"' {
                return at + offset;
            }
            at += offset + 1;
            if let Some(close) = self.src[at..].iter().position(|byte| matches!(byte, b'\n' | b'\r' | b'"'))
                && self.src[at + close] == b'"'
            {
                at += close + 1;
            }
        }
    }

    /// Follows `Lexer::lex` for the state of a comment: the end of the input is the end of the tokens.
    pub(crate) fn lex(&mut self) -> Token {
        if self.ptr >= self.end() {
            return Token { kind: Kind::Eof, start: self.end(), end: self.end(), command: None };
        }
        self.lex_comment_text()
    }

    /// Follows `Lexer::lexCommentText`.
    fn lex_comment_text(&mut self) -> Token {
        match self.state {
            State::Normal => {}
            State::VerbatimBlockFirstLine => return self.lex_verbatim_block_first_line(),
            State::VerbatimBlockBody => return self.lex_verbatim_block_body(),
            State::VerbatimLineText => return self.lex_verbatim_line_text(),
            State::HtmlStartTag => return self.lex_html_start_tag(),
            State::HtmlEndTag => return self.lex_html_end_tag(),
        }
        match self.src[self.ptr] {
            b'\\' | b'@' => self.lex_command(),
            b'&' => self.form(self.ptr + 1, Kind::Text),
            b'<' => {
                let next = self.ptr + 1;
                if next == self.end() {
                    return self.form(next, Kind::Text);
                }
                let byte = self.src[next];
                if byte.is_ascii_alphabetic() {
                    self.setup_and_lex_html_start_tag()
                } else if byte == b'/' {
                    self.setup_and_lex_html_end_tag()
                } else {
                    self.form(next, Kind::Text)
                }
            }
            b'\n' | b'\r' => {
                let next = self.skip_newline(self.ptr);
                self.form(next, Kind::Newline)
            }
            _ => {
                let next = self.skip_text_token();
                self.form(next, Kind::Text)
            }
        }
    }

    /// Follows the `case '\\': case '@':` of `Lexer::lexCommentText`.
    /// A command that starts with a backslash and one that starts with `@` have the same meaning.
    fn lex_command(&mut self) -> Token {
        let marker = self.src[self.ptr];
        let command_kind = if marker == b'@' { Kind::AtCommand } else { Kind::BackslashCommand };
        let mut next = self.ptr + 1;
        if next == self.end() {
            return self.form(next, Kind::Text);
        }
        let byte = self.src[next];
        if b"\\@&$#<>%\".:".contains(&byte) {
            next += 1;
            if byte == b':' && next != self.end() && self.src[next] == b':' {
                next += 1;
            }
            return self.form(next, Kind::Text);
        }
        if !byte.is_ascii_alphabetic() {
            return self.form(next, Kind::Text);
        }
        next = self.skip_while(next, is_command_name_character);
        let mut length = next - (self.ptr + 1);
        // The lexer reads the commands of the LaTeX formulas `\f$ \f( \f) \f[ \f] \f{ \f}` as one command.
        if length == 1
            && self.src[next - 1] == b'f'
            && next != self.end()
            && matches!(self.src[next], b'$' | b'(' | b')' | b'[' | b']' | b'{' | b'}')
        {
            next += 1;
            length += 1;
        }
        let name_start = self.ptr + 1;
        let name = std::str::from_utf8(&self.src[name_start..name_start + length]).unwrap_or("");
        let Some(info) = command_named(name) else {
            let kind = if command_kind == Kind::BackslashCommand {
                Kind::UnknownBackslashCommand
            } else {
                Kind::UnknownAtCommand
            };
            return self.form(next, kind);
        };
        if info.is_verbatim_block {
            return self.setup_and_lex_verbatim_block(next, marker, info);
        }
        if info.is_verbatim_line {
            return self.setup_and_lex_verbatim_line(next, info);
        }
        self.form_command(next, command_kind, info)
    }

    /// Follows `Lexer::setupAndLexVerbatimBlock`.
    fn setup_and_lex_verbatim_block(&mut self, text_begin: usize, marker: u8, info: &'static CommandInfo) -> Token {
        self.verbatim_end.clear();
        self.verbatim_end.push(if marker == b'\\' { b'\\' } else { b'@' });
        self.verbatim_end.extend_from_slice(info.end_name.as_bytes());
        let token = self.form_command(text_begin, Kind::VerbatimBlockBegin, info);
        // A newline that follows the opening command does not start an empty line of the block.
        if self.ptr != self.end() && is_vertical_whitespace(self.src[self.ptr]) {
            self.ptr = self.skip_newline(self.ptr);
            self.state = State::VerbatimBlockBody;
        } else {
            self.state = State::VerbatimBlockFirstLine;
        }
        token
    }

    /// Follows `Lexer::lexVerbatimBlockFirstLine`.
    fn lex_verbatim_block_first_line(&mut self) -> Token {
        loop {
            let newline = self.find_newline(self.ptr);
            let line = &self.src[self.ptr..newline];
            let end_len = self.verbatim_end.len();
            let found = line
                .windows(end_len)
                .position(|window| window[1..] == self.verbatim_end[1..] && matches!(window[0], b'\\' | b'@'));
            let (text_end, next_line) = match found {
                None => (newline, self.skip_newline(newline)),
                Some(0) => {
                    let end = self.ptr + end_len;
                    let name = std::str::from_utf8(&self.src[self.ptr + 1..end]).unwrap_or("");
                    let command = command_named(name);
                    let token = Token { command, ..self.form(end, Kind::VerbatimBlockEnd) };
                    self.state = State::Normal;
                    return token;
                }
                Some(pos) => {
                    let text_end = self.ptr + pos;
                    if self.src[self.ptr..text_end].iter().all(|&byte| is_whitespace(byte)) {
                        self.ptr = text_end;
                        continue;
                    }
                    (text_end, text_end)
                }
            };
            let token = Token { kind: Kind::VerbatimBlockLine, start: self.ptr, end: text_end, command: None };
            self.ptr = next_line;
            self.state = State::VerbatimBlockBody;
            return token;
        }
    }

    /// Follows `Lexer::lexVerbatimBlockBody`.
    fn lex_verbatim_block_body(&mut self) -> Token {
        self.lex_verbatim_block_first_line()
    }

    /// Follows `Lexer::setupAndLexVerbatimLine`.
    fn setup_and_lex_verbatim_line(&mut self, text_begin: usize, info: &'static CommandInfo) -> Token {
        let token = self.form_command(text_begin, Kind::VerbatimLineName, info);
        self.state = State::VerbatimLineText;
        token
    }

    /// Follows `Lexer::lexVerbatimLineText`.
    fn lex_verbatim_line_text(&mut self) -> Token {
        let newline = self.find_newline(self.ptr);
        let token = self.form(newline, Kind::VerbatimLineText);
        self.state = State::Normal;
        token
    }

    /// Follows `Lexer::setupAndLexHTMLStartTag`.
    fn setup_and_lex_html_start_tag(&mut self) -> Token {
        let name_end = self.skip_while(self.ptr + 2, |byte| byte.is_ascii_alphanumeric());
        if !is_html_tag_name(&self.src[self.ptr + 1..name_end]) {
            return self.form(name_end, Kind::Text);
        }
        let token = self.form(name_end, Kind::HtmlStartTag);
        self.ptr = self.skip_horizontal_whitespace(self.ptr);
        if self.ptr == self.end() {
            self.state = State::HtmlStartTag;
            return token;
        }
        let byte = self.src[self.ptr];
        if byte == b'>' || byte == b'/' || is_vertical_whitespace(byte) || byte.is_ascii_alphabetic() {
            self.state = State::HtmlStartTag;
        }
        token
    }

    /// Follows `Lexer::lexHTMLStartTag`, which reads the attributes of a start tag across lines.
    fn lex_html_start_tag(&mut self) -> Token {
        while is_vertical_whitespace(self.at(self.ptr)) && self.ptr < self.end() {
            let before = self.ptr;
            self.ptr = self.skip_newline(self.ptr);
            self.ptr = self.skip_horizontal_whitespace(self.ptr);
            if self.ptr == self.end() {
                // A start tag must end in its own comment, so the lexer leaves it.
                self.state = State::Normal;
                return Token { kind: Kind::Newline, start: before, end: self.ptr, command: None };
            }
        }
        let mut token_end = self.ptr;
        let byte = self.src[self.ptr];
        let token;
        if byte.is_ascii_alphanumeric() {
            token_end = self.skip_while(token_end, |byte| byte.is_ascii_alphanumeric());
            token = self.form(token_end, Kind::HtmlIdent);
        } else {
            match byte {
                b'=' => token = self.form(token_end + 1, Kind::HtmlEquals),
                b'"' | b'\'' => {
                    token_end += 1;
                    while token_end < self.end() && !(self.src[token_end] == byte && self.src[token_end - 1] != b'\\') {
                        token_end += 1;
                    }
                    if token_end != self.end() {
                        token_end += 1;
                    }
                    token = self.form(token_end, Kind::HtmlQuotedString);
                }
                b'>' => {
                    let token = self.form(token_end + 1, Kind::HtmlGreater);
                    self.state = State::Normal;
                    return token;
                }
                b'/' => {
                    token_end += 1;
                    let token = if token_end != self.end() && self.src[token_end] == b'>' {
                        self.form(token_end + 1, Kind::HtmlSlashGreater)
                    } else {
                        self.form(token_end, Kind::Text)
                    };
                    self.state = State::Normal;
                    return token;
                }
                _ => {
                    // The original forms no token here and does not move.
                    // This port leaves the tag.
                    self.state = State::Normal;
                    return self.form(token_end + 1, Kind::Text);
                }
            }
        }
        // The lexer returns to the normal state when no token of a tag follows.
        self.ptr = self.skip_horizontal_whitespace(self.ptr);
        if self.ptr == self.end() {
            return token;
        }
        let next = self.src[self.ptr];
        if !next.is_ascii_alphabetic()
            && !is_vertical_whitespace(next)
            && !matches!(next, b'=' | b'"' | b'\'' | b'>' | b'/')
        {
            self.state = State::Normal;
        }
        token
    }

    /// Follows `Lexer::setupAndLexHTMLEndTag`.
    fn setup_and_lex_html_end_tag(&mut self) -> Token {
        let name_begin = self.skip_whitespace(self.ptr + 2);
        let name_end = self.skip_while(name_begin, |byte| byte.is_ascii_alphanumeric());
        if !is_html_tag_name(&self.src[name_begin..name_end]) {
            return self.form(name_end, Kind::Text);
        }
        let end = self.skip_whitespace(name_end);
        let token = self.form(end, Kind::HtmlEndTag);
        if self.ptr != self.end() && self.src[self.ptr] == b'>' {
            self.state = State::HtmlEndTag;
        }
        token
    }

    /// Follows `Lexer::lexHTMLEndTag`.
    fn lex_html_end_tag(&mut self) -> Token {
        let token = self.form(self.ptr + 1, Kind::HtmlGreater);
        self.state = State::Normal;
        token
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<(Kind, &str)> {
        let mut lexer = Lexer::new(src);
        let mut out = Vec::new();
        loop {
            let token = lexer.lex();
            if token.kind == Kind::Eof {
                return out;
            }
            out.push((token.kind, &src[token.start..token.end]));
        }
    }

    #[test]
    fn a_command_with_a_backslash_and_one_with_an_at_sign_read_the_same() {
        // `Lexer::lexCommentText`: `\\` and `@` give `backslash_command` and `at_command` with the same command.
        let tokens = kinds("\\brief a @brief b");
        assert_eq!(tokens[0], (Kind::BackslashCommand, "\\brief"));
        assert_eq!(tokens[2], (Kind::AtCommand, "@brief"));
    }

    #[test]
    fn an_escape_is_text_and_an_unknown_command_is_unknown() {
        // The escape characters of `lexCommentText` and `unknown_backslash_command`.
        assert_eq!(kinds("\\@x")[0], (Kind::Text, "\\@"));
        assert_eq!(kinds("\\::x")[0], (Kind::Text, "\\::"));
        assert_eq!(kinds("\\nosuchcommand x")[0], (Kind::UnknownBackslashCommand, "\\nosuchcommand"));
        assert_eq!(kinds("@ x")[0], (Kind::Text, "@"));
    }

    #[test]
    fn a_verbatim_block_takes_each_line_up_to_its_end_command() {
        // `setupAndLexVerbatimBlock` skips the newline after the begin command, and `lexVerbatimBlockFirstLine` ends
        // it.
        let tokens = kinds("\\code\nint x;\n\n  y\n\\endcode text");
        assert_eq!(tokens[0], (Kind::VerbatimBlockBegin, "\\code"));
        assert_eq!(tokens[1], (Kind::VerbatimBlockLine, "int x;"));
        assert_eq!(tokens[2], (Kind::VerbatimBlockLine, ""));
        assert_eq!(tokens[3], (Kind::VerbatimBlockLine, "  y"));
        assert_eq!(tokens[4], (Kind::VerbatimBlockEnd, "\\endcode"));
        assert_eq!(tokens[5], (Kind::Text, " text"));
    }

    #[test]
    fn an_end_command_of_the_other_marker_ends_the_block() {
        // `setupAndLexVerbatimBlock` stores the marker of the begin command in `VerbatimBlockEndCommandName`.
        // Doxygen 1.18.0 ends a `\code` block at `@endcode`, so this port takes both markers.
        let tokens = kinds("@code\nx\n\\endcode\n@endcode");
        assert_eq!(tokens[2], (Kind::VerbatimBlockEnd, "\\endcode"));
        assert_eq!(tokens[3], (Kind::Newline, "\n"));
    }

    #[test]
    fn a_formula_command_is_one_verbatim_block() {
        // The hard-coded `\f$` of `lexCommentText`.
        let tokens = kinds("a \\f$ x \\f$ b");
        assert_eq!(tokens[1], (Kind::VerbatimBlockBegin, "\\f$"));
        assert_eq!(tokens[2], (Kind::VerbatimBlockLine, " x "));
        assert_eq!(tokens[3], (Kind::VerbatimBlockEnd, "\\f$"));
    }

    #[test]
    fn a_verbatim_line_command_takes_the_rest_of_the_line() {
        // `setupAndLexVerbatimLine` and `lexVerbatimLineText`.
        let tokens = kinds("\\section a Title\nnext");
        assert_eq!(tokens[0], (Kind::VerbatimLineName, "\\section"));
        assert_eq!(tokens[1], (Kind::VerbatimLineText, " a Title"));
        assert_eq!(tokens[2], (Kind::Newline, "\n"));
    }

    #[test]
    fn a_double_quotation_of_one_line_hides_a_command() {
        // The comment on `skipTextToken`: Doxygen reads no command in a quotation of one line.
        assert_eq!(kinds("\"a \\b c\" \\b d").iter().filter(|(kind, _)| *kind == Kind::BackslashCommand).count(), 1);
        assert_eq!(kinds("\"a \\b c").iter().filter(|(kind, _)| *kind == Kind::BackslashCommand).count(), 1);
    }

    #[test]
    fn html_tags_are_tokens_and_other_angles_are_text() {
        // `setupAndLexHTMLStartTag`, `lexHTMLStartTag` and `setupAndLexHTMLEndTag`.
        let tokens = kinds("<a href=\"x\">t</a> <T> a<b");
        assert_eq!(tokens[0], (Kind::HtmlStartTag, "<a"));
        assert_eq!(tokens[1], (Kind::HtmlIdent, "href"));
        assert_eq!(tokens[2], (Kind::HtmlEquals, "="));
        assert_eq!(tokens[3], (Kind::HtmlQuotedString, "\"x\""));
        assert_eq!(tokens[4], (Kind::HtmlGreater, ">"));
        assert_eq!(tokens[6], (Kind::HtmlEndTag, "</a"));
        assert_eq!(tokens[7], (Kind::HtmlGreater, ">"));
        assert_eq!(tokens.iter().filter(|(kind, _)| *kind == Kind::HtmlStartTag).count(), 2);
    }

    #[test]
    fn a_start_tag_goes_on_in_the_next_line() {
        // `lexHTMLStartTag` skips the newlines inside a start tag.
        let tokens = kinds("<a\n  href=\"x\">");
        assert_eq!(
            tokens.iter().map(|(kind, _)| *kind).collect::<Vec<_>>(),
            [Kind::HtmlStartTag, Kind::HtmlIdent, Kind::HtmlEquals, Kind::HtmlQuotedString, Kind::HtmlGreater]
        );
    }
}
