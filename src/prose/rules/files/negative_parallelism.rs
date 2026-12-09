// SPDX-License-Identifier: MIT

use super::super::rule::{Examples, Hit, Matcher, Meta, Reads, Rule};
use super::super::unit::{Token, TokenKind, UnitText, Words};
use crate::diagnostic::Severity;

pub(super) static NEGATIVE_PARALLELISM: Rule = Rule {
    meta: Meta {
        name: "NegativeParallelism",
        reports_as: None,
        description: "The pattern It is not just X, it is Y.",
        notes: &[
            "The construction `It's not just X — it's Y.` is the most reliable structural tell.",
            "It survives every vocabulary filter, because none of the words are unusual.",
            "The words of the pattern can be on different lines, and the two halves are in one sentence.",
            "The pattern `It is not a X. It is a Y.` reads the sentence that ends in a period and the sentence after it.",
            "This construction almost always straddles a line break in hard-wrapped prose.",
        ],
        message: "Negative parallelism: '%s'. State each distinct claim directly.",
        level: Severity::Error,
        reads: Reads::Default,
        examples: Examples {
            positive: &[
                "It is not just a linter — it is a workflow.",
                "This is not only faster but also safer.",
                "This is not only 3.5 times faster but also safer.",
                "This is not a bug. It is a feature.",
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

/// The words that open the first half of `It is not just X, it is Y`, with the `not` after a be-verb.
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
const OPENERS: &[&[&str]] = &[&["isn't"], &["aren't"], &["wasn't"], &["weren't"], &["is", "not"], &["are", "not"]];
const ARTICLES: &[&[&str]] = &[&["a"], &["an"], &["the"]];
const SUBJECTS: &[&[&str]] = &[&["it's"], &["they're"], &["it", "is"], &["they", "are"]];
const SUBJECTS_OR_BUT: &[&[&str]] = &[&["it's"], &["they're"], &["it", "is"], &["they", "are"], &["but"], &["rather"]];
const MERELY: &[&[&str]] = &[&["just"], &["merely"], &["simply"]];
const ABOUT_OR_ARTICLE: &[&[&str]] = &[&["about"], &["a"], &["an"], &["the"]];

/// Finds the five patterns of the rule, each as anchor words in order inside one sentence.
///
/// The second pattern reads two adjacent sentences.
/// A hit starts at the first anchor and ends at the last place of the last anchor in the sentence.
struct NegativeParallelismMatcher;

/// The tokens of one sentence.
struct Sentence<'a> {
    text: &'a str,
    words: &'a Words,
    /// The index of the first token of the sentence and the index after its last.
    lo: usize,
    hi: usize,
}

impl Sentence<'_> {
    fn token(&self, index: usize) -> Option<&Token> {
        self.words.tokens.get(index).filter(|_| index >= self.lo && index < self.hi)
    }

    /// Returns the form of the token `index` if it is a word, and `""` otherwise.
    /// A word that a letter outside ASCII touches is no word of an anchor.
    fn word(&self, index: usize) -> &str {
        let Some(token) = self.token(index).filter(|token| token.kind == TokenKind::Word) else {
            return "";
        };
        let tokens = &self.words.tokens;
        let before = index.checked_sub(1).and_then(|at| tokens.get(at));
        let after = tokens.get(index + 1);
        if before.is_some_and(|other| other.kind == TokenKind::Foreign && other.end == token.start)
            || after.is_some_and(|other| other.kind == TokenKind::Foreign && other.start == token.end)
        {
            return "";
        }
        self.words.form(index)
    }

    /// Returns the index after the words `sequence` that start at `index`, with white space between them.
    fn run(&self, index: usize, sequence: &[&str]) -> Option<usize> {
        for (at, word) in sequence.iter().enumerate() {
            let token = self.token(index + at)?;
            if self.word(index + at) != *word || (at > 0 && !token.ws_before) {
                return None;
            }
        }
        Some(index + sequence.len())
    }

    /// Returns the index after the first of `options` that starts at `index`.
    fn first(&self, index: usize, options: &[&[&str]]) -> Option<usize> {
        options.iter().find_map(|sequence| self.run(index, sequence))
    }

    /// Like `first`, with white space before the words.
    fn after_space(&self, index: usize, options: &[&[&str]]) -> Option<usize> {
        self.token(index).filter(|token| token.ws_before)?;
        self.first(index, options)
    }

    /// Returns the end of the last place from `from` on where a mark of `marks` and then one of `closers` stand.
    fn last_mark(&self, from: usize, marks: &str, closers: &[&[&str]]) -> Option<usize> {
        (from..self.hi)
            .rev()
            .filter(|&index| {
                self.token(index).is_some_and(|token| {
                    token.kind == TokenKind::Punct
                        && self.text[token.start..token.end].chars().all(|ch| marks.contains(ch))
                })
            })
            .find_map(|index| self.first(index + 1, closers))
            .map(|end| self.words.tokens[end - 1].end)
    }

    /// Returns the end of the last place from `from` on where the words `sequence` stand.
    fn last_run(&self, from: usize, sequence: &[&str]) -> Option<usize> {
        (from..self.hi).rev().find_map(|index| self.run(index, sequence)).map(|end| self.words.tokens[end - 1].end)
    }

    /// Returns the end of `It is a` that opens the sentence after one that ends in a period, or `None`.
    fn second_sentence(&self, next: Option<&crate::extract::document::Span>) -> Option<usize> {
        let tokens = &self.words.tokens;
        let last = tokens.get(self.hi.checked_sub(1)?)?;
        let next = next?;
        let between = self.text.get(last.end..next.start)?;
        if self.text.get(last.start..last.end) != Some(".")
            || between.is_empty()
            || !between.chars().all(char::is_whitespace)
        {
            return None;
        }
        let lo = self.hi;
        let hi = tokens.partition_point(|token| token.start < next.end);
        let second = Sentence { text: self.text, words: self.words, lo, hi };
        let subject = second.after_space(lo, SUBJECTS)?;
        let article = second.after_space(subject, ARTICLES)?;
        Some(tokens[article - 1].end)
    }
}

impl Matcher for NegativeParallelismMatcher {
    fn kind(&self) -> &'static str {
        "anchors"
    }

    fn prepare(&self) {}

    fn find(&self, unit: &UnitText<'_>, out: &mut Vec<Hit>) {
        let words = unit.words();
        let spans = unit.sentences();
        let tokens = &words.tokens;
        let range = |span: &crate::extract::document::Span| {
            (
                tokens.partition_point(|token| token.start < span.start),
                tokens.partition_point(|token| token.start < span.end),
            )
        };
        // The candidates as (start, pattern, end), one for each start and pattern.
        let mut found: Vec<(usize, u8, usize)> = Vec::new();
        for (number, span) in spans.iter().enumerate() {
            let (lo, hi) = range(span);
            let sentence = Sentence { text: unit.text, words, lo, hi };
            for (index, token) in tokens.iter().enumerate().take(hi).skip(lo) {
                let start = token.start;
                let mut add = |pattern: u8, end: Option<usize>| found.extend(end.map(|end| (start, pattern, end)));
                let anchored =
                    |after: Option<usize>, options: &[&[&str]]| after.and_then(|at| sentence.after_space(at, options));
                match sentence.word(index) {
                    "not" => {
                        let only = sentence.after_space(index + 1, &[&["only"]]);
                        add(3, only.and_then(|at| sentence.last_run(at, &["but", "also"])));
                        let merely = anchored(Some(index + 1), MERELY);
                        let about = anchored(merely, ABOUT_OR_ARTICLE);
                        add(4, about.and_then(|at| sentence.last_mark(at, "—–,", &[&["but"]])));
                    }
                    "less" => {
                        let about = sentence.after_space(index + 1, &[&["about"]]);
                        add(5, about.and_then(|at| sentence.last_run(at, &["and", "more", "about"])));
                    }
                    "is" | "are" | "was" | "were" | "it's" | "they're" | "isn't" | "aren't" | "wasn't" | "weren't" => {
                        let only = anchored(sentence.first(index, BE_NOT), ONLY);
                        add(1, only.and_then(|at| sentence.last_mark(at, "—–,;:", SUBJECTS_OR_BUT)));
                        let article = anchored(sentence.first(index, OPENERS), ARTICLES);
                        if article.is_some() {
                            add(2, sentence.second_sentence(spans.get(number + 1)));
                        }
                    }
                    _ => {}
                }
            }
        }
        found.sort_unstable();
        let mut next = 0;
        for (start, _, end) in found {
            if start >= next {
                out.push(Hit::new(start, end));
                next = end;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::document::Scope;
    use crate::extract::prose::sentences::sentences;

    /// Returns the text of each hit of the rule in `text`.
    fn found(text: &str) -> Vec<&str> {
        let spans = sentences(text);
        let unit = UnitText::new(text, Scope::Paragraph, &spans);
        let mut hits = Vec::new();
        MATCHER.find(&unit, &mut hits);
        hits.iter().map(|hit| &text[hit.start..hit.end]).collect()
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
            assert_eq!(found(text).len(), 1, "{text}");
        }
        assert_eq!(
            found("A is not only fast but also small, and it is not only cheap but also light."),
            ["not only fast but also small, and it is not only cheap but also"]
        );
    }

    #[test]
    fn a_stop_inside_a_number_does_not_end_the_sentence() {
        assert_eq!(found("This is not only 3.5 times faster but also safer."), ["not only 3.5 times faster but also"]);
        assert_eq!(found("It is not only fast. We also like it but also."), Vec::<&str>::new());
    }

    #[test]
    fn a_long_gap_in_one_sentence_is_a_finding() {
        let gap = "very ".repeat(30);
        let text = format!("It is not only {gap}fast but also small.");
        assert_eq!(found(&text), [&text[6..text.len() - 7]]);
    }

    #[test]
    fn the_second_pattern_reads_a_sentence_that_ends_in_a_period_and_the_one_after_it() {
        assert_eq!(found("This is not a bug. It is a feature."), ["is not a bug. It is a"]);
        assert_eq!(found("This isn't a bug.\nThey're the feature."), ["isn't a bug.\nThey're the"]);
        assert_eq!(found("Is this not a bug? It is a feature."), Vec::<&str>::new());
        assert_eq!(found("This is not a bug. It is cleared."), Vec::<&str>::new());
    }

    #[test]
    fn an_anchor_word_does_not_touch_a_letter_outside_ascii() {
        assert_eq!(found("It is not한 only fast but also small."), Vec::<&str>::new());
    }
}
