// SPDX-License-Identifier: MIT
//! This module reads JSDoc and TSDoc comments (`/** */`) as the two tools read them.
//!
//! JSDoc 4 cuts the comment into tags (`toTags` in `lib/jsdoc/doclet.js`).
//! Its dictionary says what the text of each tag is (`lib/jsdoc/tag/dictionary/definitions.js`).
//! TSDoc adds its own tags and its own rules for code fences (`NodeParser.ts`).
//! One reader serves both, because the comment carries no sign of its tool.
//! Where the two tools give a different role to the same text, the comment of the rule names the tool that it follows.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use crate::comments::doc_formats::cmark::{Tool, body_roles};
use crate::comments::doc_formats::inline::skip_spaces;
use crate::comments::doc_formats::{DocFormat, DocStyle, Row, head_place};
use crate::comments::extract::Language;
use crate::text::Tags;

/// This struct says which parts of the text of a tag come before its description.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Head {
    has_type: bool,
    has_name: bool,
}

impl Head {
    const NONE: Self = Self { has_type: false, has_name: false };
    const TYPE: Self = Self { has_type: true, has_name: false };
    const TYPE_AND_NAME: Self = Self { has_type: true, has_name: true };
}

/// This enum says what the text of a tag is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Text {
    /// The text is prose after its head.
    Prose(Head),
    /// The text is code.
    Code,
    /// The text is a name, a type or a value, and no tool renders it as prose.
    Value,
}

/// Returns what the text of the tag `name` is.
fn text_of(name: &str) -> Text {
    // JSDoc lowers the title of a tag (`normalise` in `lib/jsdoc/tag/dictionary.js`).
    // TSDoc finds a definition without regard to case (`tryGetTagDefinitionWithUpperCase` in `TSDocConfiguration.ts`).
    // `@defaultValue` is the one name that the two tools give a different role.
    // JSDoc takes it as a synonym of `@default`, and TSDoc defines it as a block of text.
    // The spelling of TSDoc decides.
    if name == "defaultValue" {
        return Text::Prose(Head::NONE);
    }
    let lower = name.to_lowercase();
    match lower.as_str() {
        // The tags of `baseTags` and `closureTags` in `definitions.js` that take a name and a description.
        // `onTagged` of each sets the `params` or `properties` of the doclet, which the template renders.
        // TSDoc reads `@param` and `@typeParam` with the same function, `_parseParamBlock` in `NodeParser.ts`.
        "param" | "arg" | "argument" | "property" | "prop" | "typeparam" => Text::Prose(Head::TYPE_AND_NAME),
        // These take a type and a description: `canHaveType` without `canHaveName` in `definitions.js`.
        "returns" | "return" | "yields" | "yield" | "throws" | "exception" => Text::Prose(Head::TYPE),
        // `@example` keeps its whitespace, and its text is code (`keepsWhitespace` in `definitions.js`).
        // TSDoc reads the text of `@example` as a block of text, and the fence of TSDoc is code in both tools.
        "example" => Text::Code,
        _ if DESCRIPTIONS.contains(&lower.as_str()) || MODIFIERS.contains(&lower.as_str()) => Text::Prose(Head::NONE),
        // The text of every other tag is a name, a type or a value, and no tool renders it as prose.
        // `onTagged` of such a tag in `definitions.js` does not pass its text to the description.
        // The template renders `see` as a link target (`linkto` in `details.tmpl`), and `author` as a name.
        // The default template of JSDoc renders no tag that no dictionary defines, and `tags` of the doclet holds it.
        // TSDoc reads the text of such a tag as a block of text (`_pushNode(docBlockTag)` in `_parseAndPushBlock`).
        // The text of a custom tag is mostly a value, such as `@category Util`, so JSDoc decides.
        _ => Text::Value,
    }
}

/// These tags render a description or a note.
/// They are `description`, `classdesc`, `summary`, `deprecated`, `todo` and `file` in `baseTags` of JSDoc.
/// They are also `remarks` and `decorator` in `StandardTags.ts` of TSDoc.
const DESCRIPTIONS: &[&str] = &[
    "description",
    "desc",
    "classdesc",
    "summary",
    "deprecated",
    "todo",
    "file",
    "fileoverview",
    "overview",
    "remarks",
    "privateremarks",
    "decorator",
];

