// SPDX-License-Identifier: MIT
//! Reader for JSDoc and TSDoc comments (`/** */`).

use crate::comments::doc_formats::{DocFormat, DocStyle, Role, Row};
use crate::comments::extract::Language;
use crate::text::{Tags, match_tag};

#[derive(Clone, Copy)]
struct Head {
    has_type: bool,
    has_name: bool,
}

fn head_of(tag: &str) -> Option<Head> {
    match tag {
        "param" | "arg" | "argument" | "property" | "prop" | "template" => {
            Some(Head { has_type: true, has_name: true })
        }
        "typeParam" | "typeparam" => Some(Head { has_type: false, has_name: true }),
        "returns" | "return" | "yields" | "yield" | "throws" | "exception" | "type" | "this" | "enum" | "satisfies" => {
            Some(Head { has_type: true, has_name: false })
        }
        "description" | "desc" | "summary" | "classdesc" | "remarks" | "privateRemarks" | "deprecated" | "todo" => {
            Some(Head { has_type: false, has_name: false })
        }
        _ => None,
    }
}

fn skip_line_space(line: &str, column: usize) -> usize {
    let rest = &line[column..];
    let offset = rest.char_indices().find(|&(_, ch)| !ch.is_whitespace()).map_or(rest.len(), |(idx, _)| idx);
    column + offset
}

fn skip_space(texts: &[&str], mut index: usize, mut column: usize) -> (usize, usize) {
    loop {
        let line = texts[index];
        column = skip_line_space(line, column);
        if column < line.len() || index + 1 >= texts.len() {
            return (index, column);
        }
        index += 1;
        column = 0;
    }
}

fn type_end(texts: &[&str], mut index: usize, mut column: usize) -> Option<(usize, usize)> {
    if texts[index][column..].starts_with("{@") {
        return None;
    }
    let mut depth: isize = 0;
    while index < texts.len() {
        let line = texts[index];
        for (offset, ch) in line[column..].char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                return Some((index, column + offset + ch.len_utf8()));
            }
        }
        index += 1;
        column = 0;
    }
    None
}

fn name_end(line: &str, column: usize) -> Option<usize> {
    if line[column..].starts_with('"')
        && let Some(rel) = line[column + 1..].find('"')
    {
        return Some(column + 1 + rel + 1);
    }
    for skip_quotes in [true, false] {
        let mut depth: isize = 0;
        let mut quote: Option<char> = None;
        let mut end = column;
        for (offset, ch) in line[column..].char_indices() {
            if depth == 0 && ch.is_whitespace() {
                break;
            }
            if let Some(q) = quote {
                if ch == q {
                    quote = None;
                }
            } else if skip_quotes && depth > 0 && matches!(ch, '"' | '\'' | '`') {
                quote = Some(ch);
            } else {
                match ch {
                    '[' => depth += 1,
                    ']' => depth -= 1,
                    _ => {}
                }
            }
            end = column + offset + ch.len_utf8();
        }
        if depth == 0 && quote.is_none() {
            return Some(end);
        }
    }
    None
}

fn head_end(texts: &[&str], tag: &str) -> Option<(usize, usize)> {
    let head = head_of(tag)?;
    let (mut index, mut column) = skip_space(texts, 0, 0);
    if head.has_type && texts[index][column..].starts_with('{') {
        let Some((end_idx, end_col)) = type_end(texts, index, column) else {
            return Some((index, column));
        };
        (index, column) = skip_space(texts, end_idx, end_col);
    }
    if head.has_name && column < texts[index].len() {
        let Some(end_column) = name_end(texts[index], column) else {
            return Some((index, column));
        };
        let line = texts[index];
        let is_dash = &line[column..end_column] == "-";
        column = skip_line_space(line, end_column);
        if !is_dash
            && line[column..].starts_with('-')
            && matches!(line[column + 1..].chars().next(), None | Some(' ' | '\t'))
        {
            column = skip_line_space(line, column + 1);
        }
    }
    Some((index, column))
}

