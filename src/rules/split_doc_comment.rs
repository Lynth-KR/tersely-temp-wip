// SPDX-License-Identifier: MIT
//! This module implements the `split-doc-comment` rule, which reports a doc comment that something splits in two.

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope};
use crate::rules::{CheckContext, Rule};

/// This rule reports a plain comment, a blank line or an attribute between two doc comments that a doc tool joins.
/// The doc tool reads the doc comments as one text, and the reader reads each part alone.
/// Only the parse layer knows the neighbors of a doc comment.
/// So the rule reports what the layer produced and finds nothing itself.
pub(crate) struct SplitDocComment;

impl Rule for SplitDocComment {
    fn id(&self) -> &'static str {
        "split-doc-comment"
    }

    fn description(&self) -> &'static str {
        "A doc comment that a plain comment, a blank line or an attribute splits."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::CommentsOnly
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.rs",
            bad_example: "/// Reads the file.\n// A plain comment.\n/// Returns its text.\nfn read() {}\n".to_string(),
            good_example: "// A plain comment.\n/// Reads the file.\n/// Returns its text.\nfn read() {}\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports what splits the doc comments that a doc tool joins, at its first line.",
                    "It reads a language only if `[doc-formats]` names its format:",
                    "",
                    "- In Rust (`rustdoc`), a plain comment, a blank line or an attribute between two doc comments of one item",
                    "- In Swift (`docc`), a plain comment between two doc comments of one group, or the blank line before that plain comment",
                    "- In Zig (`zigdoc`), a blank line or a plain comment between two doc comments of one run of `///` or of `//!`",
                    "- In C# (`xmldoc`), a blank line between two doc comments, which Roslyn writes into one `member` element",
                    "- In Dart (`dartdoc`), a blank line or a plain comment between two `///` comments, which the spec of dartdoc joins",
                    "- In Lua (`luacats`), a plain comment between two doc comments, which `LuaLS` joins",
                    "",
                    "These texts are no findings:",
                    "",
                    "- Doc comments that touch, such as `///` and a `/** */` on the next line",
                    "- The `//!` comments right after the `{` of the body of a Rust item",
                    "- A blank line right above a doc comment of Swift, because it starts a new group",
                    "- A change of the marker in Zig, from `//!` to `///`",
                    "- A plain comment between two doc comments of C#, because Roslyn drops the doc comments before it",
                    "",
                    "If a Rust item has a `doc` attribute with a value, such as `#[doc = \"...\"]`, Tersely reads no outer doc comment after it.",
                    "So the rule reports nothing there.",
                    "The attribute `#![doc = \"...\"]` does the same for the inner doc comments.",
                ],
                reason: &["The doc tool reads the doc comments as one text, and Tersely reads each part alone."],
                resolution: &[
                    "- Move a plain comment out of the doc comment, or delete it.",
                    "- Move an attribute above or below the doc comment.",
                    "- Delete the blank line, or write an empty doc comment line there.",
                ],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        findings.extend(ctx.reader_findings().iter().filter(|finding| finding.rule_id == self.id()).cloned());
    }
}
