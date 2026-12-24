// SPDX-License-Identifier: MIT

use std::ops::Range;

use super::super::rule::{Examples, Hit, Matcher, Meta, Rule, RuleScope};
use super::super::unit::{Token, TokenKind, TokenizedUnit, UnitText};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static NEGATIVE_PARALLELISM: Rule = Rule {
    meta: Meta {
        name: "negative-parallelism",
        reports_as: None,
        description: "The pattern `It is not just X, it is Y`.",
        explanation: Explanation {
            coverage: &[
                "The rule reports the pattern `It is not just X, it is Y`, and its forms `not only X but also Y` and `less about X and more about Y`.",
                "The two halves are in one sentence, or in two sentences next to each other for `It is not a X. It is a Y.`.",
                "The words of the pattern can be on different lines.",
            ],
            reason: &["In the structure of a sentence, this pattern is the most reliable sign of generated text."],
            resolution: &["State each distinct claim directly."],
        },
        message: "Negative parallelism: '%s'. State each distinct claim directly.",
        severity: Severity::Error,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &[
                "It is not just a linter — it is a workflow.",
                "This is not only faster but also safer.",
                "This is not only 3.5 times faster but also safer.",
                "This is not a bug. It is a feature.",
                "It's not a bug. It's a feature.",
            ],
            negative: &[
                "This linter checks style and reports errors.",
                "This value is not the user's setting. It is cleared on reset.",
                "The pointer is not null. It is the head of the list.",
                "This is not only fast. We like it, but also use it.",
            ],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: NegativeParallelismMatcher = NegativeParallelismMatcher;

/// These words, with the `not` after a be-verb, open `It is not just X, it is Y` and `It is not a X. It is a Y`.
const BE_NOT: &[&[&str]] = &[
    &["is", "not"],
    &["are", "not"],
    &["was", "not"],
    &["were", "not"],
    &["it's", "not"],
    &["they're", "not"],
    &["isn't"],
    &["aren't"],
    &["wasn't"],
    &["weren't"],
];
const ONLY: &[&[&str]] = &[&["just"], &["only"], &["merely"], &["simply"]];
const ARTICLES: &[&[&str]] = &[&["a"], &["an"], &["the"]];
const SUBJECTS: &[&[&str]] = &[&["it's"], &["they're"], &["it", "is"], &["they", "are"]];
const SUBJECTS_OR_BUT: &[&[&str]] = &[&["it's"], &["they're"], &["it", "is"], &["they", "are"], &["but"], &["rather"]];
const MERELY: &[&[&str]] = &[&["just"], &["merely"], &["simply"]];
const ABOUT_OR_ARTICLE: &[&[&str]] = &[&["about"], &["a"], &["an"], &["the"]];

/// This matcher finds the five patterns of the rule, each as anchor words in order.
///
/// The anchor words of each pattern except the second are inside one sentence.
/// The second pattern reads two adjacent sentences.
/// A hit starts at the first anchor.
/// Except in the second pattern, it ends at the last place of the last anchor in the sentence.
struct NegativeParallelismMatcher;

/// This struct identifies a candidate match.
/// The derived order sorts by start byte, then pattern index, then end byte, so field order is the sort key.
#[derive(Eq, PartialEq, Ord, PartialOrd)]
struct CandidateMatch {
    start_byte: usize,
    pattern_index: usize,
    end_byte: usize,
}

/// A `SentenceTokens` view restricts token queries to one sentence of a unit.
struct SentenceTokens<'a> {
    text: &'a str,
    tokenized_unit: &'a TokenizedUnit,
    token_range: Range<usize>,
}

impl SentenceTokens<'_> {
    fn token(&self, token_index: usize) -> Option<&Token> {
        self.tokenized_unit.tokens.get(token_index).filter(|_| self.token_range.contains(&token_index))
    }

    /// Returns the form of the token `token_index` if it is a word, and `""` otherwise.
    /// A word that a letter outside ASCII touches is not a word of an anchor.
    fn word(&self, token_index: usize) -> &str {
        let Some(token) = self.token(token_index).filter(|token| token.kind == TokenKind::Word) else {
            return "";
        };
        let tokens = &self.tokenized_unit.tokens;
        let before = token_index.checked_sub(1).and_then(|at| tokens.get(at));
        let after = tokens.get(token_index + 1);
        if before.is_some_and(|other| other.kind == TokenKind::Foreign && other.range.end == token.range.start)
            || after.is_some_and(|other| other.kind == TokenKind::Foreign && other.range.start == token.range.end)
        {
            return "";
        }
        self.tokenized_unit.form(token_index)
    }

    /// Returns the token index after the words `sequence` starting at `token_index`, with whitespace between them.
    fn next_index_after_sequence(&self, token_index: usize, sequence: &[&str]) -> Option<usize> {
        for (offset, word) in sequence.iter().enumerate() {
            let token = self.token(token_index + offset)?;
            if self.word(token_index + offset) != *word || (offset > 0 && !token.has_leading_whitespace) {
                return None;
            }
        }
        Some(token_index + sequence.len())
    }

    /// Returns the token index after the first of `alternatives` that starts at `token_index`.
    fn next_index_after_any(&self, token_index: usize, alternatives: &[&[&str]]) -> Option<usize> {
        alternatives.iter().find_map(|sequence| self.next_index_after_sequence(token_index, sequence))
    }

    /// Returns the result of `next_index_after_any` if whitespace precedes the token `token_index`, and `None`
    /// otherwise.
    fn next_index_after_spaced(&self, token_index: usize, alternatives: &[&[&str]]) -> Option<usize> {
        self.token(token_index).filter(|token| token.has_leading_whitespace)?;
        self.next_index_after_any(token_index, alternatives)
    }

    /// Returns the byte end of the last place from `start_token_index` on where a mark in `marks` precedes one of
    /// `closers`.
    fn last_mark_closer_end(&self, start_token_index: usize, marks: &str, closers: &[&[&str]]) -> Option<usize> {
        (start_token_index..self.token_range.end)
            .rev()
            .filter(|&token_index| {
                self.token(token_index).is_some_and(|token| {
                    token.kind == TokenKind::Punct
                        && self.text[token.range.clone()].chars().all(|ch| marks.contains(ch))
                })
            })
            .find_map(|token_index| self.next_index_after_any(token_index + 1, closers))
            .map(|end_token_index| self.tokenized_unit.tokens[end_token_index - 1].range.end)
    }

    /// Returns the byte end of the last place from `start_token_index` on where the words `sequence` appear.
    fn last_sequence_end(&self, start_token_index: usize, sequence: &[&str]) -> Option<usize> {
        (start_token_index..self.token_range.end)
            .rev()
            .find_map(|token_index| self.next_index_after_sequence(token_index, sequence))
            .map(|end_token_index| self.tokenized_unit.tokens[end_token_index - 1].range.end)
    }

    /// Returns the byte end of the `SUBJECTS` and `ARTICLES` words that open the sentence after a period, or `None`.
    fn second_sentence_end(&self, next_span: Option<&crate::parse::Span>) -> Option<usize> {
        let tokens = &self.tokenized_unit.tokens;
        let last_token = tokens.get(self.token_range.end.checked_sub(1)?)?;
        let next_span = next_span?;
        let gap_text = self.text.get(last_token.range.end..next_span.start.get())?;
        if self.text.get(last_token.range.clone()) != Some(".")
            || gap_text.is_empty()
            || !gap_text.chars().all(char::is_whitespace)
        {
            return None;
        }
        let second_token_range =
            self.token_range.end..tokens.partition_point(|token| token.range.start < next_span.end.get());
        let second = SentenceTokens {
            text: self.text,
            tokenized_unit: self.tokenized_unit,
            token_range: second_token_range.clone(),
        };
        let after_subject = second.next_index_after_spaced(second_token_range.start, SUBJECTS)?;
        let after_article = second.next_index_after_spaced(after_subject, ARTICLES)?;
        Some(tokens[after_article - 1].range.end)
    }
}

