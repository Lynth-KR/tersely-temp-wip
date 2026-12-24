// SPDX-License-Identifier: MIT
//! This file tests git diff checks (`--comments-only`, `--same-structure`) and `deletions`.

use std::fs;

use crate::harness::{
    TestResult, ceiling_dir, committed_repo, git_init, git_run, path_as_str, run_check, run_check_outside_git, run_cli,
    write_file,
};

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

struct TokenDiffCase<'a> {
    path: &'a str,
    before: &'a str,
    after: &'a str,
    expected_line_numbers: &'a [usize],
}

struct StructureMutation<'a> {
    before: &'a str,
    after: &'a str,
    expected_line_numbers: &'a [usize],
}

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
    let run = run_check(repo.path(), &["--comments-only"])?;
    assert_eq!((run.code, run.stdout.as_str()), (0, ""), "{}", run.stderr);
    Ok(())
}

#[test]
fn comments_only_reports_code_edit_at_its_line() -> TestResult {
    let repo = committed_repo(&[("a.py", PY_SAMPLE), ("a.c", C_SAMPLE)])?;
    write_file(repo.path(), "a.py", &PY_SAMPLE.replace("LIMIT = 3", "LIMIT = 4"))?;
    write_file(repo.path(), "a.c", &C_SAMPLE.replace("int y = 2;", "int y = 2; // Now 2."))?;
    let run = run_check(repo.path(), &["--comments-only"])?;
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(run.stdout, "a.py:4: the change edits code, not only comments\n");
    Ok(())
}

#[test]
fn comments_only_diffs_the_code_by_the_algorithm_of_the_key_and_the_flag_wins() -> TestResult {
    let render_lines = |spec: &str| spec.chars().map(|ch| format!("k = {ch}\n")).collect::<Vec<_>>().concat();
    let repo =
        committed_repo(&[("a.toml", &render_lines("0210311")), (".tersely.toml", "diff-algorithm = \"patience\"\n")])?;
    write_file(repo.path(), "a.toml", &render_lines("320221"))?;
    let changed_line_numbers = |args: &[&str]| -> TestResult<String> {
        let mut all_args = vec!["--comments-only"];
        all_args.extend_from_slice(args);
        let run = run_check(repo.path(), &all_args)?;
        assert_eq!(run.code, 1, "{}", run.stderr);
        Ok(run.stdout.lines().filter_map(|line| line.split(':').nth(1)).collect::<Vec<_>>().join(","))
    };
    assert_eq!(changed_line_numbers(&[])?, "1,2");
    assert_eq!(changed_line_numbers(&["--diff-algorithm", "myers"])?, "1,3,4,5");
    assert_eq!(changed_line_numbers(&["--diff-algorithm", "histogram"])?, "1,5");
    Ok(())
}

#[test]
fn comments_only_tokens_distinguish_code_on_same_line_as_comment() -> TestResult {
    let cases = [
        TokenDiffCase {
            path: "a.c",
            before: "/* A note. */ int x = 1;\n",
            after: "/* Another note. */ int x = 1;\n",
            expected_line_numbers: &[],
        },
        TokenDiffCase {
            path: "a.c",
            before: "/* A note. */ int x = 1;\n",
            after: "/* A note. */ int x = 2;\n",
            expected_line_numbers: &[1],
        },
        TokenDiffCase {
            path: "a.py",
            before: "def f(): \"\"\"Doc.\"\"\"\n",
            after: "def f(): \"\"\"Another doc.\"\"\"\n",
            expected_line_numbers: &[],
        },
        TokenDiffCase {
            path: "a.py",
            before: "def f(): \"\"\"Doc.\"\"\"\n",
            after: "def g(): \"\"\"Doc.\"\"\"\n",
            expected_line_numbers: &[1],
        },
        TokenDiffCase {
            path: "a.py",
            before: "def f():\n    \"A\" \"B\"\n    return 1\n",
            after: "def f():\n    return 1\n",
            expected_line_numbers: &[],
        },
        TokenDiffCase {
            path: "a.py",
            before: "if x:\n    y = 1\nz = 2\n",
            after: "if x:\n    y = 1\n    z = 2\n",
            expected_line_numbers: &[3, 4],
        },
        TokenDiffCase {
            path: "a.toml",
            before: "# A note.\nkey = 1\n",
            after: "# Another note.\nkey = 1\n",
            expected_line_numbers: &[],
        },
        TokenDiffCase {
            path: "a.toml",
            before: "# A note.\nkey = 1\n",
            after: "# A note.\nkey = 2\n",
            expected_line_numbers: &[2],
        },
    ];
    for case in cases {
        let repo = committed_repo(&[(case.path, case.before)])?;
        write_file(repo.path(), case.path, case.after)?;
        let run = run_check(repo.path(), &["--comments-only"])?;
        let reported_line_numbers: Vec<usize> = run
            .stdout
            .lines()
            .map(|line| line.split(':').nth(1).ok_or("missing line")?.parse::<usize>().map_err(Into::into))
            .collect::<TestResult<Vec<_>>>()?;
        assert_eq!(reported_line_numbers, case.expected_line_numbers, "{} {:?}: {}", case.path, case.after, run.stderr);
    }
    Ok(())
}

