// SPDX-License-Identifier: MIT
//! This module is a port of the block transform of `markdown.lua`, the Markdown formatter that LDoc uses for
//! `format = 'markdown'`.
//!
//! Upstream is `markdown.lua` by Niklas Frykholm, in the `markdown` rock 0.34 (`lunarmodules/markdown`).
//! The file holds these copyright lines:
//!
//! - "Copyright &copy; 2008 Niklas Frykholm."
//! - "Copyright &copy; 2015 Peter Melnichenko."
//! - "Copyright &copy; 2026 `LunarModules` maintainers."
//!
//! It uses the same license as Lua, the MIT license.
//! The version 0.32 that LDoc bundles as `ldoc/markdown.lua` has the same code, apart from the command line.
//!
//! Tersely changed the code: it keeps only what decides the role of a source row.
//! The port reports, for each row, whether the formatter shows it as code, drops it, or shows it as text.
//! It builds no HTML, and it omits these parts of the file:
//!
//! - `span_transform` and the functions that it calls: `code_spans`, `escape_special_chars`, `images`, `anchors`,
//!   `auto_links`, `amps_and_angles`, `emphasis` and `line_breaks`.
//!   They work on the text inside one block and change no line.
//!   LDoc turns a backtick span into `<code>` before the text reaches the formatter, so `code_spans` sees little.
//!   The shared reader scans the inline code of each row.
//! - `blocks_to_html`, `encode_code`, `unprotect`, the escape table and the command line, which only build or print
//!   HTML.
//!
//! Function names of the original stay in the comments, so that a reader can compare the port with the Lua.
//! The original uses Lua patterns, and the port translates them to regular expressions one by one.
//! Lua works on bytes, so a width here is a width in bytes.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use crate::extract::comments::doc_formats::Role;

/// The first and the last row of the source that a piece of text came from.
type Rows = (usize, usize);

fn union(first: Option<Rows>, second: Option<Rows>) -> Option<Rows> {
    match (first, second) {
        (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.max(b.1))),
        (a, b) => a.or(b),
    }
}

/// The text that the formatter reads, with the rows of the source for each byte.
/// A replacement keeps the rows of the text that it replaces, as the lines of the comment stay apart in the source.
#[derive(Default)]
struct Text {
    text: String,
    rows: Vec<Rows>,
}

impl Text {
    /// Joins `lines` with newlines, which belong to the row before them.
    fn of(lines: &[&str]) -> Self {
        let mut text = Self::default();
        for (row, line) in lines.iter().enumerate() {
            if row > 0 {
                text.push("\n", (row - 1, row - 1));
            }
            text.push(line, (row, row));
        }
        text
    }

    fn push(&mut self, piece: &str, rows: Rows) {
        self.text.push_str(piece);
        self.rows.resize(self.text.len(), rows);
    }

    fn copy(&mut self, from: &Text, range: Range<usize>) {
        self.text.push_str(&from.text[range.clone()]);
        self.rows.extend_from_slice(&from.rows[range]);
    }

    fn span(&self, range: Range<usize>) -> Option<Rows> {
        self.rows[range].iter().copied().fold(None, |sum, rows| union(sum, Some(rows)))
    }
}

/// Returns the lines of `text` with the range of the bytes of each, which has no newline.
fn line_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = 0;
    for (at, byte) in text.bytes().enumerate() {
        if byte == b'\n' {
            ranges.push(start..at);
            start = at + 1;
        }
    }
    ranges.push(start..text.len());
    ranges
}

/// Converts the line endings of `text`, as `cleanup` does with `\r\n` and `\r`.
fn line_endings(text: &Text) -> Text {
    let bytes = text.text.as_bytes();
    let mut out = Text::default();
    let mut start = 0;
    for (at, &byte) in bytes.iter().enumerate() {
        if byte == b'\r' {
            out.copy(text, start..at);
            if bytes.get(at + 1) != Some(&b'\n') {
                out.push("\n", text.rows[at]);
            }
            start = at + 1;
        }
    }
    out.copy(text, start..bytes.len());
    out
}

