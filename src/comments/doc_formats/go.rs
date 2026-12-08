// SPDX-License-Identifier: MIT
//! This module reads Go doc comments (`//` and `/* */` blocks before declarations) as `go/doc/comment` reads them.
//!
//! The steps follow the Go toolchain.
//! `go/ast` `CommentGroup.Text` turns the comments of a group into text (`go_group`).
//! `go/doc/comment` `Parser.Parse` removes the shared indent (`unindent`) and cuts the text into spans (`parse_spans`).
//! `read_go` gives each row the role of the span that holds it.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::comments::classify::blocks;
use crate::comments::doc_formats::inline::backtick_ends;
use crate::comments::doc_formats::{DocFormat, DocStyle, Edited, Role, Row};
use crate::comments::extract::Comment;
use crate::comments::extract::Language;
use crate::text::{Tags, char_column};

/// The line after a doc comment starts with one of these keywords at column zero.
/// `go/printer` (`intersperseComments`) takes a comment in the first column as a doc comment.
/// The token after it must not be an identifier, and `import` is none.
/// `go/parser` (`consumeCommentGroup`) takes the comment as the lead comment of that token.
static DECLARATION_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A(?:package|import|func|type|var|const)\b"));

static DOC_LINK_RE: LazyLock<FancyRegex> = LazyLock::new(|| {
    crate::compile_fancy_regex(
        r"(?<![\w\])])\[\*?(?:[\w-]+/)*(?=[^\]]*[A-Z.])[A-Za-z_]\w*(?:\.[A-Za-z_]\w*)*\](?![\w(\[])",
    )
});

/// This is `outputPrefix` of `go/doc/example.go`, with the class `[[:space:]]` spelled as its characters.
static GO_OUTPUT_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"(?i)\A[ \t\n\x0b\x0c\r]*(?:unordered )?output:"));

/// This pattern matches a character of a Go identifier.
/// Such a character is a letter (`L`), a decimal digit (`Nd`) or `_`, as the Go specification defines it.
static IDENTIFIER_CHAR_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A[\p{L}\p{Nd}_]\z"));

/// These patterns are the tests `unicode.IsUpper`, `IsLetter` and `IsDigit` of `isOldHeading`.
/// The function is in `go/doc/comment/parse.go`.
static UPPER_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A\p{Lu}\z"));
static LETTER_OR_DIGIT_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A[\p{L}\p{Nd}]\z"));
static LETTER_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A\p{L}\z"));
static LOWER_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A\p{Ll}\z"));

fn matches_char(re: &Regex, ch: char) -> bool {
    re.is_match(ch.encode_utf8(&mut [0; 4]))
}

