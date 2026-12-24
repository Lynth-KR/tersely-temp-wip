// SPDX-License-Identifier: MIT
//! The `[terms]` of the configuration define the rule `terms`.
//! A project names the words that it replaces by a term, and the rule reports each of them.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use fancy_regex::Regex;

use crate::outcome::diagnostic::Explanation;
use crate::outcome::error::Result;

use super::engine::{RegexOptions, SeekMode, build_regex};
use super::one_line;

/// A `TermsRule` is the rule `terms`, compiled for one `[terms]` table.
pub(super) struct TermsRule {
    regex: Regex,
    /// This map associates each alias with its preferred term.
    /// A key is the alias in lowercase, with one space between two words.
    /// When two terms list the same alias, the term that sorts first wins.
    term_by_alias: HashMap<String, String>,
    /// This map associates each term that has an alias with the expression that finds the term itself.
    /// The expression also finds the term with `s` or `es` after it, the regular plural of a noun.
    own_regex_by_term: HashMap<String, Regex>,
}

/// This is the description of the rule, which has no `Rule` because the configuration defines what it finds.
pub(crate) const TERMS_DESCRIPTION: &str = "A name that the project replaces with its own term.";

pub(crate) const TERMS_EXPLANATION: Explanation = Explanation {
    coverage: &[
        "The rule reports each name that `[terms]` of the configuration replaces with a term of the project.",
        "Without `[terms]`, the rule finds nothing.",
        "",
        "With this configuration, the rule reports `record` and `entry`, and the message names `row`:",
        "",
        "```toml",
        "[terms]",
        "row = [\"record\", \"entry\"]",
        "```",
        "",
        "The rule matches whole words and ignores their case.",
        "A line break can be between two words of a name.",
    ],
    reason: &["With one name for each thing, a reader does not search for a difference between two names."],
    resolution: &[
        "- Use the term of the project.",
        "- If the name means another thing at its place, retain it with a directive, such as `tersely-ignore[terms]: <what it means there>`.",
        "",
        "The fix is unsafe, because the name can mean another thing at its place.",
        "It changes no name that a line break or markup splits.",
    ],
};

/// The message of the rule contains the term, and then the word that the text contains.
const MESSAGE: &str = "Use the term of the project, '%s', in place of '%s'.";

/// Returns the pattern of the words of `name`, with any whitespace between two words, a line break included.
/// The pattern checks no sentence boundary, because a sentence ends only after a stop, and whitespace contains no stop.
fn words_pattern(name: &str) -> String {
    name.split_whitespace().map(fancy_regex::escape).collect::<Vec<_>>().join(r"\s+")
}

/// A `TermMatch` is one finding of the rule `terms`.
pub(super) struct TermMatch {
    pub(super) range: Range<usize>,
    pub(super) message: String,
    /// This is the term, with the capital of the word that it replaces.
    pub(super) replacement: String,
}

impl TermsRule {
    /// Compiles the rule for `terms`, which maps each term to the aliases that the project replaces by it.
    ///
    /// The rule matches all aliases as whole words with one case-insensitive expression, longest alias first.
    /// The rule ignores an alias that is empty or contains only whitespace.
    pub(super) fn new(terms: &BTreeMap<String, Vec<String>>) -> Result<Option<Self>> {
        let mut term_by_alias: HashMap<String, String> = HashMap::new();
        let mut unique_aliases: Vec<&str> = Vec::new();
        for (term, aliases) in terms {
            for alias in aliases.iter().filter(|alias| !alias.trim().is_empty()) {
                if let Entry::Vacant(slot) = term_by_alias.entry(one_line(alias).to_lowercase()) {
                    slot.insert(term.clone());
                    unique_aliases.push(alias);
                }
            }
        }
        if unique_aliases.is_empty() {
            return Ok(None);
        }
        unique_aliases.sort_by_key(|alias| std::cmp::Reverse(alias.len()));
        let alternatives: Vec<String> =
            unique_aliases.iter().map(|alias| format!(r"\b{}\b", words_pattern(alias))).collect();
        let options = RegexOptions { ignore_case: true, reads_ascii_only: false, seek: SeekMode::Enabled };
        let regex = build_regex(&format!("(?:{})", alternatives.join("|")), options)?;
        let mut own_regex_by_term = HashMap::new();
        for term in term_by_alias.values() {
            if !own_regex_by_term.contains_key(term) {
                let term_pattern = format!(r"\b{}(?:s|es)?\b", words_pattern(term));
                own_regex_by_term.insert(term.clone(), build_regex(&term_pattern, options)?);
            }
        }
        Ok(Some(Self { regex, term_by_alias, own_regex_by_term }))
    }

    /// Returns the aliases in `text` that a term replaces.
    ///
    /// A word that is the term itself, with its case, is not a finding.
    /// An alias that overlaps the term in the text is not a finding either.
    /// For example, `quote or list` overlaps `block quote` in `block quote or list`.
    /// There the text already writes the term.
    /// The plural of the term with `s` or `es` counts as the term too.
    /// An alias that contains the whole term is still a finding, such as `auto-fix` for the term `fix`.
    pub(super) fn find(&self, text: &str) -> Vec<TermMatch> {
        let mut matches = Vec::new();
        let mut term_ranges_by_term: HashMap<&str, Vec<Range<usize>>> = HashMap::new();
        for matched in self.regex.find_iter(text).flatten() {
            let alias = one_line(matched.as_str());
            let Some(term) = self.term_by_alias.get(&alias.to_lowercase()) else {
                continue;
            };
            if alias == *term {
                continue;
            }
            let term_ranges = term_ranges_by_term.entry(term.as_str()).or_insert_with(|| {
                self.own_regex_by_term.get(term).map_or_else(Vec::new, |own_regex| {
                    own_regex.find_iter(text).flatten().map(|matched| matched.start()..matched.end()).collect()
                })
            });
            let range = matched.start()..matched.end();
            if term_ranges.iter().any(|term_range| {
                term_range.start < range.end
                    && range.start < term_range.end
                    && !(range.start <= term_range.start && term_range.end <= range.end)
            }) {
                continue;
            }
            let message = MESSAGE.replacen("%s", term, 1).replacen("%s", &alias, 1);
            let replacement = if alias.chars().next().is_some_and(char::is_uppercase) {
                let mut chars = term.chars();
                chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
            } else {
                term.clone()
            };
            matches.push(TermMatch { range, message, replacement });
        }
        matches
    }
}
