// SPDX-License-Identifier: MIT
//! The verb + particle matcher: a rule that is a table of verbs, the particles that each verb takes, and the verb to
//! use instead.
//!
//! A hit is a form of a verb, up to a few words that no stop word ends, and a particle of that verb: `set it up`.
//! A gap word is a plain word with white space before it: a word with an apostrophe, a mark, or code is not one.
//! An apostrophe ends a word, as the boundary of a regular expression does: `l'add up` and `set up's` are hits.
//! The matcher tries the particles of a verb in the order of its table.
//! The first that fits wins, even where a later particle has a shorter gap.
//! The next search starts where a hit ends.
//! The message shows the verb to use instead of the hit.
//! No edit follows, because the form of the verb and the place of its object depend on the sentence.

use std::collections::HashMap;
use std::sync::OnceLock;

use super::rule::{Hit, Matcher};
use super::unit::{TokenKind, UnitText, Words};

/// A condition under which an entry does not count.
#[derive(Clone, Copy, Debug)]
pub(super) enum Except {
    /// The verb does not follow this text directly.
    After(&'static str),
    /// The verb does not count when these words follow it, one white space apart.
    VerbThen(&'static [&'static str]),
    /// The particle does not count when this word follows it, one white space apart.
    ParticleThen(&'static str),
}

/// One particle of a verb, with the verb to use instead.
#[derive(Clone, Copy, Debug)]
pub(super) struct Particle {
    word: &'static str,
    instead: &'static str,
    gap: bool,
    except: Option<Except>,
}

impl Particle {
    pub(super) const fn new(word: &'static str, instead: &'static str) -> Self {
        Self { word, instead, gap: true, except: None }
    }

    /// The particle follows the verb directly.
    pub(super) const fn no_gap(self) -> Self {
        Self { gap: false, ..self }
    }

    pub(super) const fn except(self, except: Except) -> Self {
        Self { except: Some(except), ..self }
    }
}

/// A verb: its forms in lowercase, and the particles that it takes in the order that they win.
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

/// What a verb + particle rule states.
pub(super) struct VerbParticleSpec {
    /// The most words between the verb and the particle.
    pub(super) max_gap: usize,
    /// The words (lowercase) that end a gap: no word of the gap is one of them.
    pub(super) stop: &'static [&'static str],
    pub(super) verbs: &'static [Verb],
}

/// The matcher of a verb + particle rule, which builds its index of verb forms at the first unit that it reads.
pub(crate) struct VerbParticle {
    spec: VerbParticleSpec,
    /// The verb of each form, as an index into `spec.verbs`.
    index: OnceLock<HashMap<&'static str, usize>>,
}

impl VerbParticle {
    pub(super) const fn new(spec: VerbParticleSpec) -> Self {
        Self { spec, index: OnceLock::new() }
    }

    fn index(&self) -> &HashMap<&'static str, usize> {
        self.index.get_or_init(|| {
            let forms = self.spec.verbs.iter().enumerate();
            forms.flat_map(|(verb, entry)| entry.forms.iter().map(move |form| (*form, verb))).collect()
        })
    }

    #[cfg(test)]
    pub(super) fn spec(&self) -> &VerbParticleSpec {
        &self.spec
    }

    /// Returns the last token of the hit of the verb in the token `at`, its end byte, and the verb to use instead.
    /// The verb starts at the byte `start`.
    /// No particle that fits gives `None`.
    fn hit_of(
        &self,
        text: &str,
        words: &Words,
        at: usize,
        start: usize,
        verb: &Verb,
    ) -> Option<(usize, usize, &'static str)> {
        let is = |index: usize, form: &str| plain(words, index) && words.form(index) == form;
        for particle in verb.particles {
            match particle.except {
                Some(Except::After(before)) if text.get(..start).is_some_and(|head| head.ends_with(before)) => {
                    continue;
                }
                Some(Except::VerbThen(follow))
                    if follow.iter().enumerate().all(|(offset, word)| is(at + 1 + offset, word)) =>
                {
                    continue;
                }
                _ => {}
            }
            let longest = if particle.gap { self.spec.max_gap } else { 0 };
            for gap in 0..=longest {
                let last = at + 1 + gap;
                if gap > 0 {
                    let word = last - 1;
                    if !plain(words, word)
                        || words.form(word).contains('\'')
                        || self.spec.stop.contains(&words.form(word))
                    {
                        break;
                    }
                }
                let Some(token) = words.tokens.get(last).filter(|_| plain(words, last)) else {
                    continue;
                };
                let form = words.form(last);
                let whole = form == particle.word;
                // An apostrophe ends the particle, as a word boundary does: `out's`.
                let before_apostrophe = form.strip_prefix(particle.word).is_some_and(|rest| rest.starts_with('\''));
                if !whole && !before_apostrophe {
                    continue;
                }
                if whole && matches!(particle.except, Some(Except::ParticleThen(after)) if is(last + 1, after)) {
                    continue;
                }
                let end = if whole { token.end } else { token.start + particle.word.len() };
                return Some((last, end, particle.instead));
            }
        }
        None
    }
}

