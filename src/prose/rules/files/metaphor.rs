// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, Entry, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Rule, RuleScope};
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static METAPHOR: Rule = Rule {
    meta: Meta {
        name: "metaphor",
        reports_as: None,
        description: "An analogy in place of a mechanism.",
        explanation: Explanation {
            coverage: &[
                "The rule reports a comparison or a figure of speech, such as `acts as a`, `think of this as`, `akin to` and `load-bearing`.",
                "A literal use, such as `reads as a float` or `load-bearing wall`, is no finding.",
            ],
            reason: &["A comparison or a figure of speech does not say what the code does."],
            resolution: &[
                "- State in literal words what the thing is or does.",
                "- If two things are alike, state how they are alike.",
                "- If the sentence says nothing without the comparison, delete it.",
            ],
        },
        message: "'%s' can be a figure of speech or an inexact comparison. State in literal words what the thing is or does, or how the two things are alike.",
        severity: Severity::Error,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &[
                "You can think of this queue as a ring.",
                "This field acts as a lock.",
                "The caching story is the same.",
            ],
            negative: &[
                "This queue stores items in a fixed-size ring.",
                "This field guards concurrent writes.",
                "The parser reads the value as a float.",
                "The parser reads the header as an integer.",
                "Store a sentinel byte at the end.",
                "Return the sentinel if the option has no default.",
                "Write the user story in the tracker.",
            ],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases = Phrases::new(PhraseSpec {
    boundary: Boundary::Ascii,
    plain: &[
        "read(s|) as (the|an)",
        "think of (this|it|that|these) as",
        "you can think of",
        "is (essentially|basically|effectively|conceptually) (a|an|the)",
        "act(s|) (as|like) (a|an|the)",
        "behave(s|) like (a|an|the)",
        "stand(s|) in for",
        "much like (a|an|the)",
        "akin to",
        "analogous to",
        "the {} equivalent of",
        "in the same way that",
        "grain(-| )matched",
        "grain of (truth|salt)",
        "(against|with|matched against) the grain",
        "surface area of",
        "first(-| )class (citizen|concept|notion)",
    ],
    entries: &[
        Entry::new("read(s|) as a").not_before(&[
            "float", "int", "integer", "string", "bool", "boolean", "byte", "bytes", "char", "number", "list", "map",
            "dict", "set", "struct", "table", "record", "stream", "file", "vector", "array", "slice", "tuple",
            "object", "value", "pointer", "buffer", "token", "node",
        ]),
        Entry::new("load(-| )bearing").not_before(&[
            "wall",
            "walls",
            "beam",
            "beams",
            "column",
            "columns",
            "member",
            "members",
            "structure",
            "capacity",
        ]),
        Entry::new("the {} story").not_in_slot(&["user", "news", "cover", "short", "back", "front", "success"]),
    ],
});
