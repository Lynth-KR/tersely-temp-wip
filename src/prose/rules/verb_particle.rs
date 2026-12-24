// SPDX-License-Identifier: MIT
//! The verb + particle matcher finds the hits of a rule.
//! The rule is a table of verbs, the particles that each verb accepts, and the verb to use instead.
//!
//! A hit consists of a verb form, a gap of up to a few words and a particle of that verb.
//! For example, `set it up` is a hit.
//! A stop word ends the gap, so no word in the gap is a stop word.
//! A gap word is a plain word with whitespace before it.
//! A word with an apostrophe is not a gap word, and neither is a mark or code.
//! An apostrophe ends a word just as a regular expression boundary does.
//! So `l'add up` and `set up's` are hits.
//! The matcher tries the particles of a verb in the order of its table.
//! The first particle that fits wins, even where a later particle has a shorter gap.
//! The next search starts where a hit ends.
//! The message shows the verb to use instead of the hit.
//! The matcher produces no edit, because the form of the verb and the place of its object depend on the sentence.

use std::collections::HashMap;
use std::sync::OnceLock;

use super::rule::{Hit, Matcher};
use super::unit::{TokenKind, TokenizedUnit, UnitText};

/// This enum defines a condition under which an entry does not count.
#[derive(Clone, Copy, Debug)]
pub(super) enum Except {
    /// When this text precedes the verb directly, the particle does not count.
    After(&'static str),
    /// When this word precedes the verb with whitespace between them, the particle does not count.
    /// The whitespace can contain a line break.
    AfterWord(&'static str),
    /// When these words follow the verb after whitespace, the particle does not count.
    /// The whitespace can contain a line break.
    VerbThen(&'static [&'static str]),
    /// When this word follows the particle after whitespace, the particle does not count.
    /// The whitespace can contain a line break.
    ParticleThen(&'static str),
}

/// A `Particle` is one particle of a verb, with the verb to use instead.
#[derive(Clone, Copy, Debug)]
pub(super) struct Particle {
    word: &'static str,
    replacement: &'static str,
    allows_gap: bool,
    except: Option<Except>,
}

impl Particle {
    pub(super) const fn new(word: &'static str, replacement: &'static str) -> Self {
        Self { word, replacement, allows_gap: true, except: None }
    }

    /// The particle follows the verb directly.
    pub(super) const fn no_gap(self) -> Self {
        Self { allows_gap: false, ..self }
    }

    pub(super) const fn except(self, except: Except) -> Self {
        Self { except: Some(except), ..self }
    }
}

/// A `Verb` has its forms in lowercase and the particles that it accepts in the order that they win.
#[derive(Clone, Copy, Debug)]
pub(super) struct Verb {
    forms: &'static [&'static str],
    particles: &'static [Particle],
}

impl Verb {
    pub(super) const fn new(forms: &'static [&'static str], particles: &'static [Particle]) -> Self {
        Self { forms, particles }
    }
}

/// This struct specifies what a verb + particle rule states.
pub(super) struct VerbParticleSpec {
    /// The verb and the particle have at most this many words between them.
    pub(super) max_gap: usize,
    /// These words (lowercase) end a gap.
    /// No word of the gap is one of them.
    pub(super) stop_words: &'static [&'static str],
    pub(super) verbs: &'static [Verb],
}

struct VerbParticleMatch {
    last_token_index: usize,
    end_byte: usize,
    replacement: &'static str,
}

/// This is the matcher of a verb + particle rule, which indexes the verb forms at its first `prepare` or `find`.
pub(crate) struct VerbParticle {
    spec: VerbParticleSpec,
    /// This field maps each form to its verb, as an index into `spec.verbs`.
    verb_index_by_form: OnceLock<HashMap<&'static str, usize>>,
}

impl VerbParticle {
    pub(super) const fn new(spec: VerbParticleSpec) -> Self {
        Self { spec, verb_index_by_form: OnceLock::new() }
    }

