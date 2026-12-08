// SPDX-License-Identifier: MIT
//! Runs end-to-end tests for Vale findings, the Vale setup, and the documents and manifests of the repository.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use regex::Regex;

use crate::common::{
    PHRASAL, TestResult, git_init, parse_findings, parse_json, path_str, repo_root, run_check, run_cli, run_cli_full,
    write_file, write_files,
};

/// The built-in rules, which no rule file of Vale defines.
const BUILTIN_RULES: &[&str] = &[
    "Aligned",
    "Ascii",
    "Banner",
    "British",
    "CommentedOutCode",
    "CppLineComment",
    "ExceptionReason",
    "Fragment",
    "LineBreak",
    "LineLength",
    "Modals",
    "OneSentencePerLine",
    "Semicolon",
    "Sentence",
    "SentenceLength",
    "Suppression",
    "UnusedSuppression",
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

/// Writes `files` into a new Git repository and runs `check` with `args`.
fn lint(files: &[(&str, &str)], args: &[&str]) -> TestResult<(tempfile::TempDir, crate::common::CliRun)> {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_files(tmp.path(), files)?;
    let proc = run_check(tmp.path(), args)?;
    Ok((tmp, proc))
}

/// Runs `check-msg` on `text` in a new Git repository.
fn check_msg(text: &str, args: &[&str]) -> TestResult<crate::common::CliRun> {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_file(tmp.path(), "msg.txt", text)?;
    let mut full = vec!["check-msg", "msg.txt"];
    full.extend_from_slice(args);
    run_cli(tmp.path(), &full)
}

/// Returns the place `(line, column)` of each finding of `stdout`.
fn places(stdout: &str) -> TestResult<Vec<(usize, usize)>> {
    Ok(parse_findings(stdout)?.into_iter().map(|found| (found.line, found.column)).collect())
}

fn vale_rule_files(root: &Path) -> TestResult<BTreeSet<String>> {
    let mut stems = BTreeSet::new();
    for entry in fs::read_dir(root.join("vale/Tersely"))? {
        let path = entry?.path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("yml")
            && let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
        {
            stems.insert(stem.to_string());
        }
    }
    Ok(stems)
}

/// Returns the Vale rules: the rule files less the aliases, and `Terms`.
fn vale_rule_ids(root: &Path) -> TestResult<BTreeSet<String>> {
    let mut rules = vale_rule_files(root)?;
    rules.remove("PassiveGet");
    rules.insert("Terms".to_string());
    Ok(rules)
}

/// Returns the rule IDs that `tersely rules` lists.
fn listed_rules(cwd: &Path) -> TestResult<Vec<String>> {
    let proc = run_cli(cwd, &["rules"])?;
    assert_eq!(proc.code, 0, "{}", proc.stderr);
    Ok(proc.stdout.lines().filter_map(|line| line.split(':').next()).map(str::to_string).collect())
}

/// Returns the rules whose directive `ignore[RULE]` the checker rejects as a `Suppression` finding.
fn rejected_directives(rules: &[String]) -> TestResult<BTreeSet<String>> {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    let mut names = Vec::new();
    let mut by_name = BTreeMap::new();
    for (index, rule) in rules.iter().enumerate() {
        let name = format!("d{index}.py");
        write_file(tmp.path(), &name, &format!("# tersely: ignore[{rule}] the sample quotes a phrase\n"))?;
        by_name.insert(name.clone(), rule.clone());
        names.push(name);
    }
    let args: Vec<&str> = names.iter().map(String::as_str).collect();
    let proc = run_check(tmp.path(), &args)?;
    let mut rejected = BTreeSet::new();
    for found in parse_findings(&proc.stdout)? {
        if found.rule == "Suppression" {
            rejected.insert(by_name.get(&found.path).ok_or_else(|| format!("unknown path {}", found.path))?.clone());
        }
    }
    Ok(rejected)
}

#[test]
fn clean_commit_message_strips_nothing_without_git() -> TestResult {
    // The trailer holds a modal verb, so a checker that reads the line reports it.
    let message = "feat: add x\n\nBody line.\n\nSigned-off-by: A should <a@b.c>\n";
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_file(tmp.path(), "msg.txt", message)?;
    let with_git = run_cli(tmp.path(), &["check-msg", "msg.txt"])?;
    assert_eq!((with_git.code, with_git.stdout.as_str()), (0, ""), "{}", with_git.stderr);

    let no_git = tempfile::tempdir()?;
    let proc = run_cli_full(tmp.path(), &["check-msg", "msg.txt"], None, &[("PATH", path_str(no_git.path())?)])?;
    assert_eq!(proc.code, 1, "{}", proc.stderr);
    let found = parse_findings(&proc.stdout)?;
    assert_eq!(found.iter().map(|item| (item.line, item.rule.as_str())).collect::<Vec<_>>(), [(5, "Modals")]);
    Ok(())
}

#[test]
fn the_json_format_lists_the_findings() -> TestResult {
    let proc = check_msg("feat: add x\n\nThe file is read by the loader.\n", &["--format", "json"])?;
    let value = parse_json(&proc.stdout)?;
    let list = value.as_array().ok_or("the JSON output is not a list")?;
    let rules: Vec<&str> = list.iter().filter_map(|item| item["rule"].as_str()).collect();
    assert_eq!(rules, ["PassiveVoice"], "{}", proc.stdout);
    assert_eq!(list.len(), 1);
    Ok(())
}

#[test]
fn each_character_keeps_its_source_place() -> TestResult {
    // A trailing comment after code starts at column 10, and a line comment at column 3.
    let (_tmp, proc) = lint(
        &[("a.py", "x = 1  # Do not leave out a step.\ny = 2\n# Do not leave out a step.\n")],
        &["--select", "PhrasalVerbs"],
    )?;
    assert_eq!(places(&proc.stdout)?, [(1, 17), (3, 10)], "{}", proc.stdout);

    // Each line of a block comment keeps its own column through the `*` of its continuation.
    let (_tmp, proc) = lint(
        &[
            ("a.cpp", "int x;  /* Do not leave out\n   * a step. */\n"),
            ("b.cpp", "int x;  /* Do\n   * not leave out a step. */\n"),
        ],
        &["--select", "PhrasalVerbs"],
    )?;
    let found = parse_findings(&proc.stdout)?;
    let got: Vec<(&str, usize, usize)> =
        found.iter().map(|item| (item.path.as_str(), item.line, item.column)).collect();
    assert_eq!(got, [("a.cpp", 1, 19), ("b.cpp", 2, 10)], "{}", proc.stdout);

    // A bold lead gets the same sentence rules in Markdown and in a comment.
    let second = "Use the diff of the change, and keep each file and each range of lines of the scope in one list.";
    let md = format!("- **Collect the scope.** {second}\n");
    let py = format!("x = 1\n# **Collect it.** {second}\n");
    let (_tmp, proc) =
        lint(&[("a.md", &md), ("a.py", &py)], &["--select", "OneSentencePerLine,SentenceLength", "a.md", "a.py"])?;
    let found: Vec<(String, String)> =
        parse_findings(&proc.stdout)?.into_iter().map(|item| (item.path, item.rule)).collect();
    assert_eq!(
        found,
        [
            ("a.md".to_string(), "OneSentencePerLine".to_string()),
            ("a.py".to_string(), "OneSentencePerLine".to_string())
        ]
    );
    Ok(())
}

#[test]
fn vale_reads_each_block_alone_so_no_pattern_matches_across_blocks() -> TestResult {
    // Read as one text, `hand` and `over` join across the blank line, as a phrasal verb.
    let (_tmp, proc) = lint(&[("a.md", "## Take the entity at hand\n\nA loop over the rows reads it.\n")], &["a.md"])?;
    assert!(!proc.stdout.contains("PhrasalVerbs"), "{}", proc.stdout);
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
    let (_tmp, proc) = lint(&[("a.py", text)], &["--select", "PhrasalVerbs"])?;
    let found = parse_findings(&proc.stdout)?;
    assert_eq!(found.iter().map(|item| item.line).collect::<Vec<_>>(), [1, 2, 4, 5, 6, 7], "{}", proc.stdout);
    let lines: Vec<&str> = text.lines().collect();
    for item in &found {
        let matched: String = lines[item.line - 1].chars().skip(item.column - 1).take("leave out".len()).collect();
        assert_eq!(matched, "leave out", "line {}", item.line);
    }
    Ok(())
}

#[test]
fn a_vale_finding_has_the_rule_id_the_path_and_the_line_of_the_source() -> TestResult {
    let (_tmp, proc) = lint(&[("a.py", "x = 1\ny = 2\nz = 3  # Do not leave out a step.\n")], &[])?;
    assert_eq!(proc.code, 1, "{}", proc.stderr);
    assert_eq!(proc.stdout.lines().collect::<Vec<_>>(), [format!("a.py:3:17: error: [PhrasalVerbs] {PHRASAL}")]);
    Ok(())
}

#[test]
fn the_mark_of_a_missing_reason_is_its_only_finding_and_select_lists_it() -> TestResult {
    let mark = "THE IMPLEMENTATION BELOW IS NON-OBVIOUS AND NEEDS A COMMENT EXPLAINING THE RATIONALE.";
    let text = format!("struct A {{\n  // {mark}\n  // Returns the row of the key.\n  int row(int key);\n}};\n");
    let (tmp, proc) = lint(&[("a.cpp", text.as_str()), ("b.cpp", "int x;\n")], &["--min-severity", "suggestion"])?;
    assert_eq!(proc.code, 0, "{}", proc.stderr);
    let message = "The code below needs a comment that gives the reason for its implementation.";
    assert_eq!(proc.stdout.lines().collect::<Vec<_>>(), [format!("a.cpp:2:6: warning: [NeedsRationale] {message}")]);
    let selected = run_check(tmp.path(), &["--select", "NeedsRationale"])?;
    assert_eq!(selected.stdout, proc.stdout);

    let wrapped = mark.replace(" A COMMENT", "\n  // A COMMENT");
    write_file(tmp.path(), "a.cpp", &text.replace(mark, &wrapped))?;
    let selected = run_check(tmp.path(), &["--select", "NeedsRationale"])?;
    assert_eq!(selected.stdout, proc.stdout);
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
    let (_tmp, proc) = lint(&[("a.py", text)], &[])?;
    assert_eq!(proc.code, 0, "{}", proc.stdout);
    assert_eq!(proc.stderr, "");
    Ok(())
}

#[test]
fn vale_reads_the_text_in_double_quotes_as_prose() -> TestResult {
    let (_tmp, proc) = lint(&[("a.py", "x = 1\n# Do not \"leave out\" a step.\n")], &[])?;
    let rules: Vec<String> = parse_findings(&proc.stdout)?.into_iter().map(|item| item.rule).collect();
    assert_eq!(rules, ["PhrasalVerbs"], "{}", proc.stdout);
    Ok(())
}

#[test]
fn a_block_ignore_skips_a_license_header_for_the_structural_checks_and_for_vale() -> TestResult {
    // The semicolon is a structural finding, and `leave out` is a Vale finding.
    let head = "# Permission; you may leave out this notice.\n# The authors; and so on.\nx = 1\n";
    let (_tmp, proc) = lint(&[("a.py", head)], &[])?;
    assert_eq!(proc.code, 1, "{}", proc.stderr);
    assert!(proc.stdout.contains("[PhrasalVerbs]"), "{}", proc.stdout);
    assert!(proc.stdout.contains("[Semicolon]"), "{}", proc.stdout);

    let config = "block-ignores = ['(?s)Permission.*authors.*?\\.']\n";
    let (_tmp, proc) = lint(&[("a.py", head), (".tersely.toml", config)], &[])?;
    assert_eq!((proc.code, proc.stdout.as_str(), proc.stderr.as_str()), (0, "", ""));
    Ok(())
}

#[test]
fn a_license_header_has_findings_without_config_and_none_with_the_block_ignore() -> TestResult {
    for (name, head, block) in [("a.py", MIT_HEAD, MIT_BLOCK), ("a.cpp", APACHE_HEAD, APACHE_BLOCK)] {
        let (_tmp, proc) = lint(&[(name, head)], &[])?;
        assert_eq!(proc.code, 1, "{name}: {}", proc.stdout);

        let config = format!("block-ignores = ['{block}']\ntoken-ignores = ['{COPYRIGHT_LINE}']\n");
        let (_tmp, proc) = lint(&[(name, head), (".tersely.toml", &config)], &[])?;
        assert_eq!((proc.code, proc.stdout.as_str(), proc.stderr.as_str()), (0, "", ""), "{name}");
    }
    Ok(())
}

#[test]
fn the_vale_rules_are_known_to_directives_and_the_configuration() -> TestResult {
    let root = repo_root();
    let vale_rules: Vec<String> = vale_rule_ids(&root)?.into_iter().collect();
    assert!(vale_rules.len() > 10, "{vale_rules:?}");
    assert_eq!(rejected_directives(&vale_rules)?, BTreeSet::new());
    let unknown = ["NoSuchRule".to_string()];
    assert_eq!(rejected_directives(&unknown)?, BTreeSet::from(["NoSuchRule".to_string()]));

    let severities: Vec<String> = vale_rules.iter().map(|rule| format!("{rule} = \"warning\"")).collect();
    let (_tmp, proc) = lint(&[(".tersely.toml", &format!("severity = {{{}}}\n", severities.join(", ")))], &[])?;
    assert_ne!(proc.code, 2, "{}", proc.stderr);
    let (_tmp, proc) = lint(&[(".tersely.toml", "severity = {NoSuchRule = \"warning\"}\n")], &[])?;
    assert_eq!(proc.code, 2, "{}", proc.stderr);
    Ok(())
}

#[test]
fn check_leaves_out_the_files_that_exclude_names() -> TestResult {
    let files = [
        ("README.md", "Text.\n"),
        ("docs/guide.md", "Text.\n"),
        ("docs/LICENSE.md", "Text.\n"),
        ("LICENSE", "Text.\n"),
    ];
    let shown = |tmp: &Path, args: &[&str]| -> TestResult<Vec<String>> {
        let mut full = vec!["--show-files"];
        full.extend_from_slice(args);
        let proc = run_check(tmp, &full)?;
        assert_eq!(proc.code, 0, "{}", proc.stderr);
        let mut lines: Vec<String> = proc.stdout.lines().map(str::to_string).collect();
        lines.sort();
        Ok(lines)
    };
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_files(tmp.path(), &files)?;
    assert_eq!(shown(tmp.path(), &["--exclude", "*LICENSE*"])?, ["README.md", "docs/guide.md"]);
    assert_eq!(shown(tmp.path(), &["--exclude", "*LICENSE*", "docs"])?, ["docs/guide.md"]);

    write_file(tmp.path(), ".tersely.toml", "exclude = [\"*LICENSE*\"]\n")?;
    assert_eq!(shown(tmp.path(), &[])?, [".tersely.toml", "README.md", "docs/guide.md"]);
    assert_eq!(shown(tmp.path(), &["docs"])?, ["docs/guide.md"]);
    Ok(())
}

/// Finds the cache folder of the Vale rules that a run with `XDG_CACHE_HOME` set to `cache` unpacked.
/// Returns the one `StylesPath` that Tersely unpacked under `cache`.
fn unpacked_styles(cache: &Path) -> TestResult<PathBuf> {
    let mut found = Vec::new();
    for version in fs::read_dir(cache.join("tersely/vale"))? {
        for stamp in fs::read_dir(version?.path().join("styles"))? {
            found.push(stamp?.path());
        }
    }
    assert_eq!(found.len(), 1, "{found:?}");
    Ok(found.remove(0))
}

#[test]
fn install_rules_keeps_its_copy_and_leaves_the_copy_of_another_version() -> TestResult {
    let root = repo_root();
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_file(tmp.path(), "a.md", "Text.\n")?;
    let cache = tmp.path().join("cache");
    let env = [("XDG_CACHE_HOME", path_str(&cache)?)];
    let run = || run_cli_full(tmp.path(), &["check", "a.md"], None, &env);
    assert_eq!(run()?.code, 0);

    let styles = unpacked_styles(&cache)?;
    let rules = styles.join("Tersely");
    let source = fs::read_to_string(root.join("vale/Tersely/Ceremony.yml"))?;
    assert_eq!(fs::read_to_string(rules.join("Ceremony.yml"))?, source);

    let marker = rules.join("kept");
    fs::write(&marker, "")?;
    assert_eq!(run()?.code, 0);
    assert!(marker.is_file());

    // Another version of Tersely keeps its rules beside these, and neither run touches the other copy.
    let other = styles.with_file_name("0000000000000000").join("Tersely");
    fs::create_dir_all(&other)?;
    fs::write(other.join("Ceremony.yml"), "other\n")?;
    assert_eq!(run()?.code, 0);
    assert_eq!(fs::read_to_string(rules.join("Ceremony.yml"))?, source);
    assert!(marker.is_file());
    assert_eq!(fs::read_to_string(other.join("Ceremony.yml"))?, "other\n");
    Ok(())
}

#[test]
fn the_vale_cache_never_lands_in_the_checked_folder() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_file(tmp.path(), "a.md", "Text.\n")?;
    let output = std::process::Command::new(crate::common::rust_bin())
        .args(["check", "a.md"])
        .current_dir(tmp.path())
        .env_remove("HOME")
        .env_remove("XDG_CACHE_HOME")
        .env_remove("USERPROFILE")
        .env_remove("LOCALAPPDATA")
        .output()?;
    assert_eq!(output.status.code(), Some(0), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(!tmp.path().join(".cache").exists());
    Ok(())
}

#[test]
fn the_vale_rules_are_the_rule_files_less_the_aliases_and_no_rule_has_two_implementations() -> TestResult {
    // The listing holds each built-in rule once, and each Vale rule once under its own name.
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    let listed = listed_rules(tmp.path())?;
    let unique: BTreeSet<&String> = listed.iter().collect();
    assert_eq!(unique.len(), listed.len(), "{listed:?}");
    let vale = vale_rule_ids(&repo_root())?;
    assert!(!listed.contains(&"PassiveGet".to_string()));
    for rule in &vale {
        assert!(listed.contains(rule), "{rule}");
        let detail = run_cli(tmp.path(), &["rules", rule])?;
        assert!(detail.stdout.starts_with(&format!("{rule} (Vale, ")), "{rule}: {}", detail.stdout);
    }
    let builtin: Vec<&String> = listed.iter().filter(|rule| !vale.contains(*rule)).collect();
    for rule in builtin {
        let detail = run_cli(tmp.path(), &["rules", rule])?;
        assert!(detail.stdout.starts_with(&format!("{rule} (structural, ")), "{rule}: {}", detail.stdout);
    }
    Ok(())
}

#[test]
fn directives_and_the_configuration_take_the_names_of_the_vale_rules() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    let listed = listed_rules(tmp.path())?;
    // Each rule but `Suppression` takes a directive.
    assert_eq!(rejected_directives(&listed)?, BTreeSet::from(["Suppression".to_string()]));

    // The configuration takes the same names.
    let others: Vec<String> =
        listed.iter().filter(|rule| *rule != "Suppression").map(|rule| format!("\"{rule}\"")).collect();
    let (_tmp, accepted) = lint(&[(".tersely.toml", &format!("ignore = [{}]\n", others.join(", ")))], &[])?;
    assert_eq!(accepted.code, 0, "{}", accepted.stderr);
    let (_tmp, refused) = lint(&[(".tersely.toml", "ignore = [\"Suppression\"]\n")], &[])?;
    assert_eq!(refused.code, 2, "{}", refused.stderr);
    Ok(())
}

