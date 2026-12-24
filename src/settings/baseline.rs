// SPDX-License-Identifier: MIT
//! The suppressions file records existing error counts per file and rule.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::outcome::diagnostic::{Finding, PathFinding, Severity};
use crate::outcome::error::{Error, Result};
use crate::rules::is_suppressible;

pub(crate) const DEFAULT_FILE: &str = "tersely-suppressions.json";

/// This table maps relative file paths to recorded error counts per rule.
pub(crate) type Table = BTreeMap<String, BTreeMap<String, usize>>;

#[derive(Serialize, Deserialize)]
struct Entry {
    count: usize,
}

fn positive_counts(rules: impl IntoIterator<Item = (String, usize)>) -> BTreeMap<String, usize> {
    rules.into_iter().filter(|&(_, count)| count > 0).collect()
}

/// Reads the suppressions file from `path`, or returns an empty table when absent.
pub(crate) fn load(path: &Path) -> Result<Table> {
    if !path.is_file() {
        return Ok(Table::new());
    }
    let raw = fs::read_to_string(path).map_err(|err| Error::path_io(path, err))?;
    let saved: BTreeMap<String, BTreeMap<String, Entry>> = serde_json::from_str(&raw).map_err(|err| {
        if err.classify() == serde_json::error::Category::Data {
            Error::baseline(format!(
                "{} must map each path to rules, such as {{\"a.py\": {{\"modals\": {{\"count\": 2}}}}}}",
                path.display()
            ))
        } else {
            Error::baseline(format!("{} is not valid JSON: {err}", path.display()))
        }
    })?;
    Ok(saved
        .into_iter()
        .map(|(key, rules)| (key, positive_counts(rules.into_iter().map(|(rule, entry)| (rule, entry.count)))))
        .filter(|(_, rules)| !rules.is_empty())
        .collect())
}

/// Writes `table` to `path` in deterministic key order while dropping zero entries.
pub(crate) fn save(path: &Path, table: &Table) -> Result<()> {
    let data: BTreeMap<&String, BTreeMap<String, Entry>> = table
        .iter()
        .map(|(key, rules)| (key, positive_counts(rules.iter().map(|(rule, &count)| (rule.clone(), count)))))
        .filter(|(_, rules)| !rules.is_empty())
        .map(|(key, rules)| (key, rules.into_iter().map(|(rule, count)| (rule, Entry { count })).collect()))
        .collect();
    let mut json = serde_json::to_string_pretty(&data)
        .map_err(|err| Error::baseline(format!("failed to encode {}: {err}", path.display())))?;
    json.push('\n');
    fs::write(path, json).map_err(|err| Error::path_io(path, err))
}

/// Reports whether the suppressions file can record `finding`.
fn is_recordable(finding: &Finding) -> bool {
    finding.severity == Severity::Error && is_suppressible(finding.rule_id)
}

/// Tallies the findings that the suppressions file can record by file path and rule ID.
fn error_counts(findings: &[PathFinding]) -> Table {
    let mut table = Table::new();
    for PathFinding { path, finding } in findings {
        if is_recordable(finding) {
            *table.entry(path.to_string()).or_default().entry(finding.rule_id.to_string()).or_insert(0) += 1;
        }
    }
    table
}

/// Returns `table` updated with `current_counts` for `checked` files, optionally scoped to `rules`.
/// The record of a rule that `runs_rule` rejects stays, because no result says how many errors of it remain.
fn record(
    table: &Table,
    current_counts: &Table,
    checked: &HashSet<String>,
    rules: Option<&HashSet<String>>,
    runs_rule: impl Fn(&str) -> bool,
) -> Table {
    let mut updated = table.clone();
    for key in checked {
        let entry = updated.entry(key.clone()).or_default();
        if rules.is_none() {
            entry.retain(|rule, _| !runs_rule(rule));
        }
        if let Some(current_rules) = current_counts.get(key) {
            for (rule, &count) in current_rules {
                if rules.is_none_or(|wanted| wanted.contains(rule)) {
                    entry.insert(rule.clone(), count);
                }
            }
        }
        if let Some(wanted) = rules {
            for rule in wanted.iter().filter(|rule| runs_rule(rule)) {
                if !current_counts.get(key).is_some_and(|current_rules| current_rules.contains_key(rule)) {
                    entry.remove(rule);
                }
            }
        }
    }
    updated
}