    fn verb_index_by_form(&self) -> &HashMap<&'static str, usize> {
        self.verb_index_by_form.get_or_init(|| {
            let forms = self.spec.verbs.iter().enumerate();
            forms.flat_map(|(verb_index, entry)| entry.forms.iter().map(move |form| (*form, verb_index))).collect()
        })
    }

    #[cfg(test)]
    pub(super) fn spec(&self) -> &VerbParticleSpec {
        &self.spec
    }

    /// Returns the index of the last token, the end byte offset and the replacement for the verb at `verb_token_index`.
    /// The verb starts at the byte `verb_start`.
    /// If no particle fits, `hit_of` returns `None`.
    fn hit_of(
        &self,
        text: &str,
        tokenized_unit: &TokenizedUnit,
        verb_token_index: usize,
        verb_start: usize,
        verb: &Verb,
    ) -> Option<VerbParticleMatch> {
        let is_word_form =
            |index: usize, form: &str| is_spaced_word(tokenized_unit, index) && tokenized_unit.form(index) == form;
        for particle in verb.particles {
            match particle.except {
                Some(Except::After(before)) if text.get(..verb_start).is_some_and(|head| head.ends_with(before)) => {
                    continue;
                }
                Some(Except::AfterWord(before))
                    if verb_token_index > 0
                        && is_spaced_word(tokenized_unit, verb_token_index)
                        && tokenized_unit
                            .tokens
                            .get(verb_token_index - 1)
                            .is_some_and(|token| token.kind == TokenKind::Word)
                        && tokenized_unit.form(verb_token_index - 1) == before =>
                {
                    continue;
                }
                Some(Except::VerbThen(follow))
                    if follow
                        .iter()
                        .enumerate()
                        .all(|(offset, word)| is_word_form(verb_token_index + 1 + offset, word)) =>
                {
                    continue;
                }
                _ => {}
            }
            let max_gap = if particle.allows_gap { self.spec.max_gap } else { 0 };
            for gap in 0..=max_gap {
                let last_token_index = verb_token_index + 1 + gap;
                if gap > 0 {
                    let gap_word_index = last_token_index - 1;
                    if !is_spaced_word(tokenized_unit, gap_word_index)
                        || tokenized_unit.form(gap_word_index).contains('\'')
                        || self.spec.stop_words.contains(&tokenized_unit.form(gap_word_index))
                    {
                        break;
                    }
                }
                let Some(token) = tokenized_unit
                    .tokens
                    .get(last_token_index)
                    .filter(|_| is_spaced_word(tokenized_unit, last_token_index))
                else {
                    continue;
                };
                let form = tokenized_unit.form(last_token_index);
                let is_whole_word = form == particle.word;
                // An apostrophe ends the particle, as a word boundary does, for example in `out's`.
                let ends_before_apostrophe =
                    form.strip_prefix(particle.word).is_some_and(|rest| rest.starts_with('\''));
                if !is_whole_word && !ends_before_apostrophe {
                    continue;
                }
                if is_whole_word
                    && matches!(particle.except, Some(Except::ParticleThen(after)) if is_word_form(last_token_index + 1, after))
                {
                    continue;
                }
                let end_byte = if is_whole_word { token.range.end } else { token.range.start + particle.word.len() };
                return Some(VerbParticleMatch { last_token_index, end_byte, replacement: particle.replacement });
            }
        }
        None
    }
}

/// Reports whether the token `index` is a word with whitespace before it.
fn is_spaced_word(tokenized_unit: &TokenizedUnit, index: usize) -> bool {
    tokenized_unit.tokens.get(index).is_some_and(|token| token.kind == TokenKind::Word && token.has_leading_whitespace)
}

impl Matcher for VerbParticle {
    fn prepare(&self) {
        self.verb_index_by_form();
    }

