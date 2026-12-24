// SPDX-License-Identifier: MIT
//! This module finds the front matter of a Markdown file, and the prose in the front matter.
//!
//! GitHub supports YAML front matter.
//! Jekyll reads YAML front matter that a `---` or `...` line closes.
//! Hugo reads YAML front matter between `---` lines and TOML front matter between `+++` lines.
//! No spec describes these formats of front matter, so the rules are those of Tersely.
//! tree-sitter-yaml and tree-sitter-toml-ng read the lines between the opening and the closing line.
//! A string value is prose.
//! A key, an anchor, a tag, a comment and a value that is not a string are not prose.
//! A plain scalar that only digits and the characters `+-._eE,` form, such as a version or a date, is not a string.
//! In YAML, a flow value, `[ ... ]` or `{ ... }`, is not prose.
//! In TOML, an array or an inline table is not prose.

use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Format {
    Yaml,
    Toml,
}

#[derive(Clone, Debug)]
pub(super) struct FrontMatter {
    pub(super) format: Format,
    /// This is the byte range of the lines between the opening and the closing line.
    body_range: Range<usize>,
    /// This is the byte offset after the closing line and its line ending.
    pub(super) end_offset: usize,
}

/// This struct pairs a line's starting byte offset in the source with its text without line endings.
struct TextLine<'a> {
    start_offset: usize,
    text: &'a str,
}

/// Returns the lines of `text` from `start_offset` on, each with its offset and without its line ending.
fn split_lines_from(text: &str, start_offset: usize) -> Vec<TextLine<'_>> {
    let mut offset = start_offset;
    text[start_offset..]
        .split_inclusive('\n')
        .map(|line| {
            let line_start = offset;
            offset += line.len();
            let content = line.strip_suffix('\n').unwrap_or(line);
            TextLine { start_offset: line_start, text: content.strip_suffix('\r').unwrap_or(content) }
        })
        .collect()
}

/// Returns the front matter that starts `text` after an optional byte order mark.
/// A line `---` opens YAML and a line `+++` opens TOML.
/// A line `---` or `...` closes YAML, and a line `+++` closes TOML.
pub(super) fn find(text: &str) -> Option<FrontMatter> {
    let start_offset = if text.starts_with('\u{feff}') { '\u{feff}'.len_utf8() } else { 0 };
    let lines = split_lines_from(text, start_offset);
    let first_line = lines.first()?;
    let body_start = lines.get(1)?.start_offset;
    let format = match first_line.text {
        "---" => Format::Yaml,
        "+++" => Format::Toml,
        _ => return None,
    };
    for line in &lines[1..] {
        let is_closing_line = match format {
            Format::Yaml => line.text == "---" || line.text == "...",
            Format::Toml => line.text == "+++",
        };
        if is_closing_line {
            let end_offset =
                text[line.start_offset..].find('\n').map_or(text.len(), |newline| line.start_offset + newline + 1);
            return Some(FrontMatter { format, body_range: body_start..line.start_offset, end_offset });
        }
    }
    None
}

/// Returns the groups of prose in `front_matter` of `text`.
/// A group is the byte ranges of the lines of one string, so a string that spans several lines is one group.
/// A blank line in a string starts another group.
pub(super) fn prose_line_groups(text: &str, front_matter: &FrontMatter) -> Vec<Vec<Range<usize>>> {
    let language: tree_sitter::Language = match front_matter.format {
        Format::Yaml => tree_sitter_yaml::LANGUAGE.into(),
        Format::Toml => tree_sitter_toml_ng::LANGUAGE.into(),
    };
    let mut parser = tree_sitter::Parser::new();
    let body = &text[front_matter.body_range.clone()];
    let Some(tree) = parser.set_language(&language).ok().and_then(|()| parser.parse(body, None)) else {
        return Vec::new();
    };
    let mut groups = Vec::new();
    let mut cursor = tree.walk();
    let mut should_descend = true;
    loop {
        if should_descend {
            let node = cursor.node();
            let is_key = cursor.field_name() == Some("key");
            match string_content_range(body, node) {
                _ if is_key || SKIPPED_NODE_KINDS.contains(&node.kind()) => {}
                Some(content_range) => {
                    append_line_groups(text, front_matter.body_range.start, content_range, &mut groups);
                }
                None if cursor.goto_first_child() => continue,
                None => {}
            }
        }
        if cursor.goto_next_sibling() {
            should_descend = true;
        } else if cursor.goto_parent() {
            should_descend = false;
        } else {
            break;
        }
    }
    groups
}

