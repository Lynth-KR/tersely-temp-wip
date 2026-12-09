// SPDX-License-Identifier: MIT
//! Tests file selection, configuration loading, nested configs, and source text handling.

use std::collections::BTreeSet;

use crate::common::{
    TestResult, ceiling_dir, git_init, git_run, parse_findings, parse_json, path_str, run_check, run_check_outside_git,
    run_check_stdin, run_cli_outside_git, write_file, write_files,
};

const BAD_PY: &str = "# This should trigger.\nx = 1\n";

fn make_bad_repo(pyproject: Option<&str>) -> TestResult<tempfile::TempDir> {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_file(tmp.path(), "bad.py", BAD_PY)?;
    if let Some(cfg) = pyproject {
        write_file(tmp.path(), "pyproject.toml", cfg)?;
    }
    Ok(tmp)
}

#[test]
fn outside_git_repository_without_a_path_checks_the_current_folder() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let ceiling = ceiling_dir(tmp.path())?;
    let clean = run_check_outside_git(tmp.path(), &ceiling, &[])?;
    assert_eq!(clean.code, 0, "{}", clean.stderr);
    assert_eq!(clean.stderr.trim(), "note: no file to check");

    write_file(tmp.path(), "bad.py", BAD_PY)?;
    let dirty = run_check_outside_git(tmp.path(), &ceiling, &[])?;
    assert_eq!(dirty.code, 1, "{}", dirty.stderr);
    assert!(dirty.stdout.contains("bad.py:1:8: error: [Modals]"), "{}", dirty.stdout);
    Ok(())
}

#[test]
fn pyproject_tool_not_a_table_is_an_error() -> TestResult {
    for (text, key) in [("tool = \"x\"\n", "tool"), ("[tool]\ntersely = \"x\"\n", "tersely")] {
        let tmp = make_bad_repo(Some(text))?;
        let proc = run_check(tmp.path(), &[])?;
        assert_eq!(proc.code, 2, "{}", proc.stderr);
        assert!(proc.stderr.contains("pyproject.toml"), "{}", proc.stderr);
        assert!(proc.stderr.contains(&format!("{key} = \"x\"")), "{}", proc.stderr);
        assert!(proc.stderr.contains("invalid type: string \"x\""), "{}", proc.stderr);
    }
    Ok(())
}

#[test]
fn missing_path_is_an_error_while_staged_file_passes() -> TestResult {
    let tmp = make_bad_repo(None)?;
    write_file(tmp.path(), "notes.md", "# Notes\n")?;
    git_run(tmp.path(), &["add", "notes.md"])?;

    let missing = run_check(tmp.path(), &["missing.py"])?;
    assert_eq!(missing.code, 2, "{}", missing.stderr);
    assert_eq!(missing.stderr.trim(), "error: missing.py does not exist");

    let ok = run_check(tmp.path(), &["notes.md"])?;
    assert_eq!(ok.code, 0, "{}", ok.stderr);
    Ok(())
}

#[test]
fn folder_yields_files_with_space_or_quote_in_name() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    let names = ["a b.py", "a\"b.py"];
    for name in names {
        write_file(tmp.path(), name, "x = 1\n")?;
    }
    git_run(tmp.path(), &["add", "."])?;
    git_run(tmp.path(), &["commit", "-qm", "init"])?;
    for name in names {
        write_file(tmp.path(), name, "x = 1\n# This should trigger.\n")?;
    }
    let proc = run_check(tmp.path(), &[])?;
    assert_eq!(proc.code, 1, "{}", proc.stderr);
    for name in names {
        assert!(proc.stdout.contains(&format!("{name}:2:")), "{}", proc.stdout);
    }
    Ok(())
}

#[test]
fn pyproject_exclude_and_cli_exclude_work_and_bad_exclude_errors() -> TestResult {
    let tmp = make_bad_repo(None)?;
    assert_eq!(run_check(tmp.path(), &[])?.code, 1);
    write_file(tmp.path(), "pyproject.toml", "[tool.tersely]\nexclude = [\"bad.py\"]\n")?;
    assert_eq!(run_check(tmp.path(), &[])?.code, 0);

    let combined = make_bad_repo(Some("[tool.tersely]\nexclude = [\"other.py\"]\n"))?;
    write_file(combined.path(), "other.py", "# This should trigger.\n")?;
    assert_eq!(run_check(combined.path(), &[])?.code, 1);
    assert_eq!(run_check(combined.path(), &["--exclude", "bad.py"])?.code, 0);

    let plain = make_bad_repo(Some("[project]\nname = \"x\"\n"))?;
    assert_eq!(run_check(plain.path(), &[])?.code, 1);

    for value in ["\"bad.py\"", "[1, 2]"] {
        let bad = make_bad_repo(Some(&format!("[tool.tersely]\nexclude = {value}\n")))?;
        let proc = run_check(bad.path(), &[])?;
        assert_eq!(proc.code, 2, "{}", proc.stderr);
        assert!(proc.stderr.contains("pyproject.toml"), "{}", proc.stderr);
        assert!(proc.stderr.contains(&format!("exclude = {value}")), "{}", proc.stderr);
        assert!(proc.stderr.contains("invalid type"), "{}", proc.stderr);
    }
    Ok(())
}

