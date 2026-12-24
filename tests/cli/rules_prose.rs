// SPDX-License-Identifier: MIT
//! This file tests rule messages, line length, and sentence checks end to end on single files.

use std::collections::BTreeSet;
#[cfg(unix)]
use std::fs;

use crate::harness::{
    ParsedFinding, TestResult, add_formats, git_init, parse_findings, run_check, run_cli, write_file,
};

/// The checks of these tests cover these structural rules.
/// The rules of prose are not part of them.
const STRUCTURAL: &[&str] = &[
    "modals",
    "semicolon",
    "british",
    "sentence-length",
    "ascii",
    "one-sentence-per-line",
    "ambiguous-sentence-boundary",
    "line-length",
    "banner",
    "code-like-comment",
    "aligned",
    "cpp-line-comment",
    "marker-space",
    "comment-annotation",
    "empty-comment",
    "capital-start",
    "exception-reason",
    "inline-html",
    "javadoc-markdown-in-html",
    "malformed-doc-comment",
    "markdown-dialect",
    "nesting-depth",
    "sentence",
    "fragment",
    "split-doc-comment",
    "suppression",
    "table",
    "unreadable",
    "unused-suppression",
];

/// Each row is a structural rule, the name of a file and its source, and the rule reports a finding on the source.
/// No row names `unreadable`, because its fault is a failed read of the file, which no source can show.
const RULE_CASES: &[(&str, &str, &str)] = &[
    ("modals", "a.py", "# This may fail.\n"),
    ("semicolon", "a.py", "# One; two.\n"),
    ("british", "a.py", "# The colour is red.\n"),
    ("sentence-length", "a.py", "# ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab ab.\n"),
    ("ascii", "a.py", "# The caf\u{e9} is open.\n"),
    ("one-sentence-per-line", "a.py", "# One is here. Two is here.\n"),
    ("ambiguous-sentence-boundary", "a.py", "# One is\n# here.\n"),
    (
        "line-length",
        "a.py",
        "# abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd abcd\n",
    ),
    ("banner", "a.py", "# =====\n"),
    (
        "code-like-comment",
        "a.py",
        "# total = compute(items)\n# if total > limit:\n#     raise ValueError(total)\nx = 1\n",
    ),
    ("aligned", "a.py", "# The arms:\n#   plain   the maps\n#   flat    one array\n"),
    ("cpp-line-comment", "a.cpp", "/* A block. */\nint x;\n"),
    ("marker-space", "a.py", "#The cache expires after a minute.\n"),
    ("comment-annotation", "a.py", "# TODO fix the cache.\n"),
    ("empty-comment", "a.py", "#\nx = 1\n"),
    ("capital-start", "a.py", "# the cache expires after a minute.\n"),
    ("exception-reason", "a.py", "x = 1  # noqa\n"),
    ("inline-html", "a.py", "# Send the signal to <pid> first.\nx = 1\n"),
    ("javadoc-markdown-in-html", "A.java", "/** Returns the `size`. */\nint size();\n"),
    ("malformed-doc-comment", "A.java", "/** Opens {@code door. */\nclass A {}\n"),
    ("markdown-dialect", "a.py", "# Call :func:`run` first.\nx = 1\n"),
    (
        "nesting-depth",
        "a.md",
        ">>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>> The door opens.\n",
    ),
    ("sentence", "a.py", "x = 1  # the count\n"),
    ("fragment", "a.py", "x = 1\n# No message: the runner reports it.\n"),
    ("split-doc-comment", "a.rs", "/// A.\n// A plain comment.\n/// B.\nfn f() {}\n"),
    ("suppression", "a.py", "# tersely-ignore[modals]\n"),
    ("table", "a.md", "| Name | Size |\n|---|---|\n| One | 1 |\n"),
    ("unused-suppression", "a.py", "# tersely-ignore[modals]: the line quotes a style guide.\n"),
];

/// Runs `check` on one file with the configuration `config` and returns all findings.
fn scan_all(name: &str, text: &str, config: &str) -> TestResult<Vec<ParsedFinding>> {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_file(temp_dir.path(), name, text)?;
    write_file(temp_dir.path(), ".tersely.toml", &add_formats(config))?;
    let run = run_check(temp_dir.path(), &["--min-severity", "suggestion", name])?;
    assert!(run.code == 0 || run.code == 1, "{}", run.stderr);
    parse_findings(&run.stdout)
}

/// Returns the findings of the structural rules in the order of the output.
fn scan_structural(name: &str, text: &str, config: &str) -> TestResult<Vec<ParsedFinding>> {
    Ok(scan_all(name, text, config)?
        .into_iter()
        .filter(|finding| STRUCTURAL.contains(&finding.rule.as_str()))
        .collect())
}

/// Formats a finding as a line of the text output.
fn format_finding(finding: &ParsedFinding) -> String {
    format!(
        "{}:{}:{}: {}: [{}] {}",
        finding.path, finding.line_number, finding.column, finding.severity, finding.rule, finding.message
    )
}

/// Returns each structural finding as a line of the text output.
fn formatted_findings(name: &str, text: &str, config: &str) -> TestResult<Vec<String>> {
    Ok(scan_structural(name, text, config)?.iter().map(format_finding).collect())
}

/// Returns `(line_number, rule)` for each `sentence` and `fragment` finding.
fn sentence_and_fragment_rules(name: &str, text: &str, config: &str) -> TestResult<Vec<(usize, String)>> {
    Ok(scan_structural(name, text, config)?
        .into_iter()
        .filter(|finding| finding.rule == "sentence" || finding.rule == "fragment")
        .map(|finding| (finding.line_number, finding.rule))
        .collect())
}

/// Returns each `line-length` finding as a line of the text output.
fn formatted_line_length_findings(name: &str, text: &str, config: &str) -> TestResult<Vec<String>> {
    Ok(scan_structural(name, text, config)?
        .iter()
        .filter(|finding| finding.rule == "line-length")
        .map(format_finding)
        .collect())
}

fn line_number_and_rule(line_number: usize, rule: &str) -> (usize, String) {
    (line_number, rule.to_string())
}

fn no_findings() -> Vec<String> {
    Vec::new()
}

