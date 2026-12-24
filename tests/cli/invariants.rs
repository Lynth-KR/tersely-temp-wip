// SPDX-License-Identifier: MIT
//! This file tests prose extraction invariants, per-rule positive and negative cases, and self-checks.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use crate::harness::{
    DOC_FORMATS, ParsedFinding, TestResult, ceiling_dir, git_init, parse_findings, parse_json, repository_root,
    run_check, run_check_outside_git, write_file, write_files,
};

const BAIT: &str = "colour; it should set up row_count";

const SENTENCE_RULES: &[&str] =
    &["sentence", "fragment", "sentence-length", "one-sentence-per-line", "ambiguous-sentence-boundary"];

/// A `None` `allowed_rules` skips non-prose checking for that line.
struct ExpectedLine {
    text: String,
    allowed_rules: Option<&'static [&'static str]>,
}

struct CaseExpectation {
    file_name: String,
    rule: String,
    expects_finding: bool,
    case_index: usize,
    text: String,
}

fn check_suggestions(files: &[(&str, &str)]) -> TestResult<Vec<ParsedFinding>> {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_files(temp_dir.path(), files)?;
    write_file(temp_dir.path(), ".tersely.toml", &DOC_FORMATS)?;
    let mut args = vec!["--min-severity", "suggestion"];
    for (name, _) in files {
        args.push(name);
    }
    let run = run_check(temp_dir.path(), &args)?;
    assert!(run.code == 0 || run.code == 1, "{}", run.stderr);
    parse_findings(&run.stdout)
}

#[test]
fn no_rule_reads_non_prose_text() -> TestResult {
    let expected_line =
        |text: String, allowed_rules: Option<&'static [&'static str]>| ExpectedLine { text, allowed_rules };
    let cpp_rows = vec![
        expected_line("int x = 1;".to_string(), None),
        expected_line(format!("// vim: set ts=4 {BAIT}"), Some(&[])),
        expected_line(format!("// cspell:ignore {BAIT}"), Some(&[])),
        expected_line("int y = 1;  // NOLINT(colour-should)".to_string(), Some(&["exception-reason"])),
        expected_line("namespace colour_should {".to_string(), None),
        expected_line("}  // namespace colour_should".to_string(), Some(&[])),
        expected_line("#if defined(COLOUR_SHOULD_H)".to_string(), None),
        expected_line("#endif  // COLOUR_SHOULD_H".to_string(), Some(&[])),
        expected_line("int z = call(/*colour_should=*/1);".to_string(), Some(&[])),
        expected_line("/* row_count should */ call();".to_string(), Some(&[])),
        expected_line(format!("// ===== {BAIT} ====="), Some(&["banner"])),
        // A line that looks like code is not prose, and `code-like-comment` alone reads it.
        expected_line("// int w = colour_should(row_count);".to_string(), Some(&["code-like-comment"])),
        expected_line("/// Reads the rows.".to_string(), None),
        expected_line("///".to_string(), None),
        expected_line("/// @ingroup colour_should".to_string(), Some(&[])),
        expected_line("/// @param row_count The number of rows.".to_string(), Some(&[])),
        expected_line("///".to_string(), None),
        expected_line("/// ```".to_string(), None),
        expected_line(format!("/// {BAIT} é"), Some(&[])),
        expected_line("/// ```".to_string(), None),
        expected_line("int g = 1;".to_string(), None),
        expected_line("// Call it like this:".to_string(), None),
        expected_line(format!("//     $ {BAIT}(x) é"), Some(&[])),
        expected_line("int h = 1;".to_string(), None),
        expected_line("// The checks that are off:".to_string(), None),
        expected_line(format!("//   modernize-colour   {BAIT}"), Some(&["aligned"])),
        expected_line(format!("//   misc-should        {BAIT}"), Some(&[])),
        expected_line("int i = 1;".to_string(), None),
    ];
    let go_rows = vec![
        expected_line("package a".to_string(), None),
        expected_line(format!("//go:generate {BAIT}"), Some(&[])),
        expected_line("var x = 1".to_string(), None),
    ];
    let py_rows = vec![
        expected_line("x = 1  # type: ignore[colour]".to_string(), Some(&["exception-reason"])),
        expected_line("# fmt: on".to_string(), Some(&[])),
    ];

    let join_lines = |rows: &[ExpectedLine]| -> String {
        format!("{}\n", rows.iter().map(|row| row.text.as_str()).collect::<Vec<_>>().join("\n"))
    };
    let cpp_text = join_lines(&cpp_rows);
    let go_text = join_lines(&go_rows);
    let py_text = join_lines(&py_rows);
    let findings = check_suggestions(&[("a.cpp", &cpp_text), ("a.go", &go_text), ("a.py", &py_text)])?;

    for (name, rows) in [("a.cpp", &cpp_rows), ("a.go", &go_rows), ("a.py", &py_rows)] {
        for (index, row) in rows.iter().enumerate() {
            let Some(allowed) = row.allowed_rules else { continue };
            let line_number = index + 1;
            let allowed_set: BTreeSet<&str> = allowed.iter().copied().collect();
            let rules_here: BTreeSet<&str> = findings
                .iter()
                .filter(|finding| finding.path == name && finding.line_number == line_number)
                .map(|finding| finding.rule.as_str())
                .collect();
            assert!(
                rules_here.is_subset(&allowed_set),
                "{name}:{line_number} ({}): {rules_here:?} vs {allowed_set:?}",
                row.text
            );
        }
    }
    Ok(())
}

