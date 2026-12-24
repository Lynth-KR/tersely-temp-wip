// SPDX-License-Identifier: MIT AND ISC
//! This module implements the styles of mkdocstrings.
//! It reads the sections of Griffe 2.4.1 and their text as standard Markdown.
//!
//! The functions below port the boundaries of the parsers of Griffe 2.4.1 (`griffe/_internal/docstrings/google.py`,
//! `numpy.py` and `sphinx.py`).
//! They find where a section, an item and a field start and end, and which bytes compose each text.
//! They omit what the parsers compute from the text, such as the annotations and the warnings.
//! Each text that a parser produces is a Markdown document, parsed without front matter using `gfm::options` and a
//! cross-reference callback.
//! A byte that no text contains, such as a header, a name or a type, produces no block.
//!
//! mkdocstrings reads the text with Python-Markdown, and the reader reads it as standard Markdown.
//! Zensical retains Python-Markdown for compatibility and explores CommonMark with the extensions of GFM.
//!
//! No document defines the text of an item or a field that a parser skips as a place of markup.
//! So its lines are prose by the shared rules of the readers, and its author fixes the item.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use super::Style;
use crate::parse::extract::Comment;
use crate::parse::ir::blocks::{ReaderOutput, Skip};
use crate::parse::ir::map::Scope;
use crate::parse::line_opening;
use crate::parse::markdown::{Source, gfm};
use crate::parse::nesting;
use crate::parse::pytext::{Cell, Line, Tab, is_space, lstrip};
use crate::text::position::LineNumber;

/// This constant contains the characters of `\s` in a Python pattern for a `regex` class.
/// Those are the characters for which `str.isspace` is true.
const S: &str = r"\t\n\x0B\x0C\r\x1C-\x1F \x85\xA0\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}";
/// This constant contains the characters of `\w` in a Python pattern for a class.
/// They are `_` and the characters for which `str.isalnum` is true.
const W: &str = r"\p{L}\p{N}_";

/// This regex is `_RE_ADMONITION` of `google.py`.
/// This regex matches the header of a section or of an admonition.
static GOOGLE_HEADER: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(&format!(r"(?i)^(?P<type>[{W}][{S}{W}-]*):([{S}]+(?P<title>[^{S}].*))?[{S}]*$"))
});
/// This regex is `_RE_NAME_ANNOTATION_DESCRIPTION` of `google.py`.
/// This regex finds the description of an item of `Returns`.
static GOOGLE_NAMED: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(&format!(r"^(?:(?P<name>[{W}]+)?[{S}]*(?:\((?P<type>.+)\))?:[{S}]*)?(?P<desc>.*)$"))
});
/// This regex is the start of `_RE_PARAMETER` of `numpy.py`.
/// A match needs a name there, and nothing else can fail.
static NUMPY_PARAMETER: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"(?i)^\*{0,2}[_a-z]"));

/// This enum specifies how a Google section of Griffe separates its items, which decides the bytes of each description.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GoogleSection {
    /// This variant uses the name before the first colon of the first line, as in `Args`.
    /// A line with no colon produces no item.
    Colon,
    /// This variant uses the name and the type of `_RE_NAME_ANNOTATION_DESCRIPTION`, as in `Returns`.
    Named,
    /// This variant represents text and doctests (`_read_examples_section`).
    Examples,
}

/// Ports `_section_kind` of `google.py`.
fn google_section(name: &str) -> Option<GoogleSection> {
    Some(match name {
        "args" | "arguments" | "params" | "parameters" | "keyword args" | "keyword arguments" | "other args"
        | "other arguments" | "other params" | "other parameters" | "type args" | "type arguments" | "type params"
        | "type parameters" | "raises" | "exceptions" | "attributes" | "functions" | "methods" | "classes"
        | "type aliases" | "modules" | "warns" | "warnings" => GoogleSection::Colon,
        "returns" | "yields" | "receives" => GoogleSection::Named,
        "examples" => GoogleSection::Examples,
        _ => return None,
    })
}

/// Reports whether `name`, in lowercase, names a section of the Google style.
pub(super) fn is_google_section(name: &str) -> bool {
    google_section(name).is_some()
}