#[test]
fn rules_prints_each_rule_with_its_severity_and_exits_zero() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    let proc = run_cli(tmp.path(), &["rules"])?;
    assert_eq!((proc.code, proc.stderr.as_str()), (0, ""));
    let listed: Vec<String> =
        proc.stdout.lines().filter_map(|line| line.split(':').next()).map(str::to_string).collect();
    // The listing holds each built-in rule and each Vale rule once, in sorted order.
    // A Vale rule is a rule file of `vale/Tersely`, less an alias such as `PassiveGet`, plus `Terms`.
    let mut expected: Vec<String> = BUILTIN_RULES.iter().map(|rule| (*rule).to_string()).collect();
    for entry in fs::read_dir(repo_root().join("vale/Tersely"))? {
        let path = entry?.path();
        if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
            && path.extension().is_some_and(|ext| ext == "yml")
            && stem != "PassiveGet"
        {
            expected.push(stem.to_string());
        }
    }
    expected.push("Terms".to_string());
    expected.sort();
    assert_eq!(listed, expected);
    let ids: Vec<&str> = listed.iter().map(String::as_str).collect();
    let detail = run_cli(
        tmp.path(),
        &ids.iter().fold(vec!["rules"], |mut args, id| {
            args.push(id);
            args
        }),
    )?;
    assert_eq!(detail.code, 0, "{}", detail.stderr);
    let header = Regex::new(r"(?m)^(\w+) \((?:structural|Vale), (\w+)\)$")?;
    let defaults: BTreeMap<String, String> =
        header.captures_iter(&detail.stdout).map(|caps| (caps[1].to_string(), caps[2].to_string())).collect();
    assert_eq!(defaults.len(), listed.len(), "{}", detail.stdout);

    let level = Regex::new(r"(?m)^level:\s*(\w+)")?;
    for line in proc.stdout.lines() {
        let mut parts = line.splitn(3, ": ");
        let (rule, severity, description) = (
            parts.next().ok_or("missing rule")?,
            parts.next().ok_or("missing severity")?,
            parts.next().ok_or("missing description")?,
        );
        assert_eq!(Some(severity), defaults.get(rule).map(String::as_str), "{line}");
        assert!(!description.trim().is_empty(), "{line}");
        // A Vale rule takes its default severity from the `level` of its file.
        let file = repo_root().join(format!("vale/Tersely/{rule}.yml"));
        if let Ok(text) = fs::read_to_string(file) {
            let level = level.captures(&text).map_or("suggestion", |caps| caps.get(1).map_or("", |m| m.as_str()));
            assert_eq!(severity, level, "{line}");
        }
    }
    Ok(())
}

