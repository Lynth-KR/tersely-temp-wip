// SPDX-License-Identifier: MIT
//! Computes unsafe replacement edits for `[terms]` findings.

use crate::config::Config;
use crate::diagnostic::Finding;
use crate::text::char_range_to_bytes;

use super::Edit;

/// Builds byte-range replacements for `Terms` findings that match configured project term aliases.
pub(super) fn unsafe_term_edits(
    text: &str,
    lines: &[String],
    starts: &[usize],
    found: &[Finding],
    config: &Config,
) -> Vec<Edit> {
    let aliases = config.term_aliases();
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
        let is_term_alias = aliases
            .get(&text[start..end].to_lowercase())
            .is_some_and(|term| term.to_lowercase() == replacement.to_lowercase());
        if is_term_alias {
            edits.push(Edit { start, end, text: replacement.clone() });
        }
    }
    edits
}
