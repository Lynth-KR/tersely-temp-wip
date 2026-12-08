// SPDX-License-Identifier: MIT
//! Reader for C# XML documentation comments (`///` and `/** */`).

use std::collections::HashMap;
use std::sync::OnceLock;

use regex::Regex;

use crate::comments::doc_formats::{DocFormat, DocStyle, Role, Row, byte_to_char_idx, splice};
use crate::comments::extract::Language;
use crate::text::Tags;

const NAMING: &[&str] = &["cref", "langword", "name", "href"];

fn tag_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        crate::compile_regex(r#"<(/?)([A-Za-z][\w:.-]*)((?:\s+[\w:.-]+\s*=\s*(?:"[^"]*"|'[^']*'))*)\s*(/?)>"#)
    })
}

fn tag_start_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        crate::compile_regex(r#"\A<(/?)([A-Za-z][\w:.-]*)((?:\s+[\w:.-]+\s*=\s*(?:"[^"]*"|'[^']*'))*)\s*(/?)>"#)
    })
}

fn attribute_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r#"([\w:.-]+)\s*=\s*(?:"([^"]*)"|'([^']*)')"#))
}

fn code_open_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"<code(?:\s[^>]*)?>"))
}

fn code_close_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"</code\s*>"))
}

fn is_description(name: &str) -> bool {
    matches!(
        name,
        "summary"
            | "remarks"
            | "returns"
            | "value"
            | "param"
            | "typeparam"
            | "exception"
            | "example"
            | "para"
            | "description"
            | "term"
            | "permission"
    )
}

fn is_field(name: &str) -> bool {
    matches!(name, "param" | "typeparam" | "returns" | "value" | "exception" | "permission")
}

fn is_name_tag(name: &str) -> bool {
    matches!(name, "see" | "paramref" | "typeparamref")
}

fn attribute(attributes: &str, base: usize) -> Option<(usize, usize)> {
    let mut found: HashMap<&str, (usize, usize)> = HashMap::new();
    for caps in attribute_re().captures_iter(attributes) {
        let name = caps.get(1)?.as_str();
        let value = caps.get(2).or_else(|| caps.get(3))?;
        found.insert(name, (base + value.start(), base + value.end()));
    }
    NAMING.iter().find_map(|name| found.get(name).copied())
}

fn inline(row: &Row) -> Vec<(usize, usize, String, Vec<Option<usize>>)> {
    let mut edits = Vec::new();
    for caps in tag_re().captures_iter(&row.text) {
        let (Some(full), Some(name_match), Some(attr_match)) = (caps.get(0), caps.get(2), caps.get(3)) else {
            continue;
        };
        let name = name_match.as_str().to_lowercase();
        let attributes = attr_match.as_str();
        let empty = caps.get(4).is_some_and(|m| !m.as_str().is_empty());
        let mut text = String::new();
        let mut columns = Vec::new();
        if name == "c" || name == "code" {
            text = "`".to_string();
            columns = vec![None];
        } else if is_name_tag(&name)
            && empty
            && let Some((place_start, place_end)) = attribute(attributes, attr_match.start())
        {
            text = format!("`{}`", &row.text[place_start..place_end]);
            let c_start = byte_to_char_idx(&row.text, place_start).min(row.columns.len());
            let c_end = byte_to_char_idx(&row.text, place_end).min(row.columns.len());
            columns.reserve(c_end - c_start + 2);
            columns.push(None);
            columns.extend_from_slice(&row.columns[c_start..c_end]);
            columns.push(None);
        }
        edits.push((full.start(), full.end(), text, columns));
    }
    edits
}

/// Classifies the lines of a C# XML documentation comment as prose, markup, or code.
pub(crate) fn read_csharp(rows: &mut [Row], _tags: &Tags) {
    let mut in_code = false;
    for row in rows.iter_mut() {
        if row.blank() {
            continue;
        }
        if in_code {
            row.role = Some(Role::Code);
            in_code = !code_close_re().is_match(&row.text);
            continue;
        }
        if let Some(opening) = code_open_re().find(&row.text)
            && !code_close_re().is_match(&row.text[opening.end()..])
        {
            in_code = true;
            let rest_blank = row.text[opening.end()..].trim().is_empty();
            if rest_blank {
                row.decide(Role::Markup, 0, false, true);
            } else {
                row.decide(Role::Code, 0, false, false);
            }
            continue;
        }
        let name = tag_start_re()
            .captures(row.text.trim_start())
            .and_then(|caps| {
                let is_open = caps.get(1).is_none_or(|m| m.as_str().is_empty());
                is_open.then(|| caps[2].to_lowercase())
            })
            .unwrap_or_default();
        let starts = is_description(&name);
        let tagged = is_field(&name);
        let saved_text = row.text.clone();
        let saved_columns = row.columns.clone();
        let edits = inline(row);
        splice(row, &edits);
        if row.text.trim().is_empty() {
            row.text = saved_text;
            row.columns = saved_columns;
            row.decide(Role::Markup, 0, false, tagged);
        } else {
            let lead = row.indent();
            row.trim_leading_chars(lead);
            if starts {
                row.decide(Role::Prose, 0, true, tagged);
            }
        }
    }
}

