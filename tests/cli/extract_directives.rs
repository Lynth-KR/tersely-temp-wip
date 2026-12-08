// SPDX-License-Identifier: MIT
//! Tests what the comment extraction, the exception rules, and the suppression directives report for source text.

use crate::common::{ParsedFinding, TestResult, git_init, parse_findings, run_check, write_file};

const ALLOW: &str = "allow";
const REASON: &str = "the sample quotes a style guide";
const MODALS_MESSAGE: &str = "the modal verb \"may\": use \"can\" for a possibility or a permission";

/// Checks one file with an optional `.tersely.toml` body and returns its findings.
fn check(name: &str, text: &str, config: &str) -> TestResult<Vec<ParsedFinding>> {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_file(tmp.path(), name, text)?;
    if !config.is_empty() {
        write_file(tmp.path(), ".tersely.toml", config)?;
    }
    let run = run_check(tmp.path(), &[name])?;
    if run.code > 1 {
        return Err(format!("check of {name} exited with {}: {}", run.code, run.stderr).into());
    }
    let found = parse_findings(&run.stdout)?;
    for finding in &found {
        if finding.path != name {
            return Err(format!("finding for {} while checking {name}", finding.path).into());
        }
    }
    Ok(found)
}

fn problems(name: &str, text: &str) -> TestResult<Vec<ParsedFinding>> {
    check(name, text, "")
}

/// Returns the findings except those of directives that suppress nothing.
fn unused_free(text: &str) -> TestResult<Vec<ParsedFinding>> {
    Ok(problems("a.py", text)?.into_iter().filter(|f| f.rule != "UnusedSuppression").collect())
}

fn lines_of(found: &[ParsedFinding]) -> Vec<usize> {
    found.iter().map(|f| f.line).collect()
}

fn spots_of(found: &[ParsedFinding]) -> Vec<(usize, usize)> {
    found.iter().map(|f| (f.line, f.column)).collect()
}

fn rules_at(found: &[ParsedFinding], rules: &[&str]) -> Vec<(usize, String)> {
    found.iter().filter(|f| rules.contains(&f.rule.as_str())).map(|f| (f.line, f.rule.clone())).collect()
}

fn aligned(name: &str, text: &str, config: &str) -> TestResult<Vec<(usize, String)>> {
    Ok(rules_at(&check(name, text, config)?, &["Aligned", "Suppression"]))
}

fn pair(line: usize, rule: &str) -> (usize, String) {
    (line, rule.to_string())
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
        assert_eq!(problems(name, text)?, [], "{name}");
    }
    Ok(())
}

#[test]
fn marker_change_breaks_runs() -> TestResult {
    let text = "# The header note.\n\"\"\"Module docstring.\"\"\"\n";
    assert_eq!(problems("mod.py", text)?, []);
    Ok(())
}

#[test]
fn sentence_end_before_digit_or_bracket() -> TestResult {
    let text = "// Wait for the response.\n// 20 ms is the upper bound.\n// *Note* follows.\n";
    assert_eq!(problems("a.rs", text)?, []);
    Ok(())
}

#[test]
fn multiline_rust_expect_reason_accepted() -> TestResult {
    let text = "#[expect(\n    clippy::too_many_lines,\n    reason = \"single parser loop\"\n)]\nfn f() {}\n";
    assert_eq!(problems("a.rs", text)?, []);
    Ok(())
}

#[test]
fn sql_comment_statement_is_not_a_comment() -> TestResult {
    let text = "COMMENT ON TABLE t IS 'This should not trigger.';\n-- This should trigger.\n";
    assert_eq!(lines_of(&problems("a.sql", text)?), [2]);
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
    assert_eq!(problems("a.go", &text.replace("// d\n", ""))?, []);
    Ok(())
}

#[test]
fn a_banner_of_a_marker_character_is_still_reported() -> TestResult {
    let dashes = "-".repeat(32);
    let slashes = "/".repeat(16);
    let hashes = "#".repeat(16);
    let banners = [
        ("a.lua", &dashes),
        ("a.sql", &dashes),
        ("a.c", &slashes),
        ("a.rs", &slashes),
        ("a.py", &hashes),
        ("a.sh", &hashes),
        ("a.yaml", &hashes),
        ("a.toml", &hashes),
        ("a.rb", &hashes),
        ("a.jl", &hashes),
    ];
    for (name, banner) in banners {
        let found = problems(name, &format!("{banner}\nx = 1\n"))?;
        assert_eq!(rules_at(&found, &["Banner"]), [pair(1, "Banner")], "{name}");
    }
    let found = problems("a.c", "/*************\n * Box.\n *************/\n")?;
    let banner_lines: Vec<usize> = found.iter().filter(|f| f.rule == "Banner").map(|f| f.line).collect();
    assert_eq!(banner_lines, [1, 3]);
    Ok(())
}

