// SPDX-License-Identifier: MIT
//! Tests project tags, `block-ignores`, `token-ignores`, and the docstring style end to end.

use std::fs;

use crate::common::{
    ParsedFinding, TestResult, git_init, parse_findings, parse_json, repo_root, run_check, write_file, write_files,
};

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
const TAG_ARGUMENT: &str = r"(?<=@contract )\w+:?";
const BAIT: &str = "colour; it should set up row_count";
/// The rules of the bait that these tests follow.
/// The phrasal verb and the code name of the bait are other findings.
const BAIT_RULES: [&str; 3] = ["British", "Semicolon", "Modals"];

/// Runs `check` on one file in a fresh repository and returns its findings of every severity.
fn found(name: &str, text: &str, config: &str) -> TestResult<Vec<ParsedFinding>> {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_file(tmp.path(), name, text)?;
    if !config.is_empty() {
        write_file(tmp.path(), ".tersely.toml", config)?;
    }
    let proc = run_check(tmp.path(), &["--min-severity", "suggestion"])?;
    assert!(proc.code == 0 || proc.code == 1, "exit {}: {}", proc.code, proc.stderr);
    parse_findings(&proc.stdout)
}

/// Returns the line and the rule of each finding.
fn rules_of(name: &str, text: &str, config: &str) -> TestResult<Vec<(usize, String)>> {
    Ok(found(name, text, config)?.into_iter().map(|f| (f.line, f.rule)).collect())
}

fn expected(pairs: &[(usize, &str)]) -> Vec<(usize, String)> {
    pairs.iter().map(|(line, rule)| (*line, (*rule).to_string())).collect()
}

/// Builds a configuration that lists `patterns` under `key` as TOML literal strings.
fn pattern_config(key: &str, patterns: &[&str]) -> String {
    let items: Vec<String> = patterns.iter().map(|pattern| format!("'{pattern}'")).collect();
    format!("{key} = [{}]\n", items.join(", "))
}

#[test]
fn a_line_tag_is_a_unit_of_its_own() -> TestResult {
    let text = "/// @overload\n/// Returns the value.\nint f();\n";
    assert_eq!(rules_of("a.hpp", text, "")?, expected(&[]));
    Ok(())
}

#[test]
fn an_unknown_command_is_a_word_of_the_text_until_the_project_declares_it() -> TestResult {
    let text = "/// @whatever value\n/// Returns the value.\nint f();\n";
    assert_eq!(rules_of("a.hpp", text, "")?, expected(&[(1, "LineBreak")]));
    assert_eq!(rules_of("a.hpp", text, "line-tags = [\"whatever\"]\n")?, expected(&[]));
    Ok(())
}

#[test]
fn a_paragraph_tag_starts_a_paragraph_that_continues() -> TestResult {
    let text =
        "/// Returns the value.\n/// @param x the value that the function reads\n/// in each call.\nint f(int x);\n";
    assert_eq!(rules_of("a.hpp", text, "")?, expected(&[(2, "LineBreak")]));
    Ok(())
}

#[test]
fn a_paragraph_tag_takes_an_indented_continuation() -> TestResult {
    let text = "/// @param x the value that the function reads\n///   in each call.\nint f(int x);\n";
    assert_eq!(rules_of("a.hpp", text, "")?, expected(&[(1, "LineBreak")]));
    Ok(())
}

#[test]
fn the_project_names_its_own_tags() -> TestResult {
    let text = "/// @contract the thing that the code\n/// holds.\nint f();\n";
    assert_eq!(rules_of("a.hpp", text, "")?, expected(&[(1, "LineBreak")]));
    assert_eq!(rules_of("a.hpp", text, "paragraph-tags = [\"contract\"]\n")?, expected(&[(1, "LineBreak")]));
    assert_eq!(rules_of("a.hpp", text, "line-tags = [\"contract\"]\n")?, expected(&[]));
    let overload = "/// @overload\n/// Returns the value.\nint f();\n";
    assert_eq!(rules_of("a.hpp", overload, "paragraph-tags = [\"overload\"]\n")?, expected(&[(1, "LineBreak")]));
    Ok(())
}

