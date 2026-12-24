// SPDX-License-Identifier: MIT
//! This file tests the fixes of comments and Markdown via `--fix`, `--unsafe-fixes` and `--fix-dry-run`.

use std::collections::BTreeMap;
use std::fs;

use crate::harness::{
    CliRun, DOC_FORMATS, TestResult, git_init, parse_findings, run_check, run_check_stdin, write_file, write_files,
};

struct FixedRun {
    run: CliRun,
    contents_after: BTreeMap<String, String>,
}

fn run_fixed(files: &[(&str, &str)], args: &[&str], stdin: Option<&str>) -> TestResult<FixedRun> {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    // The fix changes no file of a language whose format the configuration does not name.
    // So a test without a configuration of its own names the formats of `DOC_FORMATS`.
    if !files.iter().any(|(name, _)| name.ends_with(".tersely.toml") || name.ends_with("pyproject.toml")) {
        write_file(temp_dir.path(), ".tersely.toml", &DOC_FORMATS)?;
    }
    write_files(temp_dir.path(), files)?;
    let run = match stdin {
        Some(input) => run_check_stdin(temp_dir.path(), args, input)?,
        None => run_check(temp_dir.path(), args)?,
    };
    let mut contents_after = BTreeMap::new();
    for (name, _) in files {
        contents_after.insert((*name).to_string(), fs::read_to_string(temp_dir.path().join(name))?);
    }
    Ok(FixedRun { run, contents_after })
}

#[test]
fn check_notes_and_fix_changes_no_file_with_comments_of_a_language_whose_doc_format_is_not_named() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    // `write_file` names each language that a configuration omits, so the test writes its files with `fs::write`.
    fs::write(temp_dir.path().join(".tersely.toml"), "[doc-formats]\nc = \"none\"\n")?;
    let comment = "//The cache holds one entry.\n";
    let files = [("a.c", format!("{comment}int a;\n")), ("a.cpp", format!("{comment}int a;\n"))];
    // The script of a component of Svelte is JavaScript.
    // So the key `javascript` determines the doc format of its comments.
    let svelte = format!("<script>\n{comment}let a = 1;\n</script>\n");
    for (name, text) in files.iter().map(|(name, text)| (*name, text)).chain([("App.svelte", &svelte)]) {
        fs::write(temp_dir.path().join(name), text)?;
    }
    let check_run = run_check(temp_dir.path(), &[])?;
    let note = "note: the check read each comment of `cpp`, `javascript` as a plain comment:";
    assert!(check_run.stderr.contains(note), "{}", check_run.stderr);
    let fix_run = run_check(temp_dir.path(), &["--fix"])?;
    let fixed = "// The cache holds one entry.\nint a;\n";
    assert_eq!(fs::read_to_string(temp_dir.path().join("a.c"))?, fixed);
    assert_eq!(fs::read_to_string(temp_dir.path().join("a.cpp"))?, files[1].1);
    assert_eq!(fs::read_to_string(temp_dir.path().join("App.svelte"))?, svelte);
    assert!(
        fix_run.stderr.contains("note: --fix changed no file with comments of `cpp`, `javascript`:"),
        "{}",
        fix_run.stderr
    );
    Ok(())
}

#[test]
fn fix_inserts_a_blank_after_an_opener_and_unsafe_fixes_repair_a_note_and_delete_an_empty_comment() -> TestResult {
    let before = "#Count the rows.\nx = 1  #\ny = 2\n# todo: Retry.\nz = 3\n#\nw = 4\n# TODO(lee):Retry.\nv = 5\n";
    let safe_files = run_fixed(&[("a.py", before)], &["--fix"], None)?.contents_after;
    assert_eq!(safe_files["a.py"], before.replacen("#Count", "# Count", 1).replacen("(lee):Retry", "(lee): Retry", 1));
    let all_files = run_fixed(&[("a.py", before)], &["--fix", "--unsafe-fixes"], None)?.contents_after;
    let fixed = "# Count the rows.\nx = 1  #\ny = 2\n# TODO: Retry.\nz = 3\nw = 4\n# TODO(lee): Retry.\nv = 5\n";
    assert_eq!(all_files["a.py"], fixed);
    Ok(())
}

