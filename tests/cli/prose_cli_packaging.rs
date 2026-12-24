// SPDX-License-Identifier: MIT
//! This file tests the findings of the rules of prose end to end, and the documents of the repository.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use regex::Regex;
use serde_json::Value;

use crate::harness::{
    CliRun, PHRASAL, TestResult, git_init, parse_findings, parse_json, path_as_str, repository_root, run_check,
    run_cli, run_cli_full, write_file, write_files,
};

/// No module of the rules of prose defines these built-in rules.
const BUILTIN_RULES: &[&str] = &[
    "aligned",
    "ascii",
    "banner",
    "british",
    "code-like-comment",
    "cpp-line-comment",
    "marker-space",
    "comment-annotation",
    "empty-comment",
    "capital-start",
    "exception-reason",
    "fragment",
    "inline-html",
    "javadoc-markdown-in-html",
    "ambiguous-sentence-boundary",
    "line-length",
    "malformed-doc-comment",
    "markdown-dialect",
    "modals",
    "nesting-depth",
    "one-sentence-per-line",
    "semicolon",
    "sentence",
    "sentence-length",
    "split-doc-comment",
    "suppression",
    "table",
    "unreadable",
    "unused-suppression",
];

const MIT_HEAD: &str = r#"# MIT License
#
# Copyright (c) 2026 Someone
#
# Permission is hereby granted, free of charge, to any person obtaining a copy
# of this software and associated documentation files (the "Software"), to deal
# in the Software without restriction, including without limitation the rights
# to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
# copies of the Software, and to permit persons to whom the Software is
# furnished to do so, subject to the following conditions:
#
# The above copyright notice and this permission notice shall be included in all
# copies or substantial portions of the Software.
#
# THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
# IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
# FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
# AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
# LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
# OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
# SOFTWARE.

x = 1
"#;

const APACHE_HEAD: &str = r#"// Copyright 2026 Someone
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

int x;
"#;

const MIT_BLOCK: &str = r"(?s)MIT License.*?DEALINGS IN\s+THE\s+SOFTWARE\.";
const APACHE_BLOCK: &str = r"(?s)Licensed under the Apache License.*?limitations under the License\.";
const COPYRIGHT_LINE: &str = r"Copyright (\(c\) )?\d{4}.*";

struct LintRun {
    temp_dir: tempfile::TempDir,
    run: CliRun,
}

/// Writes `files` into a new Git repository and runs `check` with `args`.
fn lint(files: &[(&str, &str)], args: &[&str]) -> TestResult<LintRun> {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_files(temp_dir.path(), files)?;
    let run = run_check(temp_dir.path(), args)?;
    Ok(LintRun { temp_dir, run })
}

/// Runs `check-msg` on `text` in a new Git repository.
fn check_msg(text: &str, args: &[&str]) -> TestResult<CliRun> {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_file(temp_dir.path(), "msg.txt", text)?;
    let mut full_args = vec!["check-msg", "msg.txt"];
    full_args.extend_from_slice(args);
    run_cli(temp_dir.path(), &full_args)
}

fn parse_line_numbers_and_columns(stdout: &str) -> TestResult<Vec<(usize, usize)>> {
    Ok(parse_findings(stdout)?.into_iter().map(|finding| (finding.line_number, finding.column)).collect())
}

/// Returns the listed rules that no built-in list names, which are the rules of prose.
fn prose_rule_ids() -> TestResult<BTreeSet<String>> {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    let listed = listed_rules(temp_dir.path())?;
    Ok(listed.into_iter().filter(|rule| !BUILTIN_RULES.contains(&rule.as_str())).collect())
}

/// Returns the rule IDs that `tersely rules` lists.
fn listed_rules(working_dir: &Path) -> TestResult<Vec<String>> {
    let run = run_cli(working_dir, &["rules"])?;
    assert_eq!(run.code, 0, "{}", run.stderr);
    Ok(run.stdout.lines().filter_map(|line| line.split(':').next()).map(str::to_string).collect())
}

