// SPDX-License-Identifier: MIT
//! Tests git diff checks (`--comments-only`, `--same-structure`) and `deletions`.

use std::fs;

use crate::common::{TestResult, committed_repo, git_init, git_run, path_str, run_check, run_cli, write_file};

const PY_SAMPLE: &str = concat!(
    "\"\"\"The module.\"\"\"\n\n# Why the limit is 3.\nLIMIT = 3  # The server drops one request.\n\n\n",
    "def f():\n    \"\"\"Return 1.\"\"\"\n    return 1\n",
);
const C_SAMPLE: &str = "/* The header. */\nint x = 1; // A label.\n/* A block\n * of two lines. */\nint y = 2;\n";

const MD_SAMPLE: &str = concat!(
    "# Title\n\nA **bold** claim with `code` and a [link](http://a.example).\nIt wraps\nhere.  \nA hard break.\n\n",
    "- one\n- two\n\n```sh\nmake\n```\n",
);

const HPP_DELETIONS: &str = concat!(
    "// The chain so far.\n",
    "// Have lists its columns.\n",
    "template <typename Have>\n",
    "struct Chain {};\n\n",
    "int x;  // A counter.\n\n",
    "// Ends that are not integers.\n",
    "// The functions that take such ends match exactly.\n",
    "concept A = true;\n",
);

#[test]
fn comments_only_passes_when_only_comments_and_docstrings_change() -> TestResult {
    let repo = committed_repo(&[("a.py", PY_SAMPLE), ("a.c", C_SAMPLE)])?;
    let edited_py = concat!(
        "\"\"\"The module, again.\"\"\"\n\nLIMIT = 3  # The server drops the first request.\n\n\n",
        "def f():\n    return 1\n",
    );
    let edited_c = "int x = 1; // Another label.\n/* One line. */\nint y = 2;\n";
    write_file(repo.path(), "a.py", edited_py)?;
    write_file(repo.path(), "a.c", edited_c)?;
    let proc = run_check(repo.path(), &["--comments-only"])?;
    assert_eq!((proc.code, proc.stdout.as_str()), (0, ""), "{}", proc.stderr);
    Ok(())
}

#[test]
fn comments_only_reports_code_edit_at_its_line() -> TestResult {
    let repo = committed_repo(&[("a.py", PY_SAMPLE), ("a.c", C_SAMPLE)])?;
    write_file(repo.path(), "a.py", &PY_SAMPLE.replace("LIMIT = 3", "LIMIT = 4"))?;
    write_file(repo.path(), "a.c", &C_SAMPLE.replace("int y = 2;", "int y = 2; // Now 2."))?;
    let proc = run_check(repo.path(), &["--comments-only"])?;
    assert_eq!(proc.code, 1, "{}", proc.stderr);
    assert_eq!(proc.stdout, "a.py:4: the change edits code, not only comments\n");
    Ok(())
}

#[test]
fn comments_only_diffs_the_code_by_the_algorithm_of_the_key_and_the_flag_wins() -> TestResult {
    let lines = |spec: &str| spec.chars().map(|ch| format!("k = {ch}\n")).collect::<Vec<_>>().concat();
    let repo = committed_repo(&[("a.toml", &lines("0210311")), (".tersely.toml", "diff-algorithm = \"patience\"\n")])?;
    write_file(repo.path(), "a.toml", &lines("320221"))?;
    let changes = |args: &[&str]| -> TestResult<String> {
        let mut all = vec!["--comments-only"];
        all.extend_from_slice(args);
        let proc = run_check(repo.path(), &all)?;
        assert_eq!(proc.code, 1, "{}", proc.stderr);
        Ok(proc.stdout.lines().filter_map(|line| line.split(':').nth(1)).collect::<Vec<_>>().join(","))
    };
    assert_eq!(changes(&[])?, "1,2");
    assert_eq!(changes(&["--diff-algorithm", "myers"])?, "1,3,4");
    assert_eq!(changes(&["--diff-algorithm", "histogram"])?, "1,5");
    Ok(())
}