/// This enum specifies how a section of the NumPy style produces the description of an item (`numpy.py`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NumpySection {
    /// After `_RE_PARAMETER` matches the first line, this variant produces `"\n".join(item[1:]).rstrip()`.
    Parameters,
    /// This variant produces `dedent("\n".join(item[1:]))`.
    Dedent,
    /// This variant produces `dedent("\n".join(item[1:])).strip()`.
    DedentStrip,
    /// This variant reads the first item only, with `dedent` (`_read_deprecated_section`).
    Deprecated,
    Examples,
}

/// Ports `_section_kind` of `numpy.py`.
fn numpy_section(name: &str) -> Option<NumpySection> {
    Some(match name {
        "parameters" | "other parameters" | "type parameters" => NumpySection::Parameters,
        "returns" | "yields" | "receives" | "raises" | "warns" | "attributes" => NumpySection::Dedent,
        "functions" | "methods" | "classes" | "type aliases" | "modules" => NumpySection::DedentStrip,
        "deprecated" => NumpySection::Deprecated,
        "examples" => NumpySection::Examples,
        _ => return None,
    })
}

/// This struct collects Markdown texts, title indices and code lines that a Griffe parser extracts from a docstring.
#[derive(Default)]
struct MarkdownCollector {
    texts: Vec<Vec<Line>>,
    /// These are the indices of the texts that are titles, of a section or of an admonition.
    /// mkdocstrings shows a title as the heading of its part.
    title_indices: BTreeSet<usize>,
    code_lines: BTreeSet<LineNumber>,
}

impl MarkdownCollector {
    /// Removes the trailing empty lines and adds the text, as `"\n".join(lines).rstrip("\n")` produces it.
    fn push_text(&mut self, mut lines: Vec<Line>) {
        while lines.last().is_some_and(|line| line.text.is_empty()) {
            lines.pop();
        }
        if !lines.is_empty() {
            self.texts.push(lines);
        }
    }

    /// Adds a title, which is a heading.
    fn push_title(&mut self, line: Line) {
        self.title_indices.insert(self.texts.len());
        self.push_text(vec![line]);
    }

    fn record_code_lines(&mut self, lines: &[Line]) {
        for line in lines {
            if let Some(place) = line.cells.iter().find_map(|cell| cell.place) {
                self.code_lines.insert(place.line);
            }
        }
    }
}

/// This struct pairs the items of a block section with the index of its last line.
struct BlockItems {
    items: Vec<Vec<Line>>,
    new_offset: usize,
}

/// This struct pairs the lines of a block with the index of its last line.
struct BlockLines {
    lines: Vec<Line>,
    new_offset: usize,
}

/// Returns the blocks of the docstring `comment` in the style `style`.
pub(super) fn read(comment: &Comment, style: Style, _file: &[&str]) -> ReaderOutput {
    let lines = super::griffe_lines(comment);
    let mut collector = MarkdownCollector::default();
    match style {
        Style::MkdocstringsNumpy => numpy(&lines, &mut collector),
        Style::MkdocstringsSphinx => sphinx(&lines, &mut collector),
        Style::Google | Style::Numpy | Style::Sphinx | Style::MkdocstringsGoogle => google(&lines, &mut collector),
    }
    let mut output = ReaderOutput::default();
    for (index, text) in collector.texts.iter().enumerate() {
        let source = source_of(text);
        let mut text_output = match gfm::blocks_cross_referencing(&source) {
            Ok(text_output) => text_output,
            Err(overflow) => return nesting::comment_output(&comment.lines, overflow, "block quotes or lists"),
        };
        if collector.title_indices.contains(&index) {
            for block in &mut text_output.blocks {
                block.scope = Scope::Heading(1);
            }
        }
        output.append(text_output);
    }
    for line_number in collector.code_lines {
        output.skips.insert(line_number, Skip::Code);
    }
    output
}

/// Reports whether `line` is empty for Griffe: `not line or line.isspace()`.
fn is_empty(line: &Line) -> bool {
    line.text.chars().all(is_space)
}

