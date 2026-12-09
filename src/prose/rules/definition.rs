// SPDX-License-Identifier: MIT
//! This module defines the type of a rule of prose, which `files/` holds as constants.

use crate::diagnostic::Severity;
use crate::prose::Scope;

/// The way that a rule reads the text of a unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// Each token is a regular expression, and each match of a token is a finding.
    Existence,
    /// Each token is a regular expression whose named groups must belong to a word class, and the rule reads one
    /// sentence at a time.
    Pattern,
}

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

/// The word class that a named group of a `pattern` rule belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Class {
    /// The past forms and the past participles of English.
    Participle,
}

/// The examples of a rule: text that the rule reports and text that it leaves alone.
#[derive(Debug)]
pub(crate) struct Examples {
    pub(crate) positive: &'static [&'static str],
    pub(crate) negative: &'static [&'static str],
}

/// One rule as its module in `files/` states it.
///
/// A rule reports under its `name`, unless `reports_as` is another rule.
#[derive(Debug)]
pub(crate) struct Definition {
    pub(crate) name: &'static str,
    /// The rule under whose name the findings of this rule show.
    pub(super) reports_as: Option<&'static Definition>,
    pub(crate) description: &'static str,
    /// The lines that `tersely rules` shows to explain the rule.
    pub(crate) notes: &'static [&'static str],
    pub(super) message: &'static str,
    pub(super) kind: Kind,
    pub(crate) level: Severity,
    pub(super) reads: Reads,
    /// Whether the classes of the tokens read ASCII only.
    pub(super) ascii: bool,
    pub(super) ignore_case: bool,
    pub(super) tokens: &'static [&'static str],
    /// A match that holds a word of these expressions is not a finding.
    pub(super) exceptions: &'static [&'static str],
    /// The word class of each named group of the tokens of a `pattern` rule.
    pub(super) classes: &'static [(&'static str, Class)],
    pub(crate) examples: Examples,
}

impl Definition {
    /// Returns the name that the findings of the rule show.
    pub(crate) fn reports_as(&self) -> &'static str {
        self.reports_as.map_or(self.name, |other| other.name)
    }
}
