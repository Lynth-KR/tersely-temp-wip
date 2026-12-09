// SPDX-License-Identifier: MIT
//! The phrase matcher: a rule that is a list of phrases of words.
//!
//! The matcher compares the words of a unit with the words of a phrase, not their characters.
//! So the white space between words, the case, and the two apostrophes do not matter.
//! At each place the longest phrase wins, and the next search starts where the last hit ends.
//!
//! A phrase is text with a few marks:
//! - `(a|b)` is one of the alternatives, and an empty one makes the part optional: `(very |)good`.
//!   The matcher expands the groups into one phrase for each choice when it builds.
//! - `{}` is one word, up to its apostrophe, and `{#}` is one number.
//! - `{0..4}` is 0 to 4 words, and a comma between them does not count.
//! - `{1..}` is one token or more up to the end of the line.
//! - A `*` after a word means a word that starts so, and the hit ends where the written part ends.
//! - A `^` at the start means the start of a line.
//!
//! The white space of a phrase has to be where the text has it: `and/or` does not read `and / or`.
//! A phrase is in lowercase, because the case does not matter, except where an entry asks for the exact case.

use std::collections::HashMap;
use std::sync::OnceLock;

use aho_corasick::AhoCorasick;

use crate::error::{Error, Result};
use crate::extract::document::Scope;

use super::rule::{Hit, Matcher};
use super::unit::{TokenKind, UnitText, Words, push_form, tokenize};

/// Where a word ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Boundary {
    /// A word of ASCII letters ends where a letter outside ASCII starts, as the classes of RE2 read it.
    Ascii,
    /// A letter outside ASCII is part of the word that touches it, so a phrase does not end in the middle of it.
    Unicode,
}

/// One phrase of a rule, with the places where it does not count.
#[derive(Clone, Copy, Debug)]
pub(super) struct Entry {
    phrase: &'static str,
    sentence_start: bool,
    exact_case: bool,
    not_after: &'static [&'static str],
    not_before: &'static [&'static str],
    not_in_slot: &'static [&'static str],
    not_in_heading: bool,
}

impl Entry {
    pub(super) const fn new(phrase: &'static str) -> Self {
        Self {
            phrase,
            sentence_start: false,
            exact_case: false,
            not_after: &[],
            not_before: &[],
            not_in_slot: &[],
            not_in_heading: false,
        }
    }

    /// The phrase counts only where it starts a sentence.
    pub(super) const fn at_sentence_start(self) -> Self {
        Self { sentence_start: true, ..self }
    }

    /// The phrase counts only when the text has its exact case.
    pub(super) const fn exact_case(self) -> Self {
        Self { exact_case: true, ..self }
    }

    /// The phrase does not count after one of these words (lowercase), or marks.
    pub(super) const fn not_after(self, words: &'static [&'static str]) -> Self {
        Self { not_after: words, ..self }
    }

    /// The phrase does not count before one of these words (lowercase), or marks.
    pub(super) const fn not_before(self, words: &'static [&'static str]) -> Self {
        Self { not_before: words, ..self }
    }

    /// The phrase does not count if a word of a `{}` is one of these (lowercase).
    pub(super) const fn not_in_slot(self, words: &'static [&'static str]) -> Self {
        Self { not_in_slot: words, ..self }
    }

    /// The phrase does not count in a heading.
    pub(super) const fn not_in_heading(self) -> Self {
        Self { not_in_heading: true, ..self }
    }
}

/// What a phrase rule states: its phrases and the way that a word ends.
pub(super) struct PhraseSpec {
    pub(super) boundary: Boundary,
    /// Phrases that have no entry's conditions.
    pub(super) plain: &'static [&'static str],
    pub(super) entries: &'static [Entry],
}

/// A word of a phrase.
#[derive(Debug)]
struct Lit {
    /// The word in the form that the matcher compares.
    form: String,
    /// The word with its own case, for an entry of exact case.
    raw: String,
    /// Whether the word is the start of the words that it reads.
    prefix: bool,
    ws: bool,
}

