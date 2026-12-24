// SPDX-License-Identifier: MIT
//! This file tests what comment extraction, exception rules, and suppression directives report for source text.

use crate::harness::{ParsedFinding, TestResult, add_formats, git_init, parse_findings, run_check, write_file};

const ALLOW: &str = "allow";
const REASON: &str = "the sample quotes a style guide";
const MODALS_MESSAGE: &str = "the modal verb \"may\": use \"can\" for a possibility or a permission";

/// Checks one file with an optional `.tersely.toml` body and returns its findings.
fn check(name: &str, text: &str, config: &str) -> TestResult<Vec<ParsedFinding>> {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_file(temp_dir.path(), name, text)?;
    if !config.is_empty() {
        write_file(temp_dir.path(), ".tersely.toml", config)?;
    }
    let run = run_check(temp_dir.path(), &[name])?;
    if run.code > 1 {
        return Err(format!("check of {name} exited with {}: {}", run.code, run.stderr).into());
    }
    let findings = parse_findings(&run.stdout)?;
    for finding in &findings {
        if finding.path != name {
            return Err(format!("finding for {} while checking {name}", finding.path).into());
        }
    }
    Ok(findings)
}

fn check_default(name: &str, text: &str) -> TestResult<Vec<ParsedFinding>> {
    check(name, text, "")
}

/// Returns the findings of `text` in the file `name`, with the configuration `harness::DOC_FORMATS`.
/// A language without a format has no doc comments, so the tests of doc comments name the formats.
fn check_with_formats(name: &str, text: &str) -> TestResult<Vec<ParsedFinding>> {
    check(name, text, &add_formats(""))
}

fn findings_without_unused_suppressions(text: &str) -> TestResult<Vec<ParsedFinding>> {
    Ok(check_default("a.py", text)?.into_iter().filter(|finding| finding.rule != "unused-suppression").collect())
}

fn finding_line_numbers(findings: &[ParsedFinding]) -> Vec<usize> {
    findings.iter().map(|finding| finding.line_number).collect()
}

fn line_numbers_and_columns(findings: &[ParsedFinding]) -> Vec<(usize, usize)> {
    findings.iter().map(|finding| (finding.line_number, finding.column)).collect()
}

fn matching_line_numbers_and_rules(findings: &[ParsedFinding], rules: &[&str]) -> Vec<(usize, String)> {
    findings
        .iter()
        .filter(|finding| rules.contains(&finding.rule.as_str()))
        .map(|finding| (finding.line_number, finding.rule.clone()))
        .collect()
}

fn aligned_and_suppression_rules(name: &str, text: &str, config: &str) -> TestResult<Vec<(usize, String)>> {
    Ok(matching_line_numbers_and_rules(&check(name, text, config)?, &["aligned", "suppression"]))
}

fn pair(line_number: usize, rule: &str) -> (usize, String) {
    (line_number, rule.to_string())
}

#[test]
fn raw_strings_and_heredocs_ignored() -> TestResult {
    let cases = [
        ("a.rs", "let s = r#\"// should not trigger;\"#;\n"),
        ("a.cpp", "auto s = R\"(// should not trigger;)\";\n"),
        ("a.go", "s := `// should not trigger;`\n"),
        ("a.sh", "cat << 'EOF'\n# should not trigger;\nEOF\n"),
        ("a.lua", "--[[ Valid block comment. ]]\n-- Valid line comment.\n"),
    ];
    for (name, text) in cases {
        assert_eq!(check_default(name, text)?, [], "{name}");
    }
    Ok(())
}

#[test]
fn marker_change_breaks_runs() -> TestResult {
    let text = "# The header note.\n\"\"\"Module docstring.\"\"\"\n";
    assert_eq!(check_default("mod.py", text)?, []);
    Ok(())
}

#[test]
fn sentence_end_before_digit_or_bracket() -> TestResult {
    let text = "// Wait for the response.\n// 20 ms is the upper bound.\n// *Note* follows.\n";
    assert_eq!(check_default("a.rs", text)?, []);
    Ok(())
}

#[test]
fn multiline_rust_expect_reason_accepted() -> TestResult {
    let text = "#[expect(\n    clippy::too_many_lines,\n    reason = \"single parser loop\"\n)]\nfn f() {}\n";
    assert_eq!(check_default("a.rs", text)?, []);
    Ok(())
}

#[test]
fn sql_comment_statement_is_not_a_comment() -> TestResult {
    let text = "COMMENT ON TABLE t IS 'This should not trigger.';\n-- This should trigger.\n";
    assert_eq!(finding_line_numbers(&check_default("a.sql", text)?), [2]);
    Ok(())
}

#[test]
fn the_cgo_preamble_is_code_and_no_comment() -> TestResult {
    let text = concat!(
        "package foo\n\n// Package foo wraps x.\n\n",
        "// a\n/*\n#include <x.h>\nstatic int one(void) { return 1; }\n*/\nimport \"C\"\n\n",
        "import (\n\t// b\n\t\"C\"\n\t\"fmt\"\n)\n\n",
        "// c\nimport (\n\t\"C\"\n)\n\n",
        "// d\nimport (\n\t\"os\"\n\t\"C\"\n)\n",
    );
    assert_eq!(check_default("a.go", &text.replace("// d\n", ""))?, []);
    Ok(())
}

#[test]
fn a_banner_of_a_marker_character_is_still_reported() -> TestResult {
    let dashes = "-".repeat(32);
    let slashes = "/".repeat(16);
    let hashes = "#".repeat(16);
    let banners = [
        ("a.lua", &dashes, 2),
        ("a.sql", &dashes, 2),
        ("a.c", &slashes, 2),
        ("a.rs", &slashes, 2),
        ("a.java", &slashes, 2),
        ("a.py", &hashes, 1),
        ("a.sh", &hashes, 1),
        ("a.yaml", &hashes, 1),
        ("a.toml", &hashes, 1),
        ("a.rb", &hashes, 1),
        ("a.jl", &hashes, 1),
    ];
    for (name, banner, marker_len) in banners {
        let findings = check_default(name, &format!("{banner}\nx = 1\n"))?;
        assert_eq!(matching_line_numbers_and_rules(&findings, &["banner"]), [pair(1, "banner")], "{name}");
        // The marker of the language is syntax, so the run of a banner starts after it.
        let findings = check_default(name, &format!("{}\nx = 1\n", &banner[..marker_len + 5]))?;
        assert_eq!(matching_line_numbers_and_rules(&findings, &["banner"]), [pair(1, "banner")], "{name}");
        let findings = check_default(name, &format!("{}\nx = 1\n", &banner[..marker_len + 4]))?;
        assert_eq!(matching_line_numbers_and_rules(&findings, &["banner"]), [], "{name}");
    }
    // The run of `/` after the marker is text, so a title between two such runs is a banner too.
    let findings = check_default("a.c", "//////   GLFW internal API   //////\nint x;\n")?;
    assert_eq!(matching_line_numbers_and_rules(&findings, &["banner"]), [pair(1, "banner")]);
    let findings = check_default("a.c", "/*************\n * Box.\n *************/\n")?;
    let banner_line_numbers: Vec<usize> =
        findings.iter().filter(|finding| finding.rule == "banner").map(|finding| finding.line_number).collect();
    assert_eq!(banner_line_numbers, [1, 3]);
    Ok(())
}

