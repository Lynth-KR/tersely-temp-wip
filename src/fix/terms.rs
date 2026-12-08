// SPDX-License-Identifier: MIT
//! Computes unsafe replacement edits for `[terms]` findings.

use crate::config::Config;
use crate::diagnostic::Finding;

use super::Edit;
use super::reflow::char_range_to_bytes;

/// Builds byte-range replacements for `Terms` findings that match configured project term aliases.
pub(super) fn unsafe_term_edits(
    text: &str,
    lines: &[String],
    starts: &[usize],
    found: &[Finding],
    config: &Config,
) -> Vec<Edit> {
    let mut edits = Vec::new();
    for f in found {
        let Some(ref replacement) = f.replacement else {
            continue;
        };
        if f.length == 0 || f.line == 0 || f.line > lines.len() {
            continue;
        }
        let line = &lines[f.line - 1];
        let col_char = f.column.saturating_sub(1);
        let Some((rel_start, rel_end)) = char_range_to_bytes(line, col_char, f.length) else {
            continue;
        };
        let start = starts[f.line - 1] + rel_start;
        let end = starts[f.line - 1] + rel_end;
        let other = text[start..end].to_lowercase();
        let rep_lower = replacement.to_lowercase();
        let is_term_alias = config.terms.iter().any(|(term, others)| {
            term.to_lowercase() == rep_lower && others.iter().any(|name| name.to_lowercase() == other)
        });
        if is_term_alias {
            edits.push(Edit { start, end, text: replacement.clone() });
        }
    }
    edits
}
