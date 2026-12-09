// SPDX-License-Identifier: MIT

use super::super::rule::{Examples, Hit, Matcher, Meta, Reads, Rule};
use super::super::unit::{TokenKind, UnitText};
use crate::diagnostic::Severity;

pub(super) static REPEATED_WORD: Rule = Rule {
    meta: Meta {
        name: "RepeatedWord",
        reports_as: None,
        description: "A function word that repeats right after itself.",
        notes: &[
            "A function word that stands twice in a row, such as `the the`, is a slip of the writer, and a reader stumbles on it, most of all when a line break falls between the two.",
            "Delete one of the two.",
            "The rule reads function words only, because a repeated name or value is normal in code, such as `x x` in a rewrite pattern or `0 0` in a table.",
            "`that that` is correct English, so it is no finding.",
            "A pair that a slash or a hyphen touches, such as `logical-and and` or `for for/each`, is no repeat.",
        ],
        message: "'%s' is repeated. Delete one of the two.",
        level: Severity::Warning,
        reads: Reads::Default,
        examples: Examples {
            positive: &["The the buffer is full.", "We copy the\nthe buffer."],
            negative: &[
                "The buffer is full.",
                "The value is 0 0.",
                "Pass x x to the macro.",
                "Say that that case is rare.",
                "It is useful for for/each loops.",
                "Logical-and and logical-or do not inline.",
            ],
        },
    },
    matcher: &MATCHER,
};

/// The words that the rule reads, in lowercase.
const WORDS: &[&str] = &[
    "the", "to", "and", "of", "in", "on", "is", "it", "be", "that", "with", "for", "as", "at", "by", "this", "are",
    "was", "not",
];

static MATCHER: RepeatedWordMatcher = RepeatedWordMatcher;

/// Finds two adjacent words of `WORDS` that are the same word.
///
/// Only white space stands between the two, and no `-` or `/` touches the pair.
/// An apostrophe ends a word here, so `it it's` is a repeat of `it`.
struct RepeatedWordMatcher;

/// Returns the part of the word `token` after its last apostrophe, with its start in `text`.
fn after_apostrophes(text: &str, start: usize) -> (usize, &str) {
    let cut = text.rfind(['\'', '’']).map_or(0, |at| at + text[at..].chars().next().map_or(1, char::len_utf8));
    (start + cut, &text[cut..])
}

/// Returns the part of the word `text` before its first apostrophe.
fn before_apostrophes(text: &str) -> &str {
    &text[..text.find(['\'', '’']).unwrap_or(text.len())]
}

impl Matcher for RepeatedWordMatcher {
    fn kind(&self) -> &'static str {
        "pairs"
    }

    fn prepare(&self) {}

    fn find(&self, unit: &UnitText<'_>, out: &mut Vec<Hit>) {
        let text = unit.text;
        let tokens = &unit.words().tokens;
        let mut index = 0;
        while let (Some(first), Some(second)) = (tokens.get(index), tokens.get(index + 1)) {
            index += 1;
            if first.kind != TokenKind::Word || second.kind != TokenKind::Word {
                continue;
            }
            let (start, left) = after_apostrophes(&text[first.start..first.end], first.start);
            let right = before_apostrophes(&text[second.start..second.end]);
            let end = second.start + right.len();
            let between = &text.as_bytes()[first.end..second.start];
            let apart = !between.is_empty() && between.iter().all(|byte| matches!(byte, b' ' | b'\t'..=b'\r'));
            if !apart || !left.eq_ignore_ascii_case(right) || !WORDS.iter().any(|word| left.eq_ignore_ascii_case(word))
            {
                continue;
            }
            let joined = |at: Option<&u8>| matches!(at, Some(b'-' | b'/'));
            let before = start.checked_sub(1).and_then(|at| text.as_bytes().get(at));
            if joined(before) || joined(text.as_bytes().get(end)) {
                continue;
            }
            // The next pair starts after this one, whether or not the pair is a finding.
            index += 1;
            if left.eq_ignore_ascii_case("that") {
                continue;
            }
            out.push(Hit::new(start, end));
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
    fn two_equal_function_words_with_white_space_between_are_a_repeat_in_any_case() {
        assert_eq!(found("The the buffer. We copy the\n  the buffer. IT it."), ["The the", "the\n  the", "IT it"]);
        assert_eq!(found("Call it it's way."), ["it it"]);
    }

    #[test]
    fn each_pair_is_one_finding_and_the_next_pair_starts_after_it() {
        assert_eq!(found("the the the the the"), ["the the", "the the"]);
        assert_eq!(found("that that that"), Vec::<&str>::new());
    }

    #[test]
    fn a_pair_that_a_slash_or_a_hyphen_touches_is_no_repeat_and_the_next_pair_still_reads() {
        assert_eq!(found("for for/each and-and and"), Vec::<&str>::new());
        assert_eq!(found("-the the the, the the/"), ["the the"]);
    }

    #[test]
    fn only_ascii_white_space_joins_a_pair_and_only_function_words_repeat() {
        assert_eq!(found("the\u{a0}the, x x, 0 0, the, the, the.the, a a"), Vec::<&str>::new());
        assert_eq!(found("o'the the"), ["the the"]);
    }
}
