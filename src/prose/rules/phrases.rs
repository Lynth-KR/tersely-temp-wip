// SPDX-License-Identifier: MIT
//! The phrase matcher finds the hits of a rule that lists phrases of words.
//!
//! The matcher compares the words of a unit with the words of a phrase, not their characters.
//! So the whitespace between words, the case, and the two apostrophes do not matter.
//! At each position, the longest phrase wins.
//! The next search starts where the last hit ends.
//!
//! A phrase is text with a few marks:
//! - `(a|b)` matches one of the alternatives.
//!   If one alternative is empty, the group is optional, as in `(very |)good`.
//!   At build time, the matcher expands the groups into one phrase for each choice.
//! - `{}` matches one word up to its apostrophe.
//! - `{#}` matches one number.
//! - `{0..4}` matches 0 to 4 words.
//!   A comma between them does not count.
//! - `{1..}` is one token or more up to the end of the line.
//! - A `*` after a word matches a word that starts with the written part.
//!   The hit ends where the written part ends.
//! - A `^` at the start means the start of a line.
//!
//! Whitespace must occur at the same places in the phrase and the text.
//! For example, `and/or` does not match `and / or`.
//! A phrase is in lowercase, because the case does not matter, except where an entry asks for the exact case.

use std::collections::HashMap;
use std::sync::OnceLock;

use aho_corasick::AhoCorasick;

use crate::outcome::error::{Error, Result};
use crate::parse::Scope;

use super::rule::{Hit, Matcher};
use super::unit::{TokenKind, TokenizedUnit, UnitText, push_form, tokenize};

/// This type states where a word ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Boundary {
    /// A word of ASCII letters ends where a letter outside ASCII starts, as the classes of RE2 read it.
    Ascii,
    /// A letter outside ASCII is part of the word that touches it, so a phrase does not end in the middle of it.
    Unicode,
}

/// An entry contains one phrase of a rule, with the places where it does not count.
#[derive(Clone, Copy, Debug)]
pub(super) struct Entry {
    phrase: &'static str,
    requires_sentence_start: bool,
    requires_exact_case: bool,
    not_after: &'static [&'static str],
    not_before: &'static [&'static str],
    not_in_slot: &'static [&'static str],
    excludes_headings: bool,
}

impl Entry {
    pub(super) const fn new(phrase: &'static str) -> Self {
        Self {
            phrase,
            requires_sentence_start: false,
            requires_exact_case: false,
            not_after: &[],
            not_before: &[],
            not_in_slot: &[],
            excludes_headings: false,
        }
    }

    pub(super) const fn at_sentence_start(self) -> Self {
        Self { requires_sentence_start: true, ..self }
    }

    pub(super) const fn exact_case(self) -> Self {
        Self { requires_exact_case: true, ..self }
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

    pub(super) const fn not_in_heading(self) -> Self {
        Self { excludes_headings: true, ..self }
    }
}

/// A phrase rule states its phrases and the way that a word ends.
pub(super) struct PhraseSpec {
    pub(super) boundary: Boundary,
    /// These phrases count everywhere, without the conditions of an `Entry`.
    pub(super) plain: &'static [&'static str],
    pub(super) entries: &'static [Entry],
}

/// This enum states whether whitespace precedes a part in the phrase.
/// The first token that the part matches must agree with this value.
/// The first part and a gap that can be empty are exceptions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WhitespaceBefore {
    Present,
    Absent,
}

impl WhitespaceBefore {
    fn from_bool(has_whitespace: bool) -> Self {
        if has_whitespace { Self::Present } else { Self::Absent }
    }

    fn matches(self, has_leading_whitespace: bool) -> bool {
        match self {
            Self::Present => has_leading_whitespace,
            Self::Absent => !has_leading_whitespace,
        }
    }
}