fn no_rules() -> Vec<(usize, String)> {
    Vec::new()
}

/// Reports whether `message` contains the word `ask` in any case of its first letter.
fn asks(message: &str) -> bool {
    message.split(|ch: char| !ch.is_ascii_alphabetic()).any(|word| word == "ask" || word == "Ask")
}

/// This struct contains one fence of the page of a rule.
struct PageExample<'a> {
    language: &'a str,
    text: &'a str,
}

/// Returns the example that follows the line `title` in the page of a rule.
fn example_after<'a>(page: &'a str, title: &str) -> Option<PageExample<'a>> {
    let (_, fence) = page.split_once(&format!("\n{title}\n\n```"))?;
    let (language, rest) = fence.split_once('\n')?;
    Some(PageExample { language, text: &rest[..=rest.find("\n```\n")?] })
}

#[test]
fn the_examples_of_each_structural_rule_are_true() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    let listing = run_cli(temp_dir.path(), &["rules"])?;
    // No text can show the fault of `unreadable`, so it has no examples.
    let mut structural_rules = vec!["unreadable"];
    for id in listing.stdout.lines().filter_map(|line| line.split_once(": ").map(|(id, _)| id)) {
        let page = run_cli(temp_dir.path(), &["rules", id])?.stdout;
        let Some(bad_example) = example_after(&page, "The rule reports this text:") else {
            continue;
        };
        let file_name = match bad_example.language {
            "cpp" => "a.cpp",
            "java" => "A.java",
            "rust" => "a.rs",
            "markdown" => "a.md",
            "python" => "a.py",
            // The examples of a rule of prose are sentences, and not the text of a file.
            _ => continue,
        };
        structural_rules.push(id);
        let bad_example_findings = scan_all(file_name, bad_example.text, "")?;
        assert!(
            bad_example_findings.iter().any(|finding| finding.rule == id),
            "{id}: the bad example reports {bad_example_findings:?}"
        );
        let good_example =
            example_after(&page, "The rule does not report this text:").ok_or("no example without a finding")?;
        assert_eq!(scan_all(file_name, good_example.text, "")?, Vec::new(), "{id}: the good example has findings");
    }
    structural_rules.sort_unstable();
    let mut expected_rules = STRUCTURAL.to_vec();
    expected_rules.sort_unstable();
    assert_eq!(structural_rules, expected_rules);
    Ok(())
}

#[test]
fn a_document_that_nests_more_than_100_levels_receives_nesting_depth() -> TestResult {
    // The readers of reStructuredText and of DocC articles emit no block from such a document.
    // So the finding is the only sign of the text that remains unread.
    let docc = format!("x\n\n{}deep\n", "> ".repeat(105));
    let rst = (0..110).fold(String::new(), |text, level| text + &" ".repeat(level) + "a\n\n");
    for (name, text) in [("A.docc/deep.md", docc), ("deep.rst", format!("x\n\n{rst}"))] {
        let rules: Vec<String> = scan_all(name, &text, "")?.into_iter().map(|finding| finding.rule).collect();
        assert!(rules.iter().any(|rule| rule == "nesting-depth"), "{name}: {rules:?}");
    }
    Ok(())
}

#[test]
fn rules_explains_a_structural_rule_and_a_rule_of_prose() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    let run = run_cli(temp_dir.path(), &["rules", "sentence", "passive-voice"])?;
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.starts_with("# `sentence`\n"), "{}", run.stdout);
    assert!(run.stdout.contains("\nx = 1  # the count\n"), "{}", run.stdout);
    assert!(run.stdout.contains("\n\n# `passive-voice`\n"), "{}", run.stdout);
    assert!(run.stdout.contains("\nThe test gets run twice.\n"), "{}", run.stdout);
    assert_eq!(run_cli(temp_dir.path(), &["rules", "NoSuchRule"])?.code, 2);
    Ok(())
}

#[test]
fn the_rule_cases_contain_each_structural_rule_except_unreadable() {
    let case_rules: BTreeSet<&str> = RULE_CASES.iter().map(|(rule, _, _)| *rule).collect();
    let expected_rules: BTreeSet<&str> = STRUCTURAL.iter().copied().filter(|rule| *rule != "unreadable").collect();
    assert_eq!(case_rules, expected_rules);
}

#[cfg(unix)]
#[test]
fn a_file_without_read_permission_receives_unreadable() -> TestResult {
    use std::os::unix::fs::PermissionsExt;

    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_file(temp_dir.path(), "a.py", "# One is here.\n")?;
    let path = temp_dir.path().join("a.py");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000))?;
    // The root user can read the file in spite of its permissions.
    if fs::read(&path).is_err() {
        let run = run_check(temp_dir.path(), &["a.py"])?;
        assert_eq!(run.code, 1, "{}", run.stderr);
        assert!(
            run.stdout.starts_with("a.py:1:1: error: [unreadable] Tersely cannot read the file ("),
            "{}",
            run.stdout
        );
    }
    Ok(())
}

#[test]
fn every_finding_has_one_known_rule_id() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    let listing = run_cli(temp_dir.path(), &["rules"])?;
    let known: Vec<&str> = listing.stdout.lines().filter_map(|line| line.split_once(": ").map(|(id, _)| id)).collect();
    for (rule, name, text) in RULE_CASES {
        let findings = scan_all(name, text, "")?;
        assert!(findings.iter().any(|finding| finding.rule == *rule), "{rule}: {findings:?}");
        for finding in &findings {
            assert!(known.contains(&finding.rule.as_str()), "{rule}: unknown rule id in {}", format_finding(finding));
            assert!(
                ["error", "warning", "suggestion"].contains(&finding.severity.as_str()),
                "{}",
                format_finding(finding)
            );
            assert!(
                finding.message.chars().next().is_some_and(|ch| !ch.is_whitespace()),
                "{}",
                format_finding(finding)
            );
        }
    }
    Ok(())
}

#[test]
fn the_messages_retain_their_texts() -> TestResult {
    assert_eq!(
        formatted_findings("a.py", "# One; two may.\n", "")?,
        [
            "a.py:1:6: error: [semicolon] a semicolon: write two full sentences",
            "a.py:1:12: error: [modals] the modal verb \"may\": use \"can\" for a possibility or a permission",
        ]
    );
    Ok(())
}