/// Lowers recorded counts for `checked` files to `current_counts` and removes `is_unread` files.
/// The record of a rule that `runs_rule` rejects stays in a file that remains.
fn prune<F: FnMut(&str) -> bool>(
    table: &Table,
    current_counts: &Table,
    checked: &HashSet<String>,
    runs_rule: impl Fn(&str) -> bool,
    mut is_unread: F,
) -> Table {
    let mut pruned = Table::new();
    for (key, entry) in table {
        if checked.contains(key) || !is_unread(key) {
            pruned.insert(key.clone(), entry.clone());
        }
    }
    for (key, entry) in &mut pruned {
        if checked.contains(key) {
            for (rule, count) in entry.iter_mut().filter(|(rule, _)| runs_rule(rule)) {
                let current_count = current_counts.get(key).and_then(|rules| rules.get(rule)).copied().unwrap_or(0);
                *count = (*count).min(current_count);
            }
        }
    }
    pruned
}

/// This struct is a record that contains more errors of a rule in a file than remain.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct StaleEntry {
    pub(crate) path: String,
    pub(crate) rule: String,
    pub(crate) recorded_count: usize,
    pub(crate) current_count: usize,
}

/// These options control the synchronization of the suppressions file against the current lint run.
pub(crate) struct SyncOptions<'a> {
    pub(crate) location: &'a Path,
    pub(crate) suppress_all: bool,
    pub(crate) suppress_rules: &'a HashSet<String>,
    pub(crate) prune: bool,
    /// This accepts each rule that the check ran.
    /// In a file that remains, the records of the other rules neither change nor become stale.
    pub(crate) runs_rule: &'a dyn Fn(&str) -> bool,
}

/// This struct contains the outcome of synchronizing the suppressions file and filtering error findings.
pub(crate) struct SyncOutcome {
    pub(crate) findings: Vec<PathFinding>,
    pub(crate) unpruned: Vec<StaleEntry>,
    pub(crate) recorded_files: Option<usize>,
}

/// Synchronizes the suppressions file and removes from `findings` the findings that the suppressions file records.
pub(crate) fn sync<F: FnMut(&str) -> bool>(
    mut findings: Vec<PathFinding>,
    checked: &[String],
    options: &SyncOptions<'_>,
    is_unread: F,
) -> Result<SyncOutcome> {
    let mut table = load(options.location)?;
    let is_recording = options.suppress_all || !options.suppress_rules.is_empty();
    if table.is_empty() && !is_recording && !options.prune {
        return Ok(SyncOutcome { findings, unpruned: Vec::new(), recorded_files: None });
    }
    let checked_set: HashSet<String> = checked.iter().cloned().collect();
    let current_counts = error_counts(&findings);
    let mut recorded_files = None;
    if is_recording {
        let filter = if options.suppress_all { None } else { Some(options.suppress_rules) };
        table = record(&table, &current_counts, &checked_set, filter, options.runs_rule);
        save(options.location, &table)?;
        recorded_files = Some(checked_set.len());
    }
    if options.prune {
        table = prune(&table, &current_counts, &checked_set, options.runs_rule, is_unread);
        save(options.location, &table)?;
    }
    if table.is_empty() {
        return Ok(SyncOutcome { findings, unpruned: Vec::new(), recorded_files });
    }
    let unpruned = apply(&mut findings, &table, &current_counts, &checked_set, options.runs_rule);
    Ok(SyncOutcome { findings, unpruned, recorded_files })
}

/// Reports whether `finding` stays.
/// A finding that the file cannot record stays.
/// Any other finding stays only if its rule has more errors now than recorded.
fn is_unsuppressed(
    finding: &Finding,
    current_counts: Option<&BTreeMap<String, usize>>,
    recorded_counts: Option<&BTreeMap<String, usize>>,
) -> bool {
    let count = |counts: Option<&BTreeMap<String, usize>>| counts.and_then(|map| map.get(finding.rule_id)).copied();
    !is_recordable(finding) || count(current_counts).unwrap_or(0) > count(recorded_counts).unwrap_or(0)
}

