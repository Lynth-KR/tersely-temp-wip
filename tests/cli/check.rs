// SPDX-License-Identifier: MIT
//! These tests cover file selection, configuration loading, nested configs, and source text handling.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use crate::harness::{
    TestResult, ceiling_dir, git_init, git_run, parse_findings, parse_json, path_as_str, run_check,
    run_check_outside_git, run_check_stdin, run_cli_outside_git, write_file, write_files,
};

const BAD_PY: &str = "# This should trigger.\nx = 1\n";

fn repo_with_bad_python(pyproject: Option<&str>) -> TestResult<tempfile::TempDir> {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_file(temp_dir.path(), "bad.py", BAD_PY)?;
    if let Some(config) = pyproject {
        write_file(temp_dir.path(), "pyproject.toml", config)?;
    }
    Ok(temp_dir)
}

#[test]
fn outside_git_repository_without_a_path_checks_the_current_folder() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    let ceiling = ceiling_dir(temp_dir.path())?;
    let clean_run = run_check_outside_git(temp_dir.path(), &ceiling, &[])?;
    assert_eq!(clean_run.code, 0, "{}", clean_run.stderr);
    assert_eq!(clean_run.stderr.trim(), "note: no file to check");

    write_file(temp_dir.path(), "bad.py", BAD_PY)?;
    let dirty_run = run_check_outside_git(temp_dir.path(), &ceiling, &[])?;
    assert_eq!(dirty_run.code, 1, "{}", dirty_run.stderr);
    assert!(dirty_run.stdout.contains("bad.py:1:8: error: [modals]"), "{}", dirty_run.stdout);
    Ok(())
}

#[test]
fn pyproject_tool_not_a_table_is_an_error() -> TestResult {
    for (text, key) in [("tool = \"x\"\n", "tool"), ("[tool]\ntersely = \"x\"\n", "tersely")] {
        let repo = repo_with_bad_python(Some(text))?;
        let run = run_check(repo.path(), &[])?;
        assert_eq!(run.code, 2, "{}", run.stderr);
        assert!(run.stderr.contains("pyproject.toml"), "{}", run.stderr);
        assert!(run.stderr.contains(&format!("{key} = \"x\"")), "{}", run.stderr);
        assert!(run.stderr.contains("invalid type: string \"x\""), "{}", run.stderr);
    }
    Ok(())
}

#[test]
fn missing_path_is_an_error_while_staged_file_passes() -> TestResult {
    let repo = repo_with_bad_python(None)?;
    write_file(repo.path(), "notes.md", "# Notes\n")?;
    git_run(repo.path(), &["add", "notes.md"])?;

    let missing_run = run_check(repo.path(), &["missing.py"])?;
    assert_eq!(missing_run.code, 2, "{}", missing_run.stderr);
    assert_eq!(missing_run.stderr.trim(), "error: missing.py does not exist");

    let clean_run = run_check(repo.path(), &["notes.md"])?;
    assert_eq!(clean_run.code, 0, "{}", clean_run.stderr);
    Ok(())
}

#[test]
fn folder_yields_no_tracked_file_that_the_working_tree_lacks() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    let replaced_dir = temp_dir.path().join("notes");
    for name in ["a.md", "b.md", "notes/c.md"] {
        write_file(temp_dir.path(), name, "# Notes\n")?;
    }
    git_run(temp_dir.path(), &["add", "."])?;
    git_run(temp_dir.path(), &["commit", "-qm", "init"])?;
    fs::remove_file(temp_dir.path().join("a.md"))?;
    fs::remove_dir_all(&replaced_dir)?;
    fs::write(&replaced_dir, "Notes\n")?;

    let check_run = run_check(temp_dir.path(), &[])?;
    assert_eq!((check_run.code, check_run.stdout.as_str()), (0, ""), "{}", check_run.stderr);
    let list_run = run_check(temp_dir.path(), &["--show-files"])?;
    assert_eq!(list_run.stdout, "b.md\n");
    Ok(())
}

#[test]
fn folder_yields_files_with_space_or_quote_in_name() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    // Windows accepts no quotation mark in the name of a file.
    let names: &[&str] = if cfg!(windows) { &["a b.py"] } else { &["a b.py", "a\"b.py"] };
    for name in names {
        write_file(temp_dir.path(), name, "x = 1\n")?;
    }
    git_run(temp_dir.path(), &["add", "."])?;
    git_run(temp_dir.path(), &["commit", "-qm", "init"])?;
    for name in names {
        write_file(temp_dir.path(), name, "x = 1\n# This should trigger.\n")?;
    }
    let run = run_check(temp_dir.path(), &[])?;
    assert_eq!(run.code, 1, "{}", run.stderr);
    for name in names {
        assert!(run.stdout.contains(&format!("{name}:2:")), "{}", run.stdout);
    }
    Ok(())
}

#[test]
fn pyproject_exclude_and_cli_exclude_work_and_bad_exclude_errors() -> TestResult {
    let repo = repo_with_bad_python(None)?;
    assert_eq!(run_check(repo.path(), &[])?.code, 1);
    write_file(repo.path(), "pyproject.toml", "[tool.tersely]\nexclude = [\"bad.py\"]\n")?;
    assert_eq!(run_check(repo.path(), &[])?.code, 0);

    let combined = repo_with_bad_python(Some("[tool.tersely]\nexclude = [\"other.py\"]\n"))?;
    write_file(combined.path(), "other.py", "# This should trigger.\n")?;
    assert_eq!(run_check(combined.path(), &[])?.code, 1);
    assert_eq!(run_check(combined.path(), &["--exclude", "bad.py"])?.code, 0);

    let plain = repo_with_bad_python(Some("[project]\nname = \"x\"\n"))?;
    assert_eq!(run_check(plain.path(), &[])?.code, 1);

    for value in ["\"bad.py\"", "[1, 2]"] {
        let bad_repo = repo_with_bad_python(Some(&format!("[tool.tersely]\nexclude = {value}\n")))?;
        let run = run_check(bad_repo.path(), &[])?;
        assert_eq!(run.code, 2, "{}", run.stderr);
        assert!(run.stderr.contains("pyproject.toml"), "{}", run.stderr);
        assert!(run.stderr.contains(&format!("exclude = {value}")), "{}", run.stderr);
        assert!(run.stderr.contains("invalid type"), "{}", run.stderr);
    }
    Ok(())
}

