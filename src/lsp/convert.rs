// SPDX-License-Identifier: MIT
//! This module converts internal findings and fixes into LSP `Diagnostic` values, hovers, and code actions.

use std::collections::{HashMap, HashSet};

use lsp_types::{
    CodeAction, CodeActionKind, CodeActionOrCommand, CodeActionParams, Diagnostic, DiagnosticSeverity, Hover,
    HoverContents, MarkupContent, MarkupKind, NumberOrString, Position, Range, TextEdit, Uri, WorkspaceEdit,
};

use crate::assets::TERMS;
use crate::config::Config;
use crate::diagnostic::{Finding, Severity};
use crate::error::Result;
use crate::fix::{self, Edit};
use crate::rules::{default_severity, rule_text};
use crate::vale::ValePool;

use super::position::{LineIndex, PositionEncoding, range_contains, ranges_overlap};

pub(super) const SOURCE_NAME: &str = "tersely";
pub(super) const FIX_ALL_KIND: &str = "source.fixAll.tersely";

/// `CodeActionTarget` holds the document snapshot and the resolved settings that the computation of LSP code actions
/// uses.
pub(super) struct CodeActionTarget<'a> {
    pub(super) uri: &'a Uri,
    pub(super) key: &'a str,
    pub(super) text: &'a str,
    pub(super) index: &'a LineIndex,
    pub(super) findings: &'a [Finding],
    pub(super) settings: &'a Config,
}

pub(super) fn severity_to_lsp(severity: Severity) -> DiagnosticSeverity {
    match severity {
        Severity::Error => DiagnosticSeverity::ERROR,
        Severity::Warning => DiagnosticSeverity::WARNING,
        Severity::Suggestion => DiagnosticSeverity::INFORMATION,
    }
}

pub(super) fn finding_to_diagnostic(
    text: &str,
    index: &LineIndex,
    finding: &Finding,
    encoding: PositionEncoding,
) -> Diagnostic {
    Diagnostic::new(
        index.finding_range(text, finding, encoding),
        Some(severity_to_lsp(finding.severity)),
        Some(NumberOrString::String(finding.rule.to_string())),
        Some(SOURCE_NAME.to_string()),
        finding.message.to_string(),
        None,
        None,
    )
}

/// Builds rule documentation hover text for findings covering `pos`.
pub(super) fn hover_for_position(
    text: &str,
    index: &LineIndex,
    findings: &[Finding],
    settings: &Config,
    pos: Position,
    encoding: PositionEncoding,
) -> Option<Hover> {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut sections: Vec<String> = Vec::new();
    let mut first_range: Option<Range> = None;

    for finding in findings {
        let range = index.finding_range(text, finding, encoding);
        if !range_contains(range, pos) {
            continue;
        }
        if first_range.is_none() {
            first_range = Some(range);
        }
        if seen.insert(finding.rule) {
            let default = default_severity(finding.rule).unwrap_or(Severity::Error);
            let shown = settings.severity.get(finding.rule).copied().unwrap_or(default);
            sections.push(rule_text(finding.rule, shown, default));
        }
    }

    if sections.is_empty() {
        return None;
    }

    Some(Hover {
        contents: HoverContents::Markup(MarkupContent { kind: MarkupKind::PlainText, value: sections.join("\n") }),
        range: first_range,
    })
}

fn wants_kind(only: Option<&[CodeActionKind]>, target: &CodeActionKind) -> bool {
    let Some(filter) = only else {
        return true;
    };
    let target_str = target.as_str();
    filter.iter().any(|wanted| {
        let wanted_str = wanted.as_str();
        target_str == wanted_str
            // LSP kinds nest at a dot.
            // So a client that asks for `source.fixAll` or `source` gets `source.fixAll.tersely`.
            || (target_str.starts_with(wanted_str) && target_str.as_bytes().get(wanted_str.len()) == Some(&b'.'))
    })
}

fn quick_fix(
    title: String,
    preferred: bool,
    target: &CodeActionTarget<'_>,
    edits: &[Edit],
    encoding: PositionEncoding,
) -> CodeActionOrCommand {
    let text_edits: Vec<TextEdit> =
        edits.iter().map(|edit| target.index.edit_to_text_edit(target.text, edit, encoding)).collect();
    CodeActionOrCommand::CodeAction(CodeAction {
        title,
        kind: Some(CodeActionKind::QUICKFIX),
        edit: Some(single_file_edit(target.uri, text_edits)),
        is_preferred: Some(preferred),
        ..CodeAction::default()
    })
}

fn single_file_edit(uri: &Uri, edits: Vec<TextEdit>) -> WorkspaceEdit {
    WorkspaceEdit { changes: Some(HashMap::from([(uri.clone(), edits)])), ..WorkspaceEdit::default() }
}

/// Computes the quick-fix LSP code actions of the findings that overlap the requested range.
/// It also computes the safe fix-all action, which edits the whole document.
///
/// `fixed` holds the text after the safe fixes.
/// The first request that wants it fills it, and it stays valid until the document changes.
pub(super) fn code_actions_for_range(
    target: &CodeActionTarget<'_>,
    fixed: &mut Option<String>,
    params: &CodeActionParams,
    encoding: PositionEncoding,
    vale: &mut ValePool,
) -> Result<Vec<CodeActionOrCommand>> {
    let only = params.context.only.as_deref();
    let mut actions = Vec::new();

    if wants_kind(only, &CodeActionKind::QUICKFIX) {
        let overlapping: Vec<&Finding> = target
            .findings
            .iter()
            .filter(|f| ranges_overlap(target.index.finding_range(target.text, f, encoding), params.range))
            .collect();

        let layout_items: Vec<Finding> = overlapping.iter().copied().filter(|f| f.is_layout()).cloned().collect();
        if !layout_items.is_empty() {
            let edits = fix::edits_of(target.key, target.text, &layout_items, target.settings, false, vale)?;
            if !edits.is_empty() {
                actions.push(quick_fix("Fix layout with Tersely".to_string(), true, target, &edits, encoding));
            }
        }

        let terms: Vec<&Finding> =
            overlapping.into_iter().filter(|f| f.rule == TERMS && f.replacement.is_some()).collect();
        for (finding, edit) in terms.iter().zip(fix::term_edits_of(target.text, &terms, target.settings)) {
            if let (Some(edit), Some(repl)) = (edit, &finding.replacement) {
                let title = format!("Replace with '{repl}' (Tersely Terms)");
                actions.push(quick_fix(title, false, target, &[edit], encoding));
            }
        }
    }

    let fix_all_kind = CodeActionKind::new(FIX_ALL_KIND);
    if wants_kind(only, &fix_all_kind) {
        let fixed = match fixed {
            Some(text) => text,
            None => fixed.insert(fix::fix_text(target.key, target.text, target.settings, false, vale)?.1),
        };
        if fixed != target.text {
            let full_edit = TextEdit::new(target.index.full_document_range(target.text, encoding), fixed.clone());
            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: "Fix all safe Tersely issues".to_string(),
                kind: Some(fix_all_kind),
                edit: Some(single_file_edit(target.uri, vec![full_edit])),
                ..CodeAction::default()
            }));
        }
    }

    Ok(actions)
}