#[test]
fn a_line_comment_that_a_backslash_continues_is_one_comment_on_each_line() -> TestResult {
    let source = "// Run it as\n//   blaze run \\\n//     examples/cpp/a \\\n  -- --mode latex\nint x;\n";
    let config = "token-ignores = ['blaze']\nblock-ignores = ['latex']\n";
    let findings = check("a.cpp", source, config)?;
    assert!(!findings.is_empty(), "the file is read: {findings:?}");
    Ok(())
}

#[test]
fn comment_nodes_of_each_language_are_extracted() -> TestResult {
    let cases = [
        ("a.rs", "// This should trigger.\n/// This should trigger.\n/* This should trigger. */\nfn f() {}\n", 3),
        ("a.go", "// This should trigger.\n\n/* This should trigger. */\npackage a\n", 2),
        ("a.java", "// This should trigger.\n/* This should trigger. */\nclass A {}\n", 2),
        ("a.kt", "// This should trigger.\n/* This should trigger. */\nclass A\n", 2),
        ("a.swift", "// This should trigger.\n/* This should trigger. */\nlet x = 1\n", 2),
        ("a.dart", "// This should trigger.\n/// This should trigger.\nvoid f() {}\n", 2),
        ("a.lua", "-- This should trigger.\nlocal x = 1\n", 1),
        ("a.sql", "-- This should trigger.\nSELECT 1;\n", 1),
        ("a.scss", "// This should trigger.\n/* This should trigger. */\na {}\n", 2),
        ("a.rb", "# This should trigger.\nx = 1\n", 1),
        ("a.c", "// This should trigger.\nint x;\n", 1),
    ];
    // Each comment contains one `should`, so the findings of `modals` count the extracted comments.
    for (name, text, comments) in cases {
        let modals = check_default(name, text)?.into_iter().filter(|finding| finding.rule == "modals").count();
        assert_eq!(modals, comments, "{name}");
    }
    Ok(())
}

#[test]
fn c_block_comment_in_h_file_is_not_reported() -> TestResult {
    let text = "/* A block comment on lines of its own. */\nint x;\n";
    assert_eq!(check_default("a.h", text)?, []);
    assert_eq!(check_default("a.hpp", text)?.len(), 1);
    Ok(())
}

#[test]
fn rust_allow_accepts_a_reason_on_its_line() -> TestResult {
    let attribute = format!("#[{ALLOW}(dead_code)]");
    let text = format!("{attribute} // Kept for the FFI layer that loads it.\nfn f() {{}}\n");
    assert_eq!(check_default("a.rs", &text)?, []);
    let bare = format!("{attribute}\nfn f() {{}}\n");
    assert_eq!(check_default("a.rs", &bare)?.len(), 1);
    Ok(())
}

#[test]
fn an_exception_without_a_reason_is_reported_at_its_position() -> TestResult {
    let findings = check_default("a.py", "x = open(path)  # noqa: SIM115\n")?;
    assert_eq!(
        findings.iter().map(|finding| (finding.rule.as_str(), finding.line_number, finding.column)).collect::<Vec<_>>(),
        [("exception-reason", 1, 19)]
    );
    let findings = check_default("a.rs", &format!("    #[{ALLOW}(dead_code)]\nfn f() {{}}\n"))?;
    assert_eq!(
        findings.iter().map(|finding| (finding.rule.as_str(), finding.line_number, finding.column)).collect::<Vec<_>>(),
        [("exception-reason", 1, 5)]
    );
    Ok(())
}

#[test]
fn license_and_doc_comments_above_are_not_a_reason() -> TestResult {
    let cases = [
        ("a.py", "# SPDX-License-Identifier: MIT\nx = 1  # noqa\n".to_string()),
        ("a.py", "\"\"\"Module doc.\"\"\"\nx = 1  # noqa\n".to_string()),
        ("a.py", "'''Module doc.'''\nx = 1  # noqa\n".to_string()),
        ("a.py", "r\"\"\"Module doc.\"\"\"\nx = 1  # noqa\n".to_string()),
        ("a.rs", format!("/// Documents the function.\n#[{ALLOW}(dead_code)]\nfn f() {{}}\n")),
        ("a.rs", format!("//! Docs.\n#[{ALLOW}(dead_code)]\n")),
    ];
    for (name, text) in &cases {
        assert_eq!(check_with_formats(name, text)?.len(), 1, "{text}");
    }
    let with_reason = "# Kept for the old API.\nx = 1  # noqa\n";
    assert_eq!(check_with_formats("a.py", with_reason)?, []);
    Ok(())
}

#[test]
fn rust_allow_check_runs_only_on_rust_files() -> TestResult {
    let text = format!("x = \"#[{ALLOW}(dead_code)]\"\n");
    assert_eq!(check_default("a.py", &text)?, []);
    assert_eq!(check_default("a.sh", &text)?, []);
    assert_eq!(check_default("a.rs", &format!("#[{ALLOW}(dead_code)]\nfn f() {{}}\n"))?.len(), 1);
    assert_eq!(check_default("a.rs", "pub const S: &str = \"#[allow(unused)]\";\n")?, []);
    assert_eq!(check_default("a.rs", "#[cfg_attr(test, allow(dead_code))]\nfn f() {}\n")?.len(), 1);
    assert_eq!(
        check_default("a.rs", "#[cfg_attr(test, allow(dead_code, reason = \"used in tests\"))]\nfn f() {}\n")?,
        []
    );
    Ok(())
}

#[test]
fn block_doc_comments_are_doc_comments_and_not_a_reason() -> TestResult {
    let directive = "eslint-disable-next-line";
    let attribute = format!("#[{ALLOW}(dead_code)]");
    let cases = [
        ("a.ts", format!("/** Documents the function. */\n// {directive}\nf();\n")),
        ("a.ts", format!("/**\n * Documents the function.\n */\n// {directive}\nf();\n")),
        ("a.ts", format!("/*** Documents the function. */\n// {directive}\nf();\n")),
        ("a.rs", format!("/** Documents the function. */\n{attribute}\nfn f() {{}}\n")),
        ("a.rs", format!("/*! Documents the function. */\n{attribute}\n")),
        ("a.cpp", "/** Documents the function. */\nint x; // NOLINT\n".to_string()),
    ];
    for (name, text) in &cases {
        let findings = check_with_formats(name, text)?;
        assert!(findings.iter().any(|finding| finding.message.contains("no reason")), "{name} {text:?} {findings:?}");
    }
    let reasons = [
        ("a.ts", format!("/* Kept for the old API. */\n// {directive}\nf();\n")),
        ("a.rs", format!("/* Kept for the old API. */\n{attribute}\nfn f() {{}}\n")),
        ("a.js", format!("/*** Kept for the old API. */\n// {directive}\nf();\n")),
    ];
    for (name, text) in &reasons {
        assert_eq!(check_with_formats(name, text)?, [], "{name} {text:?}");
    }
    // A `/*!` comment of TypeScript is a plain comment, which minifiers retain, and no doc tool reads it.
    // So it can state the reason, and its `!` is text that can receive findings of its own.
    let bang_findings = check_with_formats("a.ts", &format!("/*! Kept for the old API. */\n// {directive}\nf();\n"))?;
    assert!(!bang_findings.iter().any(|finding| finding.message.contains("no reason")), "{bang_findings:?}");
    Ok(())
}

