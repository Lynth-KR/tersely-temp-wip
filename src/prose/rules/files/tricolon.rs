// SPDX-License-Identifier: MIT

use std::sync::LazyLock;

use super::super::class::{ADVERBS, COMPARATIVES, WordClass, WordList};
use super::super::rule::{Examples, Hit, Matcher, Meta, Rule, RuleScope};
use super::super::unit::{TokenKind, TokenizedUnit, UnitText};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static TRICOLON: Rule = Rule {
    meta: Meta {
        name: "tricolon",
        reports_as: None,
        description: "Three adverbs or three comparatives in a row.",
        explanation: Explanation {
            coverage: &[
                "The rule reports three adverbs or three comparatives in a list with a comma before `and`, such as `quickly, cleanly, and reliably`.",
                "Three nouns, such as `buffer, parser, and writer`, are no finding.",
            ],
            reason: &["One modifier is often enough where a text has three."],
            resolution: &["Retain each modifier that states a claim of its own, and delete the others."],
        },
        message: "Three items in a row: '%s'. Retain each item that states a claim of its own, and delete the rest.",
        severity: Severity::Suggestion,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &[
                "The parser runs quickly, cleanly, and reliably.",
                "The new build is faster, smaller, and simpler.",
                "The text is more clear, more short, and more direct.",
            ],
            negative: &[
                "The parser validates headers, tables, and glyphs.",
                "Read the buffer, parser, and writer.",
                "Add the family, assembly, and supply.",
            ],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: TricolonMatcher = TricolonMatcher;

/// This matcher finds three items of one modifier kind in a comma list.
/// The items are three adverbs, three comparatives, or three words with `more` or `less` before each.
struct TricolonMatcher;

/// This enum specifies what kind of modifier each item in a tricolon list matches.
#[derive(Clone, Copy)]
enum ModifierKind {
    /// The item is a word that ends in `suffix` and belongs to `list`.
    WordClass { suffix: &'static str, list: &'static LazyLock<WordList> },
    /// The item is any word after `more` or `less`.
    Degree,
}

const MODIFIER_KINDS: [ModifierKind; 3] = [
    ModifierKind::WordClass { suffix: "ly", list: &ADVERBS },
    ModifierKind::Degree,
    ModifierKind::WordClass { suffix: "er", list: &COMPARATIVES },
];

/// This struct identifies a candidate tricolon match.
/// The derived order sorts by start byte, then pattern index, then end byte, so field order is the sort key.
#[derive(Eq, PartialEq, Ord, PartialOrd)]
struct CandidateMatch {
    start_byte: usize,
    pattern_index: usize,
    end_byte: usize,
}

/// A `ListScanner` reads the tokens of a unit to match one three-item modifier list.
struct ListScanner<'a> {
    text: &'a str,
    tokenized_unit: &'a TokenizedUnit,
}

impl ListScanner<'_> {
    /// Returns the form of the token `token_index` if it is a word of ASCII letters, digits and `_` only.
    fn plain_word(&self, token_index: usize) -> Option<&str> {
        let token = self.tokenized_unit.tokens.get(token_index).filter(|token| token.kind == TokenKind::Word)?;
        let is_plain_word =
            self.text[token.range.clone()].bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
        is_plain_word.then(|| self.tokenized_unit.form(token_index))
    }

    fn has_leading_whitespace(&self, token_index: usize) -> bool {
        self.tokenized_unit.tokens.get(token_index).is_some_and(|token| token.has_leading_whitespace)
    }

    fn next_index_after_modifier(&self, kind: ModifierKind, token_index: usize) -> Option<usize> {
        let form = self.plain_word(token_index)?;
        match kind {
            ModifierKind::WordClass { suffix, list } => {
                (form.len() > suffix.len() && form.ends_with(suffix) && list.contains(form)).then_some(token_index + 1)
            }
            ModifierKind::Degree => (matches!(form, "more" | "less")
                && self.has_leading_whitespace(token_index + 1)
                && self.plain_word(token_index + 1).is_some())
            .then_some(token_index + 2),
        }
    }

    /// Returns the token index after `a, b, and c` starting at `token_index`, with a `kind` modifier for each item.
    fn next_index_after_list(&self, kind: ModifierKind, token_index: usize) -> Option<usize> {
        let index_after_comma = |at: usize| {
            let token = self.tokenized_unit.tokens.get(at).filter(|token| !token.has_leading_whitespace)?;
            (&self.text[token.range.clone()] == ",").then_some(at + 1)
        };
        let after_first = self.next_index_after_modifier(kind, token_index)?;
        let after_second = index_after_comma(after_first)
            .filter(|&at| self.has_leading_whitespace(at))
            .and_then(|at| self.next_index_after_modifier(kind, at))?;
        let and_index = index_after_comma(after_second)
            .filter(|&at| self.has_leading_whitespace(at) && self.plain_word(at) == Some("and"))?;
        self.has_leading_whitespace(and_index + 1)
            .then_some(and_index + 1)
            .and_then(|at| self.next_index_after_modifier(kind, at))
    }
}