/// Converts the tabs of `text` to spaces, as `detab` does.
/// The width of the text before a tab counts from the start of the line or from the previous tab, in bytes.
fn detab(text: &Text) -> Text {
    let mut out = Text::default();
    for (index, line) in line_ranges(&text.text).into_iter().enumerate() {
        if index > 0 {
            out.copy(text, line.start - 1..line.start);
        }
        let mut at = line.start;
        while let Some(found) = text.text[at..line.end].find('\t') {
            let tab = at + found;
            out.copy(text, at..tab);
            out.push(&" ".repeat(4 - (tab - at) % 4), text.rows[tab]);
            at = tab + 1;
        }
        out.copy(text, at..line.end);
    }
    out
}

/// Normalizes `text` before the transform, as `cleanup` does.
/// A line of only spaces and tabs becomes empty when a newline comes before and after it, so not the first or the last.
fn cleanup(text: &Text) -> Text {
    let text = detab(&line_endings(text));
    let ranges = line_ranges(&text.text);
    let last = ranges.len() - 1;
    let mut out = Text::default();
    out.push("\n", (0, 0));
    for (index, line) in ranges.into_iter().enumerate() {
        if index > 0 {
            out.copy(&text, line.start - 1..line.start);
        }
        let blank = !line.is_empty() && text.text[line.clone()].bytes().all(|byte| byte == b' ' || byte == b'\t');
        if !(blank && index > 0 && index < last) {
            out.copy(&text, line);
        }
    }
    out.push("\n", (0, 0));
    out
}

/// The block level tags that `PD.tags` protects.
const TAGS: [&str; 22] = [
    "p",
    "div",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "blockquote",
    "pre",
    "table",
    "dl",
    "ol",
    "ul",
    "script",
    "noscript",
    "form",
    "fieldset",
    "iframe",
    "math",
    "ins",
    "del",
];

/// The pattern lists of `protect`, in its order.
/// `.-` is a lazy `.*?` that takes a newline too, and `[^>]-` is a lazy `[^>]*?`.
static PROTECT: LazyLock<[Vec<Regex>; 4]> = LazyLock::new(|| {
    let each = |build: fn(&str) -> String| TAGS.iter().map(|tag| crate::extract::compile_regex(&build(tag))).collect();
    [
        // `block_pattern`: a block that begins and ends in the leftmost column.
        each(|tag| format!(r"(?s)\n<{tag}.*?\n</{tag}>[ \t]*\n")),
        // `line_pattern`: a block that begins and ends with a newline.
        each(|tag| format!(r"(?s)\n<{tag}.*?</{tag}>[ \t]*\n")),
        vec![crate::extract::compile_regex(r"\n<hr[^>]*?>[ \t]*\n")],
        vec![crate::extract::compile_regex(r"(?s)\n<!--.*?-->[ \t]*\n")],
    ]
});

/// An element `<pre>` in a protected block, which the page of LDoc shows as code.
static PRE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"(?s)<pre[\s>].*?</pre>"));

/// A line of `[^%s>]` in the definition patterns: a character that is no space and no `>`.
const URL: &str = r"[^ \t\n\x0b\x0c\r>]+";

