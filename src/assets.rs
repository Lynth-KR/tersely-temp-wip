// SPDX-License-Identifier: MIT
//! Embedded Vale rules, positive/negative rule cases, and AI template assets.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use regex::Regex;

use crate::diagnostic::Severity;

include!(concat!(env!("OUT_DIR"), "/embedded_vale_rules.rs"));
include!(concat!(env!("OUT_DIR"), "/embedded_cases.rs"));
include!(concat!(env!("OUT_DIR"), "/embedded_ai.rs"));

/// Rule name for project terminology replacements.
pub(crate) const TERMS: &str = "Terms";

/// Rule name for a name of code outside backticks.
pub(crate) const CODE_NAME: &str = "CodeName";

/// Vale rule descriptions.
pub(crate) const VALE_DESCRIPTIONS: &[(&str, &str)] = &[
    ("Ambiguity", "An ambiguous shorthand, such as and/or, etc. or e.g."),
    ("Anthropomorphism", "Code with intentions, such as wants to."),
    ("Assistant", "Chat-assistant voice."),
    ("Ceremony", "A frame before the point, such as Note that."),
    ("CodeName", "A name of code outside backticks."),
    ("Contractions", "A contraction."),
    ("EmDash", "The em dash."),
    ("EmptyQualifiers", "An adjective that narrows nothing."),
    ("Headers", "A heading of a template."),
    ("Hedging", "A hedge, such as arguably."),
    ("Metaphor", "An analogy in place of a mechanism."),
    ("NeedsRationale", "The fixed line above code whose reason no comment gives."),
    ("NegativeParallelism", "The pattern It is not just X, it is Y."),
    ("Overused", "A word that generated text overuses."),
    ("PassiveVoice", "A be-verb followed by a past participle."),
    ("PhrasalVerbs", "An idiomatic phrasal verb."),
    ("RestatesCode", "A comment that repeats the code."),
    ("SelfPraise", "A comment that rates the code."),
    ("Transitions", "A stock connective, such as Moreover."),
    ("Terms", "A name that the project replaces with its own term."),
    ("Tricolon", "Three adverbs or three comparatives in a row."),
    ("VagueReasons", "A reason without the reason."),
    ("Vocabulary", "A phrase that marks generated text."),
];

/// Vale rule names mapped to a single Tersely rule ID.
pub(crate) fn vale_alias(rule: &str) -> Option<&'static str> {
    match rule {
        "PassiveGet" => Some("PassiveVoice"),
        _ => None,
    }
}

/// Returns the map of active Vale rule IDs to their short descriptions.
pub(crate) static VALE_RULES: LazyLock<BTreeMap<String, String>> = LazyLock::new(|| {
    let mut map = BTreeMap::new();
    for (filename, _) in VALE_RULE_FILES {
        let stem = filename.strip_suffix(".yml").unwrap_or(filename);
        if vale_alias(stem).is_none() {
            let desc =
                VALE_DESCRIPTIONS.iter().find(|(k, _)| *k == stem).map_or("A Vale rule of Tersely.", |(_, d)| *d);
            map.insert(stem.to_string(), desc.to_string());
        }
    }
    map.insert(
        TERMS.to_string(),
        VALE_DESCRIPTIONS.iter().find(|(k, _)| *k == TERMS).map_or("A Vale rule of Tersely.", |(_, d)| *d).to_string(),
    );
    map
});

/// The names of the Vale rules, which a Vale alert takes its rule from.
static VALE_IDS: LazyLock<BTreeSet<&'static str>> = LazyLock::new(|| {
    let stems = VALE_RULE_FILES.iter().map(|(filename, _)| filename.strip_suffix(".yml").unwrap_or(filename));
    stems.filter(|stem| vale_alias(stem).is_none()).chain([TERMS]).collect()
});