/// Returns the number of characters of whitespace at the start of `line`, as `len(line) - len(line.lstrip())` produces.
fn indent(line: &Line) -> usize {
    line.text.chars().take_while(|&ch| is_space(ch)).count()
}

fn lstrip_line(line: &Line) -> Line {
    line.slice_from(line.text.len() - lstrip(&line.text).len())
}

/// Returns `line.startswith(count * " ")`.
fn starts_with_spaces(line: &Line, count: usize) -> bool {
    line.text.as_bytes().get(..count).is_some_and(|head| head.iter().all(|&byte| byte == b' '))
}

/// Returns the text after the first colon of `line`, or none when `line` contains no colon: `line.split(":", 1)[1]`.
fn text_after_colon(line: &Line) -> Option<Line> {
    line.text.find(':').map(|offset| line.slice_from(offset + 1))
}

/// Returns `[description.lstrip(), *rest]`.
/// The first line of a description loses its whitespace at the start.
fn description(first: &Line, rest: &[Line]) -> Vec<Line> {
    let mut lines = vec![lstrip_line(first)];
    lines.extend(rest.iter().cloned());
    lines
}

/// Ports `parse_google` with its default options.
#[expect(clippy::similar_names, reason = "retains the variable names of parse_google in Griffe 2.4.1")]
fn google(lines: &[Line], collector: &mut MarkdownCollector) {
    let mut current: Vec<Line> = Vec::new();
    let mut in_code_block = false;
    let mut offset = 0;
    while offset < lines.len() {
        let line = &lines[offset];
        let is_code_fence = line.text.trim_start_matches(' ').starts_with("```");
        if in_code_block {
            if is_code_fence {
                in_code_block = false;
            }
            current.push(line.clone());
        } else if is_code_fence {
            in_code_block = true;
            current.push(line.clone());
        } else if line.text.contains(':')
            && let Some(header) = GOOGLE_HEADER.captures(&line.text)
        {
            // Lines without `:` cannot match `GOOGLE_HEADER`, so running the Unicode regex on them is unnecessary.
            let kind = header.name("type").map_or("", |capture| capture.as_str()).to_lowercase();
            let section = google_section(&kind);
            let blank_line_above = offset == 0 || is_empty(&lines[offset - 1]);
            let has_next_line = offset + 1 < lines.len();
            let has_next_lines = offset + 2 < lines.len();
            let blank_line_below = has_next_line && is_empty(&lines[offset + 1]);
            let blank_lines_below = has_next_lines && is_empty(&lines[offset + 2]);
            let indented_line_below = has_next_line && !blank_line_below && lines[offset + 1].text.starts_with(' ');
            let indented_lines_below = has_next_lines && !blank_lines_below && lines[offset + 2].text.starts_with(' ');
            let is_skipped = !(indented_line_below || indented_lines_below)
                || !blank_line_above
                || (indented_lines_below && blank_line_below);
            if is_skipped {
                current.push(line.clone());
                offset += 1;
                continue;
            }
            if let Some(section) = section {
                flush(&mut current, collector);
                offset = google_section_read(section, lines, offset + 1, collector);
                // The title after the colon of a section is a text of the docstring.
                if let Some(title) = header.name("title") {
                    collector.push_title(line.slice_from(title.start()));
                }
            } else {
                let block = google_block(lines, offset + 1);
                if block.lines.is_empty() {
                    if let Some(line) = lines.get(block.new_offset) {
                        current.push(line.clone());
                    }
                } else {
                    // An admonition provides its title and its body to mkdocstrings, which shows both as text.
                    flush(&mut current, collector);
                    match (header.name("title"), header.name("type")) {
                        (Some(title), _) => collector.push_title(line.slice_from(title.start())),
                        (None, Some(kind)) => collector.push_title(line.slice(kind.start(), kind.end())),
                        (None, None) => {}
                    }
                    collector.push_text(block.lines);
                }
                offset = block.new_offset;
            }
        } else {
            current.push(line.clone());
        }
        offset += 1;
    }
    flush(&mut current, collector);
}

