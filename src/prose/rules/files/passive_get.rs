// SPDX-License-Identifier: MIT

use super::super::class::WordClassKind;
use super::super::participle::{AuxiliaryParticiple, AuxiliarySpec};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use super::passive_voice::PASSIVE_VOICE;
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static PASSIVE_GET: Rule = Rule {
    meta: Meta {
        name: "passive-get",
        reports_as: Some(&PASSIVE_VOICE),
        description: "A get-verb followed by a past participle.",
        explanation: Explanation {
            coverage: &[
                "The rule also reports a form of `get` right before a past participle, such as `gets run` or `got deleted`.",
            ],
            reason: &[],
            resolution: &[],
        },
        message: "Passive voice. If the code shows the actor and the actor matters, name it in the active voice. Otherwise retain the passive.",
        severity: Severity::Suggestion,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &["The test gets run twice.", "The file got deleted by the cleanup."],
            negative: &[
                "The synthetic fonts get a fixed date.",
                "A model easily gets wrong by hand.",
                "The parser gets the next token.",
            ],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: AuxiliaryParticiple = AuxiliaryParticiple::new(AuxiliarySpec {
    auxiliaries: &["get", "gets", "got", "getting", "gotten"],
    max_gap: 0,
    excluded_gap_words: &[],
    class: WordClassKind::Participle,
    context: "get",
});