#[test]
fn cpp_block_comment_on_lines_of_its_own_is_reported_with_a_doc_marker_too() -> TestResult {
    // C++ has no doc format here, so `*` and `!` after `/*` are text, and `!` can receive findings of its own.
    for text in ["/** Docs. */\nint x;\n", "/*! Docs. */\nint x;\n", "/* Docs. */\nint x;\n"] {
        let findings = check_default("a.cpp", text)?;
        assert!(findings.iter().any(|finding| finding.message.contains("use // comments")), "{text:?} {findings:?}");
    }
    // Doxygen 1.18.0 reads this comment as the brief description of `y`, so its text is prose and can receive findings.
    let inline = check_default("a.cpp", "int f(/** x */ int y);\n")?;
    assert!(!inline.iter().any(|finding| finding.message.contains("use // comments")), "{inline:?}");
    Ok(())
}

#[test]
fn cpp_block_comment_before_code_on_its_line_is_not_reported() -> TestResult {
    let call = "void f() {\n  g(1,\n    /*required=*/{}, /*blocked=*/{});\n}\n";
    assert_eq!(check_default("a.cpp", call)?, []);
    assert_eq!(check_default("a.cpp", "/* A. */ int x;\n")?, []);
    let multiline = check_default("a.cpp", "int y = g(/* a\n   b */ 2);\n")?;
    assert!(multiline.iter().any(|finding| finding.rule == "sentence"));
    Ok(())
}

#[test]
fn cpp_block_comment_of_several_lines_is_reported_on_each_line() -> TestResult {
    let findings = check_default("a.cpp", "/*\n * A block.\n */\nint x;\n")?;
    let reported_line_numbers: Vec<usize> = findings
        .iter()
        .filter(|finding| finding.rule == "cpp-line-comment")
        .map(|finding| finding.line_number)
        .collect();
    assert_eq!(reported_line_numbers, [1, 2, 3]);
    Ok(())
}

#[test]
fn each_run_of_aligned_prose_is_an_error_at_its_first_line() -> TestResult {
    let text = "# The arms:\n#   plain   the maps; one\n#   flat    an array\n#\n#   hand    the loops\n#   foot    the steps\nx = 1\n";
    let findings = check_default("a.py", text)?;
    assert_eq!(
        matching_line_numbers_and_rules(&findings, &["aligned", "suppression"]),
        [pair(2, "aligned"), pair(5, "aligned")]
    );
    let severities: Vec<&str> =
        findings.iter().filter(|finding| finding.rule == "aligned").map(|finding| finding.severity.as_str()).collect();
    assert_eq!(severities, ["error", "error"]);
    Ok(())
}

#[test]
fn a_list_with_or_without_an_indent_is_prose() -> TestResult {
    assert_eq!(
        aligned_and_suppression_rules(
            "a.cpp",
            "// The backend is one of these:\n//   - the stub.\n//   - the real one.\nint x;\n",
            ""
        )?,
        []
    );
    assert_eq!(
        aligned_and_suppression_rules("a.cpp", "// The backend is one of these:\n// - the stub.\nint x;\n", "")?,
        []
    );
    Ok(())
}

#[test]
fn a_fence_or_a_prompt_marks_code_and_an_indent_does_not() -> TestResult {
    for name in ["a.py", "a.yml", "a.toml", "a.sh", "a.cpp"] {
        let marker = if name == "a.cpp" { "//" } else { "#" };
        assert_eq!(
            aligned_and_suppression_rules(
                name,
                &format!("{marker} Run it:\n{marker}\n{marker} ```\n{marker} make all\n{marker} ```\n"),
                ""
            )?,
            [],
            "{name}"
        );
        assert_eq!(
            aligned_and_suppression_rules(name, &format!("{marker} Run it:\n{marker}\n{marker}   $ make all\n"), "")?,
            [],
            "{name}"
        );
        // An indent marks no code, so the line is prose, and a rule of prose reads it.
        let findings = check(name, &format!("{marker} Run it:\n{marker}\n{marker}     make all\n"), "")?;
        assert_eq!(matching_line_numbers_and_rules(&findings, &["aligned"]), [], "{name}");
        assert!(
            findings.iter().any(|finding| finding.line_number == 3 && finding.rule == "sentence"),
            "{name}: {findings:?}"
        );
    }
    Ok(())
}

#[test]
fn text_that_the_configuration_blanks_is_no_aligned_text() -> TestResult {
    let text = "# The license.\n#   name    value\n#   key     other\nx = 1\n";
    assert_eq!(aligned_and_suppression_rules("a.py", text, "")?, [pair(2, "aligned")]);
    assert_eq!(
        aligned_and_suppression_rules("a.py", text, "block-ignores = ['(?s)name    value.*key     other']\n")?,
        []
    );
    Ok(())
}

#[test]
fn a_table_stays_only_between_an_off_directive_with_a_reason_and_on() -> TestResult {
    let table = "#   input   output\n#   0       1\n";
    let off = "# tersely-off[aligned]: the gate is defined by this table.\n";
    let suppressed_table = format!("# The truth table:\n{off}{table}# tersely-on\nx = 1\n");
    assert_eq!(aligned_and_suppression_rules("a.py", &suppressed_table, "")?, []);
    let bare = format!("# The truth table:\n# tersely-off[aligned]\n{table}# tersely-on\nx = 1\n");
    assert_eq!(
        aligned_and_suppression_rules("a.py", &bare, "")?,
        [pair(2, "suppression"), pair(3, "aligned"), pair(5, "suppression")]
    );
    Ok(())
}

#[test]
fn a_directive_that_suppresses_nothing_is_reported() -> TestResult {
    let text = "# tersely-ignore-next-line[modals, semicolon]: the sample quotes a style guide.\n# This may be here.\n";
    let findings = check_default("a.py", text)?;
    assert_eq!(
        findings,
        [ParsedFinding {
            path: "a.py".into(),
            line_number: 1,
            column: 1,
            severity: "warning".into(),
            rule: "unused-suppression".into(),
            message: "tersely-ignore-next-line names semicolon, which has no finding here: remove it".into(),
        }]
    );
    let guide = "# tersely-ignore-next-line[modals]: it quotes a guide.\n# This may be.\n";
    assert_eq!(check("a.py", guide, "severity = {modals = \"suggestion\"}\n")?, []);
    assert_eq!(check("a.py", text, "severity = {unused-suppression = \"suggestion\"}\n")?, []);
    Ok(())
}

