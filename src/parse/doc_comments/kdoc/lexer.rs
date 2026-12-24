// SPDX-License-Identifier: MIT AND Apache-2.0
//! This module splits the text of a KDoc comment into tokens, as the lexer of the Kotlin compiler 2.5.0 does.
//!
//! It ports the rules of `compiler/psi/parser/src/org/jetbrains/kotlin/kdoc/lexer/KDoc.flex` and the merge of
//! `KDocLexer.java` in the same directory.
//! The lexer selects the rule with the longest match, and the first rule wins a tie.
//! Each arm below preserves that order of its state.
//!
//! This file ports code of the Kotlin compiler (Apache License 2.0), and Tersely changed it.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

/// This enum is the type of a token, as `KDocTokens` and `TokenType` name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TokenKind {
    Start,
    End,
    LeadingAsterisk,
    Text,
    CodeBlockText,
    CodeSpanText,
    TagName,
    MarkdownLink,
    EscapedChar,
    LeftParen,
    RightParen,
    WhiteSpace,
    BadCharacter,
}

impl TokenKind {
    /// Reports whether the token is one of `KDocTokens.CONTENT_TOKENS`, which `getContent` accepts.
    pub(super) fn is_content(self) -> bool {
        matches!(
            self,
            Self::Text
                | Self::CodeBlockText
                | Self::CodeSpanText
                | Self::TagName
                | Self::MarkdownLink
                | Self::EscapedChar
                | Self::LeftParen
                | Self::RightParen
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Token {
    pub(super) kind: TokenKind,
    pub(super) range: Range<usize>,
}

/// Returns the tokens of `text`, a whole doc comment from `/**` to `*/`, after the merge of `KDocLexer`.
/// `is_reference` reports whether a tag name with its `@` names a known tag that accepts a subject.
pub(super) fn tokens(text: &str, is_reference: fn(&str) -> bool) -> Vec<Token> {
    let mut lexer = Lexer {
        text,
        at: 0,
        state: State::Initial,
        line_breaks: 0,
        fence_char: '\0',
        fence_length: 0,
        last_block: None,
        is_reference,
    };
    let mut raw = Vec::new();
    while lexer.at < text.len() {
        let start = lexer.at;
        let kind = lexer.next();
        raw.push(Token { kind, range: start..lexer.at });
    }
    merge(text, &raw)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Initial,
    LineBeginning,
    ContentsBeginning,
    TagBeginning,
    TagTextBeginning,
    Contents,
    CodeBlock,
    CodeBlockLineBeginning,
    CodeBlockContentsBeginning,
    IndentedCodeBlock,
    CodeSpanContents,
    CodeSpanLineBeginning,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Block {
    Paragraph,
    Code,
}

struct Lexer<'a> {
    text: &'a str,
    at: usize,
    state: State,
    /// This field is `consecutiveLineBreakCount`, which counts the line breaks since the last text.
    line_breaks: u32,
    fence_char: char,
    fence_length: usize,
    /// This is `lastBlockType`, which starts as null.
    last_block: Option<Block>,
    is_reference: fn(&str) -> bool,
}

impl<'a> Lexer<'a> {
    fn rest(&self) -> &'a str {
        let text = self.text;
        &text[self.at..]
    }

    /// This method is `yybeginAndUpdate`.
    /// A line beginning outside a code span counts one more line break, and any other state resets the count to zero.
    fn begin_and_update(&mut self, state: State) {
        self.line_breaks = if matches!(state, State::LineBeginning | State::CodeBlockLineBeginning) {
            self.line_breaks + 1
        } else {
            0
        };
        self.state = state;
    }

    /// Consumes `length` bytes and returns `kind`.
    fn take(&mut self, length: usize, kind: TokenKind) -> TokenKind {
        self.at += length;
        kind
    }

    fn next(&mut self) -> TokenKind {
        // `{KDOC_END}` applies in every state, and no other rule matches as long a text that starts with a star.
        let end = kdoc_end(self.rest());
        if end > 0 {
            let is_at_end = self.at + end == self.text.len();
            let inner = match self.state {
                State::CodeSpanContents => TokenKind::CodeSpanText,
                State::IndentedCodeBlock | State::CodeBlockContentsBeginning | State::CodeBlock => {
                    TokenKind::CodeBlockText
                }
                State::Initial
                | State::LineBeginning
                | State::ContentsBeginning
                | State::TagBeginning
                | State::TagTextBeginning
                | State::Contents
                | State::CodeBlockLineBeginning
                | State::CodeSpanLineBeginning => TokenKind::Text,
            };
            return self.take(end, if is_at_end { TokenKind::End } else { inner });
        }
        match self.state {
            State::Initial => self.initial(),
            State::LineBeginning => self.line_beginning(),
            State::ContentsBeginning => self.contents_beginning(),
            State::TagBeginning => self.tag_beginning(),
            State::TagTextBeginning => self.tag_text_beginning(),
            State::Contents => self.contents(),
            State::CodeSpanContents => self.code_span_contents(),
            State::CodeSpanLineBeginning => self.code_span_line_beginning(),
            State::CodeBlockLineBeginning => self.code_block_line_beginning(),
            State::CodeBlockContentsBeginning | State::CodeBlock | State::IndentedCodeBlock => self.code_block(),
        }
    }

    fn initial(&mut self) -> TokenKind {
        if self.rest().starts_with("/**") {
            self.begin_and_update(State::ContentsBeginning);
            return self.take(3, TokenKind::Start);
        }
        self.bad()
    }

    /// This is `[\s\S]`, the last rule, which consumes a character that no other rule of the state matches.
    fn bad(&mut self) -> TokenKind {
        self.last_block = Some(Block::Paragraph);
        let length = self.rest().chars().next().map_or(1, char::len_utf8);
        self.take(length, TokenKind::BadCharacter)
    }

    fn line_beginning(&mut self) -> TokenKind {
        let rest = self.rest();
        let blanks = white_space(rest);
        if blanks > 0 {
            return self.take(blanks, TokenKind::WhiteSpace);
        }
        let stars = run_of(rest, '*');
        if stars > 0 {
            // Set the state directly so `begin_and_update` does not reset `line_breaks` before code-block checks.
            self.state = State::ContentsBeginning;
            return self.take(stars, TokenKind::LeadingAsterisk);
        }
        // The page "KDoc syntax" says that a block tag begins a new line with `@`.
        // The lexer recognizes a tag only after a leading star or `/**`, so a line without the star starts no tag.
        // Tersely follows the page, so such a line starts a tag too, and the tag ends the part before it.
        let name = tag_name(rest);
        if name > 0 {
            return self.tag(name);
        }
        // The lexer opens a fence only after a leading star or `/**`.
        // Tersely opens one here too, because the rule above starts a tag at a line `@Test` that no fence encloses.
        if let Some(length) = fence_start(rest) {
            return self.open_fence(length);
        }
        self.contents_rules()
    }

    fn contents_beginning(&mut self) -> TokenKind {
        let rest = self.rest();
        let name = tag_name(rest);
        if name > 0 {
            return self.tag(name);
        }
        if let Some(length) = fence_start(rest) {
            return self.open_fence(length);
        }
        let ticks = run_of(rest, '`');
        if ticks > 0 {
            return self.span_start(ticks);
        }
        self.contents_rules()
    }

    /// This is the rule of `{CODE_FENCE_START}` in `CONTENTS_BEGINNING`.
    fn open_fence(&mut self, length: usize) -> TokenKind {
        let rest = self.rest();
        self.last_block = Some(Block::Code);
        self.fence_char = rest.chars().next().unwrap_or('\0');
        self.fence_length = run_of(rest, self.fence_char);
        self.begin_and_update(State::CodeBlockLineBeginning);
        self.take(length, TokenKind::Text)
    }

    /// This is the rule of `"@"{PLAIN_IDENTIFIER}` in `CONTENTS_BEGINNING`.
    fn tag(&mut self, length: usize) -> TokenKind {
        self.last_block = Some(Block::Paragraph);
        let requires_reference = (self.is_reference)(&self.rest()[..length]);
        self.begin_and_update(if requires_reference { State::TagBeginning } else { State::TagTextBeginning });
        self.take(length, TokenKind::TagName)
    }

    /// This is the rule of `{BACKTICK_STRING}` that opens a code span when a code span closer follows.
    /// Without a matching code span closer, the state remains unchanged.
    fn span_start(&mut self, ticks: usize) -> TokenKind {
        self.fence_char = '`';
        self.fence_length = ticks;
        if has_matching_close_fence(&self.rest()[ticks..], '`', ticks) {
            self.begin_and_update(State::CodeSpanContents);
        }
        self.take(ticks, TokenKind::Text)
    }

    fn contents(&mut self) -> TokenKind {
        let ticks = run_of(self.rest(), '`');
        if ticks > 0 {
            return self.span_start(ticks);
        }
        self.contents_rules()
    }

    /// These are the rules of `<LINE_BEGINNING, CONTENTS_BEGINNING, CONTENTS>`.
    fn contents_rules(&mut self) -> TokenKind {
        let rest = self.rest();
        let Some(first) = rest.chars().next() else { return self.bad() };
        if matches!(first, '\r' | '\n') {
            self.begin_and_update(State::LineBeginning);
            return self.take(1, TokenKind::WhiteSpace);
        }
        let blanks = white_space(rest);
        if blanks > 0 {
            // `LINE_BEGINNING` consumes its blanks with its own rule, so only the other two states reach this one.
            // The lexer in `KDoc.flex` checks only the first and last characters of the blank run for a tab.
            let has_tab = rest.starts_with('\t') || rest[..blanks].ends_with('\t');
            // An indented code block starts only after `/**` or a leading star (`State::ContentsBeginning`).
            // After a paragraph, it requires a blank line before it.
            if self.state == State::ContentsBeginning
                && (blanks >= 4 || has_tab)
                && (self.last_block != Some(Block::Paragraph) || self.line_breaks >= 2)
            {
                self.state = State::IndentedCodeBlock;
                self.last_block = Some(Block::Code);
                return self.take(blanks, TokenKind::CodeBlockText);
            }
            return self.take(blanks, TokenKind::Text);
        }
        self.last_block = Some(Block::Paragraph);
        self.begin_and_update(State::Contents);
        if first == '\\' && rest[1..].starts_with(is_escaped) {
            return self.take(2, TokenKind::EscapedChar);
        }
        match first {
            '(' => return self.take(1, TokenKind::LeftParen),
            ')' => return self.take(1, TokenKind::RightParen),
            _ => {}
        }
        // A link followed by `(` or `[` is a link of Markdown with a destination, and not a name of code.
        let link = code_link(rest);
        if link > 0 && rest[link..].chars().next().is_some_and(|next| !matches!(next, '(' | '[')) {
            return self.take(link, TokenKind::MarkdownLink);
        }
        self.take(first.len_utf8(), TokenKind::Text)
    }

    fn tag_beginning(&mut self) -> TokenKind {
        let rest = self.rest();
        if rest.starts_with(['\r', '\n']) {
            self.begin_and_update(State::LineBeginning);
            return self.take(1, TokenKind::WhiteSpace);
        }
        let blanks = white_space(rest);
        if blanks > 0 {
            return self.take(blanks, TokenKind::WhiteSpace);
        }
        // `{CODE_LINK}` and `{QUALIFIED_NAME}` start with different characters, so at most one matches.
        let subject = code_link(rest).max(qualified_name(rest));
        if subject > 0 {
            self.begin_and_update(State::TagTextBeginning);
            return self.take(subject, TokenKind::MarkdownLink);
        }
        self.any_text()
    }

    fn tag_text_beginning(&mut self) -> TokenKind {
        let rest = self.rest();
        if rest.starts_with(['\r', '\n']) {
            self.begin_and_update(State::LineBeginning);
            return self.take(1, TokenKind::WhiteSpace);
        }
        let blanks = white_space(rest);
        if blanks > 0 {
            return self.take(blanks, TokenKind::WhiteSpace);
        }
        let link = code_link(rest);
        if link > 0 {
            self.begin_and_update(State::Contents);
            return self.take(link, TokenKind::MarkdownLink);
        }
        let ticks = run_of(rest, '`');
        if ticks > 0 {
            return self.span_start(ticks);
        }
        self.any_text()
    }

    /// This is `[^]` of `TAG_BEGINNING` and `TAG_TEXT_BEGINNING`, which leaves `lastBlockType` as it is.
    fn any_text(&mut self) -> TokenKind {
        let length = self.rest().chars().next().map_or(1, char::len_utf8);
        self.begin_and_update(State::Contents);
        self.take(length, TokenKind::Text)
    }

    fn code_span_contents(&mut self) -> TokenKind {
        let rest = self.rest();
        if rest.starts_with(['\r', '\n']) {
            self.begin_and_update(State::CodeSpanLineBeginning);
            return self.take(1, TokenKind::WhiteSpace);
        }
        let ticks = run_of(rest, '`');
        if ticks > 0 {
            if ticks == self.fence_length && self.fence_char == '`' {
                self.fence_length = 0;
                self.fence_char = '\0';
                self.begin_and_update(State::Contents);
                return self.take(ticks, TokenKind::Text);
            }
            return self.take(ticks, TokenKind::CodeSpanText);
        }
        let length = rest.chars().next().map_or(1, char::len_utf8);
        self.take(length, TokenKind::CodeSpanText)
    }

    /// The state has no rule for a character other than a blank or a star.
    /// So a line without a leading star inside a code span produces its other characters as bad characters.
    fn code_span_line_beginning(&mut self) -> TokenKind {
        let rest = self.rest();
        let blanks = white_space(rest);
        if blanks > 0 {
            return self.take(blanks, TokenKind::WhiteSpace);
        }
        let stars = run_of(rest, '*');
        if stars > 0 {
            self.begin_and_update(State::CodeSpanContents);
            return self.take(stars, TokenKind::LeadingAsterisk);
        }
        self.bad()
    }

    fn code_block_line_beginning(&mut self) -> TokenKind {
        let rest = self.rest();
        let blanks = white_space(rest);
        if blanks > 0 {
            return self.take(blanks, TokenKind::WhiteSpace);
        }
        let stars = run_of(rest, '*');
        if stars > 0 {
            self.state = State::CodeBlockContentsBeginning;
            return self.take(stars, TokenKind::LeadingAsterisk);
        }
        self.code_block()
    }

    /// These are the rules of the fence end and of `<INDENTED_CODE_BLOCK, CODE_BLOCK_LINE_BEGINNING,
    /// CODE_BLOCK_CONTENTS_BEGINNING, CODE_BLOCK>`.
    fn code_block(&mut self) -> TokenKind {
        let rest = self.rest();
        if matches!(self.state, State::CodeBlockLineBeginning | State::CodeBlockContentsBeginning)
            && let Some(closer) = fence_end(rest)
        {
            if closer.length == self.fence_length && closer.ch == self.fence_char {
                self.fence_char = '\0';
                self.fence_length = 0;
                self.begin_and_update(State::Contents);
                return self.take(closer.length, TokenKind::Text);
            }
            return self.take(closer.length, TokenKind::CodeBlockText);
        }
        let is_indented = self.state == State::IndentedCodeBlock;
        if rest.starts_with(['\r', '\n']) {
            self.begin_and_update(if is_indented { State::LineBeginning } else { State::CodeBlockLineBeginning });
            return self.take(1, TokenKind::WhiteSpace);
        }
        let blanks = white_space(rest);
        if blanks > 0 {
            return self.take(blanks, TokenKind::CodeBlockText);
        }
        let length = rest.chars().next().map_or(1, char::len_utf8);
        self.begin_and_update(if is_indented { State::IndentedCodeBlock } else { State::CodeBlock });
        self.take(length, TokenKind::CodeBlockText)
    }
}

/// Returns the length of `{KDOC_END}`, `"*"+ "/"`, at the start of `text`, or 0.
fn kdoc_end(text: &str) -> usize {
    let stars = run_of(text, '*');
    if stars > 0 && text[stars..].starts_with('/') { stars + 1 } else { 0 }
}

/// Returns the length of the run of `ch` at the start of `text`.
fn run_of(text: &str, ch: char) -> usize {
    text.len() - text.trim_start_matches(ch).len()
}

/// Returns the length of `{WHITE_SPACE_CHAR}+`, `[\ \t\f]+`, at the start of `text`.
fn white_space(text: &str) -> usize {
    text.len() - text.trim_start_matches([' ', '\t', '\u{c}']).len()
}

/// Reports whether `ch` follows a backslash in `{ESCAPED_CHARS}`.
fn is_escaped(ch: char) -> bool {
    "!#$%&'()*+,-./:;<=>?@_`{|}~\"^[\\]".contains(ch)
}

/// Returns the length of `"@"{PLAIN_IDENTIFIER}` at the start of `text`, or 0.
fn tag_name(text: &str) -> usize {
    let Some(rest) = text.strip_prefix('@') else { return 0 };
    let name = plain_identifier(rest);
    if name > 0 { name + 1 } else { 0 }
}

/// Returns the length of `{PLAIN_IDENTIFIER}`, `{LETTER} ({LETTER} | {DIGIT})*`, at the start of `text`, or 0.
/// `{LETTER}` is `[:jletter:]` and `{DIGIT}` is `[0-9]`.
fn plain_identifier(text: &str) -> usize {
    let mut chars = text.char_indices();
    match chars.next() {
        Some((_, ch)) if is_identifier_start(ch) => {}
        _ => return 0,
    }
    chars.find(|&(_, ch)| !(is_identifier_start(ch) || ch.is_ascii_digit())).map_or(text.len(), |(at, _)| at)
}

/// Reports whether `name` is a `{PLAIN_IDENTIFIER}` as a whole: the name of a tag without its `@`.
pub(super) fn is_tag_name(name: &str) -> bool {
    !name.is_empty() && plain_identifier(name) == name.len()
}

/// Returns the length of `{IDENTIFIER}`, a plain identifier or `` `[^`\n]+` ``, at the start of `text`, or 0.
fn identifier(text: &str) -> usize {
    if let Some(rest) = text.strip_prefix('`') {
        let inner = rest.find(['`', '\n']).unwrap_or(rest.len());
        return if inner > 0 && rest[inner..].starts_with('`') { inner + 2 } else { 0 };
    }
    plain_identifier(text)
}

/// Returns the length of `{QUALIFIED_NAME}`, `{IDENTIFIER} ([\.] {IDENTIFIER}?)*`, at the start of `text`, or 0.
fn qualified_name(text: &str) -> usize {
    let mut at = identifier(text);
    if at == 0 {
        return 0;
    }
    while text[at..].starts_with('.') {
        at += 1;
        at += identifier(&text[at..]);
    }
    at
}

/// Returns the length of `{CODE_LINK}`, `\[{QUALIFIED_NAME}\]`, at the start of `text`, or 0.
fn code_link(text: &str) -> usize {
    let Some(rest) = text.strip_prefix('[') else { return 0 };
    let name = qualified_name(rest);
    if name > 0 && rest[name..].starts_with(']') { name + 2 } else { 0 }
}

/// Reports whether `label`, the text between the brackets of a link, is a `{QUALIFIED_NAME}` as a whole.
pub(super) fn is_name(label: &str) -> bool {
    !label.is_empty() && qualified_name(label) == label.len()
}

/// Returns the length of `{CODE_FENCE_START}` when a line break follows it at the start of `text`.
/// It is three backticks or more and no backtick after them, or three tildes or more and any text after them.
fn fence_start(text: &str) -> Option<usize> {
    let ch = text.chars().next().filter(|ch| matches!(ch, '`' | '~'))?;
    if run_of(text, ch) < 3 {
        return None;
    }
    let line = text.find(['\r', '\n'])?;
    (ch == '~' || !text[..line].trim_start_matches('`').contains('`')).then_some(line)
}

struct FenceEnd {
    ch: char,
    length: usize,
}

/// Returns the character and the length of `{CODE_FENCE_END}` when blanks and a line feed follow it at the start of
/// `text`.
fn fence_end(text: &str) -> Option<FenceEnd> {
    let ch = text.chars().next().filter(|ch| matches!(ch, '`' | '~'))?;
    let length = run_of(text, ch);
    text[length..].trim_start_matches([' ', '\t', '\u{c}']).starts_with('\n').then_some(FenceEnd { ch, length })
}

/// This is where `hasMatchingCloseFence` is on its line.
#[derive(PartialEq, Eq)]
enum LinePos {
    AfterNewline,
    AfterLeadingAsterisk,
    InContent,
}

/// Reports whether a run of exactly `length` characters `ch` follows in `text` before a blank line or the end of the
/// comment, as `hasMatchingCloseFence` does.
fn has_matching_close_fence(text: &str, ch: char, length: usize) -> bool {
    let mut line_pos = LinePos::InContent;
    let mut chars = text.chars().peekable();
    while let Some(next) = chars.next() {
        if next == '\n' {
            if line_pos != LinePos::InContent {
                return false;
            }
            line_pos = LinePos::AfterNewline;
        } else if is_java_whitespace(next) {
        } else if line_pos == LinePos::AfterNewline && next == '*' {
            while chars.next_if_eq(&'*').is_some() {}
            if chars.peek() == Some(&'/') {
                return false;
            }
            line_pos = LinePos::AfterLeadingAsterisk;
        } else if next == ch {
            let mut run = 1;
            while chars.next_if_eq(&ch).is_some() {
                run += 1;
            }
            if run == length {
                return true;
            }
            line_pos = LinePos::InContent;
        } else {
            line_pos = LinePos::InContent;
        }
    }
    false
}

/// Reports whether `ch` is whitespace for `Character.isWhitespace` of Java.
/// The separators of Unicode count, but the three no-break spaces do not.
pub(super) fn is_java_whitespace(ch: char) -> bool {
    matches!(
        ch,
        '\t' | '\n'
            | '\u{b}'
            | '\u{c}'
            | '\r'
            | '\u{1c}'..='\u{1f}'
            | ' '
            | '\u{1680}'
            | '\u{2000}'..='\u{2006}'
            | '\u{2008}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{205f}'
            | '\u{3000}'
    )
}

/// Reports whether `ch` is a `[:jletter:]`, as `Character.isJavaIdentifierStart` of Java decides it.
fn is_identifier_start(ch: char) -> bool {
    static LETTER: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"^[\p{L}\p{Nl}\p{Sc}\p{Pc}]$"));
    // Common input is ASCII, which needs no UTF-8 encoding and no regex match.
    if ch.is_ascii() {
        return ch.is_ascii_alphabetic() || ch == '_' || ch == '$';
    }
    LETTER.is_match(ch.encode_utf8(&mut [0; 4]))
}