/// Holds the README and the documents of `docs/` as one text.
fn documents() -> TestResult<String> {
    let root = repo_root();
    let mut names = Vec::new();
    for entry in fs::read_dir(root.join("docs"))? {
        let path = entry?.path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("md") {
            names.push(path);
        }
    }
    names.sort();
    let mut all = fs::read_to_string(root.join("README.md"))?;
    for path in names {
        all.push('\n');
        all.push_str(&fs::read_to_string(path)?);
    }
    Ok(all)
}

#[test]
fn the_documents_name_each_option_of_each_command() -> TestResult {
    let documents = documents()?;
    let tmp = tempfile::tempdir()?;
    let option = Regex::new(r"(?:^|[^\w-])(--[a-z][a-z-]+)")?;
    for command in ["check", "rules", "init", "check-msg"] {
        let proc = run_cli(tmp.path(), &[command, "--help"])?;
        assert_eq!(proc.code, 0, "{command}: {}", proc.stderr);
        let options: BTreeSet<String> = option
            .captures_iter(&proc.stdout)
            .map(|caps| caps[1].to_string())
            .filter(|found| found != "--help")
            .collect();
        assert!(!options.is_empty(), "{command}");
        for found in options {
            assert!(documents.contains(&format!("`{found}")), "{command} {found}");
        }
    }
    Ok(())
}