#[test]
fn output_carries_rule_ids_and_directive_suppresses_finding() -> TestResult {
    let repo = repo_with_bad_python(None)?;
    let run = run_check(repo.path(), &[])?;
    assert_eq!(run.code, 1);
    assert!(run.stdout.contains("bad.py:1:8: error: [modals] the modal verb \"should\""), "{}", run.stdout);

    let suppressed =
        "# tersely-ignore-next-line[modals]: the sample quotes a style guide.\n# This should trigger.\nx = 1\n";
    write_file(repo.path(), "bad.py", suppressed)?;
    let clean_run = run_check(repo.path(), &[])?;
    assert_eq!(clean_run.code, 0, "{}", clean_run.stderr);
    // The test names no style for Python, so the only line of stderr is the note about it.
    let note = "note: the check read each comment of `python` as a plain comment:";
    assert!(clean_run.stderr.lines().all(|line| line.starts_with(note)), "{}", clean_run.stderr);
    Ok(())
}

#[test]
fn per_file_severity_and_tersely_toml_precedence() -> TestResult {
    let repo = repo_with_bad_python(None)?;
    let config = "[per-file-severity]\n\"bad.py\" = { modals = \"suggestion\" }\n\"sub/*\" = { modals = \"suggestion\", semicolon = \"suggestion\" }\n";
    write_files(
        repo.path(),
        &[
            (".tersely.toml", config),
            ("other.py", "# This should trigger; here.\n"),
            ("sub/c.py", "# This should trigger; here.\n"),
        ],
    )?;
    let run = run_check(repo.path(), &[])?;
    assert_eq!(run.code, 1);
    assert!(!run.stdout.contains("bad.py"), "{}", run.stdout);
    assert!(!run.stdout.contains("sub/c.py"), "{}", run.stdout);
    assert!(run.stdout.contains("other.py:1:8: error: [modals]"), "{}", run.stdout);
    assert!(run.stdout.contains("other.py:1:22: error: [semicolon]"), "{}", run.stdout);
    let all_run = run_check(repo.path(), &["--min-severity", "suggestion"])?;
    assert!(all_run.stdout.contains("bad.py:1:8: suggestion: [modals]"), "{}", all_run.stdout);
    assert!(all_run.stdout.contains("sub/c.py:1:22: suggestion: [semicolon]"), "{}", all_run.stdout);

    let pyproject_repo =
        repo_with_bad_python(Some("[tool.tersely.per-file-severity]\n\"*.py\" = { modals = \"suggestion\" }\n"))?;
    assert_eq!(run_check(pyproject_repo.path(), &[])?.code, 0);

    let precedence = repo_with_bad_python(Some("[tool.tersely]\nexclude = [\"bad.py\"]\n"))?;
    assert_eq!(run_check(precedence.path(), &[])?.code, 0);
    write_file(precedence.path(), ".tersely.toml", "trailers = []\n")?;
    assert_eq!(run_check(precedence.path(), &[])?.code, 1);
    write_file(precedence.path(), ".tersely.toml", "exclude = [\"bad.py\"]\n")?;
    write_file(precedence.path(), "pyproject.toml", "[tool.tersely\n")?;
    assert_eq!(run_check(precedence.path(), &[])?.code, 0);
    Ok(())
}

#[test]
fn select_accepts_each_rule_id_and_suppress_rule_only_a_rule_whose_findings_can_be_suppressed() -> TestResult {
    let repo = repo_with_bad_python(None)?;
    let selected_run = run_check(repo.path(), &["--select", "unreadable", "bad.py"])?;
    assert_eq!((selected_run.code, selected_run.stdout.as_str()), (0, ""), "{}", selected_run.stderr);
    let unknown_run = run_check(repo.path(), &["--select", "NoSuchRule", "bad.py"])?;
    assert_eq!(unknown_run.code, 2);
    assert!(unknown_run.stderr.contains("names \"NoSuchRule\", which is not a rule ID"), "{}", unknown_run.stderr);
    let suppressed_run = run_check(repo.path(), &["--suppress-rule", "unreadable", "bad.py"])?;
    assert_eq!(suppressed_run.code, 2);
    assert!(
        suppressed_run.stderr.contains("names \"unreadable\", whose findings cannot be suppressed"),
        "{}",
        suppressed_run.stderr
    );
    Ok(())
}

#[test]
fn the_option_ignore_is_gone() -> TestResult {
    let repo = repo_with_bad_python(None)?;
    let run = run_check(repo.path(), &["--ignore", "modals"])?;
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert!(run.stderr.contains("unexpected argument '--ignore'"), "{}", run.stderr);
    Ok(())
}

#[test]
fn configuration_has_one_loader_for_trailers_too() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_files(
        temp_dir.path(),
        &[
            (".tersely.toml", "trailers = [\"Jira\"]\n"),
            ("pyproject.toml", "[tool.tersely]\ntrailers = [\"Team\"]\n"),
            ("msg.txt", "feat: add loader\n\nJira: missing stop\n"),
        ],
    )?;
    let shown = parse_json(&run_check(temp_dir.path(), &["--show-settings"])?.stdout)?;
    assert_eq!(shown["trailers"], serde_json::json!(["Jira"]));

    let valid_config_run =
        run_cli_outside_git(temp_dir.path(), &ceiling_dir(temp_dir.path())?, &["check-msg", "msg.txt"])?;
    assert_eq!(valid_config_run.code, 0, "{}", valid_config_run.stderr);

    write_file(temp_dir.path(), ".tersely.toml", "per-file-severity = {\"*.py\" = {Nope = \"warning\"}}\n")?;
    let invalid_config_run =
        run_cli_outside_git(temp_dir.path(), &ceiling_dir(temp_dir.path())?, &["check-msg", "msg.txt"])?;
    assert_eq!(invalid_config_run.code, 2, "{}", invalid_config_run.stderr);
    assert!(invalid_config_run.stderr.contains("Nope"), "{}", invalid_config_run.stderr);
    Ok(())
}