/// A modifier tag of TSDoc leaves the text after it in the block that it ends.
/// This is `TSDocTagSyntaxKind.ModifierTag` in `_parseAndPushBlock` of `NodeParser.ts`.
/// JSDoc has the same names as tags with no value (`mustNotHaveValue` in `definitions.js`).
const MODIFIERS: &[&str] = &[
    "abstract",
    "virtual",
    "async",
    "generator",
    "global",
    "hideconstructor",
    "ignore",
    "inheritdoc",
    "inner",
    "instance",
    "static",
    "undocumented",
    "public",
    "private",
    "protected",
    "package",
    "readonly",
    "final",
    "override",
    "internal",
    "alpha",
    "beta",
    "experimental",
    "sealed",
    "eventproperty",
    "packagedocumentation",
    "export",
];

/// Returns the name of the tag that opens `text` and the byte where the name ends.
/// `toTags` in `lib/jsdoc/doclet.js` splits the text of a comment before each line that matches `^(\s*)@(\S)`.
/// The title of the tag is the run of non-space characters after the `@`.
fn tag_of(text: &str) -> Option<(&str, usize)> {
    let start = text.len() - text.trim_start().len();
    let after = text[start..].strip_prefix('@')?;
    let length = after.find(char::is_whitespace).unwrap_or(after.len());
    (length > 0).then_some((&after[..length], start + 1 + length))
}

/// Returns the range of the type expression in `text`, `None` when there is none.
/// This is `extractTypeExpression` in `lib/jsdoc/tag/type.js`.
/// It looks for the first `{` that no `@` follows, anywhere in the text, and reads on to the brace that closes it.
fn type_span(text: &str) -> Option<Range<usize>> {
    let start = text
        .char_indices()
        .find(|&(at, ch)| ch == '{' && text[at + 1..].chars().next().is_some_and(|next| next != '@'))
        .map(|(at, _)| at)?;
    let mut count = 1usize;
    let mut chars = text[start + 1..].char_indices();
    while let Some((offset, ch)) = chars.next() {
        match ch {
            // A backslash escapes the next character.
            '\\' => {
                chars.next();
            }
            '{' => count += 1,
            '}' => count -= 1,
            _ => {}
        }
        if count == 0 {
            return Some(start..start + 1 + offset + ch.len_utf8());
        }
    }
    None
}

/// Returns the offset of the description in a non-empty `rest`, as `REGEXP_DESCRIPTION` in `name.js` finds it.
/// The pattern is `(?:(?:[ \t]*\-\s*|\s+)(\S[\s\S]*))?$`.
/// The text follows a dash on the line of the name, or a space.
fn description_after(rest: &str) -> Option<usize> {
    let blanks = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    if rest[blanks..].starts_with('-') {
        let after = blanks + 1;
        let found = after + (rest[after..].len() - rest[after..].trim_start().len());
        if found < rest.len() {
            return Some(found);
        }
    }
    let found = rest.len() - rest.trim_start().len();
    (found > 0 && found < rest.len()).then_some(found)
}