#[derive(Debug)]
enum Part {
    Lit(Lit),
    /// One word, or one number.
    Slot {
        number: bool,
        ws: bool,
    },
    /// `min` to `max` words, or one token or more to the end of the line.
    Gap {
        min: usize,
        max: Option<usize>,
        to_line_end: bool,
        ws: bool,
    },
}

/// One expanded phrase of an entry.
#[derive(Debug)]
struct Compiled {
    line_start: bool,
    parts: Vec<Part>,
    /// The number of one-word slots that come before the first word.
    lead: usize,
    entry: Entry,
}

/// The matcher of a rule of phrases, which builds its automaton at the first unit that it reads.
pub(crate) struct Phrases {
    spec: PhraseSpec,
    built: OnceLock<Built>,
}

struct Built {
    /// The automaton of the heads of the phrases, if the rule has phrases.
    automaton: Option<AhoCorasick>,
    /// The phrases of each head, in the order of the heads in the automaton.
    heads: Vec<Vec<usize>>,
    phrases: Vec<Compiled>,
}

impl Phrases {
    pub(super) const fn new(spec: PhraseSpec) -> Self {
        Self { spec, built: OnceLock::new() }
    }

    #[expect(clippy::expect_used, reason = "a rule that does not build is a defect that a test rules out")]
    fn built(&self) -> &Built {
        self.built.get_or_init(|| Built::new(&self.spec).expect("a rule of phrases builds"))
    }

    /// Returns the phrases of the rule after the groups expand.
    /// Each phrase comes with the units that it reads: 1 for a heading and 2 for the other units.
    #[cfg(test)]
    pub(super) fn expanded(&self) -> Vec<(String, u8)> {
        let entries = self.spec.plain.iter().map(|phrase| Entry::new(phrase)).chain(self.spec.entries.iter().copied());
        entries
            .flat_map(|entry| {
                expand(entry.phrase)
                    .into_iter()
                    .map(move |phrase| (phrase.to_lowercase(), if entry.not_in_heading { 2 } else { 3 }))
            })
            .collect()
    }

    #[cfg(test)]
    pub(super) fn build(spec: &PhraseSpec) -> Result<usize> {
        Built::new(spec).map(|built| built.phrases.len())
    }
}

impl Built {
    fn new(spec: &PhraseSpec) -> Result<Self> {
        let entries = spec.plain.iter().map(|phrase| Entry::new(phrase)).chain(spec.entries.iter().copied());
        let mut phrases = Vec::new();
        let mut head_ids: HashMap<String, usize> = HashMap::new();
        let mut heads: Vec<Vec<usize>> = Vec::new();
        let mut patterns: Vec<String> = Vec::new();
        for entry in entries {
            for text in expand(entry.phrase) {
                let compiled = Compiled::parse(&text, entry)
                    .map_err(|err| Error::config(format!("the phrase {text:?}: {err}")))?;
                // The head is the words that come first, up to the first slot or gap.
                let head: Vec<&str> = compiled
                    .parts
                    .iter()
                    .skip(compiled.lead)
                    .map_while(|part| if let Part::Lit(lit) = part { Some(lit.form.as_str()) } else { None })
                    .collect();
                let head = head.join(" ");
                let id = *head_ids.entry(head.clone()).or_insert_with(|| {
                    patterns.push(head);
                    heads.push(Vec::new());
                    patterns.len() - 1
                });
                heads[id].push(phrases.len());
                phrases.push(compiled);
            }
        }
        let automaton = if patterns.is_empty() {
            None
        } else {
            Some(AhoCorasick::new(&patterns).map_err(|err| Error::config(err.to_string()))?)
        };
        Ok(Self { automaton, heads, phrases })
    }
}

