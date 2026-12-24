// SPDX-License-Identifier: MIT
//! This file tests bulk suppressions files, pruning, rule filtering, and validation.

use std::fs;
use std::path::Path;

use crate::harness::{TestResult, git_init, parse_findings, parse_json, run_check, write_file};

fn suppression_repo() -> TestResult<tempfile::TempDir> {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    Ok(temp_dir)
}

fn read_table(root: &Path) -> TestResult<serde_json::Value> {
    parse_json(&fs::read_to_string(root.join("tersely-suppressions.json"))?)
}

#[test]
fn suppress_all_records_errors_and_hides_them() -> TestResult {
    let repo_dir = suppression_repo()?;
    write_file(repo_dir.path(), "a.py", "x = 1\n# One; two.\n# Three; four. It may be.\n# Please run the loader.\n")?;
    let first_run = run_check(repo_dir.path(), &["--suppress-all"])?;
    assert_eq!(first_run.code, 0, "{}", first_run.stderr);
    assert_eq!(
        read_table(repo_dir.path())?,
        serde_json::json!({
            "a.py": {
                "modals": {"count": 1},
                "one-sentence-per-line": {"count": 1},
                "semicolon": {"count": 2},
            }
        })
    );
    assert_eq!(
        parse_findings(&first_run.stdout)?.into_iter().map(|finding| finding.rule).collect::<Vec<_>>(),
        ["please"]
    );
    let second_run = run_check(repo_dir.path(), &[])?;
    assert_eq!(second_run.code, 0);
    assert_eq!(
        parse_findings(&second_run.stdout)?.into_iter().map(|finding| finding.rule).collect::<Vec<_>>(),
        ["please"]
    );
    Ok(())
}

#[test]
fn more_errors_than_recorded_report_all_of_them() -> TestResult {
    let repo_dir = suppression_repo()?;
    write_file(repo_dir.path(), "a.py", "x = 1\n# One; two.\n")?;
    run_check(repo_dir.path(), &["--suppress-all"])?;
    write_file(repo_dir.path(), "a.py", "x = 1\n# One; two.\n# Three; four.\n")?;
    let run = run_check(repo_dir.path(), &[])?;
    assert_eq!(run.code, 1);
    assert_eq!(parse_findings(&run.stdout)?.into_iter().map(|finding| finding.line_number).collect::<Vec<_>>(), [2, 3]);
    Ok(())
}

#[test]
fn fewer_errors_than_recorded_fail_check_until_prune() -> TestResult {
    let repo_dir = suppression_repo()?;
    write_file(repo_dir.path(), "a.py", "x = 1\n# One; two.\n# Three; four.\n")?;
    run_check(repo_dir.path(), &["--suppress-all"])?;
    write_file(repo_dir.path(), "a.py", "x = 1\n# One; two.\n")?;

    let unpruned_run = run_check(repo_dir.path(), &[])?;
    assert_eq!(unpruned_run.code, 2);
    assert!(unpruned_run.stderr.contains("records 2 semicolon, and 1 remain"), "{}", unpruned_run.stderr);
    assert_eq!(run_check(repo_dir.path(), &["--pass-on-unpruned-suppressions"])?.code, 0);
    assert_eq!(run_check(repo_dir.path(), &["--prune-suppressions"])?.code, 0);
    assert_eq!(read_table(repo_dir.path())?, serde_json::json!({"a.py": {"semicolon": {"count": 1}}}));
    assert_eq!(run_check(repo_dir.path(), &[])?.code, 0);
    Ok(())
}

#[test]
fn prune_removes_deleted_and_excluded_files_and_retains_unchecked_files() -> TestResult {
    let repo_dir = suppression_repo()?;
    for name in ["a.py", "b.py", "c.py", "d.py"] {
        write_file(repo_dir.path(), name, "x = 1\n# One; two.\n")?;
    }
    run_check(repo_dir.path(), &["--suppress-all"])?;
    fs::remove_file(repo_dir.path().join("b.py"))?;
    write_file(repo_dir.path(), ".tersely.toml", "exclude = [\"c.py\"]\n")?;
    assert_eq!(run_check(repo_dir.path(), &["--prune-suppressions", "a.py"])?.code, 0);
    let table = read_table(repo_dir.path())?;
    let mut keys: Vec<&str> = table.as_object().ok_or("expected JSON object")?.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["a.py", "d.py"]);
    Ok(())
}

#[test]
fn a_file_whose_syntax_the_grammar_does_not_accept_retains_its_records() -> TestResult {
    let repo_dir = suppression_repo()?;
    write_file(repo_dir.path(), "a.py", "x = 1\n# One; two.\n")?;
    run_check(repo_dir.path(), &["--suppress-all"])?;
    let recorded_table = read_table(repo_dir.path())?;
    write_file(repo_dir.path(), "a.py", "def f(:\n# One; two.\n")?;
    for args in [&[][..], &["--prune-suppressions"][..], &["--suppress-all"][..]] {
        let run = run_check(repo_dir.path(), args)?;
        assert_eq!(run.code, 0, "{args:?}: {}", run.stderr);
        assert_eq!(read_table(repo_dir.path())?, recorded_table, "{args:?}");
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_file_without_read_permission_retains_its_records() -> TestResult {
    use std::os::unix::fs::PermissionsExt;

    let repo_dir = suppression_repo()?;
    write_file(repo_dir.path(), "a.py", "x = 1\n# One; two.\n")?;
    run_check(repo_dir.path(), &["--suppress-all"])?;
    let recorded_table = read_table(repo_dir.path())?;
    let path = repo_dir.path().join("a.py");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000))?;
    // The root user can read the file in spite of its permissions.
    if fs::read(&path).is_err() {
        for args in [&[][..], &["--prune-suppressions"][..], &["--suppress-all"][..]] {
            let run = run_check(repo_dir.path(), args)?;
            assert_eq!(run.code, 1, "{args:?}: {}", run.stderr);
            assert!(run.stdout.contains("[unreadable]"), "{args:?}: {}", run.stdout);
            assert_eq!(read_table(repo_dir.path())?, recorded_table, "{args:?}");
        }
    }
    Ok(())
}

