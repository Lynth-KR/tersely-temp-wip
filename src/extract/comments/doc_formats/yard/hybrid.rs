// SPDX-License-Identifier: MIT
//! This module ports the block parse of `HybridMarkdown`, the default markup of YARD 0.9.46.
//!
//! The port follows `lib/yard/templates/helpers/markup/hybrid_markdown.rb`.
//! `MARKUP_PROVIDERS` in `markup_helper.rb` lists this formatter first for `rdoc` and for `markdown`.
//! The port builds no HTML: it records which lines of the text are code, a heading, a label, or syntax.
//! It follows the loop of `parse_blocks` and its state, and each rule names the method behind it.
//! The inline constructs (`format_inline` and the methods below it) change no role of a line, so the port skips them.

use std::sync::LazyLock;

use regex::Regex;

use super::rdoc::Mark;

/// Matches `\s` of Ruby, which is ASCII only.
const SP: &str = r"[ \t\r\n\x0B\x0C]";

const TAB_WIDTH: usize = 4;

/// `HTML_BLOCK_TAGS` in `hybrid_markdown.rb`.
const HTML_BLOCK_TAGS: &str = "address|article|aside|base|basefont|blockquote|body|caption|center|col|colgroup|dd|\
details|dialog|dir|div|dl|dt|fieldset|figcaption|figure|footer|form|frame|frameset|h1|h2|h3|h4|h5|h6|head|header|hr|\
html|iframe|legend|li|link|main|menu|menuitem|nav|noframes|ol|optgroup|option|p|param|search|section|summary|table|\
tbody|td|tfoot|th|thead|title|tr|track|ul";

/// Builds a regex for a line without its newline.
/// The regexes of the original match a line with `^` and `$`.
fn line_re(pattern: &str) -> Regex {
    crate::extract::compile_regex(&format!(r"\A(?:{pattern})\z"))
}

// `RDOC_HEADING_RE`.
static RDOC_HEADING_RE: LazyLock<Regex> = LazyLock::new(|| line_re(&format!(r"{SP}*(=+)[ \t]+(.+?){SP}*")));
// `SETEXT_HEADING_RE`.
static SETEXT_RE: LazyLock<Regex> = LazyLock::new(|| line_re(&format!(r"{SP}{{0,3}}(=+|-+){SP}*")));
// `FENCE_RE`.
static FENCE_RE: LazyLock<Regex> = LazyLock::new(|| line_re(&format!(r"({SP}{{0,3}})(`{{3,}}|~{{3,}})([^\n]*)")));
// `THEMATIC_BREAK_RE`.
static THEMATIC_RE: LazyLock<Regex> =
    LazyLock::new(|| line_re(&format!(r"{SP}{{0,3}}(?:(?:-{SP}*){{3,}}|(?:\*{SP}*){{3,}}|(?:_{SP}*){{3,}}){SP}*")));
// `TABLE_SEPARATOR_RE`.
static TABLE_SEPARATOR_RE: LazyLock<Regex> =
    LazyLock::new(|| line_re(&format!(r"{SP}*\|?(?:{SP}*:?-+:?{SP}*\|)+(?:{SP}*:?-+:?{SP}*)\|?{SP}*")));
// `LABEL_LIST_COLON_RE`.
static LABEL_RE: LazyLock<Regex> =
    LazyLock::new(|| line_re(&format!(r"{SP}*([^ \t\r\n\x0B\x0C:][^:]*)::(?:[ \t]+(.*))?{SP}*")));
