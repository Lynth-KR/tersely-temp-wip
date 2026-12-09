// SPDX-License-Identifier: MIT

use std::sync::LazyLock;

use super::super::class::{ADVERBS, COMPARATIVES, WordClass, WordList};
use super::super::rule::{Examples, Hit, Matcher, Meta, Reads, Rule};
use super::super::unit::{TokenKind, UnitText, Words};
use crate::diagnostic::Severity;

pub(super) static TRICOLON: Rule = Rule {
    meta: Meta {
        name: "Tricolon",
        reports_as: None,
        description: "Three adverbs or three comparatives in a row.",
        notes: &[
            "The rule-of-three habit: three parallel modifiers where one is enough.",
            "The rule is deliberately narrow (adverb and comparative triples only).",
            "An adverb ends in `ly` and a comparative in `er`, and the word lists of the dictionary of Harper say which words are adverbs and comparatives, so `buffer, parser, and writer` is no finding.",
            "Plain three-item lists are normal English, so the rule does not flag them.",
        ],
        message: "Three items in a row: '%s'. Keep each item that makes a claim of its own, and cut the rest.",
        level: Severity::Suggestion,
        reads: Reads::Default,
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

/// Finds three items of one word class in a comma list.
/// The items are three adverbs, three comparatives, or three words with `more` or `less` before each.
struct TricolonMatcher;

/// What one item of the list is.
#[derive(Clone, Copy)]
enum Item {
    /// A word that ends in `ending` and belongs to `class`.
    Class(&'static str, &'static LazyLock<WordList>),
    /// Any word after `more` or `less`.
    Degree,
}

const ITEMS: [Item; 3] = [Item::Class("ly", &ADVERBS), Item::Degree, Item::Class("er", &COMPARATIVES)];

/// The tokens of a unit, which the reading of one list asks.
struct Reader<'a> {
    text: &'a str,
    words: &'a Words,
}

impl Reader<'_> {
    /// Returns the form of the token `index` if it is a word of ASCII letters, digits and `_` only.
    fn word(&self, index: usize) -> Option<&str> {
        let token = self.words.tokens.get(index).filter(|token| token.kind == TokenKind::Word)?;
        let plain = self.text[token.start..token.end].bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
        plain.then(|| self.words.form(index))
    }

    fn spaced(&self, index: usize) -> bool {
        self.words.tokens.get(index).is_some_and(|token| token.ws_before)
    }

    /// Returns the index after the item `item` that starts at `index`.
    fn item(&self, item: Item, index: usize) -> Option<usize> {
        let form = self.word(index)?;
        match item {
            Item::Class(ending, class) => {
                (form.len() > ending.len() && form.ends_with(ending) && class.contains(form)).then_some(index + 1)
            }
            Item::Degree => {
                (matches!(form, "more" | "less") && self.spaced(index + 1) && self.word(index + 1).is_some())
                    .then_some(index + 2)
            }
        }
    }

    /// Returns the index after `a, b, and c` that starts at `index`, with an `item` for each of `a`, `b` and `c`.
    fn list(&self, item: Item, index: usize) -> Option<usize> {
        let comma = |at: usize| {
            let token = self.words.tokens.get(at).filter(|token| !token.ws_before)?;
            (&self.text[token.start..token.end] == ",").then_some(at + 1)
        };
        let first = self.item(item, index)?;
        let second = comma(first).filter(|&at| self.spaced(at)).and_then(|at| self.item(item, at))?;
        let and = comma(second).filter(|&at| self.spaced(at) && self.word(at) == Some("and"))?;
        self.spaced(and + 1).then_some(and + 1).and_then(|at| self.item(item, at))
    }
}

impl Matcher for TricolonMatcher {
    fn kind(&self) -> &'static str {
        "classes"
    }

    fn prepare(&self) {
        LazyLock::force(&ADVERBS);
        LazyLock::force(&COMPARATIVES);
    }

    fn find(&self, unit: &UnitText<'_>, out: &mut Vec<Hit>) {
        let words = unit.words();
        let reader = Reader { text: unit.text, words };
        // The lists as (start, pattern, end), for each start and pattern.
        let mut found: Vec<(usize, usize, usize)> = Vec::new();
        for (index, token) in words.tokens.iter().enumerate() {
            if token.kind != TokenKind::Word {
                continue;
            }
            for (pattern, item) in ITEMS.iter().enumerate() {
                if let Some(end) = reader.list(*item, index) {
                    found.push((token.start, pattern, words.tokens[end - 1].end));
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
    fn three_adverbs_or_three_comparatives_in_a_comma_list_are_a_finding() {
        assert_eq!(found("It runs quickly, cleanly, and reliably."), ["quickly, cleanly, and reliably"]);
        assert_eq!(found("It is Bigger, faster,\nand smaller."), ["Bigger, faster,\nand smaller"]);
        assert_eq!(found("It is more clear, less short, and more 5."), ["more clear, less short, and more 5"]);
    }

    #[test]
    fn a_word_that_is_no_adverb_or_comparative_ends_the_list_whatever_its_ending() {
        assert_eq!(found("Read the buffer, parser, and writer."), Vec::<&str>::new());
        assert_eq!(found("Add the family, assembly, and supply."), Vec::<&str>::new());
        assert_eq!(found("It is faster, never, and smaller."), Vec::<&str>::new());
    }

    #[test]
    fn a_list_needs_the_comma_the_and_and_white_space_where_the_pattern_has_them() {
        assert_eq!(found("quickly , cleanly, and reliably"), Vec::<&str>::new());
        assert_eq!(found("quickly, cleanly and reliably"), Vec::<&str>::new());
        assert_eq!(found("quickly,cleanly, and reliably"), Vec::<&str>::new());
        assert_eq!(found("quickly, cleanly, or reliably"), Vec::<&str>::new());
    }

    #[test]
    fn the_next_list_starts_after_the_last_one() {
        assert_eq!(found("quickly, cleanly, and reliably, and slowly"), ["quickly, cleanly, and reliably"]);
    }
}