#[test]
fn bad_configuration_is_an_error() -> TestResult {
    let cases = [
        ("unknown = 1\n", "unknown field `unknown`"),
        ("exclude = 1\n", "exclude"),
        ("trailers = [1]\n", "trailers"),
        ("select = [\"modals\"]\n", "select in"),
        ("select = [\"modals\"]\n", "is removed: a project includes every rule"),
        ("ignore = [\"modals\"]\n", "is removed: no setting disables a rule"),
        ("ignore = \"modals\"\n", "is removed: no setting disables a rule"),
        ("per-file-ignores = {\"*.py\" = [\"modals\"]}\n", "in `per-file-severity`"),
        ("per-file-ignores = [\"a\"]\n", "in `per-file-severity`"),
        ("per-file-severity = [\"a\"]\n", "per-file-severity"),
        ("per-file-severity = {\"*.py\" = \"modals\"}\n", "per-file-severity"),
        ("per-file-severity = {\"*.py\" = [\"modals\"]}\n", "per-file-severity"),
        ("per-file-severity = {\"*.py\" = {NoSuchRule = \"warning\"}}\n", "unknown rule \"NoSuchRule\" for \"*.py\""),
        (
            "per-file-severity = {\"*.py\" = {suppression = \"warning\"}}\n",
            "the severity of \"suppression\" for \"*.py\"",
        ),
        (
            "per-file-severity = {\"*.py\" = {modals = \"off\"}}\n",
            "unknown variant `off`, expected one of `suggestion`, `warning`, `error`",
        ),
        ("severity = {modals = \"off\"}\n", "unknown variant `off`, expected one of `suggestion`, `warning`, `error`"),
        ("severity = {NoSuchRule = \"suggestion\"}\n", "unknown rule \"NoSuchRule\""),
        ("severity = {suppression = \"suggestion\"}\n", "the severity of \"suppression\""),
        ("severity = [\"modals\"]\n", "invalid type: sequence, expected a map"),
        ("severity = {NoSuchRule = \"warning\"}\n", "unknown rule \"NoSuchRule\" in"),
        ("severity = {unreadable = \"warning\"}\n", "the severity of \"unreadable\""),
        ("severity = {modals = 1}\n", "wanted string or table"),
        (
            "severity = {modals = \"fatal\"}\n",
            "unknown variant `fatal`, expected one of `suggestion`, `warning`, `error`",
        ),
        ("min-severity = \"fatal\"\n", "unknown variant `fatal`"),
        ("warn = [\"modals\"]\n", "unknown field `warn`"),
        ("line-length = \"120\"\n", "invalid type: string \"120\", expected a positive integer"),
        ("line-length = 0\n", "invalid value: integer `0`, expected a positive integer"),
        ("line-length = true\n", "invalid type: boolean `true`, expected a positive integer"),
        ("line-length = -1\n", "invalid value: integer `-1`, expected a positive integer"),
        ("line-length = 1.5\n", "invalid type: floating point `1.5`, expected a positive integer"),
        ("document-line-length = 0\n", "invalid value: integer `0`, expected a positive integer"),
        ("document-line-length = true\n", "invalid type: boolean `true`, expected a positive integer"),
    ];
    for (text, message) in cases {
        for (name, body) in [(".tersely.toml", text.to_string()), ("pyproject.toml", format!("[tool.tersely]\n{text}"))]
        {
            let repo = repo_with_bad_python(None)?;
            write_file(repo.path(), name, &body)?;
            let run = run_check(repo.path(), &[])?;
            assert_eq!(run.code, 2, "{name} {text}: {}", run.stderr);
            assert!(run.stderr.contains(message), "{name} {text}: {}", run.stderr);
            assert!(run.stderr.contains(name), "{name} {text}: {}", run.stderr);
            let key = text.split([' ', '=']).next().unwrap_or(text);
            assert!(run.stderr.contains(key), "{name} {text}: {}", run.stderr);
        }
    }
    Ok(())
}