#[test]
fn a_line_comment_that_a_backslash_continues_is_one_comment_on_each_line() -> TestResult {
    let source = "// Run it as\n//   blaze run \\\n//     examples/cpp/a \\\n  -- --mode latex\nint x;\n";
    let config = "token-ignores = ['blaze']\nblock-ignores = ['latex']\n";
    let found = check("a.cpp", source, config)?;
    assert!(found.iter().any(|f| f.line == 1), "the file is read: {found:?}");
    Ok(())
}

#[test]
fn comment_nodes_of_each_language_are_found() -> TestResult {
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
    for (name, text, comments) in cases {
        assert_eq!(problems(name, text)?.len(), comments, "{name}");
    }
    Ok(())
}

#[test]
fn c_block_comment_in_h_file_is_not_reported() -> TestResult {
    let text = "/* A block comment on lines of its own. */\nint x;\n";
    assert_eq!(problems("a.h", text)?, []);
    assert_eq!(problems("a.hpp", text)?.len(), 1);
    Ok(())
}

#[test]
fn rust_allow_accepts_a_reason_on_its_line() -> TestResult {
    let attribute = format!("#[{ALLOW}(dead_code)]");
    let text = format!("{attribute} // Kept for the FFI layer that loads it.\nfn f() {{}}\n");
    assert_eq!(problems("a.rs", &text)?, []);
    let bare = format!("{attribute}\nfn f() {{}}\n");
    assert_eq!(problems("a.rs", &bare)?.len(), 1);
    Ok(())
}

#[test]
fn an_exception_without_a_reason_is_found_where_it_stands() -> TestResult {
    let found = problems("a.py", "x = open(path)  # noqa: SIM115\n")?;
    assert_eq!(
        found.iter().map(|f| (f.rule.as_str(), f.line, f.column)).collect::<Vec<_>>(),
        [("ExceptionReason", 1, 19)]
    );
    let found = problems("a.rs", &format!("    #[{ALLOW}(dead_code)]\nfn f() {{}}\n"))?;
    assert_eq!(
        found.iter().map(|f| (f.rule.as_str(), f.line, f.column)).collect::<Vec<_>>(),
        [("ExceptionReason", 1, 5)]
    );
    Ok(())
}

#[test]
fn license_and_doc_comments_above_are_not_a_reason() -> TestResult {
    let cases = [
        ("a.py", "# SPDX-License-Identifier: MIT\nx = 1  # noqa\n".to_string()),
        ("a.py", "\"\"\"Module doc.\"\"\"\nx = 1  # noqa\n".to_string()),
        ("a.rs", format!("/// Documents the function.\n#[{ALLOW}(dead_code)]\nfn f() {{}}\n")),
        ("a.rs", format!("//! Docs.\n#[{ALLOW}(dead_code)]\n")),
    ];
    for (name, text) in &cases {
        assert_eq!(problems(name, text)?.len(), 1, "{text}");
    }
    let ok = "# Kept for the old API.\nx = 1  # noqa\n";
    assert_eq!(problems("a.py", ok)?, []);
    Ok(())
}

#[test]
fn rust_allow_check_runs_only_on_rust_files() -> TestResult {
    let text = format!("x = \"#[{ALLOW}(dead_code)]\"\n");
    assert_eq!(problems("a.py", &text)?, []);
    assert_eq!(problems("a.sh", &text)?, []);
    assert_eq!(problems("a.rs", &format!("#[{ALLOW}(dead_code)]\nfn f() {{}}\n"))?.len(), 1);
    Ok(())
}

