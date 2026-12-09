// SPDX-License-Identifier: MIT AND Apache-2.0
//! This module reads the doc comments (`/** */`) of TypeScript as `TypeDoc` reads them.
//!
//! `TypeDoc` lexes the comment into tokens (`lexBlockComment` in `src/lib/converter/comments/blockLexer.ts`).
//! `parseComment` in `parser.ts` turns the tokens into a summary and block tags.
//! The tag tables are in `src/lib/utils/options/tsdoc-defaults.ts`, and `MarkedPlugin.tsx` renders the Markdown.
//!
//! This file ports code of `TypeDoc` (Apache License 2.0), and Tersely changed it.

use crate::extract::comments::doc_formats::inline::skip_spaces;
use crate::extract::comments::doc_formats::jsdoc::{VALUE_TAGS, read_markdown};
use crate::extract::comments::doc_formats::{DocFormat, DocStyle, Row, head_place};
use crate::extract::comments::extract::Language;
use crate::extract::text::Tags;

/// `modifierTags` in `tsdoc-defaults.ts`.
/// `blockContent` in `parser.ts` takes such a tag out of the text, and the block keeps the rest of the text.
const MODIFIER_TAGS: &[&str] = &[
    "alpha",
    "beta",
    "eventProperty",
    "experimental",
    "internal",
    "override",
    "packageDocumentation",
    "public",
    "readonly",
    "sealed",
    "virtual",
    "abstract",
    "class",
    "disableGroups",
    "enum",
    "event",
    "expand",
    "hidden",
    "hideCategories",
    "hideconstructor",
    "hideGroups",
    "ignore",
    "inline",
    "interface",
    "namespace",
    "function",
    "overload",
    "private",
    "protected",
    "reexport",
    "showCategories",
    "showGroups",
    "useDeclaredType",
    "primaryExport",
];

/// The block tags of `tsdoc-defaults.ts` whose text is a name, a type or a reference.
/// `@satisfies`, `@this` and `@type` give a type, `@category` and `@group` name a group, and `@extends` a class.
/// The text of `@license` is a notice, and `@jsx` a pragma.
const VALUE_BLOCK_TAGS: &[&str] = &[
    "category",
    "group",
    "document",
    "module",
    "mergeModuleWith",
    "extends",
    "augments",
    "import",
    "satisfies",
    "sortStrategy",
    "this",
    "type",
    "license",
    "jsx",
    "preventInline",
    "inlineType",
    "preventExpand",
    "expandType",
    "inheritDoc",
    "inheritdoc",
];

/// `HAS_USER_IDENTIFIER` in `parser.ts` lists the tags whose text starts with a name.
const NAMED_TAGS: &[&str] = &["callback", "param", "prop", "property", "template", "typedef", "typeParam"];

/// This enum says what the text of a block tag is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Text {
    /// The text is prose after an optional type and, when `named`, a name.
    Prose { named: bool },
    /// The text is a name, a type or a reference.
    Value,
    /// `exampleBlock` in `parser.ts` reads the text: code, or a name and Markdown when it has a fence.
    Example,
    /// `defaultBlockContent` in `parser.ts` reads the text: code, or Markdown when it has code or an inline tag.
    Default,
}

fn text_of(name: &str) -> Text {
    match name {
        "example" => Text::Example,
        "default" | "defaultValue" => Text::Default,
        // These tags give a version, a date, a name or a reference, and every format reads them as markup.
        _ if VALUE_TAGS.contains(&name) || VALUE_BLOCK_TAGS.contains(&name) => Text::Value,
        // The other tags, also an unknown one, keep their text as the content of a block (`blockTag` in `parser.ts`).
        _ => Text::Prose { named: NAMED_TAGS.contains(&name) },
    }
}

/// Returns the name of the tag that opens `text` at `at` and the byte where the name ends.
/// This is the `@` case of `lexBlockComment2` in `blockLexer.ts`.
/// A letter, then letters, digits and dashes, and then a space, a `}` or the end.
fn tag_at(text: &str, at: usize) -> Option<(&str, usize)> {
    let rest = text[at..].strip_prefix('@')?;
    let letters = rest.len() - rest.trim_start_matches(|ch: char| ch.is_ascii_alphabetic()).len();
    if letters == 0 {
        return None;
    }
    let after = &rest[letters..];
    let more = after.len() - after.trim_start_matches(|ch: char| ch.is_ascii_alphanumeric() || ch == '-').len();
    let length = letters + more;
    let ends = rest[length..].chars().next().is_none_or(|ch| ch.is_whitespace() || ch == '}');
    ends.then_some((&rest[..length], at + 1 + length))
}