#[test]
fn output_carries_rule_ids_and_directive_suppresses_finding() -> TestResult {
    let tmp = make_bad_repo(None)?;
    let proc = run_check(tmp.path(), &[])?;
    assert_eq!(proc.code, 1);
    assert!(proc.stdout.contains("bad.py:1:8: error: [Modals] the modal verb \"should\""), "{}", proc.stdout);

    let suppressed =
        "# tersely: ignore-next-line[Modals] the sample quotes a style guide\n# This should trigger.\nx = 1\n";
    write_file(tmp.path(), "bad.py", suppressed)?;
    let ok = run_check(tmp.path(), &[])?;
    assert_eq!(ok.code, 0, "{}", ok.stderr);
    assert_eq!(ok.stderr, "");
    Ok(())
}

#[test]
fn per_file_severity_and_tersely_toml_precedence() -> TestResult {
    let tmp = make_bad_repo(None)?;
    let config = "[per-file-severity]\n\"bad.py\" = { Modals = \"suggestion\" }\n\"sub/*\" = { Modals = \"suggestion\", Semicolon = \"suggestion\" }\n";
    write_files(
        tmp.path(),
        &[
            (".tersely.toml", config),
            ("other.py", "# This should trigger; here.\n"),
            ("sub/c.py", "# This should trigger; here.\n"),
        ],
    )?;
    let proc = run_check(tmp.path(), &[])?;
    assert_eq!(proc.code, 1);
    assert!(!proc.stdout.contains("bad.py"), "{}", proc.stdout);
    assert!(!proc.stdout.contains("sub/c.py"), "{}", proc.stdout);
    assert!(proc.stdout.contains("other.py:1:8: error: [Modals]"), "{}", proc.stdout);
    assert!(proc.stdout.contains("other.py:1:22: error: [Semicolon]"), "{}", proc.stdout);
    let all = run_check(tmp.path(), &["--min-severity", "suggestion"])?;
    assert!(all.stdout.contains("bad.py:1:8: suggestion: [Modals]"), "{}", all.stdout);
    assert!(all.stdout.contains("sub/c.py:1:22: suggestion: [Semicolon]"), "{}", all.stdout);

    let pyproj = make_bad_repo(Some("[tool.tersely.per-file-severity]\n\"*.py\" = { Modals = \"suggestion\" }\n"))?;
    assert_eq!(run_check(pyproj.path(), &[])?.code, 0);

    let precedence = make_bad_repo(Some("[tool.tersely]\nexclude = [\"bad.py\"]\n"))?;
    assert_eq!(run_check(precedence.path(), &[])?.code, 0);
    write_file(precedence.path(), ".tersely.toml", "trailers = []\n")?;
    assert_eq!(run_check(precedence.path(), &[])?.code, 1);
    write_file(precedence.path(), ".tersely.toml", "exclude = [\"bad.py\"]\n")?;
    write_file(precedence.path(), "pyproject.toml", "[tool.tersely\n")?;
    assert_eq!(run_check(precedence.path(), &[])?.code, 0);
    Ok(())
}

#[test]
fn the_option_ignore_is_gone() -> TestResult {
    let tmp = make_bad_repo(None)?;
    let proc = run_check(tmp.path(), &["--ignore", "Modals"])?;
    assert_eq!(proc.code, 2, "{}", proc.stderr);
    assert!(proc.stderr.contains("unexpected argument '--ignore'"), "{}", proc.stderr);
    Ok(())
}

#[test]
fn configuration_has_one_loader_for_trailers_too() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_files(
        tmp.path(),
        &[
            (".tersely.toml", "trailers = [\"Jira\"]\n"),
            ("pyproject.toml", "[tool.tersely]\ntrailers = [\"Team\"]\n"),
            ("msg.txt", "feat: add loader\n\nJira: missing stop\n"),
        ],
    )?;
    let shown = parse_json(&run_check(tmp.path(), &["--show-settings"])?.stdout)?;
    assert_eq!(shown["trailers"], serde_json::json!(["Jira"]));

    let msg_ok = run_cli_outside_git(tmp.path(), &ceiling_dir(tmp.path())?, &["check-msg", "msg.txt"])?;
    assert_eq!(msg_ok.code, 0, "{}", msg_ok.stderr);

    write_file(tmp.path(), ".tersely.toml", "per-file-severity = {\"*.py\" = {Nope = \"warning\"}}\n")?;
    let msg_bad = run_cli_outside_git(tmp.path(), &ceiling_dir(tmp.path())?, &["check-msg", "msg.txt"])?;
    assert_eq!(msg_bad.code, 2, "{}", msg_bad.stderr);
    assert!(msg_bad.stderr.contains("Nope"), "{}", msg_bad.stderr);
    Ok(())
}