#[test]
fn suppress_all_records_no_error_of_a_rule_that_nothing_can_suppress() -> TestResult {
    let repo_dir = suppression_repo()?;
    write_file(repo_dir.path(), "a.py", "x = 1\n# tersely-ignore-next-line[modals]\n# One; two.\n")?;
    let recording_run = run_check(repo_dir.path(), &["--suppress-all"])?;
    assert_eq!(read_table(repo_dir.path())?, serde_json::json!({"a.py": {"semicolon": {"count": 1}}}));
    // A record that someone wrote into the file suppresses nothing either.
    let table = r#"{"a.py": {"semicolon": {"count": 1}, "suppression": {"count": 1}}}"#;
    write_file(repo_dir.path(), "tersely-suppressions.json", table)?;
    let written_record_run = run_check(repo_dir.path(), &["--pass-on-unpruned-suppressions"])?;
    for run in [recording_run, written_record_run] {
        assert_eq!(run.code, 1, "{}", run.stderr);
        let rules: Vec<_> = parse_findings(&run.stdout)?.into_iter().map(|finding| finding.rule).collect();
        assert_eq!(rules, ["suppression"]);
    }
    Ok(())
}

#[test]
fn suppress_rule_records_only_named_rule() -> TestResult {
    let repo_dir = suppression_repo()?;
    write_file(repo_dir.path(), "a.py", "x = 1\n# One; it may be.\n")?;
    let run = run_check(repo_dir.path(), &["--suppress-rule", "semicolon"])?;
    assert_eq!(read_table(repo_dir.path())?, serde_json::json!({"a.py": {"semicolon": {"count": 1}}}));
    assert_eq!(parse_findings(&run.stdout)?.into_iter().map(|finding| finding.rule).collect::<Vec<_>>(), ["modals"]);
    Ok(())
}

#[test]
fn custom_suppressions_location_and_corrupt_file() -> TestResult {
    let repo_dir = suppression_repo()?;
    write_file(repo_dir.path(), "a.py", "x = 1\n# One; two.\n")?;
    run_check(repo_dir.path(), &["--suppress-all", "--suppressions-location", "other.json"])?;
    assert!(repo_dir.path().join("other.json").is_file());
    assert_eq!(run_check(repo_dir.path(), &["--suppressions-location", "other.json"])?.code, 0);
    write_file(repo_dir.path(), "tersely-suppressions.json", "{\"a.py\": {\"semicolon\": 1}}")?;
    assert_eq!(run_check(repo_dir.path(), &[])?.code, 2);
    Ok(())
}

#[test]
fn new_error_of_recorded_rule_reports_every_occurrence() -> TestResult {
    let repo_dir = suppression_repo()?;
    write_file(repo_dir.path(), "a.py", "x = 1\n# One; two.\n")?;
    run_check(repo_dir.path(), &["--suppress-all"])?;
    write_file(repo_dir.path(), "a.py", "x = 1\n# One; two.\n# The line is new.\n")?;
    let clean_run = run_check(repo_dir.path(), &[])?;
    assert_eq!((clean_run.code, clean_run.stdout.as_str()), (0, ""));
    write_file(repo_dir.path(), "a.py", "x = 1\n# One; two.\n# The line; new.\n")?;
    let run = run_check(repo_dir.path(), &[])?;
    assert_eq!(parse_findings(&run.stdout)?.into_iter().map(|finding| finding.line_number).collect::<Vec<_>>(), [2, 3]);
    Ok(())
}

#[test]
fn a_rule_that_select_omits_retains_its_records() -> TestResult {
    let repo_dir = suppression_repo()?;
    write_file(repo_dir.path(), "a.py", "x = 1\n# One; it may be.\n")?;
    run_check(repo_dir.path(), &["--suppress-all"])?;
    let recorded_table = read_table(repo_dir.path())?;
    for args in [
        &["--select", "modals"][..],
        &["--select", "modals", "--prune-suppressions"],
        &["--select", "modals", "--suppress-all"],
        &["--select", "modals", "--suppress-rule", "semicolon"],
    ] {
        let run = run_check(repo_dir.path(), args)?;
        assert_eq!((run.code, run.stdout.as_str()), (0, ""), "{args:?}: {}", run.stderr);
        assert_eq!(read_table(repo_dir.path())?, recorded_table, "{args:?}");
    }
    write_file(repo_dir.path(), "a.py", "x = 1\n# One; it is.\n")?;
    assert_eq!(run_check(repo_dir.path(), &["--select", "modals"])?.code, 2);
    run_check(repo_dir.path(), &["--select", "modals", "--prune-suppressions"])?;
    assert_eq!(read_table(repo_dir.path())?, serde_json::json!({"a.py": {"semicolon": {"count": 1}}}));
    Ok(())
}