#[test]
fn the_documents_name_each_key_rule_directive_and_format() -> TestResult {
    let documents = documents()?;
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;

    // The error of an unknown key lists the keys, and the error of an unknown directive lists the kinds.
    write_files(
        tmp.path(),
        &[(".tersely.toml", "nosuchkey = 1\n"), ("a.py", "# tersely: bogus[Modals] a reason here\n")],
    )?;
    let proc = run_check(tmp.path(), &["a.py"])?;
    let keys = proc.stderr.split_once("expected one of ").ok_or_else(|| format!("no key list: {}", proc.stderr))?.1;
    let keys: Vec<&str> = keys.lines().next().unwrap_or("").split(", ").map(|key| key.trim_matches('`')).collect();
    assert!(keys.len() > 10, "{keys:?}");
    fs::remove_file(tmp.path().join(".tersely.toml"))?;
    let proc = run_check(tmp.path(), &["a.py"])?;
    let kinds = proc.stdout.split_once("use ").ok_or_else(|| format!("no kind list: {}", proc.stdout))?.1;
    let kinds: Vec<&str> = kinds.trim().split(", ").collect();
    assert!(kinds.len() >= 5, "{kinds:?}");

    let help = run_cli(tmp.path(), &["check", "--help"])?;
    let values = help.stdout.split_once("--format <FORMAT>").ok_or("no --format option")?.1;
    let values = values.split_once("[possible values: ").ok_or("no format values")?.1;
    let formats: Vec<&str> = values.split_once(']').ok_or("no format list end")?.0.split(", ").collect();
    assert!(formats.contains(&"json"), "{formats:?}");

    let mut names: Vec<String> = keys.iter().map(|key| format!("`{key}`")).collect();
    names.extend(listed_rules(tmp.path())?.iter().map(|rule| format!("`{rule}`")));
    names.extend(formats.iter().filter(|form| **form != "text").map(|form| format!("`--format {form}`")));
    for name in names {
        assert!(documents.contains(&name), "{name}");
    }
    for kind in kinds {
        let pattern = Regex::new(&format!("`{}(\\[|`)", regex::escape(kind)))?;
        assert!(pattern.is_match(&documents), "directive {kind}");
    }
    Ok(())
}