#[test]
fn bad_configuration_is_an_error() -> TestResult {
    let cases = [
        ("unknown = 1\n", "unknown field `unknown`"),
        ("exclude = 1\n", "exclude"),
        ("trailers = [1]\n", "trailers"),
        ("select = [\"Modals\"]\n", "select in"),
        ("select = [\"Modals\"]\n", "is removed: a project takes every rule"),
        ("ignore = [\"Modals\"]\n", "is removed: no setting turns a rule off"),
        ("ignore = \"Modals\"\n", "is removed: no setting turns a rule off"),
        ("per-file-ignores = {\"*.py\" = [\"Modals\"]}\n", "in `per-file-severity`"),
        ("per-file-ignores = [\"a\"]\n", "in `per-file-severity`"),
        ("per-file-severity = [\"a\"]\n", "per-file-severity"),
        ("per-file-severity = {\"*.py\" = \"Modals\"}\n", "per-file-severity"),
        ("per-file-severity = {\"*.py\" = [\"Modals\"]}\n", "per-file-severity"),
        ("per-file-severity = {\"*.py\" = {NoSuchRule = \"warning\"}}\n", "unknown rule \"NoSuchRule\" for \"*.py\""),
        ("per-file-severity = {\"*.py\" = {Suppression = \"warning\"}}\n", "unknown rule \"Suppression\""),
        (
            "per-file-severity = {\"*.py\" = {Modals = \"off\"}}\n",
            "unknown variant `off`, expected one of `suggestion`, `warning`, `error`",
        ),
        ("severity = {Modals = \"off\"}\n", "unknown variant `off`, expected one of `suggestion`, `warning`, `error`"),
        ("severity = {NoSuchRule = \"suggestion\"}\n", "unknown rule \"NoSuchRule\""),
        ("severity = {Suppression = \"suggestion\"}\n", "unknown rule \"Suppression\""),
        ("severity = [\"Modals\"]\n", "invalid type: sequence, expected a map"),
        ("severity = {NoSuchRule = \"warning\"}\n", "unknown rule \"NoSuchRule\" in"),
        ("severity = {Suppression = \"warning\"}\n", "unknown rule \"Suppression\""),
        ("severity = {Modals = 1}\n", "wanted string or table"),
        (
            "severity = {Modals = \"fatal\"}\n",
            "unknown variant `fatal`, expected one of `suggestion`, `warning`, `error`",
        ),
        ("min-severity = \"fatal\"\n", "unknown variant `fatal`"),
        ("warn = [\"Modals\"]\n", "unknown field `warn`"),
        ("line-length = \"120\"\n", "invalid type: string \"120\", expected a positive integer"),
        ("line-length = 0\n", "invalid value: integer `0`, expected a positive integer"),
        ("line-length = true\n", "invalid type: boolean `true`, expected a positive integer"),
        ("line-length = -1\n", "invalid value: integer `-1`, expected a positive integer"),
        ("line-length = 1.5\n", "invalid type: floating point `1.5`, expected a positive integer"),
        ("markdown-line-length = 0\n", "invalid value: integer `0`, expected a positive integer"),
        ("markdown-line-length = true\n", "invalid type: boolean `true`, expected a positive integer"),
    ];
    for (text, message) in cases {
        for (name, body) in [(".tersely.toml", text.to_string()), ("pyproject.toml", format!("[tool.tersely]\n{text}"))]
        {
            let tmp = make_bad_repo(None)?;
            write_file(tmp.path(), name, &body)?;
            let proc = run_check(tmp.path(), &[])?;
            assert_eq!(proc.code, 2, "{name} {text}: {}", proc.stderr);
            assert!(proc.stderr.contains(message), "{name} {text}: {}", proc.stderr);
            assert!(proc.stderr.contains(name), "{name} {text}: {}", proc.stderr);
            let key = text.split([' ', '=']).next().unwrap_or(text);
            assert!(proc.stderr.contains(key), "{name} {text}: {}", proc.stderr);
        }
    }
    Ok(())
}

#[test]
fn severity_and_line_length_config_options() -> TestResult {
    let text = "# This should trigger; here.\n# tersely: ignore-next-line[Semicolon] the sample quotes a style guide\n# One; two.\n";
    for (name, body) in [
        (".tersely.toml", "severity = {Modals = \"suggestion\"}\n"),
        ("pyproject.toml", "[tool.tersely]\nseverity = {Modals = \"suggestion\"}\n"),
    ] {
        let tmp = make_bad_repo(None)?;
        write_files(tmp.path(), &[(name, body), ("bad.py", text), ("sub.py", "# This should trigger.\n")])?;
        let proc = run_check(tmp.path(), &[])?;
        assert_eq!(proc.code, 1, "{}", proc.stderr);
        assert!(!proc.stdout.contains("[Modals]"), "{}", proc.stdout);
        assert!(proc.stdout.contains("bad.py:1:22: error: [Semicolon]"), "{}", proc.stdout);
        assert!(!proc.stdout.contains("bad.py:3"), "{}", proc.stdout);
        assert!(!proc.stdout.contains("sub.py"), "{}", proc.stdout);
    }

    let tmp_both = make_bad_repo(None)?;
    write_files(
        tmp_both.path(),
        &[
            (
                ".tersely.toml",
                "severity = {Modals = \"suggestion\"}\n[per-file-severity]\n\"bad.py\" = { Semicolon = \"suggestion\" }\n",
            ),
            ("bad.py", text),
        ],
    )?;
    assert_eq!(run_check(tmp_both.path(), &[])?.code, 0);

    for (name, body) in [
        (".tersely.toml", "severity = {Modals = \"warning\"}\n"),
        ("pyproject.toml", "[tool.tersely.severity]\nModals = \"warning\"\n"),
    ] {
        let tmp = make_bad_repo(None)?;
        write_file(tmp.path(), name, body)?;
        let warn = run_check(tmp.path(), &[])?;
        assert_eq!(warn.code, 0, "{}", warn.stderr);
        assert!(warn.stdout.contains("bad.py:1:8: warning: [Modals] the modal verb \"should\""), "{}", warn.stdout);
        write_file(tmp.path(), "bad.py", "# This should trigger; here.\n")?;
        let err = run_check(tmp.path(), &[])?;
        assert_eq!(err.code, 1, "{}", err.stderr);
        assert!(err.stdout.contains("bad.py:1:22: error: [Semicolon]"), "{}", err.stdout);
        assert!(err.stdout.contains("bad.py:1:8: warning: [Modals]"), "{}", err.stdout);
    }

    let len = make_bad_repo(None)?;
    write_files(
        len.path(),
        &[(".tersely.toml", "line-length = 30\n"), ("bad.py", "# One two three four five six seven.\n")],
    )?;
    let long = run_check(len.path(), &[])?;
    assert_eq!(long.code, 1);
    assert!(
        long.stdout.contains("bad.py:1:1: error: [LineLength] a line of 36 columns, more than 30"),
        "{}",
        long.stdout
    );
    Ok(())
}