// `parse_setext_heading` tests `/^\s{0,3}>/`, which counts characters and not columns.
static QUOTE_START_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(&format!(r"\A{SP}{{0,3}}>")));
// `yard_indented_code_start?` reads the language line `!!!lang` of a block of code.
static YARD_CODE_LANG_RE: LazyLock<Regex> = LazyLock::new(|| line_re(r"!!!([A-Za-z0-9_.+-]+)[ \t]*"));
// The types of an HTML block in `html_block_type`.
static HTML_OPEN_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(&format!(r"\A{SP}{{0,3}}<")));
static HTML_1_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::extract::compile_regex(&format!(r"(?i)\A{SP}{{0,3}}<(?:script|pre|style|textarea)(?:{SP}|>|\z)"))
});
static HTML_2_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(&format!(r"\A{SP}{{0,3}}<!--")));
static HTML_3_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(&format!(r"\A{SP}{{0,3}}<\?")));
static HTML_4_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(&format!(r"\A{SP}{{0,3}}<![A-Z]")));
static HTML_5_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(&format!(r"\A{SP}{{0,3}}<!\[CDATA\[")));
static HTML_6_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::extract::compile_regex(&format!(r"(?i)\A{SP}{{0,3}}</?(?:{HTML_BLOCK_TAGS})(?:{SP}|/?>|\z)"))
});
static HTML_7_RE: LazyLock<Regex> = LazyLock::new(|| {
    let attr =
        format!(r#"{SP}+[A-Za-z_:][A-Za-z0-9_:.-]*(?:{SP}*={SP}*(?:"[^"]*"|'[^']*'|[^ \t\r\n\x0B\x0C"'=<>`]+))?"#);
    crate::extract::compile_regex(&format!(
        r"\A{SP}{{0,3}}(?:<[A-Za-z][A-Za-z0-9-]*(?:{attr})*{SP}*/?>|</[A-Za-z][A-Za-z0-9-]*{SP}*>){SP}*\z"
    ))
});
static HTML_END_1_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(&format!(r"(?i)</(?:script|pre|style|textarea){SP}*>")));
// `reference_definition_continuation?`.
static REF_CONT_1_RE: LazyLock<Regex> = LazyLock::new(|| line_re(r"(?: {1,3}|\t)(.*)"));
static REF_CONT_2_RE: LazyLock<Regex> = LazyLock::new(|| line_re(&format!(r"<[^>\n]*>{SP}*")));
static REF_CONT_3_RE: LazyLock<Regex> = LazyLock::new(|| line_re(&format!(r#"(?:"[^"]*"|'[^']*'|\([^)]*\)){SP}*"#)));

/// Matches `\s` of Ruby.
fn is_space(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\r' | '\n' | '\x0B' | '\x0C')
}

/// Removes the newline that ends a line, as `chomp` does.
fn chomp(line: &str) -> &str {
    line.strip_suffix('\n').unwrap_or(line)
}

/// Follows `blank_line?`, which tests `line.strip.empty?`.
fn blank(line: &str) -> bool {
    line.chars().all(|ch| is_space(ch) || ch == '\0')
}

/// Follows `scan_leading_columns`, and returns the width of the leading spaces and tabs and the byte where they end.
fn scan_leading_columns(text: &str) -> (usize, usize) {
    let mut column = 0;
    let mut index = 0;
    for ch in text.chars() {
        match ch {
            ' ' => column += 1,
            '\t' => column += TAB_WIDTH - (column % TAB_WIDTH),
            _ => break,
        }
        index += 1;
    }
    (column, index)
}

/// `leading_columns`.
fn leading_columns(line: &str) -> usize {
    scan_leading_columns(line).0
}

/// `indented_to?`.
fn indented_to(line: &str, indent: usize) -> bool {
    leading_columns(line) >= indent
}

/// Follows `scan_padding_columns`, and returns the width of the spaces and tabs from `index`.
/// It returns the byte where they end too.
fn scan_padding_columns(text: &str, mut index: usize, start_column: usize) -> (usize, usize) {
    let mut column = start_column;
    let mut padding = 0;
    for ch in text[index..].chars() {
        match ch {
            ' ' => {
                column += 1;
                padding += 1;
            }
            '\t' => {
                let advance = TAB_WIDTH - (column % TAB_WIDTH);
                column += advance;
                padding += advance;
            }
            _ => break,
        }
        index += 1;
    }
    (padding, index)
}

/// Follows `consume_columns`, which removes `columns` of leading whitespace.
/// With `normalize` it turns the rest of the whitespace into spaces.
fn consume_columns(text: &str, columns: usize, start_column: usize, normalize: bool) -> String {
    let mut index = 0;
    let mut column = start_column;
    let mut remaining = columns;
    let mut prefix_width = 0;
    let bytes: Vec<char> = text.chars().collect();
    while index < bytes.len() && remaining > 0 {
        match bytes[index] {
            ' ' => {
                column += 1;
                remaining -= 1;
                index += 1;
            }
            '\t' => {
                let advance = TAB_WIDTH - (column % TAB_WIDTH);
                if advance <= remaining {
                    remaining -= advance;
                } else {
                    if normalize {
                        prefix_width += advance - remaining;
                    }
                    remaining = 0;
                }
                column += advance;
                index += 1;
            }
            _ => break,
        }
    }
    if normalize {
        while index < bytes.len() {
            match bytes[index] {
                ' ' => {
                    prefix_width += 1;
                    column += 1;
                }
                '\t' => {
                    let advance = TAB_WIDTH - (column % TAB_WIDTH);
                    prefix_width += advance;
                    column += advance;
                }
                _ => break,
            }
            index += 1;
        }
        let rest: String = bytes[index..].iter().collect();
        format!("{}{rest}", " ".repeat(prefix_width))
    } else {
        bytes[index..].iter().collect()
    }
}

/// `thematic_break?`.
fn thematic_break(line: &str) -> bool {
    THEMATIC_RE.is_match(chomp(line))
}

/// `setext_underline_line?`.
fn setext_underline(line: &str) -> bool {
    SETEXT_RE.is_match(chomp(line))
}

/// This struct is the marker of a list item, as `parse_list_marker` reads it.
struct Marker {
    ordered: bool,
    bullet: char,
    delimiter: char,
    start: u64,
    indent: usize,
    length: usize,
    padding: usize,
    content: String,
}

/// `parse_list_marker`.
fn parse_list_marker(line: &str) -> Option<Marker> {
    let source = chomp(line);
    let (indent, index) = scan_leading_columns(source);
    if indent > 3 || index >= source.len() {
        return None;
    }
    let rest = &source[index..];
    let first = rest.chars().next()?;
    let mut marker = Marker {
        ordered: false,
        bullet: first,
        delimiter: '.',
        start: 1,
        indent,
        length: 1,
        padding: 0,
        content: String::new(),
    };
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count().min(9);
    let delimiter = rest[digits..].chars().next();
    let marker_end = if matches!(first, '*' | '+' | '-') {
        index + 1
    } else if digits > 0 && matches!(delimiter, Some('.' | ')')) {
        marker.ordered = true;
        marker.delimiter = delimiter?;
        marker.start = rest[..digits].parse().ok()?;
        marker.length = digits + 1;
        index + digits + 1
    } else if rest.len() >= 2 && first.is_ascii_alphabetic() && rest[1..].starts_with('.') && rest.chars().count() >= 2
    {
        marker.ordered = true;
        marker.length = 2;
        index + 2
    } else {
        return None;
    };
    let (padding, end) = scan_padding_columns(source, marker_end, indent + marker.length);
    marker.padding = padding;
    marker.content = source[end..].to_string();
    if padding == 0 && !marker.content.is_empty() {
        return None;
    }
    Some(marker)
}

/// `list_item_padding`.
fn list_item_padding(marker: &Marker) -> usize {
    if (1..=4).contains(&marker.padding) { marker.padding } else { 1 }
}

/// `same_list_type?`.
fn same_list_type(base: &Marker, other: &Marker) -> bool {
    if !base.ordered && !other.ordered {
        return base.bullet == other.bullet;
    }
    base.ordered && other.ordered && base.delimiter == other.delimiter
}

/// This enum is an ATX or `RDoc` heading that `parse_heading` read.
enum Heading {
    Atx,
    /// The heading is `= Title`, and the text is the title.
    Rdoc(String),
}

/// Follows `parse_atx_heading`, where a heading has one to six `#` signs.
/// A blank or the end of the line follows them, and the indent of the line is three at most.
fn is_atx_heading(line: &str) -> bool {
    let line = chomp(line);
    let mut skipped = 0;
    let stripped = {
        let mut rest = line;
        while skipped < 3 {
            match rest.chars().next() {
                Some(ch) if is_space(ch) => {
                    rest = &rest[ch.len_utf8()..];
                    skipped += 1;
                }
                _ => break,
            }
        }
        rest
    };
    let run = stripped.bytes().take_while(|&byte| byte == b'#').count();
    (1..=6).contains(&run) && stripped[run..].chars().next().is_none_or(|ch| ch == ' ' || ch == '\t')
}

/// `parse_heading`.
fn parse_heading(line: &str) -> Option<Heading> {
    if is_atx_heading(line) {
        return Some(Heading::Atx);
    }
    let caps = RDOC_HEADING_RE.captures(chomp(line))?;
    let text = caps.get(2)?.as_str().trim_matches(is_space);
    if !text.is_empty() && text.chars().all(|ch| ch == '=' || ch == '-') {
        return None;
    }
    Some(Heading::Rdoc(text.to_string()))
}

/// This struct is the opener of a fence, as `parse_fence_opener` reads it.
struct Fence {
    ch: char,
    length: usize,
}

/// `parse_fence_opener`.
fn parse_fence_opener(line: &str) -> Option<Fence> {
    let caps = FENCE_RE.captures(chomp(line))?;
    let fence = caps.get(2)?.as_str();
    let info = caps.get(3).map_or("", |m| m.as_str()).trim_matches(is_space);
    if fence.starts_with('`') && info.contains('`') {
        return None;
    }
    Some(Fence { ch: fence.chars().next()?, length: fence.len() })
}

/// `fence_closer?`.
fn fence_closer(line: &str, fence: &Fence) -> bool {
    let mut stripped = line;
    for _ in 0..3 {
        match stripped.chars().next() {
            Some(ch) if is_space(ch) => stripped = &stripped[ch.len_utf8()..],
            _ => break,
        }
    }
    if !stripped.starts_with(fence.ch) {
        return false;
    }
    let run = stripped.chars().take_while(|&ch| ch == fence.ch).count();
    run >= fence.length && blank(&stripped[run * fence.ch.len_utf8()..])
}

/// `table_row?`.
fn table_row(line: &str) -> bool {
    let stripped = line.trim_matches(is_space);
    stripped.contains('|') && !stripped.chars().all(|ch| matches!(ch, '|' | ':' | '-') || is_space(ch))
}

/// `labeled_list_start?` for a line, and the body that follows the label.
fn labeled_list_line(line: &str) -> Option<(String, String)> {
    let caps = LABEL_RE.captures(chomp(line))?;
    Some((caps.get(1)?.as_str().to_string(), caps.get(2).map_or_else(String::new, |m| m.as_str().to_string())))
}

/// Follows `split_blockquote_prefix`, and returns the prefix with the marker and the rest of the line with its newline.
fn split_blockquote_prefix(line: &str) -> Option<(String, String)> {
    let (indent, index) = scan_leading_columns(line);
    if indent > 3 || !line[index..].starts_with('>') {
        return None;
    }
    let mut prefix = line[..=index].to_string();
    let mut rest = line[index + 1..].to_string();
    if rest.starts_with([' ', '\t']) {
        prefix.push_str(&rest[..1]);
        rest = consume_columns(&rest, 1, indent + 1, true);
    }
    if !rest.ends_with('\n') {
        rest.push('\n');
    }
    Some((prefix, rest))
}

/// `strip_blockquote_marker`.
fn strip_blockquote_marker(line: &str) -> Option<String> {
    split_blockquote_prefix(line).map(|split| split.1)
}

/// `html_block_type`.
fn html_block_type(line: &str, interrupt_paragraph: bool) -> Option<u8> {
    let line = chomp(line);
    if !HTML_OPEN_RE.is_match(line) {
        return None;
    }
    let types: [(&LazyLock<Regex>, u8); 5] =
        [(&HTML_1_RE, 1), (&HTML_2_RE, 2), (&HTML_3_RE, 3), (&HTML_4_RE, 4), (&HTML_5_RE, 5)];
    for (re, kind) in types {
        if re.is_match(line) {
            return Some(kind);
        }
    }
    if HTML_6_RE.is_match(line) {
        return Some(6);
    }
    if interrupt_paragraph {
        return None;
    }
    HTML_7_RE.is_match(line).then_some(7)
}

/// `html_block_end?`.
fn html_block_end(kind: u8, line: &str) -> bool {
    match kind {
        1 => HTML_END_1_RE.is_match(line),
        2 => line.contains("-->"),
        3 => line.contains("?>"),
        4 => line.contains('>'),
        5 => line.contains("]]>"),
        6 | 7 => blank(line),
        _ => false,
    }
}

/// `block_boundary?`.
fn block_boundary(line: &str) -> bool {
    thematic_break(line)
        || parse_heading(line).is_some()
        || parse_fence_opener(line).is_some()
        || table_row(line)
        || labeled_list_line(line).is_some()
        || strip_blockquote_marker(line).is_some()
        || html_block_type(line, false).is_some()
        || parse_list_marker(line).is_some()
}

/// Follows `escape_list_marker_text`, where a backslash keeps the text of a lazy line from opening a list.
fn escape_list_marker_text(line: &str) -> String {
    let source = chomp(line);
    let newline = &line[source.len()..];
    let digits = source.bytes().take_while(u8::is_ascii_digit).count();
    let marker_len = if source.starts_with(['*', '+', '-']) {
        1
    } else if (1..=9).contains(&digits) && source[digits..].starts_with(['.', ')']) {
        digits + 1
    } else if source.len() >= 2 && source.as_bytes()[0].is_ascii_alphabetic() && source[1..].starts_with('.') {
        2
    } else {
        return line.to_string();
    };
    if source[marker_len..].starts_with([' ', '\t']) { format!("\\{source}{newline}") } else { line.to_string() }
}

/// This struct is a line of the text, and the row of the doc comment that it comes from.
#[derive(Clone)]
struct Ln {
    row: Option<usize>,
    text: String,
}

impl Ln {
    fn blank_line(row: Option<usize>) -> Self {
        Self { row, text: "\n".to_string() }
    }
}

/// This enum is the kind of the last block, as `previous_block_type` is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Block {
    Code,
    Rule,
    Heading,
    Table,
    List,
    Quote,
    Html,
    Paragraph,
}

struct Parser<'a> {
    original: &'a [&'a str],
    marks: Vec<Option<Mark>>,
}

