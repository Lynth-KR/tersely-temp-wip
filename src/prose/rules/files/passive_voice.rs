// SPDX-License-Identifier: MIT

use super::super::engine::Class;
use super::super::participle::{AuxiliaryParticiple, AuxiliarySpec};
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
            "The participle is a word of the set of past participles (`src/prose/participles.txt`, with the corrections of `participle-corrections.txt`).",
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

static MATCHER: AuxiliaryParticiple = AuxiliaryParticiple::new(AuxiliarySpec {
    auxiliaries: &["am", "is", "are", "was", "were", "be", "been", "being"],
    max_gap: 1,
    gap_not: &["a", "an", "the", "this", "that", "its", "our", "their", "each", "every", "no", "any"],
    class: Class::Participle,
    context: "be",
});