#[test]
fn severity_and_line_length_config_options() -> TestResult {
    let text = "# This should trigger; here.\n# tersely-ignore-next-line[semicolon]: the sample quotes a style guide.\n# One; two.\n";
    for (name, body) in [
        (".tersely.toml", "severity = {modals = \"suggestion\"}\n"),
        ("pyproject.toml", "[tool.tersely]\nseverity = {modals = \"suggestion\"}\n"),
    ] {
        let repo = repo_with_bad_python(None)?;
        write_files(repo.path(), &[(name, body), ("bad.py", text), ("sub.py", "# This should trigger.\n")])?;
        let run = run_check(repo.path(), &[])?;
        assert_eq!(run.code, 1, "{}", run.stderr);
        assert!(!run.stdout.contains("[modals]"), "{}", run.stdout);
        assert!(run.stdout.contains("bad.py:1:22: error: [semicolon]"), "{}", run.stdout);
        assert!(!run.stdout.contains("bad.py:3"), "{}", run.stdout);
        assert!(!run.stdout.contains("sub.py"), "{}", run.stdout);
    }

    let both_repo = repo_with_bad_python(None)?;
    write_files(
        both_repo.path(),
        &[
            (
                ".tersely.toml",
                "severity = {modals = \"suggestion\"}\n[per-file-severity]\n\"bad.py\" = { semicolon = \"suggestion\" }\n",
            ),
            ("bad.py", text),
        ],
    )?;
    assert_eq!(run_check(both_repo.path(), &[])?.code, 0);

    for (name, body) in [
        (".tersely.toml", "severity = {modals = \"warning\"}\n"),
        ("pyproject.toml", "[tool.tersely.severity]\nmodals = \"warning\"\n"),
    ] {
        let repo = repo_with_bad_python(None)?;
        write_file(repo.path(), name, body)?;
        let warning_run = run_check(repo.path(), &[])?;
        assert_eq!(warning_run.code, 0, "{}", warning_run.stderr);
        assert!(
            warning_run.stdout.contains("bad.py:1:8: warning: [modals] the modal verb \"should\""),
            "{}",
            warning_run.stdout
        );
        write_file(repo.path(), "bad.py", "# This should trigger; here.\n")?;
        let error_run = run_check(repo.path(), &[])?;
        assert_eq!(error_run.code, 1, "{}", error_run.stderr);
        assert!(error_run.stdout.contains("bad.py:1:22: error: [semicolon]"), "{}", error_run.stdout);
        assert!(error_run.stdout.contains("bad.py:1:8: warning: [modals]"), "{}", error_run.stdout);
    }

    let length_repo = repo_with_bad_python(None)?;
    write_files(
        length_repo.path(),
        &[(".tersely.toml", "line-length = 30\n"), ("bad.py", "# One two three four five six seven.\n")],
    )?;
    let long_run = run_check(length_repo.path(), &[])?;
    assert_eq!(long_run.code, 1);
    assert!(
        long_run.stdout.contains("bad.py:1:1: error: [line-length] a line of 36 columns, more than 30"),
        "{}",
        long_run.stdout
    );
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct FindingKey {
    path: String,
    line_number: usize,
    column: usize,
    rule: String,
}

struct SeverityEntry {
    key: FindingKey,
    severity: String,
}

struct SeverityRun {
    code: i32,
    entries: Vec<SeverityEntry>,
}

fn findings_with_severity(files: &[(&str, &str)], args: &[&str]) -> TestResult<SeverityRun> {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_files(temp_dir.path(), files)?;
    let run = run_check(temp_dir.path(), args)?;
    assert!(run.code <= 1, "{}", run.stderr);
    let entries = parse_findings(&run.stdout)?
        .into_iter()
        .map(|finding| SeverityEntry {
            key: FindingKey {
                path: finding.path,
                line_number: finding.line_number,
                column: finding.column,
                rule: finding.rule,
            },
            severity: finding.severity,
        })
        .collect();
    Ok(SeverityRun { code: run.code, entries })
}

#[test]
fn no_setting_removes_a_finding_and_the_lowest_level_retains_it() -> TestResult {
    let long = format!("# {}\nx = 1\n", "word ".repeat(25));
    let files = [
        ("a.py", "# This should trigger; here.\n# tersely-ignore[modals]\nx = 1\n"),
        ("b.md", "You should go; now.\n\nRead the file. Parse it.\n"),
        ("sub/c.py", long.as_str()),
    ];
    let args = ["--min-severity", "suggestion"];
    let baseline = findings_with_severity(&files, &args)?;
    let rules: BTreeSet<&str> = baseline.entries.iter().map(|entry| entry.key.rule.as_str()).collect();
    assert!(rules.len() >= 4 && rules.contains("suppression"), "{rules:?}");

    let lowered: Vec<String> =
        rules.iter().filter(|rule| **rule != "suppression").map(|rule| format!("{rule} = \"suggestion\"")).collect();
    let lowest = lowered.join(", ");
    let configs = [
        format!("severity = {{{lowest}}}\n"),
        format!("[per-file-severity]\n\"*\" = {{{lowest}}}\n"),
        format!("[per-file-severity]\n\"*.py\" = {{{lowest}}}\n\"*.md\" = {{{lowest}}}\n"),
    ];
    let finding_keys =
        |entries: &[SeverityEntry]| -> BTreeSet<FindingKey> { entries.iter().map(|entry| entry.key.clone()).collect() };
    for config in configs {
        let mut with_config = files.to_vec();
        with_config.push((".tersely.toml", config.as_str()));
        let lowered_run = findings_with_severity(&with_config, &args)?;
        assert_eq!(finding_keys(&baseline.entries), finding_keys(&lowered_run.entries), "{config}");
        for entry in &lowered_run.entries {
            let expected = if entry.key.rule == "suppression" { "error" } else { "suggestion" };
            assert_eq!(entry.severity, expected, "{config}: {}", entry.key.rule);
        }
        // `suppression` stays an error, so the exit status still reports an error.
        assert_eq!(lowered_run.code, 1, "{config}");
    }
    Ok(())
}

#[test]
fn per_file_severity_changes_the_level_of_the_files_that_its_glob_matches_and_only_those() -> TestResult {
    let files = [
        ("a.py", "# This should trigger.\n"),
        ("sub/b.py", "# This should trigger.\n"),
        ("c.rs", "// This should trigger.\n"),
        ("d.md", "You should stop.\n"),
    ];
    let severities_for = |config: &str| -> TestResult<Vec<(String, String)>> {
        let mut with_config = files.to_vec();
        with_config.push((".tersely.toml", config));
        let run = findings_with_severity(&with_config, &["--min-severity", "suggestion"])?;
        Ok(run.entries.into_iter().map(|entry| (entry.key.path, entry.severity)).collect())
    };
    let level = |path: &str, severity: &str| (path.to_string(), severity.to_string());
    assert_eq!(
        severities_for("[per-file-severity]\n\"*.py\" = { modals = \"warning\" }\n")?,
        [level("a.py", "warning"), level("c.rs", "error"), level("d.md", "error"), level("sub/b.py", "warning")]
    );
    assert_eq!(
        severities_for("[per-file-severity]\n\"sub/*\" = { modals = \"suggestion\" }\n")?,
        [level("a.py", "error"), level("c.rs", "error"), level("d.md", "error"), level("sub/b.py", "suggestion")]
    );
    // `per-file-severity` overrides the `severity` of the project for the files that its glob matches.
    assert_eq!(
        severities_for(
            "severity = { modals = \"warning\" }\n[per-file-severity]\n\"*.md\" = { modals = \"error\" }\n"
        )?,
        [level("a.py", "warning"), level("c.rs", "warning"), level("d.md", "error"), level("sub/b.py", "warning")]
    );
    // Of two globs that match one file and set one rule, the later glob in the configuration overrides the other one.
    for (config, in_sub) in [
        (
            "[per-file-severity]\n\"*.py\" = { modals = \"suggestion\" }\n\"sub/*\" = { modals = \"warning\" }\n",
            "warning",
        ),
        (
            "[per-file-severity]\n\"sub/*\" = { modals = \"warning\" }\n\"*.py\" = { modals = \"suggestion\" }\n",
            "suggestion",
        ),
    ] {
        assert_eq!(
            severities_for(config)?,
            [level("a.py", "suggestion"), level("c.rs", "error"), level("d.md", "error"), level("sub/b.py", in_sub)]
        );
    }
    Ok(())
}

#[test]
fn select_filters_the_output_and_the_exit_status_and_changes_no_severity() -> TestResult {
    let files = [
        (".tersely.toml", "severity = { modals = \"warning\" }\n"),
        ("a.py", "# This should trigger; here.\n# tersely-ignore[semicolon]\nx = 1\n"),
    ];
    let selected_run = |args: &[&str]| -> TestResult<(i32, Vec<(String, String)>)> {
        let run = findings_with_severity(&files, args)?;
        Ok((run.code, run.entries.into_iter().map(|entry| (entry.key.rule, entry.severity)).collect()))
    };
    let pair = |rule: &str, level: &str| (rule.to_string(), level.to_string());
    assert_eq!(
        selected_run(&[])?,
        (1, vec![pair("modals", "warning"), pair("semicolon", "error"), pair("suppression", "error")])
    );
    // `--select` hides each rule that it does not name, except `suppression` and `unreadable`.
    // No rule changes its level.
    assert_eq!(
        selected_run(&["--select", "modals"])?,
        (1, vec![pair("modals", "warning"), pair("suppression", "error")])
    );
    let modals_run =
        findings_with_severity(&[files[0], ("a.py", "# This should trigger; here.\n")], &["--select", "modals"])?;
    assert_eq!(modals_run.code, 0);
    assert_eq!(
        modals_run.entries.into_iter().map(|entry| (entry.key.rule, entry.severity)).collect::<Vec<_>>(),
        [pair("modals", "warning")]
    );
    let semicolon_run =
        findings_with_severity(&[files[0], ("a.py", "# This should trigger; here.\n")], &["--select", "semicolon"])?;
    assert_eq!(semicolon_run.code, 1);
    assert_eq!(
        semicolon_run.entries.into_iter().map(|entry| (entry.key.rule, entry.severity)).collect::<Vec<_>>(),
        [pair("semicolon", "error")]
    );
    Ok(())
}

#[test]
fn file_selection_gitignored_outside_repo_and_relative_paths() -> TestResult {
    let gitignored = tempfile::tempdir()?;
    git_init(gitignored.path())?;
    write_files(gitignored.path(), &[(".gitignore", "build/\n"), ("build/c.py", BAD_PY)])?;
    assert_eq!(run_check(gitignored.path(), &[])?.code, 0);
    let named_run = run_check(gitignored.path(), &["build/c.py"])?;
    assert_eq!(named_run.code, 1, "{}", named_run.stderr);
    assert!(named_run.stdout.contains("build/c.py:1:8: error: [modals]"), "{}", named_run.stdout);

    let repo = tempfile::tempdir()?;
    let other = tempfile::tempdir()?;
    git_init(repo.path())?;
    write_file(other.path(), "d.py", BAD_PY)?;
    let external_run = run_check(repo.path(), &[path_as_str(&other.path().join("d.py"))?])?;
    assert_eq!(external_run.code, 1, "{}", external_run.stderr);
    assert!(external_run.stdout.contains("error: [modals]"), "{}", external_run.stdout);

    let outside_dir = tempfile::tempdir()?;
    let ceiling = ceiling_dir(outside_dir.path())?;
    write_files(
        outside_dir.path(),
        &[("e.py", BAD_PY), ("src/f.py", BAD_PY), (".hidden/g.py", BAD_PY), ("ok.py", "x = 1\n")],
    )?;
    let single_run = run_check_outside_git(outside_dir.path(), &ceiling, &["e.py"])?;
    assert_eq!(single_run.code, 1);
    assert_eq!(
        parse_findings(&single_run.stdout)?.iter().map(|finding| finding.path.as_str()).collect::<Vec<_>>(),
        ["e.py"]
    );

    let dot_run = run_check_outside_git(outside_dir.path(), &ceiling, &["."])?;
    let dot_paths: BTreeSet<_> = parse_findings(&dot_run.stdout)?.into_iter().map(|finding| finding.path).collect();
    assert_eq!(dot_paths, BTreeSet::from(["e.py".to_string(), "src/f.py".to_string()]));

    let sub_run = run_check_outside_git(outside_dir.path(), &ceiling, &["src"])?;
    assert_eq!(
        parse_findings(&sub_run.stdout)?.iter().map(|finding| finding.path.as_str()).collect::<Vec<_>>(),
        ["src/f.py"]
    );

    let relative_repo = tempfile::tempdir()?;
    git_init(relative_repo.path())?;
    write_files(relative_repo.path(), &[("a.py", BAD_PY), ("sub/b.py", BAD_PY)])?;
    let sub_default_run = run_check(&relative_repo.path().join("sub"), &[])?;
    assert_eq!(sub_default_run.code, 1);
    assert_eq!(
        parse_findings(&sub_default_run.stdout)?.iter().map(|finding| finding.path.as_str()).collect::<Vec<_>>(),
        ["b.py"]
    );

    let sub_both_run = run_check(&relative_repo.path().join("sub"), &["../a.py", "b.py"])?;
    assert_eq!(sub_both_run.code, 1);
    let both_paths: BTreeSet<_> =
        parse_findings(&sub_both_run.stdout)?.into_iter().map(|finding| finding.path).collect();
    assert_eq!(both_paths, BTreeSet::from(["../a.py".to_string(), "b.py".to_string()]));
    Ok(())
}

#[test]
fn a_python_file_whose_syntax_the_grammar_does_not_accept_produces_a_note() -> TestResult {
    let repo = tempfile::tempdir()?;
    git_init(repo.path())?;
    write_files(
        repo.path(),
        &[
            (".tersely.toml", "[doc-formats]\npython = \"google\"\n"),
            ("sub/a.py", "# This should trigger.\ndef f(:\n    pass\n"),
            ("sub/b.py", "# The count starts at one.\nx = 1\n"),
        ],
    )?;
    let note = "note: Tersely cannot parse the syntax of sub/a.py, so it read no comment of the file";
    for args in [&[][..], &["--fix"][..]] {
        let run = run_check(repo.path(), args)?;
        assert_eq!((run.code, run.stdout.as_str()), (0, ""), "{args:?}");
        assert_eq!(run.stderr.lines().filter(|line| *line == note).count(), 1, "{args:?}: {}", run.stderr);
    }
    Ok(())
}

#[test]
fn skipped_files_notes_no_warn_ignored_and_empty_check() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_files(
        temp_dir.path(),
        &[(".tersely.toml", "exclude = [\"sub/*\"]\n"), ("sub/b.py", BAD_PY), ("c.py", BAD_PY)],
    )?;
    let run = run_check(temp_dir.path(), &["sub/b.py"])?;
    assert_eq!((run.code, run.stdout.as_str()), (0, ""));
    assert_eq!(
        run.stderr.lines().collect::<Vec<_>>(),
        ["note: the configuration excludes sub/b.py, so it is not checked", "note: no file to check"]
    );
    let cli_exclude_run = run_check(temp_dir.path(), &["--exclude", "c.py", "c.py"])?;
    assert_eq!(cli_exclude_run.code, 0);
    assert!(
        cli_exclude_run.stderr.contains("note: the configuration excludes c.py, so it is not checked"),
        "{}",
        cli_exclude_run.stderr
    );

    let unsupported_dir = tempfile::tempdir()?;
    git_init(unsupported_dir.path())?;
    write_files(unsupported_dir.path(), &[("notes.txt", "should\n"), ("b.py", "x = 1\n")])?;
    let note_run = run_check(unsupported_dir.path(), &["notes.txt"])?;
    assert_eq!((note_run.code, note_run.stdout.as_str()), (0, ""));
    assert_eq!(
        note_run.stderr.lines().collect::<Vec<_>>(),
        [
            "note: Tersely does not read notes.txt: it is not Markdown and has no comments that Tersely knows",
            "note: no file to check",
        ]
    );
    let quiet_run =
        run_check(unsupported_dir.path(), &["--no-warn-ignored", "--exclude", "b.py", "notes.txt", "b.py"])?;
    assert_eq!((quiet_run.code, quiet_run.stdout.as_str(), quiet_run.stderr.as_str()), (0, "", ""));

    let only_txt = tempfile::tempdir()?;
    git_init(only_txt.path())?;
    write_file(only_txt.path(), "notes.txt", "x\n")?;
    let empty_run = run_check(only_txt.path(), &[])?;
    assert_eq!((empty_run.code, empty_run.stdout.as_str(), empty_run.stderr.trim()), (0, "", "note: no file to check"));

    let missing_pair = tempfile::tempdir()?;
    git_init(missing_pair.path())?;
    write_file(missing_pair.path(), "a.py", BAD_PY)?;
    let missing_run = run_check(missing_pair.path(), &["a.py", "missing.py"])?;
    assert_eq!((missing_run.code, missing_run.stderr.trim()), (2, "error: missing.py does not exist"));
    Ok(())
}

