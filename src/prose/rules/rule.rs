// SPDX-License-Identifier: MIT
//! This module defines the type of a rule of prose, which `files/` holds as statics.
//!
//! A rule is its metadata and a matcher.
//! The metadata is what `tersely rules` and the findings show, and the matcher finds the hits of the rule in a unit.

use crate::diagnostic::Severity;
use crate::extract::document::Scope;

use super::unit::UnitText;

/// The units that a rule reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reads {
    /// Every kind of block.
    Default,
    /// Headings only.
    Heading,
}

impl Reads {
    pub(super) fn reads(self, scope: Scope) -> bool {
        match self {
            Reads::Default => true,
            Reads::Heading => matches!(scope, Scope::Heading(_)),
        }
    }
}

/// The examples of a rule: text that the rule reports and text that it leaves alone.
#[derive(Debug)]
pub(crate) struct Examples {
    pub(crate) positive: &'static [&'static str],
    pub(crate) negative: &'static [&'static str],
}

/// What a rule says about itself, apart from the way that it finds its hits.
///
/// A rule reports under its `name`, unless `reports_as` is another rule.
pub(crate) struct Meta {
    pub(crate) name: &'static str,
    /// The rule under whose name the findings of this rule show.
    pub(super) reports_as: Option<&'static Rule>,
    pub(crate) description: &'static str,
    /// The lines that `tersely rules` shows to explain the rule.
    pub(crate) notes: &'static [&'static str],
    pub(super) message: &'static str,
    pub(crate) level: Severity,
    pub(super) reads: Reads,
    pub(crate) examples: Examples,
}

/// One hit of a matcher: a byte range of the text of the unit.
pub(crate) struct Hit {
    pub(crate) start: usize,
    pub(crate) end: usize,
    /// The text that the message shows in place of the matched text.
    pub(crate) arg: Option<String>,
    /// The text that a second `%s` of the message shows.
    pub(crate) hint: Option<&'static str>,
}

impl Hit {
    pub(crate) fn new(start: usize, end: usize) -> Self {
        Self { start, end, arg: None, hint: None }
    }

    pub(crate) fn with_hint(self, hint: &'static str) -> Self {
        Self { hint: Some(hint), ..self }
    }
}

/// The way that a rule finds its hits in the text of a unit.
pub(crate) trait Matcher: Sync {
    /// The kind that `tersely rules` shows, such as `phrases` or `regex`.
    fn kind(&self) -> &'static str;
    /// Builds what the matcher needs, unless it has built it already.
    ///
    /// The first unit that a process reads builds all matchers on all cores.
    /// A matcher that finds before this call builds its own.
    fn prepare(&self);
    /// Adds the hits of the rule in `unit` to `out`, in the order of their starts.
    fn find(&self, unit: &UnitText<'_>, out: &mut Vec<Hit>);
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

/// One rule as its module in `files/` states it.
pub(crate) struct Rule {
    pub(crate) meta: Meta,
    pub(crate) matcher: &'static dyn Matcher,
}

impl Rule {
    /// Returns the name that the findings of the rule show.
    pub(crate) fn reports_as(&self) -> &'static str {
        self.meta.reports_as.map_or(self.meta.name, |other| other.meta.name)
    }
}
