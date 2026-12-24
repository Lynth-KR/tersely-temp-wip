// SPDX-License-Identifier: MIT
//! This file contains end-to-end tests for the custom doc comment markers that `[doc-formats]` configures.

use crate::harness::{TestResult, git_init, parse_findings, run_check, write_file};

fn check_with_config(name: &str, text: &str, config: &str) -> TestResult<Vec<crate::harness::ParsedFinding>> {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_file(temp_dir.path(), ".tersely.toml", config)?;
    write_file(temp_dir.path(), name, text)?;
    let run = run_check(temp_dir.path(), &[name])?;
    if run.code > 1 {
        return Err(format!("check of {name} exited with {}: {}", run.code, run.stderr).into());
    }
    parse_findings(&run.stdout)
}

#[test]
fn custom_line_and_block_markers_respect_banners_and_unicode() -> TestResult {
    let config = concat!(
        "[doc-formats]\n",
        "cpp = { markers = [\"///\", \"///!\", \"/**\", \"//→\"], prose-tags = [\"@note\"], ignore-tags = [\"Guide:\"] }\n",
    );
    let source = concat!(
        "/// This may fail.\n",
        "///! This should pass.\n",
        "//// Banner line stays plain.\n",
        "/** This could work. */\n",
        "/*** Banner block stays plain. */\n",
        "/**/\n",
        "//→ This might fail.\n",
        "/// @note This may fail.\n",
        "/// Guide: should ignore this line\n",
        "/// <!-- tersely-ignore-next-line[modals]: intentional test example. -->\n",
        "/// This may stay.\n",
        "int x = 0;\n",
    );
    let findings = check_with_config("a.cpp", source, config)?;
    let modals: Vec<(usize, usize)> = findings
        .iter()
        .filter(|finding| finding.rule == "modals")
        .map(|finding| (finding.line_number, finding.column))
        .collect();
    assert_eq!(modals, [(1, 10), (2, 11), (4, 10), (7, 10), (8, 16)], "{findings:?}");
    // Tersely treats a standalone `/**/` as an empty plain block comment, not as a doc comment.
    assert!(findings.iter().any(|finding| finding.rule == "empty-comment" && finding.line_number == 6), "{findings:?}");
    Ok(())
}

#[test]
fn custom_line_markers_resembling_other_languages_block_openers_strip_every_line() -> TestResult {
    // `#=:`, `#[:`, and `--[:` are line comments in these languages.
    // So Tersely strips the custom marker from every line.
    let cases = [
        (
            "a.sh",
            "[doc-formats]\nshellscript = { markers = [\"#=:\"] }\n",
            "#=: First sentence.\n#=: Second may fail.\nx=1\n",
        ),
        (
            "b.sh",
            "[doc-formats]\nshellscript = { markers = [\"#[:\"] }\n",
            "#[: First sentence.\n#[: Second may fail.\nx=1\n",
        ),
        (
            "a.py",
            "[doc-formats]\npython = { markers = [\"#=:\"] }\n",
            "#=: First sentence.\n#=: Second may fail.\nx = 1\n",
        ),
        (
            "a.lua",
            "[doc-formats]\nlua = { markers = [\"--[:\"] }\n",
            "--[: First sentence.\n--[: Second may fail.\nlocal x = 1\n",
        ),
        (
            "a.jl",
            "[doc-formats]\njulia = { markers = [\"#[:\"] }\n",
            "#[: First sentence.\n#[: Second may fail.\nx = 1\n",
        ),
        (
            "a.cmake",
            "[doc-formats]\ncmake = { markers = [\"#[x:\"] }\n",
            "#[x: First sentence.\n#[x: Second may fail.\nset(A 1)\n",
        ),
    ];
    for (name, config, source) in cases {
        let findings = check_with_config(name, source, config)?;
        let modals: Vec<usize> =
            findings.iter().filter(|finding| finding.rule == "modals").map(|finding| finding.line_number).collect();
        assert_eq!(modals, [2], "{name}: {findings:?}");
        // Ensure that the marker did not become part of the prose on line 2 and cause false findings.
        assert!(findings.iter().all(|finding| finding.rule == "modals"), "{name}: unexpected findings {findings:?}");
    }
    Ok(())
}