/// Expands the groups `(a|b)` of `pattern` into one phrase for each choice.
fn expand(pattern: &str) -> Vec<String> {
    /// A part of a phrase: text, or the alternatives of a group.
    enum Node {
        Text(String),
        Group(Vec<Vec<Node>>),
    }
    fn parse(chars: &mut std::iter::Peekable<std::str::Chars<'_>>, nested: bool) -> Vec<Vec<Node>> {
        let mut alternatives = vec![Vec::new()];
        let mut text = String::new();
        while let Some(ch) = chars.next() {
            let last = alternatives.len() - 1;
            match ch {
                '(' => {
                    if !text.is_empty() {
                        alternatives[last].push(Node::Text(std::mem::take(&mut text)));
                    }
                    alternatives[last].push(Node::Group(parse(chars, true)));
                }
                ')' if nested => {
                    if !text.is_empty() {
                        alternatives[last].push(Node::Text(text));
                    }
                    return alternatives;
                }
                '|' => {
                    if !text.is_empty() {
                        alternatives[last].push(Node::Text(std::mem::take(&mut text)));
                    }
                    alternatives.push(Vec::new());
                }
                other => text.push(other),
            }
        }
        if !text.is_empty() {
            let last = alternatives.len() - 1;
            alternatives[last].push(Node::Text(text));
        }
        alternatives
    }
    fn product(alternatives: &[Vec<Node>]) -> Vec<String> {
        let mut out = Vec::new();
        for nodes in alternatives {
            let mut results = vec![String::new()];
            for node in nodes {
                match node {
                    Node::Text(text) => results.iter_mut().for_each(|result| result.push_str(text)),
                    Node::Group(group) => {
                        let choices = product(group);
                        results = results
                            .iter()
                            .flat_map(|result| choices.iter().map(move |choice| format!("{result}{choice}")))
                            .collect();
                    }
                }
            }
            out.extend(results);
        }
        out
    }
    product(&parse(&mut pattern.chars().peekable(), false))
}

impl Compiled {
    /// Reads one expanded phrase.
    fn parse(text: &str, entry: Entry) -> Result<Self> {
        let (line_start, mut rest) = text.strip_prefix('^').map_or((false, text), |rest| (true, rest));
        let mut parts: Vec<Part> = Vec::new();
        let mut ws = false;
        while let Some(ch) = rest.chars().next() {
            if ch == ' ' {
                ws = true;
                rest = &rest[1..];
            } else if ch == '{' {
                let end = rest.find('}').ok_or_else(|| Error::config("a { without a }"))?;
                parts.push(parse_slot(&rest[1..end], ws)?);
                rest = &rest[end + 1..];
                ws = false;
            } else {
                let end = rest.find([' ', '{']).unwrap_or(rest.len());
                let chunk = &rest[..end];
                for token in tokenize(chunk) {
                    let word = &chunk[token.start..token.end];
                    let ws_before = if token.start == 0 { ws } else { token.ws_before };
                    if token.kind == TokenKind::Code {
                        match parts.last_mut() {
                            Some(Part::Lit(lit)) if word == "*" && !ws_before => lit.prefix = true,
                            _ => return Err(Error::config("a * that follows no word")),
                        }
                        continue;
                    }
                    let mut form = String::new();
                    push_form(&mut form, word, token.kind);
                    parts.push(Part::Lit(Lit { form, raw: word.to_string(), prefix: false, ws: ws_before }));
                }
                rest = &rest[end..];
                ws = false;
            }
        }
        let lead = parts.iter().take_while(|part| matches!(part, Part::Slot { .. })).count();
        if !matches!(parts.get(lead), Some(Part::Lit(_))) {
            return Err(Error::config("a phrase has a word after the slots that start it"));
        }
        for (index, part) in parts.iter().enumerate() {
            if matches!(part, Part::Lit(lit) if lit.prefix) && index + 1 != parts.len() {
                return Err(Error::config("a word that starts so is the last part"));
            }
        }
        Ok(Self { line_start, parts, lead, entry })
    }
}

/// Reads the inside of `{...}`.
fn parse_slot(spec: &str, ws: bool) -> Result<Part> {
    if spec.is_empty() {
        return Ok(Part::Slot { number: false, ws });
    }
    if spec == "#" {
        return Ok(Part::Slot { number: true, ws });
    }
    let (min, max) = spec.split_once("..").ok_or_else(|| Error::config(format!("{{{spec}}} is no slot")))?;
    let min: usize = min.parse().map_err(|_| Error::config(format!("{{{spec}}} has no number of words")))?;
    if max.is_empty() {
        return Ok(Part::Gap { min, max: None, to_line_end: true, ws });
    }
    let max: usize = max.parse().map_err(|_| Error::config(format!("{{{spec}}} has no number of words")))?;
    Ok(Part::Gap { min, max: Some(max), to_line_end: false, ws })
}