/// Returns the rules whose directive `ignore[RULE]` the checker rejects as a `suppression` finding.
fn rejected_directives(rules: &[String]) -> TestResult<BTreeSet<String>> {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    let mut names = Vec::new();
    let mut rule_by_file_name = BTreeMap::new();
    for (index, rule) in rules.iter().enumerate() {
        let name = format!("d{index}.py");
        write_file(temp_dir.path(), &name, &format!("# tersely-ignore[{rule}]: the sample quotes a phrase.\n"))?;
        rule_by_file_name.insert(name.clone(), rule.clone());
        names.push(name);
    }
    let args: Vec<&str> = names.iter().map(String::as_str).collect();
    let run = run_check(temp_dir.path(), &args)?;
    let mut rejected = BTreeSet::new();
    for finding in parse_findings(&run.stdout)? {
        if finding.rule == "suppression" {
            rejected.insert(
                rule_by_file_name.get(&finding.path).ok_or_else(|| format!("unknown path {}", finding.path))?.clone(),
            );
        }
    }
    Ok(rejected)
}

#[test]
fn clean_commit_message_strips_nothing_without_git() -> TestResult {
    // The trailer contains a modal verb, so a checker that reads the line reports it.
    let message = "feat: add x\n\nBody line.\n\nSigned-off-by: A should <a@b.c>\n";
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_file(temp_dir.path(), "msg.txt", message)?;
    let with_git = run_cli(temp_dir.path(), &["check-msg", "msg.txt"])?;
    assert_eq!((with_git.code, with_git.stdout.as_str()), (0, ""), "{}", with_git.stderr);

    let no_git = tempfile::tempdir()?;
    let run = run_cli_full(temp_dir.path(), &["check-msg", "msg.txt"], None, &[("PATH", path_as_str(no_git.path())?)])?;
    assert_eq!(run.code, 1, "{}", run.stderr);
    let findings = parse_findings(&run.stdout)?;
    assert_eq!(
        findings.iter().map(|finding| (finding.line_number, finding.rule.as_str())).collect::<Vec<_>>(),
        [(5, "modals")]
    );
    Ok(())
}

#[test]
fn the_json_format_lists_the_findings() -> TestResult {
    let run = check_msg(
        "feat: add x\n\nThe file is read by the loader.\n",
        &["--format", "json", "--min-severity", "suggestion"],
    )?;
    let value = parse_json(&run.stdout)?;
    let list = value.as_array().ok_or("the JSON output is not a list")?;
    let rules: Vec<&str> = list.iter().filter_map(|item| item["rule"].as_str()).collect();
    assert_eq!(rules, ["passive-voice"], "{}", run.stdout);
    assert_eq!(list.len(), 1);
    Ok(())
}

#[test]
fn each_character_preserves_its_source_place() -> TestResult {
    // The text of the comment after code starts at column 10, and the text of the comment on its own line at column 3.
    let run = lint(
        &[("a.py", "x = 1  # Do not leave out a step.\ny = 2\n# Do not leave out a step.\n")],
        &["--select", "phrasal-verbs"],
    )?
    .run;
    assert_eq!(parse_line_numbers_and_columns(&run.stdout)?, [(1, 17), (3, 10)], "{}", run.stdout);

    // Each line of a block comment preserves its own column through the `*` of its continuation.
    let run = lint(
        &[
            ("a.cpp", "int x;  /* Do not leave out\n   * a step. */\n"),
            ("b.cpp", "int x;  /* Do\n   * not leave out a step. */\n"),
        ],
        &["--select", "phrasal-verbs"],
    )?
    .run;
    let findings = parse_findings(&run.stdout)?;
    let reported_positions: Vec<(&str, usize, usize)> =
        findings.iter().map(|finding| (finding.path.as_str(), finding.line_number, finding.column)).collect();
    assert_eq!(reported_positions, [("a.cpp", 1, 19), ("b.cpp", 2, 10)], "{}", run.stdout);

    // A bold lead receives the same sentence rules in Markdown and in a comment.
    let second = "Use the diff of the change, and keep each file and each range of lines of the scope in one list.";
    let md = format!("- **Collect the scope.** {second}\n");
    let py = format!("x = 1\n# **Collect it.** {second}\n");
    let run =
        lint(&[("a.md", &md), ("a.py", &py)], &["--select", "one-sentence-per-line,sentence-length", "a.md", "a.py"])?
            .run;
    let reported: Vec<(String, String)> =
        parse_findings(&run.stdout)?.into_iter().map(|finding| (finding.path, finding.rule)).collect();
    assert_eq!(
        reported,
        [
            ("a.md".to_string(), "one-sentence-per-line".to_string()),
            ("a.py".to_string(), "one-sentence-per-line".to_string())
        ]
    );
    Ok(())
}