/// Adds each item that opens with a directive of Tersely to the texts, and returns the other items.
/// Griffe does not recognize a directive at the indent of the items, and reads it as an item.
fn extract_tersely_directives(items: Vec<Vec<Line>>, collector: &mut MarkdownCollector) -> Vec<Vec<Line>> {
    let (directives, other_items) =
        items.into_iter().partition(|item: &Vec<Line>| item.first().is_some_and(is_tersely_directive));
    for directive in directives {
        collector.push_text(directive);
    }
    other_items
}

/// Reports whether `line` opens with a directive of Tersely.
fn is_tersely_directive(line: &Line) -> bool {
    line_opening::opens_with_plain_or_html_directive(lstrip(&line.text))
}

/// Adds the text section of `current` when one of its lines is not empty (`any(current_section)`).
fn flush(current: &mut Vec<Line>, collector: &mut MarkdownCollector) {
    if current.iter().any(|line| !line.text.is_empty()) {
        collector.push_text(std::mem::take(current));
    } else {
        current.clear();
    }
}

/// Reads the section that starts at `offset`, and returns the index of its last line.
fn google_section_read(
    section: GoogleSection,
    lines: &[Line],
    offset: usize,
    collector: &mut MarkdownCollector,
) -> usize {
    if section == GoogleSection::Examples {
        let block = google_block(lines, offset);
        examples(&block.lines, collector);
        return block.new_offset;
    }
    let block_items = google_block_items(lines, offset);
    for item in extract_tersely_directives(block_items.items, collector) {
        let (first, rest) = item.split_first().map_or((None, &[][..]), |(first, rest)| (Some(first), rest));
        let Some(first) = first else { continue };
        match section {
            GoogleSection::Colon => match text_after_colon(first) {
                Some(after) => collector.push_text(description(&after, rest)),
                // The parser skips an item with no colon, and its lines are prose.
                None => collector.push_text(item.clone()),
            },
            GoogleSection::Named => {
                let start = GOOGLE_NAMED
                    .captures(&first.text)
                    .and_then(|captures| captures.name("desc"))
                    .map_or(0, |capture| capture.start());
                collector.push_text(description(&first.slice_from(start), rest));
            }
            GoogleSection::Examples => {}
        }
    }
    block_items.new_offset
}

/// Ports `_read_block_items` of `google.py`, returning the items of a section and the index of its last line.
fn google_block_items(lines: &[Line], offset: usize) -> BlockItems {
    if offset >= lines.len() {
        return BlockItems { items: Vec::new(), new_offset: offset };
    }
    let mut new_offset = offset;
    while new_offset < lines.len() && is_empty(&lines[new_offset]) {
        new_offset += 1;
    }
    let Some(first) = lines.get(new_offset) else {
        return BlockItems { items: Vec::new(), new_offset: new_offset - 1 };
    };
    let indent = indent(first);
    if indent == 0 {
        return BlockItems { items: Vec::new(), new_offset: new_offset - 1 };
    }
    let mut items = Vec::new();
    let mut current = vec![first.drop_chars(indent)];
    new_offset += 1;
    while new_offset < lines.len() {
        let line = &lines[new_offset];
        if is_empty(line) {
            current.push(Line::default());
        } else if starts_with_spaces(line, indent * 2) {
            current.push(line.drop_chars(indent * 2));
        } else if starts_with_spaces(line, indent + 1) {
            current.push(lstrip_line(line));
        } else if starts_with_spaces(line, indent) {
            items.push(std::mem::take(&mut current));
            current.push(line.drop_chars(indent));
        } else {
            break;
        }
        new_offset += 1;
    }
    items.push(current);
    BlockItems { items, new_offset: new_offset - 1 }
}