/// Whether the token `index` is a word with white space before it.
fn plain(words: &Words, index: usize) -> bool {
    words.tokens.get(index).is_some_and(|token| token.kind == TokenKind::Word && token.ws_before)
}

impl Matcher for VerbParticle {
    fn kind(&self) -> &'static str {
        "verb + particle"
    }

    fn prepare(&self) {
        self.index();
    }

    fn find(&self, unit: &UnitText<'_>, out: &mut Vec<Hit>) {
        let index = self.index();
        let words = unit.words();
        let mut at = 0;
        while let Some(token) = words.tokens.get(at) {
            // An apostrophe ends a word, so `l'add up` holds the verb `add`.
            let form = words.form(at);
            let tail = form.rsplit('\'').next().unwrap_or(form);
            let verb = (token.kind == TokenKind::Word).then(|| index.get(tail)).flatten();
            let verb = verb.and_then(|verb| self.spec.verbs.get(*verb));
            let start = token.end - tail.len();
            let hit = verb.and_then(|verb| self.hit_of(unit.text, words, at, start, verb));
            if let Some((last, end, instead)) = hit {
                out.push(Hit::new(start, end).with_hint(instead));
                at = last + 1;
            } else {
                at += 1;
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
    use crate::extract::document::Scope;

    const TABLE: VerbParticleSpec = VerbParticleSpec {
        max_gap: 2,
        stop: &["of", "to"],
        verbs: &[
            Verb::new(&["set", "sets"], &[Particle::new("up", "configure"), Particle::new("off", "separate")]),
            Verb::new(&["make"], &[Particle::new("up", "invent").except(Except::After("-"))]),
            Verb::new(&["take"], &[Particle::new("over", "replace").except(Except::VerbThen(&["precedence", "over"]))]),
            Verb::new(&["write"], &[Particle::new("out", "state").except(Except::ParticleThen("of"))]),
            Verb::new(&["hold"], &[Particle::new("on", "wait").no_gap()]),
        ],
    };

    /// Returns the hits of `TABLE` in `text` as the matched text and the verb to use instead.
    fn hits(text: &str) -> Vec<(String, &'static str)> {
        let matcher = VerbParticle::new(TABLE);
        let unit = UnitText::new(text, Scope::Paragraph, &[]);
        let mut out = Vec::new();
        matcher.find(&unit, &mut out);
        out.iter().map(|hit| (text[hit.start..hit.end].to_string(), hit.hint.unwrap_or_default())).collect()
    }

    fn none() -> Vec<String> {
        Vec::new()
    }

    fn texts(text: &str) -> Vec<String> {
        hits(text).into_iter().map(|(matched, _)| matched).collect()
    }

    #[test]
    fn a_particle_follows_its_verb_after_up_to_the_most_words() {
        assert_eq!(texts("Set up it."), ["Set up"]);
        assert_eq!(texts("Sets it up."), ["Sets it up"]);
        assert_eq!(texts("Set the flag up."), ["Set the flag up"]);
        assert_eq!(texts("Set the new flag up."), none());
    }

    #[test]
    fn a_gap_ends_at_a_stop_word_a_mark_an_apostrophe_or_code() {
        assert_eq!(texts("Set it to up."), none());
        assert_eq!(texts("Set it, up."), none());
        assert_eq!(texts("Set user's up."), none());
        assert_eq!(texts("Set `x` up."), none());
        assert_eq!(texts("Set it. Up."), none());
        assert_eq!(texts("Set 3 up."), ["Set 3 up"]);
    }

    #[test]
    fn the_verb_and_the_particle_are_whole_plain_words() {
        assert_eq!(texts("Settle up. Setup. Set upon it. Set_up. Reset up."), none());
        assert_eq!(texts("Re-set up it. Set up을 now."), ["set up", "Set up"]);
    }

    #[test]
    fn an_apostrophe_ends_a_word_as_a_word_boundary_does() {
        assert_eq!(texts("Say l'set up."), ["set up"]);
        assert_eq!(texts("Set up's end."), ["Set up"]);
        assert_eq!(texts("Say l\u{2019}set up\u{2019}s end."), ["set up"]);
        assert_eq!(texts("Write out's of it."), ["Write out"]);
    }

    #[test]
    fn the_particles_of_a_verb_win_in_the_order_of_the_table_not_by_the_shortest_gap() {
        assert_eq!(hits("Set off the up."), [("Set off the up".to_string(), "configure")]);
        assert_eq!(hits("Set off the box."), [("Set off".to_string(), "separate")]);
        assert_eq!(
            hits("Set up. Set off."),
            [("Set up".to_string(), "configure"), ("Set off".to_string(), "separate")]
        );
    }

    #[test]
    fn the_next_search_starts_where_a_hit_ends() {
        assert_eq!(texts("Set it up up."), ["Set it up"]);
        assert_eq!(texts("Set it set it up up."), ["set it up"]);
    }

    #[test]
    fn an_entry_without_a_gap_takes_the_particle_directly() {
        assert_eq!(texts("Hold on."), ["Hold on"]);
        assert_eq!(texts("Hold it on."), none());
    }

    #[test]
    fn a_verb_after_a_hyphen_is_no_hit_when_its_entry_says_so() {
        assert_eq!(texts("Make up a name."), ["Make up"]);
        assert_eq!(texts("Pass --make up."), none());
        assert_eq!(texts("Pass make up."), ["make up"]);
    }

    #[test]
    fn a_verb_followed_by_the_words_of_an_exception_is_no_hit() {
        assert_eq!(texts("Rules take precedence over defaults."), none());
        assert_eq!(texts("Rules take the precedence over defaults."), ["take the precedence over"]);
        assert_eq!(texts("The team will take over."), ["take over"]);
    }

    #[test]
    fn a_particle_before_the_word_of_an_exception_is_no_hit_and_a_longer_gap_may_still_hit() {
        assert_eq!(texts("Avoid write out of bounds."), none());
        assert_eq!(texts("Write out the file of notes."), ["Write out"]);
        assert_eq!(texts("Write out out of it."), ["Write out"]);
        assert_eq!(texts("Write out. Of course."), ["Write out"]);
    }

    #[test]
    fn the_hit_names_the_verb_to_use_instead() {
        assert_eq!(hits("We make up a name."), [("make up".to_string(), "invent")]);
    }

    #[test]
    fn every_verb_form_names_one_verb_and_each_particle_is_listed_once_per_verb() -> Result<(), &'static str> {
        let rule = RULES.iter().find(|rule| rule.meta.name == "PhrasalVerbs");
        let matcher = rule.and_then(|rule| rule.matcher.as_verb_particle());
        let spec = matcher.map(VerbParticle::spec).ok_or("PhrasalVerbs is a verb + particle rule")?;
        let mut forms = std::collections::HashSet::new();
        for verb in spec.verbs {
            for form in verb.forms {
                assert!(forms.insert(*form), "{form} belongs to two verbs");
                assert_eq!(*form, form.to_ascii_lowercase());
            }
            let mut particles = std::collections::HashSet::new();
            for particle in verb.particles {
                assert!(particles.insert(particle.word), "{} {} is listed twice", verb.forms[0], particle.word);
                assert_ne!(particle.instead, "");
            }
        }
        assert!(spec.stop.iter().all(|word| *word == word.to_ascii_lowercase()));
        Ok(())
    }

    #[test]
    fn a_text_with_no_words_has_no_hit() {
        assert_eq!(texts(""), none());
        assert_eq!(texts("..."), none());
    }
}
