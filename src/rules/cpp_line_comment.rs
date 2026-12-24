// SPDX-License-Identifier: MIT
//! This module implements the `cpp-line-comment` rule.
//! The rule favors `//` over standalone `/* */` in C++ and Objective-C.

use std::collections::BTreeMap;
use std::ops::Range;

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope};
use crate::parse::Language;
use crate::rules::{CheckContext, Rule};
use crate::text::position::{ByteInLine, CharColumn, LineNumber};

/// This rule reports standalone `/* ... */` comment blocks on lines of their own in C++ and Objective-C files.
pub(crate) struct CppLineComment;

/// Reports whether `line` contains only whitespace outside the sorted C-style block ranges `c_block_ranges`.
fn is_standalone_c_block_line(line: &str, c_block_ranges: &[Range<ByteInLine>]) -> bool {
    let mut cursor = 0usize;
    for range in c_block_ranges {
        let start = range.start.get().min(line.len());
        let end = range.end.get().min(line.len());
        if start > cursor && line.get(cursor..start).is_some_and(|gap| !gap.trim().is_empty()) {
            return false;
        }
        cursor = cursor.max(end);
    }
    line.get(cursor..).is_none_or(|rest| rest.trim().is_empty())
}

impl Rule for CppLineComment {
    fn id(&self) -> &'static str {
        "cpp-line-comment"
    }

    fn description(&self) -> &'static str {
        "A `/* */` comment on lines of its own in C++ or Objective-C."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::CommentsOnly
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.cpp",
            bad_example: "/* The cache contains one entry. */\nint x;\n".to_string(),
            good_example: "// The cache contains one entry.\nint x;\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports a `/* */` comment on lines of its own in C++, Objective-C and Objective-C++.",
                    "A comment with code on its line, such as the label `/*verbose=*/` of an argument, is no finding.",
                    "Unless `associations` or `.vscode/settings.json` names its language, the rules of Vim determine whether a `.h` file is C, C++ or Objective-C.",
                ],
                reason: &[
                    "These languages have two forms of a comment, and Tersely requires one form for every comment.",
                ],
                resolution: &[
                    "- Delete `/*` and `*/`, and start each line with `//`.",
                    "- Start each line of a doc comment with `///`.",
                ],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        let Some(comments) = ctx.comment_context() else {
            return;
        };
        if !matches!(comments.language, Some(Language::Cpp | Language::ObjectiveC)) {
            return;
        }
        let mut c_block_ranges_by_line: BTreeMap<LineNumber, Vec<Range<ByteInLine>>> = BTreeMap::new();
        for shape in comments.comment_shapes {
            if !shape.form.is_c_block() {
                continue;
            }
            for line in &shape.lines {
                c_block_ranges_by_line.entry(line.number).or_default().push(line.comment_with_syntax.clone());
            }
        }
        let message = "a /* */ comment on lines of its own in C++ or Objective-C: use // comments";
        for (number, mut ranges) in c_block_ranges_by_line {
            ranges.sort_by_key(|range| range.start);
            if let Some(line) = ctx.measured_lines.get(number.index())
                && is_standalone_c_block_line(line, &ranges)
            {
                findings.push(self.finding(number, CharColumn::FIRST, message));
            }
        }
    }
}