impl Parser<'_> {
    fn mark(&mut self, line: &Ln, mark: Mark) {
        if let Some(row) = line.row {
            self.marks[row] = Some(mark);
        }
    }

    /// Marks the rows of a block of code, and the blank rows only when `blanks` says so.
    fn code(&mut self, lines: &[Ln], blanks: bool) {
        for line in lines.iter().filter(|line| blanks || !blank(&line.text)) {
            self.mark(line, Mark::Verbatim);
        }
    }

    /// `indented_code_start?`.
    fn indented_code_start(line: &str) -> bool {
        leading_columns(line) >= 2
    }

    /// `colon_indented_code_block_start?`.
    fn colon_indented_code_start(lines: &[Ln], index: usize) -> bool {
        if index == 0 || leading_columns(&lines[index].text) < 2 || leading_columns(&lines[index].text) >= 4 {
            return false;
        }
        let previous = &lines[index - 1].text;
        !blank(previous) && previous.trim_end_matches(is_space).ends_with(':')
    }

    /// Follows `parse_setext_heading`, and returns the index after the underline and the number of content lines.
    fn setext_heading(lines: &[Ln], index: usize) -> Option<(usize, usize)> {
        if index + 1 >= lines.len() || blank(&lines[index].text) {
            return None;
        }
        let first = &lines[index].text;
        if QUOTE_START_RE.is_match(first)
            || parse_list_marker(first).is_some()
            || first.starts_with("    ")
            || first.starts_with('\t')
            || parse_heading(first).is_some()
            || parse_fence_opener(first).is_some()
        {
            return None;
        }
        let mut count = 0;
        let mut current = index;
        while current < lines.len() {
            let line = &lines[current].text;
            if blank(line) {
                return None;
            }
            if setext_underline(line) {
                return (count > 0).then_some((current + 1, count));
            }
            if current > index && block_boundary(line) {
                return None;
            }
            count += 1;
            current += 1;
        }
        None
    }

    /// `indented_code_block_start?`.
    fn indented_code_block_start(lines: &[Ln], index: usize, previous: Option<Block>) -> bool {
        let line = &lines[index].text;
        if !Self::indented_code_start(line) {
            return false;
        }
        if leading_columns(line) >= 4 || Self::colon_indented_code_start(lines, index) {
            return true;
        }
        if previous == Some(Block::List)
            || html_block_type(line, false).is_some()
            || Self::setext_heading(lines, index).is_some()
        {
            return false;
        }
        index != 0 && blank(&lines[index - 1].text)
    }

    /// `yard_indented_code_start?`.
    fn yard_code_start(lines: &[Ln], index: usize) -> bool {
        let line = &lines[index].text;
        if leading_columns(line) < 2 || !YARD_CODE_LANG_RE.is_match(chomp(&consume_columns(line, 2, 0, false))) {
            return false;
        }
        index + 1 < lines.len()
            && Self::indented_code_block_start(lines, index, None)
            && Self::indented_code_start(&lines[index + 1].text)
    }

    /// `table_start?`.
    fn table_start(lines: &[Ln], index: usize) -> bool {
        index + 1 < lines.len()
            && table_row(&lines[index].text)
            && TABLE_SEPARATOR_RE.is_match(chomp(&lines[index + 1].text))
    }

    /// `list_start?` with `interrupt_paragraph`.
    fn list_start(line: &str, interrupt_paragraph: bool) -> bool {
        let Some(marker) = parse_list_marker(line) else {
            return false;
        };
        !interrupt_paragraph || (!marker.content.is_empty() && (!marker.ordered || marker.start == 1))
    }

    /// `parse_blocks`.
    fn parse_blocks(&mut self, lines: &[Ln]) {
        let mut index = 0;
        let mut previous: Option<Block> = None;
        while index < lines.len() {
            let line = &lines[index];
            let text = line.text.as_str();
            if blank(text) {
                index += 1;
            } else if Self::yard_code_start(lines, index) {
                index = self.parse_code(lines, index, false);
                previous = Some(Block::Code);
            } else if Self::indented_code_block_start(lines, index, previous) {
                index = self.parse_code(lines, index, true);
                previous = Some(Block::Code);
            } else if thematic_break(text) {
                self.mark(line, Mark::Syntax);
                index += 1;
                previous = Some(Block::Rule);
            } else if let Some((next, count)) = Self::setext_heading(lines, index) {
                self.mark_setext(&lines[index..next], count);
                index = next;
                previous = Some(Block::Heading);
            } else if let Some(heading) = parse_heading(text) {
                if let (Heading::Rdoc(title), Some(row)) = (heading, line.row) {
                    let start = self.original[row].rfind(title.as_str()).unwrap_or(0);
                    self.mark(line, Mark::Heading(start));
                }
                index += 1;
                previous = Some(Block::Heading);
            } else if let Some(fence) = parse_fence_opener(text) {
                index = self.parse_fenced_code(lines, index, &fence);
                previous = Some(Block::Code);
            } else if Self::table_start(lines, index) {
                index = Self::parse_table(lines, index);
                previous = Some(Block::Table);
            } else if labeled_list_line(text).is_some() {
                index = self.parse_labeled_list(lines, index);
                previous = Some(Block::List);
            } else if strip_blockquote_marker(text).is_some() {
                index = self.parse_blockquote(lines, index);
                previous = Some(Block::Quote);
            } else if Self::list_start(text, false) {
                index = self.parse_list(lines, index);
                previous = Some(Block::List);
            } else if html_block_type(text, false).is_some() {
                index = Self::parse_html_block(lines, index);
                previous = Some(Block::Html);
            } else {
                index = Self::parse_paragraph(lines, index);
                previous = Some(Block::Paragraph);
            }
        }
    }

    /// Marks the heading of `parse_setext_heading`: its first line is the title, and the underline is syntax.
    fn mark_setext(&mut self, lines: &[Ln], count: usize) {
        if let Some(row) = lines[0].row {
            let start = self.original[row].len() - self.original[row].trim_start_matches(is_space).len();
            self.mark(&lines[0], Mark::Heading(start));
        }
        self.mark(&lines[count], Mark::Syntax);
    }

    /// `parse_fenced_code`, and `parse_yard_indented_code` and `parse_indented_code` through `indented`.
    fn parse_fenced_code(&mut self, lines: &[Ln], mut index: usize, fence: &Fence) -> usize {
        let start = index;
        index += 1;
        while index < lines.len() && !fence_closer(&lines[index].text, fence) {
            index += 1;
        }
        // The closing fence is a part of the block, and an unclosed fence runs to the end.
        let end = (index + 1).min(lines.len());
        self.code(&lines[start..end], true);
        end
    }

    /// `parse_yard_indented_code` (`html` false) and `parse_indented_code` (`html` true).
    fn parse_code(&mut self, lines: &[Ln], start: usize, html: bool) -> usize {
        let mut index = start;
        let mut previous_blank = false;
        let mut body: Vec<Ln> = Vec::new();
        while index < lines.len() {
            let line = &lines[index].text;
            if html && previous_blank && html_block_type(line, false).is_some() {
                break;
            }
            if !(blank(line) || Self::indented_code_start(line)) {
                break;
            }
            body.push(lines[index].clone());
            previous_blank = blank(line);
            index += 1;
        }
        while body.last().is_some_and(|line| blank(&line.text)) {
            body.pop();
        }
        self.code(&body, false);
        index
    }

    /// `parse_table`.
    fn parse_table(lines: &[Ln], mut index: usize) -> usize {
        index += 2;
        while index < lines.len() && table_row(&lines[index].text) {
            index += 1;
        }
        index
    }

    /// `parse_html_block`.
    fn parse_html_block(lines: &[Ln], mut index: usize) -> usize {
        let Some(kind) = html_block_type(&lines[index].text, false) else {
            return index;
        };
        let mut any = false;
        while index < lines.len() {
            let line = &lines[index].text;
            if any && matches!(kind, 6 | 7) && html_block_end(kind, line) {
                break;
            }
            if !any && html_block_type(line, false).is_none() {
                break;
            }
            any = true;
            index += 1;
            if html_block_end(kind, line) {
                break;
            }
        }
        index
    }

    /// `parse_paragraph`.
    fn parse_paragraph(lines: &[Ln], start: usize) -> usize {
        let mut index = start;
        while index < lines.len() {
            let line = &lines[index].text;
            if blank(line)
                || (index > start && Self::colon_indented_code_start(lines, index))
                || thematic_break(line)
                || Self::setext_heading(lines, index).is_some()
                || parse_heading(line).is_some()
                || parse_fence_opener(line).is_some()
                || Self::table_start(lines, index)
                || labeled_list_line(line).is_some()
                || strip_blockquote_marker(line).is_some()
                || Self::list_start(line, true)
                || html_block_type(line, true).is_some()
            {
                break;
            }
            index += 1;
        }
        // The first line of a paragraph never ends it, so the parse always moves on.
        index.max(start + 1)
    }

    /// `parse_blockquote`.
    fn parse_blockquote(&mut self, lines: &[Ln], mut index: usize) -> usize {
        let mut quoted: Vec<Ln> = Vec::new();
        let mut saw_quote = false;
        let mut previous_blank = false;
        while index < lines.len() {
            let line = &lines[index];
            let text = line.text.as_str();
            let starts = strip_blockquote_marker(text);
            if saw_quote && quoted.last().is_some_and(|last| last.text == "\n") && starts.is_none() {
                break;
            }
            if saw_quote && blank(text) && Self::blockquote_open_fence(&quoted) {
                break;
            }
            if saw_quote && previous_blank {
                break;
            }
            if saw_quote && !blank(text) && starts.is_none() && !Self::lazy_blockquote_continuation(&quoted, text) {
                break;
            }
            if !(blank(text) || starts.is_some() || saw_quote) {
                break;
            }
            if blank(text) {
                quoted.push(Ln::blank_line(line.row));
                previous_blank = true;
            } else if let Some(stripped) = starts {
                quoted.push(Ln { row: line.row, text: stripped });
                saw_quote = true;
                previous_blank = false;
            } else {
                let text = if setext_underline(text) {
                    format!("    {}", text.trim_start_matches(is_space))
                } else {
                    text.to_string()
                };
                quoted.push(Ln { row: line.row, text });
                previous_blank = false;
            }
            index += 1;
        }
        self.parse_blocks(&quoted);
        index
    }

    /// `blockquote_open_fence?`.
    fn blockquote_open_fence(quoted: &[Ln]) -> bool {
        let mut opener: Option<Fence> = None;
        for line in quoted.iter().filter(|line| !blank(&line.text)) {
            opener = match opener {
                Some(fence) if fence_closer(&line.text, &fence) => None,
                Some(fence) => Some(fence),
                None => parse_fence_opener(&line.text),
            };
        }
        opener.is_some()
    }

    /// `blockquote_paragraph_context?`.
    fn blockquote_paragraph_context(quoted: &[Ln]) -> bool {
        let Some(last) = quoted.iter().rev().find(|line| !blank(&line.text)) else {
            return false;
        };
        parse_fence_opener(&last.text).is_none() && parse_heading(&last.text).is_none() && !thematic_break(&last.text)
    }

    /// `lazy_blockquote_continuation?`.
    fn lazy_blockquote_continuation(quoted: &[Ln], line: &str) -> bool {
        if block_boundary(line) || (Self::indented_code_start(line) && !Self::blockquote_paragraph_context(quoted)) {
            return false;
        }
        let last = quoted.iter().rev().find(|quoted| !blank(&quoted.text));
        !last.is_some_and(|last| parse_fence_opener(&last.text).is_some() || Self::indented_code_start(&last.text))
    }

    /// `parse_labeled_list`.
    fn parse_labeled_list(&mut self, lines: &[Ln], mut index: usize) -> usize {
        while index < lines.len() {
            let Some((_, body)) = labeled_list_line(&lines[index].text) else {
                break;
            };
            let label_line = lines[index].clone();
            let mut body_lines: Vec<Ln> = Vec::new();
            if !body.is_empty() {
                body_lines.push(Ln { row: label_line.row, text: format!("{body}\n") });
            }
            if let Some(row) = label_line.row {
                // The label is the term of a definition list, and the body after it is text.
                let start = if body.is_empty() {
                    self.original[row].len()
                } else {
                    self.original[row].rfind(body.as_str()).unwrap_or(0)
                };
                self.mark(&label_line, Mark::Label(start));
            }
            index += 1;
            while index < lines.len() {
                let line = &lines[index];
                let text = line.text.as_str();
                let dedent = Self::label_dedent(text);
                if blank(text) || labeled_list_line(text).is_some() || (!blank(text) && dedent.is_none()) {
                    break;
                }
                body_lines.push(Ln { row: line.row, text: format!("{}\n", chomp(dedent.unwrap_or(text))) });
                index += 1;
            }
            self.parse_blocks(&body_lines);
            while index < lines.len() && blank(&lines[index].text) {
                index += 1;
            }
        }
        index
    }

    /// The `sub(/^(?: {2,}|\t)/, '')` of `parse_labeled_list`: it removes two or more spaces, or a tab.
    fn label_dedent(line: &str) -> Option<&str> {
        let spaces = line.bytes().take_while(|&byte| byte == b' ').count();
        if spaces >= 2 { Some(&line[spaces..]) } else { line.strip_prefix('\t') }
    }

    /// `parse_list`.
    fn parse_list(&mut self, lines: &[Ln], mut index: usize) -> usize {
        let Some(marker) = parse_list_marker(&lines[index].text) else {
            return index + 1;
        };
        let list_indent = marker.indent;
        let mut items = 0;
        while index < lines.len() {
            if items > 0 && thematic_break(&lines[index].text) && leading_columns(&lines[index].text) <= list_indent + 3
            {
                break;
            }
            let Some(item) = parse_list_marker(&lines[index].text) else {
                break;
            };
            if !same_list_type(&marker, &item) {
                break;
            }
            items += 1;
            let padding = list_item_padding(&item);
            let content_indent = item.indent + item.length + padding;
            let lazy_indent = item.indent + padding;
            let mut item_lines: Vec<Ln> = Vec::new();
            if !item.content.is_empty() {
                let leading = item.padding.saturating_sub(padding);
                item_lines
                    .push(Ln { row: lines[index].row, text: format!("{}{}\n", " ".repeat(leading), item.content) });
            }
            index += 1;
            let mut blank_seen = false;
            while index < lines.len() {
                let line = &lines[index];
                let text = line.text.as_str();
                if (thematic_break(text) || setext_underline(text)) && !indented_to(text, content_indent) {
                    break;
                }
                let next = parse_list_marker(text);
                if let Some(next) = &next
                    && same_list_type(&marker, next)
                    && (next.indent == item.indent || (blank_seen && next.indent <= list_indent + 3))
                {
                    break;
                }
                if next.as_ref().is_some_and(|next| next.indent < content_indent) {
                    break;
                }
                if !blank_seen && !indented_to(text, content_indent) && block_boundary(text) {
                    break;
                }
                if blank(text) {
                    item_lines.push(Ln::blank_line(line.row));
                    blank_seen = true;
                } else if blank_seen && indented_to(text, content_indent) {
                    if item.content.is_empty()
                        && item_lines.iter().all(|item_line| item_line.text == "\n")
                        && leading_columns(text) == content_indent
                    {
                        break;
                    }
                    item_lines.push(Ln { row: line.row, text: consume_columns(text, content_indent, 0, true) });
                    blank_seen = false;
                } else if !blank_seen && indented_to(text, content_indent) {
                    item_lines.push(Ln { row: line.row, text: consume_columns(text, content_indent, 0, true) });
                } else if !blank_seen {
                    let mut stripped = consume_columns(text, lazy_indent, 0, true);
                    if parse_list_marker(&stripped).is_some() {
                        stripped = escape_list_marker_text(&stripped);
                    }
                    item_lines.push(Ln { row: line.row, text: stripped });
                } else {
                    break;
                }
                index += 1;
            }
            self.parse_blocks(&item_lines);
        }
        index
    }
}