/// The place of a finding: path, line, column and rule.
type Place = (String, usize, usize, String);

/// The findings of `args`, as `(path, line, column, rule)` and the severity of each, with the exit code.
fn findings_with_severity(files: &[(&str, &str)], args: &[&str]) -> TestResult<(i32, Vec<(Place, String)>)> {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_files(tmp.path(), files)?;
    let proc = run_check(tmp.path(), args)?;
    assert!(proc.code <= 1, "{}", proc.stderr);
    let found = parse_findings(&proc.stdout)?;
    Ok((proc.code, found.into_iter().map(|f| ((f.path, f.line, f.column, f.rule), f.severity)).collect()))
}

#[test]
fn no_setting_removes_a_finding_and_the_lowest_level_keeps_it() -> TestResult {
    let long = format!("# {}\nx = 1\n", "word ".repeat(25));
    let files = [
        ("a.py", "# This should trigger; here.\n# tersely: ignore[Modals]\nx = 1\n"),
        ("b.md", "You should go; now.\n\nRead the file. Parse it.\n"),
        ("sub/c.py", long.as_str()),
    ];
    let args = ["--min-severity", "suggestion"];
    let (_, plain) = findings_with_severity(&files, &args)?;
    let rules: BTreeSet<&str> = plain.iter().map(|((.., rule), _)| rule.as_str()).collect();
    assert!(rules.len() >= 4 && rules.contains("Suppression"), "{rules:?}");

    let lowered: Vec<String> =
        rules.iter().filter(|rule| **rule != "Suppression").map(|rule| format!("{rule} = \"suggestion\"")).collect();
    let lowest = lowered.join(", ");
    let configs = [
        format!("severity = {{{lowest}}}\n"),
        format!("[per-file-severity]\n\"*\" = {{{lowest}}}\n"),
        format!("[per-file-severity]\n\"*.py\" = {{{lowest}}}\n\"*.md\" = {{{lowest}}}\n"),
    ];
    let key = |found: &[(Place, String)]| -> BTreeSet<Place> { found.iter().map(|(place, _)| place.clone()).collect() };
    for config in configs {
        let mut with_config = files.to_vec();
        with_config.push((".tersely.toml", config.as_str()));
        let (code, lowered_found) = findings_with_severity(&with_config, &args)?;
        let kept = key(&lowered_found);
        assert_eq!(key(&plain), kept, "{config}");
        for ((_, _, _, rule), level) in &lowered_found {
            let expected = if rule == "Suppression" { "error" } else { "suggestion" };
            assert_eq!(level, expected, "{config}: {rule}");
        }
        // `Suppression` stays an error, so the exit status still says so.
        assert_eq!(code, 1, "{config}");
    }
    Ok(())
}

#[test]
fn per_file_severity_changes_the_level_of_the_files_that_its_glob_matches_and_only_those() -> TestResult {
    let files = [
        ("a.py", "# This should trigger.\n"),
        ("sub/b.py", "# This should trigger.\n"),
        ("c.rs", "// This should trigger.\n"),
        ("d.md", "You should go.\n"),
    ];
    let level_of = |config: &str| -> TestResult<Vec<(String, String)>> {
        let mut with_config = files.to_vec();
        with_config.push((".tersely.toml", config));
        let (_, found) = findings_with_severity(&with_config, &["--min-severity", "suggestion"])?;
        Ok(found.into_iter().map(|((path, ..), level)| (path, level)).collect())
    };
    let level = |path: &str, severity: &str| (path.to_string(), severity.to_string());
    assert_eq!(
        level_of("[per-file-severity]\n\"*.py\" = { Modals = \"warning\" }\n")?,
        [level("a.py", "warning"), level("c.rs", "error"), level("d.md", "error"), level("sub/b.py", "warning")]
    );
    assert_eq!(
        level_of("[per-file-severity]\n\"sub/*\" = { Modals = \"suggestion\" }\n")?,
        [level("a.py", "error"), level("c.rs", "error"), level("d.md", "error"), level("sub/b.py", "suggestion")]
    );
    // It overrides the `severity` of the project for the files that it matches.
    assert_eq!(
        level_of("severity = { Modals = \"warning\" }\n[per-file-severity]\n\"*.md\" = { Modals = \"error\" }\n")?,
        [level("a.py", "warning"), level("c.rs", "warning"), level("d.md", "error"), level("sub/b.py", "warning")]
    );
    // Of two globs that match one file and set one rule, the glob that the file writes later wins.
    for (config, in_sub) in [
        (
            "[per-file-severity]\n\"*.py\" = { Modals = \"suggestion\" }\n\"sub/*\" = { Modals = \"warning\" }\n",
            "warning",
        ),
        (
            "[per-file-severity]\n\"sub/*\" = { Modals = \"warning\" }\n\"*.py\" = { Modals = \"suggestion\" }\n",
            "suggestion",
        ),
    ] {
        assert_eq!(
            level_of(config)?,
            [level("a.py", "suggestion"), level("c.rs", "error"), level("d.md", "error"), level("sub/b.py", in_sub)]
        );
    }
    Ok(())
}

