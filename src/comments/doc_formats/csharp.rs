// SPDX-License-Identifier: MIT
//! This module reads C# XML documentation comments (`///` and `/** */`).

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use crate::comments::doc_formats::inline::Edit;
use crate::comments::doc_formats::{DocFormat, DocStyle, Edited, Role, Row};
use crate::comments::extract::Language;
use crate::text::Tags;

// The order ranks the naming attributes, so `<see href="x" cref="Y"/>` shows the `cref`.
const NAMING: &[&str] = &["cref", "langword", "name", "href"];

const TAG: &str = r#"<(/?)([A-Za-z][\w:.-]*)((?:\s+[\w:.-]+\s*=\s*(?:"[^"]*"|'[^']*'))*)\s*(/?)>"#;

static TAG_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(TAG));

static TAG_START_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(&format!(r"\A{TAG}")));

static ATTRIBUTE_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r#"([\w:.-]+)\s*=\s*(?:"([^"]*)"|'([^']*)')"#));

static CODE_OPEN_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"<code(?:\s[^>]*)?>"));

static CODE_CLOSE_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"</code\s*>"));

/// This enum gives the kind of an XML tag in a C# doc comment.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// A tag of this kind has a description and opens a field, like `param` and `returns`.
    Field,
    /// The tags with a description that is no field, such as `summary` and `remarks`, have this kind.
    Description,
    /// The tags of this kind name a code element in an attribute: `see`, `paramref` and `typeparamref`.
    Reference,
}

impl Shape {
    fn of(name: &str) -> Option<Self> {
        match name {
            "param" | "typeparam" | "returns" | "value" | "exception" | "permission" => Some(Self::Field),
            "summary" | "remarks" | "example" | "para" | "description" | "term" => Some(Self::Description),
            "see" | "paramref" | "typeparamref" => Some(Self::Reference),
            _ => None,
        }
    }
}

fn attribute(attributes: &str, base: usize) -> Option<Range<usize>> {
    let mut best: Option<(usize, Range<usize>)> = None;
    for caps in ATTRIBUTE_RE.captures_iter(attributes) {
        let (Some(name), Some(value)) = (caps.get(1), caps.get(2).or_else(|| caps.get(3))) else {
            continue;
        };
        let Some(rank) = NAMING.iter().position(|naming| *naming == name.as_str()) else {
            continue;
        };
        if best.as_ref().is_none_or(|(found, _)| rank <= *found) {
            best = Some((rank, base + value.start()..base + value.end()));
        }
    }
    best.map(|(_, place)| place)
}

fn inline(row: &Row) -> Option<Edited> {
    if !row.text.contains('<') {
        return None;
    }
    let mut edit = Edit::new(&row.text, &row.columns);
    for caps in TAG_RE.captures_iter(&row.text) {
        let (Some(full), Some(name_match), Some(attr_match)) = (caps.get(0), caps.get(2), caps.get(3)) else {
            continue;
        };
        let name = name_match.as_str().to_lowercase();
        let attributes = attr_match.as_str();
        let empty = caps.get(4).is_some_and(|m| !m.as_str().is_empty());
        edit.keep(full.start());
        if name == "c" || name == "code" {
            edit.put("`", None);
        } else if Shape::of(&name) == Some(Shape::Reference)
            && empty
            && let Some(place) = attribute(attributes, attr_match.start())
        {
            edit.put("`", None);
            edit.drop(place.start);
            edit.keep(place.end);
            edit.put("`", None);
        }
        edit.drop(full.end());
    }
    edit.done()
}

/// Classifies the lines of a C# XML documentation comment as prose, markup, or code.
fn read_csharp(rows: &mut [Row]) {
    let mut in_code = false;
    for row in rows.iter_mut() {
        if row.blank() {
            continue;
        }
        if in_code {
            row.role = Some(Role::Code);
            in_code = !CODE_CLOSE_RE.is_match(&row.text);
            continue;
        }
        if let Some(opening) = CODE_OPEN_RE.find(&row.text)
            && !CODE_CLOSE_RE.is_match(&row.text[opening.end()..])
        {
            in_code = true;
            let rest_blank = row.text[opening.end()..].trim().is_empty();
            if rest_blank {
                row.tag_markup();
            } else {
                row.code();
            }
            continue;
        }
        let name = TAG_START_RE.captures(row.text.trim_start()).and_then(|caps| {
            let is_open = caps.get(1).is_none_or(|m| m.as_str().is_empty());
            is_open.then(|| caps[2].to_lowercase())
        });
        let shape = name.as_deref().and_then(Shape::of);
        let starts = matches!(shape, Some(Shape::Field | Shape::Description));
        let tagged = shape == Some(Shape::Field);
        let edited = inline(row);
        if edited.as_ref().map_or_else(|| row.blank(), |(text, _)| text.trim().is_empty()) {
            if tagged {
                row.tag_markup();
            } else {
                row.markup();
            }
        } else {
            if let Some((text, columns)) = edited {
                row.text = text;
                row.columns = columns;
            }
            let lead = row.indent();
            row.trim_leading(lead);
            if starts {
                row.prose_from(0, tagged);
            }
        }
    }
}

pub(crate) struct CSharpDoc;

impl DocFormat for CSharpDoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::CSharp]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["///", "/**"]
    }

    fn read(&self, rows: &mut [Row], _tags: &Tags, _style: DocStyle) {
        read_csharp(rows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comments::classify::NotProseReason;
    use crate::comments::doc_formats::testing::{TestResult, block, prose_of, read, reasons_of};
    use crate::document::Segment;
    use crate::document::narrow;
    use crate::document::places_of;

    fn row(number: usize, text: &str) -> Row {
        let cols = places_of(text, 0);
        Row::new(number, text.to_string(), cols, "///")
    }

    #[test]
    fn classifies_xml_tags_inline_code_and_code_blocks() {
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
        read_csharp(&mut rows);

        assert_eq!(rows[0].role, Some(Role::Markup));
        assert_eq!(rows[0].text, "<summary>");

        assert_eq!(rows[1].role, None);
        assert_eq!(rows[1].text, "Fetches \u{03b1}, see `Page` and `Get()`.");
        assert_eq!(rows[1].columns.len(), rows[1].text.len());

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
        read_csharp(&mut rows);
        assert_eq!(rows[0].text, "See \u{03b1} `\u{03b2}\u{03b3}` now.");
        assert_eq!(rows[0].columns.len(), rows[0].text.len());
        let beta_idx = rows[0].text.find('\u{03b2}').ok_or("missing beta")?;
        let src_beta_idx = line.find('\u{03b2}').ok_or("missing source beta")?;
        assert_eq!(rows[0].columns[beta_idx..beta_idx + 2], [Some(narrow(src_beta_idx)); 2]);
        Ok(())
    }

    #[test]
    fn marks_code_tag_with_trailing_text_as_code() {
        let mut rows = vec![row(1, "<code> var x = 1;"), row(2, "</code>")];
        read_csharp(&mut rows);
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