#[test]
fn a_backslash_and_an_at_sign_start_a_command_alike() -> TestResult {
    for tag in ["brief", "unknown"] {
        for sigil in ['\\', '@'] {
            let text = format!("/// {sigil}{tag} the thing that the code\n/// holds.\nint f();\n");
            assert_eq!(rules_of("a.hpp", &text, "")?, expected(&[(1, "LineBreak")]), "tag {sigil}{tag}");
        }
    }
    Ok(())
}

#[test]
fn a_license_header_has_findings_without_a_block_ignore_and_none_with_one() -> TestResult {
    for (name, head, block) in [("a.py", MIT_HEAD, MIT_BLOCK), ("a.cpp", APACHE_HEAD, APACHE_BLOCK)] {
        assert_ne!(rules_of(name, head, "")?, expected(&[]), "{name} without ignores");
        let config = format!(
            "{}{}",
            pattern_config("block-ignores", &[block]),
            pattern_config("token-ignores", &[COPYRIGHT_LINE])
        );
        assert_eq!(rules_of(name, head, &config)?, expected(&[]), "{name} with ignores");
    }
    Ok(())
}

#[test]
fn the_examples_of_the_documents_are_the_patterns_that_these_tests_use() -> TestResult {
    let readme = fs::read_to_string(repo_root().join("docs").join("configuration.md"))?;
    let (_, after) = readme.split_once("```toml\nblock-ignores = [").ok_or("missing block-ignores example")?;
    let (block, _) = after.split_once("]\n```").ok_or("unterminated block-ignores example")?;
    for pattern in [MIT_BLOCK, APACHE_BLOCK, COPYRIGHT_LINE] {
        assert!(block.contains(&format!("'{pattern}'")), "missing {pattern}");
    }
    Ok(())
}

#[test]
fn a_token_ignore_of_a_tag_argument_with_its_colon_leaves_no_label() -> TestResult {
    let text = "/// @contract max_digits: The value is from 0 to 9.\n";
    let without_colon = format!(
        "paragraph-tags = [\"contract\"]\n{}",
        pattern_config("token-ignores", &[TAG_ARGUMENT.trim_end_matches(":?")])
    );
    assert_eq!(rules_of("a.hpp", text, &without_colon)?, expected(&[(1, "Fragment")]));
    let with_colon = format!("paragraph-tags = [\"contract\"]\n{}", pattern_config("token-ignores", &[TAG_ARGUMENT]));
    assert_eq!(rules_of("a.hpp", text, &with_colon)?, expected(&[]));
    let readme = fs::read_to_string(repo_root().join("docs").join("configuration.md"))?;
    assert!(readme.contains(&format!("'{TAG_ARGUMENT}'")));
    Ok(())
}

#[test]
fn a_match_keeps_the_positions_of_the_other_findings() -> TestResult {
    let text = "# Skip this; text.\n# Keep this; text.\n";
    assert_eq!(rules_of("a.py", text, "")?, expected(&[(1, "Semicolon"), (2, "Semicolon")]));
    let config = pattern_config("block-ignores", &["Skip this; text."]);
    assert_eq!(rules_of("a.py", text, &config)?, expected(&[(2, "Semicolon")]));
    Ok(())
}

#[test]
fn a_token_ignore_blanks_only_the_match() -> TestResult {
    let text = "# This should work; here.\n";
    assert_eq!(rules_of("a.py", text, "")?, expected(&[(1, "Modals"), (1, "Semicolon")]));
    let config = pattern_config("token-ignores", &[r"\bshould\b"]);
    assert_eq!(rules_of("a.py", text, &config)?, expected(&[(1, "Semicolon")]));
    Ok(())
}