impl Matcher for TricolonMatcher {
    fn prepare(&self) {
        LazyLock::force(&ADVERBS);
        LazyLock::force(&COMPARATIVES);
    }

    fn find(&self, unit: &UnitText<'_>, hits: &mut Vec<Hit>) {
        let tokenized_unit = unit.tokenized();
        let scanner = ListScanner { text: unit.text, tokenized_unit };
        let mut candidates: Vec<CandidateMatch> = Vec::new();
        for (token_index, token) in tokenized_unit.tokens.iter().enumerate() {
            if token.kind != TokenKind::Word {
                continue;
            }
            for (pattern_index, kind) in MODIFIER_KINDS.iter().enumerate() {
                if let Some(end_token_index) = scanner.next_index_after_list(*kind, token_index) {
                    candidates.push(CandidateMatch {
                        start_byte: token.range.start,
                        pattern_index,
                        end_byte: tokenized_unit.tokens[end_token_index - 1].range.end,
                    });
                }
            }
        }
        candidates.sort_unstable();
        let mut next_start_byte = 0;
        for candidate in candidates {
            if candidate.start_byte >= next_start_byte {
                hits.push(Hit::new(candidate.start_byte..candidate.end_byte));
                next_start_byte = candidate.end_byte;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::{Scope, sentences};

    fn matched_texts(text: &str) -> Vec<&str> {
        let spans = sentences(text);
        let unit = UnitText::new(text, Scope::Paragraph, &spans);
        let mut hits = Vec::new();
        MATCHER.find(&unit, &mut hits);
        hits.iter().map(|hit| &text[hit.range.clone()]).collect()
    }

    #[test]
    fn three_adverbs_or_three_comparatives_in_a_comma_list_are_a_finding() {
        assert_eq!(matched_texts("It runs quickly, cleanly, and reliably."), ["quickly, cleanly, and reliably"]);
        assert_eq!(matched_texts("It is Bigger, faster,\nand smaller."), ["Bigger, faster,\nand smaller"]);
        assert_eq!(matched_texts("It is more clear, less short, and more 5."), ["more clear, less short, and more 5"]);
    }

    #[test]
    fn a_word_that_is_no_adverb_or_comparative_ends_the_list_whatever_its_ending() {
        assert_eq!(matched_texts("Read the buffer, parser, and writer."), Vec::<&str>::new());
        assert_eq!(matched_texts("Add the family, assembly, and supply."), Vec::<&str>::new());
        assert_eq!(matched_texts("It is faster, never, and smaller."), Vec::<&str>::new());
    }

    #[test]
    fn a_list_needs_the_comma_the_and_and_white_space_where_the_pattern_has_them() {
        assert_eq!(matched_texts("quickly , cleanly, and reliably"), Vec::<&str>::new());
        assert_eq!(matched_texts("quickly, cleanly and reliably"), Vec::<&str>::new());
        assert_eq!(matched_texts("quickly,cleanly, and reliably"), Vec::<&str>::new());
        assert_eq!(matched_texts("quickly, cleanly, or reliably"), Vec::<&str>::new());
    }

    #[test]
    fn the_next_list_starts_after_the_last_one() {
        assert_eq!(matched_texts("quickly, cleanly, and reliably, and slowly"), ["quickly, cleanly, and reliably"]);
    }
}