/// Reads one reference definition at `index`, as `parse_reference_definition_block` does.
/// It returns the index after the definition, the prefix of its container, and the number of lines that it takes.
fn reference_definition(lines: &[Ln], index: usize, previous: Option<&str>) -> Option<(usize, String)> {
    let in_context = previous
        .is_none_or(|previous| blank(previous) || block_boundary(&split_reference_container_prefix(previous).1));
    if !in_context {
        return None;
    }
    let (prefix, content) = split_reference_container_prefix(&lines[index].text);
    let trimmed = content.trim_start_matches([' ', '\t', '\n', '\r', '\x0B', '\x0C']);
    let skipped = content.len() - trimmed.len();
    let leading = &content[..skipped];
    if !trimmed.starts_with('[') || leading.chars().count() > 3 {
        return None;
    }
    let mut label_buffer = trimmed.to_string();
    let mut current = index;
    let mut label_end = find_reference_label_end(&label_buffer);
    while label_end.is_none() {
        current += 1;
        let next = lines.get(current)?;
        let (next_prefix, next_content) = split_reference_container_prefix(&next.text);
        if next_prefix != prefix {
            return None;
        }
        label_buffer.push_str(&next_content);
        label_end = find_reference_label_end(&label_buffer);
    }
    let end = label_end?;
    let chars: Vec<char> = label_buffer.chars().collect();
    let label: String = chars[1..end].iter().collect();
    let mut remainder: String = chars.get(end + 2..).unwrap_or_default().iter().collect();
    current += 1;
    while blank(&remainder) && current < lines.len() {
        let (next_prefix, next_content) = split_reference_container_prefix(&lines[current].text);
        if next_prefix != prefix || blank(&next_content) {
            break;
        }
        remainder = if remainder.is_empty() { next_content } else { format!("{remainder}\n{next_content}") };
        current += 1;
    }
    while unclosed_reference_title(&remainder) && current < lines.len() {
        let (next_prefix, next_content) = split_reference_container_prefix(&lines[current].text);
        if next_prefix != prefix || blank(&next_content) {
            break;
        }
        remainder.push('\n');
        remainder.push_str(&next_content);
        current += 1;
    }
    while current < lines.len() {
        let (next_prefix, next_content) = split_reference_container_prefix(&lines[current].text);
        if next_prefix != prefix || !reference_definition_continuation(&next_content) {
            break;
        }
        remainder.push('\n');
        remainder.push_str(next_content.trim_matches(is_space));
        current += 1;
    }
    valid_reference_definition(&label, &remainder).then_some((current, prefix))
}

