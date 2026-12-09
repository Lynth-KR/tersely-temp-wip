// SPDX-License-Identifier: MIT
//! Tests rule messages, line length, and sentence checks end to end on single files.

use crate::common::{ParsedFinding, TestResult, git_init, parse_findings, run_check, run_cli, write_file};

/// The structural rules, which the checks of these tests cover.
/// The rules of prose are not part of them.
const STRUCTURAL: &[&str] = &[
    "Modals",
    "Semicolon",
    "British",
    "SentenceLength",
    "Ascii",
    "OneSentencePerLine",
    "LineBreak",
    "LineLength",
    "Banner",
    "CommentedOutCode",
    "Aligned",
    "CppLineComment",
    "ExceptionReason",
    "Sentence",
    "Fragment",
    "Suppression",
    "UnusedSuppression",
];

/// A source and a name for every structural rule, where the rule reports at least one finding.
const RULE_CASES: &[(&str, &str, &str)] = &[
    ("Modals", "a.py", "# This may fail.\n"),
    ("Semicolon", "a.py", "# One; two.\n"),
    ("British", "a.py", "# The colour is red.\n"),
    ("SentenceLength", "a.py", "# ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab.\n"),
    ("Ascii", "a.py", "# The caf\u{e9} is open.\n"),
    ("OneSentencePerLine", "a.py", "# One is here. Two is here.\n"),
    ("LineBreak", "a.py", "# One is\n# here.\n"),
    (
        "LineLength",
        "a.py",
        "# abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd\n",
    ),
    ("Banner", "a.py", "# =====\n"),
    ("CommentedOutCode", "a.py", "# fn main() {\n"),
    ("Aligned", "a.py", "# The arms:\n#   plain   the maps\n"),
    ("CppLineComment", "a.cpp", "/* A block. */\nint x;\n"),
    ("ExceptionReason", "a.py", "x = 1  # noqa\n"),
    ("Sentence", "a.py", "x = 1  # the count\n"),
    ("Fragment", "a.py", "x = 1\n# No message: the runner reports it.\n"),
    ("Suppression", "a.py", "# tersely: ignore[Modals]\n"),
    ("UnusedSuppression", "a.py", "# tersely: ignore[Modals] the line quotes a style guide\n"),
];

/// Runs `check` on one file with an optional `.tersely.toml` and returns all findings.
fn scan_all(name: &str, text: &str, config: &str) -> TestResult<Vec<ParsedFinding>> {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_file(tmp.path(), name, text)?;
    if !config.is_empty() {
        write_file(tmp.path(), ".tersely.toml", config)?;
    }
    let proc = run_check(tmp.path(), &["--min-severity", "suggestion", name])?;
    assert!(proc.code == 0 || proc.code == 1, "{}", proc.stderr);
    parse_findings(&proc.stdout)
}

/// Returns the findings of the structural rules in the order of the output.
fn scan(name: &str, text: &str, config: &str) -> TestResult<Vec<ParsedFinding>> {
    Ok(scan_all(name, text, config)?.into_iter().filter(|f| STRUCTURAL.contains(&f.rule.as_str())).collect())
}

/// Formats a finding as a line of the text output.
fn problem(f: &ParsedFinding) -> String {
    format!("{}:{}:{}: {}: [{}] {}", f.path, f.line, f.column, f.severity, f.rule, f.message)
}

/// Returns each structural finding as a line of the text output.
fn problems(name: &str, text: &str, config: &str) -> TestResult<Vec<String>> {
    Ok(scan(name, text, config)?.iter().map(problem).collect())
}

/// Returns the line and the rule of each Sentence and Fragment finding.
fn rules_of(name: &str, text: &str, config: &str) -> TestResult<Vec<(usize, String)>> {
    Ok(scan(name, text, config)?
        .into_iter()
        .filter(|f| f.rule == "Sentence" || f.rule == "Fragment")
        .map(|f| (f.line, f.rule))
        .collect())
}

/// Returns each `LineLength` finding as a line of the text output.
fn long(text: &str, name: &str, config: &str) -> TestResult<Vec<String>> {
    Ok(scan(name, text, config)?.iter().filter(|f| f.rule == "LineLength").map(problem).collect())
}