/// Returns the end of the name that opens with `[` in `text`, `None` when its brackets or its quotes do not close.
/// This is `splitNameMatchingBrackets` in `lib/jsdoc/name.js`.
/// A quote is `"` or `'`, and a backslash in a quote escapes the next character.
fn bracket_end(text: &str) -> Option<usize> {
    let mut depth = 0isize;
    let mut quote: Option<char> = None;
    let mut chars = text.char_indices();
    while let Some((at, ch)) = chars.next() {
        if let Some(open) = quote {
            if ch == '\\' {
                chars.next();
            } else if ch == open {
                quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch == '[' {
            depth += 1;
        } else if ch == ']' {
            depth -= 1;
            if depth == 0 {
                return Some(at + 1);
            }
        }
    }
    None
}

/// Returns the offset of the description in `text` that starts with a name, `None` when there is no description.
/// This is `splitName` in `lib/jsdoc/name.js`.
fn description_of(text: &str) -> Option<usize> {
    if text.starts_with('[')
        && let Some(end) = bracket_end(text)
    {
        // `splitNameMatchingBrackets` searches the text from the closing bracket, and the pattern has no start anchor.
        return text[end..]
            .char_indices()
            .find_map(|(at, _)| description_after(&text[end + at..]).map(|found| end + at + found));
    }
    // `REGEXP_NAME_DESCRIPTION` takes a name in brackets when a description follows it, and a word otherwise.
    let bracketed = text.starts_with('[').then(|| text[1..].find(']').filter(|&close| close > 0)).flatten();
    if let Some(close) = bracketed {
        let rest = &text[close + 2..];
        if rest.is_empty() {
            return None;
        }
        if let Some(found) = description_after(rest) {
            return Some(close + 2 + found);
        }
    }
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    (end < text.len()).then(|| description_after(&text[end..]).map(|found| end + found)).flatten()
}

/// Returns the offset after the block tags that stand at `at` in `text`, one after the other.
/// TSDoc reads a tag in the middle of a line when a space or a line break precedes it.
/// This is `_parseBlockTag` in `NodeParser.ts`.
/// The name has a letter and then letters and digits, and a space or the end of the text follows it.
fn skip_tags(text: &str, mut at: usize) -> usize {
    while let Some(rest) = text[at..].strip_prefix('@') {
        let length = rest.len() - rest.trim_start_matches(|ch: char| ch.is_ascii_alphanumeric()).len();
        let ends = rest[length..].chars().next().is_none_or(char::is_whitespace);
        if !rest.starts_with(|ch: char| ch.is_ascii_alphabetic()) || !ends {
            break;
        }
        at = skip_spaces(text, at + 1 + length);
    }
    at
}

/// Returns the byte offset where the description of a tag starts in `text`.
/// The `text` is the rows of the tag after its name, joined by newlines.
/// `getTagInfo` in `lib/jsdoc/tag/type.js` takes the head from the text: the type, and then the name.
fn head_offset(text: &str, head: Head) -> usize {
    // `trim` in `lib/jsdoc/tag.js` removes the whitespace that leads the text of a tag.
    if head == Head::NONE {
        return skip_tags(text, skip_spaces(text, 0));
    }
    let span = if head.has_type { type_span(text) } else { None };
    // The type leaves the text, and the offsets after it move back by its length.
    let without =
        span.as_ref().map_or_else(|| text.to_string(), |span| format!("{}{}", &text[..span.start], &text[span.end..]));
    let back = |at: usize| span.as_ref().map_or(at, |span| if at >= span.start { at + span.len() } else { at });
    let from = skip_spaces(&without, 0);
    let rest = without[from..].trim_end();
    let found = if head.has_name { description_of(rest) } else { (!rest.is_empty()).then_some(0) };
    found.map_or(text.len(), |found| back(from + found))
}

/// Returns whether a row of `text` opens a code fence of TSDoc.
/// `_parseFencedCode` in `NodeParser.ts` wants three backticks at the start of the line and no backtick after them.
fn opens_fence(text: &str) -> bool {
    text.strip_prefix("```").is_some_and(|rest| !rest.contains('`'))
}

/// Returns, for each row, whether it belongs to a code fence of TSDoc.
/// The fence closes at a row of three backticks after optional spaces, and a fence that never closes is no fence.
fn fenced_rows(rows: &[Row]) -> Vec<bool> {
    let mut inside = vec![false; rows.len()];
    let mut index = 0;
    while index < rows.len() {
        if opens_fence(&rows[index].text)
            && let Some(close) =
                (index + 1..rows.len()).find(|&at| rows[at].text.trim_start_matches([' ', '\t']).starts_with("```"))
        {
            inside[index..=close].fill(true);
            index = close;
        }
        index += 1;
    }
    inside
}

static CONSTRUCTOR_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"(?i)@construct(?:s|or)\b"));
static CLASSDESC_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"(?i)@classdesc\b"));

