// SPDX-License-Identifier: MIT
//! This module implements the `british` rule, which asks for American English spellings outside identifiers.

use std::sync::LazyLock;

use regex::Regex;

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope};
use crate::rules::report::push_unit_finding;
use crate::rules::{CheckContext, Rule};
use crate::text::position::ByteOffset;

/// This rule reports British English spellings in prose outside identifier tokens.
pub(crate) struct British;

static BRITISH_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(
        r"(?i)\b(\w*(colour|flavour|behaviour|favour|honour|labour|neighbour|harbour)\w*|centres?|fibres?|metres?|litres?|licences?|analys(e|ed|es|ing)|catalogues?|greys?|artefacts?|model(led|ling)|label(led|ling)|travel(led|ling)|cancel(led|ling)|programmes?|(initiali|normali|seriali|deseriali|optimi|organi|recogni|reali|minimi|maximi|utili|summari|customi|prioriti|visuali|synchroni|categori|emphasi|standardi|tokeni|parameteri)s(e|ed|es|ing|ation|ations|er|ers))\b",
    )
});

static IDENTIFIER_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A\w*(?:_|[a-z][A-Z])\w*\z"));

impl Rule for British {
    fn id(&self) -> &'static str {
        "british"
    }

    fn description(&self) -> &'static str {
        "A British spelling outside an identifier."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::Prose
    }

    fn applies_to_commit_msg(&self) -> bool {
        true
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.py",
            bad_example: "# Normalise the colour.\n".to_string(),
            good_example: "# Normalize the color.\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports a British spelling, such as `colour` or `normalise`.",
                    "A spelling inside an identifier, such as `snake_case` or `camelCase`, is no finding.",
                ],
                reason: &[
                    "With one spelling, each word has the same form in the whole project.",
                    "ASD-STE100 (Simplified Technical English), Issue 9, requires American spelling (rule 1.14).",
                ],
                resolution: &[
                    "Use the American spelling.",
                    "If the text cites a document in British English, put it between `tersely-off[british]: <reason>` and `tersely-on`.",
                ],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        for unit in &ctx.prose.units {
            for matched in BRITISH_RE.find_iter(&unit.text) {
                let word = matched.as_str();
                if !IDENTIFIER_RE.is_match(word) {
                    push_unit_finding(
                        self,
                        ctx,
                        findings,
                        unit,
                        ByteOffset::new(matched.start()),
                        format!("the British spelling \"{word}\": use the American spelling"),
                    );
                }
            }
        }
    }
}
