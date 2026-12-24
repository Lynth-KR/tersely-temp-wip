// SPDX-License-Identifier: MIT
//! This file tests the findings of the Doxygen, Javadoc, KDoc and Scaladoc doc comments end to end.

use crate::harness::{DOC_FORMATS, TestResult, git_init, parse_findings, run_check, write_file};

/// Returns a doc comment in one of the styles `///`, `//!`, `/**` or `/*!`.
fn block(style: &str, lines: &[&str]) -> String {
    if style == "///" || style == "//!" {
        return lines.iter().map(|line| format!("{style} {line}").trim_end().to_string() + "\n").collect();
    }
    let body: String = lines.iter().map(|line| format!(" * {line}").trim_end().to_string() + "\n").collect();
    format!("{style}\n{body} */\n")
}

/// The tests of this file select these built-in rules and `terms`.
const STRUCTURAL_RULES: &str = "\
    aligned,ambiguous-sentence-boundary,ascii,banner,british,code-like-comment,cpp-line-comment,\
    exception-reason,fragment,line-length,modals,one-sentence-per-line,semicolon,sentence,sentence-length,terms,unused-suppression";

/// Checks the file `name` with all severities and `STRUCTURAL_RULES`, and returns its `(line_number, rule)` pairs.
fn check_line_numbers_and_rules(name: &str, text: &str) -> TestResult<Vec<(usize, String)>> {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_file(temp_dir.path(), name, text)?;
    write_file(temp_dir.path(), ".tersely.toml", &DOC_FORMATS)?;
    let run = run_check(temp_dir.path(), &["--min-severity", "suggestion", "--select", STRUCTURAL_RULES, name])?;
    assert!(run.code <= 1, "{}", run.stderr);
    Ok(parse_findings(&run.stdout)?.into_iter().map(|finding| (finding.line_number, finding.rule)).collect())
}

mod doxygen_tests {
    use super::{TestResult, block, check_line_numbers_and_rules};

    #[test]
    fn the_brief_description_is_checked_as_any_other_text() -> TestResult {
        for command in ["@brief", "\\brief", "@short", "@note"] {
            let text =
                block("///", &["@file a.hpp", &format!("{command} comparison: less than or equal.")]) + "int f();\n";
            assert_eq!(check_line_numbers_and_rules("a.hpp", &text)?, [(2, "fragment".to_string())], "{command}");
        }
        Ok(())
    }

    #[test]
    fn a_doc_comment_with_the_commands_produces_no_finding() -> TestResult {
        let text = block(
            "///",
            &[
                "@brief Reads the rows of a table.",
                "",
                "It reads each row with \\c next and \\ref Row \"a row\".",
                "",
                "@param[in] table The table that the reader reads.",
                "@tparam T The type of each value.",
                "@retval 0 On success.",
                "@throws std::runtime_error If the read fails.",
                "@return The count of rows.",
                "",
                "@code{.cpp}",
                "auto rows = read(table, 12345678901234567890123456789012345678901234567890123456789012);",
                "@endcode",
                "@see Other.",
            ],
        );
        assert_eq!(check_line_numbers_and_rules("a.hpp", &(text + "int read();\n"))?, []);
        Ok(())
    }
}

mod javadoc_tests {
    use super::{TestResult, block, check_line_numbers_and_rules};

    #[test]
    fn a_doc_comment_with_the_tags_produces_no_finding() -> TestResult {
        let text = block(
            "/**",
            &[
                "Returns the value of {@code key}.",
                "<p>",
                "It reads the {@link Map#get(Object) getter} once.",
                "",
                "<pre>{@code",
                "var rows = read(table, 12345678901234567890123456789012345678901234567890123456789012);",
                "}</pre>",
                "",
                "@param <T> The type of the value.",
                "@param key The key of the value.",
                "@return The value, or {@code null}.",
                "@throws IllegalStateException If the map is closed.",
                "@see Map",
                "@since 1.5",
            ],
        );
        assert_eq!(check_line_numbers_and_rules("A.java", &(text + "int f() {}\n"))?, []);
        Ok(())
    }
}

mod kdoc_tests {
    use super::{TestResult, block, check_line_numbers_and_rules};

    #[test]
    fn a_doc_comment_with_the_tags_produces_no_finding() -> TestResult {
        let text = block(
            "/**",
            &[
                "Returns the [Reader] of the table.",
                "",
                "It reads each row with [next][Reader.next].",
                "",
                "```kotlin",
                "val rows = read(table, 12345678901234567890123456789012345678901234567890123456789012)",
                "```",
                "",
                "@param table The table that the reader reads.",
                "@return The reader.",
                "@throws IOException If the read fails.",
                "@sample samples.read",
                "@since 1.2",
            ],
        );
        assert_eq!(check_line_numbers_and_rules("a.kt", &(text + "fun read() {}\n"))?, []);
        Ok(())
    }
}

mod java_markdown_tests {
    use super::{TestResult, block, check_line_numbers_and_rules};

    #[test]
    fn the_name_of_a_parameter_is_no_finding() -> TestResult {
        let text = block("///", &["Does a thing.", "", "@param maxAge the age of the entry.", "@return the thing."]);
        assert_eq!(check_line_numbers_and_rules("A.java", &(text + "int f(int maxAge) {}\n"))?, []);
        Ok(())
    }

    #[test]
    fn a_doc_comment_with_the_tags_produces_no_finding() -> TestResult {
        let text = block(
            "///",
            &[
                "Returns the value of [Map#get(Object) the getter] for `key`.",
                "It reads {@code key} once.",
                "",
                "```java",
                "var rows = read(table, 12345678901234567890123456789012345678901234567890123456789012);",
                "```",
                "",
                "@param <T> The type of the value.",
                "@param key The key of the value.",
                "@return The value, or {@code null}.",
                "@throws IllegalStateException If the map is closed.",
                "@see Map",
                "@since 1.5",
            ],
        );
        assert_eq!(check_line_numbers_and_rules("A.java", &(text + "int f() {}\n"))?, []);
        Ok(())
    }
}

mod scaladoc_tests {
    use super::{TestResult, block, check_line_numbers_and_rules};

    #[test]
    fn the_name_of_a_parameter_is_no_finding() -> TestResult {
        let text = block("/**", &["Does a thing.", "", "@param maxAge the age of the entry.", "@return the thing."]);
        assert_eq!(check_line_numbers_and_rules("A.scala", &(text + "def f(maxAge: Int): Int = 1\n"))?, []);
        Ok(())
    }

    #[test]
    fn a_doc_comment_with_the_tags_produces_no_finding() -> TestResult {
        let text = block(
            "/**",
            &[
                "Returns the value of [[Map.get the getter]] for `key`.",
                "It reads the $coll once.",
                "",
                "{{{",
                "val rows = read(table, 12345678901234567890123456789012345678901234567890123456789012)",
                "}}}",
                "",
                "@param key The key of the value.",
                "@return The value, or {@code null}.",
                "@throws IllegalStateException If the map is closed.",
                "@see [[Map]]",
                "@since 1.5",
                "@define coll map",
            ],
        );
        // The definition of `@define` is prose, and `map` has no stop.
        assert_eq!(check_line_numbers_and_rules("A.scala", &(text + "def f() = 1\n"))?, [(14, "sentence".to_string())]);
        Ok(())
    }
}
