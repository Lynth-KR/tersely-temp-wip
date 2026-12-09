// SPDX-License-Identifier: MIT
//! This module implements the `ExceptionReason` rule, which requires reasons on linter suppression attributes.

use std::sync::LazyLock;

use regex::Regex;

use crate::diagnostic::{Finding, ProseNeed, RuleDoc, RuleScope};
use crate::extract::comments::extract::Language;
use crate::extract::text::{
    blank_spans, directive_find_first, directive_find_ranges, directive_strip_all, has_words, is_license,
    replace_spans_with_code,
};
use crate::rules::{CheckContext, CommentContext, Rule};

/// This rule requires a prose reason on third-party linter directives and Rust `allow`/`expect` attributes.
pub(crate) struct ExceptionReason;

const DOC_MARKERS: &[&str] = &["///", "//!", "/**", "/*!", "\"\"\""];

static RUST_ALLOW_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"#!?\[(allow|expect)\("));

fn has_reason(comments: &CommentContext<'_>, number: usize, own: &str) -> bool {
    if has_words(own) {
        return true;
    }
    let Some(above) = number.checked_sub(1).and_then(|prev| comments.seen(prev)) else {
        return false;
    };
    !above.text.trim().is_empty()
        && directive_find_ranges(&blank_spans(&above.text)).is_empty()
        && !above.code
        && !is_license(&above.text)
        // The doc comment of an item is not the reason of an `allow` or a `noqa` below it.
        && !DOC_MARKERS.contains(&above.marker.as_str())
}

impl Rule for ExceptionReason {
    fn id(&self) -> &'static str {
        "ExceptionReason"
    }

    fn description(&self) -> &'static str {
        "A linter exception with no reason next to it."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::CommentsOnly
    }

    fn prose_need(&self) -> ProseNeed {
        ProseNeed::Never
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            name: "a.py",
            bad: "x = 1  # noqa: E501\n".to_string(),
            good: "x = 1  # noqa: E501 The URL is longer than a line.\n".to_string(),
            remedy: "Give the reason for the exception next to it.",
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, out: &mut Vec<Finding>) {
        let Some(cc) = ctx.code() else {
            return;
        };
        let rust = cc.language == Some(Language::Rust);
        for (idx, line) in ctx.lines.iter().enumerate() {
            let number = idx + 1;
            let comment = cc.seen(number);
            if let Some(comment) = comment {
                let clean_text = replace_spans_with_code(&comment.text);
                if let Some((start, end)) = directive_find_first(&clean_text)
                    && !has_reason(cc, number, &directive_strip_all(&clean_text))
                {
                    let matched = &clean_text[start..end];
                    let column = line.find(matched).map_or(1, |at| ctx.column(number, at));
                    let message = format!(
                        "the linter exception \"{matched}\" has no reason: write why the code needs it, ask for the reason if the code does not show it, or delete the exception if the check passes without it"
                    );
                    out.push(self.finding(number, column, message));
                }
            }
            if rust && let Some(allow) = RUST_ALLOW_RE.find(line) {
                // The search stops six lines after the attribute.
                // So it does not join the rest of the file for each attribute.
                let end = ctx.lines.len().min(idx + 6);
                let joined = ctx.lines[idx..end].join("\n");
                let attr_block = joined.split_once(']').map_or(joined.as_str(), |(before, _)| before);
                let own = comment.map_or("", |c| c.text.as_str());
                if !attr_block.contains("reason") && !has_reason(cc, number, own) {
                    let column = ctx.column(number, allow.start());
                    out.push(self.finding(
                        number,
                        column,
                        "a Rust allow or expect attribute has no reason: give it in `reason` or in a comment, or ask for it if the code does not show it",
                    ));
                }
            }
        }
    }
}
