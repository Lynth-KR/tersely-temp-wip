// SPDX-License-Identifier: MIT
//! Classifies single source and Markdown files and runs active lint rules with directive settlement.

use std::collections::{BTreeMap, HashSet};

use crate::comments::classify::{Classified, classify, mark_code, own_code_lines};
use crate::comments::doc_formats::go::{go_doc_names, mark_example_output};
use crate::comments::extract::{Comment, Language, language_of};
use crate::comments::ignores::blank_ignored;
use crate::config::Config;
use crate::diagnostic::Finding;
use crate::document::{View, splitlines};
use crate::markdown;
use crate::rules::{CheckContext, CommentContext, Input, active_rules, run_rules, sorted_unique};
use crate::suppress::{directive_lines, settle, suppressions};

/// Extracted and classified comments for one source file.
pub(crate) struct Source {
    pub(crate) comments: BTreeMap<usize, Comment>,
    pub(crate) lines: Vec<String>,
    pub(crate) directives: HashSet<usize>,
    pub(crate) classified: Classified,
    pub(crate) language: Option<Language>,
}

/// Classifies extracted comments for `kind` under `config`.
pub(crate) fn classify_source(
    kind: &str,
    text: &str,
    config: &Config,
    mut comments: BTreeMap<usize, Comment>,
) -> Source {
    let mut lines: Vec<String> = splitlines(text).into_iter().map(str::to_string).collect();
    if kind.ends_with("_test.go") {
        mark_example_output(&mut comments);
    }
    let language = language_of(kind);
    let style = config.doc_style();
    let own = own_code_lines(&lines, &comments, language, style);
    mark_code(&mut comments, &own);
    blank_ignored(&mut comments, &mut lines, &config.block_ignores, &config.token_ignores);
    let directives: HashSet<usize> = directive_lines(&comments).into_iter().collect();
    let tags = config.tags();
    let classified = classify(&lines, &comments, &directives, &tags, language, style);
    Source { comments, lines, directives, classified, language }
}

/// Runs built-in comment rules on `source`, merges `alerts`, and settles directives.
pub(crate) fn source_findings(
    path: &str,
    source: &Source,
    view: &View,
    config: &Config,
    alerts: Vec<Finding>,
) -> Vec<Finding> {
    let language = source.language;
    let mut directive_keys: Vec<usize> = source.directives.iter().copied().collect();
    directive_keys.sort_unstable();
    let (directive_list, problems) = suppressions(&source.comments, &directive_keys);

    let mut found = alerts;
    if language == Some(Language::Go) {
        let names = go_doc_names(&source.lines, &source.comments);
        found.retain(|f| !(f.rule == "CodeName" && names.contains(&(f.line, f.column))));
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
    let enabled = active_rules(|rule| config.rule_enabled(path, rule), false);
    found.extend(run_rules(&ctx, &enabled));

    let settled =
        settle(found, &directive_list, problems, |rule| config.rule_enabled(path, rule), config.use_directives);
    sorted_unique(settled)
}

/// Computes all findings for a Markdown file, settles directives, and sorts unique results.
pub(crate) fn markdown_findings(
    path: &str,
    lines: &[String],
    view: &mut View,
    alerts: Vec<Finding>,
    config: &Config,
) -> Vec<Finding> {
    let directives = markdown::directive_comments(view);
    let directive_keys: Vec<usize> = directives.keys().copied().collect();
    let (directive_list, mut problems) = suppressions(&directives, &directive_keys);
    problems.extend(markdown::vale_comments(view, lines));

    let measured = markdown::strip_inline_directives(view, lines);
    markdown::lead_free(&mut view.units, &measured);
    let hard_breaks = markdown::hard_break_lines(lines);

    let ctx = CheckContext {
        lines: &measured,
        view,
        options: config.rule_options(),
        input: Input::Markdown { hard_breaks: &hard_breaks },
    };
    let enabled = active_rules(|rule| config.rule_enabled(path, rule), true);
    let mut found = alerts;
    found.extend(run_rules(&ctx, &enabled));
    found.retain(|f| !directives.contains_key(&f.line) || view.inline_html.contains_key(&f.line));

    let settled =
        settle(found, &directive_list, problems, |rule| config.rule_enabled(path, rule), config.use_directives);
    sorted_unique(settled)
}
