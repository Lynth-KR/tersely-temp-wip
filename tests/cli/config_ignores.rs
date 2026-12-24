// SPDX-License-Identifier: MIT
//! This file tests project tags, `block-ignores`, `token-ignores`, and the docstring style end to end.

use std::fs;

use crate::harness::{
    ParsedFinding, TestResult, add_formats, git_init, parse_findings, parse_json, repository_root, run_check,
    write_file, write_files,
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

const MIT_BLOCK: &str = r"(?s)MIT\s+License.*?DEALINGS\s+IN\s+THE\s+SOFTWARE\.";
const APACHE_BLOCK: &str = r"(?s)Licensed\s+under\s+the\s+Apache\s+License.*?limitations\s+under\s+the\s+License\.";
const COPYRIGHT_LINE: &str = r"Copyright (\(c\) )?\d{4}.*";
const TAG_ARGUMENT: &str = r"(?<=@contract )\w+:?";
const BAIT: &str = "colour; it should set up row_count";
/// These are the rules of `BAIT` that these tests follow.
/// The phrasal verb and the code name of `BAIT` produce other findings.
const BAIT_RULES: [&str; 3] = ["british", "semicolon", "modals"];

/// Runs `check` on one file in a fresh repository and returns its findings of every severity.
fn check_findings(name: &str, text: &str, config: &str) -> TestResult<Vec<ParsedFinding>> {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_file(temp_dir.path(), name, text)?;
    write_file(temp_dir.path(), ".tersely.toml", &add_formats(config))?;
    let run = run_check(temp_dir.path(), &["--min-severity", "suggestion"])?;
    assert!(run.code == 0 || run.code == 1, "exit {}: {}", run.code, run.stderr);
    parse_findings(&run.stdout)
}

fn check_line_numbers_and_rules(name: &str, text: &str, config: &str) -> TestResult<Vec<(usize, String)>> {
    Ok(check_findings(name, text, config)?.into_iter().map(|finding| (finding.line_number, finding.rule)).collect())
}

fn expected_rules(pairs: &[(usize, &str)]) -> Vec<(usize, String)> {
    pairs.iter().map(|(line_number, rule)| (*line_number, (*rule).to_string())).collect()
}

/// Builds a configuration that lists `patterns` under `key` as TOML literal strings.
fn pattern_config(key: &str, patterns: &[&str]) -> String {
    let items: Vec<String> = patterns.iter().map(|pattern| format!("'{pattern}'")).collect();
    format!("{key} = [{}]\n", items.join(", "))
}

#[test]
fn a_line_tag_is_a_unit_of_its_own() -> TestResult {
    let text = "/// @overload\n/// Returns the value.\nint f();\n";
    assert_eq!(check_line_numbers_and_rules("a.hpp", text, "")?, expected_rules(&[]));
    Ok(())
}

#[test]
fn an_unknown_command_is_a_word_of_the_text_until_the_project_declares_it() -> TestResult {
    let text = "/// @whatever value\n/// Returns the value.\nint f();\n";
    assert_eq!(check_line_numbers_and_rules("a.hpp", text, "")?, expected_rules(&[(1, "ambiguous-sentence-boundary")]));
    assert_eq!(
        check_line_numbers_and_rules("a.hpp", text, "[doc-comments.doxygen]\nignore-tags = [\"whatever\"]\n")?,
        expected_rules(&[])
    );
    // The reader of plain comments reads the top-level tags, so these tags apply to a plain comment only.
    assert_eq!(
        check_line_numbers_and_rules("a.hpp", text, "line-tags = [\"whatever\"]\n")?,
        expected_rules(&[(1, "ambiguous-sentence-boundary")])
    );
    // Where C++ has no format, the third `/` of `///` is text, so a plain comment of `//` contains the tag.
    let plain = "// @whatever value\n// Returns the value.\nint f();\n";
    assert_eq!(
        check_line_numbers_and_rules("a.hpp", plain, "line-tags = [\"whatever\"]\n[doc-formats]\n")?,
        expected_rules(&[])
    );
    Ok(())
}

#[test]
fn a_paragraph_tag_starts_a_paragraph_that_continues() -> TestResult {
    let text =
        "/// Returns the value.\n/// @param x The value that the function reads\n/// in each call.\nint f(int x);\n";
    assert_eq!(check_line_numbers_and_rules("a.hpp", text, "")?, expected_rules(&[(2, "ambiguous-sentence-boundary")]));
    Ok(())
}

#[test]
fn a_paragraph_tag_accepts_an_indented_continuation() -> TestResult {
    let text = "/// @param x The value that the function reads\n///   in each call.\nint f(int x);\n";
    assert_eq!(check_line_numbers_and_rules("a.hpp", text, "")?, expected_rules(&[(1, "ambiguous-sentence-boundary")]));
    Ok(())
}

#[test]
fn the_project_names_its_own_tags() -> TestResult {
    let text = "/// @contract The thing that the code\n/// contains.\nint f();\n";
    assert_eq!(check_line_numbers_and_rules("a.hpp", text, "")?, expected_rules(&[(1, "ambiguous-sentence-boundary")]));
    let doxygen_config = |key: &str| format!("[doc-comments.doxygen]\n{key} = [\"contract\"]\n");
    assert_eq!(
        check_line_numbers_and_rules("a.hpp", text, &doxygen_config("prose-tags"))?,
        expected_rules(&[(1, "ambiguous-sentence-boundary")])
    );
    // Without the tag, the next line starts a paragraph with a lowercase letter.
    assert_eq!(
        check_line_numbers_and_rules("a.hpp", text, &doxygen_config("ignore-tags"))?,
        expected_rules(&[(2, "capital-start")])
    );
    // Doxygen reads `@overload` as its own command whatever the project names, so the configuration is wrong.
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_file(temp_dir.path(), ".tersely.toml", "[doc-comments.doxygen]\nprose-tags = [\"overload\"]\n")?;
    let run = run_check(temp_dir.path(), &[])?;
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert!(run.stderr.contains("the command \"overload\" in doc-comments.doxygen.prose-tags"), "{}", run.stderr);
    Ok(())
}

#[test]
fn a_backslash_and_an_at_sign_start_a_command_alike() -> TestResult {
    for tag in ["brief", "unknown"] {
        for sigil in ['\\', '@'] {
            let text = format!("/// {sigil}{tag} The thing that the code\n/// contains.\nint f();\n");
            assert_eq!(
                check_line_numbers_and_rules("a.hpp", &text, "")?,
                expected_rules(&[(1, "ambiguous-sentence-boundary")]),
                "tag {sigil}{tag}"
            );
        }
    }
    Ok(())
}

#[test]
fn a_license_header_has_findings_without_a_block_ignore_and_none_with_one() -> TestResult {
    for (name, head, block) in [("a.py", MIT_HEAD, MIT_BLOCK), ("a.cpp", APACHE_HEAD, APACHE_BLOCK)] {
        assert_ne!(check_line_numbers_and_rules(name, head, "")?, expected_rules(&[]), "{name} without ignores");
        let config = format!(
            "{}{}",
            pattern_config("block-ignores", &[block]),
            pattern_config("token-ignores", &[COPYRIGHT_LINE])
        );
        assert_eq!(check_line_numbers_and_rules(name, head, &config)?, expected_rules(&[]), "{name} with ignores");
    }
    Ok(())
}

#[test]
fn the_examples_of_the_documents_are_the_patterns_that_these_tests_use() -> TestResult {
    let config_doc = fs::read_to_string(repository_root().join("docs/configuration/prose.md"))?;
    let (_, license_section) =
        config_doc.split_once("\n### Skip a license notice\n").ok_or("missing section about a license notice")?;
    let (_, after_fence_opener) = license_section.split_once("```toml\n").ok_or("missing license example")?;
    let (example, _) = after_fence_opener.split_once("\n```").ok_or("unterminated license example")?;
    for pattern in [MIT_BLOCK, APACHE_BLOCK, COPYRIGHT_LINE] {
        assert!(example.contains(&format!("'{pattern}'")), "missing {pattern}");
    }
    Ok(())
}

#[test]
fn a_token_ignore_of_a_tag_argument_with_its_colon_removes_the_label() -> TestResult {
    let text = "/// @contract max_digits: The value is from 0 to 9.\n";
    let without_colon = format!(
        "paragraph-tags = [\"contract\"]\n{}",
        pattern_config("token-ignores", &[TAG_ARGUMENT.trim_end_matches(":?")])
    );
    assert_eq!(check_line_numbers_and_rules("a.hpp", text, &without_colon)?, expected_rules(&[(1, "fragment")]));
    let with_colon = format!("paragraph-tags = [\"contract\"]\n{}", pattern_config("token-ignores", &[TAG_ARGUMENT]));
    assert_eq!(check_line_numbers_and_rules("a.hpp", text, &with_colon)?, expected_rules(&[]));
    let config_doc = fs::read_to_string(repository_root().join("docs/configuration/prose.md"))?;
    assert!(config_doc.contains(&format!("'{TAG_ARGUMENT}'")));
    Ok(())
}

#[test]
fn a_match_preserves_the_positions_of_the_other_findings() -> TestResult {
    let text = "# Skip this; text.\n# Mark this; text.\n";
    assert_eq!(check_line_numbers_and_rules("a.py", text, "")?, expected_rules(&[(1, "semicolon"), (2, "semicolon")]));
    let config = pattern_config("block-ignores", &["Skip this; text."]);
    assert_eq!(check_line_numbers_and_rules("a.py", text, &config)?, expected_rules(&[(2, "semicolon")]));
    Ok(())
}

#[test]
fn an_ambiguous_boundary_measures_an_ignored_word_that_opens_the_next_line() -> TestResult {
    let config = format!("line-length = 30\n{}", pattern_config("block-ignores", &["ABCDEFGHIJ"]));
    // The ignored word does not fit on the first line, and `five` alone does.
    let text = "# One two three four\n# ABCDEFGHIJ five six.\n";
    assert_eq!(check_line_numbers_and_rules("a.py", text, &config)?, expected_rules(&[]));
    let text = "# One two three\n# ABCDEFGHIJ five six.\n";
    assert_eq!(
        check_line_numbers_and_rules("a.py", text, &config)?,
        expected_rules(&[(1, "ambiguous-sentence-boundary")])
    );
    Ok(())
}

#[test]
fn a_token_ignore_blanks_only_the_match() -> TestResult {
    let text = "# This should work; here.\n";
    assert_eq!(check_line_numbers_and_rules("a.py", text, "")?, expected_rules(&[(1, "modals"), (1, "semicolon")]));
    let config = pattern_config("token-ignores", &[r"\bshould\b"]);
    assert_eq!(check_line_numbers_and_rules("a.py", text, &config)?, expected_rules(&[(1, "semicolon")]));
    Ok(())
}

#[test]
fn a_block_pattern_needs_the_dotall_flag_to_cross_a_line() -> TestResult {
    let text = "# One; two.\n# Three; four.\n";
    let both = expected_rules(&[(1, "semicolon"), (2, "semicolon")]);
    assert_eq!(check_line_numbers_and_rules("a.py", text, "")?, both);
    assert_eq!(check_line_numbers_and_rules("a.py", text, &pattern_config("block-ignores", &[r"One.*four\."]))?, both);
    assert_eq!(
        check_line_numbers_and_rules("a.py", text, &pattern_config("block-ignores", &[r"(?s)One.*four\."]))?,
        expected_rules(&[])
    );
    Ok(())
}

#[test]
fn a_block_is_the_comment_lines_that_follow_each_other() -> TestResult {
    let text = "# One; two.\nx = 1\n# Three; four.\n";
    let both = expected_rules(&[(1, "semicolon"), (3, "semicolon")]);
    assert_eq!(
        check_line_numbers_and_rules("a.py", text, &pattern_config("block-ignores", &[r"(?s)One.*four\."]))?,
        both
    );
    assert_eq!(
        check_line_numbers_and_rules("a.py", text, &pattern_config("block-ignores", &[r"(?s)One.*"]))?,
        expected_rules(&[(3, "semicolon")])
    );
    Ok(())
}

#[test]
fn a_token_ignore_does_not_occupy_the_position_of_another_block_of_code() -> TestResult {
    // The reader replaces a list item that contains only code with a run of `*` as long as the code.
    // If a mask in the source is `*`, it occupies that position, and the list item becomes a sentence without a stop.
    let text = concat!(
        "# These variables choose what runs:\n# - `DREAMOR_TESTS`\n#   - It lists the kinds.\n",
        "# - `DREAMOR_SANITIZE`\n#   - It is `address` (AddressSanitizer) or `thread`.\n#\nset(x 1)\n"
    );
    let config = pattern_config("token-ignores", &[r"\bAddressSanitizer\b"]);
    assert_eq!(check_line_numbers_and_rules("CMakeLists.txt", text, &config)?, expected_rules(&[]));
    Ok(())
}

#[test]
fn a_token_ignore_at_the_head_of_a_line_adds_no_indent() -> TestResult {
    // If spaces replace the name, they indent the line by eight columns, which reads as code.
    // So an ignored name at the head of a line produces the findings of a plain word of the same length there.
    let head = concat!(
        "This sentence fills its line with words up to the end, so that the check finds no short line, ",
        "and it names the"
    );
    let config = pattern_config("token-ignores", &[r"\bMathOpt\b"]);
    for (name, marker, code) in [("a.cpp", "///", "int x;\n"), ("b.cpp", "//", "int x;\n"), ("a.py", "#", "x = 1\n")] {
        let ignored = format!("{marker} {head}\n{marker} MathOpt backend.\n{code}");
        let plain = format!("{marker} {head}\n{marker} Highway backend.\n{code}");
        let with_ignore = check_line_numbers_and_rules(name, &ignored, &config)?;
        assert_eq!(with_ignore, check_line_numbers_and_rules(name, &plain, "")?, "{name}");
        assert!(!with_ignore.contains(&(1, "sentence".to_string())), "{name}: {with_ignore:?}");
    }
    Ok(())
}

#[test]
fn a_token_ignore_of_any_length_is_read_as_code_in_each_format() -> TestResult {
    let format_config = "[doc-formats]\ncpp = \"doxygen\"\ncsharp = \"xmldoc\"\ngo = \"godoc\"\njava = \"javadoc\"\n\
                   python = \"google\"\nrust = \"rustdoc\"\n";
    for token in ["x", "go", "mpi", "npmrc"] {
        let config = format!("{}{format_config}", pattern_config("token-ignores", &[&format!(r"\b{token}\b")]));
        // The semicolon shows that the rules read the paragraph.
        let prose = format!("{token} runs the code; it uses {token} here.");
        for (name, text) in [
            ("a.cpp", format!("/// The first line is here.\n///\n/// {prose}\nint a;\n")),
            (
                "a.cs",
                format!("/// <summary>\n/// The first line is here.\n/// {prose}\n/// </summary>\nclass A {{}}\n"),
            ),
            ("a.go", format!("package a\n// A is a name.\n// {prose}\nvar A int\n")),
            ("a.java", format!("/**\n * The first line is here.\n * {prose}\n */\nclass A {{}}\n")),
            ("a.md", format!("The first line is here.\n\n{prose}\n")),
            ("a.py", format!("def f():\n    \"\"\"Returns the row.\n    {prose}\n    \"\"\"\n")),
            ("a.rs", format!("// The first line is here.\n//\n// {prose}\nfn f() {{}}\n")),
            ("a.rst", format!("The first line is here.\n\n{prose}\n")),
        ] {
            assert_eq!(
                check_line_numbers_and_rules(name, &text, &config)?,
                expected_rules(&[(3, "semicolon")]),
                "{token} in {name}"
            );
        }
    }
    Ok(())
}

#[test]
fn an_html_tag_whose_name_a_token_ignore_matches_has_no_finding() -> TestResult {
    let text = "Each row is a list<string> of names.\n";
    assert_eq!(check_line_numbers_and_rules("a.md", text, "")?, expected_rules(&[(1, "inline-html")]));
    // The pattern `str` matches only a part of the name, and the order of the patterns has no effect.
    for patterns in [&[r"\bstring\b"][..], &[r"\bstring\b", "str"], &["str", r"\bstring\b"]] {
        let config = pattern_config("token-ignores", patterns);
        assert_eq!(check_line_numbers_and_rules("a.md", text, &config)?, expected_rules(&[]), "{patterns:?}");
    }
    Ok(())
}

#[test]
fn a_token_ignore_creates_no_html_tag() -> TestResult {
    let config = pattern_config("token-ignores", &[r"\{\{[^}]*\}\}"]);
    let text = "Set <{{env}}-bucket> before the call.\n";
    assert_eq!(check_line_numbers_and_rules("a.md", text, &config)?, expected_rules(&[]));
    Ok(())
}

#[test]
fn a_message_quotes_the_source_text_of_a_token_ignore() -> TestResult {
    let config = format!(
        "{}[doc-formats]\ncsharp = \"xmldoc\"\njava = \"javadoc\"\npython = \"none\"\ntypescript = \"typedoc\"\n",
        pattern_config("token-ignores", &[r"\bAcme\b"])
    );
    for (name, text, rule, quoted_text) in [
        (
            "a.cs",
            "/// <summary>\n/// Returns a List<Acme> here.\n/// </summary>\nclass A {}\n",
            "malformed-doc-comment",
            "`<Acme>`",
        ),
        ("a.java", "/**\n * Returns {@Acme it.\n */\nclass A {}\n", "malformed-doc-comment", "`{@Acme`"),
        ("a.java", "/**\n * Returns the `Acme` value.\n */\nclass A {}\n", "javadoc-markdown-in-html", "'`Acme`'"),
        ("a.md", "Set <your-Acme-key> first.\n", "inline-html", "`<your-Acme-key>`"),
        ("a.md", "It calls build_it(Acme,\nint_value) here.\n", "code-name", "'build_it(Acme, int_value)'"),
        ("a.md", "It is not only Acme but also fast.\n", "negative-parallelism", "'not only Acme but also'"),
        ("a.md", "It is not only Acme\nbut also fast.\n", "negative-parallelism", "'not only Acme but also'"),
        (
            "a.py",
            "# It is not only Acme\n# but also fast.\nx = 1\n",
            "negative-parallelism",
            "'not only Acme but also'",
        ),
        (
            "a.py",
            "# It is not only `fast`\n# but also small.\nx = 1\n",
            "negative-parallelism",
            "'not only `fast` but also'",
        ),
        (
            "a.py",
            "# It is not only\n# `fast` but also small.\nx = 1\n",
            "negative-parallelism",
            "'not only `fast` but also'",
        ),
        ("a.md", "!!! note \"The Acme host\"\n", "markdown-dialect", "'!!! note \"The Acme host\"'"),
        ("a.py", "# TODO(Acme):Fix it.\nx = 1\n", "comment-annotation", "`TODO(Acme):`"),
        ("a.ts", "/**\n * Returns {@Acme it.\n */\nexport class A {}\n", "malformed-doc-comment", "`{@Acme`"),
    ] {
        let findings = check_findings(name, text, &config)?;
        let messages: Vec<_> =
            findings.iter().filter(|finding| finding.rule == rule).map(|finding| finding.message.as_str()).collect();
        assert_eq!(messages.len(), 1, "{name}: {rule}");
        assert!(messages[0].contains(quoted_text), "{name}: {messages:?}");
    }
    Ok(())
}

#[test]
fn a_short_token_ignore_at_the_head_of_a_line_adds_no_indent_in_restructuredtext() -> TestResult {
    let text = "The code is parallel; it uses the cores.\nMPI 4 runs it.\n";
    let findings = check_line_numbers_and_rules("a.rst", text, &pattern_config("token-ignores", &[r"\bMPI\b"]))?;
    assert_eq!(findings, expected_rules(&[(1, "semicolon")]));
    Ok(())
}

#[test]
fn marker_space_reports_and_fixes_no_text_that_a_block_ignore_blanks() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    let config = format!("{}[doc-formats]\nc = \"none\"\n", pattern_config("block-ignores", &["mytool:.*"]));
    let text = "//mytool:skip rows\nint a;\n//Read the rows.\nint b;\n";
    write_files(temp_dir.path(), &[(".tersely.toml", &config), ("a.c", text)])?;
    run_check(temp_dir.path(), &["--fix", "a.c"])?;
    let fixed_text = fs::read_to_string(temp_dir.path().join("a.c"))?;
    assert_eq!(fixed_text, "//mytool:skip rows\nint a;\n// Read the rows.\nint b;\n");
    assert_eq!(run_check(temp_dir.path(), &["a.c"])?.stdout, "");
    Ok(())
}