fn at(line: usize, rule: &str) -> (usize, String) {
    (line, rule.to_string())
}

fn no_problems() -> Vec<String> {
    Vec::new()
}

fn no_rules() -> Vec<(usize, String)> {
    Vec::new()
}

/// Reports whether `message` contains the word `ask` in any case of its first letter.
fn asks(message: &str) -> bool {
    message.split(|c: char| !c.is_ascii_alphabetic()).any(|word| word == "ask" || word == "Ask")
}

/// Returns the lines of the indented example block that follows `title` in the text of `rules`.
fn example_block(text: &str, title: &str) -> String {
    let mut block = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        if inside {
            match line.strip_prefix("    ") {
                Some(rest) => block.push(rest),
                None => break,
            }
        } else if line == title {
            inside = true;
        }
    }
    let mut joined = block.join("\n");
    joined.push('\n');
    joined
}

#[test]
fn the_examples_of_each_structural_rule_are_true() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    let listing = run_cli(tmp.path(), &["rules"])?;
    let mut structural = Vec::new();
    for id in listing.stdout.lines().filter_map(|line| line.split_once(": ").map(|(id, _)| id)) {
        let doc = run_cli(tmp.path(), &["rules", id])?;
        if !doc.stdout.starts_with(&format!("{id} (structural")) {
            continue;
        }
        structural.push(id);
        let name = if id == "CppLineComment" { "a.cpp" } else { "a.py" };
        let bad = scan_all(name, &example_block(&doc.stdout, "Not this:"), "")?;
        assert!(bad.iter().any(|f| f.rule == id), "{id}: the bad example reports {bad:?}");
        let good = scan_all(name, &example_block(&doc.stdout, "This:"), "")?;
        assert_eq!(good, Vec::new(), "{id}: the good example has findings");
    }
    structural.sort_unstable();
    let mut expected = STRUCTURAL.to_vec();
    expected.sort_unstable();
    assert_eq!(structural, expected);
    Ok(())
}

#[test]
fn rules_explains_a_structural_rule_and_a_rule_of_prose() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    let proc = run_cli(tmp.path(), &["rules", "Sentence", "PassiveVoice"])?;
    assert_eq!(proc.code, 0, "{}", proc.stderr);
    assert!(proc.stdout.contains("Sentence (structural, error)"), "{}", proc.stdout);
    assert!(proc.stdout.contains("    x = 1  # the count"), "{}", proc.stdout);
    assert!(proc.stdout.contains("PassiveVoice (auxiliary + participle, warning)"), "{}", proc.stdout);
    assert!(proc.stdout.contains("    The test gets run twice."), "{}", proc.stdout);
    assert_eq!(run_cli(tmp.path(), &["rules", "NoSuchRule"])?.code, 2);
    Ok(())
}

#[test]
fn every_finding_has_one_known_rule_id() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    let listing = run_cli(tmp.path(), &["rules"])?;
    let known: Vec<&str> = listing.stdout.lines().filter_map(|line| line.split_once(": ").map(|(id, _)| id)).collect();
    for (rule, name, text) in RULE_CASES {
        let found = scan_all(name, text, "")?;
        assert!(found.iter().any(|f| f.rule == *rule), "{rule}: {found:?}");
        for f in &found {
            assert!(known.contains(&f.rule.as_str()), "{rule}: unknown rule id in {}", problem(f));
            assert!(["error", "warning", "suggestion"].contains(&f.severity.as_str()), "{}", problem(f));
            assert!(f.message.chars().next().is_some_and(|c| !c.is_whitespace()), "{}", problem(f));
        }
    }
    Ok(())
}

#[test]
fn the_messages_keep_their_texts() -> TestResult {
    assert_eq!(
        problems("a.py", "# One; two may.\n", "")?,
        [
            "a.py:1:6: error: [Semicolon] a semicolon: write two full sentences",
            "a.py:1:12: error: [Modals] the modal verb \"may\": use \"can\" for a possibility or a permission",
        ]
    );
    Ok(())
}