/// Skips the modifier tags that open `text`, and returns the offset after them and the block tag that follows.
/// `blockContent` takes a modifier tag out of the text and reads on, and any other tag ends the block.
fn skip_modifiers(text: &str) -> (usize, Option<(&str, usize)>) {
    let mut at = skip_spaces(text, 0);
    while let Some((name, end)) = tag_at(text, at) {
        if !MODIFIER_TAGS.contains(&name) {
            return (at, Some((name, end)));
        }
        at = skip_spaces(text, end);
    }
    (at, None)
}

/// Returns, for each row, whether it belongs to a code block of the lexer.
/// The `` ` `` case of `lexBlockComment2` takes a code block when three ticks or more open a line.
/// It ends at the next run of exactly as many ticks, and a block that never ends goes to the end of the comment.
fn fenced_rows(rows: &[Row]) -> Vec<bool> {
    let mut inside = vec![false; rows.len()];
    let text = rows.iter().map(|row| row.text.as_str()).collect::<Vec<_>>().join("\n");
    let mut starts = Vec::with_capacity(rows.len());
    let mut offset = 0;
    for row in rows {
        starts.push(offset);
        offset += row.text.len() + 1;
    }
    let row_of = |at: usize| starts.partition_point(|&start| start <= at).saturating_sub(1);
    let mut index = 0;
    while index < rows.len() {
        let lead = rows[index].text.len() - rows[index].text.trim_start().len();
        let ticks = rows[index].text[lead..].bytes().take_while(|&byte| byte == b'`').count();
        if ticks < 3 {
            index += 1;
            continue;
        }
        let bytes = text.as_bytes();
        let mut at = starts[index] + lead + ticks;
        let mut close = None;
        while at < bytes.len() {
            if bytes[at] == b'`' {
                let run = bytes[at..].iter().take_while(|&&byte| byte == b'`').count();
                if run == ticks {
                    close = Some(row_of(at));
                    break;
                }
                at += run;
            } else if bytes[at] == b'\\' && bytes.get(at + 1).is_some_and(|&next| next != b'\n') {
                at += 2;
            } else {
                at += 1;
            }
        }
        // The lexer tests `isCodeBlock` and a newline in the rest: a block with no end takes the rest of the comment.
        let last = close.unwrap_or(rows.len() - 1);
        if close.is_some() || last > index {
            inside[index..=last].fill(true);
            index = last;
        }
        index += 1;
    }
    inside
}

/// Returns the offset after the type annotation that opens at `at`, as `findEndOfType` in `blockLexer.ts` does.
/// A quote or a backtick starts a string in which a brace counts for nothing.
fn end_of_type(text: &str, at: usize) -> usize {
    let bytes = text.as_bytes();
    let mut pos = at;
    let mut open = 0usize;
    while pos < bytes.len() {
        match bytes[pos] {
            b'{' => open += 1,
            b'}' => {
                open -= 1;
                if open == 0 {
                    break;
                }
            }
            b'`' | b'\'' | b'"' => pos = end_of_string(bytes, pos),
            _ => {}
        }
        pos += 1;
    }
    if pos < bytes.len() && bytes[pos] == b'}' {
        pos += 1;
    }
    pos.min(bytes.len())
}

/// Returns the offset of the quote that ends the string at `pos`, as `findEndOfString` in `blockLexer.ts` does.
fn end_of_string(bytes: &[u8], mut pos: usize) -> usize {
    let quote = bytes[pos];
    pos += 1;
    while pos < bytes.len() {
        if bytes[pos] == quote {
            break;
        } else if bytes[pos] == b'\\' {
            pos += 1;
        } else if quote == b'`' && bytes[pos] == b'$' && bytes.get(pos + 1) == Some(&b'{') {
            while pos < bytes.len() && bytes[pos] != b'}' {
                if matches!(bytes[pos], b'`' | b'\'' | b'"') {
                    pos = end_of_string(bytes, pos) + 1;
                } else {
                    pos += 1;
                }
            }
        }
        pos += 1;
    }
    pos
}