/// `split_reference_container_prefix`.
fn split_reference_container_prefix(line: &str) -> (String, String) {
    let mut prefix = String::new();
    let mut content = chomp(line).to_string();
    while let Some((head, rest)) = split_blockquote_prefix(&content) {
        prefix.push_str(&head);
        content = chomp(&rest).to_string();
    }
    (prefix, content)
}

/// Follows `find_reference_label_end`, and returns the index in characters of the `]` that a `:` follows.
fn find_reference_label_end(text: &str) -> Option<usize> {
    let chars: Vec<char> = text.chars().collect();
    if chars.first() != Some(&'[') {
        return None;
    }
    let mut index = 1;
    while index < chars.len() {
        match chars[index] {
            '\\' => {
                index += 2;
                continue;
            }
            '[' => return None,
            ']' if chars.get(index + 1) == Some(&':') => return Some(index),
            _ => {}
        }
        index += 1;
    }
    None
}

/// `unclosed_reference_title?`.
fn unclosed_reference_title(text: &str) -> bool {
    let stripped = text.trim_end_matches(is_space);
    if stripped.is_empty() {
        return false;
    }
    let count = |target: char| stripped.chars().filter(|&ch| ch == target).count();
    count('\'') % 2 == 1 || count('"') % 2 == 1 || count('(') > count(')')
}

