// SPDX-License-Identifier: MIT
//! This module implements the `LineLength` layout rule, which checks the maximum columns in comments and Markdown.

use crate::diagnostic::{Finding, FixKind, ProseNeed, RuleDoc, RuleScope};
use crate::extract::comments::classify::NotProseReason;
use crate::extract::text::{CONTINUATION_LEAD_RE, LINE_LEAD_RE, UNIT_RE};
use crate::rules::helpers::{LINE_MARKER_RE, sentence_units};
use crate::rules::{CheckContext, Rule};

/// These are the comment markers that start a comment line as a standalone token.
const MARKERS: &[&str] =
    &["//", "///", "//!", "#", "--", "---", "*", "/*", "/**", "/*!", "--[[", "<!--", "\"\"\"", ";", ";;", "%"];

/// This rule reports lines exceeding the configured column limit when a word crosses the boundary.
pub(crate) struct LineLength;

/// This struct holds the first word of a line, the first word that ends past the width, and the position of that word.
struct Crossing<'a> {
    first: &'a str,
    index: usize,
    word: &'a str,
}

/// Finds the first word of `rest` that ends past `width` when `rest` starts at the character `start_chars`.
fn crossing_word(rest: &str, start_chars: usize, width: usize) -> Option<Crossing<'_>> {
    let (mut ended, mut at) = (0, 0);
    let mut first = None;
    for (index, m) in UNIT_RE.find_iter(rest).enumerate() {
        ended += rest[at..m.end()].chars().count();
        at = m.end();
        let first = *first.get_or_insert(m.as_str());
        if start_chars + ended > width {
            return Some(Crossing { first, index, word: m.as_str() });
        }
    }
    None
}

fn check_markdown(ctx: &CheckContext<'_>, out: &mut Vec<Finding>, width: usize) {
    for (_, unit) in sentence_units(ctx.view) {
        let first = unit.first_line();
        for number in unit.line_numbers() {
            let line = ctx.lines[number - 1].trim_end();
            let line_chars = line.chars().count();
            if line_chars <= width {
                continue;
            }
            let lead_re = if number == first { &LINE_LEAD_RE } else { &CONTINUATION_LEAD_RE };
            let start_byte = lead_re.find(line).map_or(0, |m| m.end());
            let start_chars = line[..start_byte].chars().count();
            let rest_str = &line[start_byte..];
            let Some(Crossing { index, word, .. }) = crossing_word(rest_str, start_chars, width) else {
                continue;
            };
            if index == 0 {
                continue;
            }
            let word_chars = word.chars().count();
            if start_chars + word_chars > width {
                continue;
            }
            out.push(LineLength.finding(
                number,
                1,
                format!("a line of {line_chars} columns, more than {width}: break it"),
            ));
        }
    }
}

fn check_comments(ctx: &CheckContext<'_>, out: &mut Vec<Finding>) {
    let Some(cc) = ctx.code() else {
        return;
    };
    let width = ctx.options.line_length;
    for (number, comment) in cc.seen_iter() {
        if cc.classified.not_prose.get(&number) == Some(&NotProseReason::Code) || comment.code {
            continue;
        }
        let line = ctx.lines[number - 1].trim_end();
        let line_chars = line.chars().count();
        if line_chars <= width {
            continue;
        }
        let start_byte = comment.after_code.unwrap_or_else(|| line.len() - line.trim_start().len());
        let Some((lead, rest)) = line.split_at_checked(start_byte) else {
            continue;
        };
        let start_chars = lead.chars().count();
        if start_chars >= width {
            continue;
        }
        let Some(Crossing { first: first_word, index, word }) = crossing_word(rest, start_chars, width) else {
            continue;
        };
        let has_marker = MARKERS.contains(&first_word) || LINE_MARKER_RE.is_match(first_word);
        let first = usize::from(has_marker);
        if index <= first {
            continue;
        }
        let marker_chars = if has_marker { first_word.chars().count() } else { 0 };
        let crossing_chars = word.chars().count();
        // No break fixes a word longer than the width, such as a URL, so the line gets no finding.
        if start_chars + marker_chars + 1 + crossing_chars > width {
            continue;
        }
        out.push(LineLength.finding(number, 1, format!("a line of {line_chars} columns, more than {width}: break it")));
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
        if ctx.is_markdown() {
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
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;
    use crate::extract::comments::classify::Classified;
    use crate::extract::comments::extract::Comment;
    use crate::extract::comments::extract::Language;
    use crate::extract::document::View;
    use crate::rules::{CommentContext, Input, RuleOptions, active_rules, run_rules};

    #[test]
    fn line_length_counts_unicode_columns() {
        let line = format!("# {} {}", "é".repeat(5), "ab");
        let lines = vec![line];
        let mut comments = BTreeMap::new();
        comments.insert(
            1,
            Comment { text: format!("{} ab", "é".repeat(5)), marker: "#".to_string(), code: false, after_code: None },
        );
        let directives = BTreeSet::new();
        let classified = Classified::default();
        let view = View::default();
        let ctx = CheckContext {
            lines: &lines,
            view: &view,
            options: RuleOptions { line_length: 9, ..RuleOptions::default() },
            input: Input::Code(CommentContext {
                comments: &comments,
                directives: &directives,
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