/// These are the kinds of the nodes that contain no prose.
/// They are a key of TOML, a flow value, an array, an inline table, an anchor, a tag, an alias and a comment.
/// A key of a YAML mapping is the field `key` of its pair.
const SKIPPED_NODE_KINDS: &[&str] = &[
    "bare_key",
    "quoted_key",
    "dotted_key",
    "flow_sequence",
    "flow_mapping",
    "array",
    "inline_table",
    "anchor",
    "tag",
    "alias",
    "comment",
];

/// Returns the byte range of the text of `node` in `body` when the node is a string value.
/// The range omits the quotation marks of a string and the header of a block scalar.
fn string_content_range(body: &str, node: tree_sitter::Node<'_>) -> Option<Range<usize>> {
    let range = node.byte_range();
    match node.kind() {
        // The grammar assigns a plain scalar the kind of its value.
        // The kinds are `string_scalar`, `integer_scalar`, `null_scalar` and the others.
        "plain_scalar" => {
            let scalar_node = node.named_child(0)?;
            (scalar_node.kind() == "string_scalar" && is_plain_string(&body[range.clone()])).then_some(range)
        }
        "double_quote_scalar" | "single_quote_scalar" => Some(range.start + 1..range.end - 1),
        "block_scalar" => {
            let header_end = body[range.clone()].find('\n')?;
            Some(range.start + header_end + 1..range.end)
        }
        "string" => {
            let literal = &body[range.clone()];
            if literal.starts_with("\"\"\"") || literal.starts_with("'''") {
                // A newline right after the opening delimiter is not part of the string (TOML 1.0.0, "String").
                let after_opening_newline =
                    literal[3..].strip_prefix("\r\n").or_else(|| literal[3..].strip_prefix('\n'));
                let start = range.end - after_opening_newline.map_or(literal.len() - 3, str::len);
                Some(start..range.end - 3)
            } else {
                Some(range.start + 1..range.end - 1)
            }
        }
        _ => None,
    }
}

/// Appends the ranges of the trimmed lines of `content_range` to `groups`.
/// `content_range` is relative to `body_start` in `text`.
/// A blank line ends a group.
/// The range of each line omits the blanks at the ends of the line.
fn append_line_groups(text: &str, body_start: usize, content_range: Range<usize>, groups: &mut Vec<Vec<Range<usize>>>) {
    let mut group = Vec::new();
    let mut offset = body_start + content_range.start;
    for line in text[body_start + content_range.start..body_start + content_range.end].split_inclusive('\n') {
        let start = offset + (line.len() - line.trim_start().len());
        let end = offset + line.trim_end().len();
        offset += line.len();
        if start < end {
            group.push(start..end);
        } else if !group.is_empty() {
            groups.push(std::mem::take(&mut group));
        }
    }
    if !group.is_empty() {
        groups.push(group);
    }
}

/// Returns the lines of `text` up to the end of `front_matter`, without the ranges of the prose in `front_matter`.
pub(super) fn front_matter_without_prose(text: &str, front_matter: &FrontMatter) -> String {
    let mut output = String::new();
    let mut cursor = 0;
    for range in prose_line_groups(text, front_matter).into_iter().flatten() {
        output.push_str(&text[cursor..range.start]);
        cursor = range.end;
    }
    output.push_str(&text[cursor..front_matter.end_offset]);
    output
}