/// Filters out the errors that the recorded counts of `table` cover, given `current_counts`.
/// It returns the stale entries of the `checked` files for the rules that `runs_rule` accepts.
fn apply(
    findings: &mut Vec<PathFinding>,
    table: &Table,
    current_counts: &Table,
    checked: &HashSet<String>,
    runs_rule: impl Fn(&str) -> bool,
) -> Vec<StaleEntry> {
    findings.retain(|PathFinding { path, finding }| {
        is_unsuppressed(finding, current_counts.get(&**path), table.get(&**path))
    });
    let mut stale_entries = Vec::new();
    for (key, recorded_rules) in table {
        if !checked.contains(key) {
            continue;
        }
        for (rule, &recorded_count) in recorded_rules.iter().filter(|(rule, _)| runs_rule(rule)) {
            let current_count =
                current_counts.get(key).and_then(|current_rules| current_rules.get(rule)).copied().unwrap_or(0);
            if recorded_count > current_count {
                stale_entries.push(StaleEntry { path: key.clone(), rule: rule.clone(), recorded_count, current_count });
            }
        }
    }
    stale_entries
}

/// Filters out the errors of one file that its `recorded_counts` cover.
pub(crate) fn apply_file(findings: &mut Vec<Finding>, recorded_counts: Option<&BTreeMap<String, usize>>) {
    let Some(recorded_counts) = recorded_counts else {
        return;
    };
    let mut current_counts: BTreeMap<String, usize> = BTreeMap::new();
    for finding in findings.iter().filter(|finding| is_recordable(finding)) {
        // `entry` allocates a `String` key for each finding, also for a rule that the map contains already.
        if let Some(count) = current_counts.get_mut(finding.rule_id) {
            *count += 1;
        } else {
            current_counts.insert(finding.rule_id.to_string(), 1);
        }
    }
    findings.retain(|finding| is_unsuppressed(finding, Some(&current_counts), Some(recorded_counts)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::test_finding;

    #[test]
    fn load_and_save_roundtrip_and_reject_invalid_json() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(DEFAULT_FILE);
        assert_eq!(load(&path)?, Table::new());

        let mut table = Table::new();
        table.insert("b.py".to_string(), BTreeMap::from([("modals".to_string(), 2), ("ascii".to_string(), 0)]));
        table.insert("a.py".to_string(), BTreeMap::from([("semicolon".to_string(), 0)]));
        save(&path, &table)?;

        let text = fs::read_to_string(&path)?;
        assert_eq!(text, "{\n  \"b.py\": {\n    \"modals\": {\n      \"count\": 2\n    }\n  }\n}\n");
        let reloaded = load(&path)?;
        assert_eq!(reloaded, BTreeMap::from([("b.py".to_string(), BTreeMap::from([("modals".to_string(), 2)]))]));

        fs::write(&path, "{\"a.py\": {\"modals\": {\"count\": true}}}")?;
        assert!(matches!(load(&path), Err(Error::Baseline(ref message)) if message.contains("must map each path")));

        fs::write(&path, "{\"a.py\": ")?;
        assert!(matches!(load(&path), Err(Error::Baseline(ref message)) if message.contains("is not valid JSON")));

        fs::write(&path, "{\"a.py\": {\"modals\": {\"count\": 0}}}")?;
        assert_eq!(load(&path)?, Table::new());

        fs::write(&path, "{\"a.py\": {\"modals\": {\"count\": -1}}}")?;
        assert!(matches!(load(&path), Err(Error::Baseline(_))));
        Ok(())
    }

    #[test]
    fn record_prune_and_apply_match_baseline_semantics() {
        let findings = vec![
            PathFinding::new("a.py".into(), test_finding(1, "modals", "m1", 1)),
            PathFinding::new("a.py".into(), test_finding(2, "modals", "m2", 1)),
            PathFinding::new("a.py".into(), test_finding(3, "fragment", "f1", 1)),
            PathFinding::new("b.py".into(), test_finding(1, "semicolon", "s1", 1)),
        ];
        let checked = HashSet::from(["a.py".to_string()]);
        let empty = Table::new();
        let recorded = record(&empty, &error_counts(&findings), &checked, None, |_| true);
        assert_eq!(recorded["a.py"]["modals"], 2);
        assert!(!recorded["a.py"].contains_key("fragment"));
        assert!(!recorded.contains_key("b.py"));

        let mut remaining = findings.clone();
        let stale_entries = apply(&mut remaining, &recorded, &error_counts(&findings), &checked, |_| true);
        assert_eq!(remaining.len(), 2);
        assert_eq!(stale_entries, Vec::new());

        let one_less = vec![
            PathFinding::new("a.py".into(), test_finding(1, "modals", "m1", 1)),
            PathFinding::new("a.py".into(), test_finding(3, "fragment", "f1", 1)),
        ];
        let mut remaining_after_fix = one_less.clone();
        let stale_after_fix = apply(&mut remaining_after_fix, &recorded, &error_counts(&one_less), &checked, |_| true);
        assert_eq!(remaining_after_fix.len(), 1);
        assert_eq!(
            stale_after_fix,
            vec![StaleEntry {
                path: "a.py".to_string(),
                rule: "modals".to_string(),
                recorded_count: 2,
                current_count: 1
            }]
        );

        let mut with_deleted = recorded.clone();
        with_deleted.insert("gone.py".to_string(), BTreeMap::from([("modals".to_string(), 1)]));
        let pruned = prune(&with_deleted, &error_counts(&one_less), &checked, |_| true, |path| path == "gone.py");
        assert_eq!(pruned["a.py"]["modals"], 1);
        assert!(!pruned.contains_key("gone.py"));
    }

    #[test]
    fn apply_file_drops_the_errors_that_the_recorded_counts_cover() {
        let mut findings = vec![
            test_finding(1, "modals", "m1", 1),
            test_finding(2, "modals", "m2", 1),
            test_finding(3, "fragment", "f1", 1),
        ];
        let recorded = BTreeMap::from([("modals".to_string(), 2)]);
        apply_file(&mut findings, Some(&recorded));
        assert_eq!(findings.iter().map(|finding| finding.rule_id).collect::<Vec<_>>(), ["fragment"]);

        let mut more = vec![test_finding(1, "modals", "m1", 1), test_finding(2, "modals", "m2", 1)];
        apply_file(&mut more, Some(&BTreeMap::from([("modals".to_string(), 1)])));
        assert_eq!(more.len(), 2);
        apply_file(&mut more, None);
        assert_eq!(more.len(), 2);
    }

    #[test]
    fn sync_records_prunes_and_applies_without_mutating_when_read_only()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let location = dir.path().join(DEFAULT_FILE);
        let checked = vec!["a.py".to_string()];
        let empty_rules = HashSet::new();
        let initial = vec![
            PathFinding::new("a.py".into(), test_finding(1, "modals", "m1", 1)),
            PathFinding::new("a.py".into(), test_finding(2, "modals", "m2", 1)),
            PathFinding::new("a.py".into(), test_finding(3, "fragment", "f1", 1)),
        ];

        let read_only = SyncOptions {
            location: &location,
            suppress_all: false,
            suppress_rules: &empty_rules,
            prune: false,
            runs_rule: &|_| true,
        };
        let outcome = sync(initial.clone(), &checked, &read_only, |_| false)?;
        assert_eq!(outcome.findings.len(), 3);
        assert_eq!(outcome.unpruned, Vec::new());
        assert_eq!(outcome.recorded_files, None);
        assert!(!location.exists());

        let record_options = SyncOptions {
            location: &location,
            suppress_all: true,
            suppress_rules: &empty_rules,
            prune: false,
            runs_rule: &|_| true,
        };
        let recorded = sync(initial, &checked, &record_options, |_| false)?;
        assert_eq!(recorded.recorded_files, Some(1));
        assert_eq!(recorded.findings.len(), 1);
        assert_eq!(recorded.findings[0].finding.rule_id, "fragment");
        assert!(location.is_file());

        let reduced = vec![
            PathFinding::new("a.py".into(), test_finding(1, "modals", "m1", 1)),
            PathFinding::new("a.py".into(), test_finding(3, "fragment", "f1", 1)),
        ];
        let unpruned = sync(reduced.clone(), &checked, &read_only, |_| false)?;
        assert_eq!(
            unpruned.unpruned,
            vec![StaleEntry {
                path: "a.py".to_string(),
                rule: "modals".to_string(),
                recorded_count: 2,
                current_count: 1
            }]
        );

        let prune_options = SyncOptions {
            location: &location,
            suppress_all: false,
            suppress_rules: &empty_rules,
            prune: true,
            runs_rule: &|_| true,
        };
        let pruned = sync(reduced, &checked, &prune_options, |_| false)?;
        assert_eq!(pruned.unpruned, Vec::new());
        assert_eq!(pruned.findings.len(), 1);
        assert_eq!(load(&location)?["a.py"]["modals"], 1);
        Ok(())
    }
}
