// SPDX-License-Identifier: MIT
//! This module compiles a rule and finds the matches of its tokens in a text.

use fancy_regex::{Regex, RegexBuilder};

use crate::diagnostic::Severity;
use crate::error::{Error, Result};

use super::class::{WordClass, class_named};
use super::definition::{Kind, Raw, Reads};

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

/// A rule of a TOML file, compiled.
pub(super) struct Rule {
    /// The name that the findings of the rule show.
    pub(super) reports_as: &'static str,
    pub(super) severity: Severity,
    pub(super) kind: Kind,
    pub(super) reads: Reads,
    pub(super) message: String,
    tokens: Vec<Token>,
    /// A match that holds a word of this expression is not a finding.
    exception: Option<Regex>,
}

/// Builds a regular expression with the flags of a rule.
///
/// `^` and `$` match at each line, and the case folds when the rule asks for it.
/// With `ascii`, `\w`, `\s` and `\b` read ASCII only, as the RE2 of Vale did, and the case folds for ASCII only.
/// An expression of Unicode classes compiles into a far larger automaton, which costs tens of milliseconds for a
/// rule of a hundred tokens.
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

impl Rule {
    pub(super) fn compile(name: &'static str, reports_as: &'static str, raw: &Raw, seek: bool) -> Result<Self> {
        let wrap = |err: Error| Error::config(format!("the rule {name}: {err}"));
        let fail = |message: String| wrap(Error::config(message));
        if raw.tokens.is_empty() {
            return Err(fail("no tokens".to_string()));
        }
        if raw.kind == Kind::Existence && !raw.classes.is_empty() {
            return Err(fail("an existence rule has no word classes".to_string()));
        }
        let mut tokens = Vec::new();
        let mut used = Vec::new();
        for pattern in &raw.tokens {
            let regex = build(pattern, raw.ignore_case, raw.ascii, seek).map_err(wrap)?;
            let mut classes = Vec::new();
            for group in regex.capture_names().flatten() {
                if let Some(class) = raw.classes.get(group) {
                    classes.push((group.to_string(), class_named(class).map_err(wrap)?));
                    used.push(group.to_string());
                }
            }
            tokens.push(Token { regex, classes });
        }
        if let Some(group) = raw.classes.keys().find(|group| !used.contains(group)) {
            return Err(fail(format!("no token has the group {group}")));
        }
        let exception = if raw.exceptions.is_empty() {
            None
        } else {
            Some(
                build(&format!(r"\b(?:{})\b", raw.exceptions.join("|")), raw.ignore_case, raw.ascii, seek)
                    .map_err(wrap)?,
            )
        };
        Ok(Self {
            reports_as,
            severity: raw.level,
            kind: raw.kind,
            reads: raw.scope.unwrap_or(Reads::Default),
            message: raw.message.clone(),
            tokens,
            exception,
        })
    }

    /// Returns the matches of the rule in `text`, as byte ranges, in the order of their starts.
    ///
    /// Each search starts where the last match ended.
    /// Of the matches that start first, the one of the first token wins, as in one expression that joins the tokens
    /// with `|`.
    /// A match that holds an exception is no finding, and it still covers its text.
    pub(super) fn find(&self, text: &str) -> Vec<(usize, usize)> {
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