#[test]
fn comments_only_reports_deleted_docstring_breaking_python_syntax() -> TestResult {
    let repo = committed_repo(&[("a.py", "def f():\n    \"\"\"Doc.\"\"\"\n")])?;
    write_file(repo.path(), "a.py", "def f():\n")?;
    let run = run_check(repo.path(), &["--comments-only"])?;
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(run.stdout.contains("Python cannot parse the file after the change"), "{}", run.stdout);
    Ok(())
}

#[test]
fn comments_only_reports_new_and_uncommented_files_and_path_filtering() -> TestResult {
    let repo = committed_repo(&[("a.py", PY_SAMPLE), ("notes.txt", "a\n"), ("doc.md", "A text.\n")])?;
    write_file(repo.path(), "notes.txt", "b\n")?;
    write_file(repo.path(), "doc.md", "Another text.\n")?;
    write_file(repo.path(), "b.py", "x = 1\n")?;
    let run = run_check(repo.path(), &["--comments-only"])?;
    assert_eq!(run.code, 1, "{}", run.stderr);
    let headers: Vec<_> = run.stdout.lines().filter_map(|line| line.split(": ").next()).collect();
    assert_eq!(headers, ["b.py:1", "doc.md:1", "notes.txt:1"]);

    let sub_repo = committed_repo(&[("a.py", PY_SAMPLE), ("sub/b.py", "x = 1\n")])?;
    let elsewhere = tempfile::tempdir()?;
    write_file(sub_repo.path(), "sub/b.py", "x = 2\n")?;
    let whole_run = run_check(elsewhere.path(), &["--comments-only", path_as_str(sub_repo.path())?])?;
    assert_eq!(
        (whole_run.code, whole_run.stdout.as_str()),
        (1, "sub/b.py:1: the change edits code, not only comments\n")
    );
    let file_run = run_check(elsewhere.path(), &["--comments-only", path_as_str(&sub_repo.path().join("a.py"))?])?;
    assert_eq!((file_run.code, file_run.stdout.as_str()), (0, ""), "{}", file_run.stderr);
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
    let empty_run = run_check(no_commit.path(), &["--comments-only"])?;
    assert_eq!(empty_run.code, 2);
    assert!(empty_run.stderr.contains("has no commit to compare with"), "{}", empty_run.stderr);

    let plain_dir = tempfile::tempdir()?;
    let ceiling = ceiling_dir(plain_dir.path())?;
    let outside_run = run_check_outside_git(plain_dir.path(), &ceiling, &["--comments-only"])?;
    assert_eq!(outside_run.code, 2);
    assert!(outside_run.stderr.contains("is not in a git repository"), "{}", outside_run.stderr);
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
    let prose_run = run_check(repo.path(), &["--same-structure"])?;
    assert_eq!((prose_run.code, prose_run.stdout.as_str()), (0, ""), "{}", prose_run.stderr);

    let mutations = [
        StructureMutation { before: "# Title", after: "## Title", expected_line_numbers: &[1] },
        StructureMutation { before: "`code`", after: "`kode`", expected_line_numbers: &[3] },
        StructureMutation { before: "(http://a.example)", after: "(http://b.example)", expected_line_numbers: &[3] },
        StructureMutation { before: "here.  \n", after: "here.\n", expected_line_numbers: &[3] },
        StructureMutation { before: "- two\n", after: "  - two\n", expected_line_numbers: &[9] },
        StructureMutation { before: "make\n", after: "make all\n", expected_line_numbers: &[12] },
        // The kind of the list and the link of its item change on one line.
        StructureMutation {
            before: "- one\n- two\n",
            after: "1. [one](http://a.example)\n2. two\n",
            expected_line_numbers: &[8],
        },
    ];
    for mutation in mutations {
        let edited_repo = committed_repo(&[("a.md", MD_SAMPLE)])?;
        write_file(edited_repo.path(), "a.md", &MD_SAMPLE.replace(mutation.before, mutation.after))?;
        let run = run_check(edited_repo.path(), &["--same-structure"])?;
        assert_eq!(run.code, 1, "{}", run.stderr);
        let reported_line_numbers: Vec<usize> = run
            .stdout
            .lines()
            .map(|line| line.split(':').nth(1).ok_or("missing line")?.parse::<usize>().map_err(Into::into))
            .collect::<TestResult<Vec<_>>>()?;
        assert_eq!(reported_line_numbers, mutation.expected_line_numbers, "{}", run.stdout);
    }

    let files_repo = committed_repo(&[("a.md", MD_SAMPLE), ("b.md", "Text.\n")])?;
    fs::remove_file(files_repo.path().join("b.md"))?;
    write_file(files_repo.path(), "c.md", "New.\n")?;
    let file_run = run_check(files_repo.path(), &["--same-structure"])?;
    assert_eq!(file_run.stdout, "b.md:1: the change deletes the file\nc.md:1: the change adds the file\n");

    let clash_run = run_check(files_repo.path(), &["--same-structure", "--comments-only"])?;
    assert_eq!(clash_run.code, 2);
    assert!(clash_run.stderr.contains("cannot be used with"), "{}", clash_run.stderr);

    let stdin_run = run_check(files_repo.path(), &["--same-structure", "-"])?;
    assert_eq!(stdin_run.code, 2);
    assert!(stdin_run.stderr.contains("--same-structure cannot be combined with -"), "{}", stdin_run.stderr);
    Ok(())
}

