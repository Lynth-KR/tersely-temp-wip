// SPDX-License-Identifier: MIT AND Apache-2.0 WITH LLVM-exception
//! The parser of the comment parser of Clang, which cuts the tokens of a doc comment into blocks.
//!
//! This file ports `CommentParser.cpp` and `CommentParser.h` of `clang/lib/AST` and `clang/include/clang/AST` of LLVM
//! at the tag `llvmorg-23.1.7`.
//! It ports the nodes that the actions of `CommentSema.cpp` build too.
//! The original files are under the Apache License v2.0 with LLVM Exceptions.
//! Tersely changed this port:
//! - The lexer runs first and gives all tokens, because its state does not depend on the parser.
//!   `consumeToken`, `putBack` and `MoreLATokens` become an index into the tokens.
//!   A token that the retokenizer read in part gets its new start in place (`putBackLeftoverTokens`).
//! - The nodes of `Comment.h` are the spans that the roles need: `Block` and `Inline`.
//!   `Sema` checks a command against the declaration that the comment documents and reports a finding.
//!   This port drops these checks: `checkReturnsCommand`, `resolveParamCommandIndexes`, `checkDeprecatedCommand` and
//!   the rest.
//!   The semantic part of `actOnParamCommandDirectionArg` is out too.
//!   A direction `[in]` of `\param` is the first argument of the command, as `parseParamCommandArgs` reads it.
//! - An argument has the byte range of its text.
//!   The word of `lexWord` keeps the characters that the retokenizer reads across a skipped newline.

use super::commands::CommandInfo;
use super::lexer::{Kind, Lexer, Token};

/// A range of bytes of the text that the parser reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Span {
    pub(crate) start: usize,
    pub(crate) end: usize,
}

/// A part of a paragraph: `InlineContentComment`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Inline {
    /// A `TextComment`, or an `InlineCommandComment` of a command that the table lacks.
    Text(Span),
    /// An `InlineCommandComment` with the words that it takes.
    /// A verbatim block end command with no block, which `parseParagraphOrBlockCommand` skips, is one of these.
    Command { name: Span, command: &'static CommandInfo, args: Vec<Span> },
    /// An `HTMLStartTagComment` or an `HTMLEndTagComment`, from the tag to its `>`.
    Html(Span),
}

/// A block of the comment: `BlockContentComment`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Block {
    /// A `ParagraphComment`.
    Paragraph(Vec<Inline>),
    /// A `BlockCommandComment`, a `ParamCommandComment` or a `TParamCommandComment`, with its arguments and paragraph.
    Command { name: Span, command: &'static CommandInfo, args: Vec<Span>, paragraph: Vec<Inline> },
    /// A `VerbatimBlockComment`: the begin command, the lines, and the end command when the comment has one.
    Verbatim { name: Span, command: &'static CommandInfo, lines: Vec<Span>, end: Option<Span> },
    /// A `VerbatimLineComment`: the command, and the text to the end of the line.
    Line { name: Span, command: &'static CommandInfo, text: Span },
}

/// Parses `text` as the body of a doc comment: `Parser::parseFullComment`.
pub(crate) fn parse(text: &str) -> Vec<Block> {
    let mut lexer = Lexer::new(text);
    let mut toks = Vec::new();
    loop {
        let token = lexer.lex();
        toks.push(token);
        if token.kind == Kind::Eof {
            break;
        }
    }
    Parser { src: text.as_bytes(), toks, pos: 0 }.parse_full_comment()
}

struct Parser<'a> {
    src: &'a [u8],
    toks: Vec<Token>,
    pos: usize,
}

fn is_whitespace(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0c | 0x0b)
}

