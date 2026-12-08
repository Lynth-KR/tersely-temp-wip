// SPDX-License-Identifier: MIT
//! Implements the `LineLength` layout rule checking maximum columns in comments and Markdown.

use std::sync::OnceLock;

use regex::Regex;

use crate::comments::classify::NotProseReason;
use crate::diagnostic::{Finding, FixKind, ProseNeed, RuleDoc, RuleScope};
use crate::document::byte_chars;
use crate::rules::{CheckContext, Rule, make_finding};
use crate::text::{MARKERS, unit_re};

/// Reports lines exceeding the configured column limit when a word crosses the boundary.
pub(crate) struct LineLength;

fn line_marker_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A(?:/{2,}|//!|#+|-{2,}|;+|%+)\z"))
}

fn line_lead_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A[ \t]*(?:>[ \t]?)*(?:(?:[-*+]|\d{1,9}[.)])[ \t]+(?:\[[ xX]\][ \t]+)?)?"))
}

fn continuation_lead_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A[ \t]*(?:>[ \t]?)*[ \t]*"))
}

fn check_markdown(ctx: &CheckContext<'_>, out: &mut Vec<Finding>, width: usize) {
    for unit in &ctx.view.units {
        if !unit.holds_sentences() {
            continue;
        }
        let numbers = unit.line_numbers();
        for &number in &numbers {
            let line = ctx.lines[number - 1].trim_end();
            let line_chars = line.chars().count();
            if line_chars <= width {
                continue;
            }
            let lead_re = if number == numbers[0] { line_lead_re() } else { continuation_lead_re() };
            let start_byte = lead_re.find(line).map_or(0, |m| m.end());
            let start_chars = line[..start_byte].chars().count();
            let rest_str = &line[start_byte..];
            let bc = byte_chars(rest_str);
            let words: Vec<(usize, &str)> = unit_re().find_iter(rest_str).map(|m| (bc[m.end()], m.as_str())).collect();
            let crossing = words.iter().position(|&(end_c, _)| start_chars + end_c > width).unwrap_or(0);
            if crossing == 0 {
                continue;
            }
            let word_chars = words[crossing].1.chars().count();
            if start_chars + word_chars > width {
                continue;
            }
            out.push(make_finding(
                number,
                "LineLength",
                format!("a line of {line_chars} columns, more than {width}: break it"),
                None,
                1,
            ));
        }
    }
}

fn check_comments(ctx: &CheckContext<'_>, out: &mut Vec<Finding>) {
    let Some(cc) = &ctx.comments else {
        return;
    };
    let width = ctx.options.line_length;
    for (&number, comment) in cc.seen {
        if cc.classified.not_prose.get(&number) == Some(&NotProseReason::Code) || comment.code {
            continue;
        }
        let line = ctx.lines[number - 1].trim_end();
        let line_chars = line.chars().count();
        if line_chars <= width {
            continue;
        }
        let start_chars =
            if comment.after_code { comment.column } else { line_chars - line.trim_start().chars().count() };
        if start_chars >= width {
            continue;
        }
        let start_byte = line.char_indices().nth(start_chars).map_or(line.len(), |(b, _)| b);
        let rest = &line[start_byte..];
        let bc = byte_chars(rest);
        let words: Vec<(usize, &str)> = unit_re().find_iter(rest).map(|m| (bc[m.end()], m.as_str())).collect();
        let Some(crossing) = words.iter().position(|&(end_c, _)| start_chars + end_c > width) else {
            continue;
        };
        let first_word = words[0].1;
        let has_marker = MARKERS.contains(&first_word) || line_marker_re().is_match(first_word);
        let first = usize::from(has_marker);
        if crossing <= first {
            continue;
        }
        let marker_chars = if has_marker { first_word.chars().count() } else { 0 };
        let crossing_chars = words[crossing].1.chars().count();
        if start_chars + marker_chars + 1 + crossing_chars > width {
            continue;
        }
        out.push(make_finding(
            number,
            "LineLength",
            format!("a line of {line_chars} columns, more than {width}: break it"),
            None,
            1,
        ));
    }
}

impl Rule for LineLength {
    fn id(&self) -> &'static str {
        "LineLength"
    }

    fn description(&self) -> &'static str {
        "A line of a comment, or of Markdown with markdown-line-length, longer than its line length."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::Prose
    }

    fn prose_need(&self) -> ProseNeed {
        ProseNeed::MarkdownOnly
    }

    fn fix_kind(&self) -> FixKind {
        FixKind::Layout
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            name: "a.py",
            bad: format!("# {}.\n", ["abcd"; 25].join(" ")),
            good: format!("# {}\n# abcd abcd.\n", ["abcd"; 23].join(" ")),
            remedy: "Break the line at a word, before the line length. `tersely check --fix` does it, but not after code.",
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, out: &mut Vec<Finding>) {
        if ctx.is_markdown {
            if let Some(width) = ctx.options.markdown_line_length {
                check_markdown(ctx, out, width);
            }
        } else {
            check_comments(ctx, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashSet};

    use super::*;
    use crate::comments::classify::Classified;
    use crate::comments::extract::Comment;
    use crate::comments::extract::Language;
    use crate::document::View;
    use crate::rules::{CommentContext, RuleOptions, active_rules, run_rules};

    #[test]
    fn line_length_counts_unicode_columns() {
        let line = format!("# {} {}", "é".repeat(5), "ab");
        let lines = vec![line];
        let mut comments = BTreeMap::new();
        comments.insert(
            1,
            Comment {
                text: format!("{} ab", "é".repeat(5)),
                marker: "#".to_string(),
                code: false,
                after_code: false,
                column: 0,
            },
        );
        let seen = comments.clone();
        let classified = Classified::default();
        let view = View::default();
        let hard = HashSet::new();
        let ctx = CheckContext {
            kind: "a.py",
            lines: &lines,
            view: &view,
            options: RuleOptions { line_length: 9, ..RuleOptions::default() },
            is_markdown: false,
            hard_breaks: &hard,
            comments: Some(CommentContext {
                comments: &comments,
                seen: &seen,
                classified: &classified,
                language: Some(Language::Python),
            }),
        };
        let enabled = active_rules(|id| id == "LineLength", false);
        let found = run_rules(&ctx, &enabled);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].message, "a line of 10 columns, more than 9: break it");
    }
}