/// Reports whether `c`, the text of a `//` comment after its marker, is a directive such as `go:noinline`.
/// This follows `isDirective` in `go/ast/ast.go`.
fn is_directive(c: &str) -> bool {
    if c.starts_with("line ") || c.starts_with("extern ") || c.starts_with("export ") {
        return true;
    }
    let Some(colon) = c.find(':') else {
        return false;
    };
    if colon == 0 || colon + 1 >= c.len() {
        return false;
    }
    c.bytes().take(colon + 2).enumerate().all(|(at, b)| at == colon || b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// One line of the text that `CommentGroup.Text` gives, with the place of its first byte in the source line.
#[derive(Debug)]
struct GoLine {
    /// This is the index of the source line in the group.
    row: usize,
    /// This is the byte of the source line where `text` starts.
    offset: usize,
    text: String,
}

/// This is the text of a comment group, as `go/ast` `CommentGroup.Text` gives it before it drops blank lines.
struct GoGroup {
    lines: Vec<GoLine>,
    /// These are the source lines of the directives that `Text` drops.
    directives: Vec<usize>,
    /// This is true when code follows a comment on its last line.
    trailing_code: bool,
    /// This is true when the last comment has no end in the lines.
    open: bool,
}

fn strip_trailing_whitespace(text: &str) -> &str {
    text.trim_end_matches([' ', '\t', '\n', '\r'])
}

/// Returns the text of `raw`, the source lines of one comment group.
/// This follows `CommentGroup.Text` in `go/ast/ast.go`.
/// A `//` comment loses its marker and one space, and a directive is no text.
/// A `/* */` comment loses its two delimiters and keeps its other characters.
/// Each line loses its trailing whitespace.
fn go_group(raw: &[&str]) -> GoGroup {
    let mut group = GoGroup { lines: Vec::new(), directives: Vec::new(), trailing_code: false, open: false };
    let (mut row, mut at) = (0, 0);
    while row < raw.len() {
        let line = raw[row];
        let rest = line.get(at..).unwrap_or_default();
        let body = rest.trim_start();
        let start = line.len() - body.len();
        if body.is_empty() {
            row += 1;
            at = 0;
        } else if let Some(c) = body.strip_prefix("//") {
            if let Some(text) = c.strip_prefix(' ') {
                group.lines.push(GoLine { row, offset: start + 3, text: strip_trailing_whitespace(text).to_string() });
            } else if !c.is_empty() && is_directive(c) {
                group.directives.push(row);
            } else {
                group.lines.push(GoLine { row, offset: start + 2, text: strip_trailing_whitespace(c).to_string() });
            }
            row += 1;
            at = 0;
        } else if body.starts_with("/*") {
            let (mut end_row, mut from) = (row, start + 2);
            let closing = loop {
                if let Some(found) = raw[end_row].get(from..).and_then(|text| text.find("*/")) {
                    break Some(from + found);
                }
                if end_row + 1 >= raw.len() {
                    break None;
                }
                end_row += 1;
                from = 0;
            };
            for (index, line) in raw.iter().enumerate().take(end_row + 1).skip(row) {
                let first = if index == row { start + 2 } else { 0 };
                let last = if index == end_row { closing.unwrap_or(line.len()) } else { line.len() };
                let text = line.get(first..last).unwrap_or_default();
                group.lines.push(GoLine {
                    row: index,
                    offset: first,
                    text: strip_trailing_whitespace(text).to_string(),
                });
            }
            let Some(closing) = closing else {
                group.open = true;
                break;
            };
            (row, at) = (end_row, closing + 2);
        } else {
            group.trailing_code = true;
            break;
        }
    }
    // `Text` removes the blank lines at the start and turns each run of blank lines into one.
    let mut kept: Vec<GoLine> = Vec::with_capacity(group.lines.len());
    for line in group.lines {
        if !line.text.is_empty() || kept.last().is_some_and(|previous| !previous.text.is_empty()) {
            kept.push(line);
        }
    }
    group.lines = kept;
    group
}

fn leading_space(text: &str) -> &str {
    &text[..text.len() - text.trim_start_matches([' ', '\t']).len()]
}

/// Removes the space and tab prefix that all non-blank lines share, and turns a line of whitespace into a blank line.
/// This follows `unindent` in `go/doc/comment/parse.go`, which `Parser.Parse` runs first.
fn unindent(mut lines: Vec<GoLine>) -> Vec<GoLine> {
    let blanks = |lines: &mut Vec<GoLine>| {
        let first = lines.iter().take_while(|line| line.text.is_empty()).count();
        lines.drain(..first);
        while lines.last().is_some_and(|line| line.text.is_empty()) {
            lines.pop();
        }
    };
    blanks(&mut lines);
    let Some(first) = lines.first() else {
        return lines;
    };
    let mut prefix = leading_space(&first.text).to_string();
    for line in lines.iter().skip(1).filter(|line| !line.text.is_empty()) {
        let common = prefix.bytes().zip(line.text.bytes()).take_while(|(a, b)| a == b).count();
        prefix.truncate(common);
    }
    for line in &mut lines {
        if let Some(rest) = line.text.strip_prefix(prefix.as_str()) {
            line.offset += prefix.len();
            line.text = rest.to_string();
        }
        if line.text.trim().is_empty() {
            line.text.clear();
        }
    }
    blanks(&mut lines);
    lines
}

/// Reports whether `line` starts with a space or a tab, as `indented` in `go/doc/comment/parse.go` tests it.
fn indented(line: &str) -> bool {
    line.starts_with([' ', '\t'])
}

/// Splits a line that starts with a list marker into the marker and the rest.
/// The marker is a number, or an empty string for a bullet.
/// This follows `listMarker` in `go/doc/comment/parse.go`.
fn list_marker(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    let first = line.chars().next()?;
    let (number, rest) = if matches!(first, '\u{2022}' | '*' | '+' | '-') {
        ("", &line[first.len_utf8()..])
    } else if first.is_ascii_digit() {
        let digits = line.bytes().take_while(u8::is_ascii_digit).count();
        if !matches!(line.as_bytes().get(digits), Some(b'.' | b')')) {
            return None;
        }
        (&line[..digits], &line[digits + 1..])
    } else {
        return None;
    };
    (indented(rest) && !rest.trim().is_empty()).then_some((number, rest))
}

fn is_list(line: &str) -> bool {
    list_marker(line).is_some()
}

/// Reports whether `line` is a link definition such as `[Text]: https://example.com`.
/// This follows `parseLink` in `go/doc/comment/parse.go`, whose schemes are those of `isScheme`.
fn is_link_definition(line: &str) -> bool {
    if !line.starts_with('[') {
        return false;
    }
    let Some(close) = line.find("]:") else {
        return false;
    };
    if close + 3 >= line.len() || !matches!(line.as_bytes()[close + 2], b' ' | b'\t') {
        return false;
    }
    let url = line[close + 3..].trim();
    url.find("://")
        .is_some_and(|at| matches!(&url[..at], "file" | "ftp" | "gopher" | "http" | "https" | "mailto" | "nntp"))
}

/// Reports whether `line` is a heading that starts with `#`, as `isHeading` in `go/doc/comment/parse.go` tests it.
fn is_heading(line: &str) -> bool {
    line.len() >= 2 && line.starts_with('#') && matches!(line.as_bytes()[1], b' ' | b'\t') && line.trim() != "#"
}

/// Reports whether `line`, which is `all[off]`, is a heading without the `#`.
/// This follows `isOldHeading` in `go/doc/comment/parse.go`.
fn is_old_heading(line: &str, all: &[&str], off: usize) -> bool {
    if off == 0
        || !all[off - 1].is_empty()
        || off + 2 >= all.len()
        || !all[off + 1].is_empty()
        || !leading_space(all[off + 2]).is_empty()
    {
        return false;
    }
    let line = line.trim();
    // A heading starts with an upper case letter and ends with a letter or a digit.
    if !line.chars().next().is_some_and(|ch| matches_char(&UPPER_RE, ch))
        || !line.chars().next_back().is_some_and(|ch| matches_char(&LETTER_OR_DIGIT_RE, ch))
    {
        return false;
    }
    if line.contains([
        ';', ':', '!', '?', '+', '*', '/', '=', '[', ']', '{', '}', '_', '^', '\u{b0}', '&', '\u{a7}', '~', '%', '#',
        '@', '<', '"', '>', '\\',
    ]) {
        return false;
    }
    // An apostrophe is for a possessive `'s` only, and a dot must have a non-space after it.
    let after_apostrophe = line.match_indices('\'').map(|(at, _)| &line[at + 1..]);
    if after_apostrophe.into_iter().any(|rest| rest != "s" && !rest.starts_with("s ")) {
        return false;
    }
    !line.match_indices('.').any(|(at, _)| line[at + 1..].is_empty() || line[at + 1..].starts_with(' '))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Code,
    Heading,
    List,
    OldHeading,
    Para,
}

/// This is the range `start..end` of the lines of one block, and the kind of the block.
#[derive(Debug)]
struct Span {
    start: usize,
    end: usize,
    kind: Kind,
}

/// Cuts the lines of a doc comment into spans of code, lists, headings and paragraphs.
/// This is `parseSpans` in `go/doc/comment/parse.go`, with its recovery of mistakes.
/// An indented line starts code or a list.
/// An unindented list, or a line that ends in `{` or `\` before indented lines, counts as indented.
/// A `}` joins the code before it.
fn parse_spans(lines: &[&str]) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut force_indent = 0;
    let mut i = 0;
    // The loop reads a line at most twice, once unindented and once forced indented.
    let mut budget = 2 * lines.len() + 1;
    'spans: loop {
        while i < lines.len() && lines[i].is_empty() {
            i += 1;
        }
        if i >= lines.len() || budget == 0 {
            break;
        }
        budget -= 1;
        let start = i;
        let (end, kind);
        if i < force_indent || indented(lines[i]) {
            let mut unindented_list_ok = is_list(lines[i]) && i < force_indent;
            i += 1;
            while i < lines.len()
                && (lines[i].is_empty()
                    || i < force_indent
                    || indented(lines[i])
                    || (unindented_list_ok && is_list(lines[i])))
            {
                if lines[i].is_empty() {
                    unindented_list_ok = false;
                }
                i += 1;
            }
            let mut stop = i;
            while stop > start && lines[stop - 1].is_empty() {
                stop -= 1;
            }
            if stop < lines.len() && lines[stop].starts_with('}') {
                stop += 1;
            }
            end = stop;
            kind = if is_list(lines[start]) { Kind::List } else { Kind::Code };
        } else {
            i += 1;
            while i < lines.len() && !lines[i].is_empty() && !indented(lines[i]) {
                i += 1;
            }
            let mut stop = i;
            if i < lines.len() && !lines[i].is_empty() && !is_list(lines[i]) {
                if is_list(lines[i - 1]) {
                    force_indent = stop;
                    stop -= 1;
                    while stop > start && is_list(lines[stop - 1]) {
                        stop -= 1;
                    }
                } else if lines[i - 1].ends_with(['{', '\\']) {
                    force_indent = stop;
                    stop -= 1;
                }
                if start == stop && force_indent > start {
                    i = start;
                    continue 'spans;
                }
            }
            end = stop;
            kind = if end - start == 1 && is_heading(lines[start]) {
                Kind::Heading
            } else if end - start == 1 && is_old_heading(lines[start], lines, start) {
                Kind::OldHeading
            } else {
                Kind::Para
            };
        }
        spans.push(Span { start, end, kind });
        i = end;
    }
    spans
}

