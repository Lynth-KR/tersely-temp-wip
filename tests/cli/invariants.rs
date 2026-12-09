// SPDX-License-Identifier: MIT
//! Tests prose extraction invariants, per-rule positive/negative cases, and self-checks.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use crate::common::{
    TestResult, ceiling_dir, git_init, parse_findings, parse_json, repo_root, run_check, run_check_outside_git,
    write_file, write_files,
};

const BAIT: &str = "colour; it should set up row_count";

const SENTENCE_RULES: &[&str] = &["Sentence", "Fragment", "SentenceLength", "OneSentencePerLine", "LineBreak"];

fn check_suggestions(files: &[(&str, &str)]) -> TestResult<Vec<crate::common::ParsedFinding>> {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_files(tmp.path(), files)?;
    let mut args = vec!["--min-severity", "suggestion"];
    for (name, _) in files {
        args.push(name);
    }
    let proc = run_check(tmp.path(), &args)?;
    assert!(proc.code == 0 || proc.code == 1, "{}", proc.stderr);
    parse_findings(&proc.stdout)
}

#[test]
fn no_rule_reads_non_prose_text() -> TestResult {
    let cpp_rows: Vec<(String, Option<&[&str]>)> = vec![
        ("int x = 1;".to_string(), None),
        (format!("// vim: set ts=4 {BAIT}"), Some(&[])),
        (format!("// cspell:ignore {BAIT}"), Some(&[])),
        ("int y = 1;  // NOLINT(colour-should)".to_string(), Some(&["ExceptionReason"])),
        ("namespace colour_should {".to_string(), None),
        ("}  // namespace colour_should".to_string(), Some(&[])),
        ("#if defined(COLOUR_SHOULD_H)".to_string(), None),
        ("#endif  // COLOUR_SHOULD_H".to_string(), Some(&[])),
        ("int z = call(/*colour_should=*/1);".to_string(), Some(&[])),
        ("/* row_count should */ call();".to_string(), Some(&[])),
        (format!("// ===== {BAIT} ====="), Some(&["Banner"])),
        ("// int w = colour_should(row_count);".to_string(), Some(&["CommentedOutCode"])),
        ("/// Reads the rows.".to_string(), None),
        ("///".to_string(), None),
        ("/// @ingroup colour_should".to_string(), Some(&[])),
        ("/// @param row_count The number of rows.".to_string(), Some(&[])),
        ("///".to_string(), None),
        ("/// ```".to_string(), None),
        (format!("/// {BAIT} é"), Some(&[])),
        ("/// ```".to_string(), None),
        ("int g = 1;".to_string(), None),
        ("// Call it like this:".to_string(), None),
        (format!("//     {BAIT}(x) é"), Some(&["Aligned"])),
        ("int h = 1;".to_string(), None),
        ("// The checks that are off:".to_string(), None),
        (format!("//   modernize-colour   {BAIT}"), Some(&["Aligned"])),
        (format!("//   misc-should        {BAIT}"), Some(&[])),
        ("int i = 1;".to_string(), None),
    ];
    let go_rows: Vec<(String, Option<&[&str]>)> = vec![
        ("package a".to_string(), None),
        (format!("//go:generate {BAIT}"), Some(&[])),
        ("var x = 1".to_string(), None),
    ];
    let py_rows: Vec<(String, Option<&[&str]>)> = vec![
        ("x = 1  # type: ignore[colour]".to_string(), Some(&["ExceptionReason"])),
        (format!("# fmt: on {BAIT}"), Some(&[])),
    ];

    let join_lines = |rows: &[(String, Option<&[&str]>)]| -> String {
        format!("{}\n", rows.iter().map(|(l, _)| l.as_str()).collect::<Vec<_>>().join("\n"))
    };
    let cpp_text = join_lines(&cpp_rows);
    let go_text = join_lines(&go_rows);
    let py_text = join_lines(&py_rows);
    let found = check_suggestions(&[("a.cpp", &cpp_text), ("a.go", &go_text), ("a.py", &py_text)])?;

    for (name, rows) in [("a.cpp", &cpp_rows), ("a.go", &go_rows), ("a.py", &py_rows)] {
        for (idx, (line, allowed_opt)) in rows.iter().enumerate() {
            let Some(allowed) = allowed_opt else { continue };
            let line_no = idx + 1;
            let allowed_set: BTreeSet<&str> = allowed.iter().copied().collect();
            let rules_here: BTreeSet<&str> =
                found.iter().filter(|f| f.path == name && f.line == line_no).map(|f| f.rule.as_str()).collect();
            assert!(rules_here.is_subset(&allowed_set), "{name}:{line_no} ({line}): {rules_here:?} vs {allowed_set:?}");
        }
    }
    Ok(())
}

