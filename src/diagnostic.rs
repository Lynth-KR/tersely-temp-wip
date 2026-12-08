// SPDX-License-Identifier: MIT
//! The core finding types, the rule scope enums, and the documentation payloads live here.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::sync::Arc;

use clap::ValueEnum;
use serde::{Deserialize, Serialize};

/// The variants are the severities of rules, ordered from lowest to highest.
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RuleScope {
    Prose,
    CommentsOnly,
    Meta,
}

/// This enum tells whether a built-in rule requires Vale prose parsing (`View`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProseNeed {
    Never,
    Always,
    MarkdownOnly,
}

/// This enum names the kind of automated edit that fixes findings of a rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum FixKind {
    None,
    Layout,
}

/// This struct holds the example pair and the remedy text of one built-in rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RuleDoc {
    pub(crate) name: &'static str,
    pub(crate) bad: String,
    pub(crate) good: String,
    pub(crate) remedy: &'static str,
}

/// This struct is a single finding that a built-in rule or a Vale rule reports.
/// The order of the fields is the order of the findings, so sorting and tie-breaks stay deterministic.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Finding {
    pub(crate) line: usize,
    pub(crate) rule: &'static str,
    pub(crate) message: Cow<'static, str>,
    pub(crate) severity: Severity,
    pub(crate) column: usize,
    pub(crate) length: usize,
    pub(crate) replacement: Option<String>,
    /// A finding carries the kind of fix of the rule, so that a reader asks the finding and not the registry of rules.
    pub(crate) fix: FixKind,
}

impl Finding {
    /// Creates a finding with explicit `severity` and empty span metadata.
    pub(crate) fn new(
        line: usize,
        rule: &'static str,
        message: impl Into<Cow<'static, str>>,
        severity: Severity,
        column: usize,
    ) -> Self {
        Self { line, rule, message: message.into(), severity, column, length: 0, replacement: None, fix: FixKind::None }
    }
}

impl Finding {
    /// Reports whether `--fix` handles this finding as a safe layout finding.
    pub(crate) fn is_layout(&self) -> bool {
        self.fix == FixKind::Layout
    }
}

/// Applies a configured per-rule severity override to `finding`.
pub(crate) fn with_severity(mut finding: Finding, overrides: &BTreeMap<String, Severity>) -> Finding {
    if let Some(&level) = overrides.get(finding.rule) {
        finding.severity = level;
    }
    finding
}

/// This struct holds a finding with the path of its file.
/// The findings of one file share its path.
/// The order is the source order: path, line, column, and rule ID, and then the rest of the finding.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct PathFinding {
    pub(crate) path: Arc<str>,
    pub(crate) finding: Finding,
}

impl PathFinding {
    pub(crate) fn new(path: Arc<str>, finding: Finding) -> Self {
        Self { path, finding }
    }
}

impl Ord for PathFinding {
    fn cmp(&self, other: &Self) -> Ordering {
        let (a, b) = (&self.finding, &other.finding);
        self.path
            .cmp(&other.path)
            .then_with(|| a.line.cmp(&b.line))
            .then_with(|| a.column.cmp(&b.column))
            .then_with(|| a.rule.cmp(b.rule))
            .then_with(|| a.cmp(b))
    }
}

impl PartialOrd for PathFinding {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
