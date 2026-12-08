// SPDX-License-Identifier: MIT
//! Tests prose extraction invariants, per-rule positive/negative cases, and self-checks.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::common::{
    TestResult, ceiling_dir, git_init, parse_findings, parse_json, repo_root, run_check, run_check_outside_git,
    write_file, write_files,
};

const BAIT: &str = "colour; it should set up row_count";

const COMMENT_ONLY_RULES: &[&str] = &[
    "LineLength",
    "LineBreak",
    "Banner",
    "CommentedOutCode",
    "Aligned",
    "CppLineComment",
    "ExceptionReason",
    "Suppression",
];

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

fn invariant_sentences(root: &Path) -> TestResult<Vec<String>> {
    let mut texts = Vec::new();
    for name in ["vale/cases.json", "tests/word_cases.json"] {
        let raw = fs::read_to_string(root.join(name))?;
        let val: serde_json::Value = serde_json::from_str(&raw)?;
        let obj = val.as_object().ok_or("expected JSON object")?;
        for group in obj.values() {
            for kind in ["positive", "negative"] {
                let arr = group[kind].as_array().ok_or("expected case array")?;
                for item in arr {
                    let s = item.as_str().ok_or("expected string")?;
                    if !s.contains('\n') {
                        texts.push(s.to_string());
                    }
                }
            }
        }
    }
    for extra in [
        "the count",
        "No message: the runner reports it.",
        "One is here. Two is here.",
        "The café is open.",
        "The name `café` has an accent.",
    ] {
        texts.push(extra.to_string());
    }
    Ok(texts)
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
fn a_lone_carriage_return_keeps_the_line_numbers_of_markdown_and_of_vale_findings() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_file(tmp.path(), "a.md", "First\rsecond.\n\nIt runs fast and/or slow.\n")?;
    let run = run_check(tmp.path(), &["a.md"])?;
    let found: Vec<(usize, usize, String)> =
        parse_findings(&run.stdout)?.into_iter().map(|f| (f.line, f.column, f.rule)).collect();
    assert_eq!(found, [(3, 14, "Ambiguity".to_string())], "{}", run.stdout);
    Ok(())
}

#[test]
fn same_prose_gets_same_findings_across_comment_formats_and_markdown() -> TestResult {
    let texts = invariant_sentences(&repo_root())?;
    let forms: &[(&str, &str, &str, &str, &str)] = &[
        ("a.md", "", "", "", "\n"),
        ("a.py", "x = 1\n", "# ", "#", ""),
        ("a.sh", "x=1\n", "# ", "#", ""),
        ("a.cpp", "int x = 1;\n", "// ", "//", ""),
        ("a.go", "package a\n", "// ", "//", ""),
        ("a.rs", "fn f() {}\n", "/// ", "///", "fn g() {}\n"),
        ("A.java", "class A {}\n/**\n", " * ", " *", " */\nclass B {}\n"),
        ("a.hpp", "int x = 1;\n", "/// ", "///", "int y = 2;\n"),
        ("a.kt", "class A\n/**\n", " * ", " *", " */\nclass B\n"),
    ];

    let mut built: Vec<(&str, String, usize, usize)> = Vec::new();
    for &(name, head, prefix, blank, tail) in forms {
        let mut body = vec![format!("{prefix}The cases follow."), blank.trim_end().to_string()];
        for text in &texts {
            body.push(format!("{prefix}{text}"));
            body.push(blank.trim_end().to_string());
        }
        let content = format!("{head}{}\n{tail}", body.join("\n"));
        let first_line = head.matches('\n').count() + 3;
        built.push((name, content, first_line, prefix.chars().count()));
    }
    let file_refs: Vec<(&str, &str)> = built.iter().map(|(n, c, _, _)| (*n, c.as_str())).collect();
    let found = check_suggestions(&file_refs)?;
    let comment_only: BTreeSet<&str> = COMMENT_ONLY_RULES.iter().copied().collect();

    let shape_of = |name: &str, first: usize, prefix_len: usize| -> BTreeSet<(usize, String, usize)> {
        found
            .iter()
            .filter(|f| f.path == name && !comment_only.contains(f.rule.as_str()) && f.line >= first)
            .map(|f| ((f.line - first) / 2, f.rule.clone(), f.column.saturating_sub(prefix_len)))
            .collect()
    };

    let (md_name, _, md_first, md_prefix) = &built[0];
    let reference = shape_of(md_name, *md_first, *md_prefix);
    for (name, _, first, prefix_len) in built.iter().skip(1) {
        let got = shape_of(name, *first, *prefix_len);
        let missing: Vec<_> = reference.difference(&got).map(|(i, r, _)| (&texts[*i], r)).collect();
        let extra: Vec<_> = got.difference(&reference).map(|(i, r, _)| (&texts[*i], r)).collect();
        assert!(missing.is_empty() && extra.is_empty(), "{name}: missing={missing:?} extra={extra:?}");
    }
    Ok(())
}

fn check_cases_json(cases_rel: &str, verify_rule_files: bool) -> TestResult {
    let root = repo_root();
    let raw = fs::read_to_string(root.join(cases_rel))?;
    let parsed: BTreeMap<String, BTreeMap<String, Vec<String>>> = serde_json::from_str(&raw)?;

    if verify_rule_files {
        let case_keys: BTreeSet<String> = parsed.keys().cloned().collect();
        let mut yml_keys = BTreeSet::new();
        for entry in fs::read_dir(root.join("vale/Tersely"))? {
            let p = entry?.path();
            if p.extension().and_then(|e| e.to_str()) == Some("yml")
                && let Some(stem) = p.file_stem().and_then(|s| s.to_str())
            {
                yml_keys.insert(stem.to_string());
            }
        }
        assert_eq!(case_keys, yml_keys, "mismatch between {cases_rel} keys and vale/Tersely/*.yml");
    }

    let tmp = tempfile::tempdir()?;
    let mut meta: Vec<(String, String, bool, usize, String)> = Vec::new();
    let mut file_id = 0usize;
    for (rule, groups) in &parsed {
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
fn all_vale_rule_cases_match_positive_and_negative_expectations() -> TestResult {
    check_cases_json("vale/cases.json", true)
}

#[test]
fn all_word_rule_cases_match_positive_and_negative_expectations() -> TestResult {
    check_cases_json("tests/word_cases.json", false)
}

#[test]
fn repository_self_check_passes_with_zero_warnings() -> TestResult {
    let root = repo_root();
    let proc = run_check(&root, &["--max-warnings", "0"])?;
    assert_eq!((proc.code, proc.stdout.as_str(), proc.stderr.as_str()), (0, "", ""));
    Ok(())
}