#[test]
fn a_rule_reads_each_block_alone_so_no_pattern_matches_across_blocks() -> TestResult {
    // If a rule reads both blocks as one text, `hand` and `over` join across the blank line as a phrasal verb.
    let run = lint(&[("a.md", "## Take the entity at hand\n\nA loop over the rows reads it.\n")], &["a.md"])?.run;
    assert!(!run.stdout.contains("phrasal-verbs"), "{}", run.stdout);
    Ok(())
}

#[test]
fn the_column_of_an_alert_is_the_column_of_the_match_in_the_source() -> TestResult {
    let text = concat!(
        "# Do not leave out a step.\n",
        "x = 1  # Do not leave out a step.\n",
        "def f():\n",
        "    \"\"\"Do not leave out a step.\"\"\"\n",
        "    # A `code` span, then leave out.\n",
        "        # Do not leave out a step.\n",
        "é = 1  # Do not leave out a step.\n",
    );
    // Without a style of Python, a docstring is a string and not a comment, so the configuration names a style.
    let config = ("pyproject.toml", "[tool.tersely.doc-formats]\npython = \"google\"\n");
    let run = lint(&[("a.py", text), config], &["--select", "phrasal-verbs"])?.run;
    let findings = parse_findings(&run.stdout)?;
    assert_eq!(
        findings.iter().map(|finding| finding.line_number).collect::<Vec<_>>(),
        [1, 2, 4, 5, 6, 7],
        "{}",
        run.stdout
    );
    let lines: Vec<&str> = text.lines().collect();
    for finding in &findings {
        let matched: String =
            lines[finding.line_number - 1].chars().skip(finding.column - 1).take("leave out".len()).collect();
        assert_eq!(matched, "leave out", "line {}", finding.line_number);
    }
    Ok(())
}

#[test]
fn a_finding_of_prose_has_the_rule_id_the_path_and_the_line_of_the_source() -> TestResult {
    let run = lint(&[("a.py", "x = 1\ny = 2\nz = 3  # Do not leave out a step.\n")], &[])?.run;
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(run.stdout.lines().collect::<Vec<_>>(), [format!("a.py:3:17: error: [phrasal-verbs] {PHRASAL}")]);
    Ok(())
}

#[test]
fn the_mark_of_a_missing_reason_is_its_only_finding_and_select_lists_it() -> TestResult {
    let mark = "THE IMPLEMENTATION BELOW IS NON-OBVIOUS AND NEEDS A COMMENT EXPLAINING THE RATIONALE.";
    let text = format!("struct A {{\n  // {mark}\n  // Returns the row of the key.\n  int row(int key);\n}};\n");
    let LintRun { temp_dir, run } =
        lint(&[("a.cpp", text.as_str()), ("b.cpp", "int x;\n")], &["--min-severity", "suggestion"])?;
    assert_eq!(run.code, 0, "{}", run.stderr);
    let message = "The code below needs a comment that states the reason for its implementation.";
    assert_eq!(run.stdout.lines().collect::<Vec<_>>(), [format!("a.cpp:2:6: warning: [needs-rationale] {message}")]);
    let selected = run_check(temp_dir.path(), &["--select", "needs-rationale"])?;
    assert_eq!(selected.stdout, run.stdout);

    let wrapped = mark.replace(" A COMMENT", "\n  // A COMMENT");
    write_file(temp_dir.path(), "a.cpp", &text.replace(mark, &wrapped))?;
    let selected = run_check(temp_dir.path(), &["--select", "needs-rationale"])?;
    assert_eq!(selected.stdout, run.stdout);
    Ok(())
}