#[test]
fn marker_space_reports_the_prose_after_a_short_token_ignore() -> TestResult {
    let config = format!("{}[doc-formats]\nc = \"none\"\n", pattern_config("token-ignores", &[r"\bGo\b"]));
    let findings = check_line_numbers_and_rules("a.c", "//Go 4 runs the code.\nint a;\n", &config)?;
    assert_eq!(findings, expected_rules(&[(1, "marker-space")]));
    Ok(())
}

#[test]
fn an_invalid_pattern_is_a_configuration_error() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_file(temp_dir.path(), ".tersely.toml", "block-ignores = ['(a']\n")?;
    let run = run_check(temp_dir.path(), &[])?;
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert!(run.stderr.contains("invalid regular expression \"(a\" in block-ignores"), "{}", run.stderr);
    Ok(())
}

#[test]
fn a_tag_of_the_project_still_applies_to_a_docstring() -> TestResult {
    let text = "\"\"\"Send it.\n\nTODO: Handle the redirect.\n\"\"\"\n";
    assert_eq!(check_line_numbers_and_rules("a.py", text, "")?, expected_rules(&[]));
    Ok(())
}

#[test]
fn the_findings_preserve_the_source_columns_of_a_description() -> TestResult {
    let text =
        format!("def f(url):\n    \"\"\"Send it.\n\n    :param url: {BAIT}.\n    :type url: {BAIT}\n    \"\"\"\n");
    let mut items: Vec<(usize, usize, String)> = check_findings("a.py", &text, "[doc-formats]\npython = \"sphinx\"\n")?
        .into_iter()
        .filter(|finding| BAIT_RULES.contains(&finding.rule.as_str()))
        .map(|finding| (finding.line_number, finding.column, finding.rule))
        .collect();
    items.sort();
    let expected = [(4, 17, "british"), (4, 23, "semicolon"), (4, 28, "modals")];
    assert_eq!(
        items,
        expected
            .iter()
            .map(|(line_number, column, rule)| (*line_number, *column, (*rule).to_string()))
            .collect::<Vec<_>>()
    );
    Ok(())
}