thread_local! {
    /// This is the source of the last block that `matches` accepted: the line numbers and the lines.
    static BLOCK: RefCell<Option<(Vec<usize>, Vec<String>)>> = const { RefCell::new(None) };
}

/// Returns the source lines of the rows of a block, and the source byte where the text of each row starts.
/// `GoDoc::matches` has stored the source of the block.
/// A `Row` keeps no source line, and extraction changes the text of a `/* */` comment.
/// It trims the first line, and it removes the indent and the stars of the other lines.
/// A row with no stored source gets the text of a `//` comment line with one space after its marker.
fn source_of(rows: &[Row]) -> (Vec<String>, Vec<usize>) {
    let stored = BLOCK.with(|cell| {
        cell.borrow().as_ref().filter(|(numbers, _)| numbers.iter().eq(rows.iter().map(|row| &row.number))).cloned()
    });
    match stored {
        Some((_, raw)) => {
            let starts = rows
                .iter()
                .map(|row| row.columns.first().copied().flatten().and_then(|at| usize::try_from(at).ok()).unwrap_or(0))
                .collect();
            (raw, starts)
        }
        None => (rows.iter().map(|row| format!("// {}", row.text)).collect(), vec![3; rows.len()]),
    }
}

/// Removes the shared indent from the rows, finds the spans, and gives each row the role of its span.
/// `Parse` cuts the text of the whole group, so a row and a line of the text can differ.
/// Extraction has removed leading characters of a `/* */` row, so `read_go` cuts only what remains of the indent.
fn read_go(rows: &mut [Row]) {
    let (raw, starts) = source_of(rows);
    let raw: Vec<&str> = raw.iter().map(String::as_str).collect();
    let group = go_group(&raw);
    for &row in &group.directives {
        rows[row].markup();
    }
    let lines: Vec<GoLine> = unindent(group.lines).into_iter().filter(|line| line.row < rows.len()).collect();
    let mut trimmed = vec![false; rows.len()];
    for line in lines.iter().filter(|line| !line.text.is_empty()) {
        if !std::mem::replace(&mut trimmed[line.row], true) {
            rows[line.row].trim_leading(line.offset.saturating_sub(starts[line.row]));
        }
    }
    let texts: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
    for span in parse_spans(&texts) {
        let members = &lines[span.start..span.end];
        let members_rows = || members.iter().filter(|line| !line.text.is_empty()).map(|line| line.row);
        match span.kind {
            Kind::Code => {
                for row in members_rows() {
                    rows[row].role = Some(Role::Code);
                }
            }
            Kind::List => {
                let base = members_rows().map(|row| rows[row].indent()).min().unwrap_or(0);
                for row in members_rows() {
                    let start = rows[row].text.floor_char_boundary(base);
                    rows[row].prose_at(start);
                }
                // `list` in `go/doc/comment/parse.go` makes a paragraph of the lines of an item between blank lines.
                let mut chunk: Vec<(usize, &str)> = Vec::new();
                let numbered = list_marker(texts[span.start]).is_some_and(|(number, _)| !number.is_empty());
                let flush = |chunk: &mut Vec<(usize, &str)>, rows: &mut [Row]| {
                    if chunk.iter().all(|(_, text)| is_link_definition(text)) {
                        for &(row, _) in chunk.iter() {
                            rows[row].markup();
                        }
                    }
                    chunk.clear();
                };
                for line in members {
                    let mut text = line.text.as_str();
                    if let Some((number, after)) = list_marker(text)
                        && number.is_empty() != numbered
                    {
                        flush(&mut chunk, rows);
                        text = after;
                    }
                    let text = text.trim();
                    if text.is_empty() {
                        flush(&mut chunk, rows);
                    } else {
                        chunk.push((line.row, text));
                    }
                }
                flush(&mut chunk, rows);
            }
            Kind::Heading | Kind::OldHeading | Kind::Para => {
                if span.kind == Kind::Para && members.iter().all(|line| is_link_definition(&line.text)) {
                    for row in members_rows() {
                        rows[row].markup();
                    }
                    continue;
                }
                for row in members_rows() {
                    // A line that `go/doc/comment` reads as unindented keeps no indent that the extraction left.
                    let lead = rows[row].text.len() - rows[row].text.trim_start_matches([' ', '\t']).len();
                    if span.kind == Kind::OldHeading {
                        // `comment.Printer` writes an old heading as `# Heading`, which is how Vale reads a heading.
                        rows[row].trim_leading(lead);
                        rows[row].text.insert_str(0, "# ");
                        rows[row].columns.splice(0..0, [None, None]);
                    } else if rows[row].indent() > 0 {
                        rows[row].prose_at(lead);
                    }
                }
            }
        }
    }
}

/// Reports whether `name` is the name of a test of kind `prefix`, such as `Example` in `ExampleClient`.
/// This follows `isTest` in `go/doc/example.go`.
fn is_test(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix).is_some_and(|rest| rest.chars().next().is_none_or(|ch| !matches_char(&LOWER_RE, ch)))
}

/// Returns the first and the last line (from 1) of the body of each example function in the Go source `text`.
/// `Examples` in `go/doc/example.go` takes a function, not a method, with a body, no parameter and no result.
/// Its name must be one that `isTest` accepts for `Example`.
fn example_bodies(text: &str) -> Vec<(usize, usize)> {
    let mut parser = tree_sitter::Parser::new();
    if parser.set_language(&tree_sitter_go::LANGUAGE.into()).is_err() {
        return Vec::new();
    }
    let Some(tree) = parser.parse(text, None) else {
        return Vec::new();
    };
    let root = tree.root_node();
    let mut cursor = root.walk();
    let mut found = Vec::new();
    for decl in root.children(&mut cursor).filter(|decl| decl.kind() == "function_declaration") {
        let name = decl.child_by_field_name("name").and_then(|node| text.get(node.byte_range()));
        let empty = |field: &str| decl.child_by_field_name(field).is_none_or(|node| node.named_child_count() == 0);
        if let (Some(name), Some(body)) = (name, decl.child_by_field_name("body"))
            && is_test(name, "Example")
            && empty("parameters")
            && empty("result")
        {
            found.push((body.start_position().row + 1, body.end_position().row + 1));
        }
    }
    found
}