#[test]
fn backticks_code_and_license_lines_are_not_checked() -> TestResult {
    let text = concat!(
        "# SPDX-License-Identifier: MIT\n",
        "# Do not `leave out` a step.\n",
        "# ```\n",
        "# leave out a step\n",
        "# ```\n",
        "x = 1  # noqa: E501 Do not read this.\n",
    );
    let run = lint(&[("a.py", text)], &[])?.run;
    assert_eq!(run.code, 0, "{}", run.stdout);
    // The test names no style for Python, so the only line of stderr is the note about it.
    let note = "note: the check read each comment of `python` as a plain comment:";
    assert!(run.stderr.lines().all(|line| line.starts_with(note)), "{}", run.stderr);
    Ok(())
}

#[test]
fn the_text_in_double_quotes_is_prose() -> TestResult {
    let run = lint(&[("a.py", "x = 1\n# Do not \"leave out\" a step.\n")], &[])?.run;
    let rules: Vec<String> = parse_findings(&run.stdout)?.into_iter().map(|item| item.rule).collect();
    assert_eq!(rules, ["phrasal-verbs"], "{}", run.stdout);
    Ok(())
}

#[test]
fn a_block_ignore_skips_a_license_header_for_the_structural_checks_and_for_the_rules_of_prose() -> TestResult {
    // The semicolon is a structural finding, and `leave out` is a finding of prose.
    let head = "# Permission; you may leave out this notice.\n# The authors; and so on.\nx = 1\n";
    let run = lint(&[("a.py", head)], &[])?.run;
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(run.stdout.contains("[phrasal-verbs]"), "{}", run.stdout);
    assert!(run.stdout.contains("[semicolon]"), "{}", run.stdout);

    let config = "block-ignores = ['(?s)Permission.*authors.*?\\.']\n";
    let run = lint(&[("a.py", head), (".tersely.toml", config)], &[])?.run;
    assert_eq!((run.code, run.stdout.as_str(), run.stderr.as_str()), (0, "", ""));
    Ok(())
}

#[test]
fn a_license_header_has_findings_without_config_and_none_with_the_block_ignore() -> TestResult {
    for (name, head, block) in [("a.py", MIT_HEAD, MIT_BLOCK), ("a.cpp", APACHE_HEAD, APACHE_BLOCK)] {
        let run = lint(&[(name, head)], &[])?.run;
        assert_eq!(run.code, 1, "{name}: {}", run.stdout);

        let config = format!("block-ignores = ['{block}']\ntoken-ignores = ['{COPYRIGHT_LINE}']\n");
        let run = lint(&[(name, head), (".tersely.toml", &config)], &[])?.run;
        assert_eq!((run.code, run.stdout.as_str(), run.stderr.as_str()), (0, "", ""), "{name}");
    }
    Ok(())
}

#[test]
fn the_rules_of_prose_are_known_to_directives_and_the_configuration() -> TestResult {
    let prose_rules: Vec<String> = prose_rule_ids()?.into_iter().collect();
    assert!(prose_rules.len() > 10, "{prose_rules:?}");
    assert_eq!(rejected_directives(&prose_rules)?, BTreeSet::new());
    let unknown = ["NoSuchRule".to_string()];
    assert_eq!(rejected_directives(&unknown)?, BTreeSet::from(["NoSuchRule".to_string()]));

    let severities: Vec<String> = prose_rules.iter().map(|rule| format!("{rule} = \"warning\"")).collect();
    let run = lint(&[(".tersely.toml", &format!("severity = {{{}}}\n", severities.join(", ")))], &[])?.run;
    assert_ne!(run.code, 2, "{}", run.stderr);
    let run = lint(&[(".tersely.toml", "severity = {NoSuchRule = \"warning\"}\n")], &[])?.run;
    assert_eq!(run.code, 2, "{}", run.stderr);
    Ok(())
}

