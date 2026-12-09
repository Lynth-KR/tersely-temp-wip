// SPDX-License-Identifier: MIT

use super::super::engine::{Class, Kind, RegexMatcher, RegexSpec};
use super::super::rule::{Examples, Meta, Reads, Rule};
use super::passive_voice::PASSIVE_VOICE;
use crate::diagnostic::Severity;

pub(super) static PASSIVE_GET: Rule = Rule {
    meta: Meta {
        name: "PassiveGet",
        reports_as: Some(&PASSIVE_VOICE),
        description: "A get-verb followed by a past participle.",
        notes: &[
            "The get-passive, such as `gets run` or `got deleted`, which `PassiveVoice` does not match.",
            "Tersely reports this rule as `PassiveVoice`.",
            "The participle follows the verb right away, so a determiner and an adjective, as in `gets a fixed date`, do not match.",
        ],
        message: "Passive voice. If the code shows the actor and the actor matters, name it in the active voice. Otherwise keep it.",
        level: Severity::Warning,
        reads: Reads::Default,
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

static MATCHER: RegexMatcher = RegexMatcher::new(RegexSpec {
    kind: Kind::Pattern,
    ascii: true,
    ignore_case: true,
    tokens: &[r"\b(?:get|gets|got|getting|gotten)\s+(?P<participle>(?!wrong\b)\w+)"],
    exceptions: &[],
    classes: &[("participle", Class::Participle)],
});