/// Marks the expected output of the example functions of a Go test file as code.
/// `Examples` in `go/doc/example.go` takes the last comment group in the body of an example function.
/// Its text is the output when it starts with `Output:` or `Unordered output:`, in any case.
/// That is `exampleOutput` and `lastComment`.
/// A comment group is a run of adjacent comment lines (`consumeCommentGroup` in `go/parser`).
/// A comment after code on its line is a group of its own.
pub(crate) fn mark_example_output(text: &str, comments: &mut BTreeMap<usize, Comment>) {
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    for (open, close) in example_bodies(text) {
        // A comment on the line of the closing brace follows the body, except in a body of one line.
        let inside =
            comments.range(open..close.max(open + 1)).map(|(&number, comment)| (number, comment.after_code.is_some()));
        let mut group: Vec<usize> = Vec::new();
        let mut previous_trailing = true;
        for (number, trailing) in inside {
            if trailing || previous_trailing || group.last().is_some_and(|&last| last + 1 != number) {
                group.clear();
            }
            group.push(number);
            previous_trailing = trailing;
        }
        let Some(raw) = source_lines(&lines, &group) else { continue };
        let first = go_group(&raw).lines.into_iter().find(|line| !line.text.is_empty());
        if first.is_some_and(|line| GO_OUTPUT_RE.is_match(&line.text)) {
            for number in group {
                if let Some(comment) = comments.get_mut(&number).filter(|comment| comment.after_code.is_none()) {
                    comment.code = true;
                }
            }
        }
    }
}

/// Reports whether `ch` can be in a Go identifier.
fn is_identifier_char(ch: char) -> bool {
    matches_char(&IDENTIFIER_CHAR_RE, ch)
}

/// Returns the identifier that `text` starts with.
fn identifier(text: &str) -> Option<&str> {
    text.chars().next().filter(|&ch| ch == '_' || matches_char(&LETTER_RE, ch))?;
    let end = text.char_indices().find(|&(_, ch)| !is_identifier_char(ch)).map_or(text.len(), |(at, _)| at);
    Some(&text[..end])
}

/// Returns the names that the declarations of the Go source `text` declare, by the line where each starts (from 0).
/// A declaration is a function, a method, a type, a variable or a constant, in a group or not.
/// A field of a struct and a method of an interface are declarations too.
/// These are the nodes of `go/ast` that have a `Doc` comment, and a parameter is none of them.
/// The first node that starts on a line wins, so `type T struct{ F int }` declares `T`.
fn declared_names(text: &str) -> HashMap<usize, Vec<String>> {
    let mut found: HashMap<usize, Vec<String>> = HashMap::new();
    let mut parser = tree_sitter::Parser::new();
    if parser.set_language(&tree_sitter_go::LANGUAGE.into()).is_err() {
        return found;
    }
    let Some(tree) = parser.parse(text, None) else {
        return found;
    };
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        let mut cursor = node.walk();
        let children: Vec<_> = node.children(&mut cursor).collect();
        if matches!(
            node.kind(),
            "function_declaration"
                | "method_declaration"
                | "type_spec"
                | "type_alias"
                | "var_spec"
                | "const_spec"
                | "field_declaration"
                | "method_elem"
        ) {
            let mut names: Vec<String> = node
                .children_by_field_name("name", &mut node.walk())
                .filter(|name| name.kind() != ",")
                .filter_map(|name| text.get(name.byte_range()))
                .map(str::to_string)
                .collect();
            // An embedded field has the name of its type.
            if names.is_empty()
                && node.kind() == "field_declaration"
                && let Some(embedded) = node.child_by_field_name("type")
                && let Some(name) = text.get(embedded.byte_range())
            {
                names.push(name.trim_start_matches('*').to_string());
            }
            found.entry(node.start_position().row).or_insert(names);
        }
        stack.extend(children.into_iter().rev());
    }
    found
}

/// Collects `(line, column)` locations where a Go doc comment opens with the name of the declaration after it.
/// `go/doc/comment` has no such rule, so this follows go.dev/doc/comment.
/// The comment of a declaration starts with the name that the declaration declares.
/// `A`, `An` or `The` can come before the name.
pub(crate) fn go_doc_names(lines: &[String], comments: &BTreeMap<usize, Comment>) -> HashSet<(usize, usize)> {
    let mut found = HashSet::new();
    let declared = declared_names(&lines.join("\n"));
    for block in blocks(lines, comments, Some(Language::Go), Some(DocStyle::default())) {
        let Some(raw) = source_lines(lines, &block) else {
            continue;
        };
        let group = go_group(&raw);
        let next = block[0] - 1 + raw.len();
        let Some(names) = declared.get(&next).filter(|_| !group.trailing_code && !group.open) else {
            continue;
        };
        let Some(first) = unindent(group.lines).into_iter().next() else {
            continue;
        };
        let text = first.text.as_str();
        let article =
            ["A ", "An ", "The "].iter().find(|article| text.starts_with(*article)).map_or(0, |article| article.len());
        let after = text[article..].len() - text[article..].trim_start().len();
        for at in [0, article + after].into_iter().take(if article > 0 { 2 } else { 1 }) {
            let Some(number) = block.get(first.row).copied() else {
                continue;
            };
            if identifier(&text[at..]).is_some_and(|word| names.iter().any(|name| name == word)) {
                found.insert((number, char_column(&lines[number - 1], first.offset + at)));
            }
        }
    }
    found
}

/// Returns the source lines of the comments that hold the rows of `block`.
/// A block comment can end on a line that has no row, such as `*/` alone, so the lines can outnumber the rows.
fn source_lines<'a>(lines: &'a [String], block: &[usize]) -> Option<Vec<&'a str>> {
    let first = block.first()?.checked_sub(1)?;
    let mut end = *block.last()?;
    loop {
        let raw: Vec<&str> = lines.get(first..end)?.iter().map(String::as_str).collect();
        if !go_group(&raw).open || end >= lines.len() {
            return Some(raw);
        }
        end += 1;
    }
}

/// Returns the source lines of `block` and the line after them when the block is a doc comment.
/// A doc comment starts at column zero, ends its last line, and has a declaration on the next line.
fn doc_comment<'a>(lines: &'a [String], block: &[usize]) -> Option<(Vec<&'a str>, &'a str)> {
    let raw = source_lines(lines, block)?;
    let head = raw.first()?;
    if !head.starts_with("//") && !head.starts_with("/*") {
        return None;
    }
    let group = go_group(&raw);
    let next = lines.get(block.first()? - 1 + raw.len())?;
    (!group.trailing_code && !group.open && DECLARATION_RE.is_match(next)).then_some((raw, next))
}

/// Wraps each Go doc link in backticks while keeping source column mappings aligned.
fn clean_go(text: &str, columns: &[Option<u32>]) -> Option<Edited> {
    backtick_ends(text, columns, DOC_LINK_RE.find_iter(text).flatten().map(|m| (m.start(), m.end())))
}

pub(crate) struct GoDoc;

