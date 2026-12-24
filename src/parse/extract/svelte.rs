// SPDX-License-Identifier: MIT
//! This module finds the comments of a component of Svelte.
//!
//! The grammar of Svelte splits the file into its parts, and the grammar of the language of each part finds its
//! comments.
//! The grammar does not read a comment between the attributes of a tag, so `tag_comments` reads the tag as Svelte does.
//!
//! This file ports code of Svelte 5.61.1 (MIT License), and Tersely changed it.

use std::ops::Range as Bytes;

use tree_sitter::{Node, Range};

use super::treesitter::{comment_nodes, is_case_end, parse_ranges, parse_tree, piece};
use super::{CommentForm, Piece};
use crate::parse::kind::FileKind;
use crate::parse::language::{Language, compiled_grammar_of};
use crate::text::position::ByteOffset;

/// Returns the comments of a component of Svelte, each with the kind of the part that contains it.
/// The kind of a part is the kind that VS Code assigns to such a part, by the identifier of its language.
///
/// The grammar of Svelte finds the text of each `<script>` and `<style>` element, each expression in braces, and each
/// HTML comment.
/// The scripts and the expressions are JavaScript, or TypeScript when a `lang` attribute selects it.
/// `Parser` in `phases/1-parse/index.js` of Svelte 5.61.1 reads the first `<script>` with a `lang` attribute.
/// The value `ts` there selects TypeScript for the whole file.
/// The styles are CSS, or SCSS with `lang="scss"`, which svelte-preprocess reads as SCSS.
/// An HTML comment receives the kind of the component, `svelte`.
/// A comment between the attributes of a tag is JavaScript or TypeScript too (`tag_comments`).
/// The text of the markup outside these parts contains no comment, so a `//` in it is text.
pub(super) fn pieces(text: &str) -> Vec<(FileKind, Piece<'_>)> {
    let source_bytes = text.as_bytes();
    let compiled_grammar = compiled_grammar_of(Language::Svelte);
    let Some(tree) = parse_tree(Language::Svelte, &compiled_grammar.language, source_bytes) else {
        return Vec::new();
    };
    let (mut scripts, mut expressions, mut html) = (Vec::new(), Vec::new(), Vec::new());
    let (mut styles, mut scss, mut starts) = (Vec::new(), Vec::new(), Vec::new());
    let mut lang: Option<bool> = None;
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "start_tag" | "self_closing_tag" if !is_static(node) => starts.push(node.start_byte()),
            // A tag that the grammar cannot read is an error that starts with `<` and the name of the tag.
            "ERROR"
                if node.child(0).is_some_and(|first| first.kind() == "<")
                    && node.child(1).is_some_and(|second| second.kind() == "tag_name") =>
            {
                starts.push(node.start_byte());
            }
            "script_element" | "style_element" => {
                let value = lang_of(node, source_bytes);
                if node.kind() == "script_element" && lang.is_none() {
                    lang = value.map(|value| value == "ts");
                }
                let content = node.named_children(&mut node.walk()).find(|child| child.kind() == "raw_text");
                if let Some(content) = content {
                    let ranges = match node.kind() {
                        "script_element" => &mut scripts,
                        _ if value == Some("scss") => &mut scss,
                        _ => &mut styles,
                    };
                    ranges.push(content.range());
                }
            }
            "svelte_raw_text" => expressions.push(node.range()),
            "comment" => html.push(node),
            _ => {}
        }
        // The stack returns the children in the order of the source, so the walk reaches the first `<script>` first.
        let children: Vec<Node<'_>> = node.children(&mut node.walk()).collect();
        stack.extend(children.into_iter().rev());
    }
    let script = if lang == Some(true) { "typescript" } else { "javascript" };
    let sort_by_start = |ranges: &mut Vec<Range>| ranges.sort_by_key(|range| range.start_byte);
    sort_by_start(&mut scripts);
    sort_by_start(&mut expressions);
    sort_by_start(&mut styles);
    sort_by_start(&mut scss);
    // The grammar ends a tag at a `>` of a comment, and it can then read a tag in the rest of the comment.
    // Such a tag starts inside a comment that the tag before it contains.
    starts.sort_unstable();
    let mut tags: Vec<Bytes<usize>> = Vec::new();
    for start in starts {
        if !tags.iter().any(|comment| comment.contains(&start)) {
            tags.extend(tag_comments(text, start));
        }
    }
    let kind = |id: &str| FileKind::with_id(id).filter(|kind| kind.language().is_some());
    let (Some(component), Some(script)) = (kind("svelte"), kind(script)) else {
        return Vec::new();
    };
    let mut found: Vec<(FileKind, Piece<'_>)> = html
        .iter()
        .filter_map(|&node| Some((component, piece(Language::Svelte, text, node, &html, ByteOffset::ZERO)?)))
        .collect();
    found.extend(tags.iter().filter_map(|range| Some((script, range_piece(text, range.clone(), &tags)?))));
    let parts = [(Some(script), &scripts), (Some(script), &expressions), (kind("css"), &styles), (kind("scss"), &scss)];
    for (part, ranges) in parts {
        let Some((part, language)) = part.and_then(|part| Some((part, part.language()?))) else {
            continue;
        };
        let Some(tree) = parse_ranges(language, source_bytes, ranges) else {
            continue;
        };
        let compiled_grammar = compiled_grammar_of(language);
        let nodes = comment_nodes(tree.root_node(), language, compiled_grammar.query.as_ref(), source_bytes);
        let script = matches!(language, Language::JavaScript | Language::TypeScript);
        found.extend(nodes.iter().filter_map(|&node| {
            let mut item = piece(language, text, node, &nodes, ByteOffset::ZERO)?;
            item.ends_switch_case = script && is_case_end(node);
            Some((part, item))
        }));
    }
    found
}

