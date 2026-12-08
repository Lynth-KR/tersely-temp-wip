// SPDX-License-Identifier: MIT
//! Tests the hidden subcommand `tersely debug roles`.

use serde_json::Value;

use crate::common::{TestResult, git_init, run_cli, write_file};

/// Runs `tersely debug roles` in a new project that holds `files` and `config`, and returns the rows of the output.
fn rows_of(files: &[(&str, &str)], config: Option<&str>, args: &[&str]) -> TestResult<Vec<Value>> {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    for (name, text) in files {
        write_file(tmp.path(), name, text)?;
    }
    if let Some(toml) = config {
        write_file(tmp.path(), ".tersely.toml", toml)?;
    }
    let mut full = vec!["debug", "roles"];
    full.extend_from_slice(args);
    let run = run_cli(tmp.path(), &full)?;
    assert_eq!(run.code, 0, "{}", run.stderr);
    run.stdout.lines().map(|line| Ok(serde_json::from_str(line)?)).collect()
}

fn row_at(rows: &[Value], line: u64) -> TestResult<&Value> {
    rows.iter().find(|row| row["line"] == line).ok_or_else(|| format!("no row for line {line}").into())
}

#[test]
fn the_command_is_not_in_the_help() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let run = run_cli(tmp.path(), &["--help"])?;
    assert!(!run.stdout.contains("debug"), "{}", run.stdout);
    Ok(())
}

#[test]
fn each_row_of_a_go_doc_comment_has_its_role() -> TestResult {
    let text = "// Package x does things.\n//\n//\tcode here\n//\n// [x]: https://a.b\npackage x\n";
    let rows = rows_of(&[("x.go", text)], None, &["x.go"])?;
    assert_eq!(rows.len(), 5);
    let first = row_at(&rows, 1)?;
    assert_eq!(first["path"], "x.go");
    assert_eq!(first["block"], 0);
    assert_eq!(first["format"], "GoDoc");
    assert_eq!(first["role"], Value::Null);
    assert_eq!(first["source"], "// Package x does things.");
    assert_eq!(first["text"], "Package x does things.");
    assert_eq!(first["markdown"], "Package x does things.");
    assert_eq!(row_at(&rows, 3)?["role"], "code");
    assert_eq!(row_at(&rows, 3)?["markdown"], Value::Null);
    assert_eq!(row_at(&rows, 5)?["role"], "markup");
    Ok(())
}

#[test]
fn a_plain_comment_has_the_format_comment_and_no_role() -> TestResult {
    let rows = rows_of(&[("a.py", "# Plain note.\nx = 1  # trailing\n")], None, &["a.py"])?;
    assert_eq!(rows.len(), 2);
    for (row, block) in rows.iter().zip(0..) {
        assert_eq!(row["format"], "comment");
        assert_eq!(row["role"], Value::Null);
        assert_eq!(row["block"], block);
    }
    assert_eq!(rows[1]["text"], "trailing");
    Ok(())
}

#[test]
fn the_prose_of_a_tag_starts_after_its_head_in_characters() -> TestResult {
    let text = "/** Sum.\n * @param \u{e1} the first\n */\nint f(int a);\n";
    let rows = rows_of(&[("b.cpp", text)], None, &["b.cpp"])?;
    let tag = row_at(&rows, 2)?;
    assert_eq!(tag["format"], "Doxygen");
    assert_eq!(tag["role"], "prose");
    assert_eq!(tag["start"], 13);
    assert_eq!(tag["markdown"], "the first");
    Ok(())
}

const DOCSTRING: &str = "def f(a):\n    \"\"\"Sum a.\n\n    Args:\n        a: first\n    \"\"\"\n";

#[test]
fn a_style_changes_where_the_prose_of_a_docstring_starts() -> TestResult {
    let google = rows_of(&[("a.py", DOCSTRING)], None, &["a.py"])?;
    assert_eq!(row_at(&google, 5)?["start"], 12);
    assert_eq!(row_at(&google, 5)?["markdown"], "first");
    let sphinx = rows_of(&[("a.py", DOCSTRING)], Some("docstring-style = \"sphinx\"\n"), &["a.py"])?;
    assert_eq!(row_at(&sphinx, 5)?["start"], 5);
    assert_eq!(row_at(&sphinx, 5)?["markdown"], "a: first");
    Ok(())
}

#[test]
fn isolated_ignores_the_configuration() -> TestResult {
    let config = Some("docstring-style = \"sphinx\"\n");
    let rows = rows_of(&[("a.py", DOCSTRING)], config, &["a.py", "--isolated"])?;
    assert_eq!(row_at(&rows, 5)?["start"], 12);
    Ok(())
}

#[test]
fn a_config_option_names_the_configuration_file() -> TestResult {
    let files = [("a.py", DOCSTRING), ("other.toml", "docstring-style = \"sphinx\"\n")];
    let rows = rows_of(&files, None, &["a.py", "--config", "other.toml"])?;
    assert_eq!(row_at(&rows, 5)?["start"], 5);
    Ok(())
}

#[test]
fn a_folder_gives_the_rows_of_its_files_and_skips_other_files() -> TestResult {
    let files = [("src/a.py", "# One.\n"), ("src/b.txt", "# Two.\n"), ("src/c.rs", "/// Three.\nfn f() {}\n")];
    let rows = rows_of(&files, None, &["src"])?;
    let paths: Vec<&str> = rows.iter().filter_map(|row| row["path"].as_str()).collect();
    assert_eq!(paths, ["src/a.py", "src/c.rs"]);
    Ok(())
}