#[test]
fn comments_only_tokens_distinguish_code_on_same_line_as_comment() -> TestResult {
    let cases: &[(&str, &str, &str, &[usize])] = &[
        ("a.c", "/* A note. */ int x = 1;\n", "/* Another note. */ int x = 1;\n", &[]),
        ("a.c", "/* A note. */ int x = 1;\n", "/* A note. */ int x = 2;\n", &[1]),
        ("a.py", "def f(): \"\"\"Doc.\"\"\"\n", "def f(): \"\"\"Another doc.\"\"\"\n", &[]),
        ("a.py", "def f(): \"\"\"Doc.\"\"\"\n", "def g(): \"\"\"Doc.\"\"\"\n", &[1]),
        ("a.py", "def f():\n    \"A\" \"B\"\n    return 1\n", "def f():\n    return 1\n", &[]),
        ("a.py", "if x:\n    y = 1\nz = 2\n", "if x:\n    y = 1\n    z = 2\n", &[3, 4]),
        ("a.toml", "# A note.\nkey = 1\n", "# Another note.\nkey = 1\n", &[]),
        ("a.toml", "# A note.\nkey = 1\n", "# A note.\nkey = 2\n", &[2]),
    ];
    for &(name, old, new, expected) in cases {
        let repo = committed_repo(&[(name, old)])?;
        write_file(repo.path(), name, new)?;
        let proc = run_check(repo.path(), &["--comments-only"])?;
        let lines: Vec<usize> = proc
            .stdout
            .lines()
            .map(|l| l.split(':').nth(1).ok_or("missing line")?.parse::<usize>().map_err(Into::into))
            .collect::<TestResult<Vec<_>>>()?;
        assert_eq!(lines, expected, "{name} {new:?}: {}", proc.stderr);
    }
    Ok(())
}

#[test]
fn comments_only_reports_deleted_docstring_breaking_python_syntax() -> TestResult {
    let repo = committed_repo(&[("a.py", "def f():\n    \"\"\"Doc.\"\"\"\n")])?;
    write_file(repo.path(), "a.py", "def f():\n")?;
    let proc = run_check(repo.path(), &["--comments-only"])?;
    assert_eq!(proc.code, 1, "{}", proc.stderr);
    assert!(proc.stdout.contains("Python cannot parse the file after the change"), "{}", proc.stdout);
    Ok(())
}

#[test]
fn comments_only_reports_new_and_uncommented_files_and_path_filtering() -> TestResult {
    let repo = committed_repo(&[("a.py", PY_SAMPLE), ("notes.txt", "a\n"), ("doc.md", "A text.\n")])?;
    write_file(repo.path(), "notes.txt", "b\n")?;
    write_file(repo.path(), "doc.md", "Another text.\n")?;
    write_file(repo.path(), "b.py", "x = 1\n")?;
    let proc = run_check(repo.path(), &["--comments-only"])?;
    assert_eq!(proc.code, 1, "{}", proc.stderr);
    let headers: Vec<_> = proc.stdout.lines().filter_map(|l| l.split(": ").next()).collect();
    assert_eq!(headers, ["b.py:1", "doc.md:1", "notes.txt:1"]);

    let sub_repo = committed_repo(&[("a.py", PY_SAMPLE), ("sub/b.py", "x = 1\n")])?;
    let elsewhere = tempfile::tempdir()?;
    write_file(sub_repo.path(), "sub/b.py", "x = 2\n")?;
    let whole = run_check(elsewhere.path(), &["--comments-only", path_str(sub_repo.path())?])?;
    assert_eq!((whole.code, whole.stdout.as_str()), (1, "sub/b.py:1: the change edits code, not only comments\n"));
    let part = run_check(elsewhere.path(), &["--comments-only", path_str(&sub_repo.path().join("a.py"))?])?;
    assert_eq!((part.code, part.stdout.as_str()), (0, ""), "{}", part.stderr);
    Ok(())
}

#[test]
fn comments_only_rejects_fix_uncommitted_repo_and_non_repo() -> TestResult {
    let repo = committed_repo(&[("a.py", PY_SAMPLE)])?;
    let with_fix = run_check(repo.path(), &["--comments-only", "--fix"])?;
    assert_eq!(with_fix.code, 2);
    assert!(with_fix.stderr.contains("'--comments-only' cannot be used with '--fix'"), "{}", with_fix.stderr);

    let no_commit = tempfile::tempdir()?;
    git_init(no_commit.path())?;
    let empty_proc = run_check(no_commit.path(), &["--comments-only"])?;
    assert_eq!(empty_proc.code, 2);
    assert!(empty_proc.stderr.contains("has no commit to compare with"), "{}", empty_proc.stderr);

    let plain = tempfile::tempdir()?;
    let ceiling = crate::common::ceiling_dir(plain.path())?;
    let outside = crate::common::run_check_outside_git(plain.path(), &ceiling, &["--comments-only"])?;
    assert_eq!(outside.code, 2);
    assert!(outside.stderr.contains("is not in a git repository"), "{}", outside.stderr);
    Ok(())
}