#[test]
fn the_documents_name_each_kind_of_file_that_tersely_reads() -> TestResult {
    let root = repo_root();
    let page = fs::read_to_string(root.join("docs/configuration.md"))?;
    let start = page.find("## Files that Tersely reads").ok_or("no table heading")?;
    let end = page.find("## Settings").ok_or("no settings heading")?;
    let table = &page[start..end];

    // The patterns are the string lists of `SYNTAXES` and `TS_LANGUAGES`.
    let source = fs::read_to_string(root.join("src/comments/extract/languages.rs"))?;
    let from = source.find("const SYNTAXES").ok_or("no SYNTAXES")?;
    let to = source.find("/// Returns the language of a supported source path").ok_or("no end of TS_LANGUAGES")?;
    let list = Regex::new(r#"&\[((?:"[^"]*",?\s*)+)\]"#)?;
    let string = Regex::new(r#""([^"]*)""#)?;
    let mut patterns: BTreeSet<String> = BTreeSet::from(["*.py".to_string()]);
    for caps in list.captures_iter(&source[from..to]) {
        for item in string.captures_iter(&caps[1]) {
            patterns.insert(item[1].to_string());
        }
    }
    assert!(patterns.len() > 40, "{patterns:?}");
    for pattern in patterns {
        let shown = pattern.strip_prefix("*/").unwrap_or(&pattern);
        let shown = shown.strip_prefix('*').unwrap_or(shown);
        assert!(table.contains(shown), "{pattern}");
    }
    Ok(())
}

fn read_json(root: &Path, rel: &str) -> TestResult<serde_json::Value> {
    Ok(serde_json::from_str(&fs::read_to_string(root.join(rel))?)?)
}

#[test]
fn plugin_manifest_lists_existing_agent_files() -> TestResult {
    let root = repo_root();
    let manifest = read_json(&root, ".claude-plugin/plugin.json")?;
    assert_eq!(manifest["skills"], "./.claude/skills");
    let agents = manifest["agents"].as_array().ok_or("agents is not a list")?;
    assert_ne!(agents.len(), 0);
    for entry in agents {
        let entry = entry.as_str().ok_or("an agent entry is not a string")?;
        assert!(entry.starts_with("./"), "{entry}");
        assert_eq!(Path::new(entry).extension().and_then(|ext| ext.to_str()), Some("md"), "{entry}");
        assert!(root.join(entry).is_file(), "{entry}");
    }
    Ok(())
}

#[test]
fn marketplace_lists_the_plugin_of_this_repository() -> TestResult {
    let root = repo_root();
    let manifest = read_json(&root, ".claude-plugin/plugin.json")?;
    let market = read_json(&root, ".claude-plugin/marketplace.json")?;
    assert_eq!(market["owner"]["name"], "Lynth-KR");
    let plugins = market["plugins"].as_array().ok_or("plugins is not a list")?;
    assert_eq!(plugins.len(), 1);
    let entry = &plugins[0];
    assert_eq!(entry["name"], manifest["name"]);
    assert_eq!(entry["source"], "./");
    // plugin.json holds the version, so the entry must not hold a second one.
    assert!(entry.get("version").is_none(), "{entry}");
    Ok(())
}