/// Reports whether `set` holds `form`.
fn has(set: &[&str], form: &str) -> bool {
    set.contains(&form)
}

/// The search of one phrase from one token on.
struct Search<'a> {
    text: &'a str,
    words: &'a Words,
    phrase: &'a Compiled,
    boundary: Boundary,
}

impl Search<'_> {
    /// Reports whether the phrase can start at the token `first`.
    fn may_start(&self, first: usize) -> bool {
        let tokens = &self.words.tokens;
        let entry = &self.phrase.entry;
        let token = &tokens[first];
        if (self.phrase.line_start && !token.line_start) || (entry.sentence_start && !token.sentence_start) {
            return false;
        }
        let Some(before) = first.checked_sub(1) else {
            return true;
        };
        let glued = self.boundary == Boundary::Unicode && tokens[before].kind == TokenKind::Foreign && !token.ws_before;
        !has(entry.not_after, self.words.form(before)) && !glued
    }

    /// Reports whether a phrase that ends with the token `last` can end there.
    fn may_end(&self, last: usize) -> bool {
        let after = last + 1;
        let Some(next) = self.words.tokens.get(after) else {
            return true;
        };
        let glued = self.boundary == Boundary::Unicode && next.kind == TokenKind::Foreign && !next.ws_before;
        !has(self.phrase.entry.not_before, self.words.form(after)) && !glued
    }

    /// Reports whether the token `token` is the word `lit`.
    fn is_word(&self, lit: &Lit, token: usize) -> bool {
        let form = self.words.form(token);
        let same = if lit.prefix { form.starts_with(&lit.form) } else { form == lit.form };
        if !same || !self.phrase.entry.exact_case {
            return same;
        }
        let raw = self.words.tokens.get(token).and_then(|found| self.text.get(found.start..found.end));
        raw.is_some_and(|raw| if lit.prefix { raw.starts_with(&lit.raw) } else { raw == lit.raw })
    }

    /// Returns the longest end of the phrase from the part `index` on, with the token that holds the end.
    ///
    /// The token `token` is the next one to read, and `last` is the end that the phrase has reached, with its token.
    fn rest(&self, index: usize, token: usize, last: (usize, usize)) -> Option<(usize, usize)> {
        let tokens = &self.words.tokens;
        let Some(part) = self.phrase.parts.get(index) else {
            return self.may_end(last.1).then_some(last);
        };
        match part {
            Part::Lit(lit) => {
                let found = tokens.get(token)?;
                if (index > 0 && found.ws_before != lit.ws) || !self.is_word(lit, token) {
                    return None;
                }
                if lit.prefix {
                    return self.may_end(token).then_some((found.start + lit.raw.len(), token));
                }
                self.rest(index + 1, token + 1, (found.end, token))
            }
            Part::Slot { number, ws } => {
                let found = tokens.get(token)?;
                let form = self.words.form(token);
                let fits = found.kind == TokenKind::Word && (!number || form.bytes().all(|byte| byte.is_ascii_digit()));
                if !fits || (index > 0 && found.ws_before != *ws) || has(self.phrase.entry.not_in_slot, form) {
                    return None;
                }
                // A slot reads the word up to its apostrophe, and so a possessive ends the phrase.
                let word = self.text.get(found.start..found.end)?;
                match word.find(['\'', '’']) {
                    Some(cut) if index + 1 == self.phrase.parts.len() => {
                        self.may_end(token).then_some((found.start + cut, token))
                    }
                    Some(_) => None,
                    None => self.rest(index + 1, token + 1, (found.end, token)),
                }
            }
            Part::Gap { min, max, to_line_end, ws } => {
                let mut best = if *min == 0 { self.rest(index + 1, token, last) } else { None };
                let mut words = 0;
                for length in 1.. {
                    let at = token + length - 1;
                    let Some(found) = tokens.get(at) else {
                        break;
                    };
                    let comma = found.kind == TokenKind::Punct && self.words.form(at) == ",";
                    let fits = if *to_line_end {
                        length == 1 || !found.line_start
                    } else {
                        found.kind == TokenKind::Word || comma
                    };
                    if !fits || (length == 1 && *min > 0 && found.ws_before != *ws) {
                        break;
                    }
                    if *to_line_end || !comma {
                        words += 1;
                    }
                    if max.is_some_and(|max| words > max) {
                        break;
                    }
                    if words >= *min
                        && let Some(done) = self.rest(index + 1, at + 1, (found.end, at))
                        && best.is_none_or(|(end, _)| done.0 > end)
                    {
                        best = Some(done);
                    }
                }
                best
            }
        }
    }
}

