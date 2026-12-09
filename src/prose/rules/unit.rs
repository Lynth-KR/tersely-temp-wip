// SPDX-License-Identifier: MIT
//! The text of one unit as the rules read it: the masked text, its scope, its sentences, and its words.

use std::borrow::Cow;
use std::cell::OnceCell;

use crate::extract::document::Scope;
use crate::extract::document::Span;

/// What a token of a text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TokenKind {
    /// A run of ASCII letters, digits and `_`.
    /// An apostrophe between two letters joins, and `’` reads as `'`.
    Word,
    /// A run of letters or digits outside ASCII.
    Foreign,
    /// One other character that is no white space.
    Punct,
    /// A run of `*`, the mask of code.
    Code,
}

/// One token of a text, before the matchers read its form.
#[derive(Clone, Copy, Debug)]
pub(super) struct RawToken {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) kind: TokenKind,
    /// Whether white space precedes the token.
    pub(super) ws_before: bool,
    /// Whether the token is the first thing of its line, with no white space before it.
    pub(super) line_start: bool,
}

/// Splits `text` into its tokens.
pub(super) fn tokenize(text: &str) -> Vec<RawToken> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut ws = false;
    let mut line_start = true;
    let mut i = 0;
    while let Some(ch) = text.get(i..).and_then(|rest| rest.chars().next()) {
        if ch.is_whitespace() {
            ws = true;
            line_start = ch == '\n';
            i += ch.len_utf8();
            continue;
        }
        let start = i;
        let kind = if ch == '*' {
            while bytes.get(i) == Some(&b'*') {
                i += 1;
            }
            TokenKind::Code
        } else if ch.is_ascii_alphanumeric() || ch == '_' {
            while let Some(&byte) = bytes.get(i) {
                let letters_around = |width: usize| {
                    i > 0
                        && bytes[i - 1].is_ascii_alphabetic()
                        && bytes.get(i + width).is_some_and(u8::is_ascii_alphabetic)
                };
                if byte.is_ascii_alphanumeric() || byte == b'_' || (byte == b'\'' && letters_around(1)) {
                    i += 1;
                } else if text[i..].starts_with('’') && letters_around('’'.len_utf8()) {
                    i += '’'.len_utf8();
                } else {
                    break;
                }
            }
            TokenKind::Word
        } else if ch.is_alphanumeric() {
            while let Some(next) = text.get(i..).and_then(|rest| rest.chars().next()) {
                if next.is_ascii() || !next.is_alphanumeric() {
                    break;
                }
                i += next.len_utf8();
            }
            TokenKind::Foreign
        } else {
            i += ch.len_utf8();
            TokenKind::Punct
        };
        tokens.push(RawToken { start, end: i, kind, ws_before: ws, line_start });
        ws = false;
        line_start = false;
    }
    tokens
}

/// Appends the form of a token that the matchers compare.
/// A word has lowercase ASCII with `'` for `’`.
/// Any other token keeps its text, and a run of `*` is one `*`.
pub(super) fn push_form(out: &mut String, text: &str, kind: TokenKind) {
    match kind {
        TokenKind::Word => out.extend(text.chars().map(|ch| if ch == '’' { '\'' } else { ch.to_ascii_lowercase() })),
        TokenKind::Code => out.push('*'),
        TokenKind::Foreign | TokenKind::Punct => out.push_str(text),
    }
}

/// One token of the text of a unit.
#[derive(Clone, Copy, Debug)]
pub(super) struct Token {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) kind: TokenKind,
    pub(super) ws_before: bool,
    pub(super) line_start: bool,
    /// Whether the token is the first of a sentence.
    pub(super) sentence_start: bool,
    /// The range of the form of the token in `Words::forms`.
    form: (usize, usize),
}

/// The tokens of a text, and their forms joined with one space.
pub(super) struct Words {
    pub(super) tokens: Vec<Token>,
    /// The form of each token, one space between two forms.
    pub(super) forms: String,
}