/// A `Literal` is one constant word or punctuation token of a phrase.
#[derive(Debug)]
struct Literal {
    /// The matcher compares the word in this form.
    form: String,
    /// The word retains its own case here, for an entry of exact case.
    raw: String,
    /// This is true if the phrase writes a `*` after the word, so the word matches each word that starts with it.
    is_prefix: bool,
    whitespace_before: WhitespaceBefore,
}

/// This enum specifies whether a single-token slot matches any word or only an ASCII number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SlotKind {
    Word,
    Number,
}

#[derive(Clone, Copy, Debug)]
enum GapKind {
    Words { min: usize, max: usize },
    ToLineEnd { min: usize },
}

#[derive(Debug)]
enum Part {
    Literal(Literal),
    Slot {
        kind: SlotKind,
        whitespace_before: WhitespaceBefore,
    },
    /// This part is a gap of `min` to `max` words, or of `min` or more tokens on one line.
    Gap {
        kind: GapKind,
        whitespace_before: WhitespaceBefore,
    },
}

/// A `CompiledPhrase` is one phrase of an entry after the groups expand.
#[derive(Debug)]
struct CompiledPhrase {
    requires_line_start: bool,
    parts: Vec<Part>,
    /// The first word follows this number of one-word slots.
    leading_slot_count: usize,
    entry: Entry,
}

/// This is the matcher of a rule of phrases, which builds its automaton at its first `prepare` or `find`.
pub(crate) struct Phrases {
    spec: PhraseSpec,
    built: OnceLock<BuiltPhrases>,
}

struct BuiltPhrases {
    /// If the rule has phrases, this automaton reads their heads.
    automaton: Option<AhoCorasick>,
    /// This list contains the phrases of each head, in the order of the heads in the automaton.
    phrase_indices_by_head: Vec<Vec<usize>>,
    phrases: Vec<CompiledPhrase>,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(super) struct ScopeTargets {
    pub(super) includes_headings: bool,
    pub(super) includes_other_scopes: bool,
}

#[cfg(test)]
impl ScopeTargets {
    fn intersect(self, other: Self) -> Self {
        Self {
            includes_headings: self.includes_headings && other.includes_headings,
            includes_other_scopes: self.includes_other_scopes && other.includes_other_scopes,
        }
    }

    fn is_empty(self) -> bool {
        !self.includes_headings && !self.includes_other_scopes
    }

    fn overlaps(self, other: Self) -> bool {
        !self.intersect(other).is_empty()
    }
}

#[cfg(test)]
pub(super) struct ExpandedPhrase {
    pub(super) phrase: String,
    pub(super) targets: ScopeTargets,
}

impl Phrases {
    pub(super) const fn new(spec: PhraseSpec) -> Self {
        Self { spec, built: OnceLock::new() }
    }

    #[expect(clippy::expect_used, reason = "a rule that does not build is a defect that a test prevents")]
    fn built(&self) -> &BuiltPhrases {
        self.built.get_or_init(|| BuiltPhrases::new(&self.spec).expect("a rule of phrases builds"))
    }

    /// Returns the phrases of the rule after the groups expand, with the unit scopes that each phrase reads.
    #[cfg(test)]
    pub(super) fn expanded(&self) -> Vec<ExpandedPhrase> {
        let entries = self.spec.plain.iter().map(|phrase| Entry::new(phrase)).chain(self.spec.entries.iter().copied());
        entries
            .flat_map(|entry| {
                expand(entry.phrase).into_iter().map(move |phrase| ExpandedPhrase {
                    phrase: phrase.to_lowercase(),
                    targets: ScopeTargets { includes_headings: !entry.excludes_headings, includes_other_scopes: true },
                })
            })
            .collect()
    }