#[test]
fn a_block_pattern_needs_the_dotall_flag_to_cross_a_line() -> TestResult {
    let text = "# One; two.\n# Three; four.\n";
    let both = expected(&[(1, "Semicolon"), (2, "Semicolon")]);
    assert_eq!(rules_of("a.py", text, "")?, both);
    assert_eq!(rules_of("a.py", text, &pattern_config("block-ignores", &[r"One.*four\."]))?, both);
    assert_eq!(rules_of("a.py", text, &pattern_config("block-ignores", &[r"(?s)One.*four\."]))?, expected(&[]));
    Ok(())
}

#[test]
fn a_block_is_the_comment_lines_that_follow_each_other() -> TestResult {
    let text = "# One; two.\nx = 1\n# Three; four.\n";
    let both = expected(&[(1, "Semicolon"), (3, "Semicolon")]);
    assert_eq!(rules_of("a.py", text, &pattern_config("block-ignores", &[r"(?s)One.*four\."]))?, both);
    assert_eq!(
        rules_of("a.py", text, &pattern_config("block-ignores", &[r"(?s)One.*"]))?,
        expected(&[(3, "Semicolon")])
    );
    Ok(())
}

#[test]
fn a_token_ignore_takes_no_place_of_another_block_of_code() -> TestResult {
    // Vale places a list item that holds only code by a search for its mask, a run of `*` as long as the code.
    // A mask of `*` in the source takes that place, and the item of the list becomes a sentence without a stop.
    let text = concat!(
        "# These variables choose what runs:\n# - `DREAMOR_TESTS`\n#   - It lists the kinds.\n",
        "# - `DREAMOR_SANITIZE`\n#   - It is `address` (AddressSanitizer) or `thread`.\n#\nset(x 1)\n"
    );
    let config = pattern_config("token-ignores", &[r"\bAddressSanitizer\b"]);
    assert_eq!(rules_of("CMakeLists.txt", text, &config)?, expected(&[]));
    Ok(())
}

#[test]
fn a_token_ignore_at_the_head_of_a_line_adds_no_indent() -> TestResult {
    // Spaces in place of the name indent the line by eight columns, which reads as code.
    // So an ignored name at the head of a line gives the findings of a plain word of the same length there.
    let head = concat!(
        "This sentence fills its line with words up to the end, so that the check finds no short line, ",
        "and it names the"
    );
    let config = pattern_config("token-ignores", &[r"\bMathOpt\b"]);
    for (name, marker, code) in [("a.cpp", "///", "int x;\n"), ("b.cpp", "//", "int x;\n"), ("a.py", "#", "x = 1\n")] {
        let ignored = format!("{marker} {head}\n{marker} MathOpt backend.\n{code}");
        let plain = format!("{marker} {head}\n{marker} Highway backend.\n{code}");
        let with_ignore = rules_of(name, &ignored, &config)?;
        assert_eq!(with_ignore, rules_of(name, &plain, "")?, "{name}");
        assert!(!with_ignore.contains(&(1, "Sentence".to_string())), "{name}: {with_ignore:?}");
    }
    Ok(())
}

#[test]
fn an_invalid_pattern_is_a_configuration_error() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_file(tmp.path(), ".tersely.toml", "block-ignores = ['(a']\n")?;
    let proc = run_check(tmp.path(), &[])?;
    assert_eq!(proc.code, 2, "{}", proc.stderr);
    assert!(proc.stderr.contains("invalid regular expression \"(a\" in block-ignores"), "{}", proc.stderr);
    Ok(())
}

#[test]
fn a_tag_of_the_project_still_applies_to_a_docstring() -> TestResult {
    let text = "\"\"\"Send it.\n\nTODO: Handle the redirect.\n\"\"\"\n";
    assert_eq!(rules_of("a.py", text, "")?, expected(&[]));
    Ok(())
}