#[test]
fn fix_preserves_a_build_constraint_of_go_in_a_file_of_c() -> TestResult {
    let text = "//go:build ignore\n\nint x;\n";
    assert_eq!(run_fixed(&[("a.c", text)], &["--fix"], None)?.contents_after["a.c"], text);
    Ok(())
}

#[test]
fn fix_edits_the_bytes_of_the_finding_after_a_lone_carriage_return() -> TestResult {
    let before = "int a;\rint b;\n//The cache holds one entry.\n// Next one.\n";
    let expected = "int a;\rint b;\n// The cache holds one entry.\n// Next one.\n";
    let after = run_fixed(&[("a.cpp", before)], &["--fix"], None)?.contents_after;
    assert_eq!(after["a.cpp"], expected);
    Ok(())
}

#[test]
fn fix_changes_no_line_break_and_no_start_of_a_sentence() -> TestResult {
    let long_line = format!("# The cache contains the rows of {}every table.\nx = 1\n", "each user and of ".repeat(8));
    for (name, text, rule) in [
        ("a.py", "# One is here. Two is here.\nx = 1\n", "one-sentence-per-line"),
        ("a.py", "# The cache contains\n# one entry.\nx = 1\n", "ambiguous-sentence-boundary"),
        ("a.py", long_line.as_str(), "line-length"),
        ("a.rs", "/// One is here. Two is here.\nfn f() {}\n", "one-sentence-per-line"),
        ("a.md", "One is here. Two is here.\n", "one-sentence-per-line"),
        ("a.md", "The cache contains\none entry.\n", "ambiguous-sentence-boundary"),
        ("a.md", "the cache contains one entry.\n", "capital-start"),
    ] {
        let FixedRun { run, contents_after } = run_fixed(&[(name, text)], &["--fix", "--unsafe-fixes"], None)?;
        assert_eq!(contents_after[name], text);
        assert!(run.stdout.contains(&format!("[{rule}]")), "{name}: {}", run.stdout);
        assert!(run.stderr.contains("--fix changed 0 files"), "{}", run.stderr);
    }
    Ok(())
}

#[test]
fn fix_notes_the_changed_file_and_exits_1_while_an_error_remains() -> TestResult {
    let config = "token-ignores = ['\\bAcme\\b']\n";
    let files = [(".tersely.toml", config), ("a.py", "#Acme may hold one entry.\nx = 1\n")];
    let FixedRun { run, contents_after } = run_fixed(&files, &["--fix"], None)?;
    assert_eq!(contents_after["a.py"], "# Acme may hold one entry.\nx = 1\n");
    assert!(run.stdout.contains("[modals]"), "{}", run.stdout);
    assert_eq!(run.code, 1);
    assert!(run.stderr.contains("note: --fix changed 1 file\n"), "{}", run.stderr);
    Ok(())
}

#[test]
fn fix_writes_no_blank_before_a_character_that_can_be_a_part_of_the_marker() -> TestResult {
    for (name, text) in [
        ("a.py", "## The title of the file.\nx = 1\n"),
        ("a.sh", "### The title of the file.\nx=1\n"),
        ("a.c", "//// The title of the file.\nint x;\n"),
        ("a.lua", "---- The title of the file.\nlocal x = 1\n"),
    ] {
        let FixedRun { run, contents_after } = run_fixed(&[(name, text)], &["--fix", "--unsafe-fixes"], None)?;
        assert_eq!(contents_after[name], text);
        assert!(run.stdout.contains("[marker-space]"), "{name}: {}", run.stdout);
    }
    Ok(())
}

#[test]
fn fix_edits_only_a_finding_that_the_command_selects_and_no_directive_suppresses() -> TestResult {
    let before = "#Count the rows.\nx = 1\n# TODO:Retry.\ny = 2\n";
    let selected_files = run_fixed(&[("a.py", before)], &["--fix", "--select", "marker-space"], None)?.contents_after;
    assert_eq!(selected_files["a.py"], before.replace("#Count", "# Count"));

    let suppressed_text =
        "# tersely-ignore-next-line[marker-space]: a tool of the project reads the line.\n#Count the rows.\nx = 1\n";
    assert_eq!(run_fixed(&[("a.py", suppressed_text)], &["--fix"], None)?.contents_after["a.py"], suppressed_text);
    Ok(())
}

