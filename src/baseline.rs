// SPDX-License-Identifier: MIT
//! Bulk suppression table that records existing error counts per file and rule.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::diagnostic::{Finding, PathFinding, Severity};
use crate::error::{Error, Result};

/// Default file name for recorded bulk suppressions.
pub(crate) const DEFAULT_FILE: &str = "tersely-suppressions.json";

/// Mapping from relative file paths to recorded error counts per rule.
pub(crate) type Table = BTreeMap<String, BTreeMap<String, usize>>;

#[derive(Serialize, Deserialize)]
struct Entry {
    count: usize,
}

/// Keeps the rules of one file that record a positive count.
fn positive(rules: impl IntoIterator<Item = (String, usize)>) -> BTreeMap<String, usize> {
    rules.into_iter().filter(|&(_, count)| count > 0).collect()
}

/// Reads the suppressions table from `path`, or returns an empty table when absent.
pub(crate) fn load(path: &Path) -> Result<Table> {
    if !path.is_file() {
        return Ok(Table::new());
    }
    let raw = fs::read_to_string(path).map_err(|err| Error::path_io(path, err))?;
    let saved: BTreeMap<String, BTreeMap<String, Entry>> = serde_json::from_str(&raw).map_err(|err| {
        if err.classify() == serde_json::error::Category::Data {
            Error::baseline(format!(
                "{} must map each path to rules, such as {{\"a.py\": {{\"Modals\": {{\"count\": 2}}}}}}",
                path.display()
            ))
        } else {
            Error::baseline(format!("{} is not valid JSON: {err}", path.display()))
        }
    })?;
    Ok(saved
        .into_iter()
        .map(|(key, rules)| (key, positive(rules.into_iter().map(|(rule, entry)| (rule, entry.count)))))
        .filter(|(_, rules)| !rules.is_empty())
        .collect())
}

/// Writes `table` to `path` in deterministic key order while dropping zero entries.
pub(crate) fn save(path: &Path, table: &Table) -> Result<()> {
    let data: BTreeMap<&String, BTreeMap<String, Entry>> = table
        .iter()
        .map(|(key, rules)| (key, positive(rules.iter().map(|(rule, &count)| (rule.clone(), count)))))
        .filter(|(_, rules)| !rules.is_empty())
        .map(|(key, rules)| (key, rules.into_iter().map(|(rule, count)| (rule, Entry { count })).collect()))
        .collect();
    let mut json = serde_json::to_string_pretty(&data)
        .map_err(|err| Error::baseline(format!("failed to encode {}: {err}", path.display())))?;
    json.push('\n');
    fs::write(path, json).map_err(|err| Error::path_io(path, err))
}

/// Tallies current `Error` findings by file path and rule identifier.
fn counts(found: &[PathFinding]) -> Table {
    let mut table = Table::new();
    for PathFinding { path, finding } in found {
        if finding.severity == Severity::Error {
            *table.entry(path.to_string()).or_default().entry(finding.rule.to_string()).or_insert(0) += 1;
        }
    }
    table
}

/// Updates `table` with the error counts `now` for `checked` files, optionally scoped to `rules`.
fn record(table: &Table, now: &Table, checked: &HashSet<String>, rules: Option<&HashSet<String>>) -> Table {
    let mut new = table.clone();
    for key in checked {
        let entry = new.entry(key.clone()).or_default();
        if rules.is_none() {
            entry.clear();
        }
        if let Some(now_rules) = now.get(key) {
            for (rule, &count) in now_rules {
                if rules.is_none_or(|wanted| wanted.contains(rule)) {
                    entry.insert(rule.clone(), count);
                }
            }
        }
        if let Some(wanted) = rules {
            for rule in wanted {
                if !now.get(key).is_some_and(|m| m.contains_key(rule)) {
                    entry.remove(rule);
                }
            }
        }
    }
    new
}

/// Lowers recorded counts for `checked` files to the error counts `now` and drops `unread` files.
fn prune<F: FnMut(&str) -> bool>(table: &Table, now: &Table, checked: &HashSet<String>, mut unread: F) -> Table {
    let mut new = Table::new();
    for (key, entry) in table {
        if checked.contains(key) || !unread(key) {
            new.insert(key.clone(), entry.clone());
        }
    }
    for (key, entry) in &mut new {
        if checked.contains(key) {
            for (rule, count) in entry.iter_mut() {
                let current = now.get(key).and_then(|m| m.get(rule)).copied().unwrap_or(0);
                *count = (*count).min(current);
            }
        }
    }
    new
}

/// A record that holds more errors of a rule in a file than remain.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Stale {
    pub(crate) path: String,
    pub(crate) rule: String,
    pub(crate) recorded: usize,
    pub(crate) now: usize,
}

/// Options controlling baseline synchronization against the current lint run.
pub(crate) struct SyncOptions<'a> {
    pub(crate) location: &'a Path,
    pub(crate) suppress_all: bool,
    pub(crate) suppress_rules: &'a HashSet<String>,
    pub(crate) prune: bool,
}

