// SPDX-License-Identifier: MIT
//! Bulk suppression table that records existing error counts per file and rule.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::diagnostic::{Finding, Severity};
use crate::error::{Error, Result};

/// Default file name for recorded bulk suppressions.
pub(crate) const DEFAULT_FILE: &str = "tersely-suppressions.json";

/// Mapping from relative file paths to recorded error counts per rule.
pub(crate) type Table = BTreeMap<String, BTreeMap<String, usize>>;

#[derive(Serialize, Deserialize)]
struct Entry {
    count: usize,
}

/// Reads the suppressions table from `path`, or returns an empty table when absent.
pub(crate) fn load(path: &Path) -> Result<Table> {
    if !path.is_file() {
        return Ok(Table::new());
    }
    let raw = fs::read_to_string(path).map_err(|err| Error::path_io(path, err))?;
    let data: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|err| Error::baseline(format!("{} is not valid JSON: {err}", path.display())))?;
    let saved: BTreeMap<String, BTreeMap<String, Entry>> = serde_json::from_value(data).map_err(|_| {
        Error::baseline(format!(
            "{} must map each path to rules, such as {{\"a.py\": {{\"Modals\": {{\"count\": 2}}}}}}",
            path.display()
        ))
    })?;
    let mut table = Table::new();
    for (key, rules) in saved {
        if !rules.is_empty() {
            table.insert(key, rules.into_iter().map(|(rule, entry)| (rule, entry.count)).collect());
        }
    }
    Ok(table)
}

/// Writes `table` to `path` in deterministic key order while dropping zero entries.
pub(crate) fn save(path: &Path, table: &Table) -> Result<()> {
    let mut data: BTreeMap<String, BTreeMap<String, Entry>> = BTreeMap::new();
    for (key, rules) in table {
        let mut kept: BTreeMap<String, Entry> = BTreeMap::new();
        for (rule, &count) in rules {
            if count > 0 {
                kept.insert(rule.clone(), Entry { count });
            }
        }
        if !kept.is_empty() {
            data.insert(key.clone(), kept);
        }
    }
    let mut json = serde_json::to_string_pretty(&data)
        .map_err(|err| Error::baseline(format!("failed to encode {}: {err}", path.display())))?;
    json.push('\n');
    fs::write(path, json).map_err(|err| Error::path_io(path, err))
}

/// Tallies current `Error` findings by file path and rule identifier.
pub(crate) fn counts(found: &[(String, Finding)]) -> Table {
    let mut table = Table::new();
    for (path, finding) in found {
        if finding.severity == Severity::Error {
            *table.entry(path.clone()).or_default().entry(finding.rule.clone()).or_insert(0) += 1;
        }
    }
    table
}

