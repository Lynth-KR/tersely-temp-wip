// SPDX-License-Identifier: MIT
//! This module implements the `modals` rule, which forbids weak or ambiguous modal verbs.

use std::sync::LazyLock;

use regex::Regex;

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope};
use crate::rules::report::push_unit_finding;
use crate::rules::{CheckContext, Rule};
use crate::text::position::ByteOffset;

/// This rule rejects modal verbs other than `can`, `will`, or `must`.
pub(crate) struct Modals;

static MODAL_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\b(?:[Ss]hould|[Ww]ould|may|[Mm]ight|[Cc]ould|[Ss]hall)\b"));

fn modal_suggestion(word: &str) -> Option<&'static str> {
    Some(match word {
        "should" => {
            "use \"must\" for what a caller or a user has to do, or state the reason why an expectation is true, and ask for the reason if the code does not show it"
        }
        "would" => {
            "state the claim and its condition without \"would\": \"will\" for a result that follows, or the present or the past tense for a fact, and ask for the condition if the text and the code do not show it"
        }
        "could" | "might" => {
            "use \"can\" for a possibility and retain its condition, or ask for the condition if the code does not show it"
        }
        "may" => "use \"can\" for a possibility or a permission",
        "shall" => "use \"must\" for a requirement, or \"will\" for a fact",
        _ => return None,
    })
}

impl Rule for Modals {
    fn id(&self) -> &'static str {
        "modals"
    }

    fn description(&self) -> &'static str {
        "A modal verb other than `can`, `will` or `must`."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::Prose
    }

    fn applies_to_commit_msg(&self) -> bool {
        true
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.py",
            bad_example: "# The index should never be negative here.\n".to_string(),
            good_example: "# `parse` rejects a negative index, so the index cannot be negative here.\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports `should`, `would`, `may`, `might`, `could` and `shall`.",
                    "It accepts `can`, `will` and `must`.",
                    "A verb in capitals, such as `SHOULD`, is no finding, and neither is `May`, the name of a month.",
                ],
                reason: &[
                    "Such a verb allows two readings, so a reader must guess the strength of the claim.",
                    "For example, `should` can state a requirement, advice or an expectation, and `may` can state a permission or a possibility.",
                ],
                resolution: &[
                    "- For a requirement on a caller or a user, use `must`.",
                    "- For a possibility or a permission, use `can`, and retain its condition.",
                    "- For a result that follows, use `will`.",
                    "- For an expectation or advice, state the fact behind it, with its reason or its condition.",
                ],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        for unit in &ctx.prose.units {
            for matched in MODAL_RE.find_iter(&unit.text) {
                let word = matched.as_str();
                let Some(suggestion) = modal_suggestion(&word.to_ascii_lowercase()) else {
                    continue;
                };
                push_unit_finding(
                    self,
                    ctx,
                    findings,
                    unit,
                    ByteOffset::new(matched.start()),
                    format!("the modal verb \"{word}\": {suggestion}"),
                );
            }
        }
    }
}