#[test]
fn check_skips_the_files_that_exclude_names() -> TestResult {
    let files = [
        ("README.md", "Text.\n"),
        ("docs/guide.md", "Text.\n"),
        ("docs/LICENSE.md", "Text.\n"),
        ("LICENSE", "Text.\n"),
    ];
    let shown_files_for = |dir: &Path, args: &[&str]| -> TestResult<Vec<String>> {
        let mut full_args = vec!["--show-files"];
        full_args.extend_from_slice(args);
        let run = run_check(dir, &full_args)?;
        assert_eq!(run.code, 0, "{}", run.stderr);
        let mut paths: Vec<String> = run.stdout.lines().map(str::to_string).collect();
        paths.sort();
        Ok(paths)
    };
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_files(temp_dir.path(), &files)?;
    assert_eq!(shown_files_for(temp_dir.path(), &["--exclude", "*LICENSE*"])?, ["README.md", "docs/guide.md"]);
    assert_eq!(shown_files_for(temp_dir.path(), &["--exclude", "*LICENSE*", "docs"])?, ["docs/guide.md"]);

    write_file(temp_dir.path(), ".tersely.toml", "exclude = [\"*LICENSE*\"]\n")?;
    assert_eq!(shown_files_for(temp_dir.path(), &[])?, [".tersely.toml", "README.md", "docs/guide.md"]);
    assert_eq!(shown_files_for(temp_dir.path(), &["docs"])?, ["docs/guide.md"]);
    Ok(())
}

#[test]
fn directives_and_the_configuration_accept_the_names_of_the_rules_of_prose() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    let listed = listed_rules(temp_dir.path())?;
    assert_eq!(rejected_directives(&listed)?, BTreeSet::from(["suppression".to_string(), "unreadable".to_string()]));

    let others: Vec<String> = listed
        .iter()
        .filter(|rule| !["suppression", "unreadable"].contains(&rule.as_str()))
        .map(|rule| format!("{rule} = \"suggestion\""))
        .collect();
    let accepted_run = lint(&[(".tersely.toml", &format!("severity = {{{}}}\n", others.join(", ")))], &[])?.run;
    assert_eq!(accepted_run.code, 0, "{}", accepted_run.stderr);
    for rule in ["suppression", "unreadable"] {
        let refused_run = lint(&[(".tersely.toml", &format!("severity = {{{rule} = \"suggestion\"}}\n"))], &[])?.run;
        assert_eq!(refused_run.code, 2, "{}", refused_run.stderr);
    }
    Ok(())
}

#[test]
fn rules_prints_each_rule_with_its_severity_and_exits_zero() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    let run = run_cli(temp_dir.path(), &["rules"])?;
    assert_eq!((run.code, run.stderr.as_str()), (0, ""));
    let listed: Vec<String> =
        run.stdout.lines().filter_map(|line| line.split(':').next()).map(str::to_string).collect();
    let mut sorted = listed.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(listed, sorted);
    for rule in BUILTIN_RULES {
        assert!(listed.contains(&(*rule).to_string()), "{rule}");
    }
    let ids: Vec<&str> = listed.iter().map(String::as_str).collect();
    let detail_run = run_cli(
        temp_dir.path(),
        &ids.iter().fold(vec!["rules"], |mut args, id| {
            args.push(id);
            args
        }),
    )?;
    assert_eq!(detail_run.code, 0, "{}", detail_run.stderr);
    let header_regex = Regex::new(r"(?m)^# `([\w-]+)`\n\n.+\n\nThe default severity is `(\w+)`\.$")?;
    let defaults: BTreeMap<String, String> = header_regex
        .captures_iter(&detail_run.stdout)
        .map(|captures| (captures[1].to_string(), captures[2].to_string()))
        .collect();
    assert_eq!(defaults.len(), listed.len(), "{}", detail_run.stdout);

    for line in run.stdout.lines() {
        let mut parts = line.splitn(3, ": ");
        let (rule, severity, description) = (
            parts.next().ok_or("missing rule")?,
            parts.next().ok_or("missing severity")?,
            parts.next().ok_or("missing description")?,
        );
        assert_eq!(Some(severity), defaults.get(rule).map(String::as_str), "{line}");
        assert!(!description.trim().is_empty(), "{line}");
    }
    Ok(())
}

/// Returns the pages in the folder `section` of `docs/`, concatenated as one text.
fn section_text(section: &str) -> TestResult<String> {
    let mut text = String::new();
    for entry in fs::read_dir(repository_root().join("docs").join(section))? {
        let path = entry?.path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("md") {
            text.push('\n');
            text.push_str(&fs::read_to_string(path)?);
        }
    }
    Ok(text)
}

