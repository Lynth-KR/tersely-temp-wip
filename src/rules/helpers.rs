// SPDX-License-Identifier: MIT
//! Shared unit-level utilities for prose and layout rules.

use std::sync::OnceLock;

use regex::Regex;

use crate::diagnostic::Finding;
use crate::document::Unit;
use crate::rules::Rule;

fn sentence_stop_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r#"[.!?:]["')\]`*_]*\z"#))
}

fn url_end_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"<?[a-z][a-z0-9+.-]*://\S+\z"))
}

/// Reports whether `unit` ends with a sentence stop or a URL in its source line.
pub(crate) fn ends_with_stop(unit: &Unit) -> bool {
    if sentence_stop_re().is_match(unit.text.trim_end()) {
        return true;
    }
    let Some(&last_line) = unit.line_numbers().last() else {
        return false;
    };
    let raw = unit.raw.get(&last_line).map_or("", |(s, _)| s.as_str());
    url_end_re().is_match(raw.trim_end())
}

/// Converts a UTF-8 byte index into a character index using an optional precomputed map.
pub(crate) fn char_index_at(byte_index: usize, map: Option<&[usize]>) -> usize {
    match map {
        None => byte_index,
        Some(bc) => bc[byte_index],
    }
}

/// Emits a finding at the source place of `char_idx` within `unit`.
pub(crate) fn push_unit_finding(
    out: &mut Vec<Finding>,
    unit: &Unit,
    char_idx: usize,
    rule: &impl Rule,
    message: String,
) {
    let (line, column) = unit.place(char_idx);
    if line > 0 {
        out.push(rule.finding(line, column, message));
    }
}