#[test]
fn stdin_checking_misuse_config_markdown_sentence_and_crlf() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;

    let py_bad_run = run_check_stdin(temp_dir.path(), &["-", "--stdin-filename", "pkg/x.py"], BAD_PY)?;
    assert_eq!(py_bad_run.code, 1, "{}", py_bad_run.stderr);
    assert!(py_bad_run.stdout.starts_with("pkg/x.py:1:8: error: [modals]"), "{}", py_bad_run.stdout);

    let py_clean_run = run_check_stdin(temp_dir.path(), &["-", "--stdin-filename", "x.py"], "x = 1\n")?;
    assert_eq!((py_clean_run.code, py_clean_run.stdout.as_str()), (0, ""));

    let no_name_run = run_check_stdin(temp_dir.path(), &["-"], BAD_PY)?;
    assert_eq!((no_name_run.code, no_name_run.stdout.as_str()), (2, ""));
    assert_eq!(no_name_run.stderr.trim(), "error: reading standard input needs --stdin-filename");

    let no_dash_run = run_check_stdin(temp_dir.path(), &["--stdin-filename", "x.py"], BAD_PY)?;
    assert_eq!((no_dash_run.code, no_dash_run.stdout.as_str()), (2, ""));
    assert!(no_dash_run.stderr.starts_with("error: "), "{}", no_dash_run.stderr);

    let md_run =
        run_check_stdin(temp_dir.path(), &["-", "--stdin-filename", "docs/a.md"], "Do not leave out a step.\n")?;
    assert_eq!(md_run.code, 1, "{}", md_run.stderr);
    assert!(md_run.stdout.starts_with("docs/a.md:1:"), "{}", md_run.stdout);
    assert!(md_run.stdout.contains("[phrasal-verbs]"), "{}", md_run.stdout);

    let markdown_stdout =
        run_check_stdin(temp_dir.path(), &["-", "--stdin-filename", "a.md"], "Does it fail\n")?.stdout;
    let comment_stdout =
        run_check_stdin(temp_dir.path(), &["-", "--stdin-filename", "a.py"], "x = 1\n# Does it fail\n")?.stdout;
    let prefix = "[sentence] the text does not end with a stop (\".\", \"?\", \"!\" or \":\"): write a full";
    assert!(markdown_stdout.contains(prefix), "{markdown_stdout}");
    assert!(comment_stdout.contains(prefix), "{comment_stdout}");
    assert!(!markdown_stdout.contains("comment"), "{markdown_stdout}");
    assert!(comment_stdout.contains("or delete a comment that only repeats the code"), "{comment_stdout}");

    let crlf = "Read the file.\r\n\r\nRead the file. Parse it.\r\n";
    write_file(temp_dir.path(), "a.md", crlf)?;
    let on_disk = run_check(temp_dir.path(), &["a.md"])?;
    let from_stdin = run_check_stdin(temp_dir.path(), &["-", "--stdin-filename", "a.md"], crlf)?;
    assert_eq!(from_stdin.stdout, on_disk.stdout);
    assert!(from_stdin.stdout.contains("a.md:3:16:"), "{}", from_stdin.stdout);
    Ok(())
}

