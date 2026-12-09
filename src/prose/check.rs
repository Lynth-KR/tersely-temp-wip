// SPDX-License-Identifier: MIT
//! This module runs the rules of prose on the units of a view and turns each match into a finding at its source place.

use crate::assets::CODE_NAME;
use crate::diagnostic::Finding;
use crate::extract::document::{Unit, View};
use crate::extract::text::char_column;

use super::rules::{RuleMatch, Rules, one_line};

/// Returns the findings of `rules` in the units of `view`, in the order of the units.
/// `lines` holds the source lines, which turn the byte place of a match into a column.
pub(crate) fn findings(view: &View, lines: &[String], rules: &Rules) -> Vec<Finding> {
    let mut found = Vec::new();
    for unit in &view.units {
        for matched in rules.check(&unit.text, unit.scope, &unit.sentences) {
            found.extend(finding_of(unit, matched, lines));
        }
    }
    found
}

/// Returns the finding of `matched` at the source place of its first byte.
/// It is `None` when no byte of the unit from there has a place.
fn finding_of(unit: &Unit, matched: RuleMatch, lines: &[String]) -> Option<Finding> {
    let place = unit.place(matched.span.start)?;
    let line = place.line();
    let source = lines.get(line.checked_sub(1)?).map(String::as_str);
    let text = unit.text.get(matched.span.start..matched.span.end).unwrap_or_default();
    let (mut offset, mut text, mut message) = (place.offset(), text.to_string(), matched.message);
    if matched.rule == CODE_NAME
        && let Some(source) = source
    {
        // The finding names the name as the source writes it.
        // The unit masks code, and it drops the address of a link and inline HTML.
        let written = unit
            .end_place(matched.span.end)
            .filter(|end| end.line() == line && end.offset() > offset)
            .and_then(|end| source.get(offset..end.offset()))
            .unwrap_or(&text);
        let (start, name) = name_in_source(source, offset, written);
        message = message.replacen(&format!("'{}'", one_line(&text)), &format!("'{}'", one_line(&name)), 1);
        (offset, text) = (start, name);
    }
    let column = source.map_or(offset + 1, |source| char_column(source, offset));
    let mut finding = Finding::new(line, matched.rule, message, matched.severity, column);
    finding.length = text.chars().count();
    finding.replacement = matched.replacement;
    Some(finding)
}

/// Returns the start in `line` and the text of the name that `matched` is at the byte `index` of `line`.
/// The format reads `__VA_ARGS__` as emphasis around `VA_ARGS`, so the name widens over the underscores that close it.
fn name_in_source(line: &str, index: usize, matched: &str) -> (usize, String) {
    let bytes = line.as_bytes();
    if line.get(index..index + matched.len()) != Some(matched) {
        return (index, matched.to_string());
    }
    let (mut start, mut end) = (index, index + matched.len());
    while start > 0 && end < bytes.len() && bytes[start - 1] == b'_' && bytes[end] == b'_' {
        start -= 1;
        end += 1;
    }
    (start, line[start..end].to_string())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::extract::document::markdown_segment;
    use crate::extract::prose::markdown::Markdown;
    use crate::extract::prose::read_segments;

    fn check(text: &str) -> Vec<Finding> {
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        let view = read_segments(&Markdown::file(), &[markdown_segment(&lines)]);
        let Ok(rules) = Rules::new(&BTreeMap::new()) else {
            return Vec::new();
        };
        findings(&view, &lines, &rules)
    }

    #[test]
    fn a_name_widens_over_the_underscores_that_close_it() {
        let found = check("Use __VA_ARGS__ here.");
        let found: Vec<_> = found.iter().filter(|f| f.rule == CODE_NAME).collect();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].line, found[0].column, found[0].length), (1, 5, 11));
        assert_eq!(found[0].message, "'__VA_ARGS__' looks like a name of code: put it in backticks.");
    }

    #[test]
    fn a_name_is_shown_as_the_source_writes_it() {
        let text = "Call EvalSymlinks(`c:\\a`) and BitsTo{Int<N>,Float<N>} and UnescapeString([EscapeString](s)) now.";
        let found = check(text);
        let names: Vec<String> = found.iter().filter(|f| f.rule == CODE_NAME).map(|f| f.message.to_string()).collect();
        let want = |name: &str| format!("'{name}' looks like a name of code: put it in backticks.");
        assert_eq!(
            names,
            [want("EvalSymlinks(`c:\\a`)"), want("BitsTo{Int<N>,Float<N>}"), want("UnescapeString([EscapeString](s))")]
        );
        let lengths: Vec<usize> = found.iter().filter(|f| f.rule == CODE_NAME).map(|f| f.length).collect();
        assert_eq!(lengths, [20, 23, 33]);
    }

    #[test]
    fn a_match_that_the_line_does_not_hold_keeps_its_text() {
        assert_eq!(name_in_source("자", 0, "x"), (0, "x".to_string()));
    }

    #[test]
    fn a_finding_after_non_ascii_text_has_the_character_column_of_its_match() {
        let found = check("\u{e9}\u{20ac}\u{1f600} Under the hood audit.");
        assert_eq!((found[0].rule, found[0].line, found[0].column, found[0].length), ("Ceremony", 1, 5, 14));
    }
}
