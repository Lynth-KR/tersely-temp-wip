// SPDX-License-Identifier: MIT
//! This module computes unsafe replacement edits for `[terms]` findings.

use crate::config::Config;
use crate::diagnostic::Finding;
use crate::extract::text::char_range_to_bytes;

use super::Edit;

/// Builds the byte-range replacement of each `Terms` finding in `found` that matches a configured term alias.
/// Entry `i` of the result is for `found[i]`, and is `None` where the finding has no replacement to make.
pub(super) fn term_edits<'a>(
    text: &str,
    lines: &[&str],
    starts: &[usize],
    found: impl IntoIterator<Item = &'a Finding>,
    config: &Config,
) -> Vec<Option<Edit>> {
    let aliases = config.term_aliases();
    found
        .into_iter()
        .map(|f| {
            let replacement = f.replacement.as_ref()?;
            if f.length == 0 || f.line == 0 || f.line > lines.len() {
                return None;
            }
            let line = lines[f.line - 1];
            let col_char = f.column.saturating_sub(1);
            let (rel_start, rel_end) = char_range_to_bytes(line, col_char, f.length)?;
            let start = starts[f.line - 1] + rel_start;
            let end = starts[f.line - 1] + rel_end;
            let is_term_alias = aliases
                .get(&text[start..end].to_lowercase())
                .is_some_and(|term| term.to_lowercase() == replacement.to_lowercase());
            is_term_alias.then(|| Edit { start, end, text: replacement.clone() })
        })
        .collect()
}