impl Parser<'_> {
    fn tok(&self) -> Token {
        self.toks[self.pos]
    }

    fn consume(&mut self) {
        if self.pos + 1 < self.toks.len() {
            self.pos += 1;
        }
    }

    /// Follows `Parser::isTokBlockCommand`.
    fn is_tok_block_command(&self) -> bool {
        let tok = self.tok();
        matches!(tok.kind, Kind::BackslashCommand | Kind::AtCommand) && tok.command.is_some_and(|info| info.is_block)
    }

    fn span_of(token: Token) -> Span {
        Span { start: token.start, end: token.end }
    }

    /// Follows `Parser::parseFullComment`.
    fn parse_full_comment(mut self) -> Vec<Block> {
        while self.tok().kind == Kind::Newline {
            self.consume();
        }
        let mut blocks = Vec::new();
        while self.tok().kind != Kind::Eof {
            blocks.push(self.parse_block_content());
            while self.tok().kind == Kind::Newline {
                self.consume();
            }
        }
        blocks
    }

    /// Follows `Parser::parseBlockContent`.
    fn parse_block_content(&mut self) -> Block {
        match self.tok().kind {
            Kind::VerbatimBlockBegin => self.parse_verbatim_block(),
            Kind::VerbatimLineName => self.parse_verbatim_line(),
            _ => self.parse_paragraph_or_block_command(),
        }
    }

    /// Follows `Parser::parseVerbatimBlock`.
    fn parse_verbatim_block(&mut self) -> Block {
        let begin = self.tok();
        self.consume();
        if self.tok().kind == Kind::Newline {
            self.consume();
        }
        let mut lines = Vec::new();
        while matches!(self.tok().kind, Kind::VerbatimBlockLine | Kind::Newline) {
            let tok = self.tok();
            if tok.kind == Kind::VerbatimBlockLine {
                lines.push(Self::span_of(tok));
                self.consume();
                if self.tok().kind == Kind::Newline {
                    self.consume();
                }
            } else {
                lines.push(Span { start: tok.start, end: tok.start });
                self.consume();
            }
        }
        let end = if self.tok().kind == Kind::VerbatimBlockEnd {
            let span = Self::span_of(self.tok());
            self.consume();
            Some(span)
        } else {
            None
        };
        let Some(command) = begin.command else {
            return Block::Paragraph(Vec::new());
        };
        Block::Verbatim { name: Self::span_of(begin), command, lines, end }
    }

    /// Follows `Parser::parseVerbatimLine`.
    fn parse_verbatim_line(&mut self) -> Block {
        let name = self.tok();
        self.consume();
        let text = if self.tok().kind == Kind::VerbatimLineText {
            Self::span_of(self.tok())
        } else {
            Span { start: name.end, end: name.end }
        };
        self.consume();
        let Some(command) = name.command else {
            return Block::Paragraph(Vec::new());
        };
        Block::Line { name: Self::span_of(name), command, text }
    }

    /// Follows `Parser::parseParagraphOrBlockCommand`.
    fn parse_paragraph_or_block_command(&mut self) -> Block {
        let mut content: Vec<Inline> = Vec::new();
        loop {
            let tok = self.tok();
            match tok.kind {
                Kind::VerbatimBlockBegin | Kind::VerbatimLineName | Kind::Eof => break,
                Kind::UnknownBackslashCommand | Kind::UnknownAtCommand | Kind::Text => {
                    content.push(Inline::Text(Self::span_of(tok)));
                    self.consume();
                }
                Kind::BackslashCommand | Kind::AtCommand => {
                    let Some(info) = tok.command else {
                        self.consume();
                        continue;
                    };
                    if info.is_block {
                        if content.is_empty() {
                            return self.parse_block_command();
                        }
                        break;
                    }
                    if info.is_verbatim_block_end {
                        content.push(Inline::Command { name: Self::span_of(tok), command: info, args: Vec::new() });
                        self.consume();
                        continue;
                    }
                    content.push(self.parse_inline_command());
                }
                Kind::Newline => {
                    self.consume();
                    if matches!(self.tok().kind, Kind::Newline | Kind::Eof) {
                        self.consume();
                        break;
                    }
                    // A text of whitespace between two newlines also ends the paragraph.
                    let next = self.tok();
                    if next.kind == Kind::Text && self.src[next.start..next.end].iter().all(|&byte| is_whitespace(byte))
                    {
                        self.consume();
                        if matches!(self.tok().kind, Kind::Newline | Kind::Eof) {
                            self.consume();
                            break;
                        }
                        self.pos -= 1;
                    }
                }
                Kind::HtmlStartTag => content.push(self.parse_html_start_tag()),
                Kind::HtmlEndTag => content.push(self.parse_html_end_tag()),
                Kind::VerbatimBlockLine
                | Kind::VerbatimBlockEnd
                | Kind::VerbatimLineText
                | Kind::HtmlIdent
                | Kind::HtmlEquals
                | Kind::HtmlQuotedString
                | Kind::HtmlGreater
                | Kind::HtmlSlashGreater => {
                    // The original says that the lexer gives no such token here, so the text takes it.
                    content.push(Inline::Text(Self::span_of(tok)));
                    self.consume();
                }
            }
        }
        Block::Paragraph(content)
    }

    /// Follows `Parser::parseBlockCommand`.
    fn parse_block_command(&mut self) -> Block {
        let tok = self.tok();
        let Some(info) = tok.command else {
            self.consume();
            return Block::Paragraph(Vec::new());
        };
        self.consume();
        let name = Self::span_of(tok);
        if self.is_tok_block_command() {
            // Block commands do not nest, so this one has an empty paragraph.
            return Block::Command { name, command: info, args: Vec::new(), paragraph: Vec::new() };
        }
        let mut args = Vec::new();
        if info.is_param || info.is_tparam || info.num_args > 0 {
            let mut retokenizer = Retokenizer::new(self);
            if info.is_param {
                if let Some(direction) = retokenizer.lex_delimited_seq(self, b'[', b']') {
                    args.push(direction);
                }
                args.extend(retokenizer.lex_word(self));
            } else if info.is_tparam {
                args.extend(retokenizer.lex_word(self));
            } else if info.is_throws {
                while args.len() < info.num_args
                    && let Some(arg) = retokenizer.lex_type(self)
                {
                    args.push(arg);
                }
            } else if info.is_par {
                while args.len() < info.num_args
                    && let Some(arg) = retokenizer.lex_par_heading(self)
                {
                    args.push(arg);
                }
            } else {
                while args.len() < info.num_args
                    && let Some(arg) = retokenizer.lex_word(self)
                {
                    args.push(arg);
                }
            }
            retokenizer.put_back_leftover_tokens(self);
        }
        // A block command ahead gives this command an empty paragraph.
        let mut empty = self.is_tok_block_command();
        if !empty && self.tok().kind == Kind::Newline {
            let previous = self.pos;
            self.consume();
            empty = self.is_tok_block_command();
            self.pos = previous;
        }
        let paragraph = if empty {
            Vec::new()
        } else {
            match self.parse_paragraph_or_block_command() {
                Block::Paragraph(items) => items,
                _ => Vec::new(),
            }
        };
        Block::Command { name, command: info, args, paragraph }
    }

    /// Follows `Parser::parseInlineCommand`.
    fn parse_inline_command(&mut self) -> Inline {
        let tok = self.tok();
        self.consume();
        let Some(info) = tok.command else {
            return Inline::Text(Self::span_of(tok));
        };
        let mut retokenizer = Retokenizer::new(self);
        let mut args = Vec::new();
        while args.len() < info.num_args
            && let Some(arg) = retokenizer.lex_word(self)
        {
            args.push(arg);
        }
        retokenizer.put_back_leftover_tokens(self);
        Inline::Command { name: Self::span_of(tok), command: info, args }
    }

    /// Follows `Parser::parseHTMLStartTag`.
    fn parse_html_start_tag(&mut self) -> Inline {
        let start = self.tok().start;
        let mut end = self.tok().end;
        self.consume();
        loop {
            let tok = self.tok();
            match tok.kind {
                Kind::HtmlIdent => {
                    end = tok.end;
                    self.consume();
                    if self.tok().kind != Kind::HtmlEquals {
                        continue;
                    }
                    end = self.tok().end;
                    self.consume();
                    if self.tok().kind != Kind::HtmlQuotedString {
                        while matches!(self.tok().kind, Kind::HtmlEquals | Kind::HtmlQuotedString) {
                            end = self.tok().end;
                            self.consume();
                        }
                        continue;
                    }
                    end = self.tok().end;
                    self.consume();
                }
                Kind::HtmlGreater | Kind::HtmlSlashGreater => {
                    end = tok.end;
                    self.consume();
                    return Inline::Html(Span { start, end });
                }
                Kind::HtmlEquals | Kind::HtmlQuotedString => {
                    while matches!(self.tok().kind, Kind::HtmlEquals | Kind::HtmlQuotedString) {
                        end = self.tok().end;
                        self.consume();
                    }
                    if matches!(self.tok().kind, Kind::HtmlIdent | Kind::HtmlGreater | Kind::HtmlSlashGreater) {
                        continue;
                    }
                    return Inline::Html(Span { start, end });
                }
                // This is not a token of an HTML start tag, so the tag ended too soon.
                _ => return Inline::Html(Span { start, end }),
            }
        }
    }

    /// Follows `Parser::parseHTMLEndTag`.
    fn parse_html_end_tag(&mut self) -> Inline {
        let start = self.tok().start;
        let mut end = self.tok().end;
        self.consume();
        if self.tok().kind == Kind::HtmlGreater {
            end = self.tok().end;
            self.consume();
        }
        Inline::Html(Span { start, end })
    }
}