#[test]
fn the_fix_of_would_retains_a_condition_without_if() -> TestResult {
    let findings = formatted_findings("a.py", "# Without the lock, the cache would grow forever.\n", "")?;
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert!(findings[0].contains("state the claim and its condition"), "{}", findings[0]);
    assert!(!findings[0].contains("without the condition"), "{}", findings[0]);
    Ok(())
}

#[test]
fn each_fix_that_needs_a_fact_asks_for_it_if_the_code_does_not_show_it() -> TestResult {
    let mut messages: Vec<(String, String)> = Vec::new();
    for modal in ["should", "would", "could", "might"] {
        let findings = scan_structural("a.py", &format!("# The cache {modal} grow.\n"), "")?;
        let finding = findings
            .iter()
            .find(|candidate| candidate.rule == "modals")
            .ok_or(format!("no modals finding for {modal}"))?;
        messages.push((modal.to_string(), finding.message.clone()));
    }
    let prose_text =
        "x = 1\n# Return the appropriate handler.\n# It is a stub for various reasons.\n# Use a or b, and/or c.\n";
    let prose = scan_all("a.py", prose_text, "")?;
    for rule in ["empty-qualifiers", "vague-reasons", "ambiguity"] {
        let finding =
            prose.iter().find(|candidate| candidate.rule == rule).ok_or(format!("no {rule} finding: {prose:?}"))?;
        messages.push((rule.to_string(), finding.message.clone()));
    }
    let attribute = ["#[", "allow", "(dead_code)]\nfn f() {}\n"].concat();
    for (name, text) in [("a.py", "x = 1  # noqa: E501\n"), ("a.rs", attribute.as_str())] {
        for finding in scan_structural(name, text, "")? {
            if finding.rule == "exception-reason" {
                messages.push((format!("exception-reason {name}"), finding.message));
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
    assert_eq!(formatted_line_length_findings("a.py", &format!("# {}\n", "a".repeat(118)), "")?, no_findings());
    assert_eq!(
        formatted_line_length_findings("a.py", &format!("# {}\n", "ab ".repeat(40)), "")?,
        ["a.py:1:1: error: [line-length] a line of 121 columns, more than 120: break it"]
    );
    assert_eq!(formatted_line_length_findings("a.cpp", &format!("int x;\n/// {}\n", "ab ".repeat(40)), "")?.len(), 1);
    assert_eq!(
        formatted_line_length_findings("a.py", &format!("def f():\n    \"\"\"{}\"\"\"\n", "ab ".repeat(40)), "")?.len(),
        1
    );
    Ok(())
}

#[test]
fn a_line_that_a_break_cannot_shorten_is_not_reported() -> TestResult {
    assert_eq!(
        formatted_line_length_findings("a.py", &format!("# https://example.com/{}\n", "a".repeat(120)), "")?,
        no_findings()
    );
    assert_eq!(formatted_line_length_findings("a.py", &format!("# See {}\n", "a".repeat(119)), "")?, no_findings());
    assert_eq!(formatted_line_length_findings("a.cpp", &format!("    //{}\n", "a".repeat(120)), "")?, no_findings());
    Ok(())
}

#[test]
fn a_break_can_precede_a_word_of_a_head_and_no_break_follows_the_marker_of_an_item() -> TestResult {
    let param = format!("/**\n * @param {{{}}} callback callback function\n */\nfunction f() {{}}\n", "a".repeat(100));
    assert_eq!(formatted_line_length_findings("a.js", &param, "")?.len(), 1);
    let item = format!("/// - {} b.\nfn f() {{}}\n", "a".repeat(120));
    assert_eq!(formatted_line_length_findings("a.rs", &item, "")?, no_findings());
    Ok(())
}

#[test]
fn a_word_that_fits_on_a_line_of_its_own_is_reported() -> TestResult {
    let text = format!("# See {}https://example.com/{}\n", "ab ".repeat(30), "a".repeat(50));
    assert_eq!(formatted_line_length_findings("a.py", &text, "")?.len(), 1);
    Ok(())
}

#[test]
fn a_comment_after_code_is_reported_only_if_the_comment_crosses_the_width() -> TestResult {
    let code = format!("x = {}", vec!["1"; 40].join(" + "));
    assert_eq!(formatted_line_length_findings("a.py", &format!("{code}  # one two\n"), "")?, no_findings());
    assert_eq!(formatted_line_length_findings("a.py", &format!("x = 1  # {}\n", "ab ".repeat(40)), "")?.len(), 1);
    assert_eq!(formatted_line_length_findings("a.cpp", &format!("int x;  // {}\n", "ab ".repeat(40)), "")?.len(), 1);
    assert_eq!(formatted_line_length_findings("a.go", &format!("int x;  // {}\n", "ab ".repeat(40)), "")?.len(), 1);
    Ok(())
}

#[test]
fn a_comment_after_non_ascii_code_starts_at_its_character_column() -> TestResult {
    // The comment starts at the character 29 and at the byte 49 of its line, and the width is 40.
    let line = format!("x = \"{}\"  # {}\n", "\u{e9}".repeat(20), "ab ".repeat(20));
    assert_eq!(formatted_line_length_findings("a.py", &line, "line-length = 40\n")?.len(), 1);
    Ok(())
}

#[test]
fn a_finding_after_non_ascii_text_reports_the_character_column() -> TestResult {
    let body = "Caf\u{e9} \u{20ac}1 is here. It works; so it stays.";
    for (name, text, lead) in [("a.py", format!("# {body}\n"), 2), ("a.md", format!("{body}\n"), 0)] {
        let findings = scan_structural(name, &text, "")?;
        for (rule, needle) in
            [("ascii", "\u{e9}"), ("ascii", "\u{20ac}"), ("semicolon", ";"), ("one-sentence-per-line", "It")]
        {
            let byte_offset = body.find(needle).ok_or("missing text")?;
            let column = body[..byte_offset].chars().count() + 1 + lead;
            assert!(
                findings
                    .iter()
                    .any(|finding| finding.rule == rule && finding.line_number == 1 && finding.column == column),
                "{name} {rule} {needle}: want {column}, got {:?}",
                findings.iter().map(|finding| (&finding.rule, finding.column)).collect::<Vec<_>>()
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
    let first = format!("# Ab {}so its type is", "ab ".repeat(2));
    let second = format!("# {span}");
    assert!(first.len() + 1 + first_word.len() < 60);
    assert!(first.len() + 1 + span.len() > 60);
    assert_eq!(formatted_findings("a.py", &format!("{first}\n{second}\n"), "line-length = 60\n")?, no_findings());
    // A span that does not fit on a line of its own needs no break before it.
    let joined = format!("# {}{span}\n", "ab ".repeat(5));
    assert_eq!(formatted_line_length_findings("a.py", &joined, "line-length = 45\n")?, no_findings());
    assert_eq!(formatted_line_length_findings("a.py", &joined, "line-length = 60\n")?.len(), 1);
    Ok(())
}

#[test]
fn the_line_length_applies_to_line_length_and_ambiguous_sentence_boundary() -> TestResult {
    assert_eq!(
        formatted_line_length_findings("a.py", &format!("# {}\n", "ab ".repeat(15)), "line-length = 40\n")?.len(),
        1
    );
    let broken = "# One two three\n# four.\n";
    assert_eq!(
        formatted_findings("a.py", broken, "")?,
        [concat!(
            "a.py:1:3: warning: [ambiguous-sentence-boundary] the sentence boundary is ambiguous: ",
            "end the sentence with a stop if it ends here, or join the next line if the sentence continues, ",
            "because its next word fits on this line"
        )]
    );
    assert_eq!(formatted_findings("a.py", broken, "line-length = 15\n")?, no_findings());
    Ok(())
}

#[test]
fn a_tag_of_the_project_alone_on_its_line_is_no_ambiguous_boundary() -> TestResult {
    let config = "paragraph-tags = [\"SAFETY:\"]\n";
    let text = "# SAFETY:\n# The caller locks the file.\nx = 1\n";
    assert_eq!(formatted_findings("a.py", text, config)?, no_findings());
    Ok(())
}

#[test]
fn no_hard_break_of_the_grammar_of_a_format_is_an_ambiguous_boundary() -> TestResult {
    let rules_for = |name, text| -> TestResult<Vec<String>> {
        Ok(scan_structural(name, text, "document-line-length = 80\n")?
            .into_iter()
            .map(|finding| finding.rule)
            .collect())
    };
    let hard = [
        ("a.md", "One two three  \nfour.\n"),
        ("a.md", "One two three\\\nfour.\n"),
        ("a.rst", "| One two three\n| four.\n"),
        ("a.rs", "/// One two three  \n/// four.\nfn f() {}\n"),
        ("a.java", "/**\n * One two three<br>\n * four.\n */\nclass A {}\n"),
        ("a.cpp", "/// One two three \\n\n/// four.\nint f();\n"),
    ];
    for (name, text) in hard {
        assert_eq!(rules_for(name, text)?, Vec::<String>::new(), "{name} {text:?}");
    }
    // Two spaces at the end of a line of reStructuredText mean nothing, and a `<br>` inside a line ends no line.
    let soft =
        [("a.rst", "One two three  \nfour.\n"), ("a.java", "/**\n * One<br>two three\n * four.\n */\nclass A {}\n")];
    for (name, text) in soft {
        assert_eq!(rules_for(name, text)?, ["ambiguous-sentence-boundary"], "{name} {text:?}");
    }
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
        assert_eq!(formatted_findings(name, text, "line-length = 27\n")?, no_findings(), "{name}");
        let rules: Vec<String> = scan_structural(name, text, "")?.into_iter().map(|finding| finding.rule).collect();
        assert_eq!(rules, ["ambiguous-sentence-boundary"], "{name}");
    }
    Ok(())
}

#[test]
fn a_directive_in_a_span_of_code_is_a_mention_and_not_a_directive() -> TestResult {
    // A blank in place of the directive name produced an empty span, and the sentence lost its end.
    for (name, text) in [
        ("a.cpp", "// Each `NOLINT` comment gives a reason.\nint x;\n"),
        ("a.yaml", "# An exception is a `NOLINT(check)` with the reason beside it.\nChecks: x\n"),
        ("a.py", "# A `noqa: E501` comment gives a reason.\nx = 1\n"),
    ] {
        assert_eq!(sentence_and_fragment_rules(name, text, "")?, no_rules(), "{name}");
    }
    Ok(())
}

#[test]
fn a_comment_ends_with_a_stop_after_code_too() -> TestResult {
    assert_eq!(sentence_and_fragment_rules("a.py", "x = 1  # the count\n", "")?, [line_number_and_rule(1, "sentence")]);
    assert_eq!(sentence_and_fragment_rules("a.py", "x = 1  # The count is one.\n", "")?, no_rules());
    assert_eq!(
        sentence_and_fragment_rules("a.py", "x = 1\n# The count\n# is one\n", "")?,
        [line_number_and_rule(3, "sentence")]
    );
    for stop in [".", "?", "!", ":", ".)", ".\""] {
        assert_eq!(
            sentence_and_fragment_rules("a.py", &format!("x = 1\n# The count is one{stop}\n"), "")?,
            no_rules(),
            "{stop}"
        );
    }
    Ok(())
}

#[test]
fn the_first_letter_can_be_small() -> TestResult {
    assert_eq!(sentence_and_fragment_rules("a.rs", "fn f() {}\n// fontTools reads the table.\n", "")?, no_rules());
    Ok(())
}

#[test]
fn a_stop_in_code_or_in_a_quotation() -> TestResult {
    assert_eq!(sentence_and_fragment_rules("a.py", "x = 1\n# Call `f.`\n", "")?, [line_number_and_rule(2, "sentence")]);
    assert_eq!(
        sentence_and_fragment_rules("a.py", "x = 1\n# The rule matches \"It is a rewrite.\"\n", "")?,
        no_rules()
    );
    Ok(())
}

#[test]
fn the_reason_of_a_linter_exception_is_a_sentence() -> TestResult {
    assert_eq!(
        sentence_and_fragment_rules("a.py", "x = 1  # noqa: E501 the URL is long\n", "")?,
        [line_number_and_rule(1, "sentence")]
    );
    assert_eq!(sentence_and_fragment_rules("a.py", "x = 1  # noqa: E501 the URL is long.\n", "")?, no_rules());
    Ok(())
}

#[test]
fn a_list_after_a_colon_continues_the_sentence() -> TestResult {
    let lead = "fn f() {}\n// The header holds these fields:\n";
    assert_eq!(
        sentence_and_fragment_rules("a.rs", &format!("{lead}// - The version\n// - The offset of the axes\n"), "")?,
        no_rules()
    );
    assert_eq!(
        sentence_and_fragment_rules("a.rs", &format!("{lead}// - The version.\n// - The offset.\n"), "")?,
        no_rules()
    );
    let mixed = format!("{lead}// - The version\n// - The offset.\n// - The count\n");
    assert_eq!(sentence_and_fragment_rules("a.rs", &mixed, "")?, [line_number_and_rule(4, "sentence")]);
    Ok(())
}

#[test]
fn a_list_without_a_lead_in_contains_sentences() -> TestResult {
    let text = "fn f() {}\n// - The version\n// - The offset.\n";
    assert_eq!(sentence_and_fragment_rules("a.rs", text, "")?, [line_number_and_rule(2, "sentence")]);
    Ok(())
}

#[test]
fn a_line_that_a_tool_reads_is_not_a_sentence() -> TestResult {
    let cases = [
        ("a.go", "//go:build linux\n\npackage p\n"),
        ("a.go", "package p\n\n//go:generate stringer -type=Pill\n"),
        ("a.go", "package p\n\n//line a.go:10\nvar x int\n"),
        ("a.go", "package p\n\n//export Run\nfunc Run() {}\n"),
        ("a.js", "/* globals window, document */\nlet x = window;\n"),
        ("a.c", "void f(int x) {\nswitch (x) {\ncase 0: f(1);\n// falls through\ncase 1: break;\n}\n}\n"),
        ("a.py", "# -*- coding: utf-8 -*-\nx = 1\n"),
        ("a.c", "// cspell:ignore tersely\nint x;\n"),
    ];
    for (path, text) in cases {
        assert_eq!(sentence_and_fragment_rules(path, text, "")?, no_rules(), "{path}: {text}");
    }
    assert_ne!(sentence_and_fragment_rules("a.go", "// +build linux\n\npackage p\n", "")?, no_rules());
    // A retired directive is not a directive, so a rule reads its line.
    assert_ne!(scan_structural("a.js", "/* eslint-env node */\n", "")?.len(), 0);
    // `//go:generate` is not a directive in a file of C, so a rule reads its line.
    assert_ne!(scan_structural("a.c", "//go:generate stringer -type=Pill\n", "")?.len(), 0);
    assert_eq!(
        sentence_and_fragment_rules("a.c", "int a = 1;\n// Export the data\nint b = 2;\n", "")?,
        [line_number_and_rule(2, "sentence")]
    );
    assert_eq!(
        sentence_and_fragment_rules("a.c", "int a = 1;\n// The case falls through to the next one\n", "")?,
        [line_number_and_rule(2, "sentence")]
    );
    Ok(())
}

#[test]
fn commands_without_a_mark_of_code_have_findings() -> TestResult {
    let docstring = "\"\"\"Runs one family.\n\nUsage:\n  python3 run.py --reps 2\n  python3 run.py --reps 1\n\"\"\"\n";
    let docstring_findings = formatted_findings("a.py", docstring, "[doc-formats]\npython = \"google\"\n")?;
    assert!(docstring_findings.iter().any(|finding| finding.contains("`::` in a docstring")), "{docstring_findings:?}");
    let comment = "# Runs one family.\n#\n# python3 run.py --reps 2\n# python3 run.py --reps 1\nx = 1\n";
    let comment_rules: Vec<_> =
        scan_structural("a.py", comment, "")?.into_iter().map(|finding| (finding.line_number, finding.rule)).collect();
    assert_eq!(comment_rules, [line_number_and_rule(3, "code-like-comment")]);
    Ok(())
}

#[test]
fn a_line_that_ends_with_a_stop_ends_a_sentence_for_the_layout() -> TestResult {
    // On one line, `problem.rs. A stretch` is one sentence.
    let text = "x = 1\n# The bound is in src/fit/problem.rs.\n# A stretch is narrow.\n";
    assert_eq!(formatted_findings("a.py", text, "")?, no_findings());
    assert_eq!(formatted_findings("a.py", "x = 1\n# The bound is\n# in a file.\n", "")?.len(), 1);
    Ok(())
}

#[test]
fn a_line_that_a_tool_reads_breaks_no_line_of_prose() -> TestResult {
    let text = "int a;\n// --8<-- [start:entities]\nint b;\n// The cache holds one entry.\n// --8<-- [end:entities]\n";
    assert_eq!(formatted_findings("a.cpp", text, "")?, no_findings());
    Ok(())
}

#[test]
fn a_url_can_end_a_sentence_without_a_stop() -> TestResult {
    assert_eq!(sentence_and_fragment_rules("a.py", "x = 1\n# See https://example.com/a\n", "")?, no_rules());
    assert_eq!(sentence_and_fragment_rules("a.py", "x = 1\n# See <https://example.com/a>\n", "")?, no_rules());
    assert_eq!(
        sentence_and_fragment_rules("a.py", "x = 1\n# See the site example.com\n", "")?,
        [line_number_and_rule(2, "sentence")]
    );
    Ok(())
}

#[test]
fn an_annotation_is_a_paragraph_tag() -> TestResult {
    for note in ["TODO: fix the parser", "TODO(lynth): fix the parser", "FIXME: the parser is slow"] {
        assert_eq!(
            sentence_and_fragment_rules("a.py", &format!("x = 1\n# {note}\n"), "")?,
            [line_number_and_rule(2, "sentence")],
            "{note}"
        );
        assert_eq!(sentence_and_fragment_rules("a.py", &format!("x = 1\n# {note}.\n"), "")?, no_rules(), "{note}");
    }
    assert_eq!(
        sentence_and_fragment_rules("a.py", "x = 1\n# Todo: fix it.\n", "")?,
        [line_number_and_rule(2, "fragment")]
    );
    assert_eq!(
        sentence_and_fragment_rules("a.py", "x = 1\n# TODO: fix the parser\n", "line-tags = [\"TODO:\"]\n")?,
        no_rules()
    );
    Ok(())
}

#[test]
fn the_output_of_a_go_example_is_code() -> TestResult {
    let text = "package a\n\nfunc ExampleRun() {\n\tRun()\n\t// Output:\n\t// hello world\n}\n";
    assert_eq!(sentence_and_fragment_rules("a_test.go", text, "")?, no_rules());
    assert_ne!(sentence_and_fragment_rules("a.go", text, "")?, no_rules());
    Ok(())
}

#[test]
fn a_label_that_a_tool_writes_or_reads_is_not_a_sentence() -> TestResult {
    let pin = format!("steps:\n  - uses: a/b@{}  # v1.2.3\n", "0".repeat(40));
    let cases = [
        ("a.cpp", "namespace x {\nint y;\n}  // namespace x\n#ifdef A\n#endif  // A\n"),
        ("a.yml", pin.as_str()),
        ("b.cpp", "void f(int /*count*/);\n"),
        ("c.cpp", "int y;\n// --8<-- [start:y]\nint z;\n// NOLINTEND(rule)\n"),
    ];
    for (name, text) in cases {
        assert_eq!(sentence_and_fragment_rules(name, text, "")?, no_rules(), "{name}");
    }
    assert_eq!(
        sentence_and_fragment_rules("a.cpp", "int y;  /* the count */\n", "")?,
        [line_number_and_rule(1, "sentence")]
    );
    Ok(())
}

#[test]
fn a_fragment_before_a_colon_or_after_a_parenthesis_or_a_conjunction() -> TestResult {
    let code = "x = 1\n";
    assert_eq!(
        sentence_and_fragment_rules("a.py", &format!("{code}# No message: the runner reports it.\n"), "")?,
        [line_number_and_rule(2, "fragment")]
    );
    assert_eq!(
        sentence_and_fragment_rules("a.py", &format!("{code}# The range is borrowed.\n# (A view) too.\n"), "")?,
        [line_number_and_rule(3, "fragment")]
    );
    assert_eq!(
        sentence_and_fragment_rules("a.py", &format!("{code}# The range is borrowed. And contiguous.\n"), "")?,
        [line_number_and_rule(2, "fragment")]
    );
    let clause = format!("{code}# This is not state: the views read it.\n");
    assert_eq!(sentence_and_fragment_rules("a.py", &clause, "")?, no_rules());
    assert_eq!(
        sentence_and_fragment_rules("a.py", &clause, "fragment-words = 4\n")?,
        [line_number_and_rule(2, "fragment")]
    );
    Ok(())
}

#[test]
fn the_first_sentence_of_a_doc_comment_or_a_file_header_is_no_exception() -> TestResult {
    let rust = "fn f() {}\n/// Contract: ref_not_empty.\nfn g() {}\n";
    assert_eq!(sentence_and_fragment_rules("a.rs", rust, "")?, [line_number_and_rule(2, "fragment")]);
    assert_eq!(
        sentence_and_fragment_rules("a.py", "# Usage: run it.\nx = 1\n", "")?,
        [line_number_and_rule(1, "fragment")]
    );
    assert_eq!(
        sentence_and_fragment_rules("a.py", "x = 1\n# Usage: run it.\n", "")?,
        [line_number_and_rule(2, "fragment")]
    );
    Ok(())
}

#[test]
fn a_fragment_is_a_suggestion_and_the_rest_are_errors() -> TestResult {
    let findings = scan_structural("a.py", "x = 1  # No message: the runner reports it\n", "")?;
    let mut pairs: Vec<(&str, &str)> =
        findings.iter().map(|finding| (finding.rule.as_str(), finding.severity.as_str())).collect();
    pairs.sort_unstable();
    assert_eq!(pairs, [("fragment", "suggestion"), ("sentence", "error")]);
    Ok(())
}

#[test]
fn the_configuration_sets_the_words_of_a_fragment() -> TestResult {
    let clause = "x = 1\n# This is not state: the views read it.\n";
    assert_eq!(sentence_and_fragment_rules("a.py", clause, "")?, no_rules());
    assert_eq!(
        sentence_and_fragment_rules("a.py", clause, "fragment-words = 4\n")?,
        [line_number_and_rule(2, "fragment")]
    );
    for invalid_value in ["-1", "true", "\"4\""] {
        let temp_dir = tempfile::tempdir()?;
        git_init(temp_dir.path())?;
        write_file(temp_dir.path(), "a.py", clause)?;
        write_file(temp_dir.path(), ".tersely.toml", &format!("fragment-words = {invalid_value}\n"))?;
        let run = run_check(temp_dir.path(), &["a.py"])?;
        assert_eq!(run.code, 2, "{invalid_value}: {}", run.stdout);
        assert!(run.stderr.contains(".tersely.toml"), "{invalid_value}: {}", run.stderr);
        assert!(run.stderr.contains(&format!("fragment-words = {invalid_value}")), "{invalid_value}: {}", run.stderr);
        assert!(run.stderr.contains("expected an integer of 0 or more"), "{invalid_value}: {}", run.stderr);
    }
    Ok(())
}

#[test]
fn markdown_receives_the_sentence_check_and_a_heading_is_no_sentence() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_file(temp_dir.path(), "a.md", "# A heading\n\n- An item\n")?;
    write_file(temp_dir.path(), "a.py", "x = 1  # the count\n")?;
    let run = run_check(temp_dir.path(), &["--min-severity", "suggestion"])?;
    let sentences: Vec<String> = parse_findings(&run.stdout)?
        .into_iter()
        .filter(|finding| finding.rule == "sentence")
        .map(|finding| format!("{}:{}:{}:", finding.path, finding.line_number, finding.column))
        .collect();
    assert_eq!(sentences, ["a.md:3:3:", "a.py:1:10:"], "{}", run.stdout);
    Ok(())
}

#[test]
fn the_text_of_an_html_block_is_prose_and_its_code_is_not() -> TestResult {
    let doc = "<table><tr><th>non-gradient SkShader</th></tr></table>\n\n<div>\n  <p>Do not leave out a step with \
               <code>SkPath</code> &amp; SkPaint.</p>\n<pre>\nSkMatrix is here\n</pre>\n</div>\n";
    let reported: Vec<(usize, usize, String)> = scan_all("a.md", doc, "")?
        .into_iter()
        .map(|finding| (finding.line_number, finding.column, finding.rule))
        .collect();
    // An HTML table has no prose, so `SkShader` in its cell receives no finding, and `table` reports the table.
    // The text of `pre` is prose outside Javadoc.
    let expected =
        [(1, 1, "table"), (4, 13, "phrasal-verbs"), (4, 61, "code-name"), (6, 1, "code-name"), (6, 1, "sentence")];
    assert_eq!(reported, expected.map(|(line_number, column, rule)| (line_number, column, rule.to_string())));
    Ok(())
}

/// Returns the line number, the column and the message of each `inline-html` finding in `text`.
fn inline_html_findings(path: &str, text: &str) -> TestResult<Vec<(usize, usize, String)>> {
    let formats = "[doc-formats]\njava = \"javadoc\"\nrust = \"rustdoc\"\nswift = \"docc\"\ndart = \"dartdoc\"\n";
    Ok(scan_structural(path, text, formats)?
        .into_iter()
        .filter(|finding| finding.rule == "inline-html")
        .map(|finding| (finding.line_number, finding.column, finding.message))
        .collect())
}

#[test]
fn inline_html_reports_a_tag_that_the_parser_removes_from_the_text() -> TestResult {
    let message_of = |name: &str, notation: &str| {
        format!("`<{name}>` has the form of an HTML tag, so no rule reads it as text: mark it as code with {notation}")
    };
    for (path, text, column) in [
        ("a.md", "Send it to <PID> first.\n", 12),
        ("a.py", "x = 1  # Send it to <PID> first.\n", 21),
        ("a.rs", "/// Send it to <PID> first.\nfn f() {}\n", 16),
        ("a.swift", "/// Send it to <PID> first.\nfunc f() {}\n", 16),
        ("A.java", "/// Send it to <PID> first.\nclass A {}\n", 16),
    ] {
        assert_eq!(inline_html_findings(path, text)?, [(1, column, message_of("PID", "backticks"))], "{path}");
    }
    assert_eq!(
        inline_html_findings("A.java", "/** Send <div>it</div> to <PID> first. */\nclass A {}\n")?,
        [(1, 27, message_of("PID", "{@code ...}"))]
    );
    assert_eq!(
        inline_html_findings("A.java", "/** Returns the List<?> of <!-- a note --> names. */\nclass A {}\n")?,
        [(1, 21, message_of("?", "{@code ...}"))]
    );
    assert_eq!(
        inline_html_findings("a.md", "The page has a <table><tr><td>a</td></tr></table> here.\n")?,
        [(
            1,
            16,
            "the HTML tag `<table>` in a sentence: mark it as code with backticks, or move the element to a block \
             of its own"
                .to_string()
        )]
    );
    Ok(())
}

#[test]
fn inline_html_reports_an_end_tag_only_without_its_start_tag() -> TestResult {
    let columns = |path: &str, text: &str| -> TestResult<Vec<usize>> {
        Ok(inline_html_findings(path, text)?.into_iter().map(|(_, column, _)| column).collect())
    };
    for (path, comment_opener) in [("a.md", ""), ("a.rs", "/// "), ("a.swift", "/// ")] {
        let column = comment_opener.len() + 1;
        for (sentence, expected_columns) in [
            ("The page ends with </table> here.", vec![column + 19]),
            ("The name <pid>x</pid> ends here.", vec![column + 9]),
            ("Close <pid>x</PID> and </pid> here.", vec![column + 6, column + 23]),
            ("The page has <table><tr><td>a</td></tr></table> here.", vec![column + 13]),
        ] {
            assert_eq!(
                columns(path, &format!("{comment_opener}{sentence}\n"))?,
                expected_columns,
                "{path}: {sentence}"
            );
        }
    }
    assert_eq!(columns("A.java", "/** Ends the list with </ul> and </pid> here. */\nclass A {}\n")?, [34]);
    Ok(())
}

#[test]
fn inline_html_accepts_a_tag_in_a_paragraph_without_text() -> TestResult {
    let logo = "<a href=\"https://a.example\"><picture><source srcset=\"a.svg\"><img src=\"a.png\" alt=\"The logo.\"></picture></a>";
    for (path, comment_opener) in [("a.md", ""), ("a.rs", "/// "), ("a.swift", "/// ")] {
        assert_eq!(inline_html_findings(path, &format!("{comment_opener}{logo}\n"))?, [], "{path}");
    }
    Ok(())
}

#[test]
fn inline_html_accepts_code_blocks_comments_and_the_elements_of_a_sentence() -> TestResult {
    for (path, text) in [
        ("a.md", "Press <kbd>A</kbd><br> or `<PID>` or <code>a<b></code>, <!-- a note --> or https://a.example.\n"),
        ("a.md", "<div>\n  <p>Send it to <PID> first.</p>\n</div>\n"),
        ("a.md", "Send it to <PID> first. <!-- tersely-ignore[inline-html]: the line quotes a log. -->\n"),
        ("A.java", "/** Send it to {@code <PID>} first. */\nclass A {}\n"),
        ("a.dart", "/// Returns an [Animation<double>] here.\nvoid f() {}\n"),
    ] {
        assert_eq!(inline_html_findings(path, text)?, [], "{text}");
    }
    Ok(())
}

/// Returns `(line_number, column, markup)` for each `javadoc-markdown-in-html` finding.
fn markdown_in_html_findings(name: &str, text: &str, config: &str) -> TestResult<Vec<(usize, usize, String)>> {
    Ok(scan_structural(name, text, config)?
        .into_iter()
        .filter(|finding| finding.rule == "javadoc-markdown-in-html")
        .map(|finding| {
            (finding.line_number, finding.column, finding.message.split('\'').nth(1).unwrap_or_default().to_string())
        })
        .collect())
}

#[test]
fn javadoc_markdown_in_html_reports_a_code_span_and_a_fence_in_a_traditional_comment() -> TestResult {
    let text = "/**\n * Returns the `size`, see `List.size(\n * )` and {@code `x`} or <code>`y`</code>.\n\
                * A **bold** word, [List], a ``quote'' and the `addXXX' and `getXXX' methods.\n\
                * <pre>\n * ```\n * </pre>\n * <p>\n * ```\n * int x = 1;\n * ```\n *\n * @param x the `x`\n */\n\
                class A {}\n/// A `size` in Markdown.\nclass B {}\n/* A `size` in a plain comment. */\nclass C {}\n";
    assert_eq!(
        markdown_in_html_findings("A.java", text, "")?,
        [
            (2, 16, "`size`".to_string()),
            (2, 28, "`List.size( )`".to_string()),
            (9, 4, "```".to_string()),
            (13, 17, "`x`".to_string()),
        ]
    );
    // Without the format of Javadoc, a `/** */` comment is a plain comment, whose Markdown is standard.
    assert_eq!(markdown_in_html_findings("A.java", text, "[doc-formats]\n")?, []);
    Ok(())
}

/// Returns `(line_number, column, markup)` for each `markdown-dialect` finding.
fn dialect_findings(name: &str, text: &str, config: &str) -> TestResult<Vec<(usize, usize, String)>> {
    Ok(scan_structural(name, text, config)?
        .into_iter()
        .filter(|finding| finding.rule == "markdown-dialect")
        .map(|finding| {
            (finding.line_number, finding.column, finding.message.split('\'').nth(1).unwrap_or_default().to_string())
        })
        .collect())
}

#[test]
fn markdown_dialect_reports_the_markup_of_a_dialect_in_the_prose_of_commonmark() -> TestResult {
    let text = "Call :func:`run`, see `Model`:class: and :py:meth:`a.b`.\nAt 10:30:`x` and a:b:`c` no role opens.\n\n- An item.\n\n    !!! note\n        In the item.\n";
    assert_eq!(
        dialect_findings("a.md", text, "")?,
        [
            (1, 6, ":func:".to_string()),
            (1, 30, ":class:".to_string()),
            (1, 42, ":py:meth:".to_string()),
            (6, 5, "!!! note".to_string()),
        ]
    );
    assert_eq!(dialect_findings("a.py", "# Call :func:`run` first.\nx = 1\n", "")?, [(1, 8, ":func:".to_string())]);
    assert_eq!(
        dialect_findings("a.rs", "/// Call :func:`run` first.\nfn f() {}\n", "")?,
        [(1, 10, ":func:".to_string())]
    );
    // A format that has the markup reads it.
    assert_eq!(dialect_findings("a.rst", "Call :func:`run` first.\n", "")?, []);
    let docstring = "def f():\n    \"\"\"Call :func:`run` first.\n\n    !!! note\n        Body.\n    \"\"\"\n";
    assert_eq!(dialect_findings("a.py", docstring, "")?, []);
    let mkdocstrings = "[doc-formats]\npython = \"mkdocstrings-google\"\n";
    assert_eq!(
        dialect_findings("a.py", docstring, mkdocstrings)?,
        [(2, 13, ":func:".to_string()), (4, 5, "!!! note".to_string())]
    );
    // The markup of RDoc counts in a Ruby file only.
    let rdoc =
        "# Call +run+ first, not a+b+c.\n#\n# == Usage\n#\n# NOTE:: The text, and => 3 is a result.\ndef f; end\n";
    assert_eq!(
        dialect_findings("a.rb", rdoc, "")?,
        [(1, 8, "+run+".to_string()), (3, 3, "==".to_string()), (5, 3, "NOTE::".to_string())]
    );
    assert_eq!(dialect_findings("a.py", rdoc, "")?, []);
    // The Markdown that is specific to Doxygen counts in C and C++ only.
    let doxygen = "/// [TOC]\n///\n/// -# First.\n/// -# Second.\nint f();\n";
    assert_eq!(
        dialect_findings("a.hpp", doxygen, "")?,
        [(1, 5, "[TOC]".to_string()), (3, 5, "-#".to_string()), (4, 5, "-#".to_string())]
    );
    assert_eq!(dialect_findings("a.rs", "/// -# First.\nfn f() {}\n", "")?, []);
    let suppressed =
        "<!-- tersely-off[markdown-dialect]: the tabs need it. -->\n\n=== \"One\"\n    Text.\n\n<!-- tersely-on -->\n";
    assert_eq!(dialect_findings("a.md", suppressed, "")?, []);
    Ok(())
}

/// Returns `(line_number, column)` for each `capital-start` finding.
fn capital_start_positions(name: &str, text: &str, config: &str) -> TestResult<Vec<(usize, usize)>> {
    Ok(scan_structural(name, text, config)?
        .into_iter()
        .filter(|finding| finding.rule == "capital-start")
        .map(|finding| (finding.line_number, finding.column))
        .collect())
}

#[test]
fn each_sentence_starts_with_a_capital_letter() -> TestResult {
    let text = "# The cache holds one entry. it works after a reload.\n# the count starts at one.\nx = 1\n";
    assert_eq!(capital_start_positions("a.py", text, "")?, [(1, 30), (2, 3)]);
    let text = "The cache holds one entry. it works after a reload.\n";
    assert_eq!(capital_start_positions("a.md", text, "")?, [(1, 28)]);
    Ok(())
}

#[test]
fn a_list_after_a_colon_a_name_of_code_and_a_word_of_the_project_start_in_any_case() -> TestResult {
    let text = concat!(
        "# These checks are off:\n",
        "# - the first one\n",
        "#\n",
        "# `count` starts at one.\n",
        "# npm installs the package.\n",
        "x = 1\n",
    );
    assert_eq!(capital_start_positions("a.py", text, "lowercase-words = [\"npm\"]\n")?, []);
    assert_eq!(capital_start_positions("a.py", text, "")?, [(5, 3)]);
    Ok(())
}

#[test]
fn the_text_of_a_tag_is_prose_and_starts_with_a_capital_letter() -> TestResult {
    let text = "/**\n * Returns the row.\n *\n * @param key the key of the row.\n */\nRow get(String key);\n";
    assert_eq!(capital_start_positions("A.java", text, "[doc-formats]\njava = \"javadoc\"\n")?, [(4, 15)]);
    Ok(())
}
