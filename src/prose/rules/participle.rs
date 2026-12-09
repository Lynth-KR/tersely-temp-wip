// SPDX-License-Identifier: MIT
//! The matcher of a rule that finds an auxiliary verb, then up to a few words, then a word of a class.
//!
//! `PassiveVoice` (`is deleted`, `was not deleted`) and `PassiveGet` (`got deleted`) are two tables of this matcher.

use std::sync::OnceLock;

use super::class::{WordClass, words_of};
use super::engine::Class;
use super::rule::{Hit, Matcher};
use super::unit::{TokenKind, UnitText, Words};

/// What a rule of this matcher states.
pub(super) struct AuxiliarySpec {
    /// The auxiliary verbs, in lowercase.
    pub(super) auxiliaries: &'static [&'static str],
    /// The most words between the auxiliary and the last word.
    /// The match with the fewest words wins.
    pub(super) max_gap: usize,
    /// The words, in lowercase, that cannot stand between the two.
    pub(super) gap_not: &'static [&'static str],
    /// The class of the last word.
    pub(super) class: Class,
    /// The name under which the corrections of the class apply to this rule.
    pub(super) context: &'static str,
}

/// The matcher of an auxiliary verb, a gap of at most `max_gap` words, and a word of a class, in one sentence.
///
/// A rule reads ASCII words that only white space separates, as the expressions that it replaces read them.
/// The last word can carry an apostrophe and its ending, as in `is deleted's`, and the match then ends before it.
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
    #[expect(clippy::expect_used, reason = "a class that does not load is a defect that a test rules out")]
    fn class(&self) -> &'static dyn WordClass {
        *self.class.get_or_init(|| words_of(self.spec.class).expect("the class loads"))
    }

    /// Returns the end of the match that starts at the auxiliary `first`, if the words after it make one.
    ///
    /// The tokens `first..end` are the ones that the match can hold.
    fn match_from(&self, unit: &UnitText<'_>, words: &Words, first: usize, end: usize) -> Option<(usize, usize)> {
        let class = self.class();
        'gap: for gap in 0..=self.spec.max_gap {
            let last = first + gap + 1;
            if last >= end {
                return None;
            }
            for index in first + 1..=last {
                let token = words.tokens.get(index)?;
                let before = words.tokens.get(index - 1)?;
                let between = unit.text.get(before.end..token.start)?;
                let spaced = !between.is_empty() && between.bytes().all(|byte| byte.is_ascii_whitespace());
                if token.kind != TokenKind::Word || !spaced {
                    return None;
                }
                if index < last
                    && (unit.text.get(token.start..token.end)?.contains(['\'', '’'])
                        || self.spec.gap_not.contains(&words.form(index)))
                {
                    continue 'gap;
                }
            }
            let token = words.tokens.get(last)?;
            let text = unit.text.get(token.start..token.end)?;
            let word = text.split(['\'', '’']).next().unwrap_or(text);
            if class.contains_after(word, self.spec.context) {
                return Some((last, token.start + word.len()));
            }
        }
        None
    }
}

