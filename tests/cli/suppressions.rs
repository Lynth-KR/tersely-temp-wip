// SPDX-License-Identifier: MIT
//! Tests bulk suppressions files, pruning, rule filtering, and validation.

use std::fs;
use std::path::Path;

use crate::common::{TestResult, git_init, parse_findings, parse_json, run_check, write_file};

fn sup_repo() -> TestResult<tempfile::TempDir> {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    Ok(tmp)
}

fn read_table(root: &Path) -> TestResult<serde_json::Value> {
    parse_json(&fs::read_to_string(root.join("tersely-suppressions.json"))?)
}

#[test]
fn suppress_all_records_errors_and_hides_them() -> TestResult {
    let tmp = sup_repo()?;
    write_file(
        tmp.path(),
        "a.py",
        "x = 1\n# One; two.\n# Three; four. It may be.\n# The file is read by the loader.\n",
    )?;
    let recorded = run_check(tmp.path(), &["--suppress-all"])?;
    assert_eq!(recorded.code, 0, "{}", recorded.stderr);
    assert_eq!(
        read_table(tmp.path())?,
        serde_json::json!({
            "a.py": {
                "Modals": {"count": 1},
                "OneSentencePerLine": {"count": 1},
                "Semicolon": {"count": 2},
            }
        })
    );
    assert_eq!(parse_findings(&recorded.stdout)?.into_iter().map(|f| f.rule).collect::<Vec<_>>(), ["PassiveVoice"]);
    let again = run_check(tmp.path(), &[])?;
    assert_eq!(again.code, 0);
    assert_eq!(parse_findings(&again.stdout)?.into_iter().map(|f| f.rule).collect::<Vec<_>>(), ["PassiveVoice"]);
    Ok(())
}

#[test]
fn more_errors_than_recorded_show_all_of_them() -> TestResult {
    let tmp = sup_repo()?;
    write_file(tmp.path(), "a.py", "x = 1\n# One; two.\n")?;
    run_check(tmp.path(), &["--suppress-all"])?;
    write_file(tmp.path(), "a.py", "x = 1\n# One; two.\n# Three; four.\n")?;
    let proc = run_check(tmp.path(), &[])?;
    assert_eq!(proc.code, 1);
    assert_eq!(parse_findings(&proc.stdout)?.into_iter().map(|f| f.line).collect::<Vec<_>>(), [2, 3]);
    Ok(())
}

#[test]
fn fewer_errors_than_recorded_stop_check_until_prune() -> TestResult {
    let tmp = sup_repo()?;
    write_file(tmp.path(), "a.py", "x = 1\n# One; two.\n# Three; four.\n")?;
    run_check(tmp.path(), &["--suppress-all"])?;
    write_file(tmp.path(), "a.py", "x = 1\n# One; two.\n")?;

    let unpruned = run_check(tmp.path(), &[])?;
    assert_eq!(unpruned.code, 2);
    assert!(unpruned.stderr.contains("records 2 Semicolon, and 1 remain"), "{}", unpruned.stderr);
    assert_eq!(run_check(tmp.path(), &["--pass-on-unpruned-suppressions"])?.code, 0);
    assert_eq!(run_check(tmp.path(), &["--prune-suppressions"])?.code, 0);
    assert_eq!(read_table(tmp.path())?, serde_json::json!({"a.py": {"Semicolon": {"count": 1}}}));
    assert_eq!(run_check(tmp.path(), &[])?.code, 0);
    Ok(())
}

#[test]
fn prune_drops_deleted_and_excluded_files_but_keeps_unchecked_files() -> TestResult {
    let tmp = sup_repo()?;
    for name in ["a.py", "b.py", "c.py", "d.py"] {
        write_file(tmp.path(), name, "x = 1\n# One; two.\n")?;
    }
    run_check(tmp.path(), &["--suppress-all"])?;
    fs::remove_file(tmp.path().join("b.py"))?;
    write_file(tmp.path(), ".tersely.toml", "exclude = [\"c.py\"]\n")?;
    assert_eq!(run_check(tmp.path(), &["--prune-suppressions", "a.py"])?.code, 0);
    let table = read_table(tmp.path())?;
    let mut keys: Vec<&str> = table.as_object().ok_or("expected JSON object")?.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["a.py", "d.py"]);
    Ok(())
}

#[test]
fn suppress_rule_records_only_named_rule() -> TestResult {
    let tmp = sup_repo()?;
    write_file(tmp.path(), "a.py", "x = 1\n# One; it may be.\n")?;
    let proc = run_check(tmp.path(), &["--suppress-rule", "Semicolon"])?;
    assert_eq!(read_table(tmp.path())?, serde_json::json!({"a.py": {"Semicolon": {"count": 1}}}));
    assert_eq!(parse_findings(&proc.stdout)?.into_iter().map(|f| f.rule).collect::<Vec<_>>(), ["Modals"]);
    Ok(())
}

#[test]
fn custom_suppressions_location_and_corrupt_file() -> TestResult {
    let tmp = sup_repo()?;
    write_file(tmp.path(), "a.py", "x = 1\n# One; two.\n")?;
    run_check(tmp.path(), &["--suppress-all", "--suppressions-location", "other.json"])?;
    assert!(tmp.path().join("other.json").is_file());
    assert_eq!(run_check(tmp.path(), &["--suppressions-location", "other.json"])?.code, 0);
    write_file(tmp.path(), "tersely-suppressions.json", "{\"a.py\": {\"Semicolon\": 1}}")?;
    assert_eq!(run_check(tmp.path(), &[])?.code, 2);
    Ok(())
}

#[test]
fn new_error_of_recorded_rule_shows_every_occurrence() -> TestResult {
    let tmp = sup_repo()?;
    write_file(tmp.path(), "a.py", "x = 1\n# One; two.\n")?;
    run_check(tmp.path(), &["--suppress-all"])?;
    write_file(tmp.path(), "a.py", "x = 1\n# One; two.\n# The line is new.\n")?;
    let clean = run_check(tmp.path(), &[])?;
    assert_eq!((clean.code, clean.stdout.as_str()), (0, ""));
    write_file(tmp.path(), "a.py", "x = 1\n# One; two.\n# The line; new.\n")?;
    let proc = run_check(tmp.path(), &[])?;
    assert_eq!(parse_findings(&proc.stdout)?.into_iter().map(|f| f.line).collect::<Vec<_>>(), [2, 3]);
    Ok(())
}