/// Returns what the text of `@class` is.
/// `onTagged` of `class` in `definitions.js` reads the text as the description of the class when it has two words.
/// It does so too when the comment has `@constructs` or `@constructor`, unless the comment has `@classdesc`.
fn class_text(rows: &[Row], index: usize, end: usize, tag_end: usize) -> Text {
    let mut words = rows[index].text[tag_end..].split_whitespace().count();
    words += rows[index + 1..end].iter().map(|row| row.text.split_whitespace().count()).sum::<usize>();
    let comment = rows.iter().map(|row| row.text.as_str()).collect::<Vec<_>>().join("\n");
    if (words >= 2 || CONSTRUCTOR_RE.is_match(&comment)) && !CLASSDESC_RE.is_match(&comment) {
        Text::Prose(Head::NONE)
    } else {
        Text::Value
    }
}

/// Gives the rows from `from` to `end` the roles that a Markdown parser gives them, and skips the rows with a role.
/// The text of the row `from` starts at `column`, and the row has its role already when `skip_first` holds.
/// JSDoc hands the description of a tag to `markdown-it` (`lib/jsdoc/util/markdown.js`, `plugins/markdown.js`).
/// With `html: true` it has the tables and the strikethrough of the options of `Tool::Swift`.
/// A row with an indent that has no role is prose, because the indent of a line after a paragraph continues it.
fn read_body(rows: &mut [Row], from: usize, column: usize, end: usize, skip_first: bool) {
    let mut part = rows[from..end].to_vec();
    part[0].trim_leading(column);
    // A row that a rule has decided, such as a fence of TSDoc, is no text for the parser.
    for (offset, row) in part.iter_mut().enumerate() {
        if row.role.is_some() && !(skip_first && offset == 0) {
            row.text.clear();
            row.columns.clear();
        }
    }
    for (offset, role) in body_roles(&part, Tool::Swift).into_iter().enumerate() {
        let row = &mut rows[from + offset];
        if row.role.is_some() || (skip_first && offset == 0) {
            continue;
        }
        if role.is_some() {
            row.role = role;
        } else if row.indent() > 0 {
            row.prose();
        }
    }
}

/// Decides the rows of the tag that opens at `index` and ends before `end`.
fn read_tag(rows: &mut [Row], index: usize, end: usize, tags: &Tags) {
    let Some((name, found_end)) = tag_of(&rows[index].text) else {
        return;
    };
    let name = name.to_string();
    // A line tag of the project is the whole of its row, and the project decides its role.
    if tags.is_line(&name) {
        return;
    }
    let project = tags.contains(&name);
    let text = if matches!(name.to_lowercase().as_str(), "class" | "constructor") {
        class_text(rows, index, end, found_end)
    } else {
        text_of(&name)
    };
    // A paragraph tag of the project has a text of its own, so a value tag of the project is no markup.
    let text = if project && text == Text::Value { Text::Prose(Head::NONE) } else { text };
    match text {
        Text::Value => {
            for row in rows[index..end].iter_mut().filter(|row| row.role.is_none() && !row.blank()) {
                row.tag_markup();
            }
        }
        Text::Code => {
            if rows[index].text[found_end..].trim().is_empty() {
                rows[index].tag_markup();
            } else {
                rows[index].tag_code();
            }
            for row in rows[index + 1..end].iter_mut().filter(|row| row.role.is_none() && !row.blank()) {
                row.code();
            }
        }
        Text::Prose(head) => {
            // The classifier reads the tag row of a project tag that has no head.
            if project && head == Head::NONE {
                read_body(rows, index, found_end, end, true);
                return;
            }
            let Some((last, column)) = head_place(rows, index, end, found_end, |text| Some(head_offset(text, head)))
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
            read_body(rows, last, column, end, true);
        }
    }
}