/// Returns the value of the `lang` attribute of the `<script>` or `<style>` element `node`, unquoted.
fn lang_of<'a>(node: Node<'_>, source_bytes: &'a [u8]) -> Option<&'a str> {
    let start = node.named_children(&mut node.walk()).find(|child| child.kind() == "start_tag")?;
    let attribute = start.named_children(&mut start.walk()).find(|attribute| {
        attribute.kind() == "attribute"
            && attribute
                .named_child(0)
                .is_some_and(|name| name.kind() == "attribute_name" && name.utf8_text(source_bytes) == Ok("lang"))
    })?;
    let mut stack = vec![attribute];
    while let Some(node) = stack.pop() {
        if node.kind() == "attribute_value" {
            return node.utf8_text(source_bytes).ok();
        }
        stack.extend(node.named_children(&mut node.walk()));
    }
    None
}

/// Reports whether `node`, a tag, opens a `<script>` or a `<style>` at the top level of the component.
/// `element` in `phases/1-parse/state/element.js` reads the attributes of such a tag with `read_static_attribute`,
/// which reads no comment.
fn is_static(node: Node<'_>) -> bool {
    let element = node.parent().filter(|parent| matches!(parent.kind(), "script_element" | "style_element"));
    element.and_then(|element| element.parent()).is_some_and(|root| root.kind() == "document")
}

/// Returns the range of each comment between the attributes of the tag that opens at the byte `start` of `text`.
///
/// This is the loop over the attributes of `element` in `phases/1-parse/state/element.js`, with `read_attribute`.
/// A comment is a `//` up to the end of its line or a `/* */` before an attribute or the end of the tag.
/// The tag of the grammar can end too early, at a `>` in such a comment, so the loop reads the source of the tag.
fn tag_comments(text: &str, start: usize) -> Vec<Bytes<usize>> {
    let mut found = Vec::new();
    let mut at = allow_whitespace(text, read_tag_name(text, start + 1, false));
    while let Some(end) = read_attribute(text, at, &mut found) {
        at = allow_whitespace(text, end);
    }
    found
}

/// Reads the comments and the attribute at the byte `at` of `text`, adds each comment to `found`, and returns the end
/// of the attribute (`read_attribute`).
/// It returns `None` at the end of the tag, where no attribute name follows.
///
/// Svelte reads an expression in braces with acorn.
/// The reader finds its end with `find_matching_bracket` of `phases/1-parse/utils/bracket.js`, as loose Svelte does.
/// That function reads each `/` outside a comment as a regular expression up to the next `/` of its line.
/// So a division before a quotation mark or a brace and another `/` on its line can end the expression elsewhere.
fn read_attribute(text: &str, mut at: usize, found: &mut Vec<Bytes<usize>>) -> Option<usize> {
    while let Some(end) = read_comment(text, at) {
        found.push(at..end);
        at = allow_whitespace(text, end);
    }
    let bytes = text.as_bytes();
    if bytes.get(at) == Some(&b'{') {
        // An attachment, a spread and a shorthand end at the brace that closes the expression.
        return find_matching_bracket(bytes, at + 1, b'{').map(|close| close + 1);
    }
    let name_end = read_tag_name(text, at, true);
    if name_end == at {
        return None;
    }
    at = allow_whitespace(text, name_end);
    if bytes.get(at) != Some(&b'=') {
        return Some(at);
    }
    at = allow_whitespace(text, at + 1);
    if text[at..].starts_with("/>") {
        return Some(at + 1);
    }
    read_attribute_value(text, at)
}