/// `reference_definition_continuation?`.
fn reference_definition_continuation(line: &str) -> bool {
    REF_CONT_1_RE.is_match(line) || REF_CONT_2_RE.is_match(line) || REF_CONT_3_RE.is_match(line)
}

/// Follows `parse_reference_definition`, and tells whether the label and the rest make a definition.
fn valid_reference_definition(label: &str, definition: &str) -> bool {
    if label.trim_matches(is_space).is_empty() {
        return false;
    }
    let chars: Vec<char> = definition.chars().collect();
    let space = |ch: char| matches!(ch, ' ' | '\t' | '\n');
    let mut index = 0;
    while index < chars.len() && space(chars[index]) {
        index += 1;
    }
    if index >= chars.len() {
        return false;
    }
    let url: String;
    if chars[index] == '<' {
        let Some(close) = chars[index + 1..].iter().position(|&ch| ch == '>').map(|at| at + index + 1) else {
            return false;
        };
        url = chars[index + 1..close].iter().collect();
        if url.contains('\n') {
            return false;
        }
        index = close + 1;
        if index < chars.len() && !space(chars[index]) {
            return false;
        }
    } else {
        let start = index;
        while index < chars.len() && !space(chars[index]) {
            index += 1;
        }
        url = chars[start..index].iter().collect();
    }
    if url.contains('<') || url.contains('>') {
        return false;
    }
    while index < chars.len() && space(chars[index]) {
        index += 1;
    }
    if index >= chars.len() {
        return true;
    }
    let delimiter = chars[index];
    let close_delimiter = if delimiter == '(' { ')' } else { delimiter };
    if !matches!(delimiter, '"' | '\'' | '(') {
        return false;
    }
    index += 1;
    while index < chars.len() {
        if chars[index] == '\\' && index + 1 < chars.len() {
            index += 2;
            continue;
        }
        if chars[index] == close_delimiter {
            break;
        }
        index += 1;
    }
    if index >= chars.len() || chars[index] != close_delimiter {
        return false;
    }
    index += 1;
    while index < chars.len() && space(chars[index]) {
        index += 1;
    }
    index == chars.len()
}