#[test]
fn fix_supports_a_dry_run_and_unsafe_terms() -> TestResult {
    let dry_py = "x = 1\n#The cache holds one entry.\n";
    let FixedRun { run: dry_run, contents_after: dry_files } =
        run_fixed(&[("a.py", dry_py)], &["--fix-dry-run"], None)?;
    assert_eq!(dry_files["a.py"], dry_py);
    assert_eq!(dry_run.code, 1);
    assert!(
        dry_run.stdout.contains("-#The cache holds one entry.\n+# The cache holds one entry.\n"),
        "{}",
        dry_run.stdout
    );
    let dry_clean_run = run_fixed(&[("a.py", "x = 1\n# The cache holds one entry.\n")], &["--fix-dry-run"], None)?.run;
    assert_eq!(dry_clean_run.code, 0);

    let term_files = [
        (".tersely.toml", "[terms]\nrow = [\"record\"]\n"),
        ("a.py", "x = 1\n# Each record holds one value.\n"),
        ("a.md", "Record each value in a record.\n"),
    ];
    let safe_files = run_fixed(&term_files, &["--fix"], None)?.contents_after;
    assert_eq!(safe_files["a.py"], term_files[1].1);
    assert_eq!(safe_files["a.md"], term_files[2].1);
    let FixedRun { run: unsafe_run, contents_after: unsafe_files } =
        run_fixed(&term_files, &["--fix", "--unsafe-fixes"], None)?;
    assert_eq!(unsafe_files["a.py"], "x = 1\n# Each row holds one value.\n");
    assert_eq!(unsafe_files["a.md"], "Row each value in a row.\n");
    assert_eq!(parse_findings(&unsafe_run.stdout)?, Vec::new());
    Ok(())
}

#[test]
fn fix_retains_the_crlf_line_endings_of_a_file() -> TestResult {
    let before = "x = 1\r\n#The cache holds one entry.\r\n";
    let contents_after = run_fixed(&[("a.py", before)], &["--fix"], None)?.contents_after;
    assert_eq!(contents_after["a.py"], "x = 1\r\n# The cache holds one entry.\r\n");
    Ok(())
}

#[test]
fn fix_of_stdin_prints_the_fixed_text_to_stdout_and_the_findings_to_stderr() -> TestResult {
    let stdin = "x = 1\n#This may be.\n";
    let run = run_fixed(&[], &["--fix", "--stdin-filename", "a.py", "-"], Some(stdin))?.run;
    assert_eq!(run.stdout, "x = 1\n# This may be.\n");
    assert!(run.stderr.contains("[modals]"), "{}", run.stderr);
    Ok(())
}

#[test]
fn the_option_unsafe_fixes_without_fix_is_a_usage_error() -> TestResult {
    let run = run_fixed(&[("a.py", "x = 1\n")], &["--unsafe-fixes"], None)?.run;
    assert_eq!(run.code, 2);
    Ok(())
}

#[test]
fn comment_annotation_fix_edits_the_comment_and_leaves_matching_code_literals_alone() -> TestResult {
    let fixed = run_fixed(&[("a.py", "s = \"TODO:x\"  # TODO:x\n")], &["--fix"], None)?.contents_after;
    assert_eq!(fixed["a.py"], "s = \"TODO:x\"  # TODO: x\n");
    // If markup is between the keyword and colon, `--fix` retains the finding.
    // It skips the fix instead of corrupting the markup.
    let markup = run_fixed(&[("a.rs", "/// **TODO**:retry.\nfn f() {}\n")], &["--fix"], None)?;
    assert_eq!(markup.contents_after["a.rs"], "/// **TODO**:retry.\nfn f() {}\n");
    assert!(markup.run.stdout.contains("[comment-annotation]"), "expected finding: {}", markup.run.stdout);
    Ok(())
}