#[test]
fn the_fix_of_would_keeps_a_condition_without_if() -> TestResult {
    let found = problems("a.py", "# Without the lock, the cache would grow forever.\n", "")?;
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("state the claim and its condition"), "{}", found[0]);
    assert!(!found[0].contains("without the condition"), "{}", found[0]);
    Ok(())
}

#[test]
fn each_fix_that_needs_a_fact_asks_for_it_if_the_code_does_not_show_it() -> TestResult {
    let mut messages: Vec<(String, String)> = Vec::new();
    for modal in ["should", "would", "could", "might"] {
        let found = scan("a.py", &format!("# The cache {modal} grow.\n"), "")?;
        let hit = found.iter().find(|f| f.rule == "Modals").ok_or(format!("no Modals finding for {modal}"))?;
        messages.push((modal.to_string(), hit.message.clone()));
    }
    let prose_text =
        "x = 1\n# Return the appropriate handler.\n# It is a stub for various reasons.\n# Use a or b, and/or c.\n";
    let prose = scan_all("a.py", prose_text, "")?;
    for rule in ["EmptyQualifiers", "VagueReasons", "Ambiguity"] {
        let hit = prose.iter().find(|f| f.rule == rule).ok_or(format!("no {rule} finding: {prose:?}"))?;
        messages.push((rule.to_string(), hit.message.clone()));
    }
    let attribute = ["#[", "allow", "(dead_code)]\nfn f() {}\n"].concat();
    for (name, text) in [("a.py", "x = 1  # noqa: E501\n"), ("a.rs", attribute.as_str())] {
        for f in scan(name, text, "")? {
            if f.rule == "ExceptionReason" {
                messages.push((format!("ExceptionReason {name}"), f.message));
            }
        }
    }
    assert_eq!(messages.len(), 9, "{messages:?}");
    for (name, message) in &messages {
        assert!(asks(message), "{name}: {message}");
    }
    Ok(())
}

#[test]
fn a_comment_line_longer_than_the_width_is_reported() -> TestResult {
    assert_eq!(long(&format!("# {}\n", "a".repeat(118)), "a.py", "")?, no_problems());
    assert_eq!(
        long(&format!("# {}\n", "ab ".repeat(40)), "a.py", "")?,
        ["a.py:1:1: error: [LineLength] a line of 121 columns, more than 120: break it"]
    );
    assert_eq!(long(&format!("int x;\n/// {}\n", "ab ".repeat(40)), "a.cpp", "")?.len(), 1);
    assert_eq!(long(&format!("def f():\n    \"\"\"{}\"\"\"\n", "ab ".repeat(40)), "a.py", "")?.len(), 1);
    Ok(())
}

#[test]
fn a_line_that_a_break_cannot_shorten_is_not_reported() -> TestResult {
    assert_eq!(long(&format!("# https://example.com/{}\n", "a".repeat(120)), "a.py", "")?, no_problems());
    assert_eq!(long(&format!("# See {}\n", "a".repeat(119)), "a.py", "")?, no_problems());
    assert_eq!(long(&format!("    //{}\n", "a".repeat(120)), "a.cpp", "")?, no_problems());
    Ok(())
}

#[test]
fn a_word_that_fits_on_a_line_of_its_own_is_reported() -> TestResult {
    let text = format!("# See {}https://example.com/{}\n", "ab ".repeat(30), "a".repeat(50));
    assert_eq!(long(&text, "a.py", "")?.len(), 1);
    Ok(())
}

#[test]
fn a_comment_after_code_is_reported_only_if_the_comment_crosses_the_width() -> TestResult {
    let code = format!("x = {}", vec!["1"; 40].join(" + "));
    assert_eq!(long(&format!("{code}  # one two\n"), "a.py", "")?, no_problems());
    assert_eq!(long(&format!("x = 1  # {}\n", "ab ".repeat(40)), "a.py", "")?.len(), 1);
    assert_eq!(long(&format!("int x;  // {}\n", "ab ".repeat(40)), "a.cpp", "")?.len(), 1);
    assert_eq!(long(&format!("int x;  // {}\n", "ab ".repeat(40)), "a.go", "")?.len(), 1);
    Ok(())
}

