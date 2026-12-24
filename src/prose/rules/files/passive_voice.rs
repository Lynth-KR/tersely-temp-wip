// SPDX-License-Identifier: MIT

use super::super::class::WordClassKind;
use super::super::participle::{AuxiliaryParticiple, AuxiliarySpec};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static PASSIVE_VOICE: Rule = Rule {
    meta: Meta {
        name: "passive-voice",
        reports_as: None,
        description: "A be-verb followed by a past participle.",
        explanation: Explanation {
            coverage: &[
                "The rule reports a be-verb with a past participle, such as `is drawn` or `is not deleted`.",
                "One word can be between the two, but not a determiner, as in `is a named set`.",
                "A participle that is only an adjective, such as `undefined`, is no finding.",
            ],
            reason: &[
                "The passive voice does not say who does the action.",
                "ASD-STE100 (Simplified Technical English), Issue 9, asks for the active voice (rule 3.6).",
                "In descriptive text, it accepts a passive where the agent is unknown.",
                "A passive is also correct where the actor does not matter, so the severity is `suggestion`.",
            ],
            resolution: &[
                "- If the code shows the actor and the actor matters, name it in the active voice.",
                "- Otherwise retain the passive.",
            ],
        },
        message: "Passive voice. If the code shows the actor and the actor matters, name it in the active voice. Otherwise retain the passive.",
        // A passive is correct where the actor is unknown or irrelevant, and no matcher can distinguish that case.
        // As a warning, the rule forced writers to name actors that the sentence does not need.
        severity: Severity::Suggestion,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &[
                "The glyph is drawn by FreeType.",
                "The files were written to disk.",
                "The value is not deleted by the cleanup.",
                "The list is split in two.",
                "The state was frozen here.",
            ],
            negative: &[
                "FreeType draws the glyph.",
                "The engine writes the files to disk.",
                "It is a named set.",
                "The value is needed here.",
                "The model and solver are gone.",
                "The name is undefined here.",
                "The branch is the merged one.",
            ],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: AuxiliaryParticiple = AuxiliaryParticiple::new(AuxiliarySpec {
    auxiliaries: &["am", "is", "are", "was", "were", "be", "been", "being"],
    max_gap: 1,
    excluded_gap_words: &["a", "an", "the", "this", "that", "its", "our", "their", "each", "every", "no", "any"],
    class: WordClassKind::Participle,
    context: "be",
});