#[test]
fn the_findings_keep_the_source_columns_of_a_description() -> TestResult {
    let text =
        format!("def f(url):\n    \"\"\"Send it.\n\n    :param url: {BAIT}.\n    :type url: {BAIT}\n    \"\"\"\n");
    let mut items: Vec<(usize, usize, String)> = found("a.py", &text, "docstring-style = \"sphinx\"\n")?
        .into_iter()
        .filter(|f| BAIT_RULES.contains(&f.rule.as_str()))
        .map(|f| (f.line, f.column, f.rule))
        .collect();
    items.sort();
    let want = [(4, 17, "British"), (4, 23, "Semicolon"), (4, 28, "Modals")];
    assert_eq!(items, want.iter().map(|(l, c, r)| (*l, *c, (*r).to_string())).collect::<Vec<_>>());
    Ok(())
}

#[test]
fn the_findings_of_a_google_entry_keep_the_source_columns() -> TestResult {
    let text = format!("def f(url):\n    \"\"\"Send it.\n\n    Args:\n        {BAIT} (str): {BAIT}.\n    \"\"\"\n");
    let items: Vec<ParsedFinding> = found("a.py", &text, "docstring-style = \"google\"\n")?
        .into_iter()
        .filter(|f| BAIT_RULES.contains(&f.rule.as_str()))
        .collect();
    let mut pairs: Vec<(usize, String)> = items.iter().map(|f| (f.line, f.rule.clone())).collect();
    pairs.sort();
    pairs.dedup();
    assert_eq!(pairs, expected(&[(5, "British"), (5, "Modals"), (5, "Semicolon")]));
    let first = items.iter().map(|f| f.column).min().ok_or("no findings")?;
    assert_eq!(first, 9 + BAIT.chars().count() + " (str): ".len());
    Ok(())
}

#[test]
fn the_style_is_in_the_configuration() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    for style in ["google", "numpy", "sphinx"] {
        write_file(tmp.path(), ".tersely.toml", &format!("docstring-style = \"{style}\"\n"))?;
        let shown = parse_json(&run_check(tmp.path(), &["--show-settings"])?.stdout)?;
        assert_eq!(shown["docstring_style"], serde_json::json!(style));
    }
    fs::remove_file(tmp.path().join(".tersely.toml"))?;
    write_file(tmp.path(), "pyproject.toml", "[tool.tersely]\ndocstring-style = \"sphinx\"\n")?;
    let shown = parse_json(&run_check(tmp.path(), &["--show-settings"])?.stdout)?;
    assert_eq!(shown["docstring_style"], serde_json::json!("sphinx"));
    for wrong in ["\"epytext\"", "\"Google\"", "1", "true"] {
        write_files(tmp.path(), &[("pyproject.toml", &format!("[tool.tersely]\ndocstring-style = {wrong}\n"))])?;
        let proc = run_check(tmp.path(), &[])?;
        assert_eq!(proc.code, 2, "{wrong}: {}", proc.stderr);
        assert!(proc.stderr.contains("pyproject.toml"), "{wrong}: {}", proc.stderr);
        assert!(proc.stderr.contains(&format!("docstring-style = {wrong}")), "{wrong}: {}", proc.stderr);
        if wrong.starts_with('"') {
            assert!(proc.stderr.contains("expected one of `google`, `numpy`, `sphinx`"), "{wrong}: {}", proc.stderr);
        } else {
            assert!(proc.stderr.contains("wanted string or table"), "{wrong}: {}", proc.stderr);
        }
    }
    Ok(())
}