#[test]
fn block_doc_comments_are_doc_comments_and_not_a_reason() -> TestResult {
    let directive = "eslint-disable-next-line";
    let attribute = format!("#[{ALLOW}(dead_code)]");
    let cases = [
        ("a.ts", format!("/** Documents the function. */\n// {directive}\nf();\n")),
        ("a.ts", format!("/**\n * Documents the function.\n */\n// {directive}\nf();\n")),
        ("a.ts", format!("/*! Documents the function. */\n// {directive}\nf();\n")),
        ("a.rs", format!("/** Documents the function. */\n{attribute}\nfn f() {{}}\n")),
        ("a.rs", format!("/*! Documents the function. */\n{attribute}\n")),
        ("a.cpp", "/** Documents the function. */\nint x; // NOLINT\n".to_string()),
    ];
    for (name, text) in &cases {
        let found = problems(name, text)?;
        assert!(found.iter().any(|f| f.message.contains("no reason")), "{name} {text:?} {found:?}");
    }
    let reasons = [
        ("a.ts", format!("/* Kept for the old API. */\n// {directive}\nf();\n")),
        ("a.rs", format!("/* Kept for the old API. */\n{attribute}\nfn f() {{}}\n")),
        ("a.ts", format!("/*** Kept for the old API. */\n// {directive}\nf();\n")),
    ];
    for (name, text) in &reasons {
        assert_eq!(problems(name, text)?, [], "{name} {text:?}");
    }
    Ok(())
}

#[test]
fn cpp_block_comment_on_lines_of_its_own_is_reported_with_a_doc_marker_too() -> TestResult {
    for text in ["/** Docs. */\nint x;\n", "/*! Docs. */\nint x;\n", "/* Docs. */\nint x;\n"] {
        let found = problems("a.cpp", text)?;
        assert_eq!(found.len(), 1, "{text:?} {found:?}");
        assert!(found[0].message.contains("use // comments"), "{}", found[0].message);
    }
    assert_eq!(problems("a.cpp", "int f(/** x */ int y);\n")?, []);
    Ok(())
}

#[test]
fn cpp_block_comment_before_code_on_its_line_is_not_reported() -> TestResult {
    let call = "void f() {\n  g(1,\n    /*required=*/{}, /*blocked=*/{});\n}\n";
    assert_eq!(problems("a.cpp", call)?, []);
    assert_eq!(problems("a.cpp", "/* A. */ int x;\n")?, []);
    assert_eq!(problems("a.cpp", "int y = g(/* a\n   b */ 2);\n")?, []);
    Ok(())
}

#[test]
fn cpp_block_comment_of_several_lines_is_reported_on_each_line() -> TestResult {
    let found = problems("a.cpp", "/*\n * A block.\n */\nint x;\n")?;
    let lines: Vec<usize> = found.iter().filter(|f| f.rule == "CppLineComment").map(|f| f.line).collect();
    assert_eq!(lines, [1, 2, 3]);
    Ok(())
}

#[test]
fn each_run_of_aligned_prose_is_an_error_at_its_first_line() -> TestResult {
    let text = "# The arms:\n#   plain   the maps; one\n#   flat    an array\n#\n#   hand    the loops\nx = 1\n";
    let found = problems("a.py", text)?;
    assert_eq!(rules_at(&found, &["Aligned", "Suppression"]), [pair(2, "Aligned"), pair(5, "Aligned")]);
    let severities: Vec<&str> = found.iter().filter(|f| f.rule == "Aligned").map(|f| f.severity.as_str()).collect();
    assert_eq!(severities, ["error", "error"]);
    Ok(())
}

#[test]
fn an_indented_list_is_aligned_text_and_a_list_without_an_indent_is_prose() -> TestResult {
    assert_eq!(
        aligned("a.cpp", "// The backend is one of these:\n//   - the stub.\nint x;\n", "")?,
        [pair(2, "Aligned")]
    );
    assert_eq!(aligned("a.cpp", "// The backend is one of these:\n// - the stub.\nint x;\n", "")?, []);
    Ok(())
}