#[test]
fn same_structure_allows_prose_edits_and_rejects_structural_or_file_changes() -> TestResult {
    let repo = committed_repo(&[("a.md", MD_SAMPLE), ("a.py", "x = 1\n")])?;
    let prose = concat!(
        "# Title\n\nSee [the page](http://a.example) for `code`, a plain claim. It wraps here.  \nA hard break.\n\n",
        "- one item\n- two\n\n```sh\nmake\n```\n",
    );
    write_file(repo.path(), "a.md", prose)?;
    write_file(repo.path(), "a.py", "x = 2\n")?;
    let ok = run_check(repo.path(), &["--same-structure"])?;
    assert_eq!((ok.code, ok.stdout.as_str()), (0, ""), "{}", ok.stderr);

    let mutations: &[(&str, &str, &[usize])] = &[
        ("# Title", "## Title", &[1]),
        ("`code`", "`kode`", &[3]),
        ("(http://a.example)", "(http://b.example)", &[3]),
        ("here.  \n", "here.\n", &[3]),
        ("- two\n", "  - two\n", &[9]),
        ("make\n", "make all\n", &[12]),
    ];
    for &(old, new, expected) in mutations {
        let mut_repo = committed_repo(&[("a.md", MD_SAMPLE)])?;
        write_file(mut_repo.path(), "a.md", &MD_SAMPLE.replace(old, new))?;
        let proc = run_check(mut_repo.path(), &["--same-structure"])?;
        assert_eq!(proc.code, 1, "{}", proc.stderr);
        let lines: Vec<usize> = proc
            .stdout
            .lines()
            .map(|l| l.split(':').nth(1).ok_or("missing line")?.parse::<usize>().map_err(Into::into))
            .collect::<TestResult<Vec<_>>>()?;
        assert_eq!(lines, expected, "{}", proc.stdout);
    }

    let files_repo = committed_repo(&[("a.md", MD_SAMPLE), ("b.md", "Text.\n")])?;
    fs::remove_file(files_repo.path().join("b.md"))?;
    write_file(files_repo.path(), "c.md", "New.\n")?;
    let file_proc = run_check(files_repo.path(), &["--same-structure"])?;
    assert_eq!(file_proc.stdout, "b.md:1: the change deletes the file\nc.md:1: the change adds the file\n");

    let clash = run_check(files_repo.path(), &["--same-structure", "--comments-only"])?;
    assert_eq!(clash.code, 2);
    assert!(clash.stderr.contains("cannot be used with"), "{}", clash.stderr);

    let from_stdin = run_check(files_repo.path(), &["--same-structure", "-"])?;
    assert_eq!(from_stdin.code, 2);
    assert!(from_stdin.stderr.contains("--same-structure does not go with -"), "{}", from_stdin.stderr);
    Ok(())
}

#[test]
fn deletions_command_reports_blocks_words_and_changed_sentences() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let main = tmp.path().join("main");
    git_init(&main)?;
    write_file(&main, "a.hpp", HPP_DELETIONS)?;
    git_run(&main, &["add", "a.hpp"])?;
    git_run(&main, &["commit", "-qm", "base"])?;
    let base = git_run(&main, &["rev-parse", "HEAD"])?.trim().to_string();

    for name in ["wa", "wb"] {
        git_run(&main, &["worktree", "add", "-q", "--detach", path_str(&tmp.path().join(name))?, &base])?;
    }
    write_file(&tmp.path().join("wa"), "a.hpp", &HPP_DELETIONS.replace("// The chain so far.\n", ""))?;
    write_file(&tmp.path().join("wb"), "a.hpp", &HPP_DELETIONS.replace("such ends", "non-integer ends"))?;

    let proc = run_cli(&main, &["deletions", &base, "../wa", "../wb"])?;
    assert_eq!(proc.code, 0, "{}", proc.stderr);
    assert!(proc.stdout.contains("D1 a.hpp:1-2\n  old (A B):\n  -      1 // The chain so far.\n"), "{}", proc.stdout);
    assert!(
        proc.stdout.contains("  new (A):\n        // Have lists its columns.\n  new (B): (unchanged)\n"),
        "{}",
        proc.stdout
    );
    assert!(proc.stdout.contains("D2 a.hpp:8-9\n"), "{}", proc.stdout);
    assert!(
        proc.stdout.contains("   -     9 // The functions that take such ends match exactly.\n"),
        "{}",
        proc.stdout
    );
    assert!(proc.stdout.contains("  new (B): +non +integer\n"), "{}", proc.stdout);
    assert!(
        proc.stdout.contains(
            "        // The functions that take non-integer ends match exactly.\n      ~ The functions that take non-integer ends match exactly.\n"
        ),
        "{}",
        proc.stdout
    );
    assert!(proc.stdout.ends_with("\nBlocks with changed sentences: A 0, B 1\n"), "{}", proc.stdout);

    let same = run_cli(&main, &["deletions", &base, "../wa", "../wb", "--diff-algorithm", "patience"])?;
    assert_eq!((same.code, same.stdout.as_str()), (0, proc.stdout.as_str()), "{}", same.stderr);
    let bad = run_cli(&main, &["deletions", &base, "../wa", "../wb", "--diff-algorithm", "bogus"])?;
    assert_eq!(bad.code, 2, "{}", bad.stderr);
    assert!(bad.stderr.contains("histogram"), "{}", bad.stderr);
    Ok(())
}