#[test]
fn a_comment_after_non_ascii_code_starts_at_its_character_column() -> TestResult {
    // The comment starts at the character 27 and at the byte 47 of its line, and the width is 40.
    let line = format!("x = \"{}\"  # {}\n", "\u{e9}".repeat(20), "ab ".repeat(20));
    assert_eq!(long(&line, "a.py", "line-length = 40\n")?.len(), 1);
    Ok(())
}

#[test]
fn a_finding_after_non_ascii_text_reports_the_character_column() -> TestResult {
    let body = "Caf\u{e9} \u{20ac}1 is here. It works; so it stays.";
    for (name, text, lead) in [("a.py", format!("# {body}\n"), 2), ("a.md", format!("{body}\n"), 0)] {
        let found = scan(name, &text, "")?;
        for (rule, needle) in
            [("Ascii", "\u{e9}"), ("Ascii", "\u{20ac}"), ("Semicolon", ";"), ("OneSentencePerLine", "It")]
        {
            let at = body.find(needle).ok_or("missing text")?;
            let column = body[..at].chars().count() + 1 + lead;
            assert!(
                found.iter().any(|f| f.rule == rule && f.line == 1 && f.column == column),
                "{name} {rule} {needle}: want {column}, got {:?}",
                found.iter().map(|f| (&f.rule, f.column)).collect::<Vec<_>>()
            );
        }
    }
    Ok(())
}

#[test]
fn a_span_in_backticks_is_one_unit() -> TestResult {
    let span = "`Ordered<IndexSet<cMachine, cPeriod>, cMachine>`.";
    let first_word = span.split_whitespace().next().ok_or("empty span")?;
    // The first word of the span fits on the first line, but the whole span does not.
    let first = format!("# {}so its type is", "ab ".repeat(3));
    let second = format!("# {span}");
    assert!(first.len() + 1 + first_word.len() < 60);
    assert!(first.len() + 1 + span.len() > 60);
    assert_eq!(problems("a.py", &format!("{first}\n{second}\n"), "line-length = 60\n")?, no_problems());
    // A span that does not fit on a line of its own needs no break before it.
    let joined = format!("# {}{span}\n", "ab ".repeat(5));
    assert_eq!(long(&joined, "a.py", "line-length = 45\n")?, no_problems());
    assert_eq!(long(&joined, "a.py", "line-length = 60\n")?.len(), 1);
    Ok(())
}

#[test]
fn the_line_length_applies_to_line_length_and_line_break() -> TestResult {
    assert_eq!(long(&format!("# {}\n", "ab ".repeat(15)), "a.py", "line-length = 40\n")?.len(), 1);
    let broken = "# One two three\n# four.\n";
    assert_eq!(
        problems("a.py", broken, "")?,
        ["a.py:1:3: error: [LineBreak] a sentence breaks before its line is full: join the next line to it"]
    );
    assert_eq!(problems("a.py", broken, "line-length = 15\n")?, no_problems());
    Ok(())
}

#[test]
fn a_join_moves_the_delimiter_that_closes_the_comment() -> TestResult {
    // The join of `four.` fits in 27 columns, and the join of `four."""` or `four. */` does not.
    for (name, text) in [
        ("a.py", "def f():\n    \"\"\"One two three\n    four.\"\"\"\n"),
        ("a.c", "int x;\n/* One two three five\n   four. */\n"),
    ] {
        let lines: Vec<&str> = text.split('\n').collect();
        let last = lines[lines.len() - 2].trim();
        let first = lines[1];
        let last_word = last.split_whitespace().next().ok_or("empty line")?.trim_end_matches('"');
        assert!(first.len() + 1 + last_word.len() <= 27, "{name}");
        assert!(first.len() + 1 + last.len() > 27, "{name}");
        assert_eq!(problems(name, text, "line-length = 27\n")?, no_problems(), "{name}");
        let rules: Vec<String> = scan(name, text, "")?.into_iter().map(|f| f.rule).collect();
        assert_eq!(rules, ["LineBreak"], "{name}");
    }
    Ok(())
}

