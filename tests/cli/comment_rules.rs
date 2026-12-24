// SPDX-License-Identifier: MIT
//! This file tests the rules of the form of a comment: `marker-space`, `comment-annotation`, `empty-comment` and
//! `cpp-line-comment`.

use crate::harness::{TestResult, git_init, parse_findings, run_check, write_file};

/// Returns `(line_number, column)` for each finding of `rule` in the file `name` with the text `text`.
/// `config` is the body of `.tersely.toml`, and `write_file` names each language that `config` omits.
fn check_line_numbers_and_columns(name: &str, text: &str, config: &str, rule: &str) -> TestResult<Vec<(usize, usize)>> {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_file(temp_dir.path(), name, text)?;
    write_file(temp_dir.path(), ".tersely.toml", config)?;
    let run = run_check(temp_dir.path(), &[name])?;
    if run.code > 1 {
        return Err(format!("check of {name} exited with {}: {}", run.code, run.stderr).into());
    }
    Ok(parse_findings(&run.stdout)?
        .into_iter()
        .filter(|finding| finding.rule == rule)
        .map(|finding| (finding.line_number, finding.column))
        .collect())
}

const FORMATS: &str = "[doc-formats]\npython = \"google\"\njava = \"javadoc\"\n";

#[test]
fn a_line_comment_needs_a_blank_after_its_opener() -> TestResult {
    let text = "#Count the rows.\n## Count the rows.\nx = 1  #Count.\n# Count the rows.\n#\n";
    assert_eq!(check_line_numbers_and_columns("a.py", text, FORMATS, "marker-space")?, [(1, 1), (2, 1), (3, 8)]);
    Ok(())
}

#[test]
fn a_banner_a_directive_of_another_tool_and_a_block_comment_need_no_blank() -> TestResult {
    let text = "//////////\n//go:build linux\n/*Count the rows.*/\n\npackage p\n";
    assert_eq!(check_line_numbers_and_columns("a.go", text, FORMATS, "marker-space")?, []);
    Ok(())
}

#[test]
fn a_folding_marker_of_vs_code_needs_no_blank() -> TestResult {
    let text = "#region Helpers\n#Count the rows.\n$x = 1\n#endregion\n";
    assert_eq!(check_line_numbers_and_columns("a.ps1", text, FORMATS, "marker-space")?, [(2, 1)]);
    let text = "<?php\n#region Helpers\n$x = 1;\n// #endregion\n";
    assert_eq!(check_line_numbers_and_columns("a.php", text, FORMATS, "marker-space")?, []);
    Ok(())
}

#[test]
fn a_comment_annotation_needs_its_keyword_in_capitals_a_colon_a_blank_and_text() -> TestResult {
    let text = concat!(
        "# todo: Retry.\n",
        "# TODO retry after a reconnect.\n",
        "# TODO(lee):Retry.\n",
        "# FIXME:\n",
        "# TODO: Retry after a reconnect.\n",
        "x = 1\n",
    );
    assert_eq!(
        check_line_numbers_and_columns("a.py", text, FORMATS, "comment-annotation")?,
        [(1, 3), (2, 3), (3, 3), (4, 3)]
    );
    // The column points inside the comment even when the code before it contains the same text.
    assert_eq!(
        check_line_numbers_and_columns("a.py", "s = \"TODO:x\"  # TODO:x\n", FORMATS, "comment-annotation")?,
        [(1, 17)]
    );
    Ok(())
}

#[test]
fn a_word_that_only_looks_like_a_keyword_is_prose() -> TestResult {
    let text =
        "# Note that the cache holds one entry.\n# TODOs stay in the tracker.\n# todo list of the week.\nx = 1\n";
    assert_eq!(check_line_numbers_and_columns("a.py", text, FORMATS, "comment-annotation")?, []);
    Ok(())
}