/// Ports `_read_block` of `google.py`, returning the lines of an indented block and the index of its last line.
fn google_block(lines: &[Line], offset: usize) -> BlockLines {
    if offset >= lines.len() {
        return BlockLines { lines: Vec::new(), new_offset: offset.saturating_sub(1) };
    }
    let mut new_offset = offset;
    while new_offset < lines.len() && is_empty(&lines[new_offset]) {
        new_offset += 1;
    }
    let Some(first) = lines.get(new_offset) else {
        return BlockLines { lines: Vec::new(), new_offset: offset - 1 };
    };
    let indent = indent(first);
    if indent == 0 {
        return BlockLines { lines: Vec::new(), new_offset: offset - 1 };
    }
    let mut block = vec![lstrip_line(first)];
    new_offset += 1;
    while new_offset < lines.len() && (starts_with_spaces(&lines[new_offset], indent) || is_empty(&lines[new_offset])) {
        block.push(lines[new_offset].drop_chars(indent));
        new_offset += 1;
    }
    while block.last().is_some_and(|line| line.text.is_empty()) {
        block.pop();
    }
    BlockLines { lines: block, new_offset: new_offset - 1 }
}

/// Ports `_read_examples_section` of `google.py` and `numpy.py`, collecting the text and the doctests of a block.
fn examples(block: &[Line], collector: &mut MarkdownCollector) {
    let mut in_code_example = false;
    let mut in_code_block = false;
    let mut text: Vec<Line> = Vec::new();
    let mut example: Vec<Line> = Vec::new();
    let empty = [Line::default()];
    let block = if block.is_empty() { &empty[..] } else { block };
    for line in block {
        if is_empty(line) {
            if in_code_example {
                if !example.is_empty() {
                    collector.record_code_lines(&std::mem::take(&mut example));
                }
                in_code_example = false;
            } else {
                text.push(line.clone());
            }
        } else if in_code_example {
            example.push(line.clone());
        } else if line.text.starts_with("```") {
            in_code_block = !in_code_block;
            text.push(line.clone());
        } else if in_code_block {
            text.push(line.clone());
        } else if line.text.starts_with(">>>") {
            if !text.is_empty() {
                collector.push_text(std::mem::take(&mut text));
            }
            in_code_example = true;
            example.push(line.clone());
        } else {
            text.push(line.clone());
        }
    }
    if !text.is_empty() {
        collector.push_text(text);
    } else if !example.is_empty() {
        collector.record_code_lines(&example);
    }
}

/// Ports `_is_dash_line` of `numpy.py`.
fn is_dash_line(line: &Line) -> bool {
    line.text.contains('-') && line.text.chars().filter(|&ch| ch != '-').all(is_space)
}

/// Ports `parse_numpy` with its default options.
fn numpy(lines: &[Line], collector: &mut MarkdownCollector) {
    let mut current: Vec<Line> = Vec::new();
    let mut in_code_block = false;
    let mut offset = 0;
    while offset < lines.len() {
        let line = &lines[offset];
        let is_code_fence = line.text.trim_start_matches(' ').starts_with("```");
        if in_code_block {
            if is_code_fence {
                in_code_block = false;
            }
            current.push(line.clone());
        } else if is_code_fence {
            in_code_block = true;
            current.push(line.clone());
        } else if is_empty(line) {
            current.push(Line::default());
        } else if offset + 1 == lines.len() {
            current.push(line.clone());
            flush(&mut current, collector);
        } else if is_dash_line(&lines[offset + 1]) {
            flush(&mut current, collector);
            if let Some(section) = numpy_section(&line.text.to_lowercase()) {
                offset = numpy_section_read(section, lines, offset + 2, collector);
            } else {
                // The header of an admonition is its title, and its body is a text.
                collector.push_title(line.clone());
                offset += 1;
            }
        } else {
            current.push(line.clone());
        }
        offset += 1;
    }
    flush(&mut current, collector);
}