#[test]
fn a_directive_in_a_span_of_code_is_a_mention_and_not_a_directive() -> TestResult {
    // A blank in place of the name left an empty span, and the sentence lost its end.
    for (name, text) in [
        ("a.cpp", "// Each `NOLINT` comment gives a reason.\nint x;\n"),
        ("a.yaml", "# An exception is a `NOLINT(check)` with the reason beside it.\nChecks: x\n"),
        ("a.py", "# A `noqa: E501` comment gives a reason.\nx = 1\n"),
    ] {
        assert_eq!(rules_of(name, text, "")?, no_rules(), "{name}");
    }
    Ok(())
}

#[test]
fn a_comment_ends_with_a_stop_after_code_too() -> TestResult {
    assert_eq!(rules_of("a.py", "x = 1  # the count\n", "")?, [at(1, "Sentence")]);
    assert_eq!(rules_of("a.py", "x = 1  # The count is one.\n", "")?, no_rules());
    assert_eq!(rules_of("a.py", "x = 1\n# The count\n# is one\n", "")?, [at(3, "Sentence")]);
    for stop in [".", "?", "!", ":", ".)", ".\""] {
        assert_eq!(rules_of("a.py", &format!("x = 1\n# The count is one{stop}\n"), "")?, no_rules(), "{stop}");
    }
    Ok(())
}

#[test]
fn the_first_letter_can_be_small() -> TestResult {
    assert_eq!(rules_of("a.rs", "fn f() {}\n// fontTools reads the table.\n", "")?, no_rules());
    Ok(())
}

#[test]
fn a_stop_in_code_or_in_a_quotation() -> TestResult {
    assert_eq!(rules_of("a.py", "x = 1\n# Call `f.`\n", "")?, [at(2, "Sentence")]);
    assert_eq!(rules_of("a.py", "x = 1\n# The rule matches \"It is a rewrite.\"\n", "")?, no_rules());
    Ok(())
}

#[test]
fn the_reason_of_a_linter_exception_is_a_sentence() -> TestResult {
    assert_eq!(rules_of("a.py", "x = 1  # noqa: E501 the URL is long\n", "")?, [at(1, "Sentence")]);
    assert_eq!(rules_of("a.py", "x = 1  # noqa: E501 the URL is long.\n", "")?, no_rules());
    Ok(())
}

#[test]
fn a_list_after_a_colon_continues_the_sentence() -> TestResult {
    let lead = "fn f() {}\n// The header holds these fields:\n";
    assert_eq!(rules_of("a.rs", &format!("{lead}// - The version\n// - The offset of the axes\n"), "")?, no_rules());
    assert_eq!(rules_of("a.rs", &format!("{lead}// - The version.\n// - The offset.\n"), "")?, no_rules());
    let mixed = format!("{lead}// - The version\n// - The offset.\n// - The count\n");
    assert_eq!(rules_of("a.rs", &mixed, "")?, [at(4, "Sentence")]);
    Ok(())
}

#[test]
fn a_list_without_a_lead_in_holds_sentences() -> TestResult {
    let text = "fn f() {}\n// - The version\n// - The offset.\n";
    assert_eq!(rules_of("a.rs", text, "")?, [at(2, "Sentence")]);
    Ok(())
}

#[test]
fn a_line_that_a_tool_reads_is_not_a_sentence() -> TestResult {
    let markers = [
        "//go:generate stringer -type=Pill",
        "//go:build linux",
        "// +build linux",
        "//line a.go:10",
        "//export Run",
        "/* eslint-env node */",
        "/* globals window, document */",
        "// falls through",
        "// -*- coding: utf-8 -*-",
        "// cspell:ignore tersely",
    ];
    for marker in markers {
        assert_eq!(rules_of("a.go", &format!("var a = 1\n{marker}\nvar b = 2\n"), "")?, no_rules(), "{marker}");
    }
    assert_eq!(rules_of("a.go", "var a = 1 // falls through\n", "")?, no_rules());
    assert_eq!(rules_of("a.go", "var a = 1\n// Export the data\nvar b = 2\n", "")?, [at(2, "Sentence")]);
    assert_eq!(rules_of("a.go", "var a = 1\n// The case falls through to the next one\n", "")?, [at(2, "Sentence")]);
    Ok(())
}