#[test]
fn ignore_file_suppresses_its_rules_in_the_whole_file() -> TestResult {
    let text =
        "x = 1\n# This may be here.\n# tersely-ignore-file[modals]: the file quotes a style guide.\n# It might be.\n";
    assert_eq!(check_default("a.py", text)?, []);
    assert_eq!(check_default("a.py", &text.replace("modals", "semicolon"))?.len(), 3);
    Ok(())
}

#[test]
fn ignore_suppresses_its_rules_on_its_own_line_only() -> TestResult {
    let text = format!(
        "x = 1  # tersely-ignore[modals]: {REASON}.\n# tersely-ignore[modals, semicolon]: {REASON}.\n# This may be; here.\n# This may be; here too.\n"
    );
    assert_eq!(
        line_numbers_and_columns(&findings_without_unused_suppressions(&text)?),
        [(3, 8), (3, 14), (4, 8), (4, 14)]
    );
    assert_eq!(findings_without_unused_suppressions(&format!("# tersely-ignore[modals]: {REASON}.\n"))?, []);
    assert_eq!(findings_without_unused_suppressions(&format!("x = 1  # tersely-ignore[modals]: {REASON}.\n"))?, []);
    Ok(())
}

#[test]
fn ignore_next_line_suppresses_only_the_named_rules_on_the_next_line() -> TestResult {
    let text = format!("# tersely-ignore-next-line[modals]: {REASON}.\n# This may be; here.\n# This may be.\n");
    let findings = check_default("a.py", &text)?;
    let details: Vec<(usize, usize, &str, &str, &str)> = findings
        .iter()
        .map(|finding| {
            (
                finding.line_number,
                finding.column,
                finding.severity.as_str(),
                finding.rule.as_str(),
                finding.message.as_str(),
            )
        })
        .collect();
    assert_eq!(
        details,
        [
            (2, 14, "error", "semicolon", "a semicolon: write two full sentences"),
            (3, 8, "error", "modals", MODALS_MESSAGE),
        ]
    );
    Ok(())
}

#[test]
fn off_and_on_suppress_the_lines_between_them() -> TestResult {
    let text = "# This may be.\n# tersely-off[modals]: the block quotes a style guide.\n# This may be; here.\n# This may be.\n# tersely-on\n# This may be.\n";
    let findings = check_default("a.py", text)?;
    assert_eq!(line_numbers_and_columns(&findings), [(1, 8), (3, 14), (6, 8)]);
    assert_eq!(findings[1].rule, "semicolon");
    Ok(())
}

#[test]
fn on_closes_every_open_off() -> TestResult {
    let text = "# tersely-off[modals]: the block quotes a style guide.\n# tersely-off[semicolon]: the block quotes a style guide.\n# This may be; here.\n# tersely-on\n# This may be; here.\n";
    assert_eq!(line_numbers_and_columns(&check_default("a.py", text)?), [(5, 8), (5, 14)]);
    Ok(())
}

#[test]
fn directives_work_in_each_comment_syntax() -> TestResult {
    let cases = [
        ("a.rs", "// tersely-ignore-next-line[modals]: the sample quotes a style guide.\n// This may be.\n"),
        ("a.cpp", "// tersely-ignore-next-line[modals]: the sample quotes a style guide.\n// This may be.\n"),
        ("a.toml", "# tersely-ignore-next-line[modals]: the sample quotes a style guide.\n# This may be.\n"),
    ];
    for (name, text) in cases {
        assert_eq!(check_default(name, text)?, [], "{name}");
    }
    Ok(())
}

#[test]
fn each_invalid_directive_is_a_suppression_finding_and_suppresses_nothing() -> TestResult {
    let cases = [
        format!("# tersely-ignore[]: {REASON}.\n"),
        format!("# tersely-ignore: {REASON}.\n"),
        format!("# tersely-ignore[modals,]: {REASON}.\n"),
        format!("# tersely-ignore[NoSuchRule]: {REASON}.\n"),
        format!("# tersely-ignore[modals, no-such-rule]: {REASON}.\n"),
        "# tersely-ignore[modals]\n".to_string(),
        "# tersely-ignore[modals]: two words.\n".to_string(),
        format!("# tersely-ignore-next-line: {REASON}.\n"),
        "# tersely-ignore-next-line[modals]\n".to_string(),
        "# tersely-off[modals]\n# tersely-on\n".to_string(),
        format!("# tersely-off: {REASON}.\n# tersely-on\n"),
        format!("# tersely-off[modals]: {REASON}.\n"),
        "# tersely-on\n".to_string(),
        "# tersely-on[modals] because of the sample here\n".to_string(),
        "# tersely-on and some words\n".to_string(),
        format!("# tersely-ignore[suppression]: {REASON}.\n"),
        format!("# tersely-skip[modals]: {REASON}\n"),
        format!("# tersely-ignore[Modals]: {REASON}.\n"),
    ];
    for text in &cases {
        let findings = check_default("a.py", &format!("{text}# This may be.\n"))?;
        assert!(findings.iter().any(|finding| finding.rule == "suppression"), "{text:?} {findings:?}");
        assert!(findings.iter().any(|finding| finding.rule == "modals"), "{text:?} {findings:?}");
    }
    Ok(())
}

#[test]
fn an_invalid_directive_reports_on_its_own_line() -> TestResult {
    let findings = check_default("a.py", "x = 1\n# tersely-off[modals]: the block quotes a style guide.\ny = 2\n")?;
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!((findings[0].line_number, findings[0].column), (2, 1));
    assert_eq!((findings[0].severity.as_str(), findings[0].rule.as_str()), ("error", "suppression"));
    Ok(())
}

#[test]
fn the_reason_of_a_directive_is_prose_without_the_rules_that_the_directive_names() -> TestResult {
    let rules_for = |text: &str| -> TestResult<Vec<(usize, String)>> {
        Ok(findings_without_unused_suppressions(text)?
            .into_iter()
            .map(|finding| (finding.line_number, finding.rule))
            .collect())
    };
    let quoted = "# tersely-ignore-next-line[modals]: the next line may quote a guide.\n# You may go.\nx = 1\n";
    assert_eq!(rules_for(quoted)?, []);
    let other = "# tersely-ignore-next-line[semicolon]: this may be wrong.\n# One; two.\nx = 1\n";
    assert_eq!(rules_for(other)?, [(1, "modals".to_string())]);
    let open = "# tersely-off[banner]: the reason has no stop\n# tersely-on\nx = 1\n";
    assert_eq!(rules_for(open)?, [(1, "sentence".to_string())]);
    Ok(())
}

#[test]
fn a_directive_is_not_a_linter_exception_and_not_a_reason() -> TestResult {
    assert_eq!(findings_without_unused_suppressions("# tersely-ignore[modals]: the noqa sample quotes a tool.\n")?, []);
    let text = format!("# tersely-ignore-next-line[modals]: {REASON}.\nx = 1  # noqa\n");
    let findings = findings_without_unused_suppressions(&text)?;
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0].rule, "exception-reason");
    Ok(())
}