impl Matcher for AuxiliaryParticiple {
    fn kind(&self) -> &'static str {
        "auxiliary + participle"
    }

    fn prepare(&self) {
        self.class();
    }

    fn find(&self, unit: &UnitText<'_>, out: &mut Vec<Hit>) {
        let words = unit.words();
        for sentence in unit.sentences().iter() {
            let from = words.tokens.partition_point(|token| token.start < sentence.start);
            let to = words.tokens.partition_point(|token| token.end <= sentence.end);
            let mut index = from;
            while index < to {
                let token = &words.tokens[index];
                let is_auxiliary = token.kind == TokenKind::Word && self.spec.auxiliaries.contains(&words.form(index));
                match is_auxiliary.then(|| self.match_from(unit, words, index, to)).flatten() {
                    Some((last, end)) => {
                        out.push(Hit::new(token.start, end));
                        index = last + 1;
                    }
                    None => index += 1,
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
    use crate::extract::document::Scope;
    use crate::extract::document::Span;

    #[expect(clippy::expect_used, reason = "a test names a rule that exists")]
    fn rule(name: &str) -> &'static Rule {
        RULES.iter().copied().find(|rule| rule.meta.name == name).expect("the rule exists")
    }

    fn found<'a>(rule: &Rule, text: &'a str, sentences: &[Span]) -> Vec<&'a str> {
        let unit = UnitText::new(text, Scope::Paragraph, sentences);
        let mut hits = Vec::new();
        rule.matcher.find(&unit, &mut hits);
        hits.iter().map(|hit| &text[hit.start..hit.end]).collect()
    }

    fn voice(text: &str) -> Vec<&str> {
        found(rule("PassiveVoice"), text, &[Span::new(0, text.len())])
    }

    #[test]
    fn the_match_with_the_fewest_words_between_wins_and_one_word_between_is_allowed() {
        assert_eq!(voice("It is deleted."), ["is deleted"]);
        assert_eq!(voice("It is not deleted."), ["is not deleted"]);
        assert_eq!(voice("It was being written."), ["was being written"]);
        assert_eq!(voice("It is very often deleted."), Vec::<&str>::new());
        // `needed` is no participle after a be-verb, so the gap word is the last word.
        assert_eq!(voice("It is needed deleted."), ["is needed deleted"]);
    }

    #[test]
    fn a_determiner_cannot_stand_between_and_the_words_must_touch_through_white_space() {
        for text in
            ["It is the deleted one.", "It is a split file.", "It is, deleted.", "It is *** deleted.", "It is-deleted."]
        {
            assert_eq!(voice(text), Vec::<&str>::new(), "{text}");
        }
        assert_eq!(voice("It is\n  deleted."), ["is\n  deleted"]);
        assert_eq!(voice("It is\u{a0}deleted."), Vec::<&str>::new());
        assert_eq!(voice("It is theory deleted."), ["is theory deleted"]);
    }

    #[test]
    fn a_match_does_not_overlap_the_next_and_the_search_goes_on_after_a_miss() {
        assert_eq!(voice("It is is deleted, and was split."), ["is is deleted", "was split"]);
        assert_eq!(voice("It is been got written."), ["is been"]);
        assert_eq!(voice("Is it is is written."), ["is is written"]);
    }

    #[test]
    fn a_correction_of_the_context_applies_to_that_rule_only() {
        for word in ["gone", "needed", "preferred", "deprecated", "disabled", "enabled", "supported"] {
            assert_eq!(voice(&format!("It is {word}.")), Vec::<&str>::new(), "{word}");
            let text = format!("It got {word}.");
            assert_eq!(
                found(rule("PassiveGet"), &text, &[Span::new(0, text.len())]),
                [format!("got {word}")],
                "{word}"
            );
        }
    }

    #[test]
    fn the_last_word_ends_at_its_apostrophe_and_a_gap_word_has_none() {
        assert_eq!(voice("The file is deleted's."), ["is deleted"]);
        assert_eq!(voice("The file is user's deleted."), Vec::<&str>::new());
        assert_eq!(voice("The file is deleted’s."), ["is deleted"]);
    }

    #[test]
    fn a_match_stays_in_one_sentence_and_a_word_outside_ascii_is_no_word() {
        let text = "It is deleted later.";
        assert_eq!(found(rule("PassiveVoice"), text, &[Span::new(0, 5), Span::new(6, text.len())]), Vec::<&str>::new());
        assert_eq!(found(rule("PassiveVoice"), text, &[Span::new(0, 5), Span::new(3, text.len())]), ["is deleted"]);
        assert_eq!(voice("It is 한deleted."), Vec::<&str>::new());
        assert_eq!(voice("It is deleted한."), ["is deleted"]);
    }

    #[test]
    fn the_get_passive_reads_the_next_word_only() {
        fn get(text: &str) -> Vec<&str> {
            found(rule("PassiveGet"), text, &[Span::new(0, text.len())])
        }
        assert_eq!(get("It gets run and got deleted."), ["gets run", "got deleted"]);
        assert_eq!(get("It gets not deleted."), Vec::<&str>::new());
        assert_eq!(get("It is deleted."), Vec::<&str>::new());
    }
}