#[test]
fn a_line_that_ends_with_a_stop_ends_a_sentence_for_the_layout() -> TestResult {
    // `problem.rs. A stretch` is one sentence, and the layout must not join the two lines.
    let text = "x = 1\n# The bound is in src/fit/problem.rs.\n# A stretch is narrow.\n";
    assert_eq!(problems("a.py", text, "")?, no_problems());
    assert_eq!(problems("a.py", "x = 1\n# The bound is\n# in a file.\n", "")?.len(), 1);
    Ok(())
}

#[test]
fn a_line_that_a_tool_reads_breaks_no_line_of_prose() -> TestResult {
    let text = "int a;\n// --8<-- [start:entities]\nint b;\n// The cache holds one entry.\n// --8<-- [end:entities]\n";
    assert_eq!(problems("a.cpp", text, "")?, no_problems());
    Ok(())
}

#[test]
fn a_url_can_end_a_sentence_without_a_stop() -> TestResult {
    assert_eq!(rules_of("a.py", "x = 1\n# See https://example.com/a\n", "")?, no_rules());
    assert_eq!(rules_of("a.py", "x = 1\n# See <https://example.com/a>\n", "")?, no_rules());
    assert_eq!(rules_of("a.py", "x = 1\n# See the site example.com\n", "")?, [at(2, "Sentence")]);
    Ok(())
}

#[test]
fn an_annotation_is_a_paragraph_tag() -> TestResult {
    for note in ["TODO: fix the parser", "TODO(lynth): fix the parser", "FIXME: the parser is slow"] {
        assert_eq!(rules_of("a.py", &format!("x = 1\n# {note}\n"), "")?, [at(2, "Sentence")], "{note}");
        assert_eq!(rules_of("a.py", &format!("x = 1\n# {note}.\n"), "")?, no_rules(), "{note}");
    }
    assert_eq!(rules_of("a.py", "x = 1\n# Todo: fix it.\n", "")?, [at(2, "Fragment")]);
    assert_eq!(rules_of("a.py", "x = 1\n# TODO: fix the parser\n", "line-tags = [\"TODO:\"]\n")?, no_rules());
    Ok(())
}

#[test]
fn the_output_of_a_go_example_is_code() -> TestResult {
    let text = "package a\n\nfunc ExampleRun() {\n\tRun()\n\t// Output:\n\t// hello world\n}\n";
    assert_eq!(rules_of("a_test.go", text, "")?, no_rules());
    assert_ne!(rules_of("a.go", text, "")?, no_rules());
    Ok(())
}

#[test]
fn a_label_that_a_tool_writes_or_reads_is_not_a_sentence() -> TestResult {
    let pin = format!("steps:\n  - uses: a/b@{}  # v1.2.3\n", "0".repeat(40));
    let cases = [
        ("a.cpp", "namespace x {\nint y;\n}  // namespace x\n#ifdef A\n#endif  // A\n"),
        ("a.yml", pin.as_str()),
        ("b.cpp", "void f(int /*count*/);\nint g(/* a\n   b */ 2);\n"),
        ("c.cpp", "int y;\n// --8<-- [start:y]\nint z;\n// NOLINTEND(rule)\n"),
    ];
    for (name, text) in cases {
        assert_eq!(rules_of(name, text, "")?, no_rules(), "{name}");
    }
    assert_eq!(rules_of("a.cpp", "int y;  /* the count */\n", "")?, [at(1, "Sentence")]);
    Ok(())
}

#[test]
fn a_fragment_before_a_colon_or_after_a_parenthesis_or_a_conjunction() -> TestResult {
    let code = "x = 1\n";
    assert_eq!(rules_of("a.py", &format!("{code}# No message: the runner reports it.\n"), "")?, [at(2, "Fragment")]);
    assert_eq!(
        rules_of("a.py", &format!("{code}# The range is borrowed.\n# (A view) too.\n"), "")?,
        [at(3, "Fragment")]
    );
    assert_eq!(
        rules_of("a.py", &format!("{code}# The range is borrowed. And contiguous.\n"), "")?,
        [at(2, "Fragment")]
    );
    let clause = format!("{code}# This is not state: the views read it.\n");
    assert_eq!(rules_of("a.py", &clause, "")?, no_rules());
    assert_eq!(rules_of("a.py", &clause, "fragment-words = 4\n")?, [at(2, "Fragment")]);
    Ok(())
}