#[test]
fn deletions_command_reports_blocks_words_and_changed_sentences() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    let main_dir = temp_dir.path().join("main");
    git_init(&main_dir)?;
    write_file(&main_dir, "a.hpp", HPP_DELETIONS)?;
    git_run(&main_dir, &["add", "a.hpp"])?;
    git_run(&main_dir, &["commit", "-qm", "base"])?;
    let base = git_run(&main_dir, &["rev-parse", "HEAD"])?.trim().to_string();

    for name in ["wa", "wb"] {
        git_run(&main_dir, &["worktree", "add", "-q", "--detach", path_as_str(&temp_dir.path().join(name))?, &base])?;
    }
    write_file(&temp_dir.path().join("wa"), "a.hpp", &HPP_DELETIONS.replace("// The chain so far.\n", ""))?;
    write_file(&temp_dir.path().join("wb"), "a.hpp", &HPP_DELETIONS.replace("such ends", "non-integer ends"))?;

    let run = run_cli(&main_dir, &["deletions", &base, "../wa", "../wb"])?;
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("D1 a.hpp:1-2\n  old (A B):\n  -      1 // The chain so far.\n"), "{}", run.stdout);
    assert!(
        run.stdout.contains("  new (A):\n        // Have lists its columns.\n  new (B): (unchanged)\n"),
        "{}",
        run.stdout
    );
    assert!(run.stdout.contains("D2 a.hpp:8-9\n"), "{}", run.stdout);
    assert!(run.stdout.contains("   -     9 // The functions that take such ends match exactly.\n"), "{}", run.stdout);
    assert!(run.stdout.contains("  new (B): +non +integer\n"), "{}", run.stdout);
    assert!(
        run.stdout.contains(
            "        // The functions that take non-integer ends match exactly.\n      ~ The functions that take non-integer ends match exactly.\n"
        ),
        "{}",
        run.stdout
    );
    assert!(run.stdout.ends_with("\nBlocks with changed sentences: A 0, B 1\n"), "{}", run.stdout);

    let patience_run = run_cli(&main_dir, &["deletions", &base, "../wa", "../wb", "--diff-algorithm", "patience"])?;
    assert_eq!((patience_run.code, patience_run.stdout.as_str()), (0, run.stdout.as_str()), "{}", patience_run.stderr);
    let invalid_run = run_cli(&main_dir, &["deletions", &base, "../wa", "../wb", "--diff-algorithm", "bogus"])?;
    assert_eq!(invalid_run.code, 2, "{}", invalid_run.stderr);
    assert!(invalid_run.stderr.contains("histogram"), "{}", invalid_run.stderr);
    Ok(())
}