#[test]
fn a_comment_annotation_of_go_needs_no_colon_after_its_owner() -> TestResult {
    // `go/doc` reads note markers on `//` lines and on the first line of `/* */`, not on later lines of `/* */`.
    let plain = concat!(
        "package p\n\n",
        "// TODO(gri) Take the list into account.\n",
        "/* TODO(gri) First line of a block comment. */\n",
        "/* First line.\n",
        "TODO(gri) Second line of a block comment.\n",
        "*/\n",
        "var x = 1\n",
    );
    assert_eq!(check_line_numbers_and_columns("a.go", plain, FORMATS, "comment-annotation")?, [(6, 1)]);
    let godoc = concat!("package p\n\n", "// TODO(gri) Take the list into account.\n", "var x = 1\n",);
    assert_eq!(
        check_line_numbers_and_columns("a.go", godoc, "[doc-formats]\ngo = \"godoc\"\n", "comment-annotation")?,
        []
    );
    Ok(())
}

#[test]
fn a_comment_annotation_can_continue_on_the_next_line() -> TestResult {
    assert_eq!(
        check_line_numbers_and_columns(
            "a.py",
            "# TODO:\n#   Retry after a reconnect.\n# TODO:\n# todo list of the week.\nx = 1\n",
            FORMATS,
            "comment-annotation"
        )?,
        []
    );
    // The line below a keyword without a colon does not supply its text.
    // A paragraph tag, a directive or another annotation does not supply the text of the `TODO:` above it.
    let config = format!("paragraph-tags = [\"Safety:\"]\n{FORMATS}");
    let invalid = concat!(
        "# TODO\n",
        "# Retry after a reconnect.\n",
        "# TODO:\n",
        "# Safety: the pointer stays valid.\n",
        "# TODO:\n",
        "# tersely-ignore[modals]: quotes a guide.\n",
        "# TODO:\n",
        "# todo: Retry.\n",
        "x = 1\n",
    );
    assert_eq!(
        check_line_numbers_and_columns("a.py", invalid, &config, "comment-annotation")?,
        [(1, 3), (3, 3), (5, 3), (7, 3), (8, 3)]
    );
    Ok(())
}

#[test]
fn a_comment_annotation_follows_the_prose_of_each_doc_comment_reader() -> TestResult {
    // Javadoc and KDoc strip a run of stars from a margin.
    let javadoc = "/**\n ** TODO fix the cache.\n */\nclass A {}\n";
    assert_eq!(check_line_numbers_and_columns("A.java", javadoc, FORMATS, "comment-annotation")?, [(2, 5)]);
    let kdoc = "/**\n ** TODO fix the cache.\n */\nclass A\n";
    assert_eq!(
        check_line_numbers_and_columns("A.kt", kdoc, "[doc-formats]\nkotlin = \"kdoc\"\n", "comment-annotation")?,
        [(2, 5)]
    );
    // YARD strips a run of `#` from each line of a doc comment.
    let yard = "## TODO fix the cache.\ndef f; end\n";
    assert_eq!(
        check_line_numbers_and_columns("a.rb", yard, "[doc-formats]\nruby = \"yard\"\n", "comment-annotation")?,
        [(1, 4)]
    );
    // rustdoc and DocC read a `*` margin in a block doc comment as a Markdown list item.
    let rustdoc = "/**\n * TODO fix the cache.\n */\nfn f() {}\n";
    assert_eq!(
        check_line_numbers_and_columns("a.rs", rustdoc, "[doc-formats]\nrust = \"rustdoc\"\n", "comment-annotation")?,
        [(2, 4)]
    );
    let docc = "/**\n * TODO fix the cache.\n */\nfunc f() {}\n";
    assert_eq!(
        check_line_numbers_and_columns("a.swift", docc, "[doc-formats]\nswift = \"docc\"\n", "comment-annotation")?,
        [(2, 4)]
    );
    // Inline links and emphasized prose words do not open a colonless or empty annotation.
    let markdown_prose = concat!(
        "/// [BUG](https://example.com) explains the failure.\n",
        "/// [BUG](https://example.com)\n",
        "/// **NOTE** that the cache expires.\n",
        "/// *TODO*\n",
        "/// `TODO:x` stays code.\n",
        "fn f() {}\n",
    );
    assert_eq!(
        check_line_numbers_and_columns(
            "a.rs",
            markdown_prose,
            "[doc-formats]\nrust = \"rustdoc\"\n",
            "comment-annotation"
        )?,
        []
    );
    Ok(())
}