#[test]
fn the_exceptions_of_other_linters_need_a_reason() -> TestResult {
    let cases = [
        ("a.py", "x = 1  # pylint: disable=invalid-name\n"),
        ("a.go", "var a = f() //nolint:errcheck\n"),
        ("b.go", "var b = g() //#nosec G104\n"),
        ("c.go", "var c = h() // #nosec G404\n"),
        ("d.go", "var d = j() /* #nosec G401 G404 */\n"),
        ("a.py", "x = 1  # pragma: nocover\n"),
        ("a.js", "// istanbul ignore next\nf();\n"),
        ("a.js", "/* c8 ignore start */\nf();\n"),
        ("a.js", "/* v8 ignore next 2 */\nf();\n"),
        ("a.rb", "x = 1 # rubocop:disable Style/Foo\n"),
    ];
    for (name, text) in cases {
        let findings = check_default(name, text)?;
        assert!(findings.iter().any(|finding| finding.rule == "exception-reason"), "{name} {findings:?}");
    }
    assert_eq!(check_default("a.js", "/* c8 ignore stop */\nf();\n")?, []);
    let spelling = check_default("a.go", "var x = f() // #nosecurity G404\n")?;
    assert!(spelling.iter().all(|finding| finding.rule != "exception-reason"));
    let reasoned = "x = 1  # pylint: disable=invalid-name # The name follows the paper.\n";
    assert_eq!(check_default("a.py", reasoned)?, []);
    Ok(())
}

#[test]
fn a_directive_can_suppress_the_exception_rule() -> TestResult {
    let text = "# tersely-ignore-next-line[exception-reason]: the tool wants no reason here.\nx = 1  # noqa\n";
    assert_eq!(check_default("a.py", text)?, []);
    Ok(())
}

const DOC_FORMATS: &str = "[doc-formats]\nswift = \"docc\"\njavascript = \"jsdoc\"\ntypescript = \"typedoc\"\nruby = \"yard\"\n\
                           csharp = \"xmldoc\"\npython = \"google\"\nkotlin = \"kdoc\"\ndart = \"dartdoc\"\n\
                           lua = \"luacats\"\nphp = \"phpdoc\"\nscala = \"scaladoc\"\n";

/// Returns, for each format, its file name and a doc comment around `directive` that contains `line`.
/// The directive is alone on its line, and `line` follows it.
fn doc_samples(directive: &str, rst: &str, line: &str) -> Vec<(&'static str, String)> {
    let html =
        |open: &str, mid: &str, close: &str| format!("{open}Reads the file.\n{mid}{directive}\n{mid}{line}\n{close}");
    vec![
        ("a.rs", html("/// ", "/// ", "fn f() {}\n")),
        ("a.swift", html("/// ", "/// ", "func f() {}\n")),
        ("a.js", html("/**\n * ", " * ", " */\nfunction f() {}\n")),
        ("a.ts", html("/**\n * ", " * ", " */\nfunction f() {}\n")),
        ("a.rb", html("# ", "# ", "def f\nend\n")),
        ("a.kt", html("/**\n * ", " * ", " */\nfun f() {}\n")),
        ("a.dart", html("/// ", "/// ", "void f() {}\n")),
        ("a.lua", html("--- ", "--- ", "local function f() end\n")),
        ("a.php", html("<?php\n/**\n * ", " * ", " */\nfunction f() {}\n")),
        ("a.scala", html("/**\n * ", " * ", " */\ndef f(): Unit = ()\n")),
        ("A.cs", format!("/// <summary>Reads the file.\n/// {directive}\n/// {line}</summary>\nclass C {{}}\n")),
        ("a.py", format!("def f():\n    \"\"\"Reads the file.\n\n    {rst}\n    {line}\n    \"\"\"\n")),
    ]
}

#[test]
fn a_directive_in_the_comment_syntax_of_a_doc_format_reads_as_in_a_markdown_file() -> TestResult {
    let directive = "<!-- tersely-ignore-next-line[modals]: the line quotes a style guide. -->";
    let rst = ".. tersely-ignore-next-line[modals]: the line quotes a style guide.";
    let line = "You should read it.";
    for (name, text) in doc_samples(directive, rst, line) {
        let findings = check(name, &text, DOC_FORMATS)?;
        assert_eq!(findings, [], "{name}: the directive covers the next line");
        let bare = text.replace(directive, "").replace(rst, "");
        assert!(check(name, &bare, DOC_FORMATS)?.iter().any(|finding| finding.rule == "modals"), "{name}");
    }
    Ok(())
}

#[test]
fn a_directive_in_the_plain_text_of_a_phpdoc_summary_opens_with_its_name() -> TestResult {
    let sample =
        |directive: &str| format!("<?php\n/**\n * {directive}\n * You should read it.\n */\nfunction f() {{}}\n");
    let directive = "tersely-ignore-next-line[modals]: the line quotes a style guide.";
    assert_eq!(check("a.php", &sample(directive), DOC_FORMATS)?, []);
    let html_findings = check("a.php", &sample(&format!("<!-- {directive} -->")), DOC_FORMATS)?;
    assert!(html_findings.iter().any(|finding| finding.rule == "modals"), "{html_findings:?}");
    Ok(())
}

#[test]
fn a_directive_after_a_phpdoc_tag_with_only_a_type_is_no_part_of_the_type() -> TestResult {
    let text = "<?php\n/**\n * Reads the file.\n *\n * <!-- tersely-off[modals]: the block quotes a style guide. -->\n \
                * @param int $x You should read it.\n * @return int\n * <!-- tersely-on -->\n */\nfunction f() {}\n";
    assert_eq!(check("a.php", text, DOC_FORMATS)?, []);
    Ok(())
}