/// Returns the README and the documents of `docs/`, except those of `docs/dev/`, concatenated as one text.
fn documents_text() -> TestResult<String> {
    let mut text = fs::read_to_string(repository_root().join("README.md"))?;
    for section in ["", "concepts", "configuration", "formats", "guides", "reference", "rules"] {
        text.push_str(&section_text(section)?);
    }
    Ok(text)
}

#[test]
fn the_documents_name_each_option_of_each_command() -> TestResult {
    let docs_text = documents_text()?;
    let temp_dir = tempfile::tempdir()?;
    let option_regex = Regex::new(r"(?:^|[^\w-])(--[a-z][a-z-]+)")?;
    for command in ["check", "rules", "init", "check-msg"] {
        let run = run_cli(temp_dir.path(), &[command, "--help"])?;
        assert_eq!(run.code, 0, "{command}: {}", run.stderr);
        let options: BTreeSet<String> = option_regex
            .captures_iter(&run.stdout)
            .map(|captures| captures[1].to_string())
            .filter(|flag| flag != "--help")
            .collect();
        assert!(!options.is_empty(), "{command}");
        for flag in options {
            assert!(docs_text.contains(&format!("`{flag}")), "{command} {flag}");
        }
    }
    Ok(())
}

#[test]
fn the_documents_name_each_key_rule_directive_and_format() -> TestResult {
    let docs_text = documents_text()?;
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;

    // The error of an unknown key lists the keys, and the error of an unknown directive lists the directive kinds.
    write_files(
        temp_dir.path(),
        &[(".tersely.toml", "nosuchkey = 1\n"), ("a.py", "# tersely-bogus[modals]: a reason here.\n")],
    )?;
    let key_run = run_check(temp_dir.path(), &["a.py"])?;
    let keys_section =
        key_run.stderr.split_once("expected one of ").ok_or_else(|| format!("no key list: {}", key_run.stderr))?.1;
    let keys: Vec<&str> =
        keys_section.lines().next().unwrap_or("").split(", ").map(|key| key.trim_matches('`')).collect();
    assert!(keys.len() > 10, "{keys:?}");
    fs::remove_file(temp_dir.path().join(".tersely.toml"))?;
    let directive_run = run_check(temp_dir.path(), &["a.py"])?;
    let kinds_section =
        directive_run.stdout.split_once("use ").ok_or_else(|| format!("no kind list: {}", directive_run.stdout))?.1;
    let kinds: Vec<&str> = kinds_section.trim().split(", ").collect();
    assert!(kinds.len() >= 5, "{kinds:?}");

    let help_run = run_cli(temp_dir.path(), &["check", "--help"])?;
    let after_format = help_run.stdout.split_once("--format <FORMAT>").ok_or("no --format option")?.1;
    let possible_values = after_format.split_once("[possible values: ").ok_or("no format values")?.1;
    let formats: Vec<&str> = possible_values.split_once(']').ok_or("no format list end")?.0.split(", ").collect();
    assert!(formats.contains(&"json"), "{formats:?}");

    let mut expected_texts: Vec<String> = keys.iter().map(|key| format!("\n## `{key}`\n")).collect();
    expected_texts.extend(listed_rules(temp_dir.path())?.iter().map(|rule| format!("`{rule}`")));
    expected_texts
        .extend(formats.iter().filter(|format| **format != "text").map(|format| format!("`--format {format}`")));
    for expected_text in expected_texts {
        assert!(docs_text.contains(&expected_text), "{expected_text}");
    }
    for kind in kinds {
        let pattern = Regex::new(&format!("`{}(\\[|`)", regex::escape(kind)))?;
        assert!(pattern.is_match(&docs_text), "directive {kind}");
    }
    Ok(())
}