/// Classifies the rows of a JSDoc or TSDoc comment as prose, markup, or code.
pub(crate) fn read_jsdoc(rows: &mut [Row], tags: &Tags) {
    let mut in_example = false;
    for index in 0..rows.len() {
        if rows[index].role.is_some() || rows[index].blank() {
            continue;
        }
        if in_example {
            if !rows[index].text.trim_start().starts_with('@') {
                rows[index].role = Some(Role::Code);
                continue;
            }
            in_example = false;
        }
        let Some((sigil, name, found_end)) = match_tag(&rows[index].text) else {
            continue;
        };
        in_example = name == "example";
        if sigil != '@' || tags.line.contains(&name) {
            continue;
        }
        let mut count = 1usize;
        while index + count < rows.len()
            && !rows[index + count].text.trim().is_empty()
            && !rows[index + count].text.trim_start().starts_with('@')
        {
            count += 1;
        }
        let end = {
            let mut texts: Vec<&str> = Vec::with_capacity(count);
            texts.push(&rows[index].text[found_end..]);
            for later in &rows[index + 1..index + count] {
                texts.push(&later.text);
            }
            head_end(&texts, &name)
        };
        let Some((line, column)) = end else {
            if !tags.paragraph.contains(&name) {
                rows[index].decide(Role::Markup, 0, false, true);
            }
            continue;
        };
        let tag_end = if line == 0 { found_end } else { 0 };
        for head in &mut rows[index..index + line] {
            head.decide(Role::Markup, 0, false, true);
        }
        let last = &mut rows[index + line];
        if line == 0 {
            last.decide(Role::Prose, tag_end + column, true, true);
        } else if !last.text[column..].trim().is_empty() {
            last.decide(Role::Prose, column, true, true);
        } else {
            last.decide(Role::Markup, 0, false, true);
        }
    }
}

/// Format reader for JSDoc and TSDoc comments.
pub(crate) struct JsDoc;

