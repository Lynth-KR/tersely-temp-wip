// SPDX-License-Identifier: MIT
//! A rule of this matcher finds an auxiliary verb, then up to a few words, then a word of a class.
//!
//! `passive-voice` (`is deleted`, `was not deleted`) and `passive-get` (`got deleted`) are two tables of this matcher.

use std::sync::OnceLock;

use super::class::{WordClass, WordClassKind, words_of};
use super::rule::{Hit, Matcher};
use super::unit::{TokenKind, TokenizedUnit, UnitText};

/// An `AuxiliarySpec` specifies what a rule of this matcher states.
pub(super) struct AuxiliarySpec {
    /// The field `auxiliaries` contains the auxiliary verbs, in lowercase.
    pub(super) auxiliaries: &'static [&'static str],
    /// The field `max_gap` is the most words between the auxiliary and the last word.
    /// The match with the fewest words wins.
    pub(super) max_gap: usize,
    /// The field `excluded_gap_words` contains the words, in lowercase, that cannot appear in the gap.
    pub(super) excluded_gap_words: &'static [&'static str],
    /// The field `class` is the class of the last word.
    pub(super) class: WordClassKind,
    /// The field `context` is the name under which the corrections of the class apply to this rule.
    pub(super) context: &'static str,
}

struct AuxiliaryParticipleMatch {
    last_token_index: usize,
    end_byte: usize,
}

/// This matcher finds an auxiliary verb, a gap of at most `max_gap` words, and a word of a class, in one sentence.
///
/// A rule reads ASCII words that only whitespace separates, as the expressions that it replaces read them.
/// The last word can have an apostrophe and an ending, as in `is deleted's`.
/// In that case, the match ends before the apostrophe.
pub(crate) struct AuxiliaryParticiple {
    spec: AuxiliarySpec,
    class: OnceLock<&'static dyn WordClass>,
}

impl AuxiliaryParticiple {
    pub(super) const fn new(spec: AuxiliarySpec) -> Self {
        Self { spec, class: OnceLock::new() }
    }

    /// Returns the class of the last word, which the first call loads.
    ///
    /// A class that does not load is a defect of the binary, and a test loads it.
    #[expect(clippy::expect_used, reason = "a class that does not load is a defect that a test prevents")]
    fn class(&self) -> &'static dyn WordClass {
        *self.class.get_or_init(|| words_of(self.spec.class).expect("the class loads"))
    }

    /// Returns the end of the match whose auxiliary is at `first_token_index`, if the words after it form a match.
    ///
    /// The tokens `first_token_index..end_token_index` are the ones that the match can contain.
    fn match_from(
        &self,
        unit: &UnitText<'_>,
        tokenized_unit: &TokenizedUnit,
        first_token_index: usize,
        end_token_index: usize,
    ) -> Option<AuxiliaryParticipleMatch> {
        let class = self.class();
        'gap: for gap in 0..=self.spec.max_gap {
            let last_token_index = first_token_index + gap + 1;
            if last_token_index >= end_token_index {
                return None;
            }
            for index in first_token_index + 1..=last_token_index {
                let token = tokenized_unit.tokens.get(index)?;
                let before = tokenized_unit.tokens.get(index - 1)?;
                let between = unit.text.get(before.range.end..token.range.start)?;
                let is_whitespace_separated =
                    !between.is_empty() && between.bytes().all(|byte| byte.is_ascii_whitespace());
                if token.kind != TokenKind::Word || !is_whitespace_separated {
                    return None;
                }
                if index < last_token_index
                    && (unit.text.get(token.range.clone())?.contains(['\'', '’'])
                        || self.spec.excluded_gap_words.contains(&tokenized_unit.form(index)))
                {
                    continue 'gap;
                }
            }
            let token = tokenized_unit.tokens.get(last_token_index)?;
            let text = unit.text.get(token.range.clone())?;
            let word = text.split(['\'', '’']).next().unwrap_or(text);
            if class.contains_after(word, self.spec.context) {
                return Some(AuxiliaryParticipleMatch { last_token_index, end_byte: token.range.start + word.len() });
            }
        }
        None
    }
}

impl Matcher for AuxiliaryParticiple {
    fn prepare(&self) {
        self.class();
    }