/// Returns the offset where the text after the name starts, as `extractTagName` in `tagName.ts` reads it.
/// The name is a run of non-space characters, and brackets and strings can hold spaces.
/// The dashes and spaces after the name go.
fn after_name(text: &str, from: usize) -> usize {
    let bytes = text.as_bytes();
    let mut pos = skip_spaces(text, from);
    let mut depth = 0isize;
    let mut quote = 0u8;
    while pos < bytes.len() && (depth > 0 || !text[pos..].starts_with(char::is_whitespace)) {
        if quote != 0 {
            if bytes[pos] == quote {
                quote = 0;
                pos += 1;
            } else if bytes[pos] == b'\\' {
                pos += 2;
            } else {
                pos += 1;
            }
        } else {
            match bytes[pos] {
                b'"' | b'\'' | b'`' => quote = bytes[pos],
                b'[' => depth += 1,
                b']' => depth -= 1,
                _ => {}
            }
            pos += 1;
        }
    }
    let pos = pos.min(bytes.len());
    pos + text[pos..].len() - text[pos..].trim_start_matches(|ch: char| ch.is_whitespace() || ch == '-').len()
}

/// Returns the byte offset where the description of a tag starts in `text`.
/// The `text` is the rows of the tag after its name, joined by newlines.
/// A type annotation that follows the tag is no text (`TypeAnnotation` in `blockContent` of `parser.ts`).
fn head_offset(text: &str, named: bool) -> usize {
    let mut at = skip_spaces(text, 0);
    // `braceStartsType && nextNonWs(pos + 1) !== "@"` in `lexBlockComment2`.
    if text[at..].starts_with('{') && !text[skip_spaces(text, at + 1)..].starts_with('@') {
        at = end_of_type(text, at);
    }
    if named { after_name(text, at) } else { skip_spaces(text, at) }
}

/// Returns whether `rows[from..end]` hold code or an inline tag, as `defaultBlockContent` asks.
fn has_code(rows: &[Row], fenced: &[bool], from: usize, end: usize) -> bool {
    (from..end).any(|at| fenced[at] || rows[at].text.contains("{@") || rows[at].text.matches('`').count() >= 2)
}

/// Decides a block whose text is code: the rows after the tag are code.
fn read_code(rows: &mut [Row], index: usize, end: usize, tag_end: usize) {
    if rows[index].text[tag_end..].trim().is_empty() {
        rows[index].tag_markup();
    } else {
        rows[index].tag_code();
    }
    // `<caption>` on the first line is the name of the example.
    let first =
        (index..end).find(|&at| !rows[at].blank() && (at > index || !rows[at].text[tag_end..].trim().is_empty()));
    let caption = first.filter(|&at| {
        let text = if at == index { &rows[at].text[tag_end..] } else { &rows[at].text[..] };
        text.trim().starts_with("<caption>") && text.trim().ends_with("</caption>")
    });
    if let Some(at) = caption {
        rows[at].tag_markup();
    }
    for row in rows[index + 1..end].iter_mut().filter(|row| row.role.is_none() && !row.blank()) {
        row.code();
    }
}

/// Decides the rows of the block tag that opens at `index` after the offset `tag_end` and ends before `end`.
fn read_tag(rows: &mut [Row], fenced: &[bool], index: usize, end: usize, name: &str, tag_end: usize, tags: &Tags) {
    if tags.is_line(name) {
        return;
    }
    let project = tags.contains(name);
    let text = match text_of(name) {
        Text::Value if project => Text::Prose { named: false },
        other => other,
    };
    match text {
        Text::Value => {
            for row in rows[index..end].iter_mut().filter(|row| row.role.is_none() && !row.blank()) {
                row.tag_markup();
            }
        }
        // `exampleBlock` takes the first line of a block with a fence as the name of the example.
        Text::Example if fenced[index + 1..end].contains(&true) => {
            rows[index].tag_markup();
            if index + 1 < end {
                read_markdown(rows, index + 1, 0, end, false);
            }
        }
        Text::Example => read_code(rows, index, end, tag_end),
        Text::Default if !has_code(rows, fenced, index, end) => read_code(rows, index, end, tag_end),
        Text::Prose { .. } | Text::Default => {
            let named = matches!(text, Text::Prose { named: true });
            // The classifier reads the tag row of a project tag.
            if project && !named {
                read_markdown(rows, index, tag_end, end, true);
                return;
            }
            let Some((last, column)) = head_place(rows, index, end, tag_end, |text| Some(head_offset(text, named)))
            else {
                return;
            };
            for row in &mut rows[index..last] {
                row.tag_markup();
            }
            if last == index || !rows[last].text[column..].trim().is_empty() {
                rows[last].prose_from(column, true);
            } else {
                rows[last].tag_markup();
            }
            read_markdown(rows, last, column, end, true);
        }
    }
}

