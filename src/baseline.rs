// SPDX-License-Identifier: MIT
//! Bulk suppression table that records existing error counts per file and rule.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::diagnostic::{Finding, Severity};
use crate::error::{Error, Result};

/// Default file name for recorded bulk suppressions.
pub(crate) const DEFAULT_FILE: &str = "tersely-suppressions.json";

/// Mapping from relative file paths to recorded error counts per rule.
pub(crate) type Table = BTreeMap<String, BTreeMap<String, usize>>;

#[derive(Serialize)]
struct SavedEntry {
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
    let mut table = Table::new();
    let mut valid = true;
    if let Some(paths) = data.as_object() {
        'outer: for (key, rules_val) in paths {
            let Some(rules_obj) = rules_val.as_object() else {
                valid = false;
                break;
            };
            for (rule, entry_val) in rules_obj {
                let count = entry_val
                    .as_object()
                    .and_then(|obj| obj.get("count"))
                    .and_then(serde_json::Value::as_u64)
                    .and_then(|n| usize::try_from(n).ok());
                let Some(count) = count else {
                    valid = false;
                    break 'outer;
                };
                table.entry(key.clone()).or_default().insert(rule.clone(), count);
            }
        }
    } else {
        valid = false;
    }
    if !valid {
        return Err(Error::baseline(format!(
            "{} must map each path to rules, such as {{\"a.py\": {{\"Modals\": {{\"count\": 2}}}}}}",
            path.display()
        )));
    }
    Ok(table)
}

/// Writes `table` to `path` in deterministic key order while dropping zero entries.
pub(crate) fn save(path: &Path, table: &Table) -> Result<()> {
    let mut data: BTreeMap<String, BTreeMap<String, SavedEntry>> = BTreeMap::new();
    for (key, rules) in table {
        let mut kept: BTreeMap<String, SavedEntry> = BTreeMap::new();
        for (rule, &count) in rules {
            if count > 0 {
                kept.insert(rule.clone(), SavedEntry { count });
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

/// Updates `table` with current error counts for `checked` files, optionally scoped to `rules`.
pub(crate) fn record(
    table: &Table,
    found: &[(String, Finding)],
    checked: &HashSet<String>,
    rules: Option<&HashSet<String>>,
) -> Table {
    let now = counts(found);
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

/// Lowers recorded counts for `checked` files to remaining errors and drops `unread` files.
pub(crate) fn prune<F: FnMut(&str) -> bool>(
    table: &Table,
    found: &[(String, Finding)],
    checked: &HashSet<String>,
    mut unread: F,
) -> Table {
    let now = counts(found);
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

/// Pair of kept findings and stale `(path, rule, recorded, current)` records.
pub(crate) type AppliedBaseline = (Vec<(String, Finding)>, Vec<(String, String, usize, usize)>);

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
    pub(crate) unpruned: Vec<(String, String, usize, usize)>,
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
    let mut recorded_files = None;
    if options.suppress_all || !options.suppress_rules.is_empty() {
        let filter = if options.suppress_all { None } else { Some(options.suppress_rules) };
        table = record(&table, &found, checked, filter);
        save(options.location, &table)?;
        recorded_files = Some(checked.len());
    }
    if options.prune {
        table = prune(&table, &found, checked, unread);
        save(options.location, &table)?;
    }
    if table.is_empty() {
        return Ok(SyncOutcome { findings: found, unpruned: Vec::new(), recorded_files });
    }
    let (findings, unpruned) = apply(&found, &table, checked);
    Ok(SyncOutcome { findings, unpruned, recorded_files })
}

/// Filters out suppressed error counts and returns stale entries for `checked` files.
pub(crate) fn apply(found: &[(String, Finding)], table: &Table, checked: &HashSet<String>) -> AppliedBaseline {
    let now = counts(found);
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
                stale.push((key.clone(), rule.clone(), recorded, current));
            }
        }
    }
    (kept, stale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::make_finding;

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
            ("a.py".to_string(), make_finding(1, "Modals", "m1", None, 1)),
            ("a.py".to_string(), make_finding(2, "Modals", "m2", None, 1)),
            ("a.py".to_string(), make_finding(3, "Fragment", "f1", None, 1)),
            ("b.py".to_string(), make_finding(1, "Semicolon", "s1", None, 1)),
        ];
        let checked = HashSet::from(["a.py".to_string()]);
        let empty = Table::new();
        let recorded = record(&empty, &found, &checked, None);
        assert_eq!(recorded["a.py"]["Modals"], 2);
        assert!(!recorded["a.py"].contains_key("Fragment"));
        assert!(!recorded.contains_key("b.py"));

        let (kept, stale) = apply(&found, &recorded, &checked);
        assert_eq!(kept.len(), 2);
        assert_eq!(stale, Vec::new());

        let one_less = vec![
            ("a.py".to_string(), make_finding(1, "Modals", "m1", None, 1)),
            ("a.py".to_string(), make_finding(3, "Fragment", "f1", None, 1)),
        ];
        let (kept2, stale2) = apply(&one_less, &recorded, &checked);
        assert_eq!(kept2.len(), 1);
        assert_eq!(stale2, vec![("a.py".to_string(), "Modals".to_string(), 2, 1)]);

        let mut with_deleted = recorded.clone();
        with_deleted.insert("gone.py".to_string(), BTreeMap::from([("Modals".to_string(), 1)]));
        let pruned = prune(&with_deleted, &one_less, &checked, |p| p == "gone.py");
        assert_eq!(pruned["a.py"]["Modals"], 1);
        assert!(!pruned.contains_key("gone.py"));
    }

    #[test]
    fn sync_records_prunes_and_applies_without_mutating_when_readonly()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let location = dir.path().join(DEFAULT_FILE);
        let checked = HashSet::from(["a.py".to_string()]);
        let empty_rules = HashSet::new();
        let initial = vec![
            ("a.py".to_string(), make_finding(1, "Modals", "m1", None, 1)),
            ("a.py".to_string(), make_finding(2, "Modals", "m2", None, 1)),
            ("a.py".to_string(), make_finding(3, "Fragment", "f1", None, 1)),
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
            ("a.py".to_string(), make_finding(1, "Modals", "m1", None, 1)),
            ("a.py".to_string(), make_finding(3, "Fragment", "f1", None, 1)),
        ];
        let unpruned = sync(reduced.clone(), &checked, &readonly, |_| false)?;
        assert_eq!(unpruned.unpruned, vec![("a.py".to_string(), "Modals".to_string(), 2, 1)]);

        let prune_opts =
            SyncOptions { location: &location, suppress_all: false, suppress_rules: &empty_rules, prune: true };
        let pruned = sync(reduced, &checked, &prune_opts, |_| false)?;
        assert_eq!(pruned.unpruned, Vec::new());
        assert_eq!(pruned.findings.len(), 1);
        assert_eq!(load(&location)?["a.py"]["Modals"], 1);
        Ok(())
    }
}