/// Reads the section that starts at `offset`, and returns the index of its last line.
fn numpy_section_read(
    section: NumpySection,
    lines: &[Line],
    offset: usize,
    collector: &mut MarkdownCollector,
) -> usize {
    if section == NumpySection::Examples {
        let block = numpy_block(lines, offset);
        examples(&block.lines, collector);
        return block.new_offset;
    }
    let block_items = numpy_block_items(lines, offset);
    for (index, item) in extract_tersely_directives(block_items.items, collector).iter().enumerate() {
        let Some((first, rest)) = item.split_first() else { continue };
        match section {
            NumpySection::Parameters => {
                if NUMPY_PARAMETER.is_match(&first.text) {
                    collector.push_text(rstrip_all(rest.to_vec()));
                } else {
                    // The parser skips an item whose first line contains no name, and its lines are prose.
                    collector.push_text(item.clone());
                }
            }
            NumpySection::Dedent => collector.push_text(dedent(rest)),
            NumpySection::DedentStrip => collector.push_text(strip_all(dedent(rest))),
            NumpySection::Deprecated => {
                if index == 0 {
                    collector.push_text(dedent(rest));
                } else {
                    // The parser reads the first item only, and the lines of the others are prose.
                    collector.push_text(item.clone());
                }
            }
            NumpySection::Examples => {}
        }
    }
    block_items.new_offset
}

/// Ports `_read_block_items` of `numpy.py`, returning the items of a section and the index of its last line.
fn numpy_block_items(lines: &[Line], offset: usize) -> BlockItems {
    if offset >= lines.len() {
        return BlockItems { items: Vec::new(), new_offset: offset };
    }
    let mut new_offset = offset;
    while new_offset < lines.len() && is_empty(&lines[new_offset]) {
        new_offset += 1;
    }
    let Some(first) = lines.get(new_offset) else {
        return BlockItems { items: Vec::new(), new_offset: new_offset - 1 };
    };
    let mut items = Vec::new();
    let mut current = vec![first.clone()];
    new_offset += 1;
    while new_offset < lines.len() {
        let line = &lines[new_offset];
        if is_empty(line) {
            current.push(Line::default());
        } else if starts_with_spaces(line, 4) {
            current.push(line.drop_chars(4));
        } else if line.text.starts_with(' ') {
            current.push(lstrip_line(line));
        } else if new_offset + 1 < lines.len() && is_dash_line(&lines[new_offset + 1]) {
            break;
        } else {
            items.push(std::mem::take(&mut current));
            current.push(line.clone());
        }
        new_offset += 1;
    }
    if !current.is_empty() {
        items.push(current);
    }
    BlockItems { items, new_offset: new_offset - 1 }
}

/// Ports `_read_block` of `numpy.py`, returning the lines before the next section and the index of the last line.
fn numpy_block(lines: &[Line], offset: usize) -> BlockLines {
    if offset >= lines.len() {
        return BlockLines { lines: Vec::new(), new_offset: offset };
    }
    let mut new_offset = offset;
    while new_offset < lines.len() && is_empty(&lines[new_offset]) {
        new_offset += 1;
    }
    let mut block = Vec::new();
    while new_offset < lines.len() {
        let is_line_empty = is_empty(&lines[new_offset]);
        if is_line_empty && new_offset + 1 < lines.len() && is_dash_line(&lines[new_offset + 1]) {
            break;
        }
        if is_line_empty && new_offset + 2 < lines.len() && is_dash_line(&lines[new_offset + 2]) {
            break;
        }
        block.push(lines[new_offset].clone());
        new_offset += 1;
    }
    while block.last().is_some_and(|line| line.text.is_empty()) {
        block.pop();
    }
    BlockLines { lines: block, new_offset: new_offset - 1 }
}

/// Returns `textwrap.dedent` of the lines.
/// A line of whitespace only is empty, and this function removes the margin that the other lines share.
fn dedent(lines: &[Line]) -> Vec<Line> {
    let lead = |line: &Line| line.text.len() - line.text.trim_start_matches([' ', '\t']).len();
    let mut margin: Option<String> = None;
    for line in lines.iter().filter(|line| !line.text.trim_matches([' ', '\t']).is_empty()) {
        let own = &line.text[..lead(line)];
        margin = Some(match margin {
            None => own.to_string(),
            Some(shared) => shared.chars().zip(own.chars()).take_while(|(a, b)| a == b).map(|(a, _)| a).collect(),
        });
    }
    let margin = margin.map_or(0, |margin| margin.len());
    lines
        .iter()
        .map(
            |line| {
                if line.text.trim_matches([' ', '\t']).is_empty() { Line::default() } else { line.slice_from(margin) }
            },
        )
        .collect()
}