#[test]
fn a_comment_without_text_is_empty() -> TestResult {
    let text = "int a;\n//\nint b;  //\n/* */\n#define X 1\n// Text.\n\n//\n//\nint c;\n";
    assert_eq!(check_line_numbers_and_columns("a.c", text, FORMATS, "empty-comment")?, [(2, 1), (4, 1), (8, 1)]);
    // An empty comment after code prevents a formatter from joining the line and the next one.
    let text = "xs = [\n    a,  #\n    b,\n]\n";
    assert_eq!(check_line_numbers_and_columns("a.py", text, FORMATS, "empty-comment")?, []);
    Ok(())
}

#[test]
fn an_empty_line_inside_a_comment_with_text_separates_its_paragraphs() -> TestResult {
    let text = "//\n// The cache holds one entry.\n//\n//\n// A miss reloads it.\n//\nint a;\n";
    assert_eq!(check_line_numbers_and_columns("a.c", text, FORMATS, "empty-comment")?, []);
    Ok(())
}

#[test]
fn an_empty_doc_comment_and_an_empty_docstring_are_empty() -> TestResult {
    assert_eq!(check_line_numbers_and_columns("a.rs", "///\nfn f() {}\n", FORMATS, "empty-comment")?, [(1, 1)]);
    assert_eq!(
        check_line_numbers_and_columns("a.java", "/**\n */\nvoid run();\n", FORMATS, "empty-comment")?,
        [(1, 1)]
    );
    assert_eq!(
        check_line_numbers_and_columns("a.py", "def f():\n    \"\"\" \"\"\"\n", FORMATS, "empty-comment")?,
        [(2, 5)]
    );
    assert_eq!(
        check_line_numbers_and_columns("a.py", "def f():\n    \"\"\"\n    \"\"\"\n", FORMATS, "empty-comment")?,
        [(2, 5)]
    );
    // In Javadoc and dartdoc, `////` is a comment with the text `/`, not an empty comment.
    assert_eq!(check_line_numbers_and_columns("a.java", "////\nclass A {}\n", FORMATS, "empty-comment")?, []);
    assert_eq!(
        check_line_numbers_and_columns(
            "a.dart",
            "////\nclass A {}\n",
            "[doc-formats]\ndart = \"dartdoc\"\n",
            "empty-comment"
        )?,
        []
    );
    // In Go doc comments, `CommentGroup.Text` retains a `*` margin as prose, so the comment is not empty.
    assert_eq!(
        check_line_numbers_and_columns(
            "a.go",
            "package p\n\n/*\n *\n */\nfunc f() {}\n",
            "[doc-formats]\ngo = \"godoc\"\n",
            "empty-comment"
        )?,
        []
    );
    // An empty comment sharing a line with another comment that contains prose remains empty.
    assert_eq!(
        check_line_numbers_and_columns("a.c", "/* */ /* Prose stays here. */\nint x;\n", FORMATS, "empty-comment")?,
        [(1, 1)]
    );
    Ok(())
}

#[test]
fn cpp_line_comment_uses_parsed_comment_ranges_not_string_literals() -> TestResult {
    let text = concat!(
        "const char* s = \"/*\"; /* Trailing block. */\n",
        "/* Standalone block. */\n",
        "/* One. */ /* Two. */\n",
        "/* One. */ // Two.\n",
    );
    assert_eq!(
        check_line_numbers_and_columns("a.cpp", text, "[doc-formats]\ncpp = \"none\"\n", "cpp-line-comment")?,
        [(2, 1), (3, 1)]
    );
    Ok(())
}