impl DocFormat for JsDoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::JavaScript, Language::TypeScript, Language::Tsx]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["/**"]
    }

    fn own_code(&self) -> bool {
        false
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_jsdoc(rows, tags);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comments::classify::NotProseReason;
    use crate::comments::doc_formats::testing::{TestResult, prose_of, reasons_of};

    fn row(number: usize, text: &str) -> Row {
        let cols = (0..text.chars().count()).map(Some).collect();
        Row::new(number, text.to_string(), cols, "/**".to_string())
    }

    #[test]
    fn parses_tag_heads_with_types_defaults_and_unicode() {
        let tags = Tags::default();
        let mut rows = vec![
            row(1, "@param \u{03b1} - The \u{03b2} parameter."),
            row(2, "@param {string} [mode=\"fast\"] - The mode."),
            row(3, "@returns {Promise<Response>} The response."),
            row(4, "@throws {@link RangeError} if out of range."),
        ];
        read_jsdoc(&mut rows, &tags);

        assert_eq!(rows[0].role, Some(Role::Prose));
        assert_eq!(&rows[0].text[rows[0].start..], "The \u{03b2} parameter.");
        assert!(rows[0].begin);
        assert!(rows[0].tagged);

        assert_eq!(rows[1].role, Some(Role::Prose));
        assert_eq!(&rows[1].text[rows[1].start..], "The mode.");

        assert_eq!(rows[2].role, Some(Role::Prose));
        assert_eq!(&rows[2].text[rows[2].start..], "The response.");

        assert_eq!(rows[3].role, Some(Role::Prose));
        assert_eq!(&rows[3].text[rows[3].start..], "{@link RangeError} if out of range.");
    }

    #[test]
    fn handles_multiline_types_and_example_blocks() {
        let tags = Tags::default();
        let mut rows = vec![
            row(1, "@param {{"),
            row(2, "  id: number"),
            row(3, "}}"),
            row(4, "user - The user."),
            row(5, "@example"),
            row(6, "const x = f(1);"),
            row(7, "@license"),
            row(8, "Text after the tag."),
        ];
        read_jsdoc(&mut rows, &tags);

        assert_eq!(rows[0].role, Some(Role::Markup));
        assert_eq!(rows[1].role, Some(Role::Markup));
        assert_eq!(rows[2].role, Some(Role::Markup));
        assert_eq!(rows[3].role, Some(Role::Prose));
        assert_eq!(&rows[3].text[rows[3].start..], "The user.");
        assert_eq!(rows[4].role, Some(Role::Markup));
        assert_eq!(rows[5].role, Some(Role::Code));
        assert_eq!(rows[6].role, Some(Role::Markup));
        assert_eq!(rows[7].role, None);
    }

    #[test]
    fn respects_project_line_and_paragraph_tags() {
        let mut tags = Tags::default();
        tags.line.insert("customLine".to_string());
        tags.paragraph.insert("contract".to_string());
        let mut rows = vec![row(1, "@customLine value"), row(2, "@contract The invariant."), row(3, "@since 1.0")];
        read_jsdoc(&mut rows, &tags);
        assert_eq!(rows[0].role, None);
        assert_eq!(rows[1].role, None);
        assert_eq!(rows[2].role, Some(Role::Markup));
    }

    fn js_prose(name: &str, text: &str) -> TestResult<Vec<String>> {
        prose_of(name, text, &Tags::default())
    }

    #[test]
    fn the_head_of_each_tag_is_not_prose_and_the_description_is() -> TestResult {
        let heads = [
            ("@param url - ", "The URL of the request."),
            ("@param {string} [mode=\"fast\"] - ", "The mode of the request."),
            ("@param {string} [mode='a b'] ", "The mode of the request."),
            ("@param {{id: number, name: string}} user - ", "The user."),
            ("@param {{a: {b: number}}} options.name ", "The name."),
            ("@param {Array<{id: number}>} items - ", "The items."),
            ("@arg {number} [count=1] - ", "The count."),
            ("@property {Object} prop ", "The property."),
            ("@prop {number=} size - ", "The size."),
            ("@typeParam T - ", "The type of the item."),
            ("@template {object} T - ", "The type of the item."),
            ("@returns {Promise<Response>} ", "The response of the server."),
            ("@return {Map<string, {a: number}>} ", "The map."),
            ("@throws {TypeError} ", "If the value is no number."),
            ("@yields {number} ", "The next number."),
            ("@returns ", "The response of the server."),
        ];
        for name in ["a.js", "a.mjs", "a.cjs", "a.jsx", "a.ts", "a.mts", "a.cts", "a.tsx"] {
            for (head, description) in heads {
                let text = format!("/**\n * Does a thing.\n *\n * {head}{description}\n */\nfunction f() {{}}\n");
                assert_eq!(js_prose(name, &text)?, ["Does a thing.", description], "{name} {head}");
            }
        }
        Ok(())
    }

    #[test]
    fn a_type_can_go_over_many_lines() -> TestResult {
        let closing =
            "/**\n * @param {{\n *   id: number,\n *   name: string\n * }} user - The user.\n */\nfunction f() {}\n";
        assert_eq!(js_prose("a.ts", closing)?, ["The user."]);
        let later = "/**\n * @param {{\n *   id: number\n * }}\n * user - The user.\n */\nfunction f() {}\n";
        assert_eq!(js_prose("a.ts", later)?, ["The user."]);
        Ok(())
    }

    #[test]
    fn a_head_with_no_description_is_no_code() -> TestResult {
        let text = concat!(
            "/**\n * Does a thing.\n * @returns {Object<string, any>}\n",
            " * @type {Map<string, {a: number}>}\n */\nlet f;\n"
        );
        assert_eq!(js_prose("a.js", text)?, ["Does a thing."]);
        Ok(())
    }

    #[test]
    fn the_four_forms_give_no_finding() -> TestResult {
        let text = concat!(
            "/**\n * Sends a request.\n *\n * @param url - The URL of the new request.\n",
            " * @param {string} [mode=\"fast\"] - The mode of the request.\n",
            " * @param {{id: number, name: string}} user - The user of the request.\n",
            " * @returns {Promise<Response>} The response of the server.\n */\nfunction send() {}\n"
        );
        assert_eq!(
            js_prose("a.ts", text)?,
            [
                "Sends a request.",
                "The URL of the new request.",
                "The mode of the request.",
                "The user of the request.",
                "The response of the server.",
            ]
        );
        Ok(())
    }

    #[test]
    fn a_code_line_and_a_banner_in_an_example_are_not_reported() -> TestResult {
        let text = concat!(
            "/**\n * Does a thing.\n * @example\n * foo(a);\n * ==========\n * if (x) {\n",
            " * @returns The thing.\n */\n"
        );
        assert_eq!(js_prose("a.js", text)?, ["Does a thing.", "The thing."]);
        let reasons = reasons_of("a.js", text, &Tags::default())?;
        for number in [4, 5, 6] {
            assert_eq!(reasons.get(&number), Some(&NotProseReason::Code), "line {number}");
        }
        Ok(())
    }

    #[test]
    fn a_tag_line_with_an_extra_indent_is_still_a_tag() -> TestResult {
        let text = "/**\n * Does a thing.\n *\n *  @param x - The value.\n *  @returns {number} The thing.\n */\n";
        assert_eq!(js_prose("a.ts", text)?, ["Does a thing.", "The value.", "The thing."]);
        Ok(())
    }

    #[test]
    fn the_checks_of_comments_read_the_description_after_a_type_over_many_lines() -> TestResult {
        let user = "@param {{\n *   id: number\n * }} user - The user.";
        let item = "@param {{\n *   id: number\n * }} item - Call f(x);";
        let text = format!("/**\n * {user}\n * {item}\n */\n");
        assert_eq!(js_prose("a.ts", &text)?, ["The user."]);
        Ok(())
    }
}
