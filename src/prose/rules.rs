// SPDX-License-Identifier: MIT
//! This module runs the rules of prose.
//! Its child modules contain the rules and their matchers.
//!
//! A rule is a static of the type `Rule`, which its own module in `files/` contains.
//! It contains a `Meta` and a `Matcher`.
//! The `Meta` contains the message, the severity and the examples.
//! The `Matcher` finds the hits of the rule in the text of a unit.
//! The rule `terms` originates from the `[terms]` of the configuration.
//! A matcher builds what it needs once for the process, at the first call of `Rules::check`.
//! The rule `terms` builds what it needs once for each table of terms.
//!
//! The expressions of the regex matcher run on `fancy-regex`.
//! The character classes of Rust differ from those of RE2, on which the first versions of the rules ran.
//! By default `\w`, `\d`, `\s` and `\b` read Unicode, and `(?i)` folds the case of every script.
//! A rule with `reads_ascii_only: true` reads ASCII as RE2 did.
//! It compiles in a tenth of the time.
//! It finds a phrase that a Korean particle follows, such as `leave out을`.
//! With `ignore_case`, such a rule reads the text and its expressions in lowercase ASCII.
//! The lowercase expressions compile in half the time of expressions that fold the case.
//! A rule that needs a Unicode class, a bare `.` or a negated class retains Unicode.
//! When the examples of a rule pass, the rule is right.
//! An example shows each difference that matters.

mod class;
mod engine;
mod files;
mod participle;
mod phrases;
mod rule;
mod terms;
mod unit;
mod verb_particle;

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use rayon::prelude::*;

use crate::outcome::diagnostic::Severity;
use crate::outcome::error::Result;
use crate::parse::{Scope, Span};

pub(crate) use files::ALL as RULES;
use rule::Hit;
pub(crate) use rule::{Examples, Rule};
use terms::TermsRule;
pub(crate) use terms::{TERMS_DESCRIPTION, TERMS_EXPLANATION};
use unit::UnitText;

/// This constant names the rule for a name of code without a mark for code.
pub(crate) const CODE_NAME: &str = files::CODE_NAME_ID;

/// This is the name of the rule that the `[terms]` of the configuration define.
pub(crate) const TERMS: &str = "terms";

/// A `RuleMatch` is one finding of a rule in the text of a unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RuleMatch {
    /// This is the name that the findings of the rule show.
    pub(crate) rule: &'static str,
    pub(crate) severity: Severity,
    /// These are the bytes of the text that the finding covers.
    pub(crate) span: Span,
    pub(crate) message: String,
    /// This text replaces the span, and it is the term of a name that `[terms]` replaces.
    pub(crate) replacement: Option<String>,
}

/// Returns the rules of `files/` in the order of their names, and builds their matchers on all cores at the first call.
///
/// The build runs on all cores, because one process pays for it at the first unit.
/// Two threads that call it at once can both run the build, and a matcher builds once.
/// A lock around the build stops a worker of the pool that the build needs.
fn builtin_rules() -> &'static [&'static Rule] {
    static PREPARED: AtomicBool = AtomicBool::new(false);
    if !PREPARED.load(Ordering::Acquire) {
        RULES.par_iter().for_each(|rule| rule.matcher.prepare());
        PREPARED.store(true, Ordering::Release);
    }
    RULES
}

/// This cache contains the tables of `[terms]` that the process has compiled.
static TERMS_CACHE: LazyLock<Mutex<HashMap<TermsTable, Option<Arc<TermsRule>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// This is the `[terms]` table of the configuration, which maps each term to the names that the project replaces by it.
type TermsTable = BTreeMap<String, Vec<String>>;

/// A `Rules` contains the rules that check a text, which are the rules of `files/` and `terms` for one `[terms]` table.
#[derive(Clone)]
pub(crate) struct Rules {
    terms: Option<Arc<TermsRule>>,
}

impl Rules {
    /// Returns the rules for `terms`, the `[terms]` table that maps each term to the names that the project replaces.
    ///
    /// Each rule of `files/` compiles once for the process, at the first call of `check`.
    /// The rule `terms` compiles once for each table.
    pub(crate) fn new(terms: &TermsTable) -> Result<Self> {
        let mut cache = TERMS_CACHE.lock().unwrap_or_else(PoisonError::into_inner);
        let terms = if let Some(rule) = cache.get(terms) {
            rule.clone()
        } else {
            let rule = TermsRule::new(terms)?.map(Arc::new);
            cache.insert(terms.clone(), rule.clone());
            rule
        };
        Ok(Self { terms })
    }

    /// Returns the findings in `text`, which is the text of a unit of the kind `scope`, in the order of their starts.
    ///
    /// A rule reads the text where its `applies_to` says.
    /// A matcher that reads sentences reads the `sentences`, or the whole text as one sentence where the caller
    /// provides none.
    /// Two findings of one rule at one start are one finding.
    pub(crate) fn check(&self, text: &str, scope: Scope, sentences: &[Span]) -> Vec<RuleMatch> {
        let unit = UnitText::new(text, scope, sentences);
        let mut matches = Vec::new();
        let mut hits: Vec<Hit> = Vec::new();
        for rule in builtin_rules().iter().filter(|rule| rule.meta.applies_to.includes(unit.scope)) {
            hits.clear();
            rule.matcher.find(&unit, &mut hits);
            for hit in &hits {
                let hit_text = text.get(hit.range.clone()).unwrap_or_default();
                let mut message = rule.meta.message.replacen("%s", &one_line(hit_text), 1);
                if let Some(hint) = hit.hint {
                    message = message.replacen("%s", hint, 1);
                }
                matches.push(RuleMatch {
                    rule: rule.reports_as(),
                    severity: rule.meta.severity,
                    span: Span::from_bytes(hit.range.start, hit.range.end),
                    message,
                    replacement: None,
                });
            }
        }
        if let Some(terms) = &self.terms {
            for matched in terms.find(text) {
                matches.push(RuleMatch {
                    rule: TERMS,
                    severity: Severity::Warning,
                    span: Span::from_bytes(matched.range.start, matched.range.end),
                    message: matched.message,
                    replacement: Some(matched.replacement),
                });
            }
        }
        matches.sort_by(|a, b| (a.span.start, a.rule).cmp(&(b.span.start, b.rule)));
        matches.dedup_by(|b, a| a.span.start == b.span.start && a.rule == b.rule);
        matches
    }
}

/// Returns `text` with each run of whitespace, a line break included, as one space, and no whitespace at its ends.
/// This way, a message has one line.
pub(crate) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests;
