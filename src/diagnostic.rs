// SPDX-License-Identifier: MIT
//! Core diagnostic types, rule scope enums, and documentation payloads.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use clap::ValueEnum;
use serde::{Deserialize, Serialize};

/// Rule severities ordered from lowest to highest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Suggestion,
    Warning,
    Error,
}

impl Severity {
    /// Returns the lowercase CLI label of this severity.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Severity::Suggestion => "suggestion",
            Severity::Warning => "warning",
            Severity::Error => "error",
        }
    }

    /// Parses a lowercase severity name.
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "suggestion" => Some(Severity::Suggestion),
            "warning" => Some(Severity::Warning),
            "error" => Some(Severity::Error),
            _ => None,
        }
    }
}

/// Where a rule applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RuleScope {
    Prose,
    CommentsOnly,
    Meta,
}

/// Whether a built-in rule requires Vale prose parsing (`View`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProseNeed {
    Never,
    Always,
    MarkdownOnly,
}

/// What kind of automated edit fixes findings of a rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FixKind {
    None,
    Layout,
}

/// Holds the example pair and remedy text for one built-in rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RuleDoc {
    pub(crate) name: &'static str,
    pub(crate) bad: String,
    pub(crate) good: String,
    pub(crate) remedy: &'static str,
}

/// Single diagnostic reported by a built-in rule or Vale rule.
/// The order of the fields is the order of the findings, so sorting and tie-breaks stay deterministic.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Finding {
    pub(crate) line: usize,
    pub(crate) rule: String,
    pub(crate) message: String,
    pub(crate) severity: Severity,
    pub(crate) column: usize,
    pub(crate) length: usize,
    pub(crate) replacement: Option<String>,
}

impl Finding {
    /// Creates a finding with explicit `severity` and empty span metadata.
    pub(crate) fn new(
        line: usize,
        rule: impl Into<String>,
        message: impl Into<String>,
        severity: Severity,
        column: usize,
    ) -> Self {
        Self { line, rule: rule.into(), message: message.into(), severity, column, length: 0, replacement: None }
    }
}

/// Applies a configured per-rule severity override to `finding`.
pub(crate) fn with_severity(mut finding: Finding, overrides: &BTreeMap<String, Severity>) -> Finding {
    if let Some(&level) = overrides.get(&finding.rule) {
        finding.severity = level;
    }
    finding
}

/// Orders findings by path, line, column, and rule ID.
pub(crate) fn source_order(a: &(String, Finding), b: &(String, Finding)) -> Ordering {
    a.0.cmp(&b.0)
        .then_with(|| a.1.line.cmp(&b.1.line))
        .then_with(|| a.1.column.cmp(&b.1.column))
        .then_with(|| a.1.rule.cmp(&b.1.rule))
}
