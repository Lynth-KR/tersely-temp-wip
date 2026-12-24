// SPDX-License-Identifier: MIT

use super::super::rule::{Examples, Hit, Matcher, Meta, Rule, RuleScope};
use super::super::unit::{TokenKind, UnitText};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static REPEATED_WORD: Rule = Rule {
    meta: Meta {
        name: "repeated-word",
        reports_as: None,
        description: "A function word that repeats right after itself.",
        explanation: Explanation {
            coverage: &[
                "The rule reports a function word that occurs twice in a row, such as `the the`.",
                "A line break can be between the two words.",
                "It reads only frequent function words, such as `the`, `to`, `and` and `of`, so `or or` is no finding.",
                "A repeated name or value is normal in code, such as `0 0` in a table.",
                "A pair that a slash or a hyphen touches, such as `logical-and and`, is no finding.",
            ],
            reason: &[
                "Such a pair is usually a typing error, and it interrupts the reader.",
                "`that that` is a finding too: it is correct English, but a technical text is clearer without it.",
            ],
            resolution: &[
                "- If one word is an accident, delete it.",
                "- If one word is a typo of another word, correct it.",
                "- If both words are correct, rephrase the sentence.",
            ],
        },
        message: "'%s' contains the same word twice. If one is an accident, delete it. If one is a typo of another word, correct it. If both are correct, rephrase the sentence.",
        severity: Severity::Warning,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &["The the buffer is full.", "We copy the\nthe buffer.", "Say that that case is rare."],
            negative: &[
                "The buffer is full.",
                "The value is 0 0.",
                "Pass x x to the macro.",
                "It is useful for for/each loops.",
                "Logical-and and logical-or do not inline.",
            ],
        },
    },
    matcher: &MATCHER,
};

const FUNCTION_WORDS: &[&str] = &[
    "the", "to", "and", "of", "in", "on", "is", "it", "be", "that", "with", "for", "as", "at", "by", "this", "are",
    "was", "not",
];

static MATCHER: RepeatedWordMatcher = RepeatedWordMatcher;

/// This matcher finds two adjacent occurrences of the same word in `FUNCTION_WORDS`.
///
/// Only whitespace separates the two words.
/// Neither `-` nor `/` touches the pair.
/// An apostrophe ends a word here, so `it it's` is a repeat of `it`.
struct RepeatedWordMatcher;

/// This struct pairs the slice of a word after its last apostrophe with the byte start of that slice in the unit.
struct WordTail<'a> {
    start_byte: usize,
    text: &'a str,
}

/// Returns the part of the word `text` after its last apostrophe, with the byte start of that part in the unit.
/// The word starts at `start_byte` in the unit.
fn tail_after_apostrophe(text: &str, start_byte: usize) -> WordTail<'_> {
    let tail_offset = text.rfind(['\'', '’']).map_or(0, |at| at + text[at..].chars().next().map_or(1, char::len_utf8));
    WordTail { start_byte: start_byte + tail_offset, text: &text[tail_offset..] }
}

/// Returns the part of the word `text` before its first apostrophe.
fn head_before_apostrophe(text: &str) -> &str {
    &text[..text.find(['\'', '’']).unwrap_or(text.len())]
}

impl Matcher for RepeatedWordMatcher {
    fn prepare(&self) {}

    fn find(&self, unit: &UnitText<'_>, hits: &mut Vec<Hit>) {
        let text = unit.text;
        let tokens = &unit.tokenized().tokens;
        let mut token_index = 0;
        while let (Some(first), Some(second)) = (tokens.get(token_index), tokens.get(token_index + 1)) {
            token_index += 1;
            if first.kind != TokenKind::Word || second.kind != TokenKind::Word {
                continue;
            }
            let left_tail = tail_after_apostrophe(&text[first.range.clone()], first.range.start);
            let right_head = head_before_apostrophe(&text[second.range.clone()]);
            let end_byte = second.range.start + right_head.len();
            let gap_bytes = &text.as_bytes()[first.range.end..second.range.start];
            let is_whitespace_separated =
                !gap_bytes.is_empty() && gap_bytes.iter().all(|byte| matches!(byte, b' ' | b'\t'..=b'\r'));
            if !is_whitespace_separated
                || !left_tail.text.eq_ignore_ascii_case(right_head)
                || !FUNCTION_WORDS.iter().any(|word| left_tail.text.eq_ignore_ascii_case(word))
            {
                continue;
            }
            let is_compound_joiner = |byte: Option<&u8>| matches!(byte, Some(b'-' | b'/'));
            let preceding_byte = left_tail.start_byte.checked_sub(1).and_then(|at| text.as_bytes().get(at));
            if is_compound_joiner(preceding_byte) || is_compound_joiner(text.as_bytes().get(end_byte)) {
                continue;
            }
            // The next pair starts after this pair, so `the the the` is one finding.
            token_index += 1;
            hits.push(Hit::new(left_tail.start_byte..end_byte));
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
    fn two_equal_function_words_with_white_space_between_are_a_repeat_in_any_case() {
        assert_eq!(
            matched_texts("The the buffer. We copy the\n  the buffer. IT it."),
            ["The the", "the\n  the", "IT it"]
        );
        assert_eq!(matched_texts("Call it it's way."), ["it it"]);
    }

    #[test]
    fn each_pair_is_one_finding_and_the_next_pair_starts_after_it() {
        assert_eq!(matched_texts("the the the the the"), ["the the", "the the"]);
        assert_eq!(matched_texts("that that that"), ["that that"]);
    }

    #[test]
    fn a_pair_that_a_slash_or_a_hyphen_touches_is_no_repeat_and_the_next_pair_still_reads() {
        assert_eq!(matched_texts("for for/each and-and and"), Vec::<&str>::new());
        assert_eq!(matched_texts("-the the the, the the/"), ["the the"]);
    }

    #[test]
    fn only_ascii_white_space_joins_a_pair_and_only_function_words_repeat() {
        assert_eq!(matched_texts("the\u{a0}the, x x, 0 0, the, the, the.the, a a"), Vec::<&str>::new());
        assert_eq!(matched_texts("o'the the"), ["the the"]);
    }
}