#[test]
fn code_is_no_prose_unless_a_not_directive_says_so() -> TestResult {
    let code = "# total = compute(items)\n# if total > limit:\n#     raise ValueError(total)\n";
    let text = format!(
        "x = 1\n{code}y = 2\n# tersely-not[code-like-comment]: the sample shows a rule of prose on code.\n{code}# tersely-on\n"
    );
    let findings = check_suggestions(&[("a.py", &text)])?;
    let rules_in = |line_numbers: std::ops::RangeInclusive<usize>| -> BTreeSet<&str> {
        findings
            .iter()
            .filter(|finding| line_numbers.contains(&finding.line_number))
            .map(|finding| finding.rule.as_str())
            .collect()
    };
    assert_eq!(rules_in(2..=4), BTreeSet::from(["code-like-comment"]), "{findings:?}");
    let active_rules = rules_in(7..=9);
    assert!(!active_rules.contains("code-like-comment") && active_rules.contains("sentence"), "{findings:?}");
    Ok(())
}

#[test]
fn table_and_heading_receive_no_sentence_rules() -> TestResult {
    let cpp = concat!(
        "int x = 1;\n/// # Usage: rows\n///\n/// Reads the rows.\n///\n/// # Colour of rows\n///\n",
        "/// | Name | Use |\n/// |---|---|\n/// | colour | should |\nint y;\n",
    );
    let md = "# Usage: rows\n\nReads the rows.\n\n# Colour of rows\n\n| Name | Use |\n|---|---|\n| colour | should |\n";
    let sentence_set: BTreeSet<&str> = SENTENCE_RULES.iter().copied().collect();
    for (name, text) in [("a.cpp", cpp), ("a.md", md)] {
        let findings = check_suggestions(&[(name, text)])?;
        let rules: BTreeSet<&str> = findings.iter().map(|finding| finding.rule.as_str()).collect();
        assert!(rules.is_disjoint(&sentence_set), "{name}: {rules:?}");
        assert!(rules.contains("british"), "{name}: {rules:?}");
    }
    Ok(())
}

