// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static ASSISTANT: Rule = Rule {
    meta: Meta {
        name: "Assistant",
        reports_as: None,
        description: "Chat-assistant voice.",
        notes: &[
            "Chat-assistant voice in committed prose, such as PR descriptions, commit bodies, and docs pasted from a model.",
            "This is almost never intentional, so the level is error.",
        ],
        message: "Assistant voice in committed prose: '%s'. Delete it.",
        level: Severity::Error,
        reads: Reads::Default,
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