/// Returns the lines of `"\n".join(lines).rstrip()`.
fn rstrip_all(mut lines: Vec<Line>) -> Vec<Line> {
    while lines.last().is_some_and(|line| line.text.chars().all(is_space)) {
        lines.pop();
    }
    if let Some(last) = lines.last_mut() {
        *last = last.rstrip();
    }
    lines
}

/// Returns the lines of `"\n".join(lines).strip()`.
fn strip_all(lines: Vec<Line>) -> Vec<Line> {
    let mut lines = rstrip_all(lines);
    let leading_blank_count = lines.iter().take_while(|line| line.text.chars().all(is_space)).count();
    lines.drain(..leading_blank_count);
    if let Some(first) = lines.first_mut() {
        *first = lstrip_line(first);
    }
    lines
}

/// This enum represents the kinds of field in `_field_types` of `sphinx.py`, in the order the parser tests them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SphinxField {
    /// This variant represents `:type`, which is a type.
    /// A type is not text.
    ParameterType,
    /// This variant represents `:param`, `:parameter`, `:arg`, `:argument`, `:key` and `:keyword`.
    Parameter,
    /// This variant represents `:vartype`, which is a type.
    AttributeType,
    /// This variant represents `:var`, `:ivar` and `:cvar`.
    Attribute,
    /// This variant represents `:raises`, `:raise`, `:except` and `:exception`.
    Exception,
    /// This variant represents `:returns` and `:return`.
    Return,
    /// This variant represents `:rtype`, which is a type.
    ReturnType,
}

/// Returns the kind of field of a line, as `_FieldType.matches` tests a prefix of the line.
fn field_of(line: &str) -> Option<SphinxField> {
    const FIELDS: &[(SphinxField, &[&str])] = &[
        (SphinxField::ParameterType, &["type"]),
        (SphinxField::Parameter, &["param", "parameter", "arg", "argument", "key", "keyword"]),
        (SphinxField::AttributeType, &["vartype"]),
        (SphinxField::Attribute, &["var", "ivar", "cvar"]),
        (SphinxField::Exception, &["raises", "raise", "except", "exception"]),
        (SphinxField::Return, &["returns", "return"]),
        (SphinxField::ReturnType, &["rtype"]),
    ];
    let rest = line.strip_prefix(':')?;
    FIELDS.iter().find(|(_, names)| names.iter().any(|name| rest.starts_with(name))).map(|(field, _)| *field)
}

/// This struct tracks parameter and attribute names already seen in a Sphinx-style docstring.
#[derive(Default)]
struct SeenFieldNames {
    parameters: BTreeSet<String>,
    attributes: BTreeSet<String>,
}

/// Ports `parse_sphinx` with its default options.
fn sphinx(lines: &[Line], collector: &mut MarkdownCollector) {
    let mut text: Vec<Line> = Vec::new();
    let mut seen_names = SeenFieldNames::default();
    let mut index = 0;
    while index < lines.len() {
        let line = &lines[index];
        match field_of(&line.text) {
            Some(field) => index = sphinx_field(field, lines, index, &mut seen_names, collector),
            None => text.push(line.clone()),
        }
        index += 1;
    }
    // `_strip_blank_lines` drops the blank lines at both ends of the text.
    while text.last().is_some_and(|line| line.text.chars().all(is_space)) {
        text.pop();
    }
    let leading_blank_count = text.iter().take_while(|line| line.text.chars().all(is_space)).count();
    text.drain(..leading_blank_count);
    collector.push_text(text);
}