#[test]
fn stdin_follows_configuration_for_its_filename() -> TestResult {
    struct StdinConfigCase<'a> {
        config: &'a str,
        file_name: &'a str,
        expects_silent: bool,
    }

    let cases = [
        StdinConfigCase { config: "severity = {modals = \"suggestion\"}\n", file_name: "x.py", expects_silent: true },
        StdinConfigCase {
            config: "[per-file-severity]\n\"*.py\" = { modals = \"suggestion\" }\n",
            file_name: "x.py",
            expects_silent: true,
        },
        StdinConfigCase {
            config: "[per-file-severity]\n\"*.py\" = { modals = \"suggestion\" }\n",
            file_name: "x.rs",
            expects_silent: false,
        },
        StdinConfigCase { config: "exclude = [\"gen/*\"]\n", file_name: "gen/x.py", expects_silent: true },
        StdinConfigCase { config: "exclude = [\"gen/*\"]\n", file_name: "src/x.py", expects_silent: false },
    ];
    for case in cases {
        let temp_dir = tempfile::tempdir()?;
        git_init(temp_dir.path())?;
        write_file(temp_dir.path(), ".tersely.toml", case.config)?;
        let is_py = std::path::Path::new(case.file_name).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("py"));
        let text = if is_py { BAD_PY.to_string() } else { BAD_PY.replacen("# ", "// ", 1) };
        let run = run_check_stdin(temp_dir.path(), &["-", "--stdin-filename", case.file_name], &text)?;
        assert_eq!(run.code, i32::from(!case.expects_silent), "{} {}: {}", case.config, case.file_name, run.stderr);
        assert_eq!(run.stdout.is_empty(), case.expects_silent, "{} {}: {}", case.config, case.file_name, run.stdout);
    }
    Ok(())
}

