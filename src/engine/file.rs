// SPDX-License-Identifier: MIT
//! Classifies single source and Markdown files and runs active lint rules with directive settlement.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::comments::classify::{Classified, classify, mark_code, own_code_lines};
use crate::comments::doc_formats::go::{go_doc_names, mark_example_output};
use crate::comments::extract::{Comment, language_of, ts_language_of};
use crate::comments::ignores::blank_ignored;
use crate::config::Config;
use crate::diagnostic::Finding;
use crate::document::{View, splitlines};
use crate::markdown;
use crate::rules::{CheckContext, CommentContext, active_rules, run_rules};
use crate::suppress::{directive_lines, settle, suppressions};

/// Extracted and classified comments for one source file.
pub(crate) struct Source {
    pub(crate) comments: BTreeMap<usize, Comment>,
    pub(crate) lines: Vec<String>,
    pub(crate) directives: HashSet<usize>,
    pub(crate) classified: Classified,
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
    Source { comments, lines, directives, classified }
}

/// Runs built-in comment rules on `source`, merges `alerts`, and settles directives.
pub(crate) fn source_findings(
    path: &str,
    source: &Source,
    view: &View,
    config: &Config,
    alerts: &[Finding],
) -> Vec<Finding> {
    let kind = config.kind(path);
    let language = language_of(&kind);
    let mut directive_keys: Vec<usize> = source.directives.iter().copied().collect();
    directive_keys.sort_unstable();
    let (directive_list, problems) = suppressions(&source.comments, &directive_keys);
    let seen: BTreeMap<usize, Comment> = source
        .comments
        .iter()
        .filter(|(num, _)| !source.directives.contains(num))
        .map(|(&num, c)| (num, c.clone()))
        .collect();

    let mut found = alerts.to_vec();
    if ts_language_of(&kind) == Some("go") {
        let names = go_doc_names(&source.lines, &source.comments);
        found.retain(|f| !(f.rule == "CodeName" && names.contains(&(f.line, f.column))));
    }

    let empty_breaks = HashSet::new();
    let ctx = CheckContext {
        kind: &kind,
        lines: &source.lines,
        view,
        options: config.rule_options(),
        is_markdown: false,
        hard_breaks: &empty_breaks,
        comments: Some(CommentContext {
            comments: &source.comments,
            seen: &seen,
            classified: &source.classified,
            language,
        }),
    };
    let enabled = active_rules(|rule| config.rule_enabled(path, rule), false);
    found.extend(run_rules(&ctx, &enabled));

    let settled =
        settle(found, &directive_list, problems, |rule| config.rule_enabled(path, rule), config.use_directives);
    let unique: BTreeSet<Finding> = settled.into_iter().collect();
    unique.into_iter().collect()
}

/// Computes all findings for a Markdown file, settles directives, and sorts unique results.
pub(crate) fn markdown_findings(
    path: &str,
    lines: &[String],
    view: &mut View,
    alerts: &[Finding],
    config: &Config,
) -> Vec<Finding> {
    let directives = markdown::directive_comments(view);
    let directive_keys: Vec<usize> = directives.keys().copied().collect();
    let (directive_list, mut problems) = suppressions(&directives, &directive_keys);
    problems.extend(markdown::vale_comments(view, lines));

    let measured = markdown::strip_inline_directives(view, lines);
    markdown::lead_free(&mut view.units, &measured);
    let hard_breaks = markdown::hard_break_lines(lines);

    let kind = config.kind(path);
    let ctx = CheckContext {
        kind: &kind,
        lines: &measured,
        view,
        options: config.rule_options(),
        is_markdown: true,
        hard_breaks: &hard_breaks,
        comments: None,
    };
    let enabled = active_rules(|rule| config.rule_enabled(path, rule), true);
    let mut found: Vec<Finding> = alerts.to_vec();
    found.extend(run_rules(&ctx, &enabled));
    found.retain(|f| !directives.contains_key(&f.line) || view.inline_html.contains_key(&f.line));

    let settled =
        settle(found, &directive_list, problems, |rule| config.rule_enabled(path, rule), config.use_directives);
    let unique: BTreeSet<Finding> = settled.into_iter().collect();
    unique.into_iter().collect()
}