/// Follows `extract_reference_definitions`, where the lines of a definition leave the text.
/// A container keeps its prefix.
fn extract_reference_definitions(lines: &[Ln], marks: &mut [Option<Mark>]) -> Vec<Ln> {
    let mut kept: Vec<Ln> = Vec::new();
    let mut in_fence = false;
    let mut previous: Option<String> = None;
    let mut index = 0;
    while index < lines.len() {
        let line = &lines[index];
        if parse_fence_opener(&line.text).is_some() {
            in_fence = !in_fence;
        }
        if in_fence || parse_fence_opener(&line.text).is_some() {
            kept.push(line.clone());
            previous = Some(line.text.clone());
            index += 1;
            continue;
        }
        if let Some((next, prefix)) = reference_definition(lines, index, previous.as_deref()) {
            for taken in &lines[index..next] {
                if let Some(row) = taken.row {
                    marks[row] = Some(Mark::Syntax);
                }
                if !prefix.is_empty() {
                    kept.push(Ln { row: taken.row, text: format!("{}\n", prefix.trim_end_matches(is_space)) });
                }
            }
            previous = if prefix.is_empty() { Some(String::new()) } else { kept.last().map(|kept| kept.text.clone()) };
            index = next;
            continue;
        }
        kept.push(line.clone());
        previous = Some(line.text.clone());
        index += 1;
    }
    kept
}

