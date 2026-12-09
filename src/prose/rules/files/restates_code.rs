// SPDX-License-Identifier: MIT

use super::super::phrases::{Boundary, Entry, PhraseSpec, Phrases};
use super::super::rule::{Examples, Meta, Reads, Rule};
use crate::diagnostic::Severity;

pub(super) static RESTATES_CODE: Rule = Rule {
    meta: Meta {
        name: "RestatesCode",
        reports_as: None,
        description: "A comment that repeats the code.",
        notes: &[
            "Docstrings and comments that paraphrase the line below them.",
            "A comment earns its place by saying something that the code cannot say.",
            "For example, it says why the code takes this approach, what breaks otherwise, or which constraint forced the shape.",
            "A comment that re-reads the signature in prose costs a line and pays nothing.",
            "A phrase counts at the start of a sentence only.",
        ],
        message: "'%s' repeats the code. Rewrite the sentence to remove the repetition and keep each claim the reader needs.",
        level: Severity::Error,
        reads: Reads::Default,
        examples: Examples {
            positive: &["This function returns the merged font.", "Iterate over all glyphs in the table."],
            negative: &[
                "Return early because an empty table breaks FreeType.",
                "Skip the record that this function returns.",
                "This function does neither, because callers expect raw units.",
                "Call it to get the value of the flag.",
                "Pass the key, because this function returns the first match only.",
            ],
        },
    },
    matcher: &MATCHER,
};

static MATCHER: Phrases = Phrases::new(PhraseSpec {
    boundary: Boundary::Ascii,
    plain: &[
    ],
    entries: &[
        Entry::new("this (function|method|class|helper|module|file|script|property|field) (is responsible for |simply |just |)(return(s|ing|)|tak(e|es|ing)|accept(s|ing|)|handl(e|es|ing)|manag(e|es|ing)|perform(s|ing|)|provid(e|es|ing)|allow(s|ing|)|enabl(e|es|ing)|represent(s|ing|)|stor(e|es|ing)|hold(s|ing|))").at_sentence_start(),
        Entry::new("this (function|method|class|helper|module|file|script|property|field) (is responsible for |simply |just |)do(es|ing|)").at_sentence_start().not_before(&["neither", "not"]),
        Entry::new("(helper|utility|convenience) (function|method|class|type)").at_sentence_start(),
        Entry::new("a (simple|small|thin|lightweight) wrapper (around|for|over)").at_sentence_start(),
        Entry::new("(simply|just) return(s|)").at_sentence_start(),
        Entry::new("(loop through|iterate over) (the|each|all|every)").at_sentence_start(),
        Entry::new("create a new instance of").at_sentence_start(),
        Entry::new("(set|get) the value of").at_sentence_start(),
        Entry::new("initializ(e|es|ing) the {} (variable|field|list|array|dictionary|map)").at_sentence_start(),
        Entry::new("return the result").at_sentence_start(),
        Entry::new("increment (the |){} by (one|1)").at_sentence_start(),
    ],
});
