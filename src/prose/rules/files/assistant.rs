// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static ASSISTANT: Rule = Rule {
    meta: Meta {
        name: "assistant",
        reports_as: None,
        description: "Chat-assistant voice.",
        explanation: Explanation {
            coverage: &[
                "The rule reports a phrase of a chat assistant, such as `I hope this helps` or `Great question`.",
            ],
            reason: &[
                "Such a phrase remains in a text that a model wrote, and it states no fact about the subject.",
                "An author almost never writes it on purpose, so the severity is `error`.",
            ],
            resolution: &["Delete the phrase, or state the fact or the instruction without it."],
        },
        message: "'%s' states no fact about the subject. Delete it, or state the fact or the instruction without it.",
        severity: Severity::Error,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &["Great catch! I hope this helps.", "Feel free to ask if you have any questions."],
            negative: &["Fix the off-by-one bound in the loop."],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases = Phrases::new(PhraseSpec {
    boundary: Boundary::Unicode,
    plain: &[
        "(great|excellent|good) (question|point|catch)",
        "you're absolutely (right|correct)",
        "i apologize for (the|any) confusion",
        "i hope this helps",
        "let me know if you (have any|need)",
        "feel free to (ask|reach out|let me know)",
        "as an ai",
        "i'd be happy to",
        "certainly!",
        "of course!",
        "here's (a breakdown|the breakdown|what i|how it works)",
        "in summary,",
    ],
    entries: &[],
});