/// Updates `table` with the error counts `now` for `checked` files, optionally scoped to `rules`.
pub(crate) fn record(table: &Table, now: &Table, checked: &HashSet<String>, rules: Option<&HashSet<String>>) -> Table {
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
pub(crate) fn prune<F: FnMut(&str) -> bool>(
    table: &Table,
    now: &Table,
    checked: &HashSet<String>,
    mut unread: F,
) -> Table {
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

/// Pair of kept findings and the stale records.
pub(crate) type AppliedBaseline = (Vec<(String, Finding)>, Vec<Stale>);

/// Options controlling baseline synchronization against the current lint run.
pub(crate) struct SyncOptions<'a> {
    pub(crate) location: &'a Path,
    pub(crate) suppress_all: bool,
    pub(crate) suppress_rules: &'a HashSet<String>,
    pub(crate) prune: bool,
}

/// Outcome of synchronizing the suppressions baseline and filtering error findings.
pub(crate) struct SyncOutcome {
    pub(crate) findings: Vec<(String, Finding)>,
    pub(crate) unpruned: Vec<Stale>,
    pub(crate) recorded_files: Option<usize>,
}

/// Synchronizes the baseline suppressions file and filters out recorded findings.
pub(crate) fn sync<F: FnMut(&str) -> bool>(
    found: Vec<(String, Finding)>,
    checked: &HashSet<String>,
    options: &SyncOptions<'_>,
    unread: F,
) -> Result<SyncOutcome> {
    let mut table = load(options.location)?;
    let now = counts(&found);
    let mut recorded_files = None;
    if options.suppress_all || !options.suppress_rules.is_empty() {
        let filter = if options.suppress_all { None } else { Some(options.suppress_rules) };
        table = record(&table, &now, checked, filter);
        save(options.location, &table)?;
        recorded_files = Some(checked.len());
    }
    if options.prune {
        table = prune(&table, &now, checked, unread);
        save(options.location, &table)?;
    }
    if table.is_empty() {
        return Ok(SyncOutcome { findings: found, unpruned: Vec::new(), recorded_files });
    }
    let (findings, unpruned) = apply(&found, &table, &now, checked);
    Ok(SyncOutcome { findings, unpruned, recorded_files })
}

/// Filters out suppressed error counts and returns stale entries for `checked` files, given the counts `now`.
pub(crate) fn apply(
    found: &[(String, Finding)],
    table: &Table,
    now: &Table,
    checked: &HashSet<String>,
) -> AppliedBaseline {
    let kept = found
        .iter()
        .filter(|(path, finding)| {
            if finding.severity != Severity::Error {
                return true;
            }
            let current = now.get(path).and_then(|m| m.get(&finding.rule)).copied().unwrap_or(0);
            let recorded = table.get(path).and_then(|m| m.get(&finding.rule)).copied().unwrap_or(0);
            current > recorded
        })
        .cloned()
        .collect();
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
    (kept, stale)
}

/// Filters out the errors of one file that its `recorded` counts cover.
pub(crate) fn apply_file(findings: &mut Vec<Finding>, recorded: Option<&BTreeMap<String, usize>>) {
    let Some(recorded) = recorded else {
        return;
    };
    let mut now: HashMap<String, usize> = HashMap::new();
    for finding in findings.iter().filter(|f| f.severity == Severity::Error) {
        *now.entry(finding.rule.clone()).or_insert(0) += 1;
    }
    findings.retain(|f| f.severity != Severity::Error || now[&f.rule] > recorded.get(&f.rule).copied().unwrap_or(0));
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
        assert!(matches!(load(&path), Err(Error::Baseline(_))));

        fs::write(&path, "{\"a.py\": {\"Modals\": {\"count\": -1}}}")?;
        assert!(matches!(load(&path), Err(Error::Baseline(_))));
        Ok(())
    }

    #[test]
    fn record_prune_and_apply_match_baseline_semantics() {
        let found = vec![
            ("a.py".to_string(), test_finding(1, "Modals", "m1", 1)),
            ("a.py".to_string(), test_finding(2, "Modals", "m2", 1)),
            ("a.py".to_string(), test_finding(3, "Fragment", "f1", 1)),
            ("b.py".to_string(), test_finding(1, "Semicolon", "s1", 1)),
        ];
        let checked = HashSet::from(["a.py".to_string()]);
        let empty = Table::new();
        let recorded = record(&empty, &counts(&found), &checked, None);
        assert_eq!(recorded["a.py"]["Modals"], 2);
        assert!(!recorded["a.py"].contains_key("Fragment"));
        assert!(!recorded.contains_key("b.py"));

        let (kept, stale) = apply(&found, &recorded, &counts(&found), &checked);
        assert_eq!(kept.len(), 2);
        assert_eq!(stale, Vec::new());

        let one_less = vec![
            ("a.py".to_string(), test_finding(1, "Modals", "m1", 1)),
            ("a.py".to_string(), test_finding(3, "Fragment", "f1", 1)),
        ];
        let (kept2, stale2) = apply(&one_less, &recorded, &counts(&one_less), &checked);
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
        assert_eq!(findings.iter().map(|f| f.rule.as_str()).collect::<Vec<_>>(), ["Fragment"]);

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
        let checked = HashSet::from(["a.py".to_string()]);
        let empty_rules = HashSet::new();
        let initial = vec![
            ("a.py".to_string(), test_finding(1, "Modals", "m1", 1)),
            ("a.py".to_string(), test_finding(2, "Modals", "m2", 1)),
            ("a.py".to_string(), test_finding(3, "Fragment", "f1", 1)),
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
        assert_eq!(recorded.findings[0].1.rule, "Fragment");
        assert!(location.is_file());

        let reduced = vec![
            ("a.py".to_string(), test_finding(1, "Modals", "m1", 1)),
            ("a.py".to_string(), test_finding(3, "Fragment", "f1", 1)),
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