#[test]
fn custom_markers_disable_python_docstrings_and_position_based_doc_comments() -> TestResult {
    // When custom markers are set, Python docstrings become strings and `#:` becomes a plain comment.
    let py_source = concat!(
        "def f():\n",
        "    \"\"\"This may fail.\"\"\"\n",
        "    pass\n",
        "#: This may fail.\n",
        "x = 1\n",
        "## This should fail.\n",
    );
    let py_findings = check_with_config("a.py", py_source, "[doc-formats]\npython = { markers = [\"##\"] }\n")?;
    let py_modals: Vec<usize> =
        py_findings.iter().filter(|finding| finding.rule == "modals").map(|finding| finding.line_number).collect();
    // Line 2 is a string, line 4 is a plain comment, and line 6 is a custom doc comment.
    assert_eq!(py_modals, [4, 6], "{py_findings:?}");

    // In Go, when custom markers are active, a plain `//` comment before `func` is not a doc comment.
    let go_source = concat!(
        "package p\n\n",
        "// F returns one.\n",
        "//\n",
        "// Heading\n",
        "//\n",
        "// Text.\n",
        "func F() {}\n",
        "//: This may fail.\n",
    );
    let go_findings = check_with_config("a.go", go_source, "[doc-formats]\ngo = { markers = [\"//:\"] }\n")?;
    assert_eq!(
        go_findings.iter().filter(|finding| finding.rule == "modals").map(|f| f.line_number).collect::<Vec<_>>(),
        [9],
        "{go_findings:?}"
    );

    // When custom markers are active, a position-based YARD `#` comment before a Ruby `def` is not a doc comment.
    let rb_source = concat!("# @param x [Integer] Count.\n", "def f(x)\n", "end\n", "## This may fail.\n",);
    let rb_findings = check_with_config("a.rb", rb_source, "[doc-formats]\nruby = { markers = [\"##\"] }\n")?;
    assert!(rb_findings.iter().any(|f| f.rule == "modals" && f.line_number == 4), "{rb_findings:?}");
    // YARD does not strip `@param` on line 1, because YARD is inactive.
    assert!(rb_findings.iter().all(|f| f.rule != "malformed-doc-comment"), "{rb_findings:?}");

    // When custom markers are active, Tersely does not parse `.SYNOPSIS` of PowerShell comment-based help as `pshelp`.
    let powershell_source =
        concat!("<#\n.SYNOPSIS\nThis may fail.\n#>\n", "function Test-A {}\n", "## This should fail.\n",);
    let powershell_findings =
        check_with_config("a.ps1", powershell_source, "[doc-formats]\npowershell = { markers = [\"##\"] }\n")?;
    assert!(powershell_findings.iter().any(|f| f.rule == "modals" && f.line_number == 6), "{powershell_findings:?}");
    Ok(())
}

