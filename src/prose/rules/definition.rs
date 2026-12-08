// SPDX-License-Identifier: MIT
//! This module reads the TOML files of the rules, which the binary embeds.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::diagnostic::Severity;
use crate::error::{Error, Result};
use crate::prose::Scope;

/// The TOML files of the rules, with the name of each rule.
///
/// A rule reports under the name of its file, unless its `reports_as` names another rule of the list.
pub(super) const FILES: &[(&str, &str)] = &[
    ("Ambiguity", include_str!("files/Ambiguity.toml")),
    ("Anthropomorphism", include_str!("files/Anthropomorphism.toml")),
    ("Assistant", include_str!("files/Assistant.toml")),
    ("Ceremony", include_str!("files/Ceremony.toml")),
    ("CodeName", include_str!("files/CodeName.toml")),
    ("Contractions", include_str!("files/Contractions.toml")),
    ("EmDash", include_str!("files/EmDash.toml")),
    ("EmptyQualifiers", include_str!("files/EmptyQualifiers.toml")),
    ("Headers", include_str!("files/Headers.toml")),
    ("Hedging", include_str!("files/Hedging.toml")),
    ("Metaphor", include_str!("files/Metaphor.toml")),
    ("NeedsRationale", include_str!("files/NeedsRationale.toml")),
    ("NegativeParallelism", include_str!("files/NegativeParallelism.toml")),
    ("Overused", include_str!("files/Overused.toml")),
    ("PassiveGet", include_str!("files/PassiveGet.toml")),
    ("PassiveVoice", include_str!("files/PassiveVoice.toml")),
    ("PhrasalVerbs", include_str!("files/PhrasalVerbs.toml")),
    ("RestatesCode", include_str!("files/RestatesCode.toml")),
    ("SelfPraise", include_str!("files/SelfPraise.toml")),
    ("Transitions", include_str!("files/Transitions.toml")),
    ("Tricolon", include_str!("files/Tricolon.toml")),
    ("VagueReasons", include_str!("files/VagueReasons.toml")),
    ("Vocabulary", include_str!("files/Vocabulary.toml")),
];

/// The way that a rule reads the text of a unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Kind {
    /// Each token is a regular expression, and each match of a token is a finding.
    Existence,
    /// Each token is a regular expression whose named groups must belong to a word class, and the rule reads one
    /// sentence at a time.
    Pattern,
}

/// The units that a rule reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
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
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Examples {
    pub(crate) positive: Vec<String>,
    pub(crate) negative: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Raw {
    pub(super) kind: Kind,
    pub(super) reports_as: Option<String>,
    pub(super) description: String,
    pub(super) message: String,
    pub(super) level: Severity,
    pub(super) scope: Option<Reads>,
    #[serde(default)]
    pub(super) ignore_case: bool,
    /// Whether the classes of the tokens read ASCII only.
    #[serde(default)]
    pub(super) ascii: bool,
    pub(super) tokens: Vec<String>,
    #[serde(default)]
    pub(super) exceptions: Vec<String>,
    /// The word class of each named group of the tokens of a `pattern` rule.
    #[serde(default)]
    pub(super) classes: BTreeMap<String, String>,
    pub(super) examples: Examples,
}

/// One rule as its file states it.
#[derive(Debug)]
pub(crate) struct Definition {
    /// The name of the file of the rule.
    pub(crate) name: &'static str,
    /// The name that the findings of the rule show.
    pub(crate) reports_as: &'static str,
    pub(crate) description: String,
    /// The lines of the comment at the head of the file, which explain the rule.
    pub(crate) notes: Vec<String>,
    pub(crate) severity: Severity,
    pub(crate) examples: Examples,
    pub(super) raw: Raw,
}

/// Reads the file of the rule `name`.
pub(super) fn parse(name: &'static str, file: &str) -> Result<Definition> {
    let raw: Raw = toml::from_str(file).map_err(|err| Error::config(format!("the rule {name}: {err}")))?;
    let reports_as = match &raw.reports_as {
        None => name,
        Some(other) => FILES
            .iter()
            .map(|(known, _)| *known)
            .find(|known| known == other)
            .ok_or_else(|| Error::config(format!("the rule {name} reports as {other}, which is no rule")))?,
    };
    let notes = file
        .lines()
        .take_while(|line| line.starts_with('#'))
        .filter_map(|line| line.strip_prefix("# "))
        .filter(|line| !line.starts_with("SPDX-"))
        .map(str::to_string)
        .collect();
    let description = raw.description.clone();
    let (severity, examples) = (raw.level, raw.examples.clone());
    Ok(Definition { name, reports_as, description, notes, severity, examples, raw })
}

/// Reads the embedded files of the rules.
pub(super) fn read_all() -> Result<Vec<Definition>> {
    FILES.iter().map(|(name, file)| parse(name, file)).collect()
}
