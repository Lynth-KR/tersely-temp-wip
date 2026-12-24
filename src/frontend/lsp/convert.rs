// SPDX-License-Identifier: MIT
//! This module converts internal findings and fixes into LSP `Diagnostic` values, hovers, and code actions.

use std::collections::{HashMap, HashSet};

use lsp_types::{
    CodeAction, CodeActionKind, CodeActionOrCommand, CodeActionParams, Diagnostic, DiagnosticSeverity, Hover,
    HoverContents, MarkupContent, MarkupKind, NumberOrString, Position, Range, TextEdit, Uri, WorkspaceEdit,
};

use crate::fix::{self, Edit, FixMode};
use crate::outcome::diagnostic::{Finding, FixKind, Severity};
use crate::outcome::error::Result;
use crate::project::File;
use crate::rules::rule_page;

use super::position::{LineIndex, PositionEncoding, range_contains, ranges_overlap};

pub(super) const SOURCE_NAME: &str = "tersely";
pub(super) const FIX_ALL_KIND: &str = "source.fixAll.tersely";

/// `CodeActionTarget` contains the document snapshot and the resolved settings that the computation of LSP code actions
/// uses.
pub(super) struct CodeActionTarget<'a> {
    pub(super) uri: &'a Uri,
    pub(super) file: &'a File,
    pub(super) text: &'a str,
    pub(super) index: &'a LineIndex,
    pub(super) findings: &'a [Finding],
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
        Some(NumberOrString::String(finding.rule_id.to_string())),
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
    pos: Position,
    encoding: PositionEncoding,
) -> Option<Hover> {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut pages: Vec<String> = Vec::new();
    let mut first_range: Option<Range> = None;

    for finding in findings {
        let range = index.finding_range(text, finding, encoding);
        if !range_contains(range, pos) {
            continue;
        }
        if first_range.is_none() {
            first_range = Some(range);
        }
        if seen.insert(finding.rule_id) {
            pages.push(rule_page(finding.rule_id, finding.severity));
        }
    }

    if pages.is_empty() {
        return None;
    }

    Some(Hover {
        contents: HoverContents::Markup(MarkupContent { kind: MarkupKind::Markdown, value: pages.join("\n") }),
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
            // So a client that asks for `source.fixAll` or `source` receives `source.fixAll.tersely`.
            || (target_str.starts_with(wanted_str) && target_str.as_bytes().get(wanted_str.len()) == Some(&b'.'))
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActionPriority {
    Standard,
    Preferred,
}

fn quick_fix(
    title: String,
    priority: ActionPriority,
    diagnostic: Diagnostic,
    target: &CodeActionTarget<'_>,
    edit: &Edit,
    encoding: PositionEncoding,
) -> CodeActionOrCommand {
    let text_edit = target.index.edit_to_text_edit(target.text, edit, encoding);
    CodeActionOrCommand::CodeAction(CodeAction {
        title,
        kind: Some(CodeActionKind::QUICKFIX),
        diagnostics: Some(vec![diagnostic]),
        edit: Some(single_file_edit(target.uri, text_edit)),
        is_preferred: Some(priority == ActionPriority::Preferred),
        ..CodeAction::default()
    })
}

fn single_file_edit(uri: &Uri, edit: TextEdit) -> WorkspaceEdit {
    WorkspaceEdit { changes: Some(HashMap::from([(uri.clone(), vec![edit])])), ..WorkspaceEdit::default() }
}

/// Builds the LSP quick-fix action title for a single finding that has a fix.
fn finding_action_title(finding: &Finding) -> String {
    match finding.rule_id {
        "marker-space" => "Insert space after comment marker (Tersely marker-space)".to_string(),
        "empty-comment" => "Delete empty comment (Tersely empty-comment)".to_string(),
        rule_id => match &finding.replacement {
            Some(replacement) => format!("Replace with '{replacement}' (Tersely {rule_id})"),
            None => format!("Fix finding (Tersely {rule_id})"),
        },
    }
}

/// Computes the quick-fix LSP code actions of the findings that overlap the requested range.
/// This function also computes the safe fix-all action, which edits the whole document.
///
/// `cached_fixed_text` contains the text after the safe fixes.
/// The first request for the safe fix-all action populates `cached_fixed_text`.
/// That text stays valid until the next check of the document.
/// A change of the document or a reload of the settings starts that check.
pub(super) fn code_actions_for_range(
    target: &CodeActionTarget<'_>,
    cached_fixed_text: &mut Option<String>,
    params: &CodeActionParams,
    encoding: PositionEncoding,
) -> Result<Vec<CodeActionOrCommand>> {
    let only = params.context.only.as_deref();
    let mut actions = Vec::new();

    if wants_kind(only, &CodeActionKind::QUICKFIX) {
        let fixable_findings: Vec<&Finding> = target
            .findings
            .iter()
            .filter(|finding| finding.fix != FixKind::None)
            .filter(|finding| ranges_overlap(target.index.finding_range(target.text, finding, encoding), params.range))
            .collect();
        for (finding, edit) in
            fixable_findings.iter().zip(fix::finding_edits_of(target.file, target.text, &fixable_findings))
        {
            if let Some(edit) = edit {
                let priority =
                    if finding.fix == FixKind::Safe { ActionPriority::Preferred } else { ActionPriority::Standard };
                let diagnostic = finding_to_diagnostic(target.text, target.index, finding, encoding);
                actions.push(quick_fix(finding_action_title(finding), priority, diagnostic, target, &edit, encoding));
            }
        }
    }

    let fix_all_kind = CodeActionKind::new(FIX_ALL_KIND);
    if wants_kind(only, &fix_all_kind) {
        let fixed_text = match cached_fixed_text {
            Some(text) => text,
            None => cached_fixed_text.insert(fix::fix_text(target.file, target.text, FixMode::SafeOnly)?),
        };
        if fixed_text != target.text {
            let full_edit = TextEdit::new(target.index.full_document_range(target.text, encoding), fixed_text.clone());
            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: "Fix all safe Tersely issues".to_string(),
                kind: Some(fix_all_kind),
                edit: Some(single_file_edit(target.uri, full_edit)),
                ..CodeAction::default()
            }));
        }
    }

    Ok(actions)
}
