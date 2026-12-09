// SPDX-License-Identifier: MIT
//! This file classifies single source and Markdown files and runs active lint rules with directive settlement.

use std::collections::{BTreeMap, BTreeSet};

use crate::assets::CODE_NAME;
use crate::config::Config;
use crate::diagnostic::Finding;
use crate::extract::comments::classify::{Classified, classify, mark_code, own_code_lines};
use crate::extract::comments::doc_formats::go::{go_doc_names, mark_example_output};
use crate::extract::comments::extract::{Comment, Language, language_of};
use crate::extract::comments::ignores::blank_ignored;
use crate::extract::document::View;
use crate::extract::markdown;
use crate::extract::prose::{Format, markdown::Markdown, rst::Rst};
use crate::extract::text::sorted_unique;
use crate::rules::{CheckContext, CommentContext, Input, active_rules, run_rules};
use crate::suppress::{directive_lines, settle, suppressions};

static MARKDOWN_FILE: Markdown = Markdown::file();

/// Returns the format of the document at `path`, which is a Markdown file or a reStructuredText file, or `None`.
pub(crate) fn document_format(path: &str) -> Option<&'static dyn Format> {
    if markdown::is_markdown(path) {
        Some(&MARKDOWN_FILE)
    } else if markdown::is_rst(path) {
        Some(&Rst)
    } else {
        None
    }
}

/// This struct holds the extracted and classified comments of one source file.
pub(crate) struct Source {
    pub(crate) comments: BTreeMap<usize, Comment>,
    pub(crate) lines: Vec<String>,
    pub(crate) directives: BTreeSet<usize>,
    pub(crate) classified: Classified,
    pub(crate) language: Option<Language>,
}

pub(crate) fn classify_source(
    kind: &str,
    text: &str,
    config: &Config,
    mut comments: BTreeMap<usize, Comment>,
) -> Source {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    if kind.ends_with("_test.go") {
        mark_example_output(text, &mut comments);
    }
    let language = language_of(kind);
    let style = config.doc_style();
    let own = own_code_lines(&lines, &comments, language, style);
    mark_code(&mut comments, &own);
    blank_ignored(&mut comments, &mut lines, config.block_patterns(), config.token_patterns());
    let directives = directive_lines(&comments);
    let tags = config.tags();
    let classified = classify(&lines, &comments, &directives, tags, language, style);
    Source { comments, lines, directives, classified, language }
}

/// Runs built-in comment rules on `source`, merges `alerts`, and settles directives.
pub(crate) fn source_findings(source: &Source, view: &View, config: &Config, alerts: Vec<Finding>) -> Vec<Finding> {
    let language = source.language;
    let (directive_list, problems) = suppressions(&source.comments, source.directives.iter().copied());

    let mut found = alerts;
    // A Go doc comment opens with the name of its item, so `CodeName` reports no finding on that name.
    if language == Some(Language::Go) {
        let names = go_doc_names(&source.lines, &source.comments);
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
    view: &mut View,
    alerts: Vec<Finding>,
    config: &Config,
) -> Vec<Finding> {
    let directives = markdown::directive_comments(view);
    let directive_keys = directives.keys().copied();
    let (directive_list, problems) = suppressions(&directives, directive_keys);

    let measured = markdown::strip_inline_directives(view, lines);
    markdown::lead_free(&mut view.units, &measured);
    let hard_breaks = markdown::hard_break_lines(lines);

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

#[cfg(test)]
mod tests {
    use super::document_format;

    #[test]
    fn the_format_of_a_path_follows_its_extension() {
        assert!(document_format("a.md").is_some());
        assert!(document_format("a.markdown").is_some());
        assert!(document_format("a.rst").is_some());
        assert!(document_format("a.rs").is_none());
    }
}