/// Reports whether the plain value `value` is a string.
/// An empty value, a boolean and null are not strings.
/// A value that only digits and the characters `+-._eE,` form, such as a number or a date, is not a string either.
fn is_plain_string(value: &str) -> bool {
    let lower_value = value.to_ascii_lowercase();
    let is_numeric = value.bytes().all(|byte| byte.is_ascii_digit() || b"+-._eE,".contains(&byte));
    !(lower_value.is_empty() || is_numeric || matches!(lower_value.as_str(), "~" | "null" | "true" | "false"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns each string of the front matter at the start of `text`, with its lines joined by `|`.
    fn prose_groups(text: &str) -> Vec<String> {
        let Some(front_matter) = find(text) else { return vec![format!("no front matter in {text:?}")] };
        prose_line_groups(text, &front_matter)
            .into_iter()
            .map(|group| group.into_iter().map(|range| &text[range]).collect::<Vec<_>>().join("|"))
            .collect()
    }

    #[test]
    fn a_string_in_a_mapping_is_prose_at_each_depth() {
        let text = "---\ntitle: Top title\nmeta:\n  title: Nested title\n  deep:\n    note: \"Quoted\"\nitems:\n  - first item\n  - name: Named item\n    list:\n      - nested dash\n---\n";
        assert_eq!(
            prose_groups(text),
            ["Top title", "Nested title", "Quoted", "first item", "Named item", "nested dash"]
        );
    }

    #[test]
    fn a_comment_an_anchor_a_tag_and_a_key_are_no_prose() {
        let text = "---\na: \"Quoted\" # note\nb: 'It''s' # note\nc: &x Anchored text # note\nd: !!str Tagged text\ne: &y !!str Both\nf: # only a comment\ng: Plain # comment\n# own: comment line\nh: *x\n---\n";
        assert_eq!(prose_groups(text), ["Quoted", "It''s", "Anchored text", "Tagged text", "Both", "Plain"]);
    }

    #[test]
    fn a_value_that_is_no_string_and_a_flow_value_are_no_prose() {
        let text = "---\na: 42\nb: 1.5e3\nc: true\nd: null\ne: ~\nf: [one, two]\ng: { k: v }\nh: [one,\n  two words]\ni: 2020-01-01\nj: Kept\n---\n";
        assert_eq!(prose_groups(text), ["Kept"]);
    }

    #[test]
    fn a_string_that_runs_over_lines_is_one_group_and_a_blank_line_ends_it() {
        let text = "---\nplain: First line\n  second line\n  # comment ends it\nnext: Other\nfolded: >-\n  Folded one\n  folded two\n\n  Paragraph two\nliteral: |\n  Literal\nquoted: \"Open here\n  and closed\n  there\" # c\nlast: end\n---\n";
        assert_eq!(
            prose_groups(text),
            [
                "First line|second line",
                "Other",
                "Folded one|folded two",
                "Paragraph two",
                "Literal",
                "Open here|and closed|there",
                "end"
            ]
        );
    }

    #[test]
    fn the_grammar_of_yaml_reads_what_a_reader_of_lines_cannot() {
        // The text contains a quoted key with `: ` in it, a quoted item with `: `, and quotation marks with brackets in
        // a flow value.
        // It also contains a complex key and a tab in a scalar.
        let text = "---\n\"a: b\": Key with colon\nlist:\n  - \"x: y\"\nflow: [\"(a]\", b]\n? complex key\n: Complex value\ntabbed: one\ttwo\n---\n";
        assert_eq!(prose_groups(text), ["Key with colon", "x: y", "Complex value", "one\ttwo"]);
    }

    #[test]
    fn toml_between_plus_lines_produces_its_strings_and_no_key() {
        let text = "+++\ntitle = \"Toml title\"\nlit = 'Literal' # c\nn = 3\narr = [\"a\"]\n[table]\nname = \"In table\"\nlong = \"\"\"\nFirst\nsecond\n\"\"\"\nshort = '''one'''\n+++\n";
        assert_eq!(prose_groups(text), ["Toml title", "Literal", "In table", "First|second", "one"]);
    }

    #[test]
    fn the_front_matter_ends_at_a_line_of_three_dashes_or_dots_and_starts_at_the_first_line() {
        for text in ["---\na: b\n---\n", "---\na: b\n...\n", "\u{feff}---\r\na: b\r\n---\r\nBody", "---\na: b\n---"] {
            assert_eq!(find(text).map(|front_matter| front_matter.format), Some(Format::Yaml), "{text:?}");
            let end_offset = find(text).map_or(0, |front_matter| front_matter.end_offset);
            assert_eq!(
                &text[end_offset..].trim_start_matches(['\r', '\n']),
                &if text.ends_with("Body") { "Body" } else { "" }
            );
        }
        assert_eq!(find("+++\na = \"b\"\n+++\n").map(|front_matter| front_matter.format), Some(Format::Toml));
        // A closing line of the other kind, a missing closing line and a late opening line produce no front matter.
        for text in
            ["---\na: b\n+++\n", "+++\na = \"b\"\n---\n", "---\na: b\n", "\n---\na: b\n---\n", " ---\na: b\n---\n", ""]
        {
            assert!(find(text).is_none(), "{text:?}");
        }
    }
}