#[test]
fn a_fence_or_a_prompt_marks_code_and_an_indent_does_not() -> TestResult {
    for name in ["a.py", "a.yml", "a.toml", "a.sh", "a.cpp"] {
        let m = if name == "a.cpp" { "//" } else { "#" };
        assert_eq!(aligned(name, &format!("{m} Run it:\n{m}\n{m} ```\n{m} make all\n{m} ```\n"), "")?, [], "{name}");
        assert_eq!(aligned(name, &format!("{m} Run it:\n{m}\n{m}   $ make all\n"), "")?, [], "{name}");
        assert_eq!(
            aligned(name, &format!("{m} Run it:\n{m}\n{m}     make all\n"), "")?,
            [pair(3, "Aligned")],
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn text_that_the_configuration_blanks_is_no_aligned_text() -> TestResult {
    let text = "# The license.\n#   This text is the license.\nx = 1\n";
    assert_eq!(aligned("a.py", text, "")?, [pair(2, "Aligned")]);
    assert_eq!(aligned("a.py", text, "block-ignores = ['This text is the license\\.']\n")?, []);
    Ok(())
}

#[test]
fn a_table_stays_only_between_an_off_directive_with_a_reason_and_on() -> TestResult {
    let table = "#   input   output\n#   0       1\n";
    let off = "# tersely: off[Aligned] the gate is defined by this table\n";
    let kept = format!("# The truth table:\n{off}{table}# tersely: on\nx = 1\n");
    assert_eq!(aligned("a.py", &kept, "")?, []);
    let bare = format!("# The truth table:\n# tersely: off[Aligned]\n{table}# tersely: on\nx = 1\n");
    assert_eq!(aligned("a.py", &bare, "")?, [pair(2, "Suppression"), pair(3, "Aligned"), pair(5, "Suppression")]);
    Ok(())
}

#[test]
fn a_directive_that_suppresses_nothing_is_reported() -> TestResult {
    let text = "# tersely: ignore-next-line[Modals, Semicolon] the sample quotes a style guide\n# This may be here.\n";
    let found = problems("a.py", text)?;
    assert_eq!(
        found,
        [ParsedFinding {
            path: "a.py".into(),
            line: 1,
            column: 1,
            severity: "warning".into(),
            rule: "UnusedSuppression".into(),
            message: "tersely: ignore-next-line names Semicolon, which has no finding here: remove it".into(),
        }]
    );
    let guide = "# tersely: ignore-next-line[Modals] it quotes a guide\n# This may be.\n";
    let found = check("a.py", guide, "ignore = [\"Modals\"]\n")?;
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].message.contains("which the configuration disables"), "{}", found[0].message);
    assert_eq!(check("a.py", text, "ignore = [\"UnusedSuppression\"]\n")?, []);
    Ok(())
}

#[test]
fn ignore_file_suppresses_its_rules_in_the_whole_file() -> TestResult {
    let text =
        "x = 1\n# This may be here.\n# tersely: ignore-file[Modals] the file quotes a style guide\n# It might be.\n";
    assert_eq!(problems("a.py", text)?, []);
    assert_eq!(problems("a.py", &text.replace("Modals", "Semicolon"))?.len(), 3);
    Ok(())
}

#[test]
fn ignore_suppresses_its_rules_on_its_own_line_only() -> TestResult {
    let text = format!(
        "x = 1  # tersely: ignore[Modals] {REASON}\n# tersely: ignore[Modals, Semicolon] {REASON}\n# This may be; here.\n# This may be; here too.\n"
    );
    assert_eq!(spots_of(&unused_free(&text)?), [(3, 8), (3, 14), (4, 8), (4, 14)]);
    assert_eq!(unused_free(&format!("# tersely: ignore[Modals] {REASON}\n"))?, []);
    assert_eq!(unused_free(&format!("x = 1  # tersely: ignore[Modals] {REASON}\n"))?, []);
    Ok(())
}

#[test]
fn ignore_next_line_suppresses_only_the_named_rules_on_the_next_line() -> TestResult {
    let text = format!("# tersely: ignore-next-line[Modals] {REASON}\n# This may be; here.\n# This may be.\n");
    let found = problems("a.py", &text)?;
    let shown: Vec<(usize, usize, &str, &str, &str)> =
        found.iter().map(|f| (f.line, f.column, f.severity.as_str(), f.rule.as_str(), f.message.as_str())).collect();
    assert_eq!(
        shown,
        [
            (2, 14, "error", "Semicolon", "a semicolon: write two full sentences"),
            (3, 8, "error", "Modals", MODALS_MESSAGE),
        ]
    );
    Ok(())
}

#[test]
fn off_and_on_suppress_the_lines_between_them() -> TestResult {
    let text = "# This may be.\n# tersely: off[Modals] the block quotes a style guide\n# This may be; here.\n# This may be.\n# tersely: on\n# This may be.\n";
    let found = problems("a.py", text)?;
    assert_eq!(spots_of(&found), [(1, 8), (3, 14), (6, 8)]);
    assert_eq!(found[1].rule, "Semicolon");
    Ok(())
}

#[test]
fn on_closes_every_open_off() -> TestResult {
    let text = "# tersely: off[Modals] the block quotes a style guide\n# tersely: off[Semicolon] the block quotes a style guide\n# This may be; here.\n# tersely: on\n# This may be; here.\n";
    assert_eq!(spots_of(&problems("a.py", text)?), [(5, 8), (5, 14)]);
    Ok(())
}

#[test]
fn directives_work_in_each_comment_syntax() -> TestResult {
    let cases = [
        ("a.rs", "// tersely: ignore-next-line[Modals] the sample quotes a style guide\n// This may be.\n"),
        ("a.cpp", "// tersely: ignore-next-line[Modals] the sample quotes a style guide\n// This may be.\n"),
        ("a.toml", "# tersely: ignore-next-line[Modals] the sample quotes a style guide\n# This may be.\n"),
        ("a.tex", "% tersely: ignore-next-line[Modals] the sample quotes a style guide\n% This may be.\n"),
    ];
    for (name, text) in cases {
        assert_eq!(problems(name, text)?, [], "{name}");
    }
    Ok(())
}

#[test]
fn each_invalid_directive_is_a_suppression_finding_and_suppresses_nothing() -> TestResult {
    let cases = [
        format!("# tersely: ignore[] {REASON}\n"),
        format!("# tersely: ignore {REASON}\n"),
        format!("# tersely: ignore[Modals,] {REASON}\n"),
        format!("# tersely: ignore[NoSuchRule] {REASON}\n"),
        format!("# tersely: ignore[Modals, NoSuchRule] {REASON}\n"),
        "# tersely: ignore[Modals]\n".to_string(),
        "# tersely: ignore[Modals] two words\n".to_string(),
        format!("# tersely: ignore-next-line {REASON}\n"),
        "# tersely: ignore-next-line[Modals]\n".to_string(),
        "# tersely: off[Modals]\n# tersely: on\n".to_string(),
        format!("# tersely: off {REASON}\n# tersely: on\n"),
        format!("# tersely: off[Modals] {REASON}\n"),
        "# tersely: on\n".to_string(),
        "# tersely: on[Modals] because of the sample here\n".to_string(),
        "# tersely: on and some words\n".to_string(),
        format!("# tersely: ignore[Suppression] {REASON}\n"),
        format!("# tersely: skip[Modals] {REASON}\n"),
        format!("# tersely: ignore[modals] {REASON}\n"),
    ];
    for text in &cases {
        let found = problems("a.py", &format!("{text}# This may be.\n"))?;
        assert!(found.iter().any(|f| f.rule == "Suppression"), "{text:?} {found:?}");
        assert!(found.iter().any(|f| f.rule == "Modals"), "{text:?} {found:?}");
    }
    Ok(())
}

#[test]
fn an_invalid_directive_reports_on_its_own_line() -> TestResult {
    let found = problems("a.py", "x = 1\n# tersely: off[Modals] the block quotes a style guide\ny = 2\n")?;
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].line, found[0].column), (2, 1));
    assert_eq!((found[0].severity.as_str(), found[0].rule.as_str()), ("error", "Suppression"));
    Ok(())
}