    #[cfg(test)]
    pub(super) fn build(spec: &PhraseSpec) -> Result<usize> {
        BuiltPhrases::new(spec).map(|built| built.phrases.len())
    }
}

impl BuiltPhrases {
    fn new(spec: &PhraseSpec) -> Result<Self> {
        let entries = spec.plain.iter().map(|phrase| Entry::new(phrase)).chain(spec.entries.iter().copied());
        let mut phrases = Vec::new();
        let mut head_ids: HashMap<String, usize> = HashMap::new();
        let mut phrase_indices_by_head: Vec<Vec<usize>> = Vec::new();
        let mut patterns: Vec<String> = Vec::new();
        for entry in entries {
            for text in expand(entry.phrase) {
                let compiled = CompiledPhrase::parse(&text, entry)
                    .map_err(|err| Error::config(format!("the phrase {text:?}: {err}")))?;
                // The head is the words after the slots that open the phrase, up to the next slot or gap.
                let head: Vec<&str> = compiled
                    .parts
                    .iter()
                    .skip(compiled.leading_slot_count)
                    .map_while(
                        |part| if let Part::Literal(literal) = part { Some(literal.form.as_str()) } else { None },
                    )
                    .collect();
                let head = head.join(" ");
                let id = *head_ids.entry(head.clone()).or_insert_with(|| {
                    patterns.push(head);
                    phrase_indices_by_head.push(Vec::new());
                    patterns.len() - 1
                });
                phrase_indices_by_head[id].push(phrases.len());
                phrases.push(compiled);
            }
        }
        let automaton = if patterns.is_empty() {
            None
        } else {
            Some(AhoCorasick::new(&patterns).map_err(|err| Error::config(err.to_string()))?)
        };
        Ok(Self { automaton, phrase_indices_by_head, phrases })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GroupNesting {
    TopLevel,
    Nested,
}

/// Expands the groups `(a|b)` of `pattern` into one phrase for each choice.
fn expand(pattern: &str) -> Vec<String> {
    /// A `Node` is a part of a phrase.
    /// A `Node` is text or the alternatives of a group.
    enum Node {
        Text(String),
        Group(Vec<Vec<Node>>),
    }
    fn parse(chars: &mut std::iter::Peekable<std::str::Chars<'_>>, nesting: GroupNesting) -> Vec<Vec<Node>> {
        let mut alternatives = vec![Vec::new()];
        let mut text = String::new();
        while let Some(ch) = chars.next() {
            let last = alternatives.len() - 1;
            match ch {
                '(' => {
                    if !text.is_empty() {
                        alternatives[last].push(Node::Text(std::mem::take(&mut text)));
                    }
                    alternatives[last].push(Node::Group(parse(chars, GroupNesting::Nested)));
                }
                ')' if nesting == GroupNesting::Nested => {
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
        let mut expanded = Vec::new();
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
            expanded.extend(results);
        }
        expanded
    }
    product(&parse(&mut pattern.chars().peekable(), GroupNesting::TopLevel))
}

impl CompiledPhrase {
    /// Reads one expanded phrase.
    fn parse(text: &str, entry: Entry) -> Result<Self> {
        let (requires_line_start, mut rest) = text.strip_prefix('^').map_or((false, text), |rest| (true, rest));
        let mut parts: Vec<Part> = Vec::new();
        let mut whitespace_before = WhitespaceBefore::Absent;
        while let Some(ch) = rest.chars().next() {
            if ch == ' ' {
                whitespace_before = WhitespaceBefore::Present;
                rest = &rest[1..];
            } else if ch == '{' {
                let end = rest.find('}').ok_or_else(|| Error::config("a { without a }"))?;
                parts.push(parse_slot(&rest[1..end], whitespace_before)?);
                rest = &rest[end + 1..];
                whitespace_before = WhitespaceBefore::Absent;
            } else {
                let end = rest.find([' ', '{']).unwrap_or(rest.len());
                let chunk = &rest[..end];
                for token in tokenize(chunk) {
                    let word = &chunk[token.range.clone()];
                    let token_whitespace = if token.range.start == 0 {
                        whitespace_before
                    } else {
                        WhitespaceBefore::from_bool(token.has_leading_whitespace)
                    };
                    if token.kind == TokenKind::Code {
                        match parts.last_mut() {
                            Some(Part::Literal(literal))
                                if word == "*" && token_whitespace == WhitespaceBefore::Absent =>
                            {
                                literal.is_prefix = true;
                            }
                            _ => return Err(Error::config("a * that follows no word")),
                        }
                        continue;
                    }
                    let mut form = String::new();
                    push_form(&mut form, word, token.kind);
                    parts.push(Part::Literal(Literal {
                        form,
                        raw: word.to_string(),
                        is_prefix: false,
                        whitespace_before: token_whitespace,
                    }));
                }
                rest = &rest[end..];
                whitespace_before = WhitespaceBefore::Absent;
            }
        }
        let leading_slot_count = parts.iter().take_while(|part| matches!(part, Part::Slot { .. })).count();
        if !matches!(parts.get(leading_slot_count), Some(Part::Literal(_))) {
            return Err(Error::config("a phrase has a word after the slots that start it"));
        }
        for (index, part) in parts.iter().enumerate() {
            if matches!(part, Part::Literal(literal) if literal.is_prefix) && index + 1 != parts.len() {
                return Err(Error::config("a word that starts so is the last part"));
            }
        }
        Ok(Self { requires_line_start, parts, leading_slot_count, entry })
    }
}

/// Reads the inside of `{...}`.
fn parse_slot(spec: &str, whitespace_before: WhitespaceBefore) -> Result<Part> {
    if spec.is_empty() {
        return Ok(Part::Slot { kind: SlotKind::Word, whitespace_before });
    }
    if spec == "#" {
        return Ok(Part::Slot { kind: SlotKind::Number, whitespace_before });
    }
    let (min_text, max_text) =
        spec.split_once("..").ok_or_else(|| Error::config(format!("{{{spec}}} is not a slot")))?;
    let min: usize = min_text.parse().map_err(|_| Error::config(format!("{{{spec}}} has no number of words")))?;
    if max_text.is_empty() {
        return Ok(Part::Gap { kind: GapKind::ToLineEnd { min }, whitespace_before });
    }
    let max: usize = max_text.parse().map_err(|_| Error::config(format!("{{{spec}}} has no number of words")))?;
    Ok(Part::Gap { kind: GapKind::Words { min, max }, whitespace_before })
}

fn contains_form(set: &[&str], form: &str) -> bool {
    set.contains(&form)
}

#[derive(Clone, Copy)]
struct MatchEnd {
    end_byte: usize,
    last_token_index: usize,
}

struct CandidateMatch {
    first_token_index: usize,
    end_byte: usize,
}

/// A `Search` contains what the search of one phrase in the text of a unit reads.
struct Search<'a> {
    text: &'a str,
    tokenized_unit: &'a TokenizedUnit,
    phrase: &'a CompiledPhrase,
    boundary: Boundary,
}

impl Search<'_> {
    fn may_start(&self, first_token_index: usize) -> bool {
        let tokens = &self.tokenized_unit.tokens;
        let entry = &self.phrase.entry;
        let token = &tokens[first_token_index];
        if (self.phrase.requires_line_start && !token.is_at_line_start)
            || (entry.requires_sentence_start && !token.is_at_sentence_start)
        {
            return false;
        }
        let Some(before) = first_token_index.checked_sub(1) else {
            return true;
        };
        let is_attached_to_foreign = self.boundary == Boundary::Unicode
            && tokens[before].kind == TokenKind::Foreign
            && !token.has_leading_whitespace;
        !contains_form(entry.not_after, self.tokenized_unit.form(before)) && !is_attached_to_foreign
    }

    fn may_end(&self, last_token_index: usize) -> bool {
        let after = last_token_index + 1;
        let Some(next) = self.tokenized_unit.tokens.get(after) else {
            return true;
        };
        let is_attached_to_foreign =
            self.boundary == Boundary::Unicode && next.kind == TokenKind::Foreign && !next.has_leading_whitespace;
        !contains_form(self.phrase.entry.not_before, self.tokenized_unit.form(after)) && !is_attached_to_foreign
    }

    fn matches_literal(&self, literal: &Literal, token_index: usize) -> bool {
        let form = self.tokenized_unit.form(token_index);
        let matches_form = if literal.is_prefix { form.starts_with(&literal.form) } else { form == literal.form };
        if !matches_form || !self.phrase.entry.requires_exact_case {
            return matches_form;
        }
        let raw = self.tokenized_unit.tokens.get(token_index).and_then(|token| self.text.get(token.range.clone()));
        raw.is_some_and(|raw| if literal.is_prefix { raw.starts_with(&literal.raw) } else { raw == literal.raw })
    }

    /// Returns the farthest end of the phrase from the part `part_index` on, with the token that contains the end.
    ///
    /// The token `token_index` is the next one to read, and `reached` is the end that the phrase has reached so far.
    fn rest(&self, part_index: usize, token_index: usize, reached: MatchEnd) -> Option<MatchEnd> {
        let tokens = &self.tokenized_unit.tokens;
        let Some(part) = self.phrase.parts.get(part_index) else {
            return self.may_end(reached.last_token_index).then_some(reached);
        };
        match part {
            Part::Literal(literal) => {
                let token = tokens.get(token_index)?;
                if (part_index > 0 && !literal.whitespace_before.matches(token.has_leading_whitespace))
                    || !self.matches_literal(literal, token_index)
                {
                    return None;
                }
                if literal.is_prefix {
                    return self.may_end(token_index).then_some(MatchEnd {
                        end_byte: token.range.start + literal.raw.len(),
                        last_token_index: token_index,
                    });
                }
                self.rest(
                    part_index + 1,
                    token_index + 1,
                    MatchEnd { end_byte: token.range.end, last_token_index: token_index },
                )
            }
            Part::Slot { kind, whitespace_before } => {
                let token = tokens.get(token_index)?;
                let form = self.tokenized_unit.form(token_index);
                let matches_slot = token.kind == TokenKind::Word
                    && (*kind == SlotKind::Word || form.bytes().all(|byte| byte.is_ascii_digit()));
                if !matches_slot
                    || (part_index > 0 && !whitespace_before.matches(token.has_leading_whitespace))
                    || contains_form(self.phrase.entry.not_in_slot, form)
                {
                    return None;
                }
                // A slot reads the word up to its apostrophe, and so a possessive ends the phrase.
                let word = self.text.get(token.range.clone())?;
                match word.find(['\'', '’']) {
                    Some(cut) if part_index + 1 == self.phrase.parts.len() => self
                        .may_end(token_index)
                        .then_some(MatchEnd { end_byte: token.range.start + cut, last_token_index: token_index }),
                    Some(_) => None,
                    None => self.rest(
                        part_index + 1,
                        token_index + 1,
                        MatchEnd { end_byte: token.range.end, last_token_index: token_index },
                    ),
                }
            }
            Part::Gap { kind, whitespace_before } => {
                let (GapKind::Words { min, .. } | GapKind::ToLineEnd { min }) = *kind;
                let mut best = if min == 0 { self.rest(part_index + 1, token_index, reached) } else { None };
                let mut word_count = 0;
                for length in 1.. {
                    let current_token_index = token_index + length - 1;
                    let Some(token) = tokens.get(current_token_index) else {
                        break;
                    };
                    if length == 1 && min > 0 && !whitespace_before.matches(token.has_leading_whitespace) {
                        break;
                    }
                    match *kind {
                        GapKind::ToLineEnd { .. } => {
                            if length > 1 && token.is_at_line_start {
                                break;
                            }
                            word_count += 1;
                        }
                        GapKind::Words { max, .. } => {
                            let is_comma =
                                token.kind == TokenKind::Punct && self.tokenized_unit.form(current_token_index) == ",";
                            if token.kind != TokenKind::Word && !is_comma {
                                break;
                            }
                            if !is_comma {
                                word_count += 1;
                            }
                            if word_count > max {
                                break;
                            }
                        }
                    }
                    if word_count >= min
                        && let Some(candidate) = self.rest(
                            part_index + 1,
                            current_token_index + 1,
                            MatchEnd { end_byte: token.range.end, last_token_index: current_token_index },
                        )
                        && best.is_none_or(|best_end| candidate.end_byte > best_end.end_byte)
                    {
                        best = Some(candidate);
                    }
                }
                best
            }
        }
    }
}

impl Matcher for Phrases {
    fn prepare(&self) {
        self.built();
    }

    fn find(&self, unit: &UnitText<'_>, hits: &mut Vec<Hit>) {
        let built = self.built();
        let Some(automaton) = &built.automaton else {
            return;
        };
        let tokenized_unit = unit.tokenized();
        let is_heading = matches!(unit.scope, Scope::Heading(_));
        let mut candidates: Vec<CandidateMatch> = Vec::new();
        for head_match in automaton.find_overlapping_iter(&tokenized_unit.forms) {
            let Some(head_token_index) = tokenized_unit.token_at(head_match.start()) else {
                continue;
            };
            for &phrase_index in &built.phrase_indices_by_head[head_match.pattern().as_usize()] {
                let phrase = &built.phrases[phrase_index];
                let Some(first_token_index) = head_token_index.checked_sub(phrase.leading_slot_count) else {
                    continue;
                };
                if is_heading && phrase.entry.excludes_headings {
                    continue;
                }
                let search = Search { text: unit.text, tokenized_unit, phrase, boundary: self.spec.boundary };
                if search.may_start(first_token_index)
                    && let Some(match_end) =
                        search.rest(0, first_token_index, MatchEnd { end_byte: 0, last_token_index: 0 })
                {
                    candidates.push(CandidateMatch { first_token_index, end_byte: match_end.end_byte });
                }
            }
        }
        candidates
            .sort_unstable_by(|a, b| a.first_token_index.cmp(&b.first_token_index).then(b.end_byte.cmp(&a.end_byte)));
        let mut next_start_byte = 0;
        for candidate in candidates {
            let start = tokenized_unit.tokens[candidate.first_token_index].range.start;
            if start >= next_start_byte {
                hits.push(Hit::new(start..candidate.end_byte));
                next_start_byte = candidate.end_byte;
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
    use super::super::rule::{Rule, RuleScope};
    use super::*;
    use crate::parse::Span;

    fn hits_in(spec: PhraseSpec, scope: Scope, sentences: &[Span], text: &str) -> Vec<String> {
        let matcher = Phrases::new(spec);
        let unit = UnitText::new(text, scope, sentences);
        let mut hits = Vec::new();
        matcher.find(&unit, &mut hits);
        hits.iter().map(|hit| text[hit.range.clone()].to_string()).collect()
    }

    fn no_matches() -> Vec<String> {
        Vec::new()
    }

    fn plain_hits(phrases: &'static [&'static str], text: &str) -> Vec<String> {
        hits_in(PhraseSpec { boundary: Boundary::Ascii, plain: phrases, entries: &[] }, Scope::Paragraph, &[], text)
    }

    fn entry_hits(entries: &'static [Entry], text: &str) -> Vec<String> {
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
        assert_eq!(plain_hits(&["in order to"], "Do it In   Order\nTo win. In order too."), ["In   Order\nTo"]);
        assert_eq!(
            plain_hits(&["it's worth noting"], "It’s worth noting, it's worth noting."),
            ["It’s worth noting", "it's worth noting"]
        );
        assert_eq!(plain_hits(&["in order to"], "in-order-to in, order to"), no_matches());
    }

    #[test]
    fn a_phrase_ends_at_the_end_of_a_word_and_starts_at_the_start_of_one() {
        assert_eq!(
            plain_hits(&["robust"], "robust robustness a_robust robust_x robust-x robust한"),
            ["robust", "robust", "robust"]
        );
        assert_eq!(plain_hits(&["e.g."], "se.g. e.gx"), no_matches());
        assert_eq!(plain_hits(&["e.g."], "(e.g.) x"), ["e.g."]);
    }

    #[test]
    fn the_white_space_of_a_phrase_is_where_the_text_has_it() {
        assert_eq!(
            plain_hits(&["and/or", "and / or"], "a and/or b, a and / or b, a and /or b"),
            ["and/or", "and / or"]
        );
        assert_eq!(
            plain_hits(&["load(-| )bearing"], "load-bearing load bearing load - bearing"),
            ["load-bearing", "load bearing"]
        );
    }

    #[test]
    fn the_longest_phrase_wins_and_the_next_search_starts_at_its_end() {
        assert_eq!(plain_hits(&["a b", "a b c", "c d"], "a b c d"), ["a b c"]);
        assert_eq!(plain_hits(&["a b", "b c"], "a b c"), ["a b"]);
    }

    #[test]
    fn a_word_that_starts_so_ends_the_hit_where_the_phrase_ends() {
        assert_eq!(plain_hits(&["navigate the complex*"], "Navigate the complexities of it"), ["Navigate the complex"]);
        assert_eq!(plain_hits(&["navigate the complex*"], "navigate the simple"), no_matches());
    }

    #[test]
    fn a_slot_reads_one_word_and_a_gap_reads_words_up_to_its_limit() {
        assert_eq!(
            plain_hits(&["the {} story"], "the user story and the `x` story the  big\nstory"),
            ["the user story", "the  big\nstory"]
        );
        assert_eq!(
            plain_hits(
                &["in today's {0..2} world"],
                "in today's world, in today's fast, big world, in today's a b c world"
            ),
            ["in today's world", "in today's fast, big world"]
        );
        assert_eq!(plain_hits(&["top {#} ways"], "top 5 ways top x ways"), ["top 5 ways"]);
        assert_eq!(
            plain_hits(&["the given {}"], "the given user's id and the given a"),
            ["the given user", "the given a"]
        );
        assert_eq!(plain_hits(&["the {} id"], "the user's id"), no_matches());
    }

    #[test]
    fn a_phrase_can_start_with_a_slot_and_the_hit_starts_at_the_slot() {
        assert_eq!(
            plain_hits(&["{#} ways", "{} years ago"], "5 ways x ways. A few years ago 12 years ago"),
            ["5 ways", "few years ago", "12 years ago"]
        );
        assert_eq!(plain_hits(&["{} years ago"], "years ago"), no_matches());
    }

    #[test]
    fn a_gap_to_the_end_of_the_line_consumes_the_longest_rest_of_the_line() {
        let heading_hits = |text| {
            hits_in(
                PhraseSpec { boundary: Boundary::Ascii, plain: &["^why {1..} matters", "^go {1..}"], entries: &[] },
                Scope::Heading(1),
                &[],
                text,
            )
        };
        assert_eq!(heading_hits("Why caching matters and matters"), ["Why caching matters and matters"]);
        assert_eq!(heading_hits("Go now: a b\nGo"), ["Go now: a b"]);
        assert_eq!(heading_hits("Why matters"), no_matches());
        assert_eq!(heading_hits("A Why x matters"), no_matches());
        assert_eq!(heading_hits("Go"), no_matches());
        assert_eq!(heading_hits("x\nGo there"), ["Go there"]);
    }

    #[test]
    fn a_hit_at_the_start_of_a_sentence_reads_the_sentences_and_not_the_capital() {
        static ENTRIES: &[Entry] = &[Entry::new("note that").at_sentence_start()];
        let text = "Add a release note that lists it. Note that it works. note that x.";
        let sentences = [Span::from_bytes(0, 33), Span::from_bytes(34, 53), Span::from_bytes(54, text.len())];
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
        assert_eq!(
            entry_hits(ENTRIES, "Read /etc/hosts, etc. and etc/x, please do, Please note it."),
            ["etc", "please"]
        );
        assert_eq!(entry_hits(ENTRIES, "for various reasons and various ways"), ["various ways"]);
    }

    #[test]
    fn an_entry_of_exact_case_reads_the_case_that_it_is_written_in() {
        static ENTRIES: &[Entry] = &[Entry::new("(e|E)rgo").exact_case()];
        assert_eq!(entry_hits(ENTRIES, "ergo Ergo ERGO"), ["ergo", "Ergo"]);
    }

    #[test]
    fn an_entry_that_is_not_for_headings_reads_the_other_units() {
        static ENTRIES: &[Entry] = &[Entry::new("best practices").not_in_heading()];
        let hits_for_scope = |scope| {
            hits_in(
                PhraseSpec { boundary: Boundary::Ascii, plain: &[], entries: ENTRIES },
                scope,
                &[],
                "Best practices",
            )
        };
        assert_eq!(hits_for_scope(Scope::Paragraph).len(), 1);
        assert_eq!(hits_for_scope(Scope::Heading(2)), no_matches());
    }

    #[test]
    fn the_unicode_boundary_separates_a_phrase_from_adjacent_non_ascii_letters() {
        let hits_for_boundary = |boundary| {
            hits_in(
                PhraseSpec { boundary, plain: &["note that"], entries: &[] },
                Scope::Paragraph,
                &[],
                "note that한 x note that",
            )
        };
        assert_eq!(hits_for_boundary(Boundary::Unicode), ["note that"]);
        assert_eq!(hits_for_boundary(Boundary::Ascii), ["note that", "note that"]);
    }

    #[test]
    fn a_phrase_that_does_not_parse_is_an_error() {
        let build_single = |phrase: &'static str| {
            let plain: &'static [&'static str] = Box::leak(Box::new([phrase]));
            Phrases::build(&PhraseSpec { boundary: Boundary::Ascii, plain, entries: &[] })
        };
        assert_eq!(build_single("a (b|c) {} d{0..1}").ok(), Some(2));
        for wrong in ["{}", "{} {0..1} a", "a {", "a {x}", "a {1..x}", "a *", "a* b", ""] {
            assert!(build_single(wrong).is_err(), "{wrong:?}");
        }
    }

    fn phrase_rules() -> Vec<(&'static Rule, &'static Phrases)> {
        RULES.iter().filter_map(|rule| rule.matcher.as_phrases().map(|matcher| (*rule, matcher))).collect()
    }

    #[test]
    fn the_phrases_of_each_rule_build_and_are_in_lowercase_unless_the_case_matters() {
        for (rule, matcher) in phrase_rules() {
            let spec = &matcher.spec;
            assert!(Phrases::build(spec).is_ok_and(|count| count > 0), "{}", rule.meta.name);
            for phrase in spec
                .plain
                .iter()
                .copied()
                .chain(spec.entries.iter().filter(|entry| !entry.requires_exact_case).map(|entry| entry.phrase))
            {
                assert!(!phrase.chars().any(char::is_uppercase), "{}: {phrase:?}", rule.meta.name);
            }
        }
    }

    #[test]
    fn no_two_rules_contain_the_same_phrase_in_the_same_units() {
        let mut owners_by_phrase: HashMap<String, Vec<(&str, ScopeTargets)>> = HashMap::new();
        for (rule, matcher) in phrase_rules() {
            let rule_targets = ScopeTargets {
                includes_headings: true,
                includes_other_scopes: rule.meta.applies_to != RuleScope::Heading,
            };
            for expanded in matcher.expanded() {
                let effective = expanded.targets.intersect(rule_targets);
                if !effective.is_empty() {
                    owners_by_phrase.entry(expanded.phrase).or_default().push((rule.meta.name, effective));
                }
            }
        }
        for (phrase, owners) in &owners_by_phrase {
            for (index, (name, targets)) in owners.iter().enumerate() {
                for (other, other_targets) in &owners[index + 1..] {
                    assert!(
                        name == other || !targets.overlaps(*other_targets),
                        "{name} and {other} both define {phrase:?}"
                    );
                }
            }
        }
    }
}