/// Reads words from the text tokens that follow a command: `TextTokenRetokenizer`.
struct Retokenizer {
    /// The tokens that the retokenizer has taken: the index in the parser, and the range.
    toks: Vec<(usize, Span)>,
    cur: usize,
    ptr: usize,
    no_more: bool,
}

impl Retokenizer {
    fn new(parser: &mut Parser<'_>) -> Self {
        let mut this = Self { toks: Vec::new(), cur: 0, ptr: 0, no_more: false };
        this.add_token(parser);
        this
    }

    fn is_end(&self) -> bool {
        self.cur >= self.toks.len()
    }

    fn setup_buffer(&mut self) {
        self.ptr = self.toks[self.cur].1.start;
    }

    fn peek(&self, parser: &Parser<'_>) -> u8 {
        parser.src[self.ptr]
    }

    /// Follows `consumeChar`.
    fn consume_char(&mut self, parser: &mut Parser<'_>) {
        self.ptr += 1;
        if self.ptr == self.toks[self.cur].1.end {
            self.cur += 1;
            if self.is_end() && !self.add_token(parser) {
                return;
            }
            self.setup_buffer();
        }
    }

    /// Follows `addToken`: it takes the next text token, and a single newline between two text tokens.
    fn add_token(&mut self, parser: &mut Parser<'_>) -> bool {
        if self.no_more {
            return false;
        }
        if parser.tok().kind == Kind::Newline {
            let newline = parser.pos;
            parser.consume();
            if parser.tok().kind != Kind::Text {
                parser.pos = newline;
                self.no_more = true;
                return false;
            }
        }
        if parser.tok().kind != Kind::Text {
            self.no_more = true;
            return false;
        }
        let tok = parser.tok();
        self.toks.push((parser.pos, Parser::span_of(tok)));
        parser.consume();
        if self.toks.len() == 1 {
            self.setup_buffer();
        }
        true
    }