/// Format reader for C# XML doc comments.
pub(crate) struct CSharpDoc;

impl DocFormat for CSharpDoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::CSharp]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["///", "/**"]
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_csharp(rows, tags);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comments::classify::NotProseReason;
    use crate::comments::doc_formats::testing::{TestResult, block, prose_of, read, reasons_of};
    use crate::document::Segment;

    fn row(number: usize, text: &str) -> Row {
        let cols = (0..text.chars().count()).map(Some).collect();
        Row::new(number, text.to_string(), cols, "///".to_string())
    }

    #[test]
    fn classifies_xml_tags_inline_code_and_code_blocks() {
        let tags = Tags::default();
        let mut rows = vec![
            row(1, "<summary>"),
            row(2, "    Fetches \u{03b1}, see <see cref=\"Page\"/> and <c>Get()</c>."),
            row(3, "</summary>"),
            row(4, "<param name=\"url\">The URL.</param>"),
            row(5, "<see href=\"https://example.com\">the site</see>"),
            row(6, "<code>"),
            row(7, "var page = Fetch(url);"),
            row(8, "</code>"),
            row(9, "<seealso cref=\"Other\"/>"),
        ];
        read_csharp(&mut rows, &tags);

        assert_eq!(rows[0].role, Some(Role::Markup));
        assert_eq!(rows[0].text, "<summary>");

        assert_eq!(rows[1].role, None);
        assert_eq!(rows[1].text, "Fetches \u{03b1}, see `Page` and `Get()`.");
        assert_eq!(rows[1].columns.len(), rows[1].text.chars().count());

        assert_eq!(rows[2].role, Some(Role::Markup));
        assert_eq!(rows[2].text, "</summary>");

        assert_eq!(rows[3].role, Some(Role::Prose));
        assert!(rows[3].begin);
        assert!(rows[3].tagged);
        assert_eq!(rows[3].text, "The URL.");

        assert_eq!(rows[4].text, "the site");
        assert_eq!(rows[4].role, None);

        assert_eq!(rows[5].role, Some(Role::Markup));
        assert!(rows[5].tagged);
        assert_eq!(rows[6].role, Some(Role::Code));
        assert_eq!(rows[7].role, Some(Role::Code));

        assert_eq!(rows[8].role, Some(Role::Markup));
        assert_eq!(rows[8].text, "<seealso cref=\"Other\"/>");
    }

    #[test]
    fn preserves_source_columns_for_unicode_attribute_names() -> Result<(), Box<dyn std::error::Error>> {
        let line = "See \u{03b1} <see cref=\"\u{03b2}\u{03b3}\"/> now.";
        let mut rows = vec![row(1, line)];
        read_csharp(&mut rows, &Tags::default());
        assert_eq!(rows[0].text, "See \u{03b1} `\u{03b2}\u{03b3}` now.");
        assert_eq!(rows[0].columns.len(), rows[0].text.chars().count());
        let beta_idx = rows[0].text.chars().position(|c| c == '\u{03b2}').ok_or("missing beta")?;
        let src_beta_idx = line.chars().position(|c| c == '\u{03b2}').ok_or("missing source beta")?;
        assert_eq!(rows[0].columns[beta_idx], Some(src_beta_idx));
        Ok(())
    }

    #[test]
    fn marks_code_tag_with_trailing_text_as_code() {
        let mut rows = vec![row(1, "<code> var x = 1;"), row(2, "</code>")];
        read_csharp(&mut rows, &Tags::default());
        assert_eq!(rows[0].role, Some(Role::Code));
        assert_eq!(rows[1].role, Some(Role::Code));
    }

    fn block_doc(lines: &[&str]) -> String {
        block("/**", lines) + "void Fetch(string url) {}\n"
    }

    const FETCH_LINES: &[&str] = &[
        "<summary>",
        "Fetches a page, see <see cref=\"Page\"/> and <c>Get()</c>.",
        "</summary>",
        "<param name=\"url\">The URL of the page.</param>",
        "<returns>The page body.</returns>",
        "<exception cref=\"IOException\">Thrown if <paramref name=\"url\"/> fails.</exception>",
        "<remarks>",
        "<para>The first paragraph.</para>",
        "</remarks>",
        "<example>",
        "Use it like this:",
        "<code>",
        "var page = Fetch(url);",
        "</code>",
        "</example>",
        "<seealso cref=\"Other\"/>",
    ];

    const FETCH_DOC: &str = concat!(
        "/// <summary>\n/// Fetches a page, see <see cref=\"Page\"/> and <c>Get()</c>.\n/// </summary>\n",
        "/// <param name=\"url\">The URL of the page.</param>\n/// <returns>The page body.</returns>\n",
        "/// <exception cref=\"IOException\">Thrown if <paramref name=\"url\"/> fails.</exception>\n",
        "/// <remarks>\n/// <para>The first paragraph.</para>\n/// <para>\n/// The second paragraph.\n/// </para>\n",
        "/// </remarks>\n/// <example>\n/// Use it like this:\n/// <code>\n/// var page = Fetch(url);\n",
        "/// Console.WriteLine(page);\n",
        "/// </code>\n/// </example>\n/// <seealso cref=\"Other\"/>\nvoid Fetch(string url) {}\n"
    );

    #[test]
    fn block_tags_are_markup_descriptions_are_prose_and_code_is_code() -> TestResult {
        let text = block_doc(FETCH_LINES);
        assert_eq!(
            prose_of("a.cs", &text, &Tags::default())?,
            [
                "Fetches a page, see `Page` and `Get()`.",
                "The URL of the page.",
                "The page body.",
                "Thrown if `url` fails.",
                "The first paragraph.",
                "Use it like this:",
            ]
        );
        assert_eq!(reasons_of("a.cs", &text, &Tags::default())?.get(&15), Some(&NotProseReason::Code));
        Ok(())
    }

    #[test]
    fn tags_are_markup_descriptions_are_prose_and_code_is_code() -> TestResult {
        let classified = read("a.cs", FETCH_DOC, &Tags::default())?;
        let segments: Vec<String> = classified.segments.iter().map(Segment::text).collect();
        assert_eq!(
            segments,
            [
                "Fetches a page, see `Page` and `Get()`.",
                "The URL of the page.",
                "The page body.",
                "Thrown if `url` fails.",
                "The first paragraph.",
                "The second paragraph.",
                "Use it like this:",
            ]
        );
        for number in [18, 19, 20] {
            assert!(classified.not_prose.contains_key(&number), "line {number}");
        }
        Ok(())
    }

    #[test]
    fn the_text_may_follow_the_opening_on_its_line_in_a_block_comment() -> TestResult {
        let one = "/** <summary>Does a thing.</summary> */\nvoid F() {}\n";
        assert_eq!(prose_of("a.cs", one, &Tags::default())?, ["Does a thing."]);
        let two = "/** <summary>Does a thing,\n * and more.</summary>\n */\nvoid F() {}\n";
        assert_eq!(prose_of("a.cs", two, &Tags::default())?, ["Does a thing,\nand more."]);
        Ok(())
    }

    #[test]
    fn the_indent_of_a_line_means_nothing_in_a_block_comment() -> TestResult {
        let text = block("/**", &["<summary>", "    Does a thing.", "</summary>"]) + "void F() {}\n";
        assert_eq!(prose_of("a.cs", &text, &Tags::default())?, ["Does a thing."]);
        Ok(())
    }

    #[test]
    fn a_block_comment_that_is_no_doc_comment_is_a_comment() -> TestResult {
        let text = "/* <summary>Does a thing.</summary> */\nvoid F() {}\n";
        assert_eq!(prose_of("a.cs", text, &Tags::default())?, ["<summary>Does a thing.</summary>"]);
        Ok(())
    }

    #[test]
    fn the_indent_of_a_line_means_nothing() -> TestResult {
        let text =
            "/// <summary>\n/// \t<c>true</c> if it is found; otherwise, <c>false</c>.\n/// </summary>\nbool F() {}\n";
        assert_eq!(prose_of("a.cs", text, &Tags::default())?, ["`true` if it is found; otherwise, `false`."]);
        Ok(())
    }
}
