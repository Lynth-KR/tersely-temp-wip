// SPDX-License-Identifier: MIT
//! This module implements the `exception-reason` rule, which requires a reason for each linter exception.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope};
use crate::parse::CommentKind;
use crate::parse::is_license;
use crate::rules::{CheckContext, CommentContext, Rule};
use crate::text::position::LineNumber;
use crate::text::words::has_three_alphabetic_words;

/// This rule requires a prose reason on third-party linter directives and Rust `allow`/`expect` attributes.
pub(crate) struct ExceptionReason;

static CODE_SPAN_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"`[^`]*`"));

/// Returns `text` with ` CODE ` in place of each code span in backticks.
fn text_with_code_placeholders(text: &str) -> Cow<'_, str> {
    // Without the placeholder, one name, such as `std::vector<int>`, provides the three words of a reason.
    CODE_SPAN_RE.replace_all(text, " CODE ")
}

fn has_reason(comments: &CommentContext<'_>, number: LineNumber, same_line_text: &str) -> bool {
    if has_three_alphabetic_words(same_line_text) {
        return true;
    }
    let Some(previous_number) = number.previous() else {
        return false;
    };
    let Some(previous_comment) = comments.non_directive(previous_number) else {
        return false;
    };
    !previous_comment.trimmed_uncommented_text.is_empty()
        && !comments.tool_directive_lines.contains(&previous_number)
        && !previous_comment.is_code
        && !is_license(&previous_comment.trimmed_uncommented_text)
        // The doc comment of an item is not the reason of an `allow` or a `noqa` below it.
        && previous_comment.kind != CommentKind::Doc
}

impl Rule for ExceptionReason {
    fn id(&self) -> &'static str {
        "exception-reason"
    }

    fn description(&self) -> &'static str {
        "A linter exception with no reason next to it."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::CommentsOnly
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.py",
            bad_example: "x = 1  # noqa: E501\n".to_string(),
            good_example: "x = 1  # noqa: E501 The URL is longer than a line.\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports a suppression of another linter without a reason next to it, such as these:",
                    "",
                    "- `# noqa: E501` in Python",
                    "- `//nolint:govet` in Go",
                    "- `// NOLINT` in C++",
                    "- An exclusion from the coverage, such as `# pragma: no cover`",
                    "- An `allow` or `expect` attribute of Rust",
                    "",
                    "The reason is at least three words on the line of the suppression, or a plain comment on the line above it.",
                    "In Rust, the argument `reason` of the attribute is a reason too.",
                ],
                reason: &["A suppression hides an error, and the next reader must know why the code needs it."],
                resolution: &[
                    "- State the reason next to the suppression, or in Rust in `reason = \"...\"`.",
                    "- If the code does not show the reason, ask for it.",
                    "- If the check passes without the suppression, delete it.",
                ],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        let Some(comments) = ctx.comment_context() else {
            return;
        };
        for (&number, exception) in comments.exceptions {
            if comments.non_directive(number).is_some()
                && !has_reason(comments, number, &text_with_code_placeholders(&exception.rest_of_comment))
            {
                let exception_text = &exception.text;
                let column = ctx.column(number, exception.offset);
                let message = format!(
                    "the linter exception \"{exception_text}\" has no reason: write why the code needs it, ask for the reason if the code does not show it, or delete the exception if the check passes without it"
                );
                findings.push(self.finding(number, column, message));
            }
        }
        for &place in comments.unreasoned_lint_attributes {
            let same_line_text =
                comments.non_directive(place.line).map_or("", |comment| comment.trimmed_uncommented_text.as_str());
            if !has_reason(comments, place.line, same_line_text) {
                let column = ctx.column(place.line, place.offset);
                findings.push(self.finding(
                    place.line,
                    column,
                    "a Rust allow or expect attribute has no reason: state it in `reason` or in a comment, or ask for it if the code does not show it",
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_with_code_placeholders_replaces_each_code_span_with_a_placeholder() {
        assert_eq!(text_with_code_placeholders("a `bc` d"), "a  CODE  d");
    }
}