/// Classifies the rows of a JSDoc or TSDoc comment as prose, markup, or code.
fn read_jsdoc(rows: &mut [Row], tags: &Tags) {
    let fenced = fenced_rows(rows);
    for (row, &inside) in rows.iter_mut().zip(&fenced) {
        if inside && !row.blank() && row.role.is_none() {
            row.code();
        }
    }
    // A fence of TSDoc hides the lines in it from the tags (`_parseFencedCode`), and `toTags` has no such rule.
    // The fence wins, because the text in it is code in both tools.
    let starts: Vec<usize> = (0..rows.len()).filter(|&at| !fenced[at] && tag_of(&rows[at].text).is_some()).collect();
    let first = starts.first().copied().unwrap_or(rows.len());
    // `fixDescription` in `doclet.js` gives the text before the first tag to `@description` or `@classdesc`.
    if first > 0 {
        read_body(rows, 0, 0, first, false);
    }
    for (position, &index) in starts.iter().enumerate() {
        let end = starts.get(position + 1).copied().unwrap_or(rows.len());
        read_tag(rows, index, end, tags);
    }
}

pub(crate) struct JsDoc;

impl DocFormat for JsDoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::JavaScript, Language::TypeScript, Language::Tsx]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["/**"]
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, _style: DocStyle) {
        read_jsdoc(rows, tags);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comments::classify::NotProseReason;
    use crate::comments::doc_formats::Role;
    use crate::comments::doc_formats::testing::{TestResult, prose_of, reasons_of};
    use crate::document::places_of;

    const CODE: Option<Role> = Some(Role::Code);
    const MARKUP: Option<Role> = Some(Role::Markup);
    const PROSE: Option<Role> = Some(Role::Prose);

    fn rows_of(texts: &[&str], tags: &Tags) -> Vec<Row> {
        let mut rows: Vec<Row> = texts
            .iter()
            .enumerate()
            .map(|(number, text)| Row::new(number + 1, (*text).to_string(), places_of(text, 0), "/**"))
            .collect();
        read_jsdoc(&mut rows, tags);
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

    // The cases of the head are the cases of `getTagInfo` and `splitName`.
    // The rule of each is in `lib/jsdoc/tag/type.js` and `lib/jsdoc/name.js` of JSDoc 4.0.5.

    #[test]
    fn the_description_of_a_param_starts_after_its_type_name_and_dash() {
        let cases = [
            ("@param url - The URL.", "The URL."),
            ("@param {string} [mode=\"fast\"] - The mode.", "The mode."),
            ("@param {string} [mode='a b'] The mode.", "The mode."),
            ("@param {{id: number, name: string}} user - The user.", "The user."),
            ("@param {{a: {b: number}}} options.name The name.", "The name."),
            ("@param {Array<{id: number}>} items - The items.", "The items."),
            ("@arg {number} [count=1] - The count.", "The count."),
            ("@prop {number=} size - The size.", "The size."),
            ("@typeParam T - The type.", "The type."),
            ("@param \u{03b1} - The \u{03b2} parameter.", "The \u{03b2} parameter."),
            // `splitName` takes a hyphen with no space after it as the dash, as `[ \t]*\-\s*` does.
            ("@param x -The value.", "The value."),
            // `\S+` is the name, so a quote has no meaning outside brackets.
            ("@param \"a b\" The value.", "b\" The value."),
            // The type can follow the name or the dash: `string.search(/\{[^@]/)` finds it anywhere.
            ("@param name {string} The name.", "The name."),
            ("@param name - {string} The name.", "The name."),
            // A name with no description, or a dash alone as the name, as `@param {string} - Text`.
            ("@param {string} - The value.", "The value."),
            // The brackets of the name need not close on the row: `splitNameMatchingBrackets` reads on.
            ("@param {string} [a\n  b] The value.", "The value."),
        ];
        for (text, expected) in cases {
            let texts: Vec<&str> = text.split('\n').collect();
            let last = texts.len() - 1;
            assert_eq!(prose_start(&texts, last), expected, "{text}");
        }
    }

    // These are the lines of the test `05 Invalid JSDoc syntax in @param blocks` in `ParsingBasics.test.ts` of TSDoc.
    // TSDoc skips the JSDoc type and the optional name of each, and so does `splitName` of JSDoc.
    // The lines `{"{"} c` and `g {"{"}` are not here, because TSDoc reads a quote in a type and JSDoc does not.

    #[test]
    fn the_params_that_tsdoc_reads_as_jsdoc_have_the_same_description() {
        let lines = [
            "@param {type} a - description",
            "@param {{}} b - description",
            "@param {\"\\\"\"} d - description",
            "@param e {type} - description",
            "@param f {{}} - description",
            "@param h - {type} description",
            "@param i - {{}} description",
            "@param [k] - description",
            "@param [l=] - description",
            "@param [m=[]] - description",
            "@param [n=\"[\"] - description",
            "@param [o=\"\\\"\"] - description",
        ];
        for line in lines {
            assert_eq!(prose_start(&[line], 0), "description", "{line}");
        }
    }

    #[test]
    fn a_name_that_has_no_close_stays_the_first_word() {
        // `splitNameMatchingBrackets` returns `null` for `[x='a`, and `REGEXP_NAME_DESCRIPTION` takes the first word.
        assert_eq!(prose_start(&["@param [x='a] The value."], 0), "The value.");
        // `extractTypeExpression` finds no closing brace, so `{string` is the name.
        assert_eq!(prose_start(&["@param {string The value."], 0), "The value.");
    }

    #[test]
    fn a_type_of_returns_and_throws_leaves_the_description() {
        assert_eq!(prose_start(&["@returns {Promise<Response>} The response."], 0), "The response.");
        assert_eq!(prose_start(&["@return {Map<string, {a: number}>} The map."], 0), "The map.");
        assert_eq!(prose_start(&["@throws {TypeError} If it is no number."], 0), "If it is no number.");
        assert_eq!(prose_start(&["@yields {number} The next number."], 0), "The next number.");
        // An inline tag is no type: `\{[^@]` skips `{@`.
        assert_eq!(
            prose_start(&["@throws {@link RangeError} if out of range."], 0),
            "{@link RangeError} if out of range."
        );
        assert_eq!(prose_start(&["@returns The response."], 0), "The response.");
    }

    #[test]
    fn the_head_can_go_over_many_rows() {
        let texts = ["@param {{", "  id: number", "}}", "user - The user."];
        assert_eq!(roles(&texts), [MARKUP, MARKUP, MARKUP, PROSE]);
        assert_eq!(prose_start(&texts, 3), "The user.");
        let texts = ["@returns {number}", "  The sum."];
        assert_eq!(roles(&texts), [MARKUP, PROSE]);
        assert_eq!(prose_start(&texts, 1), "The sum.");
        let texts = ["@param {{", "  id: number", "}} user - The user."];
        assert_eq!(prose_start(&texts, 2), "The user.");
    }

    #[test]
    fn a_head_with_no_description_has_no_prose() {
        assert_eq!(prose_start(&["@returns {Object<string, any>}"], 0), "");
        assert_eq!(prose_start(&["@param {string} name"], 0), "");
        assert_eq!(roles(&["@param {string}", "  name"]), [MARKUP, MARKUP]);
    }

    // `toTags` in `lib/jsdoc/doclet.js` cuts a tag at each line that matches `^(\s*)@(\S)`.

    #[test]
    fn a_tag_starts_at_each_line_that_opens_with_an_at_sign_and_a_character() {
        // An extra indent does not matter, and the title is the run of non-space characters.
        assert_eq!(roles(&["Text.", "", "  @param x - The value."]), [None, None, PROSE]);
        assert_eq!(prose_start(&["  @param x - The value."], 0), "The value.");
        // `@scope/package` is a tag with the title `scope/package`, which no dictionary defines.
        assert_eq!(roles(&["@scope/package is a name."]), [MARKUP]);
        // An `@` that a space follows is no tag.
        assert_eq!(roles(&["@ foo"]), [None]);
        // An `@` in the middle of a line is no tag in JSDoc.
        assert_eq!(roles(&["Mail me @param x."]), [None]);
    }

    #[test]
    fn the_text_of_an_unknown_tag_is_markup() {
        // `addTag` in `lib/jsdoc/doclet.js` keeps the text of a tag that no dictionary has in `tags` of the doclet.
        // The default template does not render it.
        assert_eq!(roles(&["@custom The value of it.", "  More of it."]), [MARKUP, MARKUP]);
        assert_eq!(roles(&["@category Util", "@jest-environment", "jsdom"]), [MARKUP, MARKUP, MARKUP]);
    }

    #[test]
    fn the_text_of_a_value_tag_is_markup_over_all_its_rows() {
        let texts = [
            "@since 1.2.0",
            "@typedef {Object} Options - The options.",
            "@memberof module:foo",
            "  and more",
            "@see Text.",
        ];
        assert_eq!(roles(&texts), [MARKUP; 5]);
        assert_eq!(roles(&["@this {Foo}", "@template T", "@type {string}"]), [MARKUP, MARKUP, MARKUP]);
        // The template renders `@see` as a link target (`details.tmpl`), and `@author` as a name.
        assert_eq!(roles(&["@see _.reject", "@author Name <name@example.com>"]), [MARKUP, MARKUP]);
    }

    #[test]
    fn a_tag_that_renders_its_text_gives_prose() {
        for tag in ["description", "desc", "classdesc", "summary", "deprecated", "todo", "remarks", "privateRemarks"] {
            let text = format!("@{tag} The text of it.");
            assert_eq!(prose_start(&[&text], 0), "The text of it.", "{tag}");
        }
        // `@default` is a value in JSDoc and `@defaultValue` a block of text in TSDoc.
        assert_eq!(roles(&["@default 5"]), [MARKUP]);
        assert_eq!(roles(&["@defaultvalue 5"]), [MARKUP]);
        assert_eq!(prose_start(&["@defaultValue The count of rows."], 0), "The count of rows.");
        // The text after a modifier tag stays in the block that the tag ends in TSDoc.
        assert_eq!(prose_start(&["@internal Do not use it."], 0), "Do not use it.");
        // A tag has no case in the dictionary of JSDoc.
        assert_eq!(prose_start(&["@Returns {number} The sum."], 0), "The sum.");
    }

    #[test]
    fn a_tag_in_the_middle_of_a_line_is_no_text() {
        // `_parseBlockTag` in `NodeParser.ts` of TSDoc reads `@sealed` as a tag after a space.
        assert_eq!(prose_start(&["@override @sealed"], 0), "");
        assert_eq!(prose_start(&["@beta @customModifier The text of it."], 0), "The text of it.");
        // A character before the `@` makes it part of the text.
        assert_eq!(prose_start(&["@private (@public in the browser)"], 0), "(@public in the browser)");
    }

    #[test]
    fn the_text_of_class_is_a_name_or_a_description() {
        assert_eq!(roles(&["@class Foo"]), [MARKUP]);
        assert_eq!(prose_start(&["@class Foo is a thing of a kind."], 0), "Foo is a thing of a kind.");
        assert_eq!(prose_start(&["@class", "@constructor", "A class."], 0), "");
        let texts = ["@class Foo", "@constructs"];
        assert_eq!(roles(&texts), [PROSE, MARKUP]);
        let texts = ["@class Foo", "@classdesc The class.", "@constructs"];
        assert_eq!(roles(&texts), [MARKUP, PROSE, MARKUP]);
    }

    // `@example` keeps its text (`keepsWhitespace` in `definitions.js`), and the next tag line ends it.

    #[test]
    fn the_text_of_example_is_code_up_to_the_next_tag() {
        let texts = ["@example", "const x = f(1);", "", "if (x) {", "@deprecated", "Text after the tag."];
        assert_eq!(roles(&texts), [MARKUP, CODE, None, CODE, MARKUP, PROSE]);
        assert_eq!(roles(&["@example f(1)"]), [CODE]);
        // `@example` ends at the next line that opens with `@`, even when it holds code.
        assert_eq!(roles(&["@example", "x();", "@deprecated", "y();"]), [MARKUP, CODE, MARKUP, PROSE]);
    }

    // `_parseFencedCode` in `NodeParser.ts` of TSDoc 0.18.0, and the cases of `NodeParserCode.test.ts`.

    #[test]
    fn a_fence_of_tsdoc_is_code_and_hides_its_lines_from_the_tags() {
        let texts = ["The text:", "```ts", "@Component({", "  a: 1", "})", "```", "@returns The value."];
        assert_eq!(roles(&texts), [None, CODE, CODE, CODE, CODE, CODE, PROSE]);
        // The closing fence can have an indent and a word after it, and it still closes.
        assert_eq!(roles(&["```", "code", "     ```"]), [CODE, CODE, CODE]);
        assert_eq!(roles(&["```", "code", "```  a", "Text."]), [CODE, CODE, CODE, None]);
    }

    #[test]
    fn a_fence_that_tsdoc_does_not_open_does_not_hide_a_tag_and_markdown_reads_it() {
        // `CodeFenceOpeningIndent` is the indent of the fence, so `@param` after it is a tag.
        // `markdown-it` has a fence there.
        assert_eq!(roles(&["Text:", "   ```", "@param x - The value."]), [None, CODE, PROSE]);
        // `CodeFenceSpecifierSyntax` is a language with backticks, and CommonMark has no fence either.
        assert_eq!(roles(&["``` some stuff ```", "Text."]), [None, None]);
        // `CodeFenceMissingDelimiter` is a fence that never closes.
        // TSDoc reads the lines after it as text, and CommonMark reads them as code up to the next tag.
        assert_eq!(roles(&["```", "@param x - The value."]), [CODE, PROSE]);
    }

    // The description is Markdown (`plugins/markdown.js`), and `markdown-it` has the indented code of CommonMark.

    #[test]
    fn the_description_is_read_as_markdown() {
        let texts = [
            "Text.",
            "",
            "    code();",
            "",
            "  [Name]: https://example.com",
            "",
            "- item",
            "",
            "  more",
            "",
            "      code",
        ];
        assert_eq!(roles(&texts), [None, None, CODE, None, MARKUP, None, None, None, PROSE, None, CODE]);
        // The line after a paragraph that has an indent continues the paragraph.
        assert_eq!(roles(&["Text", "    more"]), [None, PROSE]);
    }

    #[test]
    fn the_description_of_a_tag_is_read_as_markdown() {
        let texts = ["@param x - The value.", "", "    code();", "", "  Text."];
        assert_eq!(roles(&texts), [PROSE, None, CODE, None, PROSE]);
    }

    #[test]
    fn the_tags_of_the_project_keep_their_rows() {
        let tags = Tags::new(["customLine"], ["contract"]);
        let rows = rows_of(&["@customLine value", "  more", "@contract The invariant.", "  more", "@since 1.0"], &tags);
        let found: Vec<_> = rows.iter().map(|row| row.role).collect();
        assert_eq!(found, [None, None, None, PROSE, MARKUP]);
        // A tag of the project that JSDoc knows keeps its head, and a value tag of the project is no markup.
        let tags = Tags::new([], ["param", "since"]);
        let rows = rows_of(&["@param {{id: number,", "  name: string}} user - The user.", "@since 1.0"], &tags);
        let found: Vec<_> = rows.iter().map(|row| row.role).collect();
        assert_eq!(found, [MARKUP, PROSE, None]);
    }

    fn js_prose(name: &str, text: &str) -> TestResult<Vec<String>> {
        prose_of(name, text, &Tags::default())
    }

    #[test]
    fn the_head_of_each_tag_is_not_prose_in_each_language() -> TestResult {
        let heads = [
            ("@param url - ", "The URL of the request."),
            ("@param {string} [mode=\"fast\"] - ", "The mode of the request."),
            ("@param {{a: {b: number}}} options.name ", "The name."),
            ("@typeParam T - ", "The type of the item."),
            ("@returns {Promise<Response>} ", "The response of the server."),
            ("@throws {TypeError} ", "If the value is no number."),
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
    fn a_prompt_line_is_no_code_and_a_fence_is() -> TestResult {
        let text = "/**\n * Run it.\n *\n * ```sh\n * $ run it\n * ```\n *\n * $ is a sign.\n */\n";
        let reasons = reasons_of("a.js", text, &Tags::default())?;
        assert_eq!(reasons.get(&5), Some(&NotProseReason::Code));
        assert_eq!(reasons.get(&8), None);
        Ok(())
    }
}