impl Matcher for Phrases {
    fn kind(&self) -> &'static str {
        "phrases"
    }

    fn prepare(&self) {
        self.built();
    }

    fn find(&self, unit: &UnitText<'_>, out: &mut Vec<Hit>) {
        let built = self.built();
        let Some(automaton) = &built.automaton else {
            return;
        };
        let words = unit.words();
        let heading = matches!(unit.scope, Scope::Heading(_));
        // The first token and the end of each phrase that the text holds.
        let mut found: Vec<(usize, usize)> = Vec::new();
        for hit in automaton.find_overlapping_iter(&words.forms) {
            let Some(head) = words.token_at(hit.start()) else {
                continue;
            };
            for &index in &built.heads[hit.pattern().as_usize()] {
                let phrase = &built.phrases[index];
                let Some(first) = head.checked_sub(phrase.lead) else {
                    continue;
                };
                if heading && phrase.entry.not_in_heading {
                    continue;
                }
                let search = Search { text: unit.text, words, phrase, boundary: self.spec.boundary };
                if search.may_start(first)
                    && let Some((end, _)) = search.rest(0, first, (0, 0))
                {
                    found.push((first, end));
                }
            }
        }
        // The earliest phrase wins, and the longest of those that start together.
        // The next search starts where that phrase ends.
        found.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
        let mut pos = 0;
        for (first, end) in found {
            let start = words.tokens[first].start;
            if start >= pos {
                out.push(Hit::new(start, end));
                pos = end;
            }
        }
    }

    #[cfg(test)]
    fn as_phrases(&self) -> Option<&Phrases> {
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::super::RULES;
    use super::super::rule::{Reads, Rule};
    use super::*;
    use crate::extract::document::Span;

    /// Returns the texts that `spec` hits in `text`, which is a unit of the kind `scope`.
    fn hits_in(spec: PhraseSpec, scope: Scope, sentences: &[Span], text: &str) -> Vec<String> {
        let matcher = Phrases::new(spec);
        let unit = UnitText::new(text, scope, sentences);
        let mut out = Vec::new();
        matcher.find(&unit, &mut out);
        out.iter().map(|hit| text[hit.start..hit.end].to_string()).collect()
    }

    fn none() -> Vec<String> {
        Vec::new()
    }

    fn plain(phrases: &'static [&'static str], text: &str) -> Vec<String> {
        hits_in(PhraseSpec { boundary: Boundary::Ascii, plain: phrases, entries: &[] }, Scope::Paragraph, &[], text)
    }

    fn with(entries: &'static [Entry], text: &str) -> Vec<String> {
        hits_in(PhraseSpec { boundary: Boundary::Ascii, plain: &[], entries }, Scope::Paragraph, &[], text)
    }

    #[test]
    fn groups_expand_into_one_phrase_for_each_choice() {
        assert_eq!(expand("a (b|c) d"), ["a b d", "a c d"]);
        assert_eq!(expand("(very |)good"), ["very good", "good"]);
        assert_eq!(expand("x(a(b|c)|d)y"), ["xaby", "xacy", "xdy"]);
        assert_eq!(expand("none"), ["none"]);
    }

    #[test]
    fn a_phrase_reads_the_words_and_not_the_white_space_or_the_case() {
        assert_eq!(plain(&["in order to"], "Do it In   Order\nTo win. In order too."), ["In   Order\nTo"]);
        assert_eq!(
            plain(&["it's worth noting"], "It’s worth noting, it's worth noting."),
            ["It’s worth noting", "it's worth noting"]
        );
        assert_eq!(plain(&["in order to"], "in-order-to in, order to"), none());
    }

    #[test]
    fn a_phrase_ends_at_the_end_of_a_word_and_starts_at_the_start_of_one() {
        assert_eq!(
            plain(&["robust"], "robust robustness a_robust robust_x robust-x robust한"),
            ["robust", "robust", "robust"]
        );
        assert_eq!(plain(&["e.g."], "se.g. e.gx"), none());
        assert_eq!(plain(&["e.g."], "(e.g.) x"), ["e.g."]);
    }

    #[test]
    fn the_white_space_of_a_phrase_is_where_the_text_has_it() {
        assert_eq!(plain(&["and/or", "and / or"], "a and/or b, a and / or b, a and /or b"), ["and/or", "and / or"]);
        assert_eq!(
            plain(&["load(-| )bearing"], "load-bearing load bearing load - bearing"),
            ["load-bearing", "load bearing"]
        );
    }

    #[test]
    fn the_longest_phrase_wins_and_the_next_search_starts_at_its_end() {
        assert_eq!(plain(&["a b", "a b c", "c d"], "a b c d"), ["a b c"]);
        assert_eq!(plain(&["a b", "b c"], "a b c"), ["a b"]);
    }

    #[test]
    fn a_word_that_starts_so_ends_the_hit_where_the_phrase_ends() {
        assert_eq!(plain(&["navigate the complex*"], "Navigate the complexities of it"), ["Navigate the complex"]);
        assert_eq!(plain(&["navigate the complex*"], "navigate the simple"), none());
    }

    #[test]
    fn a_slot_reads_one_word_and_a_gap_reads_words_up_to_its_limit() {
        assert_eq!(
            plain(&["the {} story"], "the user story and the `x` story the  big\nstory"),
            ["the user story", "the  big\nstory"]
        );
        assert_eq!(
            plain(&["in today's {0..2} world"], "in today's world, in today's fast, big world, in today's a b c world"),
            ["in today's world", "in today's fast, big world"]
        );
        assert_eq!(plain(&["top {#} ways"], "top 5 ways top x ways"), ["top 5 ways"]);
        assert_eq!(plain(&["the given {}"], "the given user's id and the given a"), ["the given user", "the given a"]);
        assert_eq!(plain(&["the {} id"], "the user's id"), none());
    }

    #[test]
    fn a_phrase_can_start_with_a_slot_and_the_hit_starts_at_the_slot() {
        assert_eq!(
            plain(&["{#} ways", "{} years ago"], "5 ways x ways. A few years ago 12 years ago"),
            ["5 ways", "few years ago", "12 years ago"]
        );
        assert_eq!(plain(&["{} years ago"], "years ago"), none());
    }

    #[test]
    fn a_gap_to_the_end_of_the_line_takes_the_longest_rest_of_the_line() {
        let hits = |text| {
            hits_in(
                PhraseSpec { boundary: Boundary::Ascii, plain: &["^why {1..} matters", "^go {1..}"], entries: &[] },
                Scope::Heading(1),
                &[],
                text,
            )
        };
        assert_eq!(hits("Why caching matters and matters"), ["Why caching matters and matters"]);
        assert_eq!(hits("Go now: a b\nGo"), ["Go now: a b"]);
        assert_eq!(hits("Why matters"), none());
        assert_eq!(hits("A Why x matters"), none());
        assert_eq!(hits("Go"), none());
        assert_eq!(hits("x\nGo there"), ["Go there"]);
    }

    #[test]
    fn a_hit_at_the_start_of_a_sentence_reads_the_sentences_and_not_the_capital() {
        static ENTRIES: &[Entry] = &[Entry::new("note that").at_sentence_start()];
        let text = "Add a release note that lists it. Note that it works. note that x.";
        let sentences = [Span::new(0, 33), Span::new(34, 53), Span::new(54, text.len())];
        let spec = PhraseSpec { boundary: Boundary::Ascii, plain: &[], entries: ENTRIES };
        assert_eq!(hits_in(spec, Scope::Paragraph, &sentences, text), ["Note that", "note that"]);
    }

    #[test]
    fn a_guard_looks_at_the_word_before_or_after_the_phrase() {
        static ENTRIES: &[Entry] = &[
            Entry::new("etc").not_after(&["/"]).not_before(&["/"]),
            Entry::new("please").not_before(&["note"]),
            Entry::new("various {}").not_in_slot(&["reasons"]),
        ];
        assert_eq!(with(ENTRIES, "Read /etc/hosts, etc. and etc/x, please do, Please note it."), ["etc", "please"]);
        assert_eq!(with(ENTRIES, "for various reasons and various ways"), ["various ways"]);
    }

    #[test]
    fn an_entry_of_exact_case_reads_the_case_that_it_is_written_in() {
        static ENTRIES: &[Entry] = &[Entry::new("(e|E)rgo").exact_case()];
        assert_eq!(with(ENTRIES, "ergo Ergo ERGO"), ["ergo", "Ergo"]);
    }

    #[test]
    fn an_entry_that_is_not_for_headings_reads_the_other_units() {
        static ENTRIES: &[Entry] = &[Entry::new("best practices").not_in_heading()];
        let read = |scope| {
            hits_in(
                PhraseSpec { boundary: Boundary::Ascii, plain: &[], entries: ENTRIES },
                scope,
                &[],
                "Best practices",
            )
        };
        assert_eq!(read(Scope::Paragraph).len(), 1);
        assert_eq!(read(Scope::Heading(2)), none());
    }

    #[test]
    fn the_unicode_boundary_keeps_a_phrase_off_the_letters_that_touch_it() {
        let hits = |boundary| {
            hits_in(
                PhraseSpec { boundary, plain: &["note that"], entries: &[] },
                Scope::Paragraph,
                &[],
                "note that한 x note that",
            )
        };
        assert_eq!(hits(Boundary::Unicode), ["note that"]);
        assert_eq!(hits(Boundary::Ascii), ["note that", "note that"]);
    }

    #[test]
    fn a_phrase_that_does_not_parse_is_an_error() {
        let build = |phrase: &'static str| {
            let plain: &'static [&'static str] = Box::leak(Box::new([phrase]));
            Phrases::build(&PhraseSpec { boundary: Boundary::Ascii, plain, entries: &[] })
        };
        assert_eq!(build("a (b|c) {} d{0..1}").ok(), Some(2));
        for wrong in ["{}", "{} {0..1} a", "a {", "a {x}", "a {1..x}", "a *", "a* b", ""] {
            assert!(build(wrong).is_err(), "{wrong:?}");
        }
    }

    /// Returns the rules that are phrases.
    fn phrase_rules() -> Vec<(&'static Rule, &'static Phrases)> {
        RULES.iter().filter_map(|rule| rule.matcher.as_phrases().map(|matcher| (*rule, matcher))).collect()
    }

    #[test]
    fn the_phrases_of_each_rule_build_and_are_in_lowercase_unless_the_case_matters() {
        for (rule, matcher) in phrase_rules() {
            let spec = &matcher.spec;
            assert!(Phrases::build(spec).is_ok_and(|count| count > 0), "{}", rule.meta.name);
            for phrase in
                spec.plain.iter().copied().chain(spec.entries.iter().filter(|e| !e.exact_case).map(|e| e.phrase))
            {
                assert!(!phrase.chars().any(char::is_uppercase), "{}: {phrase:?}", rule.meta.name);
            }
        }
    }

    #[test]
    fn no_two_rules_hold_the_same_phrase_in_the_same_units() {
        let mut owners: HashMap<String, Vec<(&str, u8)>> = HashMap::new();
        for (rule, matcher) in phrase_rules() {
            let reads = if rule.meta.reads == Reads::Heading { 1 } else { 3 };
            for (phrase, units) in matcher.expanded() {
                let units = units & reads;
                if units != 0 {
                    owners.entry(phrase).or_default().push((rule.meta.name, units));
                }
            }
        }
        for (phrase, holders) in &owners {
            for (index, (name, units)) in holders.iter().enumerate() {
                for (other, other_units) in &holders[index + 1..] {
                    assert!(name == other || units & other_units == 0, "{name} and {other} hold {phrase:?}");
                }
            }
        }
    }
}
