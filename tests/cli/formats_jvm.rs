// SPDX-License-Identifier: MIT
//! Tests the findings of the Doxygen, Javadoc, KDoc and Scaladoc doc comments end to end.

use crate::common::{TestResult, git_init, parse_findings, run_check, write_file};

/// Returns a doc comment of a style: `///`, `//!`, `/**` or `/*!`.
fn block(style: &str, lines: &[&str]) -> String {
    if style == "///" || style == "//!" {
        return lines.iter().map(|line| format!("{style} {line}").trim_end().to_string() + "\n").collect();
    }
    let body: String = lines.iter().map(|line| format!(" * {line}").trim_end().to_string() + "\n").collect();
    format!("{style}\n{body} */\n")
}

/// The built-in rules, which check the structure of the comments and need no Vale alert.
const STRUCTURAL_RULES: &str = "select = [\"Aligned\", \"Ascii\", \"Banner\", \"British\", \"CommentedOutCode\", \
    \"CppLineComment\", \"ExceptionReason\", \"Fragment\", \"LineBreak\", \"LineLength\", \"Modals\", \
    \"OneSentencePerLine\", \"Semicolon\", \"Sentence\", \"SentenceLength\", \"Terms\", \
    \"UnusedSuppression\"]\n";

/// Checks the file `name` with all severities and the built-in rules, and returns its `(line, rule)` pairs.
fn rules_of(name: &str, text: &str) -> TestResult<Vec<(usize, String)>> {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_file(tmp.path(), ".tersely.toml", STRUCTURAL_RULES)?;
    write_file(tmp.path(), name, text)?;
    let proc = run_check(tmp.path(), &["--min-severity", "suggestion", name])?;
    assert!(proc.code <= 1, "{}", proc.stderr);
    Ok(parse_findings(&proc.stdout)?.into_iter().map(|f| (f.line, f.rule)).collect())
}

mod doxygen_tests {
    use super::{TestResult, block, rules_of};

    #[test]
    fn the_brief_description_is_checked_as_any_other_text() -> TestResult {
        for command in ["@brief", "\\brief", "@short", "@note"] {
            let text =
                block("///", &["@file a.hpp", &format!("{command} comparison: less than or equal.")]) + "int f();\n";
            assert_eq!(rules_of("a.hpp", &text)?, [(2, "Fragment".to_string())], "{command}");
        }
        Ok(())
    }

    #[test]
    fn a_doc_comment_with_the_commands_gives_no_finding() -> TestResult {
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
                "@see Other",
            ],
        );
        assert_eq!(rules_of("a.hpp", &(text + "int read();\n"))?, []);
        Ok(())
    }
}

mod javadoc_tests {
    use super::{TestResult, block, rules_of};

    #[test]
    fn a_doc_comment_with_the_tags_gives_no_finding() -> TestResult {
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
        assert_eq!(rules_of("A.java", &(text + "int f() {}\n"))?, []);
        Ok(())
    }
}

mod kdoc_tests {
    use super::{TestResult, block, rules_of};

    #[test]
    fn a_doc_comment_with_the_tags_gives_no_finding() -> TestResult {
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
        assert_eq!(rules_of("a.kt", &(text + "fun read() {}\n"))?, []);
        Ok(())
    }
}

mod java_markdown_tests {
    use super::{TestResult, block, rules_of};

    #[test]
    fn the_name_of_a_parameter_is_no_finding() -> TestResult {
        let text = block("///", &["Does a thing.", "", "@param maxAge the age of the entry.", "@return the thing."]);
        assert_eq!(rules_of("A.java", &(text + "int f(int maxAge) {}\n"))?, []);
        Ok(())
    }

    #[test]
    fn a_doc_comment_with_the_tags_gives_no_finding() -> TestResult {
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
        assert_eq!(rules_of("A.java", &(text + "int f() {}\n"))?, []);
        Ok(())
    }
}

mod scaladoc_tests {
    use super::{TestResult, block, rules_of};

    #[test]
    fn the_name_of_a_parameter_is_no_finding() -> TestResult {
        let text = block("/**", &["Does a thing.", "", "@param maxAge the age of the entry.", "@return the thing."]);
        assert_eq!(rules_of("A.scala", &(text + "def f(maxAge: Int): Int = 1\n"))?, []);
        Ok(())
    }

    #[test]
    fn a_doc_comment_with_the_tags_gives_no_finding() -> TestResult {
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
                "@since Version 1.5.",
                "@define coll map",
            ],
        );
        assert_eq!(rules_of("A.scala", &(text + "def f() = 1\n"))?, []);
        Ok(())
    }
}