/// Reports whether `text` is a code fence of `KDocLexer.isValidCodeFence`: three or more of one backtick or tilde.
fn is_valid_code_fence(text: &str) -> bool {
    let Some(first) = text.chars().next().filter(|ch| matches!(ch, '`' | '~')) else { return false };
    text.len() >= 3 && text.chars().all(|ch| ch == first)
}

/// Merges the tokens `raw` of `text` as `KDocLexerMergeFunction` does.
/// A code block text before the text of a closing fence becomes text with it.
/// A run of tokens of one type among text, code block text, code span text and whitespace becomes one token.
fn merge(text: &str, raw: &[Token]) -> Vec<Token> {
    let mut merged = Vec::with_capacity(raw.len());
    let mut at = 0;
    while at < raw.len() {
        let first = &raw[at];
        let mut end = at + 1;
        let mut kind = first.kind;
        if kind == TokenKind::CodeBlockText
            && raw
                .get(end)
                .is_some_and(|next| next.kind == TokenKind::Text && is_valid_code_fence(&text[next.range.clone()]))
        {
            kind = TokenKind::Text;
            end += 1;
        } else if matches!(
            kind,
            TokenKind::CodeBlockText | TokenKind::CodeSpanText | TokenKind::Text | TokenKind::WhiteSpace
        ) {
            while raw.get(end).is_some_and(|next| next.kind == kind) {
                end += 1;
            }
        }
        merged.push(Token { kind, range: first.range.start..raw[end - 1].range.end });
        at = end;
    }
    merged
}