#[test]
fn the_findings_of_a_google_entry_preserve_the_source_columns() -> TestResult {
    let text = format!("def f(url):\n    \"\"\"Send it.\n\n    Args:\n        {BAIT} (str): {BAIT}.\n    \"\"\"\n");
    let items: Vec<ParsedFinding> = check_findings("a.py", &text, "[doc-formats]\npython = \"google\"\n")?
        .into_iter()
        .filter(|finding| BAIT_RULES.contains(&finding.rule.as_str()))
        .collect();
    let mut pairs: Vec<(usize, String)> =
        items.iter().map(|finding| (finding.line_number, finding.rule.clone())).collect();
    pairs.sort();
    pairs.dedup();
    assert_eq!(pairs, expected_rules(&[(5, "british"), (5, "modals"), (5, "semicolon")]));
    let first_column = items.iter().map(|finding| finding.column).min().ok_or("no findings")?;
    assert_eq!(first_column, 9 + BAIT.chars().count() + " (str): ".len());
    Ok(())
}

#[test]
fn the_formats_are_in_the_configuration() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    let default_settings = parse_json(&run_check(temp_dir.path(), &["--show-settings"])?.stdout)?;
    assert_eq!(default_settings["doc_formats"]["python"], serde_json::Value::Null);
    let formats_by_language: [(&str, &[&str]); 22] = [
        ("c", &["doxygen"]),
        ("cpp", &["doxygen"]),
        ("objective-c", &["docc"]),
        ("objective-cpp", &["docc"]),
        ("java", &["javadoc"]),
        ("csharp", &["xmldoc"]),
        ("swift", &["docc"]),
        ("javascript", &["jsdoc"]),
        ("javascriptreact", &["jsdoc"]),
        ("typescript", &["typedoc"]),
        ("typescriptreact", &["typedoc"]),
        ("kotlin", &["kdoc"]),
        ("dart", &["dartdoc"]),
        ("lua", &["luacats"]),
        ("php", &["phpdoc"]),
        ("python", &["google", "numpy", "sphinx", "mkdocstrings-google", "mkdocstrings-numpy", "mkdocstrings-sphinx"]),
        ("ruby", &["yard"]),
        ("scala", &["scaladoc"]),
        ("rust", &["rustdoc"]),
        ("go", &["godoc"]),
        ("zig", &["zigdoc"]),
        ("powershell", &["pshelp"]),
    ];
    let keys: Vec<&str> =
        default_settings["doc_formats"].as_object().ok_or("no formats")?.keys().map(String::as_str).collect();
    let mut expected_keys: Vec<&str> = formats_by_language.iter().map(|(language, _)| *language).collect();
    expected_keys.sort_unstable();
    assert_eq!(keys, expected_keys);
    for (language, formats) in formats_by_language {
        // `"none"` names no doc format, so each comment of the language is a plain comment.
        for format in formats.iter().chain(&["none"]) {
            write_file(temp_dir.path(), ".tersely.toml", &format!("[doc-formats]\n{language} = \"{format}\"\n"))?;
            let settings = parse_json(&run_check(temp_dir.path(), &["--show-settings"])?.stdout)?;
            assert_eq!(settings["doc_formats"][language], serde_json::json!(format), "{language}");
        }
    }
    fs::remove_file(temp_dir.path().join(".tersely.toml"))?;
    write_file(temp_dir.path(), "pyproject.toml", "[tool.tersely.doc-formats]\npython = \"sphinx\"\n")?;
    let pyproject_settings = parse_json(&run_check(temp_dir.path(), &["--show-settings"])?.stdout)?;
    assert_eq!(pyproject_settings["doc_formats"]["python"], serde_json::json!("sphinx"));
    let invalid_entries = [
        ("python = \"epytext\"", "expected one of `google`, `numpy`, `sphinx`"),
        ("python = \"Google\"", "expected one of `google`, `numpy`, `sphinx`"),
        ("ruby = \"yard-markdown\"", "expected one of `yard`, `none`"),
        ("cpp = \"javadoc\"", "expected one of `doxygen`, `none`"),
        ("javascript = \"jsdoc-markdown\"", "expected one of `jsdoc`, `none`"),
        ("rust = \"rustdoc-markdown\"", "expected one of `rustdoc`, `none`"),
        ("kotlin = \"dokka\"", "expected one of `kdoc`, `none`"),
        ("dart = \"dart-doc\"", "expected one of `dartdoc`, `none`"),
        ("lua = \"ldoc\"", "expected one of `luacats`, `none`"),
        ("php = \"phpstan\"", "expected one of `phpdoc`, `none`"),
        ("scala = \"scaladoc-wiki\"", "expected one of `scaladoc`, `none`"),
        ("python = 1", "expected a doc format name"),
        ("shellscript = \"jsdoc\"", "has no built-in doc format"),
        ("markdown = \"jsdoc\"", "unknown field `markdown`"),
        ("cpp = { markers = [\"//\"] }", "invalid marker \"//\" in doc-formats.cpp.markers"),
    ];
    for (invalid_entry, message) in invalid_entries {
        write_files(temp_dir.path(), &[("pyproject.toml", &format!("[tool.tersely.doc-formats]\n{invalid_entry}\n"))])?;
        let run = run_check(temp_dir.path(), &[])?;
        assert_eq!(run.code, 2, "{invalid_entry}: {}", run.stderr);
        assert!(run.stderr.contains("pyproject.toml"), "{invalid_entry}: {}", run.stderr);
        assert!(run.stderr.contains(message), "{invalid_entry}: {}", run.stderr);
    }
    Ok(())
}