/// Parses the lines of `text` as `HybridMarkdown` does, and returns the mark of each line that the parse marks.
/// A line with no mark is a paragraph, a table row, an HTML block, or a heading in the form of Markdown.
pub(super) fn marks(lines: &[&str]) -> Vec<Option<Mark>> {
    let last = lines.len().saturating_sub(1);
    let text: Vec<Ln> = lines
        .iter()
        .enumerate()
        .map(|(row, line)| Ln {
            row: Some(row),
            text: if row == last { (*line).to_string() } else { format!("{line}\n") },
        })
        .collect();
    let mut marks = vec![None; lines.len()];
    let kept = extract_reference_definitions(&text, &mut marks);
    let mut parser = Parser { original: lines, marks };
    parser.parse_blocks(&kept);
    parser.marks
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: Option<Mark> = Some(Mark::Verbatim);
    const SYNTAX: Option<Mark> = Some(Mark::Syntax);

    // The expected marks are what `HybridMarkdown` of YARD 0.9.46 renders.
    // Each case ran with a closing word on every line, and `<pre><code>` marks the lines that are code.

    #[test]
    fn an_indented_block_needs_two_columns_after_a_blank_row_and_four_at_a_block_start() {
        // `indented_code_block_start?` takes four columns at once, and two after a blank row.
        assert_eq!(marks(&["Text:", "", "  two", "", "text"]), [None, None, CODE, None, None]);
        assert_eq!(marks(&["- list", "", "  two", "", "    code"]), [None, None, None, None, CODE]);
        // A row of a paragraph never starts code: `parse_paragraph` takes the lines that follow it.
        assert_eq!(marks(&["Text", "    four", "text"]), [None, None, None]);
        assert_eq!(marks(&["Text", "  two"]), [None, None]);
    }

    #[test]
    fn a_colon_at_the_end_of_a_row_opens_a_block_of_code() {
        // `colon_indented_code_block_start?`
        assert_eq!(marks(&["Does it:", "  colon", "text"]), [None, CODE, None]);
        assert_eq!(marks(&["Does it", "  colon", "text"]), [None, None, None]);
    }

    #[test]
    fn a_fence_is_code_with_its_marks_and_an_open_fence_runs_to_the_end() {
        // `parse_fenced_code` and `fence_closer?` give these marks.
        assert_eq!(marks(&["```ruby", "f(1)", "```", "after"]), [CODE, CODE, CODE, None]);
        assert_eq!(marks(&["```ruby", "f(1)", "after"]), [CODE, CODE, CODE]);
        assert_eq!(marks(&["> ```", "> x", "> ```", "after"]), [CODE, CODE, CODE, None]);
    }

    #[test]
    fn a_language_line_opens_a_block_of_code() {
        // `yard_indented_code_start?` takes `!!!lang` and the rows that follow it.
        assert_eq!(marks(&["Does it:", "", "  !!!ruby", "  puts 1"]), [None, None, CODE, CODE]);
    }

    #[test]
    fn a_heading_in_each_form_is_a_title_or_syntax() {
        // `parse_setext_heading` and `parse_heading` (`RDOC_HEADING_RE`).
        assert_eq!(marks(&["Title", "====", "text"]), [Some(Mark::Heading(0)), SYNTAX, None]);
        assert_eq!(marks(&["= Title", "text"]), [Some(Mark::Heading(2)), None]);
        // `parse_atx_heading` keeps the Markdown form.
        assert_eq!(marks(&["## Title", "text"]), [None, None]);
        assert_eq!(marks(&["---", "text"]), [SYNTAX, None]);
    }

    #[test]
    fn a_list_item_holds_blocks_of_its_own() {
        // `parse_list` parses the lines of each item again, with the indent of its content removed.
        assert_eq!(marks(&["- one", "  two", "    three", "- four"]), [None, None, None, None]);
        assert_eq!(marks(&["1. one", "", "   para", "", "       code"]), [None, None, None, None, CODE]);
        assert_eq!(marks(&["a. letter", "b. letter"]), [None, None]);
    }

    #[test]
    fn a_label_is_a_term_and_its_body_is_text_whatever_its_indent() {
        // `parse_labeled_list` takes the body with all its leading spaces off, so no indent makes code there.
        assert_eq!(
            marks(&["term::", "  desc", "    deeper", "", "after"]),
            [Some(Mark::Label(6)), None, None, None, None]
        );
        assert_eq!(marks(&["term:: body", "  more"]), [Some(Mark::Label(7)), None]);
    }

    #[test]
    fn a_table_an_html_block_and_a_reference_hold_no_code() {
        // `parse_table`, `parse_html_block` and `extract_reference_definitions`.
        assert_eq!(marks(&["| a | b |", "|---|---|", "| c | d |", "", "  code"]), [None, None, None, None, CODE]);
        assert_eq!(marks(&["<div>", "  raw", "</div>", "", "  after"]), [None, None, None, None, CODE]);
        assert_eq!(marks(&["[ref]: http://example.com", "text"]), [SYNTAX, None]);
    }
}
