// SPDX-License-Identifier: MIT
//! This module defines a finding and its severity, and the scope, the kind of fix and the documentation of a rule.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::sync::Arc;

use clap::ValueEnum;
use serde::{Deserialize, Serialize};

use crate::text::position::{CharColumn, CharCount, LineNumber};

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
}

/// Each variant names the texts that a rule checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RuleScope {
    /// The rule checks the prose of comments and of documents, such as Markdown files.
    Prose,
    /// The rule checks comments and never documents.
    CommentsOnly,
    /// The rule reports a fault of a directive of Tersely or a file that Tersely cannot read.
    /// The check of a text never runs it.
    Meta,
}

/// This enum names the kind of automated edit that fixes findings of a rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum FixKind {
    None,
    /// `--fix` applies the edit of the finding, which changes only blanks.
    Safe,
    /// `--fix --unsafe-fixes` applies the edit of the finding, which changes the text.
    Unsafe,
}

/// This type contains the lines of one section of the page of a rule, in Markdown.
pub(crate) type SectionLines = &'static [&'static str];

/// This struct explains a rule on its page.
/// A rule that reports under the name of another rule leaves a section empty if the other rule already covers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Explanation {
    /// This section says which text the rule reports, and which similar text it does not report.
    pub(crate) coverage: SectionLines,
    /// This section says why the rule reports the text.
    pub(crate) reason: SectionLines,
    /// This section says how an author resolves a finding.
    pub(crate) resolution: SectionLines,
}

/// This struct contains the explanation and the examples of a built-in rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RuleDoc {
    pub(crate) explanation: Explanation,
    /// The examples are the text of a file with this name, whose extension determines their language.
    pub(crate) file_name: &'static str,
    pub(crate) bad_example: String,
    pub(crate) good_example: String,
}

/// This struct is a single finding that a built-in rule or a rule of prose reports.
/// The order of the fields is the order of the findings, so sorting and tie-breaks stay deterministic.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Finding {
    pub(crate) line: LineNumber,
    pub(crate) rule_id: &'static str,
    pub(crate) message: Cow<'static, str>,
    pub(crate) severity: Severity,
    pub(crate) column: CharColumn,
    /// This is the count of the characters that the finding covers, from `column` on its line.
    pub(crate) length: CharCount,
    pub(crate) replacement: Option<String>,
    /// This is the kind of the edit that the rule offers for this finding, or `FixKind::None` if it offers no edit.
    /// Two findings of one rule can differ, because a fix can depend on the source text.
    /// `--fix` can still skip an edit that a rule offers, such as the deletion of an empty docstring.
    pub(crate) fix: FixKind,
}

impl Finding {
    /// Creates a finding with explicit `severity`.
    /// The finding covers no character and offers no replacement.
    pub(crate) fn new(
        line: LineNumber,
        rule_id: &'static str,
        message: impl Into<Cow<'static, str>>,
        severity: Severity,
        column: CharColumn,
    ) -> Self {
        Self {
            line,
            rule_id,
            message: message.into(),
            severity,
            column,
            length: CharCount::default(),
            replacement: None,
            fix: FixKind::None,
        }
    }
}

/// Returns `finding` with the severity of its rule in `severity_by_rule`, or unchanged when the map lacks the rule.
pub(crate) fn assign_severity(mut finding: Finding, severity_by_rule: &BTreeMap<String, Severity>) -> Finding {
    if let Some(&severity) = severity_by_rule.get(finding.rule_id) {
        finding.severity = severity;
    }
    finding
}

/// This struct pairs a finding with the path of its file.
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
            .then_with(|| a.rule_id.cmp(b.rule_id))
            .then_with(|| a.cmp(b))
    }
}

impl PartialOrd for PathFinding {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

pub(crate) const FILE_ADDED_MESSAGE: &str = "the change adds the file";
pub(crate) const FILE_DELETED_MESSAGE: &str = "the change deletes the file";

/// This is one finding that a check against `HEAD` reports at a line of a file.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ChangeFinding {
    pub(crate) path: String,
    pub(crate) line: LineNumber,
    pub(crate) message: Cow<'static, str>,
}

impl ChangeFinding {
    pub(crate) fn new(path: impl Into<String>, line: LineNumber, message: impl Into<Cow<'static, str>>) -> Self {
        Self { path: path.into(), line, message: message.into() }
    }

    pub(crate) fn untracked(path: impl Into<String>) -> Self {
        Self::new(path, LineNumber::FIRST, FILE_ADDED_MESSAGE)
    }
}