impl Matcher for NegativeParallelismMatcher {
    fn prepare(&self) {}

    fn find(&self, unit: &UnitText<'_>, hits: &mut Vec<Hit>) {
        let tokenized_unit = unit.tokenized();
        let spans = unit.sentences();
        let tokens = &tokenized_unit.tokens;
        let token_range_of = |span: &crate::parse::Span| {
            tokens.partition_point(|token| token.range.start < span.start.get())
                ..tokens.partition_point(|token| token.range.start < span.end.get())
        };
        let mut candidates: Vec<CandidateMatch> = Vec::new();
        for (sentence_index, span) in spans.iter().enumerate() {
            let token_range = token_range_of(span);
            let sentence = SentenceTokens { text: unit.text, tokenized_unit, token_range: token_range.clone() };
            for (token_index, token) in tokens.iter().enumerate().take(token_range.end).skip(token_range.start) {
                let start_byte = token.range.start;
                let mut push_candidate = |pattern_index: usize, end_byte: Option<usize>| {
                    if let Some(end_byte) = end_byte {
                        candidates.push(CandidateMatch { start_byte, pattern_index, end_byte });
                    }
                };
                let next_index_after_spaced = |after: Option<usize>, alternatives: &[&[&str]]| {
                    after.and_then(|at| sentence.next_index_after_spaced(at, alternatives))
                };
                match sentence.word(token_index) {
                    "not" => {
                        let after_only = sentence.next_index_after_spaced(token_index + 1, &[&["only"]]);
                        push_candidate(3, after_only.and_then(|at| sentence.last_sequence_end(at, &["but", "also"])));
                        let after_merely = sentence.next_index_after_spaced(token_index + 1, MERELY);
                        let after_about = next_index_after_spaced(after_merely, ABOUT_OR_ARTICLE);
                        // The marks before `but` follow this pattern of `Slop.NegativeParallelism` in vale-llm-slop.
                        push_candidate(
                            4,
                            after_about.and_then(|at| sentence.last_mark_closer_end(at, "—–,", &[&["but"]])),
                        );
                    }
                    "less" => {
                        let after_about = sentence.next_index_after_spaced(token_index + 1, &[&["about"]]);
                        push_candidate(
                            5,
                            after_about.and_then(|at| sentence.last_sequence_end(at, &["and", "more", "about"])),
                        );
                    }
                    "is" | "are" | "was" | "were" | "it's" | "they're" | "isn't" | "aren't" | "wasn't" | "weren't" => {
                        let after_be_not = sentence.next_index_after_any(token_index, BE_NOT);
                        let after_only = next_index_after_spaced(after_be_not, ONLY);
                        push_candidate(
                            1,
                            after_only.and_then(|at| sentence.last_mark_closer_end(at, "—–,;:", SUBJECTS_OR_BUT)),
                        );
                        let after_article = next_index_after_spaced(after_be_not, ARTICLES);
                        if after_article.is_some() {
                            push_candidate(2, sentence.second_sentence_end(spans.get(sentence_index + 1)));
                        }
                    }
                    _ => {}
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
    fn the_five_patterns_read_anchor_words_in_one_sentence() {
        for text in [
            "It is not just a linter, it is a workflow.",
            "They aren't merely fast; but also small.",
            "This is not only faster but also safer.",
            "It is not just about speed, but quality.",
            "It is less about speed and more about quality.",
        ] {
            assert_eq!(matched_texts(text).len(), 1, "{text}");
        }
        assert_eq!(
            matched_texts("A is not only fast but also small, and it is not only cheap but also light."),
            ["not only fast but also small, and it is not only cheap but also"]
        );
    }

    #[test]
    fn a_stop_inside_a_number_does_not_end_the_sentence() {
        assert_eq!(
            matched_texts("This is not only 3.5 times faster but also safer."),
            ["not only 3.5 times faster but also"]
        );
        assert_eq!(matched_texts("It is not only fast. We also like it but also."), Vec::<&str>::new());
    }

    #[test]
    fn a_long_gap_in_one_sentence_is_a_finding() {
        let gap = "very ".repeat(30);
        let text = format!("It is not only {gap}fast but also small.");
        assert_eq!(matched_texts(&text), [&text[6..text.len() - 7]]);
    }

    #[test]
    fn the_second_pattern_reads_a_sentence_that_ends_in_a_period_and_the_one_after_it() {
        assert_eq!(matched_texts("This is not a bug. It is a feature."), ["is not a bug. It is a"]);
        assert_eq!(matched_texts("This isn't a bug.\nThey're the feature."), ["isn't a bug.\nThey're the"]);
        assert_eq!(matched_texts("Is this not a bug? It is a feature."), Vec::<&str>::new());
        assert_eq!(matched_texts("This is not a bug. It is cleared."), Vec::<&str>::new());
    }

    #[test]
    fn the_second_pattern_opens_with_each_form_of_the_first_pattern() {
        assert_eq!(matched_texts("It's not a bug. It's a feature."), ["It's not a bug. It's a"]);
        assert_eq!(matched_texts("This was not a bug. It is a feature."), ["was not a bug. It is a"]);
        assert_eq!(matched_texts("They're not the cause. They are the fix."), ["They're not the cause. They are the"]);
    }

    #[test]
    fn an_anchor_word_does_not_touch_a_letter_outside_ascii() {
        assert_eq!(matched_texts("It is not한 only fast but also small."), Vec::<&str>::new());
    }
}
