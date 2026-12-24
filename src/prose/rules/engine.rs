// SPDX-License-Identifier: MIT
//! The matcher of the rules that are regular expressions compiles their tokens.
//! It also finds the matches of the tokens in a text.

use std::ops::Range;
use std::sync::OnceLock;

use fancy_regex::{Regex, RegexBuilder};

use crate::outcome::error::{Error, Result};

use super::rule::{Hit, Matcher};
use super::unit::UnitText;

/// This enum states whether an expression with a look-around starts its backtracking where a plain approximation of it
/// matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SeekMode {
    Enabled,
    /// Only tests compare the seek filter against an unfiltered search.
    #[cfg(test)]
    Disabled,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct RegexOptions {
    pub(super) ignore_case: bool,
    pub(super) reads_ascii_only: bool,
    pub(super) seek: SeekMode,
}

/// A `RegexSpec` states a rule that is a regular expression.
/// It contains the tokens of the rule, and each match of a token is a finding.
pub(super) struct RegexSpec {
    /// This is true if the character classes of the tokens read ASCII only.
    pub(super) reads_ascii_only: bool,
    pub(super) ignore_case: bool,
    pub(super) tokens: &'static [&'static str],
    /// A match that contains a word of these expressions is not a finding.
    pub(super) exceptions: &'static [&'static str],
}

/// A `RegexMatcher` is the matcher of a rule whose tokens are regular expressions.
/// It compiles them at its first `prepare` or `find`.
///
/// A process that reads no prose pays for none of the rules.
pub(crate) struct RegexMatcher {
    spec: RegexSpec,
    compiled: OnceLock<CompiledRegexRule>,
}

impl RegexMatcher {
    pub(super) const fn new(spec: RegexSpec) -> Self {
        Self { spec, compiled: OnceLock::new() }
    }

    /// Returns the compiled tokens, which compile on the first call.
    ///
    /// A regular expression of a rule that fails here is a defect of the binary, and a test compiles each rule.
    /// On such a failure, the run stops, because a rule that is silently off hides findings.
    #[expect(clippy::expect_used, reason = "a rule that does not compile is a defect that a test prevents")]
    pub(super) fn compiled(&self) -> &CompiledRegexRule {
        self.compiled
            .get_or_init(|| CompiledRegexRule::compile(&self.spec, SeekMode::Enabled).expect("a rule compiles"))
    }

    #[cfg(test)]
    pub(super) fn spec(&self) -> &RegexSpec {
        &self.spec
    }
}

impl Matcher for RegexMatcher {
    fn prepare(&self) {
        self.compiled();
    }

    fn find(&self, unit: &UnitText<'_>, hits: &mut Vec<Hit>) {
        hits.extend(self.compiled().find(unit.text).into_iter().map(Hit::new));
    }

    #[cfg(test)]
    fn as_regex(&self) -> Option<&RegexMatcher> {
        Some(self)
    }
}

/// Returns the first match of `regex` at or after `from`, as a byte range.
///
/// A regular expression that fails at run time, for example at the limit of its backtracking, has no match.
fn find_from(regex: &Regex, text: &str, from: usize) -> Option<Range<usize>> {
    let matched = regex.find_from_pos(text, from).ok()??;
    Some(matched.start()..matched.end())
}

pub(super) struct CompiledRegexRule {
    /// This is true if the rule reads the text in lowercase ASCII, because its case folds for ASCII only.
    folds_ascii_case: bool,
    tokens: Vec<Regex>,
    /// A match that contains a word of this expression is not a finding.
    exception: Option<Regex>,
}

/// Returns `pattern` with its ASCII letters in lowercase, except the letters that an escape, a group name or a flag
/// spells.
///
/// With `reads_ascii_only` the case folds for ASCII only.
/// So a rule that ignores the case reads the text in lowercase ASCII and its expressions in lowercase.
/// `str::to_ascii_lowercase` preserves the places of the bytes.
/// An expression that folds its own case compiles into several times the automata of one that does not.
pub(super) fn lowercase_pattern(pattern: &str) -> String {
    let mut lowered = String::with_capacity(pattern.len());
    let mut rest = pattern;
    while let Some(ch) = rest.chars().next() {
        // `verbatim` counts the bytes of `rest` up to the end of what a spelling preserves as written.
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
            let flag_len = flags.find(|ch: char| !(ch.is_ascii_alphabetic() || ch == '-')).unwrap_or(flags.len());
            if flags[flag_len..].starts_with([':', ')']) { 2 + flag_len } else { 2 }
        } else {
            lowered.push(ch.to_ascii_lowercase());
            rest = &rest[ch.len_utf8()..];
            continue;
        };
        lowered.push_str(&rest[..verbatim]);
        rest = &rest[verbatim..];
    }
    lowered
}