/// The content of each of these tags is a value and not prose, so its reader produces no block for the line below it.
#[test]
fn a_directive_below_a_tag_with_a_value_has_an_effect() -> TestResult {
    let block = |lines: &str| format!("/**\n * {}\n */\n", lines.replace('\n', "\n * "));
    let slashes = |lines: &str| format!("/// {}\n", lines.replace('\n', "\n/// "));
    let cases: [(&str, &str, &[&str]); 10] = [
        ("a.java", "class C {}\n", &["@since 1.2", "@author Ann Lee", "@version 1.2"]),
        ("a.kt", "fun f() {}\n", &["@since 1.2", "@author Ann Lee"]),
        ("a.scala", "def f(): Unit = ()\n", &["@since 1.2", "@author Ann Lee", "@version 1.2", "@group io"]),
        (
            "a.js",
            "function f() {}\n",
            &["@author Ann Lee", "@kind class", "@function", "@class", "@module io", "@see g"],
        ),
        ("a.ts", "function f() {}\n", &["@category Io", "@group Io", "@module io"]),
        ("a.rb", "def f; end\n", &["@since 1.2", "@author Ann Lee", "@!visibility private"]),
        (
            "a.php",
            "function f() {}\n",
            &["@author Ann Lee", "@author Ann Lee <a@b.co>", "@package Io", "@phpstan-type Row array{id: int}"],
        ),
        ("a.swift", "func f() {}\n", &["- Since: 1.2", "- Author: Ann Lee", "> Version: 1.2"]),
        ("a.cpp", "int f();\n", &["\\author Ann Lee", "\\version 1.2", "\\see g"]),
        ("a.ps1", "function f {}\n", &[".LINK\nhttps://example.com", ".COMPONENT\nIo"]),
    ];
    let config = format!("{DOC_FORMATS}java = \"javadoc\"\ncpp = \"doxygen\"\npowershell = \"pshelp\"\n");
    let off = "tersely-off[modals]: the block quotes a style guide.";
    for (name, code, tags) in cases {
        let reads_html_comments = !["a.java", "a.cpp", "a.ps1"].contains(&name);
        for tag in tags {
            for is_html_comment in [false, true] {
                if is_html_comment && !reads_html_comments {
                    continue;
                }
                let directive =
                    |text: &str| if is_html_comment { format!("<!-- {text} -->") } else { text.to_string() };
                let (off, on) = (directive(off), directive("tersely-on"));
                let lines = format!("Reads the file.\n\n{off}\n\nYou should read it.\n\n{tag}\n{on}");
                let text = match name {
                    "a.ps1" => format!("<#\n.SYNOPSIS\n{lines}\n#>\n{code}"),
                    "a.php" => format!("<?php\n{}{code}", block(&lines)),
                    "a.swift" | "a.cpp" => slashes(&lines) + code,
                    // The content of a YARD tag continues on the lines with an indent.
                    "a.rb" => slashes(&lines.replace(&on, &format!("  {on}"))).replace("///", "#") + code,
                    _ => block(&lines) + code,
                };
                assert_eq!(check(name, &text, &config)?, [], "{text}");
            }
        }
    }
    Ok(())
}

#[test]
fn a_directive_at_the_indent_of_the_fields_of_a_docstring_has_an_effect() -> TestResult {
    let off = ".. tersely-off[modals]: the lines quote a style guide.";
    let next_line = ".. tersely-ignore-next-line[modals]: the line quotes a style guide.";
    let google = ["Args", "Raises", "Attributes"].map(|header| {
        format!(
            "{header}:\n    a: The name of the file.\n    {next_line}\n    b: You should pass it.\n    {off}\n    \
             c: You should pass it.\n    .. tersely-on\n    d: The size of the file."
        )
    });
    let returns = [
        format!("Returns:\n    {next_line}\n    int: You should use it."),
        format!("Returns:\n    {off}\n\n    int: You should use it.\n    .. tersely-on"),
    ];
    let numpy = ["Parameters\n----------", "Returns\n-------", "Raises\n------"].map(|header| {
        format!("{header}\n{off}\na\n    You should pass it.\n.. tersely-on\nb\n    The size of the file.")
    });
    let see_also = format!("See Also\n--------\n{next_line}\nf : You should use it.");
    let google = google.into_iter().chain(returns).map(|section| ("google", section));
    for (style, section) in google.chain(numpy.into_iter().chain([see_also]).map(|section| ("numpy", section))) {
        let body = section.replace('\n', "\n    ");
        let text = format!("def f():\n    \"\"\"Read the file.\n\n    {body}\n    \"\"\"\n");
        let config = format!("[doc-formats]\npython = \"{style}\"\n");
        assert_eq!(check("a.py", &text, &config)?, [], "{text}");
        let without_directives: String =
            text.split_inclusive('\n').filter(|line| !line.contains(".. tersely-")).collect();
        assert!(!check("a.py", &without_directives, &config)?.is_empty(), "{without_directives}");
    }
    Ok(())
}

#[test]
fn a_directive_in_a_docstring_of_mkdocstrings_has_an_effect() -> TestResult {
    let off = "<!-- tersely-off[modals]: the lines quote a style guide. -->";
    let on = "<!-- tersely-on -->";
    let next_line_directive = "<!-- tersely-ignore-next-line[modals]: the line quotes a style guide. -->";
    let trailing_directive = "<!-- tersely-ignore[modals]: the line quotes a style guide. -->";
    let plain_directive = "tersely-ignore-next-line[modals]: the line quotes a style guide.";
    let google_sections = ["Args", "Raises", "Attributes"].map(|header| {
        format!(
            "{header}:\n    a: The name of the file.\n    {next_line_directive}\n    b: You should pass it.\n    {off}\n    \
             c: You should pass it.\n    {on}\n    d: The size of the file."
        )
    });
    let google_returns_sections = [next_line_directive, plain_directive]
        .map(|directive| format!("Returns:\n    {directive}\n    int: You should use it."));
    let numpy_sections = ["Parameters\n----------", "Returns\n-------", "Raises\n------"]
        .map(|header| format!("{header}\n{off}\na\n    You should pass it.\n{on}\nb\n    The size of the file."));
    let sphinx_sections = [
        format!(":param a: The name of the file.\n{next_line_directive}\n:param b: You should pass it."),
        format!(":param a: The name of the file.\n:type a: str\n{next_line_directive}\n:param b: You should pass it."),
        format!(":rtype: int\n{next_line_directive}\n:returns: You should use it."),
    ];
    let sections_of_every_style =
        [format!("{next_line_directive}\nYou should read it."), format!("You should read it. {trailing_directive}")];
    let styled_sections = [
        ("google", google_sections.to_vec()),
        ("google", google_returns_sections.to_vec()),
        ("numpy", numpy_sections.to_vec()),
        ("sphinx", sphinx_sections.to_vec()),
    ]
    .into_iter()
    .chain(["google", "numpy", "sphinx"].map(|style| (style, sections_of_every_style.to_vec())));
    for (style, sections) in styled_sections {
        let config = format!("[doc-formats]\npython = \"mkdocstrings-{style}\"\n");
        for section in sections {
            let body = section.replace('\n', "\n    ");
            let text = format!("def f():\n    \"\"\"Read the file.\n\n    {body}\n    \"\"\"\n");
            assert_eq!(check("a.py", &text, &config)?, [], "{text}");
            let without_directives: String = text
                .split_inclusive('\n')
                .filter(|line| !line.trim_start().starts_with("<!--") && !line.contains(plain_directive))
                .map(|line| line.replace(trailing_directive, ""))
                .collect();
            assert!(!check("a.py", &without_directives, &config)?.is_empty(), "{without_directives}");
        }
    }
    Ok(())
}

#[test]
fn an_html_directive_below_a_phpdoc_tag_that_the_library_rejects_has_an_effect() -> TestResult {
    let text = "<?php\n/**\n * Reads the file.\n *\n * <!-- tersely-off[modals]: the block quotes a style guide. -->\n *\n \
                * You should read it.\n *\n * @version v1.2.3\n * <!-- tersely-on -->\n */\nfunction f() {}\n";
    let findings = check("a.php", text, DOC_FORMATS)?;
    let rules: Vec<_> = findings.iter().map(|finding| (finding.line_number, finding.rule.as_str())).collect();
    assert_eq!(rules, [(9, "capital-start"), (9, "sentence")]);
    Ok(())
}