/// Returns the end of the comment at the byte `at` of `text`, or `None` when no comment starts there (`read_comment`).
/// A comment that does not end runs to the end of the text.
fn read_comment(text: &str, at: usize) -> Option<usize> {
    let rest = &text[at..];
    if let Some(line) = rest.strip_prefix("//") {
        return Some(line.find('\n').map_or(text.len(), |end| at + 2 + end));
    }
    if let Some(block) = rest.strip_prefix("/*") {
        return Some(block.find("*/").map_or(text.len(), |end| at + 2 + end + 2));
    }
    None
}

/// Returns the end of the value of an attribute at the byte `at` of `text` (`read_attribute_value` and
/// `read_sequence`).
/// The value is quoted, or it ends before a blank, `"`, `'`, `=`, `<`, `>`, a backtick or `/>`.
/// An expression in braces inside it ends at its brace.
fn read_attribute_value(text: &str, mut at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let quote = bytes.get(at).copied().filter(|&byte| byte == b'\'' || byte == b'"');
    if let Some(quote) = quote {
        at += 1;
        if bytes.get(at) == Some(&quote) {
            return Some(at + 1);
        }
    }
    while let Some(ch) = text[at..].chars().next() {
        let done = match quote {
            Some(quote) => bytes[at] == quote,
            None => text[at..].starts_with("/>") || is_whitespace(ch) || "\"'=<>`".contains(ch),
        };
        if done {
            return Some(at + usize::from(quote.is_some()));
        }
        at = if ch == '{' { find_matching_bracket(bytes, at + 1, b'{')? + 1 } else { at + ch.len_utf8() };
    }
    None
}

/// Returns the end of the name of a tag or of an attribute at the byte `at` of `text` (`read_tag_name`).
fn read_tag_name(text: &str, at: usize, attribute: bool) -> usize {
    let len = text[at..]
        .find(|ch: char| is_whitespace(ch) || ch == '/' || ch == '>' || (attribute && matches!(ch, '"' | '\'' | '=')))
        .unwrap_or(text.len() - at);
    at + len
}

/// Returns the byte after the blanks at the byte `at` of `text` (`allow_whitespace`).
fn allow_whitespace(text: &str, at: usize) -> usize {
    at + text[at..].find(|ch: char| !is_whitespace(ch)).unwrap_or(text.len() - at)
}

/// Reports whether `ch` is a blank for the parser of Svelte (`is_whitespace` in `phases/1-parse/utils/whitespace.js`).
fn is_whitespace(ch: char) -> bool {
    matches!(
        ch,
        '\t'..='\r'
            | ' '
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    )
}

/// Returns the index of the bracket of `bytes` that closes the bracket `open` before the byte `at`
/// (`find_matching_bracket` in `phases/1-parse/utils/bracket.js`).
/// The brackets inside a string, a comment or a regular expression do not count.
fn find_matching_bracket(bytes: &[u8], mut at: usize, open: u8) -> Option<usize> {
    let close = match open {
        b'(' => b')',
        b'[' => b']',
        _ => b'}',
    };
    let mut depth = 1_usize;
    while at < bytes.len() {
        match bytes[at] {
            quote @ (b'\'' | b'"' | b'`') => at = find_string_end(bytes, at + 1, quote)? + 1,
            b'/' => match bytes.get(at + 1) {
                None => at += 1,
                Some(b'/') => at = find(bytes, b"\n", at + 1)? + 1,
                Some(b'*') => at = find(bytes, b"*/", at + 1)? + 2,
                Some(_) => at = find_regex_end(bytes, at + 1).map_or(at + 1, |end| end + 1),
            },
            byte => {
                if byte == open {
                    depth += 1;
                } else if byte == close {
                    depth -= 1;
                    if depth == 0 {
                        return Some(at);
                    }
                }
                at += 1;
            }
        }
    }
    None
}

/// Returns the index of the quotation mark that ends the string that opens with `quote` before the byte `at`
/// (`find_string_end`).
/// A string in single or double quotation marks ends at its line.
fn find_string_end(bytes: &[u8], at: usize, quote: u8) -> Option<usize> {
    let end = if quote == b'`' { bytes.len() } else { find(bytes, b"\n", at).unwrap_or(bytes.len()) };
    find_unescaped(&bytes[..end], at, quote)
}

