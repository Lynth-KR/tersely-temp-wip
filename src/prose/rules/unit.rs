// SPDX-License-Identifier: MIT
//! The text of one unit, as the rules read it, has four parts: the masked text, its scope, its sentences, and its
//! words.

use std::borrow::Cow;
use std::cell::OnceCell;
use std::ops::Range;

use crate::parse::{Scope, Span};

/// A `TokenKind` says what a token of a text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TokenKind {
    /// This token is a run of ASCII letters, digits and `_`.
    /// An apostrophe between two letters joins them into one word, and `’` reads as `'`.
    Word,
    /// This token is a run of letters or digits outside ASCII.
    Foreign,
    /// This token is one other character that is not whitespace.
    Punct,
    /// This token is a run of `*`, the mask of code.
    Code,
}

/// A `RawToken` is one token of a text, before the matchers read its form.
#[derive(Clone, Debug)]
pub(super) struct RawToken {
    pub(super) range: Range<usize>,
    pub(super) kind: TokenKind,
    pub(super) has_leading_whitespace: bool,
    /// If the token starts its line without leading whitespace, this field is true.
    pub(super) is_at_line_start: bool,
}

pub(super) fn tokenize(text: &str) -> Vec<RawToken> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut has_leading_whitespace = false;
    let mut is_at_line_start = true;
    let mut cursor = 0;
    while let Some(ch) = text.get(cursor..).and_then(|rest| rest.chars().next()) {
        if ch.is_whitespace() {
            has_leading_whitespace = true;
            is_at_line_start = ch == '\n';
            cursor += ch.len_utf8();
            continue;
        }
        let start = cursor;
        let kind = if ch == '*' {
            while bytes.get(cursor) == Some(&b'*') {
                cursor += 1;
            }
            TokenKind::Code
        } else if ch.is_ascii_alphanumeric() || ch == '_' {
            while let Some(&byte) = bytes.get(cursor) {
                let has_surrounding_letters = |width: usize| {
                    cursor > 0
                        && bytes[cursor - 1].is_ascii_alphabetic()
                        && bytes.get(cursor + width).is_some_and(u8::is_ascii_alphabetic)
                };
                if byte.is_ascii_alphanumeric() || byte == b'_' || (byte == b'\'' && has_surrounding_letters(1)) {
                    cursor += 1;
                } else if text[cursor..].starts_with('’') && has_surrounding_letters('’'.len_utf8()) {
                    cursor += '’'.len_utf8();
                } else {
                    break;
                }
            }
            TokenKind::Word
        } else if ch.is_alphanumeric() {
            while let Some(next) = text.get(cursor..).and_then(|rest| rest.chars().next()) {
                if next.is_ascii() || !next.is_alphanumeric() {
                    break;
                }
                cursor += next.len_utf8();
            }
            TokenKind::Foreign
        } else {
            cursor += ch.len_utf8();
            TokenKind::Punct
        };
        tokens.push(RawToken { range: start..cursor, kind, has_leading_whitespace, is_at_line_start });
        has_leading_whitespace = false;
        is_at_line_start = false;
    }
    tokens
}

/// Appends the form of a token that the matchers compare.
/// The form of a word is in lowercase ASCII, with `'` for `’`.
/// A run of `*` is one `*`, and any other token that is not a word retains its text.
pub(super) fn push_form(target: &mut String, text: &str, kind: TokenKind) {
    match kind {
        TokenKind::Word => target.extend(text.chars().map(|ch| if ch == '’' { '\'' } else { ch.to_ascii_lowercase() })),
        TokenKind::Code => target.push('*'),
        TokenKind::Foreign | TokenKind::Punct => target.push_str(text),
    }
}

#[derive(Clone, Debug)]
pub(super) struct Token {
    pub(super) range: Range<usize>,
    pub(super) kind: TokenKind,
    pub(super) has_leading_whitespace: bool,
    pub(super) is_at_line_start: bool,
    pub(super) is_at_sentence_start: bool,
    /// This is the range of the form of the token in `TokenizedUnit::forms`.
    form_range: Range<usize>,
}

pub(super) struct TokenizedUnit {
    pub(super) tokens: Vec<Token>,
    /// This contains the form of each token, with one space between two forms.
    pub(super) forms: String,
}

