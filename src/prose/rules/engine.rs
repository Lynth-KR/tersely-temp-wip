// SPDX-License-Identifier: MIT
//! The matcher of the rules that are regular expressions compiles their tokens and finds the matches of the tokens in a
//! text.

use std::sync::OnceLock;

use fancy_regex::{Regex, RegexBuilder};

use crate::error::{Error, Result};

use super::class::{WordClass, words_of};
use super::rule::{Hit, Matcher};
use super::unit::UnitText;

/// The way that a regex matcher reads the text of a unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// Each token is a regular expression, and each match of a token is a finding.
    Existence,
    /// Each token is a regular expression whose named groups must belong to a word class, and the rule reads one
    /// sentence at a time.
    Pattern,
}

/// The word class that a named group of a `pattern` rule belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Class {
    /// The past forms and the past participles of English.
    Participle,
}

/// What a rule that is a regular expression states: the tokens and the way that they read the text.
pub(super) struct RegexSpec {
    pub(super) kind: Kind,
    /// Whether the classes of the tokens read ASCII only.
    pub(super) ascii: bool,
    pub(super) ignore_case: bool,
    pub(super) tokens: &'static [&'static str],
    /// A match that holds a word of these expressions is not a finding.
    pub(super) exceptions: &'static [&'static str],
    /// The word class of each named group of the tokens of a `pattern` rule.
    pub(super) classes: &'static [(&'static str, Class)],
}

/// The matcher of a rule whose tokens are regular expressions, which compiles at the first unit that it reads.
///
/// A process that reads no prose pays for none of the rules.
pub(crate) struct RegexMatcher {
    spec: RegexSpec,
    compiled: OnceLock<Compiled>,
}

impl RegexMatcher {
    pub(super) const fn new(spec: RegexSpec) -> Self {
        Self { spec, compiled: OnceLock::new() }
    }

    /// Returns the compiled tokens, which compile on the first call.
    ///
    /// A regular expression of a rule that fails here is a defect of the binary, and a test compiles each rule.
    /// The run stops, because a rule that is silently off hides findings.
    #[expect(clippy::expect_used, reason = "a rule that does not compile is a defect that a test rules out")]
    pub(super) fn compiled(&self) -> &Compiled {
        self.compiled.get_or_init(|| Compiled::compile(&self.spec, true).expect("a rule compiles"))
    }

    #[cfg(test)]
    pub(super) fn spec(&self) -> &RegexSpec {
        &self.spec
    }
}

impl Matcher for RegexMatcher {
    fn kind(&self) -> &'static str {
        "regex"
    }

    fn prepare(&self) {
        self.compiled();
    }

    /// A rule of the kind `pattern` reads one sentence at a time, so no match crosses the boundary of two sentences.
    fn find(&self, unit: &UnitText<'_>, out: &mut Vec<Hit>) {
        let compiled = self.compiled();
        match self.spec.kind {
            Kind::Existence => {
                out.extend(compiled.find(unit.text).into_iter().map(|(start, end)| Hit::new(start, end)));
            }
            Kind::Pattern => {
                for window in unit.sentences().iter() {
                    let Some(sentence) = unit.text.get(window.start..window.end) else {
                        continue;
                    };
                    out.extend(
                        compiled
                            .find(sentence)
                            .into_iter()
                            .map(|(start, end)| Hit::new(window.start + start, window.start + end)),
                    );
                }
            }
        }
    }

    #[cfg(test)]
    fn as_regex(&self) -> Option<&RegexMatcher> {
        Some(self)
    }
}

/// A regular expression of a rule, with the word class of each named group that it holds.
struct Token {
    regex: Regex,
    classes: Vec<(String, &'static dyn WordClass)>,
}

impl Token {
    /// Returns the first match of the token at or after `from` whose groups belong to their classes, as a byte range.
    ///
    /// A match that fails a class does not end the search.
    /// The next try starts one character after its start, so a later word of the same stretch can match.
    /// A regular expression that fails at run time, for example at the limit of its backtracking, has no match.
    fn find_from(&self, text: &str, mut from: usize) -> Option<(usize, usize)> {
        loop {
            if self.classes.is_empty() {
                let found = self.regex.find_from_pos(text, from).ok()??;
                return Some((found.start(), found.end()));
            }
            let captures = self.regex.captures_from_pos(text, from).ok()??;
            let whole = captures.get(0)?;
            let in_class = self
                .classes
                .iter()
                .all(|(group, class)| captures.name(group).is_none_or(|word| class.contains(word.as_str())));
            if in_class {
                return Some((whole.start(), whole.end()));
            }
            from = whole.start() + text.get(whole.start()..)?.chars().next()?.len_utf8();
        }
    }
}

/// The tokens of a rule, compiled.
pub(super) struct Compiled {
    /// Whether the rule reads the text in lowercase ASCII, because its case folds for ASCII only.
    folds: bool,
    tokens: Vec<Token>,
    /// A match that holds a word of this expression is not a finding.
    exception: Option<Regex>,
}

/// Returns `pattern` with its ASCII letters in lowercase, except the letters that an escape, a group name or a flag
/// spells.
///
/// With `ascii` the case folds for ASCII only.
/// So a rule that ignores the case reads the text in lowercase ASCII and its expressions in lowercase.
/// `str::to_ascii_lowercase` keeps the places of the bytes.
/// An expression that folds its own case compiles into several times the automata of one that does not.
pub(super) fn lowercase_pattern(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len());
    let mut rest = pattern;
    while let Some(ch) = rest.chars().next() {
        // The bytes of `rest` up to the end of what a spelling keeps as written.
        let verbatim = if ch == '\\' {
            let escaped = rest[1..].chars().next().map_or(0, char::len_utf8);
            let spelled = 1 + escaped;
            let (kind, after) = (rest[1..].chars().next(), &rest[spelled..]);
            match kind {
                Some('p' | 'P' | 'x' | 'u' | 'U') if after.starts_with('{') => after.find('}'),
                Some('k' | 'g') if after.starts_with('<') => after.find('>'),
                _ => None,
            }
            .map_or(spelled, |end| spelled + end + 1)
        } else if rest.starts_with("(?P<")
            || (rest.starts_with("(?<") && !rest.starts_with("(?<=") && !rest.starts_with("(?<!"))
        {
            rest.find('>').map_or(rest.len(), |end| end + 1)
        } else if let Some(flags) = rest.strip_prefix("(?") {
            // The flags of `(?i)`, `(?-i:...)` and the like.
            let flag_len = flags.find(|c: char| !(c.is_ascii_alphabetic() || c == '-')).unwrap_or(flags.len());
            if flags[flag_len..].starts_with([':', ')']) { 2 + flag_len } else { 2 }
        } else {
            out.push(ch.to_ascii_lowercase());
            rest = &rest[ch.len_utf8()..];
            continue;
        };
        out.push_str(&rest[..verbatim]);
        rest = &rest[verbatim..];
    }
    out
}