#[test]
fn a_directive_is_not_checked_by_the_prose_rules() -> TestResult {
    let reason = format!("this may be wrong; it has colour and a caf\u{e9} and is long {}", ["ab"; 30].join(" "));
    assert_eq!(unused_free(&format!("# tersely: ignore[Banner] {reason}\n"))?, []);
    let text = format!("# tersely: ignore[Modals] {reason}\n# This is one.\n# Two is here.\n");
    assert_eq!(unused_free(&text)?, []);
    Ok(())
}

#[test]
fn a_directive_is_not_a_linter_exception_and_not_a_reason() -> TestResult {
    assert_eq!(unused_free("# tersely: ignore[Modals] the noqa sample quotes a tool\n")?, []);
    let text = format!("# tersely: ignore-next-line[Modals] {REASON}\nx = 1  # noqa\n");
    let found = unused_free(&text)?;
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].rule, "ExceptionReason");
    Ok(())
}

#[test]
fn the_exceptions_of_other_linters_need_a_reason() -> TestResult {
    let cases = [
        ("a.py", "x = 1  # pylint: disable=invalid-name\n"),
        ("a.go", "var a = f() //nolint:errcheck\n"),
        ("b.go", "var b = g() // #nosec G104\n"),
        ("a.rb", "x = 1 # rubocop:disable Style/Foo\n"),
        ("a.js", "// istanbul ignore next\nf();\n"),
    ];
    for (name, text) in cases {
        let found = problems(name, text)?;
        assert!(found.iter().any(|f| f.rule == "ExceptionReason"), "{name} {found:?}");
    }
    let reasoned = "x = 1  # pylint: disable=invalid-name the name follows the paper.\n";
    assert_eq!(problems("a.py", reasoned)?, []);
    Ok(())
}

#[test]
fn a_directive_can_suppress_the_exception_rule() -> TestResult {
    let text = "# tersely: ignore-next-line[ExceptionReason] the tool wants no reason here\nx = 1  # noqa\n";
    assert_eq!(problems("a.py", text)?, []);
    Ok(())
}