#[test]
fn the_documents_name_each_kind_of_file_that_tersely_reads() -> TestResult {
    let root = repository_root();
    let page = fs::read_to_string(root.join("docs/reference/files.md"))?;

    let source = fs::read_to_string(root.join("src/parse/kind.rs"))?;
    let kinds_start = source.find("static KINDS").ok_or("no KINDS")?;
    let kinds_end = kinds_start + source[kinds_start..].find("\n];").ok_or("no end of KINDS")?;
    let kinds_slice = &source[kinds_start..kinds_end];
    let list_regex = Regex::new(r#"&\[((?:"[^"]*",?\s*)+)\]"#)?;
    let string_regex = Regex::new(r#""([^"]*)""#)?;
    let id_regex = Regex::new(r#"(?:kind_entry|code_entry|scanned_entry)\(\s*"([^"]+)""#)?;
    let mut patterns: BTreeSet<String> = BTreeSet::from(["*.py".to_string()]);
    for captures in list_regex.captures_iter(kinds_slice) {
        for item in string_regex.captures_iter(&captures[1]) {
            patterns.insert(item[1].to_string());
        }
    }
    let ids: BTreeSet<String> = id_regex.captures_iter(kinds_slice).map(|captures| captures[1].to_string()).collect();
    assert!(patterns.len() > 40, "{patterns:?}");
    assert!(ids.len() > 30, "{ids:?}");
    for pattern in patterns {
        let without_dir = pattern.strip_prefix("*/").unwrap_or(&pattern);
        let display_pattern = without_dir.strip_prefix('*').unwrap_or(without_dir);
        assert!(page.contains(display_pattern), "{pattern}");
    }
    for id in ids {
        assert!(page.contains(&format!("`{id}`")), "missing language ID {id}");
    }
    Ok(())
}

/// Returns the words of the documents for `default`, or `None` for a setting without a default value.
fn documented_default(default: &Value) -> Option<String> {
    match default {
        Value::Array(items) if items.is_empty() => Some("an empty list".to_string()),
        // `doc_formats` contains each language, with `null` for one without a format.
        Value::Object(value_by_key) if value_by_key.values().all(Value::is_null) => Some("an empty table".to_string()),
        Value::String(text) if text.is_empty() => None,
        Value::Null => None,
        Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) | Value::Object(_) => {
            Some(format!("`{default}`"))
        }
    }
}

/// `--show-settings` prints the value of these keys as a part of another key, or under other names.
const KEYS_WITHOUT_SHOWN_VALUE: [&str; 5] =
    ["doc-comments", "extend", "extend-associations", "extend-per-file-severity", "rst"];

#[test]
fn the_documents_state_the_default_of_each_setting() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    let run = run_check(temp_dir.path(), &["--isolated", "--show-settings"])?;
    let default_settings = parse_json(&run.stdout)?;
    let config_text = section_text("configuration")?;
    // The first part is the text before the first setting.
    for setting_text in config_text.split("\n## `").skip(1) {
        let (key, description) = setting_text.split_once('`').ok_or("unterminated heading")?;
        let Some(default) = default_settings.get(key.replace('-', "_")) else {
            assert!(KEYS_WITHOUT_SHOWN_VALUE.contains(&key), "{key} is not in the shown settings");
            continue;
        };
        match documented_default(default) {
            Some(words) => assert!(description.contains(&format!("the default is {words}")), "{key}: {words}"),
            None => assert!(!description.contains("default is"), "{key} has no default value"),
        }
    }
    Ok(())
}

#[test]
fn tersely_accepts_each_configuration_that_the_documents_show() -> TestResult {
    let docs_text = documents_text()?;
    let example_regex = Regex::new(r"(?ms)^```toml\n(.*?)^```$")?;
    let examples: Vec<&str> =
        example_regex.captures_iter(&docs_text).filter_map(|captures| captures.get(1)).map(|it| it.as_str()).collect();
    assert!(!examples.is_empty(), "no TOML example");
    for example in examples {
        let temp_dir = tempfile::tempdir()?;
        let config_name = if example.contains("[tool.tersely") { "pyproject.toml" } else { ".tersely.toml" };
        // The example of `extend` names the configuration of the parent folder.
        write_files(
            temp_dir.path(),
            &[
                (".tersely.toml", ""),
                (&format!("project/{config_name}"), example),
                ("project/a.md", "Read the file.\n"),
            ],
        )?;
        let run = run_check(&temp_dir.path().join("project"), &["a.md"])?;
        assert_eq!((run.code, run.stderr.as_str()), (0, ""), "{example}");
    }
    Ok(())
}