#[test]
fn table_and_heading_get_no_sentence_rules() -> TestResult {
    let cpp = concat!(
        "int x = 1;\n/// # Usage: rows\n///\n/// Reads the rows.\n///\n/// # Colour of rows\n///\n",
        "/// | Name | Use |\n/// |---|---|\n/// | colour | should |\nint y;\n",
    );
    let md = "# Usage: rows\n\nReads the rows.\n\n# Colour of rows\n\n| Name | Use |\n|---|---|\n| colour | should |\n";
    let sentence_set: BTreeSet<&str> = SENTENCE_RULES.iter().copied().collect();
    for (name, text) in [("a.cpp", cpp), ("a.md", md)] {
        let found = check_suggestions(&[(name, text)])?;
        let rules: BTreeSet<&str> = found.iter().map(|f| f.rule.as_str()).collect();
        assert!(rules.is_disjoint(&sentence_set), "{name}: {rules:?}");
        assert!(rules.contains("British"), "{name}: {rules:?}");
    }
    Ok(())
}

#[test]
fn a_line_ends_at_a_line_feed_so_a_lone_carriage_return_keeps_the_line_numbers() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_file(tmp.path(), "a.cpp", "int a;\rint b;\r\n// The cache holds one entry. It works.\n")?;
    let run = run_check(tmp.path(), &["a.cpp"])?;
    let found: Vec<(usize, String)> = parse_findings(&run.stdout)?.into_iter().map(|f| (f.line, f.rule)).collect();
    assert_eq!(found, [(2, "OneSentencePerLine".to_string())], "{}", run.stdout);
    Ok(())
}

#[test]
fn a_lone_carriage_return_keeps_the_line_numbers_of_markdown_and_of_prose_findings() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_file(tmp.path(), "a.md", "First\rsecond.\n\nIt runs fast and/or slow.\n")?;
    let run = run_check(tmp.path(), &["a.md"])?;
    let found: Vec<(usize, usize, String)> =
        parse_findings(&run.stdout)?.into_iter().map(|f| (f.line, f.column, f.rule)).collect();
    assert_eq!(found, [(3, 14, "Ambiguity".to_string())], "{}", run.stdout);
    Ok(())
}

fn check_cases_json(cases_rel: &str) -> TestResult {
    let raw = fs::read_to_string(repo_root().join(cases_rel))?;
    let parsed: BTreeMap<String, BTreeMap<String, Vec<String>>> = serde_json::from_str(&raw)?;
    check_cases(&parsed)
}

/// Checks that each positive case gets a finding of its rule, and each negative case none.
fn check_cases(parsed: &BTreeMap<String, BTreeMap<String, Vec<String>>>) -> TestResult {
    let tmp = tempfile::tempdir()?;
    let mut meta: Vec<(String, String, bool, usize, String)> = Vec::new();
    let mut file_id = 0usize;
    for (rule, groups) in parsed {
        let active_rule = if rule == "PassiveGet" { "PassiveVoice" } else { rule.as_str() };
        for kind in ["positive", "negative"] {
            let want_hit = kind == "positive";
            for (idx, text) in groups[kind].iter().enumerate() {
                let filename = format!("{file_id:04}.md");
                file_id += 1;
                write_file(tmp.path(), &filename, &format!("{text}\n"))?;
                meta.push((filename, active_rule.to_string(), want_hit, idx, text.clone()));
            }
        }
    }

    let ceiling = ceiling_dir(tmp.path())?;
    let proc = run_check_outside_git(
        tmp.path(),
        &ceiling,
        &["--isolated", "--format", "json", "--min-severity", "suggestion", "."],
    )?;
    assert!(proc.code == 0 || proc.code == 1, "{}", proc.stderr);
    let mut hits_by_file: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let arr = parse_json(&proc.stdout)?;
    for entry in arr.as_array().ok_or("expected JSON array")? {
        let p = entry["path"].as_str().ok_or("missing path")?.to_string();
        let r = entry["rule"].as_str().ok_or("missing rule")?.to_string();
        hits_by_file.entry(p).or_default().insert(r);
    }

    for (filename, rule, want_hit, idx, text) in meta {
        let hit = hits_by_file.get(&filename).is_some_and(|set| set.contains(&rule));
        assert_eq!(hit, want_hit, "{rule} #{idx} ({filename}) failed for {text:?}: {:?}", hits_by_file.get(&filename));
    }
    Ok(())
}

#[test]
fn all_word_rule_cases_match_positive_and_negative_expectations() -> TestResult {
    check_cases_json("tests/word_cases.json")
}

#[test]
fn repository_self_check_passes_with_zero_warnings() -> TestResult {
    let root = repo_root();
    let proc = run_check(&root, &["--max-warnings", "0"])?;
    assert_eq!((proc.code, proc.stdout.as_str(), proc.stderr.as_str()), (0, "", ""));
    Ok(())
}