#[test]
fn a_doc_comment_of_a_language_without_a_format_is_a_plain_comment() -> TestResult {
    // Doxygen reads `@param x` as markup and the text after it as prose.
    // The reader of plain comments reads `@param x` as text.
    // The row below the tag continues its sentence.
    // So the row is prose in Doxygen, and in a plain comment it forms no table.
    let text = "/// Does a thing.\n///\n/// @param x The first\n///        value.\nint f(int x);\n";
    let doxygen_findings = check_line_numbers_and_rules("a.hpp", text, "")?;
    let plain_findings = check_line_numbers_and_rules("a.hpp", text, "[doc-formats]\n")?;
    assert!(!doxygen_findings.contains(&(4, "aligned".to_string())), "{doxygen_findings:?}");
    assert!(!plain_findings.contains(&(4, "aligned".to_string())), "{plain_findings:?}");
    // A plain comment that aligns the text after its tags contains a table.
    let table =
        "// @param first   the first value.\n// @param second  the second value.\nint f(int first, int second);\n";
    assert!(check_line_numbers_and_rules("a.hpp", table, "[doc-formats]\n")?.contains(&(1, "aligned".to_string())));
    Ok(())
}

#[test]
fn the_text_of_a_yard_comment_is_commonmark() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    // A row that starts to the right of the paragraph above it continues that paragraph.
    // A row indented after a line that ends with a colon is text too, as CommonMark reads it.
    let finding_line_numbers = |config: &str, text: &str| -> TestResult<Vec<u64>> {
        write_file(temp_dir.path(), "a.rb", text)?;
        write_file(temp_dir.path(), ".tersely.toml", config)?;
        let run = run_check(temp_dir.path(), &["--format", "json", "--min-severity", "suggestion", "a.rb"])?;
        Ok(parse_json(&run.stdout)?
            .as_array()
            .map_or_else(Vec::new, |items| items.iter().filter_map(|item| item["line"].as_u64()).collect()))
    };
    let paragraph = "# Does a thing.\n#\n# It reads this line\n#   and this line has no stop\ndef f; end\n";
    assert_eq!(finding_line_numbers("[doc-formats]\nruby = \"yard\"\n", paragraph)?, [4]);
    let colon = "# Does a thing.\n#\n# It reads this:\n#   and this line has no stop\ndef f; end\n";
    assert_eq!(finding_line_numbers("[doc-formats]\nruby = \"yard\"\n", colon)?, [3, 4]);
    Ok(())
}

