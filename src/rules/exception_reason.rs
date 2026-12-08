// SPDX-License-Identifier: MIT
//! Implements the `ExceptionReason` rule requiring reasons on linter suppression attributes.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use regex::Regex;

use crate::comments::extract::Comment;
use crate::comments::extract::Language;
use crate::diagnostic::{Finding, ProseNeed, RuleDoc, RuleScope};
use crate::rules::{CheckContext, Rule, make_finding};
use crate::text::{
    DOC_MARKERS, blank_spans, directive_find_first, directive_find_ranges, directive_strip_all, has_words, is_license,
    replace_spans_with_code,
};

/// Requires a prose reason on third-party linter directives and Rust `allow`/`expect` attributes.
pub(crate) struct ExceptionReason;

fn rust_allow_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"#!?\[(allow|expect)\("))
}

fn has_reason(comments: &BTreeMap<usize, Comment>, number: usize, own: &str) -> bool {
    if has_words(own) {
        return true;
    }
    let Some(above) = number.checked_sub(1).and_then(|prev| comments.get(&prev)) else {
        return false;
    };
    !above.text.trim().is_empty()
        && directive_find_ranges(&blank_spans(&above.text)).is_empty()
        && !above.code
        && !is_license(&above.text)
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
        let Some(cc) = &ctx.comments else {
            return;
        };
        let rust = cc.language == Some(Language::Rust);
        for (idx, line) in ctx.lines.iter().enumerate() {
            let number = idx + 1;
            let comment = cc.seen.get(&number);
            if let Some(comment) = comment {
                let clean_text = replace_spans_with_code(&comment.text);
                if let Some((start, end)) = directive_find_first(&clean_text)
                    && !has_reason(cc.seen, number, &directive_strip_all(&clean_text))
                {
                    let matched = &clean_text[start..end];
                    let column = line.find(matched).map_or(1, |byte_pos| line[..byte_pos].chars().count() + 1);
                    let message = format!(
                        "the linter exception \"{matched}\" has no reason: write why the code needs it, ask for the reason if the code does not show it, or delete the exception if the check passes without it"
                    );
                    out.push(make_finding(number, self.id(), message, None, column));
                }
            }
            if rust && let Some(allow) = rust_allow_re().find(line) {
                let end = ctx.lines.len().min(idx + 6);
                let joined = ctx.lines[idx..end].join("\n");
                let attr_block = joined.split_once(']').map_or(joined.as_str(), |(before, _)| before);
                let own = comment.map_or("", |c| c.text.as_str());
                if !attr_block.contains("reason") && !has_reason(cc.seen, number, own) {
                    let column = line[..allow.start()].chars().count() + 1;
                    out.push(make_finding(
                        number,
                        self.id(),
                        "a Rust allow or expect attribute has no reason: give it in `reason` or in a comment, or ask for it if the code does not show it",
                        None,
                        column,
                    ));
                }
            }
        }
    }
}