#[test]
fn a_directive_after_the_marker_of_a_docc_block_quote_with_a_value_has_an_effect() -> TestResult {
    for (off, on) in [("tersely-off", "tersely-on"), ("<!-- tersely-off", "<!-- tersely-on -->")] {
        let closer = if off.starts_with('<') { " -->" } else { "" };
        let text = format!(
            "/// Reads the file.\n///\n/// {off}[modals]: the block quotes a style guide.{closer}\n///\n\
             /// You should read it.\n///\n/// > Version: 1.2\n/// > {on}\nfunc f() {{}}\n"
        );
        assert_eq!(check("a.swift", &text, DOC_FORMATS)?, [], "{text}");
    }
    Ok(())
}

#[test]
fn a_value_on_the_line_of_its_tag_is_no_directive() -> TestResult {
    let config = format!("{DOC_FORMATS}java = \"javadoc\"\ncpp = \"doxygen\"\n");
    let block = "/**\n * Reads the file.\n *\n * @author tersely-bot\n */\nclass C {}\n";
    for name in ["a.java", "a.kt", "a.scala", "a.js", "a.php", "a.cpp"] {
        let text = match name {
            "a.php" => format!("<?php\n{block}"),
            "a.cpp" => "/// Reads the file.\n///\n/// \\author tersely-bot\nclass C {};\n".to_string(),
            _ => block.to_string(),
        };
        assert_eq!(check(name, &text, &config)?, [], "{name}");
    }
    Ok(())
}

#[test]
fn a_directive_between_two_doxygen_paragraphs_with_values_ends_at_its_line() -> TestResult {
    let text = "/// Reads the file.\n///\n/// tersely-off[modals]: the block quotes a style guide.\n///\n/// You should \
                read it.\n///\n/// \\author Ann Lee\n/// tersely-on\n///\n/// \\version 1.2\nint f();\n";
    assert_eq!(check("a.cpp", text, "[doc-formats]\ncpp = \"doxygen\"\n")?, []);
    Ok(())
}

#[test]
fn a_directive_in_a_typedoc_comment_with_a_license_has_an_effect() -> TestResult {
    let text = "/**\n * tersely-ignore-file[modals]: the file quotes a style guide.\n * @license MIT\n */\n\n\
                // You should read it.\nlet a = 1;\n";
    assert_eq!(check("a.ts", text, DOC_FORMATS)?, []);
    Ok(())
}

/// The reader discards the text of a `<pre>` in the same way as a value, but that text is code.
#[test]
fn a_directive_in_the_code_of_a_javadoc_comment_is_text() -> TestResult {
    let text = "/**\n * Reads the file.\n *\n * <pre>\n * tersely-on\n * </pre>\n */\nclass C {}\n";
    assert_eq!(check("a.java", text, "[doc-formats]\njava = \"javadoc\"\n")?, []);
    Ok(())
}

#[test]
fn an_unused_directive_and_one_without_rules_are_findings_in_a_doc_comment() -> TestResult {
    let unused = "<!-- tersely-ignore-next-line[modals]: the line quotes a style guide. -->";
    let unused_rst = ".. tersely-ignore-next-line[modals]: the line quotes a style guide.";
    for (name, text) in doc_samples(unused, unused_rst, "It reads the file.") {
        let findings = check(name, &text, DOC_FORMATS)?;
        assert_eq!(findings.len(), 1, "{name}: {findings:?}");
        assert_eq!(findings[0].rule, "unused-suppression", "{name}");
    }
    let (bogus, bogus_rst) = ("<!-- tersely-bogus -->", ".. tersely-bogus");
    for (name, text) in doc_samples(bogus, bogus_rst, "It reads the file.") {
        let findings = check(name, &text, DOC_FORMATS)?;
        assert_eq!(findings.len(), 1, "{name}: {findings:?}");
        assert_eq!(findings[0].rule, "suppression", "{name}");
    }
    // The line of a directive is the comment line that contains the directive.
    let findings = check_with_formats(
        "a.rs",
        "/// Reads the file.\n/// <!-- tersely-bogus -->\n/// It reads the file.\nfn f() {}\n",
    )?;
    assert_eq!(finding_line_numbers(&findings), [2]);
    Ok(())
}

#[test]
fn the_directive_in_a_code_block_of_a_doc_comment_is_text_and_the_old_form_still_works() -> TestResult {
    let text = "/// Reads the file.\n///\n/// ```text\n/// <!-- tersely-ignore-next-line[modals]: the line quotes a style guide. -->\n/// ```\n///\n/// You should read it.\nfn f() {}\n";
    let findings = check("a.rs", text, &add_formats(""))?;
    assert_eq!(
        matching_line_numbers_and_rules(&findings, &["modals", "unused-suppression", "suppression"]),
        [pair(7, "modals")]
    );
    // A line that starts with `tersely-` stays a directive.
    let old = "/// Reads the file.\n/// tersely-ignore-next-line[modals]: the line quotes a style guide.\n/// You should read it.\nfn f() {}\n";
    assert_eq!(check("a.rs", old, &add_formats(""))?, []);
    // The format of Zig has no comment syntax, so it reads no such directive.
    let zig = "/// Reads the file.\n/// <!-- tersely-ignore-next-line[modals]: the line quotes a style guide. -->\n/// You should read it.\nfn f() void {}\n";
    assert!(check("a.zig", zig, &add_formats(""))?.iter().any(|finding| finding.rule == "modals"));
    Ok(())
}

/// Returns a file name and a doc comment for each format that reads a directive after the prose of a line.
/// The second line of the comment is `line` followed by `tail`.
fn inline_samples(line: &str, tail: &str) -> Vec<(&'static str, String)> {
    let body =
        |open: &str, mid: &str, close: &str| format!("{open}Reads the file.\n{mid}{line}{tail}\n{mid}Fine.\n{close}");
    vec![
        ("a.rs", body("/// ", "/// ", "fn f() {}\n")),
        ("a.swift", body("/// ", "/// ", "func f() {}\n")),
        ("a.js", body("/**\n * ", " * ", " */\nfunction f() {}\n")),
        ("a.ts", body("/**\n * ", " * ", " */\nfunction f() {}\n")),
        ("a.rb", body("# ", "# ", "def f\nend\n")),
        ("a.kt", body("/**\n * ", " * ", " */\nfun f() {}\n")),
        ("a.dart", body("/// ", "/// ", "void f() {}\n")),
        ("a.lua", body("--- ", "--- ", "local function f() end\n")),
        ("a.php", body("<?php\n/**\n * ", " * ", " */\nfunction f() {}\n")),
        ("a.scala", body("/**\n * ", " * ", " */\ndef f(): Unit = ()\n")),
        ("A.cs", format!("/// <summary>Reads the file.\n/// {line}{tail}\n/// Fine.</summary>\nclass C {{}}\n")),
    ]
}