/// Reads the field at `offset`, and returns the index of its last line.
/// `seen_names` contains the names that parameters and attributes already have, because the parser retains the first.
fn sphinx_field(
    field: SphinxField,
    lines: &[Line],
    offset: usize,
    seen_names: &mut SeenFieldNames,
    collector: &mut MarkdownCollector,
) -> usize {
    let block = consolidate(lines, offset);
    let joined = join(&block.lines);
    let mut colons = joined.text.match_indices(':').map(|(colon_offset, _)| colon_offset);
    let (Some(first), Some(second)) = (colons.next(), colons.next()) else {
        // `_parse_directive` fails on a field with fewer than two colons, and the parser skips it.
        collector.push_text(block.lines);
        return block.new_offset;
    };
    let directive_parts: Vec<&str> = joined.text[first + 1..second].split(' ').collect();
    let value = split(&joined.slice_from(second + 1).strip());
    let is_retained = match field {
        SphinxField::Parameter => match directive_parts.len() {
            0 | 1 => false,
            _ => seen_names.parameters.insert(directive_parts[directive_parts.len() - 1].to_string()),
        },
        SphinxField::Attribute => {
            directive_parts.len() == 2 && seen_names.attributes.insert(directive_parts[1].to_string())
        }
        SphinxField::Exception => directive_parts.len() == 2,
        SphinxField::Return => true,
        SphinxField::ParameterType | SphinxField::AttributeType => {
            if directive_parts.len() == 2 {
                push_directives_in_type_field(block.lines, collector);
                return block.new_offset;
            }
            false
        }
        SphinxField::ReturnType => {
            push_directives_in_type_field(block.lines, collector);
            return block.new_offset;
        }
    };
    if is_retained {
        collector.push_text(value);
    } else {
        // The parser skips the field, and its lines are prose.
        collector.push_text(block.lines);
    }
    block.new_offset
}

/// Adds the directives of Tersely in `lines`, the lines of a field whose value is a type, to the texts.
/// The other lines are not text.
/// A field extends to the next field, so a directive between two fields is a line of the first one.
fn push_directives_in_type_field(lines: Vec<Line>, collector: &mut MarkdownCollector) {
    for line in lines.into_iter().filter(is_tersely_directive) {
        collector.push_text(vec![line]);
    }
}

/// Ports `_consolidate_continuation_lines` of `sphinx.py`.
/// The returned `BlockLines` contains the lines of a field after `cleandoc` and the index of the last line.
fn consolidate(lines: &[Line], offset: usize) -> BlockLines {
    let mut block = vec![lstrip_line(&lines[offset])];
    let mut index = offset + 1;
    while index < lines.len() && !lines[index].text.starts_with(':') {
        block.push(lines[index].clone());
        index += 1;
    }
    BlockLines { lines: cleandoc(block), new_offset: index - 1 }
}

/// Returns `inspect.cleandoc` of the lines.
/// This function treats every `str.isspace` character as whitespace, as the documentation of `inspect.cleandoc` says.
fn cleandoc(mut lines: Vec<Line>) -> Vec<Line> {
    let margin = lines.iter().skip(1).filter(|line| !line.text.chars().all(is_space)).map(indent).min();
    for (index, line) in lines.iter_mut().enumerate() {
        if index == 0 {
            *line = lstrip_line(line);
        } else if let Some(margin) = margin {
            *line = line.drop_chars(margin);
        }
    }
    while lines.last().is_some_and(|line| line.text.is_empty()) {
        lines.pop();
    }
    let leading_empty_count = lines.iter().take_while(|line| line.text.is_empty()).count();
    lines.drain(..leading_empty_count);
    lines
}

/// Returns the lines as one line whose line feeds have no place.
fn join(lines: &[Line]) -> Line {
    let mut joined = Line::default();
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            joined.text.push('\n');
            joined.cells.push(Cell { place: None, tab: Tab::None });
        }
        joined.text.push_str(&line.text);
        joined.cells.extend(line.cells.iter().copied());
    }
    joined
}

/// Splits a line at its line feeds.
fn split(line: &Line) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut start = 0;
    for (offset, _) in line.text.match_indices('\n') {
        lines.push(line.slice(start, offset));
        start = offset + 1;
    }
    lines.push(line.slice_from(start));
    lines
}

/// Returns one text of Griffe with the place of each byte.
fn source_of(lines: &[Line]) -> Source {
    let mut source = Source::default();
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            source.text.push('\n');
            source.places.push(None);
        }
        source.text.push_str(&line.text);
        source.places.extend(line.cells.iter().map(|cell| cell.place));
    }
    source
}

#[cfg(test)]
mod tests;
