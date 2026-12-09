// SPDX-License-Identifier: MIT
//! This file classifies single source and Markdown files and runs active lint rules with directive settlement.

use crate::assets::CODE_NAME;
use crate::config::Config;
use crate::diagnostic::Finding;
use crate::rules::{CheckContext, CommentContext, Input, active_rules, run_rules};
use crate::suppress::{directive_comments, strip_inline_directives};
use crate::suppress::{settle, suppressions};
use crate::util::sorted_unique;
use proseloot::{CodeRead, Language, ProseMap, hard_break_lines, lead_free};

/// Runs built-in comment rules on `source`, merges `alerts`, and settles directives.
pub(crate) fn source_findings(
    source: &CodeRead,
    view: &ProseMap,
    config: &Config,
    alerts: Vec<Finding>,
) -> Vec<Finding> {
    let language = source.language;
    let (directive_list, problems) = suppressions(&source.comments, source.directives.iter().copied());

    let mut found = alerts;
    // A Go doc comment opens with the name of its item, so `CodeName` reports no finding on that name.
    if language == Some(Language::Go) {
        let names = source.go_doc_names();
        found.retain(|f| !(f.rule == CODE_NAME && names.contains(&(f.line, f.column))));
    }

    let ctx = CheckContext {
        lines: &source.lines,
        view,
        options: config.rule_options(),
        input: Input::Code(CommentContext {
            comments: &source.comments,
            directives: &source.directives,
            classified: &source.classified,
            language,
        }),
    };
    let enabled = active_rules(|rule| config.runs(rule), false);
    found.extend(run_rules(&ctx, &enabled));

    let settled = settle(found, &directive_list, problems, |rule| config.runs(rule), config.use_directives);
    sorted_unique(settled)
}

/// Computes all findings for a Markdown file, settles directives, and sorts unique results.
pub(crate) fn markdown_findings(
    lines: &[String],
    view: &mut ProseMap,
    alerts: Vec<Finding>,
    config: &Config,
) -> Vec<Finding> {
    let directives = directive_comments(view);
    let directive_keys = directives.keys().copied();
    let (directive_list, problems) = suppressions(&directives, directive_keys);

    let measured = strip_inline_directives(view, lines);
    lead_free(&mut view.units, &measured);
    let hard_breaks = hard_break_lines(lines);

    let ctx = CheckContext {
        lines: &measured,
        view,
        options: config.rule_options(),
        input: Input::Markdown { hard_breaks: &hard_breaks },
    };
    let enabled = active_rules(|rule| config.runs(rule), true);
    let mut found = alerts;
    found.extend(run_rules(&ctx, &enabled));
    // The text of a `<!-- tersely: ... -->` block, such as the reason of the directive, gets no finding.
    found.retain(|f| !directives.contains_key(&f.line) || view.inline_html.contains_key(&f.line));

    let settled = settle(found, &directive_list, problems, |rule| config.runs(rule), config.use_directives);
    sorted_unique(settled)
}
