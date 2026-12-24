// SPDX-License-Identifier: MIT
//! This module defines the type of a rule of prose, which `files/` contains as statics.
//!
//! A rule is its metadata and a matcher.
//! The metadata is what `tersely rules` and the findings show, and the matcher finds the hits of the rule in a unit.

use std::ops::Range;

use crate::outcome::diagnostic::{Explanation, Severity};
use crate::parse::Scope;

use super::unit::UnitText;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RuleScope {
    All,
    /// The rule reads headings only.
    Heading,
}

impl RuleScope {
    pub(super) fn includes(self, scope: Scope) -> bool {
        match self {
            RuleScope::All => true,
            RuleScope::Heading => matches!(scope, Scope::Heading(_)),
        }
    }
}

/// The examples of a rule are text that the rule reports and text that it does not report.
#[derive(Debug)]
pub(crate) struct Examples {
    pub(crate) positive: &'static [&'static str],
    pub(crate) negative: &'static [&'static str],
}

/// A `Meta` contains what a rule says about itself, apart from the way that it finds its hits.
///
/// A rule reports under its `name`, unless `reports_as` is another rule.
pub(crate) struct Meta {
    pub(crate) name: &'static str,
    /// This is the rule under whose name the findings of this rule show.
    pub(super) reports_as: Option<&'static Rule>,
    pub(crate) description: &'static str,
    pub(crate) explanation: Explanation,
    pub(super) message: &'static str,
    pub(crate) severity: Severity,
    pub(super) applies_to: RuleScope,
    pub(crate) examples: Examples,
}

/// A hit of a matcher is a byte range of the text of the unit.
pub(crate) struct Hit {
    pub(crate) range: Range<usize>,
    /// A second `%s` of the message shows this text.
    pub(crate) hint: Option<&'static str>,
}

impl Hit {
    pub(crate) fn new(range: Range<usize>) -> Self {
        Self { range, hint: None }
    }

    pub(crate) fn with_hint(self, hint: &'static str) -> Self {
        Self { hint: Some(hint), ..self }
    }
}

/// A matcher is the way that a rule finds its hits in the text of a unit.
pub(crate) trait Matcher: Sync {
    /// Builds what the matcher needs, unless it has built it already.
    ///
    /// The first unit that a process reads builds all matchers on all cores.
    /// A matcher that runs `find` before this call builds what it needs.
    fn prepare(&self);
    /// Adds the hits of the rule in `unit` to `hits`, in the order of their starts.
    fn find(&self, unit: &UnitText<'_>, hits: &mut Vec<Hit>);
    /// Returns the matcher as a regex matcher, for the tests of the engine.
    #[cfg(test)]
    fn as_regex(&self) -> Option<&super::engine::RegexMatcher> {
        None
    }
    /// Returns the matcher as a phrase matcher, for the tests of the phrases.
    #[cfg(test)]
    fn as_phrases(&self) -> Option<&super::phrases::Phrases> {
        None
    }
    /// Returns the matcher as a verb + particle matcher, for the tests of its table.
    #[cfg(test)]
    fn as_verb_particle(&self) -> Option<&super::verb_particle::VerbParticle> {
        None
    }
}

/// A `Rule` is one rule as its module in `files/` states it.
pub(crate) struct Rule {
    pub(crate) meta: Meta,
    pub(crate) matcher: &'static dyn Matcher,
}

impl Rule {
    /// Returns the name that the findings of the rule show.
    pub(crate) fn reports_as(&self) -> &'static str {
        self.meta.reports_as.map_or(self.meta.name, |other| other.meta.name)
    }

    pub(crate) fn reads_only_headings(&self) -> bool {
        self.meta.applies_to == RuleScope::Heading
    }
}