#[test]
fn the_first_sentence_of_a_doc_comment_or_a_file_header_is_no_exception() -> TestResult {
    let rust = "fn f() {}\n/// Contract: ref_not_empty.\nfn g() {}\n";
    assert_eq!(rules_of("a.rs", rust, "")?, [at(2, "Fragment")]);
    assert_eq!(rules_of("a.py", "# Usage: run it.\nx = 1\n", "")?, [at(1, "Fragment")]);
    assert_eq!(rules_of("a.py", "x = 1\n# Usage: run it.\n", "")?, [at(2, "Fragment")]);
    Ok(())
}

#[test]
fn a_fragment_is_a_suggestion_and_the_rest_are_errors() -> TestResult {
    let found = scan("a.py", "x = 1  # no message: the runner reports it\n", "")?;
    let mut pairs: Vec<(&str, &str)> = found.iter().map(|f| (f.rule.as_str(), f.severity.as_str())).collect();
    pairs.sort_unstable();
    assert_eq!(pairs, [("Fragment", "suggestion"), ("Sentence", "error")]);
    Ok(())
}

#[test]
fn the_configuration_sets_the_words_of_a_fragment() -> TestResult {
    let clause = "x = 1\n# This is not state: the views read it.\n";
    assert_eq!(rules_of("a.py", clause, "")?, no_rules());
    assert_eq!(rules_of("a.py", clause, "fragment-words = 4\n")?, [at(2, "Fragment")]);
    for wrong in ["-1", "true", "\"4\""] {
        let tmp = tempfile::tempdir()?;
        git_init(tmp.path())?;
        write_file(tmp.path(), "a.py", clause)?;
        write_file(tmp.path(), ".tersely.toml", &format!("fragment-words = {wrong}\n"))?;
        let proc = run_check(tmp.path(), &["a.py"])?;
        assert_eq!(proc.code, 2, "{wrong}: {}", proc.stdout);
        assert!(proc.stderr.contains(".tersely.toml"), "{wrong}: {}", proc.stderr);
        assert!(proc.stderr.contains(&format!("fragment-words = {wrong}")), "{wrong}: {}", proc.stderr);
        assert!(proc.stderr.contains("expected an integer of 0 or more"), "{wrong}: {}", proc.stderr);
    }
    Ok(())
}

#[test]
fn markdown_gets_the_sentence_check_and_a_heading_is_no_sentence() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_file(tmp.path(), "a.md", "# A heading\n\n- An item\n")?;
    write_file(tmp.path(), "a.py", "x = 1  # the count\n")?;
    let proc = run_check(tmp.path(), &["--min-severity", "suggestion"])?;
    let sentences: Vec<String> = parse_findings(&proc.stdout)?
        .into_iter()
        .filter(|f| f.rule == "Sentence")
        .map(|f| format!("{}:{}:{}:", f.path, f.line, f.column))
        .collect();
    assert_eq!(sentences, ["a.md:3:3:", "a.py:1:10:"], "{}", proc.stdout);
    Ok(())
}

#[test]
fn the_text_of_an_html_block_is_prose_and_its_code_and_pre_are_not() -> TestResult {
    let doc = "<table><tr><th>non-gradient SkShader</th></tr></table>\n\n<div>\n  <p>Do not leave out a step with \
               <code>SkPath</code> &amp; SkPaint.</p>\n<pre>\nSkMatrix is here\n</pre>\n</div>\n";
    let found: Vec<(usize, usize, String)> =
        scan_all("a.md", doc, "")?.into_iter().map(|f| (f.line, f.column, f.rule)).collect();
    let expected = [(1, 29, "CodeName"), (4, 13, "PhrasalVerbs"), (4, 61, "CodeName")];
    assert_eq!(found, expected.map(|(line, column, rule)| (line, column, rule.to_string())));
    Ok(())
}
