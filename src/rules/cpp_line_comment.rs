// SPDX-License-Identifier: MIT
//! This module implements the `CppLineComment` rule, which favors `//` over standalone `/* */` in C++.

use std::sync::LazyLock;

use regex::Regex;

use crate::diagnostic::{Finding, ProseNeed, RuleDoc, RuleScope};
use crate::extract::comments::extract::Language;
use crate::rules::{CheckContext, Rule};

/// This rule reports standalone `/* ... */` comment blocks on lines of their own in C++ files.
pub(crate) struct CppLineComment;

static BLOCK_COMMENT_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"/\*.*?\*/|/\*.*\z"));

fn block_alone(raw: &str) -> bool {
    if !raw.contains("/*") {
        return match raw.rsplit_once("*/") {
            None => true,
            Some((_, after)) => after.trim().is_empty(),
        };
    }
    BLOCK_COMMENT_RE.replace_all(raw, "").trim().is_empty()
}

impl Rule for CppLineComment {
    fn id(&self) -> &'static str {
        "CppLineComment"
    }

    fn description(&self) -> &'static str {
        "A /* */ comment on lines of its own in C++."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::CommentsOnly
    }

    fn prose_need(&self) -> ProseNeed {
        ProseNeed::Never
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            name: "a.cpp",
            bad: "/* The cache holds one entry. */\nint x;\n".to_string(),
            good: "// The cache holds one entry.\nint x;\n".to_string(),
            remedy: "Use // comments in C++.",
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, out: &mut Vec<Finding>) {
        let Some(cc) = ctx.code() else {
            return;
        };
        if cc.language != Some(Language::Cpp) {
            return;
        }
        let message = "a /* */ comment on lines of its own in C++: use // comments";
        for (&number, comment) in cc.comments {
            if comment.is_c_block()
                && let Some(line) = number.checked_sub(1).and_then(|index| ctx.lines.get(index))
                && block_alone(line)
            {
                out.push(self.finding(number, 1, message));
            }
        }
    }
}