    fn find(&self, unit: &UnitText<'_>, hits: &mut Vec<Hit>) {
        let tokenized_unit = unit.tokenized();
        for sentence in unit.sentences().iter() {
            let first_token_index =
                tokenized_unit.tokens.partition_point(|token| token.range.start < sentence.start.get());
            let end_token_index = tokenized_unit.tokens.partition_point(|token| token.range.end <= sentence.end.get());
            let mut token_index = first_token_index;
            while token_index < end_token_index {
                let token = &tokenized_unit.tokens[token_index];
                let is_auxiliary =
                    token.kind == TokenKind::Word && self.spec.auxiliaries.contains(&tokenized_unit.form(token_index));
                match is_auxiliary
                    .then(|| self.match_from(unit, tokenized_unit, token_index, end_token_index))
                    .flatten()
                {
                    Some(matched) => {
                        hits.push(Hit::new(token.range.start..matched.end_byte));
                        token_index = matched.last_token_index + 1;
                    }
                    None => token_index += 1,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::RULES;
    use super::super::rule::Rule;
    use super::*;
    use crate::parse::{Scope, Span};

    #[expect(clippy::expect_used, reason = "a test names a rule that exists")]
    fn rule(name: &str) -> &'static Rule {
        RULES.iter().copied().find(|rule| rule.meta.name == name).expect("the rule exists")
    }

    fn matched_texts<'a>(rule: &Rule, text: &'a str, sentences: &[Span]) -> Vec<&'a str> {
        let unit = UnitText::new(text, Scope::Paragraph, sentences);
        let mut hits = Vec::new();
        rule.matcher.find(&unit, &mut hits);
        hits.iter().map(|hit| &text[hit.range.clone()]).collect()
    }

    fn passive_voice_matches(text: &str) -> Vec<&str> {
        matched_texts(rule("passive-voice"), text, &[Span::from_bytes(0, text.len())])
    }

    #[test]
    fn the_match_with_the_fewest_words_between_wins_and_one_word_between_is_allowed() {
        assert_eq!(passive_voice_matches("It is deleted."), ["is deleted"]);
        assert_eq!(passive_voice_matches("It is not deleted."), ["is not deleted"]);
        assert_eq!(passive_voice_matches("It was being written."), ["was being written"]);
        assert_eq!(passive_voice_matches("It is very often deleted."), Vec::<&str>::new());
        // `needed` is not a participle after a be-verb, so it is the word between `is` and `deleted`.
        // The match ends at `deleted`.
        assert_eq!(passive_voice_matches("It is needed deleted."), ["is needed deleted"]);
    }

    #[test]
    fn a_determiner_cannot_stand_between_and_the_words_must_touch_through_white_space() {
        for text in
            ["It is the deleted one.", "It is a split file.", "It is, deleted.", "It is *** deleted.", "It is-deleted."]
        {
            assert_eq!(passive_voice_matches(text), Vec::<&str>::new(), "{text}");
        }
        assert_eq!(passive_voice_matches("It is\n  deleted."), ["is\n  deleted"]);
        assert_eq!(passive_voice_matches("It is\u{a0}deleted."), Vec::<&str>::new());
        assert_eq!(passive_voice_matches("It is theory deleted."), ["is theory deleted"]);
    }

    #[test]
    fn a_match_does_not_overlap_the_next_and_the_search_continues_after_a_miss() {
        assert_eq!(passive_voice_matches("It is is deleted, and was split."), ["is is deleted", "was split"]);
        assert_eq!(passive_voice_matches("It is been got written."), ["is been"]);
        assert_eq!(passive_voice_matches("Is it is is written."), ["is is written"]);
    }

    #[test]
    fn a_correction_of_the_context_applies_to_that_rule_only() {
        for word in ["gone", "needed", "preferred", "deprecated", "disabled", "enabled", "supported"] {
            assert_eq!(passive_voice_matches(&format!("It is {word}.")), Vec::<&str>::new(), "{word}");
            let text = format!("It got {word}.");
            assert_eq!(
                matched_texts(rule("passive-get"), &text, &[Span::from_bytes(0, text.len())]),
                [format!("got {word}")],
                "{word}"
            );
        }
    }

    #[test]
    fn the_last_word_ends_at_its_apostrophe_and_a_gap_word_has_none() {
        assert_eq!(passive_voice_matches("The file is deleted's."), ["is deleted"]);
        assert_eq!(passive_voice_matches("The file is user's deleted."), Vec::<&str>::new());
        assert_eq!(passive_voice_matches("The file is deleted’s."), ["is deleted"]);
    }

    #[test]
    fn a_match_stays_in_one_sentence_and_a_word_outside_ascii_is_no_word() {
        let text = "It is deleted later.";
        assert_eq!(
            matched_texts(rule("passive-voice"), text, &[Span::from_bytes(0, 5), Span::from_bytes(6, text.len())]),
            Vec::<&str>::new()
        );
        assert_eq!(
            matched_texts(rule("passive-voice"), text, &[Span::from_bytes(0, 5), Span::from_bytes(3, text.len())]),
            ["is deleted"]
        );
        assert_eq!(passive_voice_matches("It is 한deleted."), Vec::<&str>::new());
        assert_eq!(passive_voice_matches("It is deleted한."), ["is deleted"]);
    }

    #[test]
    fn the_get_passive_reads_the_next_word_only() {
        fn passive_get_matches(text: &str) -> Vec<&str> {
            matched_texts(rule("passive-get"), text, &[Span::from_bytes(0, text.len())])
        }
        assert_eq!(passive_get_matches("It gets run and got deleted."), ["gets run", "got deleted"]);
        assert_eq!(passive_get_matches("It gets not deleted."), Vec::<&str>::new());
        assert_eq!(passive_get_matches("It is deleted."), Vec::<&str>::new());
    }
}
