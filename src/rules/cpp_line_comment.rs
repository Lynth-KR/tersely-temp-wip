// SPDX-License-Identifier: MIT
//! Implements the `CppLineComment` rule favoring `//` over standalone `/* */` in C++.

use std::sync::OnceLock;

use regex::Regex;

use crate::diagnostic::{Finding, ProseNeed, RuleDoc, RuleScope};
use crate::paths::fnmatchcase;
use crate::rules::{CheckContext, Rule, make_finding};

const CPP_GLOBS: &[&str] = &["*.hpp", "*.cpp", "*.cc", "*.cxx", "*.hh", "*.hxx"];

/// Reports standalone `/* ... */` comment blocks on lines of their own in C++ files.
pub(crate) struct CppLineComment;

fn block_comment_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"/\*.*?\*/|/\*.*\z"))
}

fn block_alone(raw: &str) -> bool {
    if !raw.contains("/*") {
        return match raw.rsplit_once("*/") {
            None => true,
            Some((_, after)) => after.trim().is_empty(),
        };
    }
    block_comment_re().replace_all(raw, "").trim().is_empty()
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
        let Some(cc) = &ctx.comments else {
            return;
        };
        if !CPP_GLOBS.iter().any(|pat| fnmatchcase(ctx.kind, pat)) {
            return;
        }
        let message = "a /* */ comment on lines of its own in C++: use // comments";
        for (idx, line) in ctx.lines.iter().enumerate() {
            let number = idx + 1;
            if let Some(comment) = cc.comments.get(&number)
                && matches!(comment.marker.as_str(), "/*" | "/**" | "/*!")
                && block_alone(line)
            {
                out.push(make_finding(number, self.id(), message, None, 1));
            }
        }
    }
}