#[test]
fn select_filters_the_output_and_the_exit_status_and_changes_no_severity() -> TestResult {
    let files = [
        (".tersely.toml", "severity = { Modals = \"warning\" }\n"),
        ("a.py", "# This should trigger; here.\n# tersely: ignore[Semicolon]\nx = 1\n"),
    ];
    let shown = |args: &[&str]| -> TestResult<(i32, Vec<(String, String)>)> {
        let (code, found) = findings_with_severity(&files, args)?;
        Ok((code, found.into_iter().map(|((.., rule), level)| (rule, level)).collect()))
    };
    let pair = |rule: &str, level: &str| (rule.to_string(), level.to_string());
    let all = shown(&[])?;
    assert_eq!(all.0, 1);
    assert_eq!(all.1, [pair("Modals", "warning"), pair("Semicolon", "error"), pair("Suppression", "error")]);
    // A rule that `--select` does not name shows no finding and fails no check, and no rule changes its level.
    assert_eq!(shown(&["--select", "Modals"])?, (1, vec![pair("Modals", "warning"), pair("Suppression", "error")]));
    let (code, found) =
        findings_with_severity(&[files[0], ("a.py", "# This should trigger; here.\n")], &["--select", "Modals"])?;
    assert_eq!(code, 0);
    assert_eq!(
        found.into_iter().map(|((.., rule), level)| (rule, level)).collect::<Vec<_>>(),
        [pair("Modals", "warning")]
    );
    let (code, found) =
        findings_with_severity(&[files[0], ("a.py", "# This should trigger; here.\n")], &["--select", "Semicolon"])?;
    assert_eq!(code, 1);
    assert_eq!(
        found.into_iter().map(|((.., rule), level)| (rule, level)).collect::<Vec<_>>(),
        [pair("Semicolon", "error")]
    );
    Ok(())
}

#[test]
fn file_selection_gitignored_outside_repo_and_relative_paths() -> TestResult {
    let gitignored = tempfile::tempdir()?;
    git_init(gitignored.path())?;
    write_files(gitignored.path(), &[(".gitignore", "build/\n"), ("build/c.py", BAD_PY)])?;
    assert_eq!(run_check(gitignored.path(), &[])?.code, 0);
    let named = run_check(gitignored.path(), &["build/c.py"])?;
    assert_eq!(named.code, 1, "{}", named.stderr);
    assert!(named.stdout.contains("build/c.py:1:8: error: [Modals]"), "{}", named.stdout);

    let repo = tempfile::tempdir()?;
    let other = tempfile::tempdir()?;
    git_init(repo.path())?;
    write_file(other.path(), "d.py", BAD_PY)?;
    let ext = run_check(repo.path(), &[path_str(&other.path().join("d.py"))?])?;
    assert_eq!(ext.code, 1, "{}", ext.stderr);
    assert!(ext.stdout.contains("error: [Modals]"), "{}", ext.stdout);

    let out = tempfile::tempdir()?;
    let ceiling = ceiling_dir(out.path())?;
    write_files(out.path(), &[("e.py", BAD_PY), ("src/f.py", BAD_PY), (".hidden/g.py", BAD_PY), ("ok.py", "x = 1\n")])?;
    let single = run_check_outside_git(out.path(), &ceiling, &["e.py"])?;
    assert_eq!(single.code, 1);
    assert_eq!(parse_findings(&single.stdout)?.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["e.py"]);

    let dot = run_check_outside_git(out.path(), &ceiling, &["."])?;
    let dot_paths: BTreeSet<_> = parse_findings(&dot.stdout)?.into_iter().map(|f| f.path).collect();
    assert_eq!(dot_paths, BTreeSet::from(["e.py".to_string(), "src/f.py".to_string()]));

    let sub_out = run_check_outside_git(out.path(), &ceiling, &["src"])?;
    assert_eq!(parse_findings(&sub_out.stdout)?.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["src/f.py"]);

    let rel = tempfile::tempdir()?;
    git_init(rel.path())?;
    write_files(rel.path(), &[("a.py", BAD_PY), ("sub/b.py", BAD_PY)])?;
    let sub_default = run_check(&rel.path().join("sub"), &[])?;
    assert_eq!(sub_default.code, 1);
    assert_eq!(parse_findings(&sub_default.stdout)?.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["b.py"]);

    let sub_both = run_check(&rel.path().join("sub"), &["../a.py", "b.py"])?;
    assert_eq!(sub_both.code, 1);
    let both_paths: BTreeSet<_> = parse_findings(&sub_both.stdout)?.into_iter().map(|f| f.path).collect();
    assert_eq!(both_paths, BTreeSet::from(["../a.py".to_string(), "b.py".to_string()]));
    Ok(())
}