    fn consume_whitespace(&mut self, parser: &mut Parser<'_>) {
        while !self.is_end() && is_whitespace(self.peek(parser)) {
            self.consume_char(parser);
        }
    }

    /// Follows `lexType`: a word, where a template argument list with its spaces is a part of the word.
    fn lex_type(&mut self, parser: &mut Parser<'_>) -> Option<Span> {
        if self.is_end() {
            return None;
        }
        let saved = (self.cur, self.ptr);
        self.consume_whitespace(parser);
        let begin = self.ptr;
        let mut end = begin;
        while !self.is_end() {
            let byte = self.peek(parser);
            if is_whitespace(byte) {
                self.consume_char(parser);
                break;
            }
            if byte == b'<' {
                // This follows `lexTemplate`.
                let mut depth = 0usize;
                let mut closed = false;
                while !self.is_end() {
                    let inner = self.peek(parser);
                    end = self.ptr + 1;
                    self.consume_char(parser);
                    if inner == b'<' {
                        depth += 1;
                    } else if inner == b'>' {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            closed = true;
                            break;
                        }
                    }
                }
                if !closed {
                    return None;
                }
            } else {
                end = self.ptr + 1;
                self.consume_char(parser);
            }
        }
        if end == begin {
            (self.cur, self.ptr) = saved;
            return None;
        }
        Some(Span { start: begin, end })
    }

    /// Follows `lexParHeading`: the rest of the token, when the command before it is `\par`.
    fn lex_par_heading(&mut self, parser: &mut Parser<'_>) -> Option<Span> {
        if self.is_end() {
            return None;
        }
        let saved = (self.cur, self.ptr);
        self.consume_whitespace(parser);
        let begin = self.ptr;
        if !self.starts_with_par_command(parser) {
            return None;
        }
        let mut end = begin;
        while !self.is_end() {
            end = self.ptr + 1;
            let last = self.ptr + 1 == self.toks[self.cur].1.end;
            self.consume_char(parser);
            if last {
                break;
            }
        }
        if end == begin {
            (self.cur, self.ptr) = saved;
            return None;
        }
        Some(Span { start: begin, end })
    }

    /// Follows `startsWithParCommand`: the four characters before the whitespace that precedes the place are `\par`.
    fn starts_with_par_command(&self, parser: &Parser<'_>) -> bool {
        let mut at = self.ptr;
        while at > 0 && is_whitespace(parser.src[at - 1]) {
            at -= 1;
        }
        at >= 4 && matches!(&parser.src[at - 4..at], b"\\par" | b"@par")
    }

    /// Follows `lexWord`: the characters that no whitespace separates, and not a final `:`.
    fn lex_word(&mut self, parser: &mut Parser<'_>) -> Option<Span> {
        if self.is_end() {
            return None;
        }
        let saved = (self.cur, self.ptr);
        self.consume_whitespace(parser);
        let begin = self.ptr;
        let mut end = begin;
        while !self.is_end() && !is_whitespace(self.peek(parser)) {
            end = self.ptr + 1;
            self.consume_char(parser);
        }
        if end > begin && parser.src[end - 1] == b':' {
            end -= 1;
        }
        if end == begin {
            (self.cur, self.ptr) = saved;
            return None;
        }
        Some(Span { start: begin, end })
    }

    /// Follows `lexDelimitedSeq`: a text from `open` to the first `close`.
    fn lex_delimited_seq(&mut self, parser: &mut Parser<'_>, open: u8, close: u8) -> Option<Span> {
        if self.is_end() {
            return None;
        }
        let saved = (self.cur, self.ptr);
        self.consume_whitespace(parser);
        let begin = self.ptr;
        let mut end = begin;
        let mut closed = false;
        if !self.is_end() && self.peek(parser) == open {
            end = self.ptr + 1;
            self.consume_char(parser);
            while !self.is_end() {
                let byte = self.peek(parser);
                end = self.ptr + 1;
                self.consume_char(parser);
                if byte == close {
                    closed = true;
                    break;
                }
            }
        }
        if !closed {
            (self.cur, self.ptr) = saved;
            return None;
        }
        Some(Span { start: begin, end })
    }

    /// Follows `putBackLeftoverTokens`: the parser reads again what the retokenizer did not take.
    fn put_back_leftover_tokens(&self, parser: &mut Parser<'_>) {
        if self.is_end() {
            return;
        }
        let (index, span) = self.toks[self.cur];
        if self.ptr != span.start {
            parser.toks[index].start = self.ptr;
        }
        parser.pos = index;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word<'a>(text: &'a str, span: &Span) -> &'a str {
        &text[span.start..span.end]
    }

    fn command(text: &str) -> (String, Vec<String>, String) {
        let blocks = parse(text);
        let Some(Block::Command { name, args, paragraph, .. }) = blocks.first() else {
            return (String::new(), Vec::new(), format!("{blocks:?}"));
        };
        let body: String = paragraph
            .iter()
            .map(|inline| match inline {
                Inline::Text(span) | Inline::Html(span) => word(text, span).to_string(),
                Inline::Command { name, .. } => word(text, name).to_string(),
            })
            .collect();
        (word(text, name).to_string(), args.iter().map(|arg| word(text, arg).to_string()).collect(), body)
    }

    #[test]
    fn param_takes_a_direction_and_a_name() {
        // `parseParamCommandArgs`: `lexDelimitedSeq('[', ']')`, then `lexWord`.
        assert_eq!(
            command("@param[in] x The value."),
            ("@param".into(), vec!["[in]".into(), "x".into()], " The value.".into())
        );
        assert_eq!(command("\\param [out] y"), ("\\param".into(), vec!["[out]".into(), "y".into()], String::new()));
        assert_eq!(command("@param[in,out] z d").1, ["[in,out]", "z"]);
        assert_eq!(command("@param x: d").1, ["x"]);
    }

    #[test]
    fn tparam_and_retval_take_one_word() {
        // `parseTParamCommandArgs`, and `parseCommandArgs` for `NumArgs` of `\retval`.
        assert_eq!(command("@tparam T The type.").1, ["T"]);
        assert_eq!(command("@retval 0 On success.").1, ["0"]);
    }

    #[test]
    fn throws_takes_a_type_with_a_template_argument_list() {
        // `parseThrowCommandArgs` reads a type with `lexType`, and `lexTemplate` keeps `<a, b>` in the type.
        assert_eq!(command("@throws std::runtime_error If it fails.").1, ["std::runtime_error"]);
        assert_eq!(command("@throws Err<int, T> If it fails.").1, ["Err<int, T>"]);
    }

    #[test]
    fn par_takes_the_rest_of_its_line_as_the_heading() {
        // `parseParCommandArgs` and `lexParHeading`.
        assert_eq!(command("@par Heading of it\nBody text.").1, ["Heading of it"]);
    }

    #[test]
    fn a_block_command_ends_a_paragraph_and_starts_the_next_block() {
        // `parseParagraphOrBlockCommand` breaks at a block command when the paragraph has content.
        let text = "Text.\n@brief B.\n@note N.";
        let blocks = parse(text);
        assert_eq!(blocks.len(), 3);
        assert!(matches!(blocks[0], Block::Paragraph(_)));
        assert!(matches!(blocks[1], Block::Command { .. }));
        assert!(matches!(blocks[2], Block::Command { .. }));
    }

    #[test]
    fn a_blank_line_ends_a_paragraph() {
        // The newline token pair in `parseParagraphOrBlockCommand`.
        let blocks = parse("One.\n\nTwo.");
        assert_eq!(blocks.len(), 2);
        let spaced = parse("One.\n \nTwo.");
        assert_eq!(spaced.len(), 2);
    }

    #[test]
    fn a_block_command_before_a_block_command_has_an_empty_paragraph() {
        // The `isTokBlockCommand` tests of `parseBlockCommand`.
        let blocks = parse("@brief\n@note N.");
        let Some(Block::Command { paragraph, .. }) = blocks.first() else {
            return;
        };
        assert_eq!(paragraph.len(), 0);
    }

    #[test]
    fn a_verbatim_block_has_its_lines_and_its_end() {
        // `parseVerbatimBlock`.
        let blocks = parse("\\code\nint x;\n\\endcode\nAfter.");
        let Some(Block::Verbatim { lines, end, .. }) = blocks.first() else {
            return;
        };
        assert_eq!(lines.len(), 1);
        assert!(end.is_some());
        assert!(matches!(blocks[1], Block::Paragraph(_)));
        let open = parse("\\code\nint x;\n");
        assert!(matches!(&open[0], Block::Verbatim { end: None, .. }));
    }

    #[test]
    fn an_inline_command_takes_its_word_and_the_rest_is_text() {
        // `parseInlineCommand`.
        let text = "See \\ref Row now.";
        let blocks = parse(text);
        let Some(Block::Paragraph(items)) = blocks.first() else {
            return;
        };
        let Some(Inline::Command { args, .. }) = items.get(1) else {
            return;
        };
        assert_eq!(args.iter().map(|arg| word(text, arg)).collect::<Vec<_>>(), ["Row"]);
        assert_eq!(items.len(), 3);
    }

    #[test]
    fn a_stray_end_command_is_skipped_and_an_unknown_command_is_text() {
        // `warn_verbatim_block_end_without_start`, and `actOnUnknownCommand`.
        let blocks = parse("a \\endcode b \\nosuch c");
        let Some(Block::Paragraph(items)) = blocks.first() else {
            return;
        };
        assert!(
            items.iter().any(|item| matches!(item, Inline::Command { command, .. } if command.is_verbatim_block_end))
        );
        assert!(items.iter().filter(|item| matches!(item, Inline::Text(_))).count() >= 4);
    }
}