#[test]
fn the_scaladoc_format_decides_what_is_code() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    // Six blanks after the star produce an indent of four columns, which is code in Markdown.
    // The reader of plain comments reads the line as text.
    let text = "/**\n * Does a thing.\n *\n *      Next read the rows\n */\ndef f() = 1\n";
    write_file(temp_dir.path(), "A.scala", text)?;
    let finding_count_for = |config: &str| -> TestResult<usize> {
        write_file(temp_dir.path(), ".tersely.toml", config)?;
        let run = run_check(temp_dir.path(), &["--format", "json", "--min-severity", "suggestion", "A.scala"])?;
        Ok(parse_json(&run.stdout)?.as_array().map_or(0, Vec::len))
    };
    let scaladoc_count = finding_count_for("[doc-formats]\nscala = \"scaladoc\"\n")?;
    let plain_count = finding_count_for("[doc-formats]\n")?;
    assert!(plain_count > scaladoc_count, "scaladoc {scaladoc_count}, plain {plain_count}");
    Ok(())
}

#[test]
fn the_diff_algorithm_flag_overrides_the_key() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    let diff_algorithm_for = |args: &[&str]| -> TestResult<serde_json::Value> {
        let run = run_check(temp_dir.path(), args)?;
        assert_eq!(run.code, 0, "{}", run.stderr);
        Ok(parse_json(&run.stdout)?["diff_algorithm"].clone())
    };
    assert_eq!(diff_algorithm_for(&["--show-settings"])?, serde_json::json!("myers"));
    write_file(temp_dir.path(), ".tersely.toml", "diff-algorithm = \"patience\"\n")?;
    assert_eq!(diff_algorithm_for(&["--show-settings"])?, serde_json::json!("patience"));
    assert_eq!(
        diff_algorithm_for(&["--show-settings", "--diff-algorithm", "histogram"])?,
        serde_json::json!("histogram")
    );
    Ok(())
}