#[test]
fn skipped_files_notes_no_warn_ignored_and_empty_check() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_files(tmp.path(), &[(".tersely.toml", "exclude = [\"sub/*\"]\n"), ("sub/b.py", BAD_PY), ("c.py", BAD_PY)])?;
    let proc = run_check(tmp.path(), &["sub/b.py"])?;
    assert_eq!((proc.code, proc.stdout.as_str()), (0, ""));
    assert_eq!(
        proc.stderr.lines().collect::<Vec<_>>(),
        ["note: the configuration excludes sub/b.py, so it is not checked", "note: no file to check"]
    );
    let cli_excl = run_check(tmp.path(), &["--exclude", "c.py", "c.py"])?;
    assert_eq!(cli_excl.code, 0);
    assert!(
        cli_excl.stderr.contains("note: the configuration excludes c.py, so it is not checked"),
        "{}",
        cli_excl.stderr
    );

    let unread = tempfile::tempdir()?;
    git_init(unread.path())?;
    write_files(unread.path(), &[("notes.txt", "should\n"), ("b.py", "x = 1\n")])?;
    let note_run = run_check(unread.path(), &["notes.txt"])?;
    assert_eq!((note_run.code, note_run.stdout.as_str()), (0, ""));
    assert_eq!(
        note_run.stderr.lines().collect::<Vec<_>>(),
        [
            "note: Tersely does not read notes.txt: it is not Markdown and has no comments that Tersely knows",
            "note: no file to check",
        ]
    );
    let quiet = run_check(unread.path(), &["--no-warn-ignored", "--exclude", "b.py", "notes.txt", "b.py"])?;
    assert_eq!((quiet.code, quiet.stdout.as_str(), quiet.stderr.as_str()), (0, "", ""));

    let only_txt = tempfile::tempdir()?;
    git_init(only_txt.path())?;
    write_file(only_txt.path(), "notes.txt", "x\n")?;
    let empty = run_check(only_txt.path(), &[])?;
    assert_eq!((empty.code, empty.stdout.as_str(), empty.stderr.trim()), (0, "", "note: no file to check"));

    let missing_pair = tempfile::tempdir()?;
    git_init(missing_pair.path())?;
    write_file(missing_pair.path(), "a.py", BAD_PY)?;
    let miss = run_check(missing_pair.path(), &["a.py", "missing.py"])?;
    assert_eq!((miss.code, miss.stderr.trim()), (2, "error: missing.py does not exist"));
    Ok(())
}

#[test]
fn stdin_checking_misuse_config_markdown_sentence_and_crlf() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;

    let py_bad = run_check_stdin(tmp.path(), &["-", "--stdin-filename", "pkg/x.py"], BAD_PY)?;
    assert_eq!(py_bad.code, 1, "{}", py_bad.stderr);
    assert!(py_bad.stdout.starts_with("pkg/x.py:1:8: error: [Modals]"), "{}", py_bad.stdout);

    let py_clean = run_check_stdin(tmp.path(), &["-", "--stdin-filename", "x.py"], "x = 1\n")?;
    assert_eq!((py_clean.code, py_clean.stdout.as_str()), (0, ""));

    let no_name = run_check_stdin(tmp.path(), &["-"], BAD_PY)?;
    assert_eq!((no_name.code, no_name.stdout.as_str()), (2, ""));
    assert_eq!(no_name.stderr.trim(), "error: reading standard input needs --stdin-filename");

    let no_dash = run_check_stdin(tmp.path(), &["--stdin-filename", "x.py"], BAD_PY)?;
    assert_eq!((no_dash.code, no_dash.stdout.as_str()), (2, ""));
    assert!(no_dash.stderr.starts_with("error: "), "{}", no_dash.stderr);

    let md = run_check_stdin(tmp.path(), &["-", "--stdin-filename", "docs/a.md"], "Do not leave out a step.\n")?;
    assert_eq!(md.code, 1, "{}", md.stderr);
    assert!(md.stdout.starts_with("docs/a.md:1:"), "{}", md.stdout);
    assert!(md.stdout.contains("[PhrasalVerbs]"), "{}", md.stdout);

    let doc_sent = run_check_stdin(tmp.path(), &["-", "--stdin-filename", "a.md"], "Does it fail\n")?.stdout;
    let cmt_sent = run_check_stdin(tmp.path(), &["-", "--stdin-filename", "a.py"], "x = 1\n# Does it fail\n")?.stdout;
    let prefix = "[Sentence] the text does not end with a stop (\".\", \"?\", \"!\" or \":\"): write a full";
    assert!(doc_sent.contains(prefix), "{doc_sent}");
    assert!(cmt_sent.contains(prefix), "{cmt_sent}");
    assert!(!doc_sent.contains("comment"), "{doc_sent}");
    assert!(cmt_sent.contains("or delete a comment that only repeats the code"), "{cmt_sent}");

    let crlf = "Read the file.\r\n\r\nRead the file. Parse it.\r\n";
    write_file(tmp.path(), "a.md", crlf)?;
    let on_disk = run_check(tmp.path(), &["a.md"])?;
    let from_stdin = run_check_stdin(tmp.path(), &["-", "--stdin-filename", "a.md"], crlf)?;
    assert_eq!(from_stdin.stdout, on_disk.stdout);
    assert!(from_stdin.stdout.contains("a.md:3:16:"), "{}", from_stdin.stdout);
    Ok(())
}

#[test]
fn stdin_follows_configuration_for_its_filename() -> TestResult {
    let cases = [
        ("severity = {Modals = \"suggestion\"}\n", "x.py", true),
        ("[per-file-severity]\n\"*.py\" = { Modals = \"suggestion\" }\n", "x.py", true),
        ("[per-file-severity]\n\"*.py\" = { Modals = \"suggestion\" }\n", "x.rs", false),
        ("exclude = [\"gen/*\"]\n", "gen/x.py", true),
        ("exclude = [\"gen/*\"]\n", "src/x.py", false),
    ];
    for (config, name, silent) in cases {
        let tmp = tempfile::tempdir()?;
        git_init(tmp.path())?;
        write_file(tmp.path(), ".tersely.toml", config)?;
        let is_py = std::path::Path::new(name).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("py"));
        let text = if is_py { BAD_PY.to_string() } else { BAD_PY.replacen("# ", "// ", 1) };
        let proc = run_check_stdin(tmp.path(), &["-", "--stdin-filename", name], &text)?;
        assert_eq!(proc.code, i32::from(!silent), "{config} {name}: {}", proc.stderr);
        assert_eq!(proc.stdout.is_empty(), silent, "{config} {name}: {}", proc.stdout);
    }
    Ok(())
}