/// Outcome of synchronizing the suppressions baseline and filtering error findings.
pub(crate) struct SyncOutcome {
    pub(crate) findings: Vec<PathFinding>,
    pub(crate) unpruned: Vec<Stale>,
    pub(crate) recorded_files: Option<usize>,
}

/// Synchronizes the baseline suppressions file and filters out recorded findings.
pub(crate) fn sync<F: FnMut(&str) -> bool>(
    mut found: Vec<PathFinding>,
    checked: &[String],
    options: &SyncOptions<'_>,
    unread: F,
) -> Result<SyncOutcome> {
    let mut table = load(options.location)?;
    let recording = options.suppress_all || !options.suppress_rules.is_empty();
    if table.is_empty() && !recording && !options.prune {
        return Ok(SyncOutcome { findings: found, unpruned: Vec::new(), recorded_files: None });
    }
    let checked_set: HashSet<String> = checked.iter().cloned().collect();
    let now = counts(&found);
    let mut recorded_files = None;
    if recording {
        let filter = if options.suppress_all { None } else { Some(options.suppress_rules) };
        table = record(&table, &now, &checked_set, filter);
        save(options.location, &table)?;
        recorded_files = Some(checked_set.len());
    }
    if options.prune {
        table = prune(&table, &now, &checked_set, unread);
        save(options.location, &table)?;
    }
    if table.is_empty() {
        return Ok(SyncOutcome { findings: found, unpruned: Vec::new(), recorded_files });
    }
    let unpruned = apply(&mut found, &table, &now, &checked_set);
    Ok(SyncOutcome { findings: found, unpruned, recorded_files })
}

/// Reports whether `finding` stays: only an error of a rule with more errors than recorded stays.
fn survives(
    finding: &Finding,
    now: Option<&BTreeMap<String, usize>>,
    recorded: Option<&BTreeMap<String, usize>>,
) -> bool {
    let count = |rules: Option<&BTreeMap<String, usize>>| rules.and_then(|rules| rules.get(finding.rule)).copied();
    finding.severity != Severity::Error || count(now).unwrap_or(0) > count(recorded).unwrap_or(0)
}

/// Filters out suppressed error counts and returns stale entries for `checked` files, given the counts `now`.
fn apply(found: &mut Vec<PathFinding>, table: &Table, now: &Table, checked: &HashSet<String>) -> Vec<Stale> {
    found.retain(|PathFinding { path, finding }| survives(finding, now.get(&**path), table.get(&**path)));
    let mut stale = Vec::new();
    for (key, rules) in table {
        if !checked.contains(key) {
            continue;
        }
        for (rule, &recorded) in rules {
            let current = now.get(key).and_then(|m| m.get(rule)).copied().unwrap_or(0);
            if recorded > current {
                stale.push(Stale { path: key.clone(), rule: rule.clone(), recorded, now: current });
            }
        }
    }
    stale
}