/// Builds a regular expression with the flags in `options`.
///
/// `^` and `$` match at each line.
/// The case folds when the rule asks for it.
/// With `reads_ascii_only`, `\w`, `\s` and `\b` read ASCII only, as the RE2 of Vale did, and the case folds for ASCII
/// only.
/// Unicode classes compile into a far larger automaton: a rule of a hundred tokens costs tens of milliseconds.
/// With `SeekMode::Enabled`, an expression with a look-around starts its backtracking where a plain approximation of it
/// matches.
/// A test shows that the matches stay the same.
/// The search of the rules that have such expressions is 100 times faster.
pub(super) fn build_regex(pattern: &str, options: RegexOptions) -> Result<Regex> {
    RegexBuilder::new(pattern)
        .multi_line(true)
        .case_insensitive(options.ignore_case)
        .unicode_mode(!options.reads_ascii_only)
        .seek(options.seek == SeekMode::Enabled)
        .build()
        .map_err(|err| Error::config(format!("the expression {pattern:?}: {err}")))
}

impl CompiledRegexRule {
    pub(super) fn compile(spec: &RegexSpec, seek: SeekMode) -> Result<Self> {
        if spec.tokens.is_empty() {
            return Err(Error::config("no tokens"));
        }
        let folds_ascii_case = spec.ignore_case && spec.reads_ascii_only;
        let options = RegexOptions {
            ignore_case: spec.ignore_case && !folds_ascii_case,
            reads_ascii_only: spec.reads_ascii_only,
            seek,
        };
        let spell = |pattern: &str| if folds_ascii_case { lowercase_pattern(pattern) } else { pattern.to_string() };
        let mut tokens = Vec::new();
        for pattern in spec.tokens {
            tokens.push(build_regex(&spell(pattern), options)?);
        }
        let exception = if spec.exceptions.is_empty() {
            None
        } else {
            Some(build_regex(&spell(&format!(r"\b(?:{})\b", spec.exceptions.join("|"))), options)?)
        };
        Ok(Self { folds_ascii_case, tokens, exception })
    }

    /// Returns the matches of the rule in `text`, as byte ranges, in the order of their starts.
    ///
    /// Each search starts where the last match ended.
    /// Of the matches that start first, the one of the first token wins, as if `|` joined the tokens in one expression.
    /// A match that contains an exception is not a finding, and it still covers its text.
    pub(super) fn find(&self, text: &str) -> Vec<Range<usize>> {
        let lower;
        let text = if self.folds_ascii_case {
            lower = text.to_ascii_lowercase();
            &lower
        } else {
            text
        };
        let mut matches = Vec::new();
        // Each slot contains the next match of its token from `cursor` on.
        // It is `None` before the first search and `Some(None)` after the last match.
        let mut next_matches: Vec<Option<Option<Range<usize>>>> = vec![None; self.tokens.len()];
        let mut cursor = 0;
        while cursor <= text.len() {
            let mut best: Option<Range<usize>> = None;
            for (token, slot) in self.tokens.iter().zip(&mut next_matches) {
                // A match from an earlier `cursor` that starts at or after this `cursor` is still the next one.
                let is_stale =
                    slot.as_ref().is_none_or(|matched| matched.as_ref().is_some_and(|range| range.start < cursor));
                if is_stale {
                    *slot = Some(find_from(token, text, cursor));
                }
                if let Some(Some(range)) = slot
                    && best.as_ref().is_none_or(|best_range| range.start < best_range.start)
                {
                    best = Some(range.clone());
                }
            }
            let Some(best_range) = best else {
                break;
            };
            let is_excepted = self.exception.as_ref().is_some_and(|exception| {
                text.get(best_range.clone()).is_some_and(|matched| exception.is_match(matched.trim()).unwrap_or(false))
            });
            cursor = if best_range.is_empty() {
                best_range.end
                    + text.get(best_range.end..).and_then(|rest| rest.chars().next()).map_or(1, char::len_utf8)
            } else {
                best_range.end
            };
            if !is_excepted {
                matches.push(best_range);
            }
        }
        matches
    }
}