/// Builds a regular expression with the flags of a rule.
///
/// `^` and `$` match at each line, and the case folds when the rule asks for it.
/// With `ascii`, `\w`, `\s` and `\b` read ASCII only, as the RE2 of Vale did, and the case folds for ASCII only.
/// Unicode classes compile into a far larger automaton: a rule of a hundred tokens costs tens of milliseconds.
/// With `seek`, an expression with a look-around starts its backtracking where a plain approximation of it matches.
/// A test shows that the matches stay the same, and the search of the rules that have such expressions is 100 times
/// faster.
pub(super) fn build(pattern: &str, ignore_case: bool, ascii: bool, seek: bool) -> Result<Regex> {
    RegexBuilder::new(pattern)
        .multi_line(true)
        .case_insensitive(ignore_case)
        .unicode_mode(!ascii)
        .seek(seek)
        .build()
        .map_err(|err| Error::config(format!("the expression {pattern:?}: {err}")))
}

impl Compiled {
    pub(super) fn compile(spec: &RegexSpec, seek: bool) -> Result<Self> {
        if spec.tokens.is_empty() {
            return Err(Error::config("no tokens"));
        }
        if spec.kind == Kind::Existence && !spec.classes.is_empty() {
            return Err(Error::config("an existence rule has no word classes"));
        }
        let folds = spec.ignore_case && spec.ascii;
        let spell = |pattern: &str| if folds { lowercase_pattern(pattern) } else { pattern.to_string() };
        let mut tokens = Vec::new();
        let mut used = Vec::new();
        for pattern in spec.tokens {
            let regex = build(&spell(pattern), spec.ignore_case && !folds, spec.ascii, seek)?;
            let mut classes = Vec::new();
            for group in regex.capture_names().flatten() {
                if let Some((named, class)) = spec.classes.iter().find(|(named, _)| *named == group) {
                    classes.push((group.to_string(), words_of(*class)?));
                    used.push(*named);
                }
            }
            tokens.push(Token { regex, classes });
        }
        if let Some((group, _)) = spec.classes.iter().find(|(group, _)| !used.contains(group)) {
            return Err(Error::config(format!("no token has the group {group}")));
        }
        let exception = if spec.exceptions.is_empty() {
            None
        } else {
            Some(build(
                &spell(&format!(r"\b(?:{})\b", spec.exceptions.join("|"))),
                spec.ignore_case && !folds,
                spec.ascii,
                seek,
            )?)
        };
        Ok(Self { folds, tokens, exception })
    }

    /// Returns the matches of the rule in `text`, as byte ranges, in the order of their starts.
    ///
    /// Each search starts where the last match ended.
    /// Of the matches that start first, the one of the first token wins, as in one expression that joins the tokens
    /// with `|`.
    /// A match that holds an exception is no finding, and it still covers its text.
    pub(super) fn find(&self, text: &str) -> Vec<(usize, usize)> {
        let lower;
        let text = if self.folds {
            lower = text.to_ascii_lowercase();
            &lower
        } else {
            text
        };
        let mut found = Vec::new();
        // The next match of each token from `pos` on: `None` before the first search, `Some(None)` after the last.
        let mut next: Vec<Option<Option<(usize, usize)>>> = vec![None; self.tokens.len()];
        let mut pos = 0;
        while pos <= text.len() {
            let mut best: Option<(usize, usize)> = None;
            for (token, slot) in self.tokens.iter().zip(&mut next) {
                // A match found from an earlier `pos` that starts at or after this `pos` is still the next one.
                let stale = slot.is_none_or(|found| found.is_some_and(|(start, _)| start < pos));
                if stale {
                    *slot = Some(token.find_from(text, pos));
                }
                if let Some(Some((start, end))) = *slot
                    && best.is_none_or(|(best_start, _)| start < best_start)
                {
                    best = Some((start, end));
                }
            }
            let Some((start, end)) = best else {
                break;
            };
            let excepted = self.exception.as_ref().is_some_and(|exception| {
                text.get(start..end).is_some_and(|matched| exception.is_match(matched.trim()).unwrap_or(false))
            });
            if !excepted {
                found.push((start, end));
            }
            pos = if end > start {
                end
            } else {
                end + text.get(end..).and_then(|rest| rest.chars().next()).map_or(1, char::len_utf8)
            };
        }
        found
    }
}
