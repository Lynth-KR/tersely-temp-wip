// SPDX-License-Identifier: MIT
//! This module runs the rules of prose on the units of a view.
//! It converts each match into a finding at its source place.

use crate::outcome::diagnostic::{Finding, FixKind};
use crate::parse::{ProseMap, Unit};
use crate::text::position::{CharColumn, CharCount, char_column};

use super::rules::{CODE_NAME, RuleMatch, Rules, one_line};

/// Returns the findings of `rules` in the units of `view`, in the order of the units.
/// The function uses the source lines in `lines` to convert the byte place of a match into a column.
pub(crate) fn findings(view: &ProseMap, lines: &[String], rules: &Rules) -> Vec<Finding> {
    let mut results = Vec::new();
    for unit in &view.units {
        for matched in rules.check(&unit.text, unit.scope, &unit.sentences) {
            results.extend(finding_of(unit, matched, lines));
        }
    }
    results
}

/// This struct pairs the starting byte offset of a code name in a source line with its source text.
#[derive(Debug, PartialEq, Eq)]
struct SourceCodeName {
    start: usize,
    text: String,
}

/// Returns the finding of `matched` at the source place of its first byte.
/// When no byte of the unit has a place, the result is `None`.
/// It is also `None` for a name of code that the format cannot mark.
fn finding_of(unit: &Unit, matched: RuleMatch, lines: &[String]) -> Option<Finding> {
    let place = unit.place(matched.span.start)?;
    let line_number = place.line;
    let line_text = lines.get(line_number.index()).map(String::as_str);
    let mut byte_offset = place.offset.get();
    let matched_text = unit.text.get(matched.span.byte_range()).unwrap_or_default();
    let mut source_text = unit.source_text(matched.span.byte_range(), lines);
    let mut message = matched.message;
    let mut length = CharCount::of(matched_text);
    if matched.rule == CODE_NAME {
        message = format!("{message} with {}", unit.code_mark_at(matched.span.start)?.name_notation(matched_text)?);
        if let Some(line_text) = line_text {
            let widened = name_in_source(line_text, byte_offset, &source_text);
            byte_offset = widened.start;
            source_text = widened.text;
        }
        length = CharCount::of(&source_text);
    }
    // The rule read the text of the unit, and the message shows the text of the source.
    message = message.replacen(&format!("'{}'", one_line(matched_text)), &format!("'{}'", one_line(&source_text)), 1);
    let column = line_text
        .map_or(CharColumn::after(CharCount::new(byte_offset)), |line_text| char_column(line_text, byte_offset));
    let mut finding = Finding::new(line_number, matched.rule, message, matched.severity, column);
    finding.length = length;
    // The source can write the matched text in another form, such as with emphasis or a character reference.
    // A fix replaces only text that the source contains in the matched form, and it changes no line break.
    if matched.replacement.is_some() && source_text == matched_text && !source_text.contains('\n') {
        finding.replacement = matched.replacement;
        finding.fix = FixKind::Unsafe;
    }
    Some(finding)
}

/// Returns the start in `line` and the text of the name for the match `matched` at the byte `index` of `line`.
/// The format reads `__VA_ARGS__` as emphasis around `VA_ARGS`, so the name widens over the underscores on both sides.
fn name_in_source(line: &str, index: usize, matched: &str) -> SourceCodeName {
    let bytes = line.as_bytes();
    if line.get(index..index + matched.len()) != Some(matched) {
        return SourceCodeName { start: index, text: matched.to_string() };
    }
    let mut start = index;
    let mut end = index + matched.len();
    while start > 0 && end < bytes.len() && bytes[start - 1] == b'_' && bytes[end] == b'_' {
        start -= 1;
        end += 1;
    }
    SourceCodeName { start, text: line[start..end].to_string() }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::prose::rules::TERMS;

    fn check(text: &str) -> Vec<Finding> {
        check_with_terms(text, &BTreeMap::new())
    }

    fn check_with_terms(text: &str, terms: &BTreeMap<String, Vec<String>>) -> Vec<Finding> {
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        let view = crate::parse::markdown_prose(text);
        let Ok(rules) = Rules::new(terms) else {
            return Vec::new();
        };
        findings(&view, &lines, &rules)
    }

    #[test]
    fn a_finding_of_terms_has_a_fix_only_where_one_source_line_contains_the_name() {
        let terms = BTreeMap::from([("check".to_string(), vec!["code audit".to_string(), "Q&A".to_string()])]);
        for (text, replacement) in [
            ("Run a code audit.", Some("check")),
            ("Code audit reports are old.", Some("Check")),
            ("Run a code **audit**.", None),
            ("Run a code\naudit.", None),
            ("Read the Q&amp;A.", None),
        ] {
            let all_findings = check_with_terms(text, &terms);
            let finding = all_findings.iter().find(|finding| finding.rule_id == TERMS);
            let fix = if replacement.is_some() { FixKind::Unsafe } else { FixKind::None };
            assert_eq!(
                finding.map(|finding| (finding.replacement.as_deref(), finding.fix)),
                Some((replacement, fix)),
                "{text}"
            );
        }
    }

    #[test]
    fn a_name_widens_over_the_underscores_that_close_it() {
        let all_findings = check("Use __VA_ARGS__ here.");
        let code_findings: Vec<_> = all_findings.iter().filter(|finding| finding.rule_id == CODE_NAME).collect();
        assert_eq!(code_findings.len(), 1);
        assert_eq!(
            (code_findings[0].line.get(), code_findings[0].column.get(), code_findings[0].length.get()),
            (1, 5, 11)
        );
        assert_eq!(code_findings[0].message, "'__VA_ARGS__' looks like a name of code: mark it as code with backticks");
    }

    #[test]
    fn a_name_is_shown_as_the_source_writes_it() {
        let text = "Call EvalSymlinks(`c:\\a`) and BitsTo{Int<N>,Float<N>} and UnescapeString([EscapeString](s)) now.";
        let all_findings = check(text);
        let messages: Vec<String> = all_findings
            .iter()
            .filter(|finding| finding.rule_id == CODE_NAME)
            .map(|finding| finding.message.to_string())
            .collect();
        let expected = |name: &str| format!("'{name}' looks like a name of code: mark it as code with backticks");
        assert_eq!(
            messages,
            [
                expected("EvalSymlinks(`c:\\a`)"),
                expected("BitsTo{Int<N>,Float<N>}"),
                expected("UnescapeString([EscapeString](s))"),
            ]
        );
        let lengths: Vec<usize> = all_findings
            .iter()
            .filter(|finding| finding.rule_id == CODE_NAME)
            .map(|finding| finding.length.get())
            .collect();
        assert_eq!(lengths, [20, 23, 33]);
    }

    #[test]
    fn a_match_that_the_line_does_not_contain_retains_its_text() {
        assert_eq!(name_in_source("자", 0, "x"), SourceCodeName { start: 0, text: "x".to_string() });
    }

    #[test]
    fn a_finding_after_non_ascii_text_has_the_character_column_of_its_match() {
        let all_findings = check("\u{e9}\u{20ac}\u{1f600} Under the hood audit.");
        assert_eq!(
            (
                all_findings[0].rule_id,
                all_findings[0].line.get(),
                all_findings[0].column.get(),
                all_findings[0].length.get(),
            ),
            ("ceremony", 1, 5, 14)
        );
    }
}
