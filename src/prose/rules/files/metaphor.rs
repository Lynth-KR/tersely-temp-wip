// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, Entry, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static METAPHOR: Rule = Rule {
    meta: Meta {
        name: "Metaphor",
        reports_as: None,
        description: "An analogy in place of a mechanism.",
        notes: &[
            "Metaphor in place of mechanism.",
            "The failure this rule exists for:",
            "```",
            "Reads as the provenance for the firm grain-matched against the fund.",
            "Load bearing against the user's request for firm context.",
            "```",
            "Every word is English, but none of them say what the code does.",
            "An agent reaches for analogy when it summarizes rather than explains.",
            "So these phrases cluster exactly where a comment is least useful.",
            "To test a flagged line, delete it.",
            "If the reader lost nothing, the line was decoration.",
            "If the reader lost the reason, rewrite the line with the mechanism named.",
            "`the ... story` skips `user`, `news`, `cover`, `short`, `back`, `front` and `success`, and `the shape of the` skips the nouns of data, such as `tensor`.",
        ],
        message: "Metaphor instead of mechanism: '%s'. Say what it does.",
        level: Severity::Error,
        reads: Reads::Default,
        examples: Examples {
            positive: &[
                "You can think of this queue as a ring.",
                "This field acts as a lock.",
                "The caching story is the same.",
                "Match the shape of the problem.",
            ],
            negative: &[
                "This queue stores items in a fixed-size ring.",
                "This field guards concurrent writes.",
                "The parser reads the value as a float.",
                "The parser reads the header as an integer.",
                "Store a sentinel byte at the end.",
                "Return the sentinel if the option has no default.",
                "Write the user story in the tracker.",
                "Check the shape of the tensor.",
                "Record the data  provenance in the report.",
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
        Entry::new("provenance")
            .not_after(&["slsa", "build", "data", "artifact", "image", "package", "chain", "file", "git"]),
        Entry::new("the shape of the").not_before(&[
            "tensor", "array", "matrix", "input", "output", "data", "result", "results", "batch", "image", "buffer",
            "vector", "list", "table", "response", "request", "payload", "message", "object", "record", "schema",
            "signal",
        ]),
        Entry::new("the {} story").not_in_slot(&["user", "news", "cover", "short", "back", "front", "success"]),
    ],
});
