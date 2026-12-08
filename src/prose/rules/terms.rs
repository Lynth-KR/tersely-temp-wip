// SPDX-License-Identifier: MIT
//! The rule `Terms`, which the `[terms]` of the configuration define.
//! A project names the words that it replaces by a term, and the rule reports each of them.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};

use fancy_regex::Regex;

use crate::error::Result;

use super::engine::build;

/// Maps the lowercase form of each other name in `terms` to its term.
/// When two terms list the same name, the first term in the order of the map wins.
pub(crate) fn alias_map(terms: &BTreeMap<String, Vec<String>>) -> HashMap<String, String> {
    let mut aliases = HashMap::new();
    for (term, others) in terms {
        for other in others {
            aliases.entry(other.to_lowercase()).or_insert_with(|| term.clone());
        }
    }
    aliases
}

/// The rule `Terms`, compiled for one `[terms]` table.
pub(super) struct TermsRule {
    regex: Regex,
    /// The lowercase form of each other name, mapped to its term.
    /// When two terms list the same name, the first term in the order of the table wins.
    terms: HashMap<String, String>,
}

/// The message of the rule: the term, and then the word that the text holds.
const MESSAGE: &str = "Use the term of the project, '%s', in place of '%s'.";

/// One finding of the rule `Terms`.
pub(super) struct TermMatch {
    pub(super) range: (usize, usize),
    pub(super) message: String,
    /// The term, with the capital of the word that it replaces.
    pub(super) replacement: String,
}

impl TermsRule {
    /// Compiles the rule for `terms`, which maps each term to the names that the project replaces by it.
    ///
    /// The rule has one expression for all names, longest first, in which each name is a whole word and the case does
    /// not matter.
    /// An empty name is no name.
    pub(super) fn new(terms: &BTreeMap<String, Vec<String>>) -> Result<Option<Self>> {
        let mut by_name: HashMap<String, String> = HashMap::new();
        let mut names: Vec<&str> = Vec::new();
        for (term, others) in terms {
            for other in others.iter().filter(|other| !other.is_empty()) {
                if let Entry::Vacant(slot) = by_name.entry(other.to_lowercase()) {
                    slot.insert(term.clone());
                    names.push(other);
                }
            }
        }
        if names.is_empty() {
            return Ok(None);
        }
        names.sort_by_key(|name| std::cmp::Reverse(name.len()));
        let alternatives: Vec<String> =
            names.iter().map(|name| format!(r"\b{}\b", fancy_regex::escape(name))).collect();
        let regex = build(&format!("(?:{})", alternatives.join("|")), true, false, true)?;
        Ok(Some(Self { regex, terms: by_name }))
    }

    /// Returns the names of `text` that a term replaces.
    ///
    /// A word that is the term itself, with its case, is no finding.
    pub(super) fn find(&self, text: &str) -> Vec<TermMatch> {
        let mut found = Vec::new();
        for matched in self.regex.find_iter(text).flatten() {
            let Some(term) = self.terms.get(&matched.as_str().to_lowercase()) else {
                continue;
            };
            if matched.as_str() == term {
                continue;
            }
            let message = MESSAGE.replacen("%s", term, 1).replacen("%s", matched.as_str(), 1);
            let replacement = if matched.as_str().chars().next().is_some_and(char::is_uppercase) {
                let mut chars = term.chars();
                chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
            } else {
                term.clone()
            };
            found.push(TermMatch { range: (matched.start(), matched.end()), message, replacement });
        }
        found
    }
}