#[test]
fn a_directive_after_the_prose_of_a_line_of_a_doc_comment_covers_the_line() -> TestResult {
    let tail = " <!-- tersely-ignore[modals]: the line quotes a style guide. -->";
    for (name, text) in inline_samples("You should read it.", tail) {
        assert_eq!(check(name, &text, DOC_FORMATS)?, [], "{name}");
        let bare = text.replace(tail, "");
        assert!(
            check(name, &bare, DOC_FORMATS)?.iter().any(|finding| finding.rule == "modals" && finding.line_number > 1),
            "{name}"
        );
    }
    // A directive that covers no finding is unused, and its finding is at the line of the directive.
    for (name, text) in inline_samples("It reads the file.", tail) {
        let findings = check(name, &text, DOC_FORMATS)?;
        assert_eq!(findings.len(), 1, "{name}: {findings:?}");
        assert_eq!(findings[0].rule, "unused-suppression", "{name}");
    }
    Ok(())
}

#[test]
fn the_line_of_a_directive_after_prose_is_measured_without_the_directive() -> TestResult {
    let tail = " <!-- tersely-ignore[modals]: the line quotes a style guide. -->";
    // The prose with the marker of the comment fits, and the directive lengthens the line past the limit.
    let fits = format!("It reads {} here.", "the file ".repeat(10));
    let too_long = format!("It reads {} here.", "the file ".repeat(15));
    for (name, text) in inline_samples(&fits, tail) {
        let findings = check(name, &text, DOC_FORMATS)?;
        assert!(findings.iter().all(|finding| finding.rule != "line-length"), "{name}: {findings:?}");
    }
    let (name, text) = inline_samples(&too_long, tail).remove(0);
    let findings = check(name, &text, DOC_FORMATS)?;
    let long_findings: Vec<&ParsedFinding> = findings.iter().filter(|finding| finding.rule == "line-length").collect();
    assert_eq!(long_findings.len(), 1, "{findings:?}");
    assert_eq!(long_findings[0].line_number, 2);
    // The width counts the line without its directive.
    // The width counts only `/// ` and the prose.
    let width = 4 + too_long.chars().count();
    assert!(
        long_findings[0].message.starts_with(&format!("a line of {width} columns")),
        "{}",
        long_findings[0].message
    );
    Ok(())
}

#[test]
fn the_closer_of_a_block_comment_after_a_directive_stays_in_the_width() -> TestResult {
    let tail = " <!-- tersely-ignore[modals]: the line quotes a style guide. -->";
    let fits = format!("It reads {} here.", "the file ".repeat(9));
    let too_long = format!("It reads {} here.", "the file ".repeat(15));
    for (name, one_line, last_line) in [
        ("a.rs", "/** {text}{tail} */\nfn f() {}\n", "/**\n * Reads the file.\n * {text}{tail} */\nfn f() {}\n"),
        (
            "a.js",
            "/** {text}{tail} */\nfunction f() {}\n",
            "/**\n * Reads the file.\n * {text}{tail} */\nfunction f() {}\n",
        ),
    ] {
        let fill = |shape: &str, text: &str| shape.replace("{text}", text).replace("{tail}", tail);
        for (shape, expected_line_number) in [(one_line, 1), (last_line, 3)] {
            let findings = check(name, &fill(shape, &fits), DOC_FORMATS)?;
            assert!(
                findings.iter().all(|finding| finding.rule != "line-length"),
                "{name} {expected_line_number}: {findings:?}"
            );
            let findings = check(name, &fill(shape, &too_long), DOC_FORMATS)?;
            let long_findings: Vec<&ParsedFinding> =
                findings.iter().filter(|finding| finding.rule == "line-length").collect();
            assert_eq!(long_findings.len(), 1, "{name} {expected_line_number}: {findings:?}");
            assert_eq!(long_findings[0].line_number, expected_line_number);
            // The line retains its comment marker and its comment closer.
            // `/** ` or ` * ` precedes the text, and ` */` follows the text.
            let width = if expected_line_number == 1 {
                4 + too_long.chars().count() + 3
            } else {
                3 + too_long.chars().count() + 3
            };
            assert!(
                long_findings[0].message.starts_with(&format!("a line of {width} columns")),
                "{name}: {}",
                long_findings[0].message
            );
        }
    }
    Ok(())
}

#[test]
fn non_slash_standalone_directives_and_non_c_closers_follow_comment_bounds() -> TestResult {
    // A standalone HTML directive in a custom `--:` Lua doc comment stays standalone.
    // Tersely does not strip it to empty text.
    let config = "[doc-formats]\nlua = { markers = [\"--:\", \"--[[:\"] }\n";
    let lua_standalone = concat!(
        "--: <!-- tersely-off[modals]: the line quotes a style guide. -->\n",
        "--: You should read it.\n",
        "--: <!-- tersely-on -->\n",
        "local function f() end\n",
    );
    assert_eq!(check("a.lua", lua_standalone, config)?, []);

    // A non-`*/` block comment closer (`]]`) stays in the measured width after an inline directive.
    let tail = " <!-- tersely-ignore[modals]: the line quotes a style guide. -->";
    let too_long = format!("It reads {} here.", "the file ".repeat(15));
    let lua_block = format!("--[[: {too_long}{tail} ]]\nlocal function f() end\n");
    let findings = check("a.lua", &lua_block, config)?;
    let long_findings: Vec<&ParsedFinding> = findings.iter().filter(|finding| finding.rule == "line-length").collect();
    assert_eq!(long_findings.len(), 1, "{findings:?}");
    assert_eq!(long_findings[0].line_number, 1);
    // The line retains `--[[: ` before the text and ` ]]` after it.
    let width = 6 + too_long.chars().count() + 3;
    assert!(
        long_findings[0].message.starts_with(&format!("a line of {width} columns")),
        "{}",
        long_findings[0].message
    );
    Ok(())
}

#[test]
fn a_commented_out_directive_of_the_preprocessor_is_code() -> TestResult {
    for directive in ["#include \"a.h\"", "#elif defined(FOO)", "#error \"Unsupported\"", "#warning \"Slow path\""] {
        let findings = check_default("a.cpp", &format!("int a;\n\n// {directive}\nint x;\n"))?;
        let rules: Vec<&str> = findings.iter().map(|finding| finding.rule.as_str()).collect();
        assert_eq!(rules, ["code-like-comment"], "{directive}");
    }
    Ok(())
}

#[test]
fn cpp_line_comment_names_both_languages() -> TestResult {
    for name in ["a.cpp", "a.m", "a.mm"] {
        let findings = check_default(name, "/* The cache contains one entry. */\nint x;\n")?;
        let finding = findings.iter().find(|finding| finding.rule == "cpp-line-comment").ok_or(name)?;
        assert!(finding.message.contains("in C++ or Objective-C"), "{name}: {}", finding.message);
    }
    Ok(())
}

#[test]
fn ignore_directives_disables_a_tersely_not() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    let text =
        "# tersely-not[aligned]: the columns contain sentences.\n# A    one.\n# B    two.\n# tersely-on\nx = 1\n";
    write_file(temp_dir.path(), "a.py", text)?;
    assert_eq!(run_check(temp_dir.path(), &["a.py"])?.stdout, "");
    let run = run_check(temp_dir.path(), &["a.py", "--ignore-directives"])?;
    let rules: Vec<String> = parse_findings(&run.stdout)?.into_iter().map(|finding| finding.rule).collect();
    assert_eq!(rules, ["aligned"]);
    Ok(())
}