#[test]
fn config_resolves_from_git_root_or_nearest_outside_git() -> TestResult {
    let repo = tempfile::tempdir()?;
    git_init(repo.path())?;
    write_files(repo.path(), &[(".tersely.toml", "severity = {Modals = \"suggestion\"}\n"), ("sub/b.py", BAD_PY)])?;
    let sub_proc = run_check(&repo.path().join("sub"), &[])?;
    assert_eq!((sub_proc.code, sub_proc.stdout.as_str()), (0, ""), "{}", sub_proc.stderr);

    let outside = tempfile::tempdir()?;
    let ceiling = ceiling_dir(outside.path())?;
    write_files(
        outside.path(),
        &[("pyproject.toml", "[tool.tersely]\nseverity = {Modals = \"suggestion\"}\n"), ("sub/deeper/b.py", BAD_PY)],
    )?;
    let deeper = outside.path().join("sub/deeper");
    let inherited = run_check_outside_git(&deeper, &ceiling, &[])?;
    assert_eq!((inherited.code, inherited.stdout.as_str()), (0, ""), "{}", inherited.stderr);

    write_file(outside.path(), "sub/.tersely.toml", "line-length = 100\n")?;
    let overridden = run_check_outside_git(&deeper, &ceiling, &[])?;
    assert_eq!(overridden.code, 1, "{}", overridden.stderr);
    assert!(overridden.stdout.contains("error: [Modals]"), "{}", overridden.stdout);
    Ok(())
}

fn nested_rules(files: &[(&str, &str)], args: &[&str]) -> TestResult<Vec<(String, String)>> {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_files(tmp.path(), files)?;
    let proc = run_check(tmp.path(), args)?;
    assert!(proc.code == 0 || proc.code == 1, "{}", proc.stderr);
    Ok(parse_findings(&proc.stdout)?.into_iter().map(|f| (f.path, f.rule)).collect())
}

#[test]
fn nested_configurations_extend_globs_and_flags() -> TestResult {
    let standalone = [
        (".tersely.toml", "severity = {Semicolon = \"suggestion\"}\n"),
        ("a.py", "x = 1\n# One; it may be.\n"),
        ("sub/.tersely.toml", "severity = {Modals = \"suggestion\"}\n"),
        ("sub/b.py", "x = 1\n# One; it may be.\n"),
        ("sub/deep/c.py", "x = 1\n# One; it may be.\n"),
    ];
    assert_eq!(
        nested_rules(&standalone, &[])?,
        [
            ("a.py".to_string(), "Modals".to_string()),
            ("sub/b.py".to_string(), "Semicolon".to_string()),
            ("sub/deep/c.py".to_string(), "Semicolon".to_string()),
        ]
    );

    let extended = [
        (".tersely.toml", "severity = {Semicolon = \"suggestion\"}\nline-length = 40\n"),
        ("sub/.tersely.toml", "extend = \"../.tersely.toml\"\nline-length = 120\n"),
        ("sub/b.py", "x = 1\n# One; it may be, and the line is longer than forty columns.\n"),
    ];
    assert_eq!(nested_rules(&extended, &[])?, [("sub/b.py".to_string(), "Modals".to_string())]);

    let globs = [
        (
            "sub/.tersely.toml",
            "exclude = [\"gen/*\"]\n[per-file-severity]\n\"tests/*\" = { Modals = \"suggestion\" }\n",
        ),
        ("sub/gen/a.py", "x = 1\n# It may be.\n"),
        ("sub/tests/b.py", "x = 1\n# It may be.\n"),
        ("gen/c.py", "x = 1\n# It may be.\n"),
    ];
    assert_eq!(nested_rules(&globs, &[])?, [("gen/c.py".to_string(), "Modals".to_string())]);

    let no_table = [
        (".tersely.toml", "severity = {Modals = \"suggestion\"}\n"),
        ("sub/pyproject.toml", "[project]\nname = \"sub\"\n"),
        ("sub/b.py", "x = 1\n# It may be.\n"),
    ];
    assert_eq!(nested_rules(&no_table, &[])?, Vec::<(String, String)>::new());

    let isolated = [
        (".tersely.toml", ""),
        ("sub/.tersely.toml", "severity = {Modals = \"suggestion\"}\n"),
        ("sub/b.py", "x = 1\n# It may be.\n"),
    ];
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_files(tmp.path(), &isolated[1..])?;
    assert_eq!(parse_findings(&run_check(tmp.path(), &[])?.stdout)?, Vec::new());
    let iso_found: Vec<_> = parse_findings(&run_check(tmp.path(), &["--isolated"])?.stdout)?
        .into_iter()
        .map(|f| (f.path, f.rule))
        .collect();
    assert_eq!(iso_found, [("sub/b.py".to_string(), "Modals".to_string())]);
    let shown = parse_json(&run_check(tmp.path(), &["--show-settings", "sub/b.py"])?.stdout)?;
    assert!(shown["file"].as_str().is_some_and(|p| p.ends_with("sub/.tersely.toml")), "{shown}");
    assert_eq!(shown["severity"], serde_json::json!({"Modals": "suggestion"}));

    let bad = tempfile::tempdir()?;
    git_init(bad.path())?;
    write_files(
        bad.path(),
        &[("sub/.tersely.toml", "severity = {NoSuchRule = \"suggestion\"}\n"), ("sub/b.py", "x = 1\n")],
    )?;
    let bad_proc = run_check(bad.path(), &[])?;
    assert_eq!(bad_proc.code, 2);
    assert!(bad_proc.stderr.contains("NoSuchRule"), "{}", bad_proc.stderr);
    Ok(())
}