#[test]
fn config_resolves_from_git_root_or_nearest_outside_git() -> TestResult {
    let repo = tempfile::tempdir()?;
    git_init(repo.path())?;
    write_files(repo.path(), &[(".tersely.toml", "severity = {modals = \"suggestion\"}\n"), ("sub/b.py", BAD_PY)])?;
    let sub_run = run_check(&repo.path().join("sub"), &[])?;
    assert_eq!((sub_run.code, sub_run.stdout.as_str()), (0, ""), "{}", sub_run.stderr);

    let outside = tempfile::tempdir()?;
    let ceiling = ceiling_dir(outside.path())?;
    write_files(
        outside.path(),
        &[("pyproject.toml", "[tool.tersely]\nseverity = {modals = \"suggestion\"}\n"), ("sub/deeper/b.py", BAD_PY)],
    )?;
    let deeper = outside.path().join("sub/deeper");
    let inherited = run_check_outside_git(&deeper, &ceiling, &[])?;
    assert_eq!((inherited.code, inherited.stdout.as_str()), (0, ""), "{}", inherited.stderr);

    write_file(outside.path(), "sub/.tersely.toml", "line-length = 100\n")?;
    let overridden = run_check_outside_git(&deeper, &ceiling, &[])?;
    assert_eq!(overridden.code, 1, "{}", overridden.stderr);
    assert!(overridden.stdout.contains("error: [modals]"), "{}", overridden.stdout);
    Ok(())
}

fn nested_rules(files: &[(&str, &str)], args: &[&str]) -> TestResult<Vec<(String, String)>> {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_files(temp_dir.path(), files)?;
    let run = run_check(temp_dir.path(), args)?;
    assert!(run.code == 0 || run.code == 1, "{}", run.stderr);
    Ok(parse_findings(&run.stdout)?.into_iter().map(|finding| (finding.path, finding.rule)).collect())
}

#[test]
fn nested_configurations_extend_globs_and_flags() -> TestResult {
    let standalone = [
        (".tersely.toml", "severity = {semicolon = \"suggestion\"}\n"),
        ("a.py", "x = 1\n# One; it may be.\n"),
        ("sub/.tersely.toml", "severity = {modals = \"suggestion\"}\n"),
        ("sub/b.py", "x = 1\n# One; it may be.\n"),
        ("sub/deep/c.py", "x = 1\n# One; it may be.\n"),
    ];
    assert_eq!(
        nested_rules(&standalone, &[])?,
        [
            ("a.py".to_string(), "modals".to_string()),
            ("sub/b.py".to_string(), "semicolon".to_string()),
            ("sub/deep/c.py".to_string(), "semicolon".to_string()),
        ]
    );

    let extended = [
        (".tersely.toml", "severity = {semicolon = \"suggestion\"}\nline-length = 40\n"),
        ("sub/.tersely.toml", "extend = \"../.tersely.toml\"\nline-length = 120\n"),
        ("sub/b.py", "x = 1\n# One; it may be, and the line is longer than forty columns.\n"),
    ];
    assert_eq!(nested_rules(&extended, &[])?, [("sub/b.py".to_string(), "modals".to_string())]);

    let globs = [
        (
            "sub/.tersely.toml",
            "exclude = [\"gen/*\"]\n[per-file-severity]\n\"tests/*\" = { modals = \"suggestion\" }\n",
        ),
        ("sub/gen/a.py", "x = 1\n# It may be.\n"),
        ("sub/tests/b.py", "x = 1\n# It may be.\n"),
        ("gen/c.py", "x = 1\n# It may be.\n"),
    ];
    assert_eq!(nested_rules(&globs, &[])?, [("gen/c.py".to_string(), "modals".to_string())]);

    let no_table = [
        (".tersely.toml", "severity = {modals = \"suggestion\"}\n"),
        ("sub/pyproject.toml", "[project]\nname = \"sub\"\n"),
        ("sub/b.py", "x = 1\n# It may be.\n"),
    ];
    assert_eq!(nested_rules(&no_table, &[])?, Vec::<(String, String)>::new());

    let isolated = [
        (".tersely.toml", ""),
        ("sub/.tersely.toml", "severity = {modals = \"suggestion\"}\n"),
        ("sub/b.py", "x = 1\n# It may be.\n"),
    ];
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_files(temp_dir.path(), &isolated[1..])?;
    assert_eq!(parse_findings(&run_check(temp_dir.path(), &[])?.stdout)?, Vec::new());
    let isolated_findings: Vec<_> = parse_findings(&run_check(temp_dir.path(), &["--isolated"])?.stdout)?
        .into_iter()
        .map(|finding| (finding.path, finding.rule))
        .collect();
    assert_eq!(isolated_findings, [("sub/b.py".to_string(), "modals".to_string())]);
    let shown = parse_json(&run_check(temp_dir.path(), &["--show-settings", "sub/b.py"])?.stdout)?;
    assert!(shown["file"].as_str().is_some_and(|path| Path::new(path).ends_with("sub/.tersely.toml")), "{shown}");
    assert_eq!(shown["severity"], serde_json::json!({"modals": "suggestion"}));

    let bad_dir = tempfile::tempdir()?;
    git_init(bad_dir.path())?;
    write_files(
        bad_dir.path(),
        &[("sub/.tersely.toml", "severity = {NoSuchRule = \"suggestion\"}\n"), ("sub/b.py", "x = 1\n")],
    )?;
    let bad_run = run_check(bad_dir.path(), &[])?;
    assert_eq!(bad_run.code, 2);
    assert!(bad_run.stderr.contains("NoSuchRule"), "{}", bad_run.stderr);
    Ok(())
}

