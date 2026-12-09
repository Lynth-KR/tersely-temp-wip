// SPDX-License-Identifier: MIT

use super::super::engine::{Class, Kind, RegexMatcher, RegexSpec};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static PASSIVE_VOICE: Rule = Rule {
    meta: Meta {
        name: "PassiveVoice",
        reports_as: None,
        description: "A be-verb followed by a past participle.",
        notes: &[
            "ASD-STE100: use the active voice in procedures, and prefer it in descriptive text.",
            "The rule matches a be-verb followed by a past participle, or by one word and a past participle.",
            "The participle is a word of the set of past participles (`src/prose/participles.txt`).",
            "It excludes determiners between the be-verb and the participle, and pure participial adjectives.",
        ],
        message: "Passive voice. If the code shows the actor and the actor matters, name it in the active voice. Otherwise keep it.",
        level: Severity::Warning,
        reads: Reads::Default,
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

static MATCHER: RegexMatcher = RegexMatcher::new(RegexSpec {
    kind: Kind::Pattern,
    ascii: true,
    ignore_case: true,
    tokens: &[
        r"\b(?:am|is|are|was|were|be|been|being)\s+(?P<participle>(?!(?:gone|needed|preferred|deprecated|disabled|enabled|supported|unknown)\b)\w+)",
        r"\b(?:am|is|are|was|were|be|been|being)\s+(?!(?:a|an|the|this|that|its|our|their|each|every|no|any)\b)\w+\s+(?P<participle>(?!(?:gone|needed|preferred|deprecated|disabled|enabled|supported|unknown)\b)\w+)",
    ],
    exceptions: &[],
    classes: &[("participle", Class::Participle)],
});