#[test]
fn the_scaladoc_style_is_in_the_configuration() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    let shown = parse_json(&run_check(tmp.path(), &["--show-settings"])?.stdout)?;
    assert_eq!(shown["scaladoc_style"], serde_json::json!("markdown"));
    for style in ["markdown", "wiki"] {
        write_file(tmp.path(), ".tersely.toml", &format!("scaladoc-style = \"{style}\"\n"))?;
        let shown = parse_json(&run_check(tmp.path(), &["--show-settings"])?.stdout)?;
        assert_eq!(shown["scaladoc_style"], serde_json::json!(style));
    }
    fs::remove_file(tmp.path().join(".tersely.toml"))?;
    write_file(tmp.path(), "pyproject.toml", "[tool.tersely]\nscaladoc-style = \"wiki\"\n")?;
    let shown = parse_json(&run_check(tmp.path(), &["--show-settings"])?.stdout)?;
    assert_eq!(shown["scaladoc_style"], serde_json::json!("wiki"));
    for wrong in ["\"scaladoc\"", "\"Wiki\"", "1", "true"] {
        write_files(tmp.path(), &[("pyproject.toml", &format!("[tool.tersely]\nscaladoc-style = {wrong}\n"))])?;
        let proc = run_check(tmp.path(), &[])?;
        assert_eq!(proc.code, 2, "{wrong}: {}", proc.stderr);
        assert!(proc.stderr.contains("pyproject.toml"), "{wrong}: {}", proc.stderr);
        assert!(proc.stderr.contains(&format!("scaladoc-style = {wrong}")), "{wrong}: {}", proc.stderr);
        if wrong.starts_with('"') {
            assert!(proc.stderr.contains("expected `markdown` or `wiki`"), "{wrong}: {}", proc.stderr);
        } else {
            assert!(proc.stderr.contains("wanted string or table"), "{wrong}: {}", proc.stderr);
        }
    }
    Ok(())
}

#[test]
fn the_ruby_doc_style_is_in_the_configuration() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    let shown = parse_json(&run_check(tmp.path(), &["--show-settings"])?.stdout)?;
    assert_eq!(shown["ruby_doc_style"], serde_json::json!("yard"));
    for style in ["yard", "yard-rdoc", "yard-markdown"] {
        write_file(tmp.path(), ".tersely.toml", &format!("ruby-doc-style = \"{style}\"\n"))?;
        let shown = parse_json(&run_check(tmp.path(), &["--show-settings"])?.stdout)?;
        assert_eq!(shown["ruby_doc_style"], serde_json::json!(style));
    }
    fs::remove_file(tmp.path().join(".tersely.toml"))?;
    write_file(tmp.path(), "pyproject.toml", "[tool.tersely]\nruby-doc-style = \"yard-markdown\"\n")?;
    let shown = parse_json(&run_check(tmp.path(), &["--show-settings"])?.stdout)?;
    assert_eq!(shown["ruby_doc_style"], serde_json::json!("yard-markdown"));
    for wrong in ["\"rdoc\"", "\"Yard\"", "1", "true"] {
        write_files(tmp.path(), &[("pyproject.toml", &format!("[tool.tersely]\nruby-doc-style = {wrong}\n"))])?;
        let proc = run_check(tmp.path(), &[])?;
        assert_eq!(proc.code, 2, "{wrong}: {}", proc.stderr);
        assert!(proc.stderr.contains("pyproject.toml"), "{wrong}: {}", proc.stderr);
        assert!(proc.stderr.contains(&format!("ruby-doc-style = {wrong}")), "{wrong}: {}", proc.stderr);
        if wrong.starts_with('"') {
            assert!(
                proc.stderr.contains("expected one of `yard`, `yard-rdoc`, `yard-markdown`"),
                "{wrong}: {}",
                proc.stderr
            );
        } else {
            assert!(proc.stderr.contains("wanted string or table"), "{wrong}: {}", proc.stderr);
        }
    }
    Ok(())
}