/// The four patterns of `strip_link_definitions` after the bracket `%b[]`, in the order that it applies them.
/// The pattern `def_no_title` is `:[ \t]*\n?[ \t]*<?([^%s>]+)>?[ \t]*`.
static DEFINITIONS: LazyLock<[Regex; 4]> = LazyLock::new(|| {
    let no_title = format!(r"\A:[ \t]*\n?[ \t]*<?{URL}>?[ \t]*");
    [
        // `def_title1`
        crate::extract::compile_regex(&format!(r#"{no_title}[ \t]+\n?[ \t]*["'(][^\n]+["')][ \t]*"#)),
        // `def_title2`
        crate::extract::compile_regex(&format!(r#"{no_title}[ \t]*\n[ \t]*["'(][^\n]+["')][ \t]*"#)),
        // `def_title3`
        crate::extract::compile_regex(&format!(r#"{no_title}[ \t]*\n?[ \t]+["'(][^\n]+["')][ \t]*"#)),
        crate::extract::compile_regex(&no_title),
    ]
});

/// The pattern `^ ? ? ?(%d+)%.[ \t]+(.+)` of `classify`.
static NUMERIC_ITEM: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A {0,3}[0-9]+\.[ \t]+(.+)"));

/// The pattern `^ ? ? ?([%*%+%-])[ \t]+(.+)` of `classify`.
static BULLET_ITEM: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A {0,3}[*+\-][ \t]+(.+)"));

/// The type of a line, as `classify` gives it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Indented,
    Ruler(char),
    Blank,
    Header,
    ListItem,
    Blockquote,
    Raw,
    Normal,
}

/// The `info` table of `classify`.
#[derive(Clone)]
struct Info {
    kind: Kind,
    line: String,
    text: String,
    rows: Option<Rows>,
}

impl Info {
    /// A line that replaces the lines that a block transform took, as `{line = text, type = "raw", html = text}` does.
    fn raw(rows: Option<Rows>) -> Self {
        Self { kind: Kind::Raw, line: String::new(), text: String::new(), rows }
    }
}

fn span_of(lines: &[Info]) -> Option<Rows> {
    lines.iter().fold(None, |sum, line| union(sum, line.rows))
}

/// Reports whether `line` is a ruler of `ch`, as `is_ruler_of` does: only spaces and `ch`, and at least three `ch`.
fn is_ruler_of(line: &str, ch: char) -> bool {
    line.chars().all(|c| c == ' ' || c == ch) && line.chars().filter(|&c| c == ch).count() >= 3
}

/// Outdents the text one step, as `outdent` does: it removes up to four spaces after each newline.
fn outdent(text: &str) -> String {
    let outdented: Vec<&str> = text
        .split('\n')
        .map(|line| {
            let spaces = line.bytes().take(4).take_while(|&byte| byte == b' ').count();
            &line[spaces..]
        })
        .collect();
    outdented.join("\n")
}

/// The state of one run of the formatter: the hashes of `HASH` and the rows that it shows as code.
struct Port {
    /// The hash of each protected block, as `PD.blocks` keeps them.
    protected: HashSet<String>,
    identifier: String,
    counter: usize,
    hashes: Vec<(String, String)>,
    code: Vec<bool>,
}

impl Port {
    /// Starts the run, as `init_hash` does: the identifier is the first `HASH<n>` that the text does not hold.
    fn new(text: &str, rows: usize) -> Self {
        let identifier = (0..usize::MAX)
            .map(|counter| format!("HASH{counter}"))
            .find(|id| !text.contains(id.as_str()))
            .unwrap_or_default();
        Self { protected: HashSet::new(), identifier, counter: 0, hashes: Vec::new(), code: vec![false; rows] }
    }

    /// Returns the hash of `block`, as `hash` does: the same text has the same hash.
    fn hash(&mut self, block: &str) -> String {
        if let Some((_, hash)) = self.hashes.iter().find(|(text, _)| text == block) {
            return hash.clone();
        }
        self.counter += 1;
        let hash = format!("{}{}X", self.identifier, self.counter);
        self.hashes.push((block.to_string(), hash.clone()));
        hash
    }

    fn mark_code(&mut self, rows: Rows) {
        for row in rows.0..=rows.1.min(self.code.len().saturating_sub(1)) {
            self.code[row] = true;
        }
    }

    /// Protects the range of `text`, as `protect_range` does: the block becomes its hash between its two newlines.
    /// A `<pre>` element in the block is code.
    fn protect_range(&mut self, text: &Text, range: Range<usize>) -> Text {
        let inner = range.start + 1..range.end - 1;
        let rows = text.span(inner.clone()).unwrap_or((0, 0));
        for found in PRE.find_iter(&text.text[inner.clone()]) {
            let first = text.rows[inner.start + found.start()];
            let last = text.rows[inner.start + found.end() - 1];
            self.mark_code((first.0, last.1));
        }
        let hash = self.hash(&text.text[range.clone()]);
        self.protected.insert(hash.clone());
        let mut out = Text::default();
        out.copy(text, 0..range.start + 1);
        out.push(&hash, rows);
        out.copy(text, range.end - 1..text.text.len());
        out
    }

    /// Protects every part of the text that matches any of the patterns, as `protect_matches` does.
    /// The first match in the text goes first, and of two at one place the first pattern does.
    fn protect_matches(&mut self, mut text: Text, patterns: &[Regex]) -> Text {
        loop {
            let mut found: Option<Range<usize>> = None;
            for pattern in patterns {
                if let Some(next) = pattern.find(&text.text)
                    && found.as_ref().is_none_or(|best| next.start() < best.start)
                {
                    found = Some(next.range());
                }
            }
            let Some(range) = found else {
                return text;
            };
            text = self.protect_range(&text, range);
        }
    }

    /// Protects the block level tags, as `protect` does.
    fn protect(&mut self, mut text: Text) -> Text {
        for patterns in PROTECT.iter() {
            text = self.protect_matches(text, patterns);
        }
        text
    }

    /// Identifies the block level formatting of the line, as `classify` does.
    fn classify(&self, line: &str, rows: Option<Rows>) -> Info {
        let mut info = Info { kind: Kind::Normal, line: line.to_string(), text: line.to_string(), rows };
        if line.starts_with("    ") {
            info.kind = Kind::Indented;
        } else if let Some(ch) = ['*', '-', '_', '='].into_iter().find(|&ch| is_ruler_of(line, ch)) {
            info.kind = Kind::Ruler(ch);
        } else if line.is_empty() {
            info.kind = Kind::Blank;
        } else if line.starts_with('#') {
            // `^(#+)[ \t]*(.-)[ \t]*#*[ \t]*$` matches every line that starts with `#`.
            info.kind = Kind::Header;
        } else if let Some(found) = NUMERIC_ITEM.captures(line).or_else(|| BULLET_ITEM.captures(line)) {
            info.kind = Kind::ListItem;
            info.text = found.get(1).map_or("", |text| text.as_str()).to_string();
        } else if let Some(quoted) = line.strip_prefix('>') {
            // `^>[ \t]?(.*)`
            info.kind = Kind::Blockquote;
            info.text = quoted.strip_prefix([' ', '\t']).unwrap_or(quoted).to_string();
        } else if self.protected.contains(line) {
            info.kind = Kind::Raw;
        }
        info
    }

    /// Finds the headers that a normal line and a ruler of `-` or `=` make, as `headers` does.
    fn headers(array: &mut Vec<Info>) {
        let mut at = 0;
        while at + 1 < array.len() {
            if array[at].kind == Kind::Normal && matches!(array[at + 1].kind, Kind::Ruler('-' | '=')) {
                array.remove(at + 1);
                array[at].kind = Kind::Header;
            }
            at += 1;
        }
    }

    /// Processes the lines of one list item, as `process_list_item` does.
    /// A list with a blank line in it is a block list, and the whole block transform reads its items.
    fn process_list_item(&mut self, lines: &[Info], block: bool) {
        let end = lines.iter().rposition(|line| line.kind != Kind::Blank).map_or(1, |last| last + 1);
        let mut pieces: Vec<(String, Option<Rows>)> = vec![(lines[0].text.clone(), lines[0].rows)];
        for line in &lines[1..end] {
            pieces.extend(outdent(&line.line).split('\n').map(|piece| (piece.to_string(), line.rows)));
        }
        let mut item: Vec<Info> = pieces.iter().map(|(text, rows)| self.classify(text, *rows)).collect();
        if block {
            self.block_transform(item, true);
        } else {
            self.lists(&mut item, true);
        }
    }

    /// Processes the items of one list, as `process_list` does.
    fn process_list(&mut self, list: &[Info]) {
        let block = list.iter().any(|line| line.kind == Kind::Blank);
        // `split_list_items`
        let mut items: Vec<&[Info]> = Vec::new();
        let mut from = 0;
        for (at, line) in list.iter().enumerate().skip(1) {
            if line.kind == Kind::ListItem {
                items.push(&list[from..at]);
                from = at;
            }
        }
        items.push(&list[from..]);
        for item in items {
            self.process_list_item(item, block);
        }
    }

    /// Finds the range of the lines of the first list, as `find_list` does.
    /// A list starts with a list item, or with a blank line and a list item, and a sublist can start anywhere.
    /// It ends before a blank line that a line other than an item, an indented line or a blank line follows.
    fn find_list(array: &[Info], sublist: bool) -> Option<(usize, usize)> {
        let start = if array.first().is_some_and(|line| line.kind == Kind::ListItem) {
            0
        } else if sublist {
            array.iter().position(|line| line.kind == Kind::ListItem)?
        } else {
            array.windows(2).position(|pair| pair[0].kind == Kind::Blank && pair[1].kind == Kind::ListItem)? + 1
        };
        let mut stop = array.len() - 1;
        for at in start..array.len() - 1 {
            if array[at].kind == Kind::Blank
                && !matches!(array[at + 1].kind, Kind::ListItem | Kind::Indented | Kind::Blank)
            {
                stop = at - 1;
                break;
            }
        }
        while stop > start && array[stop].kind == Kind::Blank {
            stop -= 1;
        }
        Some((start, stop))
    }

    /// Finds the list blocks and takes them, as `lists` does.
    fn lists(&mut self, array: &mut Vec<Info>, sublist: bool) {
        while let Some((start, stop)) = Self::find_list(array, sublist) {
            let list = array[start..=stop].to_vec();
            self.process_list(&list);
            array.splice(start..=stop, [Info::raw(span_of(&list))]);
        }
        // Convert any remaining list items to normal.
        for line in array.iter_mut().filter(|line| line.kind == Kind::ListItem) {
            line.kind = Kind::Normal;
        }
    }

    /// Finds the blockquotes and takes them, as `blockquotes` does.
    fn blockquotes(&mut self, array: &mut Vec<Info>) {
        while let Some(start) = array.iter().position(|line| line.kind == Kind::Blockquote) {
            let mut stop = array.len() - 1;
            for at in start + 1..array.len() {
                match array[at].kind {
                    Kind::Blank | Kind::Blockquote => {}
                    Kind::Normal => {
                        if array[at - 1].kind == Kind::Blank {
                            stop = at - 1;
                            break;
                        }
                    }
                    _ => {
                        stop = at - 1;
                        break;
                    }
                }
            }
            while array[stop].kind == Kind::Blank {
                stop -= 1;
            }
            let quote = array[start..=stop].to_vec();
            // `process_blockquote` runs the transform on the text of the quoted lines.
            let inner: Vec<Info> = quote.iter().map(|line| self.classify(&line.text, line.rows)).collect();
            self.block_transform(inner, false);
            array.splice(start..=stop, [Info::raw(span_of(&quote))]);
        }
    }

    /// Finds the code blocks and takes them, as `codeblocks` does.
    /// A block spans indented lines and blank lines, and it ends with its last indented line.
    fn codeblocks(&mut self, array: &mut Vec<Info>) {
        while let Some(start) = array.iter().position(|line| line.kind == Kind::Indented) {
            let mut stop = array
                .iter()
                .enumerate()
                .skip(start + 1)
                .find(|(_, line)| !matches!(line.kind, Kind::Indented | Kind::Blank))
                .map_or(array.len() - 1, |(at, _)| at - 1);
            while array[stop].kind == Kind::Blank {
                stop -= 1;
            }
            let block = array[start..=stop].to_vec();
            for line in block.iter().filter(|line| line.kind == Kind::Indented) {
                if let Some(rows) = line.rows {
                    self.mark_code(rows);
                }
            }
            array.splice(start..=stop, [Info::raw(span_of(&block))]);
        }
    }

    /// Performs all the block level transforms, as `block_transform` does.
    fn block_transform(&mut self, mut lines: Vec<Info>, sublist: bool) {
        Self::headers(&mut lines);
        self.lists(&mut lines, sublist);
        self.codeblocks(&mut lines);
        self.blockquotes(&mut lines);
    }
}

/// Matches a link definition at `at`, which is a newline, as one pattern of `strip_link_definitions` does.
/// The pattern starts with `\n ? ? ?(%b[])`: a newline, up to three spaces and a balanced pair of brackets.
fn definition_end(text: &str, at: usize, pattern: &Regex) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut open = at + 1;
    while open < at + 4 && bytes.get(open) == Some(&b' ') {
        open += 1;
    }
    if bytes.get(open) != Some(&b'[') {
        return None;
    }
    let mut depth = 0usize;
    let mut close = None;
    for (offset, &byte) in bytes[open..].iter().enumerate() {
        match byte {
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(open + offset + 1);
                    break;
                }
            }
            _ => {}
        }
    }
    let close = close?;
    pattern.find(&text[close..]).map(|found| close + found.end())
}

/// Strips the link definitions from the text, as `strip_link_definitions` does.
/// A definition can start in the middle of a paragraph, because the pattern asks for no blank line before it.
fn strip_link_definitions(mut text: Text) -> Text {
    for pattern in DEFINITIONS.iter() {
        let mut out = Text::default();
        let mut at = 0;
        let mut kept = 0;
        while at < text.text.len() {
            if text.text.as_bytes()[at] == b'\n'
                && let Some(end) = definition_end(&text.text, at, pattern)
            {
                out.copy(&text, kept..at);
                at = end;
                kept = end;
            } else {
                at += 1;
            }
        }
        out.copy(&text, kept..text.text.len());
        text = out;
    }
    text
}

/// Returns the role that `markdown.lua` gives each of `lines`, which are the lines of one text for the formatter.
/// A row is code when the formatter shows it as an indented block or as a `<pre>` element.
/// A row is markup when the formatter drops it: a link definition.
/// Every other row is text.
pub(crate) fn roles(lines: &[&str]) -> Vec<Option<Role>> {
    let source = Text::of(lines);
    // `markdown`: `init_hash`, `cleanup`, `protect`, `strip_link_definitions` and `block_transform`.
    let mut port = Port::new(&source.text, lines.len());
    let text = cleanup(&source);
    let text = port.protect(text);
    let text = strip_link_definitions(text);
    let mut shown = vec![false; lines.len()];
    // A newline stays after a row that the stripping took, so only the other bytes show a row.
    for (&(first, last), byte) in text.rows.iter().zip(text.text.bytes()) {
        if byte != b'\n' {
            shown[first..=last].fill(true);
        }
    }
    let array: Vec<Info> = line_ranges(&text.text)
        .into_iter()
        .map(|range| port.classify(&text.text[range.clone()], text.span(range)))
        .collect();
    port.block_transform(array, false);
    lines
        .iter()
        .enumerate()
        .map(|(row, line)| {
            if port.code[row] {
                Some(Role::Code)
            } else if !shown[row] && !line.trim().is_empty() {
                Some(Role::Markup)
            } else {
                None
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: Option<Role> = Some(Role::Code);
    const MARKUP: Option<Role> = Some(Role::Markup);

    fn port() -> Port {
        Port::new("", 0)
    }

    fn kind(line: &str) -> Kind {
        port().classify(line, None).kind
    }

    #[test]
    fn a_line_has_the_type_that_classify_gives_it() {
        assert!(kind("    x") == Kind::Indented);
        assert!(kind(" - - -") == Kind::Ruler('-'));
        assert!(kind(" - - - x") == Kind::ListItem);
        assert!(kind("- - -") == Kind::Ruler('-'));
        assert!(kind("***") == Kind::Ruler('*'));
        assert!(kind("* * *") == Kind::Ruler('*'));
        assert!(kind("--") == Kind::Normal);
        assert!(kind("") == Kind::Blank);
        assert!(kind("#x") == Kind::Header);
        assert!(kind(" # x") == Kind::Normal);
        assert!(kind("1. x") == Kind::ListItem);
        assert!(kind("   12.\tx") == Kind::ListItem);
        assert!(kind("1.x") == Kind::Normal);
        assert!(kind("1. ") == Kind::Normal);
        assert!(kind("1.  ") == Kind::ListItem);
        assert!(kind("-x") == Kind::Normal);
        assert!(kind("+ x") == Kind::ListItem);
        assert!(kind("-\u{a0}x") == Kind::Normal);
        assert!(kind(">x") == Kind::Blockquote);
        assert!(kind(" >x") == Kind::Normal);
        assert!(kind("=== x") == Kind::Normal);
        assert!(kind("===") == Kind::Ruler('='));
    }

    #[test]
    fn the_text_of_an_item_and_of_a_quote_loses_its_marker() {
        let item = port().classify("  - a b", None);
        assert_eq!(item.text, "a b");
        let numbered = port().classify("1.  x", None);
        assert_eq!(numbered.text, "x");
        let quote = port().classify(">\t x", None);
        assert_eq!(quote.text, " x");
        let quote = port().classify(">x", None);
        assert_eq!(quote.text, "x");
    }

    #[test]
    fn outdent_removes_one_to_four_spaces_of_each_line() {
        assert_eq!(outdent("     a"), " a");
        assert_eq!(outdent("  a"), "a");
        assert_eq!(outdent("a"), "a");
        assert_eq!(outdent("  a\n    b\n c"), "a\nb\nc");
    }

    #[test]
    fn detab_counts_bytes_from_the_line_start_or_the_previous_tab() {
        let detabbed = |line: &str| detab(&Text::of(&[line])).text;
        assert_eq!(detabbed("\tx"), "    x");
        assert_eq!(detabbed("a\tx"), "a   x");
        assert_eq!(detabbed("abcd\tx"), "abcd    x");
        assert_eq!(detabbed("ab\tcd\te"), "ab  cd  e");
        // The width counts bytes, so a letter of two bytes counts twice.
        assert_eq!(detabbed("\u{e9}\tx"), "\u{e9}  x");
    }

    #[test]
    fn cleanup_empties_a_blank_line_between_two_newlines_only() {
        let cleaned = |lines: &[&str]| cleanup(&Text::of(lines)).text;
        assert_eq!(cleaned(&["a", " \t", "b"]), "\na\n\nb\n");
        assert_eq!(cleaned(&[" ", "a", " "]), "\n \na\n \n");
        assert_eq!(cleaned(&["a\r", "b"]), "\na\nb\n");
    }

    #[test]
    fn the_hash_identifier_is_not_in_the_text() {
        assert_eq!(Port::new("HASH0 HASH1", 0).identifier, "HASH2");
        assert_eq!(Port::new("x", 0).identifier, "HASH0");
    }

    fn protected(lines: &[&str]) -> Vec<String> {
        let mut port = Port::new("", lines.len());
        let text = port.protect(cleanup(&Text::of(lines)));
        line_ranges(&text.text).into_iter().map(|range| text.text[range].to_string()).collect()
    }

    #[test]
    fn protect_takes_a_block_tag_that_starts_a_line() {
        // A block that ends in the leftmost column takes the nested tags.
        let lines = protected(&["a", "<div>", "  <div>", "  </div>", "</div>", "b"]);
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[0], "");
        assert_eq!(lines[1], "a");
        assert!(lines[2].starts_with("HASH0"));
        assert_eq!(lines[3], "b");
        // The same text gets the same hash.
        let lines = protected(&["<hr>", "x", "<hr>"]);
        assert_eq!(lines[1], lines[3]);
        // `<p` also starts `<pre`, so a later `</p>` ends the block.
        let lines = protected(&["<pre>", "x", "</pre>", "y", "</p>", "z"]);
        assert_eq!(lines.len(), 4);
        // The port takes neither a tag in the middle of a line nor a tag with no end.
        assert_eq!(protected(&["a <div>", "x", "</div>"]), ["", "a <div>", "x", "</div>", ""]);
        assert_eq!(protected(&["<div>", "x"]), ["", "<div>", "x", ""]);
        // The port takes a comment and a rule that have spaces after them.
        assert_eq!(protected(&["<!-- a", "b -->  ", "c"]).len(), 4);
        assert_eq!(protected(&["<hr/>", "c"]).len(), 4);
    }

    #[test]
    fn link_definitions_are_stripped_even_after_a_paragraph() {
        let stripped = |lines: &[&str]| strip_link_definitions(cleanup(&Text::of(lines))).text;
        assert_eq!(stripped(&["a", "[x]: http://u", "b"]), "\na\nb\n");
        assert_eq!(stripped(&["a", " [x]: <http://u> \"title\"", "b"]), "\na\nb\n");
        assert_eq!(stripped(&["[x]:", " http://u", "b"]), "\nb\n");
        assert_eq!(stripped(&["[x]: http://u", "'t'", "b"]), "\nb\n");
        // The text after the address stays and joins the line before.
        assert_eq!(stripped(&["a", "[x]: u more", "b"]), "\namore\nb\n");
        // The brackets balance.
        assert_eq!(stripped(&["a", "[x [y]]: u", "b"]), "\na\nb\n");
        assert_eq!(stripped(&["a", "[x [y]: u", "b"]), "\na\n[x [y]: u\nb\n");
        // Four spaces make code, and a line without `:` is no definition.
        assert_eq!(stripped(&["a", "    [x]: u", "b"]), "\na\n    [x]: u\nb\n");
        assert_eq!(stripped(&["a", "[x] u", "b"]), "\na\n[x] u\nb\n");
    }

    fn roles_of(lines: &[&str]) -> Vec<Option<Role>> {
        roles(lines)
    }

    #[test]
    fn an_indented_line_is_code_even_right_after_text() {
        assert_eq!(roles_of(&["Text", "    more"]), [None, CODE]);
        assert_eq!(
            roles_of(&["Text", "", "    more", "", "    again", "", "end"]),
            [None, None, CODE, None, CODE, None, None]
        );
    }

    #[test]
    fn a_fence_of_backticks_is_text() {
        assert_eq!(roles_of(&["```lua", "x = 1", "```"]), [None, None, None]);
        assert_eq!(roles_of(&["```lua", "    x = 1", "```"]), [None, CODE, None]);
    }

    #[test]
    fn a_list_item_holds_the_lines_below_it() {
        // The indented line continues the item, so it is no code in a tight list.
        assert_eq!(roles_of(&["", "- a", "     b", "", "end"]), [None, None, None, None, None]);
        // After a blank line in the list, the item is a block, and a deeper indent is code.
        assert_eq!(roles_of(&["- a", "", "          b", "- c"]), [None, None, CODE, None]);
        // After `- - - x`, the next line is part of the item, and after the ruler `- - -` it is code.
        assert_eq!(roles_of(&[" - - - x", "     code?"]), [None, None]);
        assert_eq!(roles_of(&[" - - -", "     code?"]), [None, CODE]);
    }

    #[test]
    fn a_blockquote_holds_a_code_block() {
        assert_eq!(roles_of(&[">     code", "> text"]), [CODE, None]);
        // A space before `>` makes the line text.
        assert_eq!(roles_of(&[" >     code"]), [None]);
    }

    #[test]
    fn a_pre_block_is_code() {
        assert_eq!(
            roles_of(&["a", "", "<pre>", "x = 1", "</pre>", "", "b"]),
            [None, None, CODE, CODE, CODE, None, None]
        );
    }

    #[test]
    fn a_link_definition_is_markup() {
        assert_eq!(roles_of(&["a", "[x]: http://u", "b"]), [None, MARKUP, None]);
        assert_eq!(roles_of(&["a", "[x]: u more"]), [None, None]);
    }

    #[test]
    fn a_blank_first_or_last_line_stays_a_line_of_text() {
        // `cleanup` empties a blank line only between two newlines, so a last line of four spaces is code.
        assert_eq!(roles_of(&["b", "    "]), [None, CODE]);
        assert_eq!(roles_of(&["b", "", "    "]), [None, None, CODE]);
        assert_eq!(roles_of(&["b", "    ", "c"]), [None, None, None]);
    }
}