impl TokenizedUnit {
    fn new(text: &str, sentences: &[Span]) -> Self {
        let raw_tokens = tokenize(text);
        let mut forms = String::with_capacity(text.len());
        let mut tokens = Vec::with_capacity(raw_tokens.len());
        let mut sentence_index = 0;
        let mut marked_sentence_index = None;
        for token in raw_tokens {
            if !forms.is_empty() {
                forms.push(' ');
            }
            let form_start = forms.len();
            push_form(&mut forms, &text[token.range.clone()], token.kind);
            while sentences.get(sentence_index).is_some_and(|span| span.end.get() <= token.range.start)
                && sentence_index + 1 < sentences.len()
            {
                sentence_index += 1;
            }
            let is_at_sentence_start =
                sentences.get(sentence_index).is_some_and(|span| span.start.get() <= token.range.start)
                    && marked_sentence_index != Some(sentence_index);
            if is_at_sentence_start {
                marked_sentence_index = Some(sentence_index);
            }
            tokens.push(Token {
                range: token.range,
                kind: token.kind,
                has_leading_whitespace: token.has_leading_whitespace,
                is_at_line_start: token.is_at_line_start,
                is_at_sentence_start,
                form_range: form_start..forms.len(),
            });
        }
        Self { tokens, forms }
    }

    pub(super) fn form(&self, index: usize) -> &str {
        self.tokens.get(index).and_then(|token| self.forms.get(token.form_range.clone())).unwrap_or_default()
    }

    /// Returns the index of the token whose form starts at `start` in `forms`.
    pub(super) fn token_at(&self, start: usize) -> Option<usize> {
        self.tokens.binary_search_by_key(&start, |token| token.form_range.start).ok()
    }
}

/// A `UnitText` is the text of a unit of a document, built once and shared by every rule.
pub(crate) struct UnitText<'a> {
    /// This is the text with each byte of inline code and of an autolink masked as a `*`.
    pub(crate) text: &'a str,
    pub(crate) scope: Scope,
    sentences: &'a [Span],
    tokenized: OnceCell<TokenizedUnit>,
}

impl<'a> UnitText<'a> {
    pub(crate) fn new(text: &'a str, scope: Scope, sentences: &'a [Span]) -> Self {
        Self { text, scope, sentences, tokenized: OnceCell::new() }
    }

    /// Returns the sentences of the unit, or the whole text as one sentence where the caller provides none.
    pub(crate) fn sentences(&self) -> Cow<'a, [Span]> {
        if self.sentences.is_empty() {
            Cow::Owned(vec![Span::from_bytes(0, self.text.len())])
        } else {
            Cow::Borrowed(self.sentences)
        }
    }

    /// Returns the tokenized unit, which the first call builds.
    pub(super) fn tokenized(&self) -> &TokenizedUnit {
        self.tokenized.get_or_init(|| TokenizedUnit::new(self.text, &self.sentences()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token_kinds(text: &str) -> Vec<(&str, TokenKind)> {
        tokenize(text).iter().map(|token| (&text[token.range.clone()], token.kind)).collect()
    }

    #[test]
    fn a_word_is_a_run_of_letters_digits_and_underscores_and_an_apostrophe_between_letters_joins() {
        use TokenKind::{Punct, Word};
        assert_eq!(
            token_kinds("don't x_1 users' a’b"),
            [("don't", Word), ("x_1", Word), ("users", Word), ("'", Punct), ("a’b", Word)]
        );
        assert_eq!(token_kinds("1'2"), [("1", Word), ("'", Punct), ("2", Word)]);
    }

    #[test]
    fn a_run_of_stars_is_one_code_token_and_a_run_outside_ascii_is_apart() {
        use TokenKind::{Code, Foreign, Punct, Word};
        assert_eq!(
            token_kinds("use ***a*** e.g."),
            [
                ("use", Word),
                ("***", Code),
                ("a", Word),
                ("***", Code),
                ("e", Word),
                (".", Punct),
                ("g", Word),
                (".", Punct)
            ]
        );
        assert_eq!(token_kinds("robust한 café"), [("robust", Word), ("한", Foreign), ("caf", Word), ("é", Foreign)]);
    }

    #[test]
    fn a_token_knows_the_white_space_and_the_line_before_it() {
        let tokens = tokenize("a, b\nc\n d");
        let flags: Vec<(bool, bool)> =
            tokens.iter().map(|token| (token.has_leading_whitespace, token.is_at_line_start)).collect();
        assert_eq!(flags, [(false, true), (false, false), (true, false), (true, true), (true, false)]);
    }

    #[test]
    fn the_first_token_of_each_sentence_starts_it() {
        let text = "One two. Three four";
        let spans = [Span::from_bytes(0, 8), Span::from_bytes(9, text.len())];
        let unit = UnitText::new(text, Scope::Paragraph, &spans);
        let starts: Vec<bool> = unit.tokenized().tokens.iter().map(|token| token.is_at_sentence_start).collect();
        assert_eq!(starts, [true, false, false, true, false]);
        let whole = UnitText::new(text, Scope::Heading(1), &[]);
        assert_eq!(whole.tokenized().tokens.iter().filter(|token| token.is_at_sentence_start).count(), 1);
    }

    #[test]
    fn the_forms_are_lowercase_words_joined_with_one_space() {
        let unit = UnitText::new("Don’t  USE ***.", Scope::Paragraph, &[]);
        assert_eq!(unit.tokenized().forms, "don't use * .");
    }
}