#[test]
fn custom_markers_isolate_tags_across_svelte_parts_and_preserve_crlf_tab_places() -> TestResult {
    let svelte_config = concat!(
        "[doc-formats]\n",
        "javascript = { markers = [\"//:\"], ignore-tags = [\"JsSkip:\"] }\n",
        "css = { markers = [\"/*:\"], ignore-tags = [\"CssSkip:\"] }\n",
        "svelte = { markers = [\"<!--:\"], ignore-tags = [\"HtmlSkip:\"] }\n",
    );
    let svelte_source = concat!(
        "<script>\n",
        "//: JsSkip: may stay\n",
        "//: CssSkip: may fail.\n",
        "const x = 1;\n",
        "</script>\n",
        "<style>\n",
        "/*: CssSkip: may stay */\n",
        "/*: JsSkip: may fail. */\n",
        ".a {}\n",
        "</style>\n",
        "<!--: HtmlSkip: may stay -->\n",
        "<!--: JsSkip: may fail. -->\n",
        "<div></div>\n",
    );
    let findings = check_with_config("App.svelte", svelte_source, svelte_config)?;
    let modal_lines: Vec<usize> =
        findings.iter().filter(|finding| finding.rule == "modals").map(|finding| finding.line_number).collect();
    assert_eq!(modal_lines, [3, 8, 12], "{findings:?}");

    // The columns stay exact with CRLF line endings, a shared space dedent, and tab-indented code blocks.
    let crlf_source =
        "/*:\r\n  The value may fail.\r\n\tindented_tab_code_may_stay()\r\n  Second may fail.\r\n*/\r\nint x;\r\n";
    let crlf_findings = check_with_config("a.cpp", crlf_source, "[doc-formats]\ncpp = { markers = [\"/*:\"] }\n")?;
    let crlf_modals: Vec<(usize, usize)> = crlf_findings
        .iter()
        .filter(|finding| finding.rule == "modals")
        .map(|finding| (finding.line_number, finding.column))
        .collect();
    assert_eq!(crlf_modals, [(2, 13), (4, 10)], "{crlf_findings:?}");
    Ok(())
}

#[test]
fn show_settings_lists_custom_markers_and_custom_block_comments_are_checked() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    let config = concat!(
        "[doc-formats]\n",
        "shellscript = { markers = [\"##\", \"#:\"], prose-tags = [\"@note\"] }\n",
        "cmake = { markers = [\"#[[:\"] }\n",
    );
    write_file(temp_dir.path(), ".tersely.toml", config)?;
    write_file(temp_dir.path(), "CMakeLists.txt", "#[[:\n  This may fail.\n]]\nset(A 1)\n")?;

    let show = run_check(temp_dir.path(), &["--show-settings"])?;
    assert_eq!(show.code, 0, "{}", show.stderr);
    let json: serde_json::Value = serde_json::from_str(&show.stdout)?;
    assert_eq!(json["doc_formats"]["shellscript"]["markers"], serde_json::json!(["##", "#:"]));
    assert_eq!(json["doc_formats"]["shellscript"]["prose-tags"], serde_json::json!(["note"]));
    assert_eq!(json["doc_formats"]["cmake"]["markers"], serde_json::json!(["#[[:"]));

    let cmake_findings = parse_findings(&run_check(temp_dir.path(), &["CMakeLists.txt"])?.stdout)?;
    assert!(
        cmake_findings.iter().any(|f| f.rule == "modals" && f.line_number == 2 && f.column == 8),
        "{cmake_findings:?}"
    );

    // SQL `/* ... */` block comments are `marginalia` in `tree-sitter-sequel`.
    // These block comments function as plain comments and as custom doc comments.
    let sql_plain = check_with_config("a.sql", "/* This may fail. */\nSELECT 1;\n", "")?;
    assert!(sql_plain.iter().any(|f| f.rule == "modals" && f.line_number == 1 && f.column == 9), "{sql_plain:?}");
    let sql_custom = check_with_config(
        "a.sql",
        "/*: This may fail. */\nSELECT 1;\n",
        "[doc-formats]\nsql = { markers = [\"/*:\"] }\n",
    )?;
    assert!(sql_custom.iter().any(|f| f.rule == "modals" && f.line_number == 1 && f.column == 10), "{sql_custom:?}");
    Ok(())
}

#[test]
fn a_custom_block_comment_of_blanks_is_an_empty_comment() -> TestResult {
    let findings = check_with_config("a.c", "/*:   */\nint x;\n", "[doc-formats]\nc = { markers = [\"/*:\"] }\n")?;
    let rules: Vec<&str> = findings.iter().map(|finding| finding.rule.as_str()).collect();
    assert_eq!(rules, ["empty-comment"], "{findings:?}");
    Ok(())
}