/// Filters out the errors of one file that its `recorded` counts cover.
pub(crate) fn apply_file(findings: &mut Vec<Finding>, recorded: Option<&BTreeMap<String, usize>>) {
    let Some(recorded) = recorded else {
        return;
    };
    let mut now: BTreeMap<String, usize> = BTreeMap::new();
    for finding in findings.iter().filter(|f| f.severity == Severity::Error) {
        if let Some(count) = now.get_mut(finding.rule) {
            *count += 1;
        } else {
            now.insert(finding.rule.to_string(), 1);
        }
    }
    findings.retain(|finding| survives(finding, Some(&now), Some(recorded)));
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
        table.insert("b.py".to_string(), BTreeMap::from([("Modals".to_string(), 2), ("Ascii".to_string(), 0)]));
        table.insert("a.py".to_string(), BTreeMap::from([("Semicolon".to_string(), 0)]));
        save(&path, &table)?;

        let text = fs::read_to_string(&path)?;
        assert_eq!(text, "{\n  \"b.py\": {\n    \"Modals\": {\n      \"count\": 2\n    }\n  }\n}\n");
        let reloaded = load(&path)?;
        assert_eq!(reloaded, BTreeMap::from([("b.py".to_string(), BTreeMap::from([("Modals".to_string(), 2)]))]));

        fs::write(&path, "{\"a.py\": {\"Modals\": {\"count\": true}}}")?;
        assert!(matches!(load(&path), Err(Error::Baseline(ref msg)) if msg.contains("must map each path")));

        fs::write(&path, "{\"a.py\": ")?;
        assert!(matches!(load(&path), Err(Error::Baseline(ref msg)) if msg.contains("is not valid JSON")));

        fs::write(&path, "{\"a.py\": {\"Modals\": {\"count\": 0}}}")?;
        assert_eq!(load(&path)?, Table::new());

        fs::write(&path, "{\"a.py\": {\"Modals\": {\"count\": -1}}}")?;
        assert!(matches!(load(&path), Err(Error::Baseline(_))));
        Ok(())
    }

    #[test]
    fn record_prune_and_apply_match_baseline_semantics() {
        let found = vec![
            PathFinding::new("a.py".into(), test_finding(1, "Modals", "m1", 1)),
            PathFinding::new("a.py".into(), test_finding(2, "Modals", "m2", 1)),
            PathFinding::new("a.py".into(), test_finding(3, "Fragment", "f1", 1)),
            PathFinding::new("b.py".into(), test_finding(1, "Semicolon", "s1", 1)),
        ];
        let checked = HashSet::from(["a.py".to_string()]);
        let empty = Table::new();
        let recorded = record(&empty, &counts(&found), &checked, None);
        assert_eq!(recorded["a.py"]["Modals"], 2);
        assert!(!recorded["a.py"].contains_key("Fragment"));
        assert!(!recorded.contains_key("b.py"));

        let mut kept = found.clone();
        let stale = apply(&mut kept, &recorded, &counts(&found), &checked);
        assert_eq!(kept.len(), 2);
        assert_eq!(stale, Vec::new());

        let one_less = vec![
            PathFinding::new("a.py".into(), test_finding(1, "Modals", "m1", 1)),
            PathFinding::new("a.py".into(), test_finding(3, "Fragment", "f1", 1)),
        ];
        let mut kept2 = one_less.clone();
        let stale2 = apply(&mut kept2, &recorded, &counts(&one_less), &checked);
        assert_eq!(kept2.len(), 1);
        assert_eq!(stale2, vec![Stale { path: "a.py".to_string(), rule: "Modals".to_string(), recorded: 2, now: 1 }]);

        let mut with_deleted = recorded.clone();
        with_deleted.insert("gone.py".to_string(), BTreeMap::from([("Modals".to_string(), 1)]));
        let pruned = prune(&with_deleted, &counts(&one_less), &checked, |p| p == "gone.py");
        assert_eq!(pruned["a.py"]["Modals"], 1);
        assert!(!pruned.contains_key("gone.py"));
    }

    #[test]
    fn apply_file_drops_the_errors_that_the_recorded_counts_cover() {
        let mut findings = vec![
            test_finding(1, "Modals", "m1", 1),
            test_finding(2, "Modals", "m2", 1),
            test_finding(3, "Fragment", "f1", 1),
        ];
        let recorded = BTreeMap::from([("Modals".to_string(), 2)]);
        apply_file(&mut findings, Some(&recorded));
        assert_eq!(findings.iter().map(|f| f.rule).collect::<Vec<_>>(), ["Fragment"]);

        let mut more = vec![test_finding(1, "Modals", "m1", 1), test_finding(2, "Modals", "m2", 1)];
        apply_file(&mut more, Some(&BTreeMap::from([("Modals".to_string(), 1)])));
        assert_eq!(more.len(), 2);
        apply_file(&mut more, None);
        assert_eq!(more.len(), 2);
    }

    #[test]
    fn sync_records_prunes_and_applies_without_mutating_when_readonly()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let location = dir.path().join(DEFAULT_FILE);
        let checked = vec!["a.py".to_string()];
        let empty_rules = HashSet::new();
        let initial = vec![
            PathFinding::new("a.py".into(), test_finding(1, "Modals", "m1", 1)),
            PathFinding::new("a.py".into(), test_finding(2, "Modals", "m2", 1)),
            PathFinding::new("a.py".into(), test_finding(3, "Fragment", "f1", 1)),
        ];

        let readonly =
            SyncOptions { location: &location, suppress_all: false, suppress_rules: &empty_rules, prune: false };
        let pass = sync(initial.clone(), &checked, &readonly, |_| false)?;
        assert_eq!(pass.findings.len(), 3);
        assert_eq!(pass.unpruned, Vec::new());
        assert_eq!(pass.recorded_files, None);
        assert!(!location.exists());

        let record_opts =
            SyncOptions { location: &location, suppress_all: true, suppress_rules: &empty_rules, prune: false };
        let recorded = sync(initial, &checked, &record_opts, |_| false)?;
        assert_eq!(recorded.recorded_files, Some(1));
        assert_eq!(recorded.findings.len(), 1);
        assert_eq!(recorded.findings[0].finding.rule, "Fragment");
        assert!(location.is_file());

        let reduced = vec![
            PathFinding::new("a.py".into(), test_finding(1, "Modals", "m1", 1)),
            PathFinding::new("a.py".into(), test_finding(3, "Fragment", "f1", 1)),
        ];
        let unpruned = sync(reduced.clone(), &checked, &readonly, |_| false)?;
        assert_eq!(
            unpruned.unpruned,
            vec![Stale { path: "a.py".to_string(), rule: "Modals".to_string(), recorded: 2, now: 1 }]
        );

        let prune_opts =
            SyncOptions { location: &location, suppress_all: false, suppress_rules: &empty_rules, prune: true };
        let pruned = sync(reduced, &checked, &prune_opts, |_| false)?;
        assert_eq!(pruned.unpruned, Vec::new());
        assert_eq!(pruned.findings.len(), 1);
        assert_eq!(load(&location)?["a.py"]["Modals"], 1);
        Ok(())
    }
}