    fn find(&self, unit: &UnitText<'_>, hits: &mut Vec<Hit>) {
        let verb_index_by_form = self.verb_index_by_form();
        let tokenized_unit = unit.tokenized();
        let mut token_index = 0;
        while let Some(token) = tokenized_unit.tokens.get(token_index) {
            // An apostrophe ends a word, so `l'add up` contains the verb `add`.
            let form = tokenized_unit.form(token_index);
            let tail = form.rsplit('\'').next().unwrap_or(form);
            let verb_entry = (token.kind == TokenKind::Word)
                .then(|| verb_index_by_form.get(tail))
                .flatten()
                .and_then(|&verb_index| self.spec.verbs.get(verb_index));
            let verb_start = token.range.end - tail.len();
            let matched =
                verb_entry.and_then(|verb| self.hit_of(unit.text, tokenized_unit, token_index, verb_start, verb));
            if let Some(matched) = matched {
                hits.push(Hit::new(verb_start..matched.end_byte).with_hint(matched.replacement));
                token_index = matched.last_token_index + 1;
            } else {
                token_index += 1;
            }
        }
    }

    #[cfg(test)]
    fn as_verb_particle(&self) -> Option<&VerbParticle> {
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::super::RULES;
    use super::*;
    use crate::parse::Scope;

    const TABLE: VerbParticleSpec = VerbParticleSpec {
        max_gap: 2,
        stop_words: &["of", "to"],
        verbs: &[
            Verb::new(&["set", "sets"], &[Particle::new("up", "configure"), Particle::new("off", "separate")]),
            Verb::new(&["make"], &[Particle::new("up", "invent").except(Except::After("-"))]),
            Verb::new(&["take"], &[Particle::new("over", "replace").except(Except::VerbThen(&["precedence", "over"]))]),
            Verb::new(&["write"], &[Particle::new("out", "state").except(Except::ParticleThen("of"))]),
            Verb::new(&["hand"], &[Particle::new("over", "pass").except(Except::AfterWord("by"))]),
            Verb::new(&["handing"], &[Particle::new("over", "pass")]),
            Verb::new(&["hold"], &[Particle::new("on", "wait").no_gap()]),
        ],
    };

    /// Returns the hits of `TABLE` in `text` as the matched text and the verb to use instead.
    fn matched_hits(text: &str) -> Vec<(String, &'static str)> {
        let matcher = VerbParticle::new(TABLE);
        let unit = UnitText::new(text, Scope::Paragraph, &[]);
        let mut hits = Vec::new();
        matcher.find(&unit, &mut hits);
        hits.iter().map(|hit| (text[hit.range.clone()].to_string(), hit.hint.unwrap_or_default())).collect()
    }

    fn no_matches() -> Vec<String> {
        Vec::new()
    }

    fn matched_texts(text: &str) -> Vec<String> {
        matched_hits(text).into_iter().map(|(matched, _)| matched).collect()
    }

    #[test]
    fn a_particle_follows_its_verb_after_up_to_the_most_words() {
        assert_eq!(matched_texts("Set up it."), ["Set up"]);
        assert_eq!(matched_texts("Sets it up."), ["Sets it up"]);
        assert_eq!(matched_texts("Set the flag up."), ["Set the flag up"]);
        assert_eq!(matched_texts("Set the new flag up."), no_matches());
    }

    #[test]
    fn a_gap_ends_at_a_stop_word_a_mark_an_apostrophe_or_code() {
        assert_eq!(matched_texts("Set it to up."), no_matches());
        assert_eq!(matched_texts("Set it, up."), no_matches());
        assert_eq!(matched_texts("Set user's up."), no_matches());
        assert_eq!(matched_texts("Set `x` up."), no_matches());
        assert_eq!(matched_texts("Set it. Up."), no_matches());
        assert_eq!(matched_texts("Set 3 up."), ["Set 3 up"]);
    }

    #[test]
    fn the_verb_and_the_particle_are_whole_plain_words() {
        assert_eq!(matched_texts("Settle up. Setup. Set upon it. Set_up. Reset up."), no_matches());
        assert_eq!(matched_texts("Re-set up it. Set up을 now."), ["set up", "Set up"]);
    }

    #[test]
    fn an_apostrophe_ends_a_word_as_a_word_boundary_does() {
        assert_eq!(matched_texts("Say l'set up."), ["set up"]);
        assert_eq!(matched_texts("Set up's end."), ["Set up"]);
        assert_eq!(matched_texts("Say l\u{2019}set up\u{2019}s end."), ["set up"]);
        assert_eq!(matched_texts("Write out's of it."), ["Write out"]);
    }

    #[test]
    fn the_particles_of_a_verb_win_in_the_order_of_the_table_not_by_the_shortest_gap() {
        assert_eq!(matched_hits("Set off the up."), [("Set off the up".to_string(), "configure")]);
        assert_eq!(matched_hits("Set off the box."), [("Set off".to_string(), "separate")]);
        assert_eq!(
            matched_hits("Set up. Set off."),
            [("Set up".to_string(), "configure"), ("Set off".to_string(), "separate")]
        );
    }

    #[test]
    fn the_next_search_starts_where_a_hit_ends() {
        assert_eq!(matched_texts("Set it up up."), ["Set it up"]);
        assert_eq!(matched_texts("Set it set it up up."), ["set it up"]);
    }

    #[test]
    fn an_entry_without_a_gap_requires_the_particle_directly() {
        assert_eq!(matched_texts("Hold on."), ["Hold on"]);
        assert_eq!(matched_texts("Hold it on."), no_matches());
    }

    #[test]
    fn a_verb_after_a_hyphen_is_no_hit_when_its_entry_says_so() {
        assert_eq!(matched_texts("Make up a name."), ["Make up"]);
        assert_eq!(matched_texts("Pass --make up."), no_matches());
        assert_eq!(matched_texts("Pass make up."), ["make up"]);
    }

    #[test]
    fn a_verb_after_the_word_of_an_exception_is_no_hit() {
        assert_eq!(matched_texts("Choose it by hand over the default."), no_matches());
        assert_eq!(matched_texts("By\nhand over the default."), no_matches());
        assert_eq!(matched_texts("Avoid copying by handing over the buffer."), ["handing over"]);
        assert_eq!(matched_texts("Pass by, hand over the keys."), ["hand over"]);
        assert_eq!(matched_texts("Keep it nearby hand over there."), ["hand over"]);
    }

    #[test]
    fn a_verb_followed_by_the_words_of_an_exception_is_no_hit() {
        assert_eq!(matched_texts("Rules take precedence over defaults."), no_matches());
        assert_eq!(matched_texts("Rules take the precedence over defaults."), ["take the precedence over"]);
        assert_eq!(matched_texts("The team will take over."), ["take over"]);
    }

    #[test]
    fn a_particle_before_the_word_of_an_exception_is_no_hit_and_a_longer_gap_may_still_hit() {
        assert_eq!(matched_texts("Avoid write out of bounds."), no_matches());
        assert_eq!(matched_texts("Write out the file of notes."), ["Write out"]);
        assert_eq!(matched_texts("Write out out of it."), ["Write out"]);
        assert_eq!(matched_texts("Write out. Of course."), ["Write out"]);
    }

    #[test]
    fn the_hit_names_the_verb_to_use_instead() {
        assert_eq!(matched_hits("We make up a name."), [("make up".to_string(), "invent")]);
    }

    #[test]
    fn every_verb_form_names_one_verb_and_each_particle_is_listed_once_per_verb() -> Result<(), &'static str> {
        let rule = RULES.iter().find(|rule| rule.meta.name == "phrasal-verbs");
        let matcher = rule.and_then(|rule| rule.matcher.as_verb_particle());
        let spec = matcher.map(VerbParticle::spec).ok_or("phrasal-verbs is a verb + particle rule")?;
        let mut forms = std::collections::HashSet::new();
        for verb in spec.verbs {
            for form in verb.forms {
                assert!(forms.insert(*form), "{form} belongs to two verbs");
                assert_eq!(*form, form.to_ascii_lowercase());
            }
            let mut particles = std::collections::HashSet::new();
            for particle in verb.particles {
                assert!(particles.insert(particle.word), "{} {} is listed twice", verb.forms[0], particle.word);
                assert_ne!(particle.replacement, "");
            }
        }
        assert!(spec.stop_words.iter().all(|word| *word == word.to_ascii_lowercase()));
        Ok(())
    }

    #[test]
    fn a_text_with_no_words_has_no_hit() {
        assert_eq!(matched_texts(""), no_matches());
        assert_eq!(matched_texts("..."), no_matches());
    }
}