impl DocFormat for GoDoc {
    fn languages(&self) -> &'static [Language] {
        &[Language::Go]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["//", "/*"]
    }

    /// `consumeCommentGroup` in `go/parser/parser.go` joins `//` and `/* */` comments on adjacent lines into one group.
    fn joins(&self, first: &str, marker: &str, _style: DocStyle) -> bool {
        matches!(first, "//" | "/*") && matches!(marker, "//" | "/*")
    }

    fn matches(&self, _style: DocStyle, lines: &[String], block: &[usize]) -> bool {
        let found = doc_comment(lines, block);
        if let Some((raw, _)) = &found {
            let raw = raw.iter().map(|line| (*line).to_string()).collect();
            BLOCK.with(|cell| *cell.borrow_mut() = Some((block.to_vec(), raw)));
        }
        found.is_some()
    }

    fn read(&self, rows: &mut [Row], _tags: &Tags, _style: DocStyle) {
        read_go(rows);
    }

    fn clean(&self, text: &str, columns: &[Option<u32>]) -> Option<Edited> {
        clean_go(text, columns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comments::classify::NotProseReason;
    use crate::comments::doc_formats::testing::applied;
    use crate::comments::doc_formats::testing::{TestResult, prose_of, read, reasons_of};
    use crate::comments::extract::comments_of;
    use crate::document::Segment;
    use crate::document::places_of;

    fn declares(lines: &[String], block: &[usize]) -> bool {
        doc_comment(lines, block).is_some()
    }

    fn row(number: usize, text: &str) -> Row {
        let cols = places_of(text, 0);
        Row::new(number, text.to_string(), cols, "//")
    }

    fn segments_of(text: &str) -> TestResult<Vec<String>> {
        Ok(read("a.go", text, &Tags::default())?.segments.iter().map(Segment::text).collect())
    }

    fn not_prose_of(text: &str) -> TestResult<BTreeMap<usize, NotProseReason>> {
        reasons_of("a.go", text, &Tags::default())
    }

    fn has_code(text: &str) -> TestResult<bool> {
        Ok(not_prose_of(text)?.values().any(|reason| *reason == NotProseReason::Code))
    }

    fn names_of(text: &str) -> TestResult<Vec<(usize, usize)>> {
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        let comments = comments_of("a.go", text).ok_or("no comments")?;
        let mut names: Vec<(usize, usize)> = go_doc_names(&lines, &comments).into_iter().collect();
        names.sort_unstable();
        Ok(names)
    }

    /// Returns the spans of `lines` as `kind start..end`, where `lines` are unindented already.
    fn spans_of(lines: &[&str]) -> Vec<String> {
        parse_spans(lines).iter().map(|span| format!("{:?} {}..{}", span.kind, span.start, span.end)).collect()
    }

    #[test]
    fn a_doc_comment_starts_at_column_zero_and_ends_before_a_declaration() {
        let lines: Vec<String> = vec![
            "// Package doc.".into(),
            "package http".into(),
            "// Indented note.".into(),
            "  // Not col zero.".into(),
            "func F() {}".into(),
            "/*".into(),
            " * Type doc.".into(),
            "*/".into(),
            "type T int".into(),
            "/* Bad */ var x = 1".into(),
            "var Y = 2".into(),
        ];
        assert!(declares(&lines, &[1]));
        assert!(!declares(&lines, &[3]));
        assert!(!declares(&lines, &[4]));
        assert!(declares(&lines, &[6, 7]));
        assert!(!declares(&lines, &[10]));
    }

    #[test]
    fn a_block_comment_may_end_on_a_line_of_its_own() {
        let lines: Vec<String> = vec!["/*".into(), "Name does a thing.".into(), "*/".into(), "const C = 1".into()];
        assert!(declares(&lines, &[1, 2]));
        let trailing: Vec<String> =
            vec!["/*".into(), "Name does a thing.".into(), "*/ var x = 1".into(), "var Y = 2".into()];
        assert!(!declares(&trailing, &[1, 2]));
    }

    #[test]
    fn a_comment_before_import_is_a_doc_comment() -> TestResult {
        // `go/printer` (`intersperseComments`) takes a comment in the first column as a doc comment before any token
        // but an identifier, and `import` is one.
        let text = "// Import a thing.\n//\n//\tcode()\nimport \"fmt\"\n";
        assert_eq!(not_prose_of(text)?, BTreeMap::from([(3, NotProseReason::Code)]));
        Ok(())
    }

    #[test]
    fn line_and_block_comments_on_adjacent_lines_are_one_doc_comment() -> TestResult {
        // `consumeCommentGroup` in `go/parser/parser.go` joins them.
        // `CommentGroup.Text` keeps the space that follows `/*`, so the second line is indented and code.
        let text = "// A thing.\n/* More. */\nfunc F() {}\n";
        assert_eq!(not_prose_of(text)?, BTreeMap::from([(2, NotProseReason::Code)]));
        assert_eq!(prose_of("a.go", text, &Tags::default())?, ["A thing."]);
        Ok(())
    }

    #[test]
    fn a_directive_line_is_no_text_of_the_comment() -> TestResult {
        // `CommentGroup.Text` drops `//go:noinline` before `Parse` unindents the text.
        let text = "//  Fn draws a thing.\n//go:noinline\nfunc Fn() {}\n";
        assert_eq!(prose_of("a.go", text, &Tags::default())?, ["Fn draws a thing."]);
        assert_eq!(not_prose_of(text)?, BTreeMap::from([(2, NotProseReason::Markup)]));
        // A space after the marker makes it text.
        let group = go_group(&["// Fn draws a thing.", "// go:noinline"]);
        assert_eq!(group.lines.len(), 2);
        assert_eq!(group.directives, Vec::<usize>::new());
        Ok(())
    }

    #[test]
    fn a_directive_is_found_as_go_ast_finds_it() {
        // `isDirective` cases of `go/ast/ast_test.go`.
        for directive in ["line :3", "extern x", "export x", "go:noinline", "foo:bar", "a1:b2", "plugin:x"] {
            assert!(is_directive(directive), "{directive}");
        }
        for text in ["", " go:x", "go: x", "go:", ":x", "Go:x", "go :x", "foo bar:baz", "http://x"] {
            assert!(!is_directive(text), "{text:?}");
        }
    }

    #[test]
    fn the_first_line_of_a_block_comment_that_follows_the_opening_is_indented() -> TestResult {
        // `CommentGroup.Text` cuts only `/*` and `*/`, so the first line keeps its space and the later lines have none.
        // `unindent` finds no shared prefix, and `indented` makes the first line code.
        let text = "/* Name does a thing.\n\nIt does more.\n\n\tx := f()\n\ty := g()\n*/\nfunc Name() {}\n";
        assert_eq!(prose_of("a.go", text, &Tags::default())?, ["It does more."]);
        assert_eq!(
            not_prose_of(text)?,
            BTreeMap::from([(1, NotProseReason::Code), (5, NotProseReason::Code), (6, NotProseReason::Code)])
        );
        // The first line of a one-line comment is the only line, and its space is the shared prefix.
        let single = "/* Name does a thing. */\nfunc Name() {}\n";
        assert_eq!(prose_of("a.go", single, &Tags::default())?, ["Name does a thing."]);
        // The later lines share the indent of the first line.
        let shared = "/* Name does a thing.\n\n It does more.\n*/\nfunc Name() {}\n";
        assert_eq!(prose_of("a.go", shared, &Tags::default())?, ["Name does a thing.\n\nIt does more."]);
        Ok(())
    }

    #[test]
    fn a_heading_without_the_hash_is_a_heading() -> TestResult {
        // `isOldHeading` in `go/doc/comment/parse.go` finds it, and `comment.Printer` writes `# Heading`.
        let text = "// Fn draws.\n//\n// Heading\n//\n// Body text here.\nfunc Fn() {}\n";
        assert_eq!(segments_of(text)?, ["Fn draws.\n\n# Heading\n\nBody text here."]);
        let not_heading = "// Fn draws.\n//\n// Heading.\n//\n// Body text here.\nfunc Fn() {}\n";
        assert_eq!(segments_of(not_heading)?, ["Fn draws.\n\nHeading.\n\nBody text here."]);
        Ok(())
    }

    #[test]
    fn unindented_code_that_follows_a_line_ending_in_a_brace_is_code() -> TestResult {
        // In `parseSpans`, the unindented line ends in `{`, the next line is indented, and `}` joins the code.
        let text = "// Example:\n// func main() {\n//\tx()\n// }\nfunc F() {}\n";
        assert_eq!(
            not_prose_of(text)?,
            BTreeMap::from([(2, NotProseReason::Code), (3, NotProseReason::Code), (4, NotProseReason::Code)])
        );
        assert_eq!(prose_of("a.go", text, &Tags::default())?, ["Example:"]);
        let backslash = "// Example:\n// make \\\n//\tall\nfunc F() {}\n";
        assert_eq!(not_prose_of(backslash)?, BTreeMap::from([(2, NotProseReason::Code), (3, NotProseReason::Code)]));
        Ok(())
    }

    #[test]
    fn indented_lines_after_an_unindented_list_item_belong_to_the_list() -> TestResult {
        // `parseSpans` forces the indent of unindented list items that an indented line follows.
        let text = "// Items:\n// - one\n//\tmore of one\n// - two\n//   more of two\nfunc F() {}\n";
        assert!(!has_code(text)?);
        assert_eq!(segments_of(text)?, ["Items:\n- one\n\tmore of one\n- two\n  more of two"]);
        Ok(())
    }

    #[test]
    fn a_link_definition_has_one_of_seven_schemes() -> TestResult {
        // `parseLink` and `isScheme` in `go/doc/comment/parse.go`.
        let text =
            "// Fn does a thing.\n//\n// [x]: http://example.com\n// [y]: mailto://a@example.com\nfunc Fn() {}\n";
        assert_eq!(not_prose_of(text)?, BTreeMap::from([(3, NotProseReason::Markup), (4, NotProseReason::Markup)]));
        // One line that is no definition makes the whole paragraph text.
        let mixed = "// Fn does a thing.\n//\n// [x]: http://example.com\n// [y]: ssh://example.com\nfunc Fn() {}\n";
        assert!(not_prose_of(mixed)?.is_empty());
        Ok(())
    }

    #[test]
    fn a_list_item_of_link_definitions_is_markup() -> TestResult {
        let text = "// Fn does a thing:\n//\n//   - [x]: http://example.com\n//   - an item\nfunc Fn() {}\n";
        assert_eq!(not_prose_of(text)?, BTreeMap::from([(3, NotProseReason::Markup)]));
        Ok(())
    }

    #[test]
    fn only_spaces_and_tabs_are_an_indent() {
        // `leadingSpace` and `unindent` in `go/doc/comment/parse.go` take spaces and tabs only.
        let mut rows = vec![row(1, "\u{a0}Name does."), row(2, ""), row(3, "\u{a0}Other.")];
        read_go(&mut rows);
        assert_eq!(rows[0].text, "\u{a0}Name does.");
        assert_eq!((rows[0].role, rows[0].start), (Some(Role::Prose), 0));
    }

    #[test]
    fn handles_mixed_leading_whitespace_without_overstripping() {
        let mut rows = vec![row(1, "  Summary."), row(2, ""), row(3, "\tcode()")];
        read_go(&mut rows);
        assert_eq!(rows[0].text, "  Summary.");
        assert_eq!(rows[2].text, "\tcode()");
        assert_eq!(rows[2].role, Some(Role::Code));
    }

    #[test]
    fn spans_follow_go_doc_comment_testdata() {
        // These are inputs of `head.txt`, `code3.txt`, `list3.txt` and `list6.txt` in `go/doc/comment/testdata`.
        assert_eq!(
            spans_of(&[
                "Some text.",
                "",
                "An Old Heading",
                "",
                "Not An Old Heading.",
                "",
                "# A New Heading.",
                "",
                "# Not a heading,",
                "because text follows it.",
                "",
                "Because text precedes it,",
                "# not a heading."
            ]),
            ["Para 0..1", "OldHeading 2..3", "Para 4..5", "Heading 6..7", "Para 8..10", "Para 11..13"]
        );
        assert_eq!(
            spans_of(&["Text.", "", "", "\tA tab-indented", "\tcode block.", "", "", "More text."]),
            ["Para 0..1", "Code 3..5", "Para 7..8"]
        );
        assert_eq!(
            spans_of(&["Text.", "", " 1. Uno", " 1. Dos", "", "More."]),
            ["Para 0..1", "List 2..4", "Para 5..6"]
        );
        assert_eq!(
            spans_of(&["Text.", " - List immediately after.", " - Another.", "", "More text."]),
            ["Para 0..1", "List 1..3", "Para 4..5"]
        );
    }

    #[test]
    fn an_old_heading_is_found_as_go_doc_finds_it() {
        // `oldHeadingTests` in `go/doc/comment/old_test.go`.
        let cases = [
            ("Section", true),
            ("A typical usage", true),
            ("\u{394}\u{39b}\u{39e} is Greek", true),
            ("Foo 42", true),
            ("", false),
            ("section", false),
            ("A typical usage:", false),
            ("This code:", false),
            ("\u{3b4} is Greek", false),
            ("Foo \u{a7}", false),
            ("Fermat's Last Sentence", true),
            ("Fermat's", true),
            ("'sX", false),
            ("Ted 'Too' Bar", false),
            ("Use n+m", false),
            ("Scanning:", false),
            ("N:M", false),
        ];
        for (line, expected) in cases {
            assert_eq!(is_old_heading(line, &["Text.", "", line, "", "Text."], 2), expected, "{line:?}");
        }
    }

    #[test]
    fn names_a_declaration_only_by_its_name() -> TestResult {
        let named = "// Client does a thing.\nfunc Client() {}\n";
        let longer = "// Client does a thing.\nfunc ClientPool() {}\n";
        let prefixed = "// Client does a thing.\nfunc NewClient() {}\n";
        let other = "// Client does a thing.\nfunc \u{03b1}Client() {}\n";
        for (text, expected) in [(named, true), (longer, false), (prefixed, false), (other, false)] {
            assert_eq!(names_of(text)?.contains(&(1, 4)), expected, "{text}");
        }
        Ok(())
    }

    #[test]
    fn the_name_that_opens_a_doc_comment_is_the_name_the_declaration_declares() -> TestResult {
        let cases = [
            ("// ClientPool does a thing.\nfunc Run(ClientPool int) {}\n", false),
            ("// HandlerSet does a thing.\ntype Server struct{ HandlerSet int }\n", false),
            ("// CountBox does a thing.\nvar countBox = CountBox + 1\n", false),
            ("// WidgetBox does a thing.\nfunc (b *Box) WidgetBox() {}\n", true),
            ("// WidgetBox does a thing.\nfunc (b *Box) Other(WidgetBox int) {}\n", false),
            ("// An WidgetBox does a thing.\ntype WidgetBox int\n", true),
            ("// The WidgetBox does a thing.\nvar WidgetBox int\n", true),
            ("// WidgetBox does a thing.\nconst WidgetBox = 1\n", true),
            ("// WidgetBox does a thing.\nfunc Map[K, V any](WidgetBox int) {}\n", false),
            ("// WidgetBox does a thing.\ntype (\n\tWidgetBox int\n)\n", false),
            ("type (\n\t// WidgetBox does a thing.\n\tWidgetBox int\n)\n", true),
            ("const (\n\t// WidgetBox does a thing.\n\tWidgetBox = iota\n)\n", true),
            ("type T struct {\n\t// WidgetBox does a thing.\n\tWidgetBox int\n}\n", true),
            ("type T struct {\n\t// WidgetBox does a thing.\n\tOther, WidgetBox int\n}\n", true),
            ("type T struct {\n\t// WidgetBox does a thing.\n\t*WidgetBox\n}\n", true),
            ("type T interface {\n\t// WidgetBox does a thing.\n\tWidgetBox() int\n}\n", true),
            ("// WidgetBox does a thing.\nvar Other, WidgetBox int\n", true),
            ("func f() {\n\t// WidgetBox does a thing.\n\tvar WidgetBox int\n}\n", true),
            ("func f() {\n\t// WidgetBox does a thing.\n\tWidgetBox()\n}\n", false),
        ];
        for (text, expected) in cases {
            assert_eq!(!names_of(text)?.is_empty(), expected, "{text}");
        }
        Ok(())
    }

    #[test]
    fn a_comment_that_no_declaration_follows_names_nothing() -> TestResult {
        let text = "package a\n\nfunc F() {\n\t// GadgetBox does a thing.\n\tx := GadgetBox\n}\n";
        assert_eq!(names_of(text)?, Vec::<(usize, usize)>::new());
        let separated = "// WidgetBox does a thing.\n\nfunc WidgetBox() {}\n";
        assert_eq!(names_of(separated)?, Vec::<(usize, usize)>::new());
        Ok(())
    }

    #[test]
    fn the_name_may_open_the_text_of_a_block_comment_or_follow_a_directive() -> TestResult {
        let block = "/*\nWidgetBox does a thing.\n*/\nfunc WidgetBox() {}\n";
        assert_eq!(names_of(block)?, [(2, 1)]);
        let directive = "//go:noinline\n// WidgetBox does a thing.\nfunc WidgetBox() {}\n";
        assert_eq!(names_of(directive)?, [(2, 4)]);
        let article = "// A WidgetBox does a thing.\nfunc WidgetBox() {}\n";
        assert_eq!(names_of(article)?, [(1, 6)]);
        Ok(())
    }

    fn output_lines(text: &str) -> TestResult<Vec<usize>> {
        let mut comments = comments_of("a_test.go", text).ok_or("no comments")?;
        mark_example_output(text, &mut comments);
        Ok(comments.iter().filter(|(_, comment)| comment.code).map(|(&number, _)| number).collect())
    }

    #[test]
    fn the_output_comment_of_an_example_is_code_in_any_case() -> TestResult {
        // `outputPrefix` of `go/doc/example.go` is `(?i)^[[:space:]]*(unordered )?output:`.
        for first in ["Output:", "output:", "Unordered output:", "unordered Output:", "OUTPUT: x"] {
            let text = format!("func ExampleF() {{\n\tf()\n\t// {first}\n\t// one\n\t// two\n}}\n");
            assert_eq!(output_lines(&text)?, [3, 4, 5], "{first}");
        }
        Ok(())
    }

    #[test]
    fn only_the_last_comment_of_an_example_body_is_its_output() -> TestResult {
        // `exampleOutput` reads `lastComment`, and it takes the group when its text starts with the prefix.
        let before = "func ExampleF() {\n\t// Output:\n\t// one\n\tf()\n\t// A note.\n}\n";
        assert_eq!(output_lines(before)?, Vec::<usize>::new());
        let note = "func ExampleF() {\n\t// A note.\n\t// Output:\n\t// one\n}\n";
        assert_eq!(output_lines(note)?, Vec::<usize>::new());
        let trailing = "func ExampleF() {\n\tf() // Output: x\n}\n";
        assert_eq!(output_lines(trailing)?, Vec::<usize>::new());
        let separate = "func ExampleF() {\n\t// Output:\n\t// one\n\n\t// two\n}\n";
        assert_eq!(output_lines(separate)?, Vec::<usize>::new());
        Ok(())
    }

    #[test]
    fn a_comment_outside_an_example_function_is_no_output() -> TestResult {
        for header in ["func TestF(t *testing.T)", "func Example_f(x int)", "func (T) ExampleF()", "func Examplef()"] {
            let text = format!("{header} {{\n\t// Output:\n\t// one\n}}\n");
            assert_eq!(output_lines(&text)?, Vec::<usize>::new());
        }
        for header in ["func Example()", "func Example_f()", "func ExampleF_g()", "func ExampleF2()"] {
            let text = format!("{header} {{\n\t// Output:\n\t// one\n}}\n");
            assert_eq!(output_lines(&text)?, [2, 3], "{header}");
        }
        Ok(())
    }

    #[test]
    fn the_preamble_of_a_cgo_import_is_the_comment_of_the_spec_first() -> TestResult {
        // `ParseGo` in `cmd/cgo/ast.go` takes `s.Doc`, and `decl.Doc` only when the spec has none and is alone.
        let cases = [
            ("// decl\nimport (\n\t// spec\n\t\"C\"\n)\n", vec!["decl"]),
            ("// decl\nimport (\n\t\"C\"\n)\n", vec![]),
            ("// decl\nimport (\n\t\"C\"\n\t\"fmt\"\n)\n", vec!["decl"]),
            ("// decl\nimport \"C\"\n", vec![]),
            ("// foo\n/* c */ import \"C\"\n", vec!["foo", "c"]),
            ("// foo\n\nimport \"C\"\n", vec!["foo"]),
        ];
        for (text, expected) in cases {
            let found = comments_of("a.go", text).ok_or("no comments")?;
            let texts: Vec<&str> = found.values().map(|comment| comment.text.as_str()).collect();
            assert_eq!(texts, expected, "{text}");
        }
        Ok(())
    }

    #[test]
    fn cleans_doc_links_and_preserves_prose_links_and_unicode_columns() {
        let line = "See \u{03b1} [Client], [http.Client], [*bufio.Writer], [encoding/json.Marshal], [text], and [Page](https://x).";
        let cols = places_of(line, 0);
        let (cleaned, out_cols) = applied(clean_go, line, &cols);
        assert_eq!(
            cleaned,
            "See \u{03b1} `Client`, `http.Client`, `*bufio.Writer`, `encoding/json.Marshal`, [text], and [Page](https://x)."
        );
        assert_eq!(out_cols, cols);
    }

    #[test]
    fn classifies_lists_code_and_link_definitions() {
        let mut rows = vec![
            row(1, "  Package http does things."),
            row(2, ""),
            row(3, "    - first item"),
            row(4, "      continued here"),
            row(5, "    - second item"),
            row(6, ""),
            row(7, "  Example:"),
            row(8, ""),
            row(9, "  \tx := f()"),
            row(10, ""),
            row(11, "  [text]: https://example.com/a"),
        ];
        read_go(&mut rows);
        assert_eq!(rows[0].text, "Package http does things.");
        assert_eq!(rows[0].role, None);
        assert_eq!(rows[2].role, Some(Role::Prose));
        assert_eq!(rows[2].start, 2);
        assert!(!rows[2].begin);
        assert_eq!(rows[3].role, Some(Role::Prose));
        assert_eq!(rows[3].start, 2);
        assert_eq!(rows[4].role, Some(Role::Prose));
        assert_eq!(rows[4].start, 2);
        assert_eq!(rows[6].role, None);
        assert_eq!(rows[8].role, Some(Role::Code));
        assert_eq!(rows[10].role, Some(Role::Markup));
    }

    const BLOCK_DOC: &str = concat!(
        "/*\nPackage http does things.\n\n# Heading\n\nIt has [Client] and [text] links:\n\n",
        "  - first item is long\n    continued here\n  - second item\n\nFor example:\n\n\tx := f()\n\n",
        "[text]: https://example.com/a\n*/\npackage http\n"
    );

    const LINE_DOC: &str = concat!(
        "// Package http does things.\n//\n// # Heading\n//\n// It has [Client] and [text] links:\n//\n",
        "//   - first item is long\n//     continued here\n//   - second item\n//\n// For example:\n//\n",
        "//\tx := f()\n//\tif x { }\n//\n// [text]: https://example.com/a\npackage http\n"
    );

    const LISTED_PROSE: &str = concat!(
        "Package http does things.\n\n# Heading\n\nIt has `Client` and [text] links:\n\n",
        "- first item is long\n  continued here\n- second item\n\nFor example:"
    );

    #[test]
    fn spans_are_prose_code_and_link_definitions_in_a_block_comment() -> TestResult {
        assert_eq!(segments_of(BLOCK_DOC)?, [LISTED_PROSE]);
        assert_eq!(
            not_prose_of(BLOCK_DOC)?,
            BTreeMap::from([(14, NotProseReason::Code), (16, NotProseReason::Markup)])
        );
        Ok(())
    }

    #[test]
    fn spans_are_prose_code_and_link_definitions() -> TestResult {
        assert_eq!(segments_of(LINE_DOC)?, [LISTED_PROSE]);
        assert_eq!(
            not_prose_of(LINE_DOC)?,
            BTreeMap::from([(13, NotProseReason::Code), (14, NotProseReason::Code), (16, NotProseReason::Markup)])
        );
        Ok(())
    }

    #[test]
    fn the_stars_of_a_block_comment_are_text_and_no_indent() -> TestResult {
        // `CommentGroup.Text` keeps the stars, so after the shared space every line is unindented.
        // Then `more code` is part of the paragraph.
        let text = "/*\n * Fn draws a thing.\n *\n *    more code\n */\nfunc Fn() {}\n";
        assert_eq!(prose_of("a.go", text, &Tags::default())?, ["Fn draws a thing.\n\nmore code"]);
        Ok(())
    }

    #[test]
    fn only_a_comment_before_a_declaration_is_a_doc_comment_in_a_block_comment() -> TestResult {
        for text in [
            "package a\n\n/*\nA note.\n\n\tcode()\n*/\n\nvar x int\n",
            "package a\n\nfunc F() {\n\t/*\n\tA note.\n\n\t\tcode()\n\t*/\n\tg()\n}\n",
        ] {
            assert!(!has_code(text)?, "{text:?}");
        }
        Ok(())
    }

    #[test]
    fn a_declaration_other_than_a_function_takes_a_doc_comment_in_a_block_comment() -> TestResult {
        for declaration in ["type T int", "var V int", "const C = 1", "func F() {}"] {
            let text = format!("/*\nX does a thing.\n\n\tcode()\n*/\n{declaration}\n");
            assert_eq!(prose_of("a.go", &text, &Tags::default())?, ["X does a thing."], "{declaration}");
            assert_eq!(not_prose_of(&text)?, BTreeMap::from([(4, NotProseReason::Code)]), "{declaration}");
        }
        Ok(())
    }

    #[test]
    fn any_indent_makes_code() -> TestResult {
        let text = "// Name does a thing.\n//\n//  x := 1\n//\n// The end.\nfunc Name() {}\n";
        assert_eq!(prose_of("a.go", text, &Tags::default())?, ["Name does a thing.", "The end."]);
        assert_eq!(not_prose_of(text)?, BTreeMap::from([(3, NotProseReason::Code)]));
        Ok(())
    }

    #[test]
    fn a_list_of_numbers_is_prose() -> TestResult {
        let text = "// Name does a thing:\n//\n//  1. The first step.\n//  2. The second step.\nfunc Name() {}\n";
        assert_eq!(
            prose_of("a.go", text, &Tags::default())?,
            ["Name does a thing:\n\n1. The first step.\n2. The second step."]
        );
        Ok(())
    }

    #[test]
    fn only_a_comment_before_a_declaration_is_a_doc_comment() -> TestResult {
        let text = "package a\n\nfunc F() {\n\t// A comment.\n\t//\n\t//     x := f()\n\tg()\n}\n";
        assert_eq!(not_prose_of(text)?, BTreeMap::from([(6, NotProseReason::Aligned)]));
        assert_eq!(segments_of(text)?, ["A comment.\n"]);
        let separated = "package a\n\n// Note.\n//\n//   - item\n\nvar x int\n";
        assert_eq!(prose_of("a.go", separated, &Tags::default())?, ["Note."]);
        let attached = "package a\n\n// Note.\n//\n//   - item\nvar x int\n";
        assert_eq!(prose_of("a.go", attached, &Tags::default())?, ["Note.\n\n- item"]);
        Ok(())
    }

    #[test]
    fn a_declaration_other_than_a_function_takes_a_doc_comment() -> TestResult {
        for declaration in ["type T int", "var V int", "const C = 1", "func F() {}"] {
            let text = format!("// X does a thing.\n//\n//\tcode()\n{declaration}\n");
            assert_eq!(prose_of("a.go", &text, &Tags::default())?, ["X does a thing."], "{declaration}");
            assert_eq!(not_prose_of(&text)?, BTreeMap::from([(3, NotProseReason::Code)]), "{declaration}");
        }
        Ok(())
    }
}