#[test]
fn a_line_ends_at_a_line_feed_so_a_lone_carriage_return_preserves_the_line_numbers() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_file(temp_dir.path(), "a.cpp", "int a;\rint b;\r\n// The cache holds one entry. It works.\n")?;
    let run = run_check(temp_dir.path(), &["a.cpp"])?;
    let reported: Vec<(usize, String)> =
        parse_findings(&run.stdout)?.into_iter().map(|finding| (finding.line_number, finding.rule)).collect();
    assert_eq!(reported, [(2, "one-sentence-per-line".to_string())], "{}", run.stdout);
    Ok(())
}

#[test]
fn a_lone_carriage_return_preserves_the_line_numbers_of_markdown_and_of_prose_findings() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_file(temp_dir.path(), "a.md", "First\rsecond.\n\nIt runs fast and/or slow.\n")?;
    let run = run_check(temp_dir.path(), &["a.md"])?;
    let reported: Vec<(usize, usize, String)> = parse_findings(&run.stdout)?
        .into_iter()
        .map(|finding| (finding.line_number, finding.column, finding.rule))
        .collect();
    assert_eq!(reported, [(3, 14, "ambiguity".to_string())], "{}", run.stdout);
    Ok(())
}

fn check_cases_json(cases_relative_path: &str) -> TestResult {
    let raw = fs::read_to_string(repository_root().join(cases_relative_path))?;
    let cases_by_rule: BTreeMap<String, BTreeMap<String, Vec<String>>> = serde_json::from_str(&raw)?;
    check_cases(&cases_by_rule)
}

/// Checks that each positive case receives a finding of its rule, and each negative case none.
fn check_cases(cases_by_rule: &BTreeMap<String, BTreeMap<String, Vec<String>>>) -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    let mut case_expectations = Vec::new();
    let mut file_id = 0usize;
    for (rule, groups) in cases_by_rule {
        let active_rule = if rule == "passive-get" { "passive-voice" } else { rule.as_str() };
        for kind in ["positive", "negative"] {
            let expects_finding = kind == "positive";
            for (case_index, text) in groups[kind].iter().enumerate() {
                let file_name = format!("{file_id:04}.md");
                file_id += 1;
                write_file(temp_dir.path(), &file_name, &format!("{text}\n"))?;
                case_expectations.push(CaseExpectation {
                    file_name,
                    rule: active_rule.to_string(),
                    expects_finding,
                    case_index,
                    text: text.clone(),
                });
            }
        }
    }

    let ceiling = ceiling_dir(temp_dir.path())?;
    let run = run_check_outside_git(
        temp_dir.path(),
        &ceiling,
        &["--isolated", "--format", "json", "--min-severity", "suggestion", "."],
    )?;
    assert!(run.code == 0 || run.code == 1, "{}", run.stderr);
    let mut rules_by_file: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let json_array = parse_json(&run.stdout)?;
    for entry in json_array.as_array().ok_or("expected JSON array")? {
        let path = entry["path"].as_str().ok_or("missing path")?.to_string();
        let rule = entry["rule"].as_str().ok_or("missing rule")?.to_string();
        rules_by_file.entry(path).or_default().insert(rule);
    }

    for case in case_expectations {
        let has_finding = rules_by_file.get(&case.file_name).is_some_and(|set| set.contains(&case.rule));
        assert_eq!(
            has_finding,
            case.expects_finding,
            "{} #{} ({}) failed for {:?}: {:?}",
            case.rule,
            case.case_index,
            case.file_name,
            case.text,
            rules_by_file.get(&case.file_name)
        );
    }
    Ok(())
}

#[test]
fn all_word_rule_cases_match_positive_and_negative_expectations() -> TestResult {
    check_cases_json("tests/word_cases.json")
}

#[test]
fn repository_self_check_passes_with_zero_warnings() -> TestResult {
    let root = repository_root();
    let run = run_check(&root, &["--max-warnings", "0"])?;
    assert_eq!((run.code, run.stdout.as_str(), run.stderr.as_str()), (0, "", ""));
    Ok(())
}