/// Returns the identifier of the Vale rule that `name` names, or `None` when Tersely has no such rule.
pub(crate) fn vale_rule_id(name: &str) -> Option<&'static str> {
    VALE_IDS.get(name).copied()
}

/// Reports whether `rule` names a Vale rule or `Terms`.
pub(crate) fn is_vale_rule(rule: &str) -> bool {
    VALE_RULES.contains_key(rule)
}

static LEVEL_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"(?m)^level:\s*(\w+)"));

/// Returns the default severity configured in the YAML definition of a Vale rule.
pub(crate) fn vale_default_severity(rule: &str) -> Option<Severity> {
    if rule == TERMS {
        return Some(Severity::Warning);
    }
    let filename = format!("{rule}.yml");
    let (_, content) = VALE_RULE_FILES.iter().find(|(name, _)| *name == filename)?;
    if let Some(caps) = LEVEL_RE.captures(content)
        && let Some(sev) = Severity::parse(&caps[1])
    {
        return Some(sev);
    }
    Some(Severity::Suggestion)
}

/// Parses the embedded `cases.json` fixture mapping Vale rules to positive and negative examples.
pub(crate) fn vale_cases() -> BTreeMap<String, BTreeMap<String, Vec<String>>> {
    serde_json::from_str(VALE_CASES_JSON).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn vale_cases_and_ai_files_load_embedded_assets() {
        assert_eq!(VALE_RULES.len(), VALE_DESCRIPTIONS.len());
        assert_eq!(vale_default_severity("Terms"), Some(Severity::Warning));
        assert!(vale_default_severity("UnknownRule").is_none());

        let cases = vale_cases();
        assert!(!cases.is_empty());
        assert!(cases["Ambiguity"].contains_key("positive"));
        assert!(cases["Ambiguity"].contains_key("negative"));
        assert!(AI_FILES.iter().any(|(path, _)| *path == "shared/principles.md"));
        assert!(AI_FILES.iter().any(|(path, _)| *path == "skills/tersely-review/SKILL.md"));
        assert!(AI_FILES.iter().any(|(path, _)| *path == "agents/comment-editor.md"));
    }

    fn vale_stems() -> BTreeSet<&'static str> {
        VALE_RULE_FILES.iter().map(|(name, _)| name.strip_suffix(".yml").unwrap_or(name)).collect()
    }

    #[test]
    fn the_vale_rules_are_the_rule_files_less_the_aliases_and_no_rule_has_two_implementations() {
        let stems = vale_stems();
        let aliased: BTreeSet<&str> = stems.iter().copied().filter(|stem| vale_alias(stem).is_some()).collect();
        assert!(aliased.contains("PassiveGet"), "{aliased:?}");
        let mut expected: BTreeSet<String> = stems.difference(&aliased).map(|stem| (*stem).to_string()).collect();
        for stem in &aliased {
            let target = vale_alias(stem).unwrap_or_default();
            assert!(stems.contains(target), "the alias {stem} names {target}, which has no rule file");
            assert!(!aliased.contains(target), "the alias {stem} names the alias {target}");
        }
        expected.insert(TERMS.to_string());
        let rules: BTreeSet<String> = VALE_RULES.keys().cloned().collect();
        assert_eq!(rules, expected);

        let described: BTreeSet<String> = VALE_DESCRIPTIONS.iter().map(|(name, _)| (*name).to_string()).collect();
        assert_eq!(described, rules);
    }

    #[test]
    fn each_message_names_what_is_wrong_with_the_text_and_not_its_writer() -> Result<(), regex::Error> {
        let message = Regex::new(r"(?m)^message: (.*)$")?;
        let writer = Regex::new(r"(?i)\bLLM\b|machine|generated|cadence")?;
        for (name, content) in VALE_RULE_FILES {
            if let Some(caps) = message.captures(content) {
                assert!(!writer.is_match(&caps[1]), "{name}: {}", &caps[1]);
            }
        }
        Ok(())
    }
}