/// Classifies the rows of a `TypeDoc` comment as prose, markup, or code.
fn read_typedoc(rows: &mut [Row], tags: &Tags) {
    let fenced = fenced_rows(rows);
    for (row, &inside) in rows.iter_mut().zip(&fenced) {
        if inside && !row.blank() && row.role.is_none() {
            row.code();
        }
    }
    // A block tag starts a block at the start of a line, after the modifier tags that open it.
    let starts: Vec<(usize, String, usize)> = (0..rows.len())
        .filter(|&at| !fenced[at])
        .filter_map(|at| {
            let (_, found) = skip_modifiers(&rows[at].text);
            found.map(|(name, end)| (at, name.to_string(), end))
        })
        .collect();
    let first = starts.first().map_or(rows.len(), |start| start.0);
    // The text before the first block tag is the summary.
    if first > 0 {
        read_markdown(rows, 0, 0, first, false);
    }
    for (position, (index, name, tag_end)) in starts.iter().enumerate() {
        let end = starts.get(position + 1).map_or(rows.len(), |start| start.0);
        read_tag(rows, &fenced, *index, end, name, *tag_end, tags);
    }
    // A modifier tag at the start of a row leaves the rest of the row in the block before it.
    for (row, &inside) in rows.iter_mut().zip(&fenced) {
        if inside || !matches!(row.role, None | Some(crate::extract::comments::doc_formats::Role::Prose)) {
            continue;
        }
        let (at, found) = skip_modifiers(&row.text);
        if at == row.indent() || found.is_some() {
            continue;
        }
        if row.text[at..].trim().is_empty() {
            row.tag_markup();
        } else {
            row.prose_at(at);
        }
    }
}

pub(crate) struct TypeDoc;