#[test]
fn an_unknown_diff_algorithm_fails_with_the_four_names_from_the_key_and_from_the_flag() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    let names = ["myers", "minimal", "patience", "histogram"];
    write_file(temp_dir.path(), ".tersely.toml", "diff-algorithm = \"bogus\"\n")?;
    let key_run = run_check(temp_dir.path(), &["--show-settings"])?;
    assert_eq!(key_run.code, 2, "{}", key_run.stderr);
    for name in names {
        assert!(key_run.stderr.contains(&format!("`{name}`")), "{}", key_run.stderr);
    }
    fs::remove_file(temp_dir.path().join(".tersely.toml"))?;
    let flag_run = run_check(temp_dir.path(), &["--diff-algorithm", "bogus"])?;
    assert_eq!(flag_run.code, 2, "{}", flag_run.stderr);
    for name in names {
        assert!(flag_run.stderr.contains(name), "{}", flag_run.stderr);
    }
    Ok(())
}

#[test]
fn the_shown_settings_have_the_min_severity_of_the_command_line() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_file(temp_dir.path(), ".tersely.toml", "min-severity = \"error\"\n")?;
    let run = run_check(temp_dir.path(), &["--show-settings", "--min-severity", "suggestion"])?;
    assert_eq!(parse_json(&run.stdout)?["min_severity"], "suggestion");
    Ok(())
}
