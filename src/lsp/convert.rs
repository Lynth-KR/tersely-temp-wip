// SPDX-License-Identifier: MIT
//! Converts internal findings and fixes into LSP diagnostics, hovers, and code actions.

use std::collections::{HashMap, HashSet};

use lsp_types::{
    CodeAction, CodeActionKind, CodeActionOrCommand, CodeActionParams, Diagnostic, DiagnosticSeverity, Hover,
    HoverContents, MarkupContent, MarkupKind, NumberOrString, Position, Range, TextEdit, Uri, WorkspaceEdit,
};

use crate::assets::TERMS;
use crate::config::Config;
use crate::diagnostic::{Finding, Severity};
use crate::error::Result;
use crate::fix;
use crate::rules::{default_severity, is_layout_rule, rule_text};
use crate::vale::ValePool;

use super::position::{LineIndex, PositionEncoding, range_contains, ranges_overlap};

pub(super) const SOURCE_NAME: &str = "tersely";
pub(super) const FIX_ALL_KIND: &str = "source.fixAll.tersely";

/// Document snapshot and resolved settings used to compute LSP code actions.
pub(super) struct CodeActionTarget<'a> {
    pub(super) uri: &'a Uri,
    pub(super) key: &'a str,
    pub(super) text: &'a str,
    pub(super) index: &'a LineIndex,
    pub(super) findings: &'a [Finding],
    pub(super) settings: &'a Config,
}

/// Maps internal finding severity to the corresponding LSP diagnostic level.
pub(super) fn severity_to_lsp(severity: Severity) -> DiagnosticSeverity {
    match severity {
        Severity::Error => DiagnosticSeverity::ERROR,
        Severity::Warning => DiagnosticSeverity::WARNING,
        Severity::Suggestion => DiagnosticSeverity::INFORMATION,
    }
}

/// Converts a single Tersely `finding` on `text` into an LSP `Diagnostic`.
pub(super) fn finding_to_diagnostic(
    text: &str,
    index: &LineIndex,
    finding: &Finding,
    encoding: PositionEncoding,
) -> Diagnostic {
    Diagnostic::new(
        index.finding_range(text, finding, encoding),
        Some(severity_to_lsp(finding.severity)),
        Some(NumberOrString::String(finding.rule.clone())),
        Some(SOURCE_NAME.to_string()),
        finding.message.clone(),
        None,
        None,
    )
}

/// Builds rule documentation hover text for diagnostics covering `pos`.
pub(super) fn hover_for_position(
    text: &str,
    index: &LineIndex,
    findings: &[Finding],
    settings: &Config,
    pos: Position,
    encoding: PositionEncoding,
) -> Option<Hover> {
    let mut seen: HashSet<String> = HashSet::new();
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
        if seen.insert(finding.rule.clone()) {
            let default = default_severity(&finding.rule).unwrap_or(Severity::Error);
            let shown = settings.severity.get(&finding.rule).copied().unwrap_or(default);
            sections.push(rule_text(&finding.rule, shown, default));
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
            || (target_str.starts_with(wanted_str) && target_str.as_bytes().get(wanted_str.len()) == Some(&b'.'))
    })
}

fn single_file_edit(uri: &Uri, edits: Vec<TextEdit>) -> WorkspaceEdit {
    WorkspaceEdit { changes: Some(HashMap::from([(uri.clone(), edits)])), ..WorkspaceEdit::default() }
}

/// Computes quick-fix and safe fix-all LSP code actions overlapping the requested range.
pub(super) fn code_actions_for_range(
    target: &CodeActionTarget<'_>,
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

        let layout_items: Vec<Finding> =
            overlapping.iter().copied().filter(|f| is_layout_rule(&f.rule)).cloned().collect();
        if !layout_items.is_empty() {
            let edits = fix::edits_of(target.key, target.text, &layout_items, target.settings, false, vale)?;
            if !edits.is_empty() {
                let text_edits: Vec<TextEdit> =
                    edits.iter().map(|edit| target.index.edit_to_text_edit(target.text, edit, encoding)).collect();
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: "Fix layout with Tersely".to_string(),
                    kind: Some(CodeActionKind::QUICKFIX),
                    edit: Some(single_file_edit(target.uri, text_edits)),
                    is_preferred: Some(true),
                    ..CodeAction::default()
                }));
            }
        }

        for finding in overlapping {
            if finding.rule == TERMS
                && let Some(ref repl) = finding.replacement
            {
                let edits =
                    fix::edits_of(target.key, target.text, std::slice::from_ref(finding), target.settings, true, vale)?;
                if !edits.is_empty() {
                    let text_edits: Vec<TextEdit> =
                        edits.iter().map(|edit| target.index.edit_to_text_edit(target.text, edit, encoding)).collect();
                    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                        title: format!("Replace with '{repl}' (Tersely Terms)"),
                        kind: Some(CodeActionKind::QUICKFIX),
                        edit: Some(single_file_edit(target.uri, text_edits)),
                        is_preferred: Some(false),
                        ..CodeAction::default()
                    }));
                }
            }
        }
    }

    let fix_all_kind = CodeActionKind::new(FIX_ALL_KIND);
    if wants_kind(only, &fix_all_kind) {
        let (_, fixed) = fix::fix_text(target.key, target.text, target.settings, false, vale)?;
        if fixed != target.text {
            let full_edit = TextEdit::new(target.index.full_document_range(target.text, encoding), fixed);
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
