// SPDX-License-Identifier: MIT

use std::sync::LazyLock;

use super::super::class::{GERMANIC_VERBS, WordClass, WordClassKind, words_of};
use super::super::rule::{Examples, Hit, Matcher, Meta, Rule, RuleScope};
use super::super::unit::{TokenKind, TokenizedUnit, UnitText};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static GERMANIC_VERB: Rule = Rule {
    meta: Meta {
        name: "germanic-verb",
        reports_as: None,
        description: "A basic verb of Germanic origin with many senses, such as `hold`, `keep`, `take` or `make`.",
        explanation: Explanation {
            coverage: &[
                "The rule reports a basic verb of Germanic origin with many senses, such as `hold`, `keep`, `take` or `make`.",
                "It cannot distinguish a literal sense from a figurative one, so its severity is `suggestion`.",
                "",
                "These texts are no findings:",
                "",
                "- A verb with one settled sense in programming, such as `read` and `set`",
                "- A word after an article or a possessive, because it is a noun there",
                "- The language `Go`",
                "- A part of a name, such as `go/doc` or `reader.go`",
                "- A form of `get` before a past participle, which `passive-voice` reports",
                "- A verb of a phrasal verb, which `phrasal-verbs` reports",
            ],
            reason: &[
                "Such a verb is clear in its literal sense, but in a figurative sense it can allow two readings.",
            ],
            resolution: &[
                "- Use a verb with one clear meaning in the context, such as `contain`, `retain`, `accept` or `produce`.",
                "- If the sense is literal, retain the verb.",
            ],
        },
        message: "'%s' is a basic verb with many senses, so it can be vague or figurative. Consider a verb with one clear meaning in this context.",
        severity: Severity::Suggestion,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &[
                "This list holds the names.",
                "The parser takes the label after it.",
                "Make sure that the file exists.",
                "The value comes from the cache.",
                "The list contains what the table holds.",
            ],
            negative: &[
                "This list contains the names.",
                "Go reads the comment before a declaration.",
                "The package go/doc and the file reader.go define the form.",
                "The site go.dev defines the form.",
                "The hold of the lock ends here.",
                "A given key maps to one row.",
                "The parser reads the label after it.",
            ],
        },
    },
    matcher: &MATCHER,
};

/// These words before a verb form mark it as a noun, such as `the hold` or `its make`.
const DETERMINERS: [&str; 10] = ["a", "an", "the", "its", "their", "our", "your", "his", "her", "my"];

/// These forms of `get` start a get-passive before a past participle.
const GET_FORMS: [&str; 5] = ["get", "gets", "got", "gotten", "getting"];

/// Reports whether a slash touches the word at `token_index`, or a dot joins it to a name.
/// A dot at the end of a sentence has whitespace or nothing after it, so it joins no name.
fn is_part_of_name(tokenized_unit: &TokenizedUnit, token_index: usize) -> bool {
    let touches_previous =
        |index: usize| tokenized_unit.tokens.get(index).is_some_and(|token| !token.has_leading_whitespace);
    let follows_separator = touches_previous(token_index)
        && token_index.checked_sub(1).is_some_and(|before| ["/", "."].contains(&tokenized_unit.form(before)));
    let precedes_separator = touches_previous(token_index + 1)
        && match tokenized_unit.form(token_index + 1) {
            "/" => true,
            "." => {
                touches_previous(token_index + 2)
                    && tokenized_unit.tokens.get(token_index + 2).is_some_and(|next| next.kind == TokenKind::Word)
            }
            _ => false,
        };
    follows_separator || precedes_separator
}

/// This matcher reports each word of `GERMANIC_VERBS` that functions as a verb.
struct GermanicVerbMatcher;

static MATCHER: GermanicVerbMatcher = GermanicVerbMatcher;

impl Matcher for GermanicVerbMatcher {
    fn prepare(&self) {
        LazyLock::force(&GERMANIC_VERBS);
    }

    fn find(&self, unit: &UnitText<'_>, hits: &mut Vec<Hit>) {
        let tokenized_unit = unit.tokenized();
        let mut phrasal_hits = Vec::new();
        super::phrasal_verbs::MATCHER.find(unit, &mut phrasal_hits);
        for (token_index, token) in tokenized_unit.tokens.iter().enumerate() {
            let form = tokenized_unit.form(token_index);
            if token.kind != TokenKind::Word || !GERMANIC_VERBS.contains(form) {
                continue;
            }
            // A capital outside the start of a sentence marks a name, and `Go` is a language at any place.
            let raw_word = &unit.text[token.range.clone()];
            let is_lowercase = !raw_word.bytes().any(|byte| byte.is_ascii_uppercase());
            let is_sentence_initial_capital = token.is_at_sentence_start
                && form != "go"
                && raw_word.bytes().next().is_some_and(|byte| byte.is_ascii_uppercase())
                && !raw_word[1..].bytes().any(|byte| byte.is_ascii_uppercase());
            let follows_determiner =
                token_index.checked_sub(1).is_some_and(|before| DETERMINERS.contains(&tokenized_unit.form(before)));
            let is_get_passive = GET_FORMS.contains(&form)
                && tokenized_unit.tokens.get(token_index + 1).is_some_and(|next| next.kind == TokenKind::Word)
                && words_of(WordClassKind::Participle)
                    .is_ok_and(|class| class.contains_after(tokenized_unit.form(token_index + 1), "get"));
            let is_in_phrasal_verb =
                phrasal_hits.iter().any(|hit| hit.range.start <= token.range.start && token.range.end <= hit.range.end);
            if (is_lowercase || is_sentence_initial_capital)
                && !follows_determiner
                && !is_get_passive
                && !is_in_phrasal_verb
                && !is_part_of_name(tokenized_unit, token_index)
            {
                hits.push(Hit::new(token.range.clone()));
            }
        }
    }
}