#[test]
fn source_text_checks_entities_code_name_and_token_ignores() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_files(
        temp_dir.path(),
        &[
            ("a.md", "# T\n\nOne&emsp;two&nbsp;three stay apart.\n\nThe arrow → points right.\n"),
            ("b.md", "# T\n\nThe macro __VA_ARGS__ holds the rest.\n"),
            ("a.cpp", "// The macro __VA_ARGS__ holds the rest.\nint x;\n"),
        ],
    )?;
    let run = run_check(temp_dir.path(), &["--min-severity", "suggestion", "a.md", "b.md", "a.cpp"])?;
    let items = parse_findings(&run.stdout)?;
    let ascii: Vec<_> = items
        .iter()
        .filter(|finding| finding.path == "a.md" && finding.rule == "ascii")
        .map(|finding| finding.line_number)
        .collect();
    assert_eq!(ascii, [5]);
    let mut va_args: Vec<_> = items
        .iter()
        .filter(|finding| finding.rule == "code-name")
        .map(|finding| (finding.path.as_str(), finding.column, finding.message.as_str()))
        .collect();
    va_args.sort_unstable();
    assert_eq!(
        va_args,
        [
            ("a.cpp", 14, "'__VA_ARGS__' looks like a name of code: mark it as code with backticks"),
            ("b.md", 11, "'__VA_ARGS__' looks like a name of code: mark it as code with backticks"),
        ]
    );

    let token_ignore_dir = tempfile::tempdir()?;
    git_init(token_ignore_dir.path())?;
    write_files(
        token_ignore_dir.path(),
        &[
            ("a.md", "# T\n\nMathOpt would run it.\n\n- MathOpt would run it.\n"),
            (".tersely.toml", "token-ignores = ['\\bMathOpt\\b']\n"),
        ],
    )?;
    let token_ignore_findings: Vec<_> =
        parse_findings(&run_check(token_ignore_dir.path(), &["--min-severity", "suggestion", "a.md"])?.stdout)?
            .into_iter()
            .map(|finding| (finding.line_number, finding.rule))
            .collect();
    assert_eq!(token_ignore_findings, [(3, "modals".to_string()), (5, "modals".to_string())]);
    Ok(())
}

#[test]
fn regex_syntaxes_extract_and_check_comments() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    write_files(
        temp_dir.path(),
        &[
            ("config.toml", "# Configuration note should run\nkey = \"val\"\n"),
            ("ci.yml", "# Runs tests.\n# Missing stop\nname: ci\n"),
            ("Widget.svelte", "<!-- Template comment; bad -->\n<p>Hi</p>\n"),
            (".gitignore", "# Ignored build files\ntarget/\n"),
            ("Dockerfile", "# Build container\nFROM alpine:3.20\n"),
            ("settings.jsonc", "// Editor option; bad\n/* Block note */\n{\"a\": 1}\n"),
        ],
    )?;
    let run = run_check(
        temp_dir.path(),
        &[
            "--format",
            "json",
            "--min-severity",
            "suggestion",
            "config.toml",
            "ci.yml",
            "Widget.svelte",
            ".gitignore",
            "Dockerfile",
            "settings.jsonc",
        ],
    )?;
    assert_eq!(run.code, 1, "{}", run.stderr);
    let json_array = parse_json(&run.stdout)?;
    let reported: Vec<_> = json_array
        .as_array()
        .ok_or("expected JSON array")?
        .iter()
        .map(|entry| {
            Ok((
                entry["path"].as_str().ok_or("missing path")?.to_string(),
                entry["rule"].as_str().ok_or("missing rule")?.to_string(),
            ))
        })
        .collect::<TestResult<Vec<_>>>()?;
    assert!(reported.contains(&("config.toml".to_string(), "modals".to_string())), "{reported:?}");
    assert!(reported.contains(&("ci.yml".to_string(), "sentence".to_string())), "{reported:?}");
    assert!(reported.contains(&("Widget.svelte".to_string(), "semicolon".to_string())), "{reported:?}");
    assert!(reported.contains(&(".gitignore".to_string(), "sentence".to_string())), "{reported:?}");
    assert!(reported.contains(&("Dockerfile".to_string(), "sentence".to_string())), "{reported:?}");
    assert!(reported.contains(&("settings.jsonc".to_string(), "semicolon".to_string())), "{reported:?}");
    assert!(reported.contains(&("settings.jsonc".to_string(), "sentence".to_string())), "{reported:?}");
    Ok(())
}

#[test]
fn a_file_with_a_nul_byte_is_binary_and_produces_no_finding() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    for (name, text) in [("a.md", "This should trigger; here.\n"), ("a.py", "# This should trigger; here.\n")] {
        write_file(temp_dir.path(), name, text)?;
        assert_ne!(run_check(temp_dir.path(), &[name])?.stdout, "", "{name}");
        write_file(temp_dir.path(), name, &format!("{text}\0"))?;
        let run = run_check(temp_dir.path(), &[name])?;
        assert_eq!((run.stdout.as_str(), run.code), ("", 0), "{name}: {}", run.stderr);
    }
    Ok(())
}