#[test]
fn the_ruby_doc_style_decides_what_is_code() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    // A row right of the paragraph above it is code in RDoc, and it continues the paragraph in the two other styles.
    // A row indented after a line that ends with a colon is code in `HybridMarkdown` and text in CommonMark.
    let lines = |config: &str, text: &str| -> TestResult<Vec<u64>> {
        write_file(tmp.path(), "a.rb", text)?;
        write_file(tmp.path(), ".tersely.toml", config)?;
        let run = run_check(tmp.path(), &["--format", "json", "--min-severity", "suggestion", "a.rb"])?;
        Ok(parse_json(&run.stdout)?
            .as_array()
            .map_or_else(Vec::new, |items| items.iter().filter_map(|item| item["line"].as_u64()).collect()))
    };
    let paragraph = "# Does a thing.\n#\n# It reads this line\n#   and this line has no stop\ndef f; end\n";
    assert_eq!(lines("ruby-doc-style = \"yard-rdoc\"\n", paragraph)?, [3]);
    assert_eq!(lines("ruby-doc-style = \"yard\"\n", paragraph)?, [4]);
    assert_eq!(lines("ruby-doc-style = \"yard-markdown\"\n", paragraph)?, [4]);
    let colon = "# Does a thing.\n#\n# It reads this:\n#   and this line has no stop\ndef f; end\n";
    assert_eq!(lines("ruby-doc-style = \"yard\"\n", colon)?, Vec::<u64>::new());
    assert_eq!(lines("ruby-doc-style = \"yard-markdown\"\n", colon)?, [3, 4]);
    Ok(())
}

#[test]
fn the_scaladoc_style_decides_what_is_code() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    // Six blanks after the star are code in Markdown, and the wiki reads them as text.
    let text = "/**\n * Does a thing.\n *\n *      Next read the rows\n */\ndef f() = 1\n";
    write_file(tmp.path(), "A.scala", text)?;
    let flagged = |config: &str| -> TestResult<usize> {
        write_file(tmp.path(), ".tersely.toml", config)?;
        let run = run_check(tmp.path(), &["--format", "json", "--min-severity", "suggestion", "A.scala"])?;
        Ok(parse_json(&run.stdout)?.as_array().map_or(0, Vec::len))
    };
    let markdown = flagged("scaladoc-style = \"markdown\"\n")?;
    let wiki = flagged("scaladoc-style = \"wiki\"\n")?;
    assert!(wiki > markdown, "markdown {markdown}, wiki {wiki}");
    Ok(())
}

#[test]
fn the_diff_algorithm_flag_overrides_the_key() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    let shown = |args: &[&str]| -> TestResult<serde_json::Value> {
        let proc = run_check(tmp.path(), args)?;
        assert_eq!(proc.code, 0, "{}", proc.stderr);
        Ok(parse_json(&proc.stdout)?["diff_algorithm"].clone())
    };
    assert_eq!(shown(&["--show-settings"])?, serde_json::json!("myers"));
    write_file(tmp.path(), ".tersely.toml", "diff-algorithm = \"patience\"\n")?;
    assert_eq!(shown(&["--show-settings"])?, serde_json::json!("patience"));
    assert_eq!(shown(&["--show-settings", "--diff-algorithm", "histogram"])?, serde_json::json!("histogram"));
    Ok(())
}

#[test]
fn an_unknown_diff_algorithm_fails_with_the_four_names_from_the_key_and_from_the_flag() -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    let names = ["myers", "minimal", "patience", "histogram"];
    write_file(tmp.path(), ".tersely.toml", "diff-algorithm = \"bogus\"\n")?;
    let from_key = run_check(tmp.path(), &["--show-settings"])?;
    assert_eq!(from_key.code, 2, "{}", from_key.stderr);
    for name in names {
        assert!(from_key.stderr.contains(&format!("`{name}`")), "{}", from_key.stderr);
    }
    fs::remove_file(tmp.path().join(".tersely.toml"))?;
    let from_flag = run_check(tmp.path(), &["--diff-algorithm", "bogus"])?;
    assert_eq!(from_flag.code, 2, "{}", from_flag.stderr);
    for name in names {
        assert!(from_flag.stderr.contains(name), "{}", from_flag.stderr);
    }
    Ok(())
}