#[test]
fn source_text_checks_entities_code_name_token_ignores_and_vale_comments() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_files(
        tmp.path(),
        &[
            ("a.md", "# T\n\nOne&emsp;two&nbsp;three stay apart.\n\nThe arrow → points right.\n"),
            ("b.md", "# T\n\nThe macro __VA_ARGS__ holds the rest.\n"),
            ("a.cpp", "// The macro __VA_ARGS__ holds the rest.\nint x;\n"),
        ],
    )?;
    let proc = run_check(tmp.path(), &["--min-severity", "suggestion", "a.md", "b.md", "a.cpp"])?;
    let items = parse_findings(&proc.stdout)?;
    let ascii: Vec<_> = items.iter().filter(|f| f.path == "a.md" && f.rule == "Ascii").map(|f| f.line).collect();
    assert_eq!(ascii, [5]);
    let mut va_args: Vec<_> = items
        .iter()
        .filter(|f| f.rule == "CodeName")
        .map(|f| (f.path.as_str(), f.column, f.message.as_str()))
        .collect();
    va_args.sort_unstable();
    assert_eq!(
        va_args,
        [
            ("a.cpp", 14, "'__VA_ARGS__' looks like a name of code: put it in backticks."),
            ("b.md", 11, "'__VA_ARGS__' looks like a name of code: put it in backticks."),
        ]
    );

    let ti = tempfile::tempdir()?;
    git_init(ti.path())?;
    write_files(
        ti.path(),
        &[
            ("a.md", "# T\n\nMathOpt would run it.\n\n- MathOpt would run it.\n"),
            (".tersely.toml", "token-ignores = ['\\bMathOpt\\b']\n"),
        ],
    )?;
    let ti_items: Vec<_> = parse_findings(&run_check(ti.path(), &["--min-severity", "suggestion", "a.md"])?.stdout)?
        .into_iter()
        .map(|f| (f.line, f.rule))
        .collect();
    assert_eq!(ti_items, [(3, "Modals".to_string()), (5, "Modals".to_string())]);

    let vale = tempfile::tempdir()?;
    git_init(vale.path())?;
    let vale_md = "# T\n\n<!-- vale Tersely.Modals = NO -->\nThe change would help.\n<!-- vale Tersely.Modals = YES -->\n\n<!-- vale off -->\nThe value is computed once.\n<!-- vale on -->\n";
    write_file(vale.path(), "a.md", vale_md)?;
    let vale_items: Vec<_> =
        parse_findings(&run_check(vale.path(), &["--min-severity", "suggestion", "a.md"])?.stdout)?
            .into_iter()
            .map(|f| (f.line, f.rule))
            .collect();
    // A comment of Vale is an HTML comment like any other: it disables no rule, and it is no finding.
    assert_eq!(vale_items, [(4, "Modals".to_string()), (8, "PassiveVoice".to_string())]);
    Ok(())
}

#[test]
fn regex_syntaxes_extract_and_check_comments() -> TestResult {
    let tmp = tempfile::tempdir()?;
    write_files(
        tmp.path(),
        &[
            ("config.toml", "# Configuration note should run\nkey = \"val\"\n"),
            ("ci.yml", "# Runs tests.\n# Missing stop\nname: ci\n"),
            ("Widget.svelte", "<!-- Template comment; bad -->\n<p>Hi</p>\n"),
            ("paper.tex", "% Section note.\n% Missing stop\n\\section{Intro}\n"),
            (".gitignore", "# Ignored build files\ntarget/\n"),
            ("Dockerfile", "# Build container\nFROM alpine:3.20\n"),
            ("settings.jsonc", "// Editor option; bad\n/* Block note */\n{\"a\": 1}\n"),
        ],
    )?;
    let proc = run_check(
        tmp.path(),
        &[
            "--format",
            "json",
            "--min-severity",
            "suggestion",
            "config.toml",
            "ci.yml",
            "Widget.svelte",
            "paper.tex",
            ".gitignore",
            "Dockerfile",
            "settings.jsonc",
        ],
    )?;
    assert_eq!(proc.code, 1, "{}", proc.stderr);
    let arr = parse_json(&proc.stdout)?;
    let found: Vec<_> = arr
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
    assert!(found.contains(&("config.toml".to_string(), "Modals".to_string())), "{found:?}");
    assert!(found.contains(&("ci.yml".to_string(), "Sentence".to_string())), "{found:?}");
    assert!(found.contains(&("Widget.svelte".to_string(), "Semicolon".to_string())), "{found:?}");
    assert!(found.contains(&("paper.tex".to_string(), "Sentence".to_string())), "{found:?}");
    assert!(found.contains(&(".gitignore".to_string(), "Sentence".to_string())), "{found:?}");
    assert!(found.contains(&("Dockerfile".to_string(), "Sentence".to_string())), "{found:?}");
    assert!(found.contains(&("settings.jsonc".to_string(), "Semicolon".to_string())), "{found:?}");
    assert!(found.contains(&("settings.jsonc".to_string(), "Sentence".to_string())), "{found:?}");
    Ok(())
}