impl Words {
    fn new(text: &str, sentences: &[Span]) -> Self {
        let raw = tokenize(text);
        let mut forms = String::with_capacity(text.len());
        let mut tokens = Vec::with_capacity(raw.len());
        let mut sentence = 0;
        let mut marked = None;
        for token in raw {
            if !forms.is_empty() {
                forms.push(' ');
            }
            let from = forms.len();
            push_form(&mut forms, &text[token.start..token.end], token.kind);
            while sentences.get(sentence).is_some_and(|span| span.end <= token.start) && sentence + 1 < sentences.len()
            {
                sentence += 1;
            }
            let starts =
                sentences.get(sentence).is_some_and(|span| span.start <= token.start) && marked != Some(sentence);
            if starts {
                marked = Some(sentence);
            }
            tokens.push(Token {
                start: token.start,
                end: token.end,
                kind: token.kind,
                ws_before: token.ws_before,
                line_start: token.line_start,
                sentence_start: starts,
                form: (from, forms.len()),
            });
        }
        Self { tokens, forms }
    }

    /// Returns the form of the token `index`.
    pub(super) fn form(&self, index: usize) -> &str {
        self.tokens.get(index).and_then(|token| self.forms.get(token.form.0..token.form.1)).unwrap_or_default()
    }

    /// Returns the token whose form starts at `start` in `forms`.
    pub(super) fn token_at(&self, start: usize) -> Option<usize> {
        self.tokens.binary_search_by_key(&start, |token| token.form.0).ok()
    }
}

/// The text of a unit of a document, built once and shared by every rule.
pub(crate) struct UnitText<'a> {
    /// The text with each byte of inline code and of an autolink masked as a `*`.
    pub(crate) text: &'a str,
    pub(crate) scope: Scope,
    sentences: &'a [Span],
    words: OnceCell<Words>,
}

impl<'a> UnitText<'a> {
    pub(crate) fn new(text: &'a str, scope: Scope, sentences: &'a [Span]) -> Self {
        Self { text, scope, sentences, words: OnceCell::new() }
    }

    /// Returns the sentences of the unit, or the whole text as one sentence where the caller gives none.
    pub(crate) fn sentences(&self) -> Cow<'a, [Span]> {
        if self.sentences.is_empty() {
            Cow::Owned(vec![Span::new(0, self.text.len())])
        } else {
            Cow::Borrowed(self.sentences)
        }
    }

    /// Returns the words of the unit, which the first call builds.
    pub(super) fn words(&self) -> &Words {
        self.words.get_or_init(|| Words::new(self.text, &self.sentences()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<(&str, TokenKind)> {
        tokenize(text).iter().map(|token| (&text[token.start..token.end], token.kind)).collect()
    }

    #[test]
    fn a_word_is_a_run_of_letters_digits_and_underscores_and_an_apostrophe_between_letters_joins() {
        use TokenKind::{Punct, Word};
        assert_eq!(
            kinds("don't x_1 users' a’b"),
            [("don't", Word), ("x_1", Word), ("users", Word), ("'", Punct), ("a’b", Word)]
        );
        assert_eq!(kinds("1'2"), [("1", Word), ("'", Punct), ("2", Word)]);
    }

    #[test]
    fn a_run_of_stars_is_one_code_token_and_a_run_outside_ascii_is_apart() {
        use TokenKind::{Code, Foreign, Punct, Word};
        assert_eq!(
            kinds("use ***a*** e.g."),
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
        assert_eq!(kinds("robust한 café"), [("robust", Word), ("한", Foreign), ("caf", Word), ("é", Foreign)]);
    }

    #[test]
    fn a_token_knows_the_white_space_and_the_line_before_it() {
        let tokens = tokenize("a, b\nc\n d");
        let flags: Vec<(bool, bool)> = tokens.iter().map(|token| (token.ws_before, token.line_start)).collect();
        assert_eq!(flags, [(false, true), (false, false), (true, false), (true, true), (true, false)]);
    }

    #[test]
    fn the_first_token_of_each_sentence_starts_it() {
        let text = "One two. Three four";
        let spans = [Span::new(0, 8), Span::new(9, text.len())];
        let unit = UnitText::new(text, Scope::Paragraph, &spans);
        let starts: Vec<bool> = unit.words().tokens.iter().map(|token| token.sentence_start).collect();
        assert_eq!(starts, [true, false, false, true, false]);
        let whole = UnitText::new(text, Scope::Heading(1), &[]);
        assert_eq!(whole.words().tokens.iter().filter(|token| token.sentence_start).count(), 1);
    }

    #[test]
    fn the_forms_are_lowercase_words_joined_with_one_space() {
        let unit = UnitText::new("Don’t  USE ***.", Scope::Paragraph, &[]);
        assert_eq!(unit.words().forms, "don't use * .");
    }
}