impl DocFormat for TypeDoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::TypeScript, Language::Tsx]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["/**"]
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_typedoc(rows, tags);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::comments::doc_formats::Role;
    use crate::extract::comments::doc_formats::testing::{TestResult, prose_of, reasons_of};
    use crate::extract::document::places_of;

    const CODE: Option<Role> = Some(Role::Code);
    const MARKUP: Option<Role> = Some(Role::Markup);
    const PROSE: Option<Role> = Some(Role::Prose);

    fn rows_of(texts: &[&str], tags: &Tags) -> Vec<Row> {
        let mut rows: Vec<Row> = texts
            .iter()
            .enumerate()
            .map(|(number, text)| Row::new(number + 1, (*text).to_string(), places_of(text, 0), "/**"))
            .collect();
        read_typedoc(&mut rows, tags);
        rows
    }

    fn roles(texts: &[&str]) -> Vec<Option<Role>> {
        rows_of(texts, &Tags::default()).iter().map(|row| row.role).collect()
    }

    /// Returns the text of the row `index` from the start of its prose.
    fn prose_start(texts: &[&str], index: usize) -> String {
        let rows = rows_of(texts, &Tags::default());
        assert_eq!(rows[index].role, PROSE, "{texts:?}");
        rows[index].text[rows[index].start..].to_string()
    }

    // The cases of `extractTagName` in `src/test/comments.test.ts` of TypeDoc (Apache-2.0).
    // Each gives the text after the name, and `head_offset` returns where that text starts.

    #[test]
    fn the_text_after_the_name_of_a_param_is_found_as_extract_tag_name_finds_it() {
        let cases = [
            ("T - abc", "abc"),
            ("Ta abc", "abc"),
            ("[T] - abc", "abc"),
            ("[  Ta ] - abc", "abc"),
            ("[Tb] abc", "abc"),
            ("[T = 1] - abc", "abc"),
            ("[  Ta = 'x'] - abc", "abc"),
            ("[T = []] - abc", "abc"),
            ("[Ta = '['] - abc", "abc"),
            // `Handles an incomplete bracketed name without crashing`.
            ("[T - abc", ""),
            ("[Ta", ""),
            // `Parameter name with type annotation` and `Optional parameter name with default that contains brackets`.
            ("{string} T - Param text", "Param text"),
            ("{string} [T = [1, [\"st[r\"]]] Param text", "Param text"),
            // Any number of dashes goes with the spaces.
            ("T --- abc", "abc"),
        ];
        for (text, expected) in cases {
            assert_eq!(&text[head_offset(text, true)..], expected, "{text}");
        }
    }

    #[test]
    fn a_text_with_no_head_has_its_description_at_the_end() {
        for named in [false, true] {
            assert_eq!(head_offset("", named), 0);
            assert_eq!(head_offset("  ", named), 2);
            assert_eq!(head_offset("{", named), 1);
            assert_eq!(head_offset("x -", true), 3);
        }
    }

    #[test]
    fn a_type_annotation_is_found_as_the_lexer_finds_it() {
        // `Should handle type annotations containing string literals` and `... with object literals`.
        for annotation in
            ["{\"{{}}\"}", "{`${\"{}\"}`}", "{\"text\\\"more {}\"}", "{'{'}", "{{ a: string; b: { c: { d: string }} }}"]
        {
            let text = format!("{annotation} The value.");
            assert_eq!(&text[head_offset(&text, false)..], "The value.", "{annotation}");
        }
        // `Should not parse inline tags as types`.
        assert_eq!(&"{@link foo} text"[head_offset("{@link foo} text", false)..], "{@link foo} text");
        // The case `Should handle unclosed type annotations` has a type that runs to the end.
        assert_eq!(&"{oops"[head_offset("{oops", false)..], "");
    }

    #[test]
    fn the_head_of_a_tag_is_not_prose() {
        assert_eq!(prose_start(&["@param {string} T - Param text"], 0), "Param text");
        assert_eq!(prose_start(&["@returns {number} The sum."], 0), "The sum.");
        assert_eq!(prose_start(&["@throws {Error} If it fails."], 0), "If it fails.");
        assert_eq!(prose_start(&["@typeParam T - The type."], 0), "The type.");
        assert_eq!(prose_start(&["@param {{", "  a: string", "}} T", "  Text of it."], 3), "Text of it.");
        assert_eq!(roles(&["@param {{", "  a: string", "}} T"]), [MARKUP; 3]);
    }

    // `lexBlockComment2` takes a tag at the start of a line only when a space, a `}` or the end follows its name.

    #[test]
    fn a_tag_is_a_word_with_letters_digits_and_dashes() {
        // `Should not mistake a scoped package for a tag`.
        assert_eq!(roles(&["@typescript-eslint/parser @jest/globals"]), [None]);
        assert_eq!(roles(&["@param[in] x"]), [None]);
        // An unknown tag at the start of a line opens a block, and its text is the content of the block.
        assert_eq!(prose_start(&["@jest-environment node"], 0), "node");
        assert_eq!(roles(&["Text.", "@custom A note.", "  More."]), [None, PROSE, PROSE]);
    }

    #[test]
    fn a_modifier_tag_leaves_its_text_in_the_block_that_it_is_in() {
        // `blockContent` takes the tag out of the text and reads on.
        assert_eq!(prose_start(&["@internal The inferred output type"], 0), "The inferred output type");
        assert_eq!(prose_start(&["@beta @internal The text."], 0), "The text.");
        assert_eq!(roles(&["Summary.", "@internal", "More of the summary."]), [None, MARKUP, None]);
        // A block tag after the modifier tags opens a block.
        assert_eq!(prose_start(&["@internal @returns The sum."], 0), "The sum.");
        // The text of the tag before it continues after a modifier tag.
        assert_eq!(prose_start(&["@param x - The value.", "@alpha more of the value."], 1), "more of the value.");
    }

    #[test]
    fn a_tag_that_gives_a_version_a_date_a_name_or_a_reference_is_markup() {
        let texts = ["@since 1.0", "@version 2", "@date 2020", "@author A B", "@copyright A", "@see x", "@sa x"];
        assert_eq!(roles(&texts), [MARKUP; 7]);
        let texts = ["@category Util", "@group Core", "@type {string}", "@satisfies Foo", "@extends Base"];
        assert_eq!(roles(&texts), [MARKUP; 5]);
    }

    // `exampleBlock` and `defaultBlockContent` in `parser.ts`.

    #[test]
    fn the_text_of_example_without_a_fence_is_code() {
        let texts = ["@example", "const x = f(1);", "", "if (x) {", "@deprecated", "Text."];
        assert_eq!(roles(&texts), [MARKUP, CODE, None, CODE, MARKUP, PROSE]);
        assert_eq!(roles(&["@example f(1)"]), [CODE]);
        assert_eq!(roles(&["@example <caption>Name</caption>", "f(1)"]), [MARKUP, CODE]);
    }

    #[test]
    fn the_text_of_example_with_a_fence_is_a_name_and_markdown() {
        let texts = ["@example Name of it", "Some text.", "```ts", "f(1);", "```", "", "    indented", "More."];
        assert_eq!(roles(&texts), [MARKUP, None, CODE, CODE, CODE, None, CODE, None]);
    }

    #[test]
    fn the_text_of_default_is_code_unless_it_has_code_or_an_inline_tag() {
        // `Should recognize @defaultValue as code`, `... as not code if it contains an inline tag`, `... code`.
        assert_eq!(roles(&["@defaultValue code"]), [CODE]);
        assert_eq!(roles(&["@default 5", "@defaultValue {@link x} text"]), [CODE, PROSE]);
        assert_eq!(prose_start(&["@defaultValue `5` is the count."], 0), "`5` is the count.");
    }

    // A code block opens at the start of a line with three ticks or more (`lexBlockComment2`).

    #[test]
    fn a_fence_ends_at_the_same_number_of_ticks_and_one_that_never_ends_takes_the_rest() {
        assert_eq!(roles(&["Text.", "```ts", "@param x", "```", "More."]), [None, CODE, CODE, CODE, None]);
        assert_eq!(roles(&["````", "```", "x", "````", "Text."]), [CODE, CODE, CODE, CODE, None]);
        // `Should treat unclosed code blocks as code`, and the tags after it are in the code.
        assert_eq!(roles(&["Text", "```ts", "foo();", "@param x - Text."]), [None, CODE, CODE, CODE]);
        // The lexer takes a lone opening as text, and `markdown-it` still reads it as a block of code.
        assert_eq!(roles(&["```ts"]), [CODE]);
        // The ticks do not open a line, so they are inline code.
        assert_eq!(roles(&["Text ```x``` more.", "Text."]), [None, None]);
    }

    // `MarkedPlugin.tsx` reads Markdown with `markdown-it`.

    #[test]
    fn the_summary_and_the_text_of_a_tag_are_markdown() {
        let texts =
            ["Text.", "", "    code();", "", "  [Name]: https://example.com", "@returns The value.", "", "    code();"];
        assert_eq!(roles(&texts), [None, None, CODE, None, MARKUP, PROSE, None, CODE]);
    }

    #[test]
    fn the_tags_of_the_project_keep_their_rows() {
        let tags = Tags::new(["customLine"], ["contract"]);
        let rows = rows_of(&["@customLine value", "  more", "@contract The invariant.", "  more", "@since 1.0"], &tags);
        let found: Vec<_> = rows.iter().map(|row| row.role).collect();
        assert_eq!(found, [None, None, None, PROSE, MARKUP]);
    }

    #[test]
    fn the_head_of_each_tag_is_not_prose_in_each_language() -> TestResult {
        for name in ["a.ts", "a.mts", "a.cts", "a.tsx"] {
            for (head, description) in [
                ("@param url - ", "The URL of the request."),
                ("@param {string} [mode=\"fast\"] - ", "The mode of the request."),
                ("@returns ", "The response of the server."),
            ] {
                let text = format!("/**\n * Does a thing.\n *\n * {head}{description}\n */\nfunction f() {{}}\n");
                assert_eq!(prose_of(name, &text, &Tags::default())?, ["Does a thing.", description], "{name} {head}");
            }
        }
        let text = "/**\n * Does a thing.\n * @example\n * foo(a);\n * if (x) {\n * @returns The thing.\n */\n";
        assert_eq!(prose_of("a.ts", text, &Tags::default())?, ["Does a thing.", "The thing."]);
        let reasons = reasons_of("a.ts", text, &Tags::default())?;
        assert_eq!(reasons.get(&4), Some(&crate::extract::comments::classify::NotProseReason::Code));
        Ok(())
    }
}