/// Returns the index of the `/` that ends the regular expression that opens before the byte `at`, when it ends on its
/// line (`find_regex_end`).
fn find_regex_end(bytes: &[u8], at: usize) -> Option<usize> {
    let slash = find_unescaped(bytes, at, b'/')?;
    let line_end = find_unescaped(bytes, at, b'\n');
    line_end.is_none_or(|line_end| slash < line_end).then_some(slash)
}

/// Returns the index of the first `byte` at or after `at` that no odd run of backslashes escapes.
/// This is `find_unescaped_char`.
fn find_unescaped(bytes: &[u8], mut at: usize, byte: u8) -> Option<usize> {
    loop {
        let found = at + bytes.get(at..)?.iter().position(|&each| each == byte)?;
        let backslashes = bytes[..found].iter().rev().take_while(|&&each| each == b'\\').count();
        if backslashes % 2 == 0 {
            return Some(found);
        }
        at = found + 1;
    }
}

/// Returns the index of the first `needle` in `bytes` at or after `at`.
fn find(bytes: &[u8], needle: &[u8], at: usize) -> Option<usize> {
    bytes.get(at..)?.windows(needle.len()).position(|window| window == needle).map(|found| at + found)
}

/// Returns the comment at `range` of `text` as a piece, as `piece` returns the piece of a node of a grammar.
/// This function does not treat the comments at `comment_ranges` as code before the comment on its line.
/// It returns `None` when no delimiter of the comment syntax of JavaScript opens the comment.
fn range_piece<'a>(text: &'a str, range: Bytes<usize>, comment_ranges: &[Bytes<usize>]) -> Option<Piece<'a>> {
    let line_start = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
    let follows_code = text[line_start..range.start].char_indices().any(|(offset, ch)| {
        let at = line_start + offset;
        !ch.is_whitespace() && !comment_ranges.iter().any(|comment_range| comment_range.contains(&at))
    });
    let piece_text = text[range.clone()].trim_end_matches(['\r', '\n']);
    let form = CommentForm::of_piece(Language::JavaScript, piece_text);
    #[cfg(test)]
    assert!(form.is_some(), "no delimiter of the comment syntax of JavaScript opens the comment {piece_text:?}");
    Some(Piece {
        line: crate::text::position::LineNumber::of_index(text[..range.start].matches('\n').count()),
        start: crate::text::position::ByteInLine::new(range.start - line_start),
        text: piece_text,
        form: form?,
        follows_code,
        split: None,
        doc_value_position: super::DocValuePosition::None,
        is_doc_by_position: false,
        ends_switch_case: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comments(text: &str) -> Vec<&str> {
        let mut found: Vec<(usize, &str)> = pieces(text)
            .into_iter()
            .map(|(_, piece)| (piece.line.index() * 1000 + piece.start.get(), piece.text))
            .collect();
        found.sort_unstable();
        found.into_iter().map(|(_, text)| text).collect()
    }

    #[test]
    fn a_comment_between_the_attributes_of_a_tag_is_a_comment() {
        assert_eq!(
            comments("<Comp\n  {path}\n  // showPath\n  /* a > b */ scroll={x}\n/>\n"),
            ["// showPath", "/* a > b */"]
        );
        assert_eq!(comments("<p class=\"a\" // trailing > here\n>Text</p>\n"), ["// trailing > here"]);
        // A `>` in a comment can cause the grammar to read a tag inside the comment, which is not a tag.
        assert_eq!(comments("<p // see <b class=\"x\" // inner\n>Text</p>\n"), ["// see <b class=\"x\" // inner"]);
    }

    #[test]
    fn a_value_or_an_expression_contains_no_comment_of_the_tag() {
        assert_eq!(
            comments("<a href=https://example.com title=\"// no\" on:click={() => f(\"} //\")}>x</a>\n"),
            Vec::<&str>::new()
        );
        assert_eq!(comments("<a class=\"a {b ? '}' : c}\" // yes\n>x</a>\n"), ["// yes"]);
        // The attributes of a `<script>` at the top level contain no comment, as `read_static_attribute` reads them.
        assert_eq!(comments("<script // no\n>\n</script>\n"), Vec::<&str>::new());
    }

    #[test]
    fn the_bracket_of_an_expression_skips_strings_comments_and_regular_expressions() {
        let end = |text: &str| find_matching_bracket(text.as_bytes(), 1, b'{');
        assert_eq!(end("{a + '}' + \"}\" + `}` }"), Some(21));
        assert_eq!(end("{a // }\n}"), Some(8));
        assert_eq!(end("{a /* } */ }"), Some(11));
        assert_eq!(end("{/}/.test(a) }"), Some(13));
        assert_eq!(end("{a"), None);
    }
}
