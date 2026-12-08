// SPDX-License-Identifier: MIT
//! Reader for Swift markup doc comments (`///` and `/** */`).

use std::sync::OnceLock;

use regex::Regex;

use crate::comments::doc_formats::commonmark::read_commonmark;
use crate::comments::doc_formats::{DocFormat, DocStyle, Role, Row};
use crate::comments::extract::Language;
use crate::text::Tags;

const KINDS: &str = "\
attention|author|authors|bug|complexity|copyright|date|experiment|important|invariant|keyword|\
mutatingvariant|nonmutatingvariant|note|postcondition|precondition|recommended|recommendedover|remark|\
requires|return|returns|see|seealso|since|throws|tip|todo|version|warning";

fn callout_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let pattern = format!(r"(?i)\A\s*[-*+]\s+(?:(parameters)|parameter\s+\S+|(?:{KINDS}))\s*:\s*");
        crate::compile_regex(&pattern)
    })
}

fn nested_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\s*[-*+]\s+\S+\s*:\s*"))
}

fn decide_head(row: &mut Row, end: usize) {
    if row.text[end..].trim().is_empty() {
        row.decide(Role::Markup, 0, false, true);
    } else {
        row.decide(Role::Prose, end, true, true);
    }
}

/// Marks CommonMark code blocks and Swift callout heads across `rows`.
pub(crate) fn read_swift(rows: &mut [Row], tags: &Tags) {
    let mut parameters: Option<usize> = None;
    let mut visit = |row: &mut Row| {
        let indent = row.indent();
        if let Some(param_indent) = parameters
            && indent > param_indent
        {
            if let Some(nested) = nested_re().find(&row.text) {
                decide_head(row, nested.end());
            }
            return;
        }
        let found = callout_re().captures(&row.text);
        parameters = found.as_ref().and_then(|caps| caps.get(1)).map(|_| indent);
        if let Some(caps) = found
            && let Some(full) = caps.get(0)
        {
            decide_head(row, full.end());
        }
    };
    read_commonmark(rows, tags, Some(&mut visit));
}

/// Format reader for Swift markup doc comments.
pub(crate) struct SwiftDoc;

impl DocFormat for SwiftDoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::Swift]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["///", "/**"]
    }

    fn dedent(&self) -> bool {
        true
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_swift(rows, tags);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comments::classify::NotProseReason;
    use crate::comments::doc_formats::testing::{TestResult, prose_of, reasons_of};

    fn row(number: usize, text: &str) -> Row {
        let cols = (0..text.chars().count()).map(Some).collect();
        Row::new(number, text.to_string(), cols, "///".to_string())
    }

    #[test]
    fn classifies_callouts_and_nested_parameters() {
        let tags = Tags::default();
        let mut rows = vec![
            row(1, "Fetches a page."),
            row(2, ""),
            row(3, "- Parameter \u{03b1}: The value."),
            row(4, "- Parameters:"),
            row(5, "  - version: The version."),
            row(6, "  - note: The note."),
            row(7, "    Over two lines."),
            row(8, "- Returns:"),
            row(9, "  The page body."),
            row(10, "- Throws: An error."),
        ];
        read_swift(&mut rows, &tags);
        assert_eq!(rows[0].role, None);
        assert_eq!(rows[2].role, Some(Role::Prose));
        assert_eq!(&rows[2].text[rows[2].start..], "The value.");
        assert!(rows[2].begin);
        assert!(rows[2].tagged);
        assert_eq!(rows[3].role, Some(Role::Markup));
        assert!(rows[3].tagged);
        assert_eq!(rows[4].role, Some(Role::Prose));
        assert_eq!(&rows[4].text[rows[4].start..], "The version.");
        assert_eq!(rows[5].role, Some(Role::Prose));
        assert_eq!(&rows[5].text[rows[5].start..], "The note.");
        assert_eq!(rows[6].role, Some(Role::Prose));
        assert!(!rows[6].begin);
        assert_eq!(rows[7].role, Some(Role::Markup));
        assert_eq!(rows[8].role, Some(Role::Prose));
        assert_eq!(rows[9].role, Some(Role::Prose));
        assert_eq!(&rows[9].text[rows[9].start..], "An error.");
    }

    #[test]
    fn keeps_non_callout_items_and_marks_fenced_code() {
        let tags = Tags::default();
        let mut rows =
            vec![row(1, "- Safety: Is not a callout."), row(2, ""), row(3, "```swift"), row(4, "f(1)"), row(5, "```")];
        read_swift(&mut rows, &tags);
        assert_eq!(rows[0].role, None);
        assert_eq!(rows[2].role, Some(Role::Code));
        assert_eq!(rows[3].role, Some(Role::Code));
        assert_eq!(rows[4].role, Some(Role::Code));
    }

    #[test]
    fn every_callout_of_the_markup_reference_is_read() -> TestResult {
        for kind in [
            "Attention",
            "Author",
            "Authors",
            "Bug",
            "Complexity",
            "Copyright",
            "Date",
            "Experiment",
            "Important",
            "Invariant",
            "Keyword",
            "MutatingVariant",
            "NonMutatingVariant",
            "Note",
            "Postcondition",
            "Precondition",
            "Remark",
            "Requires",
            "Returns",
            "See",
            "SeeAlso",
            "Since",
            "Throws",
            "Tip",
            "ToDo",
            "Version",
            "Warning",
        ] {
            let text = format!("/// Does a thing.\n///\n/// - {kind}: The text.\nfunc f() {{}}\n");
            assert_eq!(prose_of("a.swift", &text, &Tags::default())?, ["Does a thing.", "The text."], "{kind}");
        }
        Ok(())
    }

    #[test]
    fn code_and_a_block_comment() -> TestResult {
        let text =
            "/**\n Does a thing.\n\n - Parameter x: The value.\n\n ```swift\n f(1)\n ```\n*/\nfunc f(x: Int) {}\n";
        assert_eq!(prose_of("a.swift", text, &Tags::default())?, ["Does a thing.", "The value."]);
        let reasons = reasons_of("a.swift", text, &Tags::default())?;
        for number in [6, 7, 8] {
            assert_eq!(reasons.get(&number), Some(&NotProseReason::Code), "line {number}");
        }
        Ok(())
    }

    #[test]
    fn a_callout_in_a_paragraph_that_is_no_list_stays_prose() -> TestResult {
        let text = "/// Does a thing.\n/// Parameter x: not a callout.\nfunc f() {}\n";
        assert_eq!(prose_of("a.swift", text, &Tags::default())?, ["Does a thing.\nParameter x: not a callout."]);
        Ok(())
    }
}
