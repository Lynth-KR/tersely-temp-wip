// SPDX-License-Identifier: MIT AND BSD-2-Clause
//! This module ports `GoogleDocstring` and `NumpyDocstring` of `sphinx/ext/napoleon/docstring.py` (Sphinx 9.2.0).
//! Napoleon turns a docstring into `reStructuredText` before docutils reads it.
//! The port builds `Line` values, so each line of the result keeps the place of its text in the rows.
//! It uses the default napoleon settings: `napoleon_use_param`, `napoleon_use_rtype` and `napoleon_use_keyword`.
//! The settings that need the object of the docstring (annotations, `what`) and the type preprocessing are off.

use std::collections::VecDeque;
use std::sync::LazyLock;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use super::line::{Line, flatten, indent_chars, is_space};

/// `_directive_regex` in `napoleon/docstring.py`.
static DIRECTIVE_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A\.\. \S+::"));

/// `_google_section_regex` in `napoleon/docstring.py`.
static GOOGLE_SECTION_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A(?:\s|\w)+:\s*\z"));

/// `_google_typed_arg_regex` in `napoleon/docstring.py`.
static TYPED_ARG_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A(.+?)\(\s*(.*[^\s]+)\s*\)"));

/// `_numpy_section_regex` in `napoleon/docstring.py`.
static NUMPY_SECTION_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(r#"\A[=\-`:'"~^_*+#<>]{2,}\s*\z"#));

/// `_single_colon_regex` and `_xref_or_code_regex` in `napoleon/docstring.py` join in `colon_of`.
static XREF_OR_CODE_RE: LazyLock<FancyRegex> = LazyLock::new(|| {
    crate::extract::compile_fancy_regex(
        r"(?:(?::(?:[a-zA-Z0-9]+[\-_+:.])*[a-zA-Z0-9]+:`.+?`)|(?:``.+?``)|(?::meta .+:.*)|(?:`.+?\s*(?<!\x00)<.*?>`))",
    )
});

/// `_xref_regex` in `napoleon/docstring.py`.
static XREF_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(r"\A(?:(?::(?:[a-zA-Z0-9]+[\-_+:.])*[a-zA-Z0-9]+:)?`.+?`)"));

/// `_bullet_list_regex` in `napoleon/docstring.py`.
static BULLET_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A(?:\*|\+|-)(?:\s+\S|\s*\z)"));

/// `_enumerated_list_regex` in `napoleon/docstring.py`.
static ENUMERATED_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::extract::compile_regex(
        r"\A(?:\((?:\d+|#|[ivxlcdm]+|[IVXLCDM]+|[a-zA-Z])\)|(?:\d+|#|[ivxlcdm]+|[IVXLCDM]+|[a-zA-Z])\.)(?:\s+\S|\s*\z)",
    )
});

/// This pattern is `GoogleDocstring._name_rgx`, which napoleon compiles with `re.VERBOSE`.
static NAME_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::extract::compile_regex(
        r"\A\s*(?:(?::(?P<role>\S+):)?`(?P<name>~?[a-zA-Z0-9_.-]+)`|(?P<name2>~?[a-zA-Z0-9_.-]+))\s*",
    )
});

/// What the parse of a section of the docstring does, by the name of the section in `GoogleDocstring._sections`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Parameters,
    Admonition(&'static str),
    Attributes,
    Examples,
    KeywordArguments,
    Methods,
    Notes,
    OtherParameters,
    Receives,
    Returns,
    Raises,
    References,
    SeeAlso,
    Warns,
    Yields,
}

/// Returns the parse of the section that `name`, in lowercase, titles (`GoogleDocstring._sections`).
fn section_of(name: &str) -> Option<Section> {
    Some(match name {
        "args" | "arguments" | "parameters" => Section::Parameters,
        "attention" => Section::Admonition("attention"),
        "attributes" => Section::Attributes,
        "caution" => Section::Admonition("caution"),
        "danger" => Section::Admonition("danger"),
        "error" => Section::Admonition("error"),
        "example" | "examples" => Section::Examples,
        "hint" => Section::Admonition("hint"),
        "important" => Section::Admonition("important"),
        "keyword args" | "keyword arguments" => Section::KeywordArguments,
        "methods" => Section::Methods,
        "note" => Section::Admonition("note"),
        "notes" => Section::Notes,
        "other parameters" => Section::OtherParameters,
        "receive" | "receives" => Section::Receives,
        "return" | "returns" => Section::Returns,
        "raise" | "raises" => Section::Raises,
        "references" => Section::References,
        "see also" => Section::SeeAlso,
        "tip" => Section::Admonition("tip"),
        "todo" => Section::Admonition("todo"),
        "warning" | "warnings" => Section::Admonition("warning"),
        "warn" | "warns" => Section::Warns,
        "yield" | "yields" => Section::Yields,
        _ => return None,
    })
}

/// A field of a section: its name, its type and the lines of its description.
struct Field {
    name: String,
    kind: String,
    desc: Vec<Line>,
}

/// Converts the lines of a docstring to the lines of `reStructuredText` that napoleon gives to docutils.
/// `numpy` selects `NumpyDocstring`, and `GoogleDocstring` otherwise.
pub(super) fn convert(lines: Vec<Line>, numpy: bool) -> Vec<Line> {
    flatten(Doc::new(lines, numpy, 0).parse())
}

/// This limit stops the nesting of descriptions, which napoleon reads as docstrings of their own.
/// Python stops napoleon at its recursion limit, and a description deeper than this limit stays text.
const MAX_DEPTH: usize = 100;

/// This struct holds the state of `GoogleDocstring`, and of `NumpyDocstring` when `numpy` is true.
struct Doc {
    lines: VecDeque<Line>,
    numpy: bool,
    is_in_section: bool,
    section_indent: usize,
    depth: usize,
}

impl Doc {
    fn new(lines: Vec<Line>, numpy: bool, depth: usize) -> Self {
        // `self._lines = Deque(map(str.rstrip, lines))`.
        let lines = lines
            .into_iter()
            .map(|mut line| {
                line.text.truncate(line.text.trim_end_matches(is_space).len());
                line
            })
            .collect();
        Self { lines, numpy, is_in_section: false, section_indent: 0, depth }
    }

    /// `self._lines.get(n)`.
    fn get(&self, n: usize) -> Option<&Line> {
        self.lines.get(n)
    }

    /// `self._lines.next()`.
    fn next(&mut self) -> Line {
        self.lines.pop_front().unwrap_or_default()
    }

    /// Reads the lines of a description as a docstring of its own.
    /// This follows `self.__class__(_descs, self._config).lines()` in `_consume_field`.
    fn describe(&self, desc: Vec<Line>) -> Vec<Line> {
        if self.depth >= MAX_DEPTH {
            return desc;
        }
        Self::new(desc, self.numpy, self.depth + 1).parse()
    }

    /// `GoogleDocstring._parse`.
    fn parse(mut self) -> Vec<Line> {
        let mut parsed = self.consume_empty();
        while !self.lines.is_empty() {
            let lines = if self.is_section_header() {
                let section = self.consume_section_header();
                self.is_in_section = true;
                self.section_indent = self.current_indent(0);
                let lines = if DIRECTIVE_RE.is_match(&section.text) {
                    let mut lines = vec![section];
                    lines.extend(self.consume_to_next_section());
                    lines
                } else {
                    self.parse_section(&section)
                };
                self.is_in_section = false;
                self.section_indent = 0;
                lines
            } else if parsed.is_empty() {
                let mut lines = self.consume_contiguous();
                lines.extend(self.consume_empty());
                lines
            } else {
                self.consume_to_next_section()
            };
            parsed.extend(lines);
        }
        parsed
    }

    fn parse_section(&mut self, header: &Line) -> Vec<Line> {
        let name = header.text.to_lowercase();
        match section_of(&name) {
            Some(Section::Parameters) => {
                // Allow to declare multiple parameters at once (ex: x, y: int).
                let fields = self.consume_fields(true, false, true);
                format_docutils_params(fields, "param", "type")
            }
            Some(Section::Admonition(kind)) => {
                let lines = self.consume_to_next_section();
                format_admonition(kind, lines)
            }
            Some(Section::Attributes) => self.parse_attributes_section(),
            Some(Section::Examples) => self.parse_generic_section(&header_label(&name), header.row),
            Some(Section::KeywordArguments) => {
                let fields = self.consume_fields(true, false, false);
                format_docutils_params(fields, "keyword", "kwtype")
            }
            Some(Section::Methods) => self.parse_methods_section(),
            Some(Section::Notes) => self.parse_generic_section("Notes", header.row),
            Some(Section::OtherParameters | Section::Receives) => {
                let fields = self.consume_fields(true, false, true);
                format_docutils_params(fields, "param", "type")
            }
            Some(Section::Returns) => self.parse_returns_section(),
            Some(Section::Raises) => self.parse_raises_section(),
            Some(Section::References) => self.parse_generic_section("References", header.row),
            Some(Section::SeeAlso) => self.parse_see_also_section(),
            Some(Section::Warns) => {
                let fields = self.consume_fields(true, false, false);
                format_fields("Warns", &fields)
            }
            Some(Section::Yields) => {
                let fields = self.consume_returns_section();
                format_fields("Yields", &fields)
            }
            None => Vec::new(),
        }
    }

    fn consume_indented_block(&mut self, indent: usize) -> Vec<Line> {
        let mut lines = Vec::new();
        while !self.is_section_break() {
            let Some(line) = self.get(0) else {
                break;
            };
            if !(line.text.is_empty() || is_indented(&line.text, indent)) {
                break;
            }
            lines.push(self.next());
        }
        lines
    }

    fn consume_contiguous(&mut self) -> Vec<Line> {
        let mut lines = Vec::new();
        while self.get(0).is_some_and(|line| !line.text.is_empty()) && !self.is_section_header() {
            lines.push(self.next());
        }
        lines
    }

    fn consume_empty(&mut self) -> Vec<Line> {
        let mut lines = Vec::new();
        while self.get(0).is_some_and(|line| line.text.is_empty()) {
            lines.push(self.next());
        }
        lines
    }

    /// `GoogleDocstring._consume_field` and `NumpyDocstring._consume_field`.
    fn consume_field(&mut self, parse_type: bool, prefer_type: bool) -> Field {
        let line = self.next();
        let (mut name, mut kind, first) = if self.numpy {
            let (name, kind) = if parse_type {
                let split = partition_on_colon(&line);
                (split.before, split.after)
            } else {
                (line.text.clone(), String::new())
            };
            (name.trim().to_string(), kind.trim().to_string(), None)
        } else {
            let split = partition_on_colon(&line);
            let (mut name, mut kind) = (split.before.clone(), String::new());
            if parse_type && let Some(caps) = TYPED_ARG_RE.captures(&split.before) {
                name = caps.get(1).map_or("", |m| m.as_str()).trim().to_string();
                kind = caps.get(2).map_or("", |m| m.as_str()).to_string();
            }
            (name, kind, Some(split.after_line(&line)))
        };
        name = escape_args_and_kwargs(&name, self.numpy);
        if prefer_type && kind.is_empty() {
            std::mem::swap(&mut kind, &mut name);
        }
        let indent = indent_chars(&line.text) + 1;
        let mut desc: Vec<Line> = first.into_iter().collect();
        desc.extend(dedent(&self.consume_indented_block(indent)));
        let desc = self.describe(desc);
        Field { name, kind, desc }
    }

    fn consume_fields(&mut self, parse_type: bool, prefer_type: bool, multiple: bool) -> Vec<Field> {
        self.consume_empty();
        let mut fields = Vec::new();
        while !self.is_section_break() {
            let field = self.consume_field(parse_type, prefer_type);
            if multiple && !field.name.is_empty() {
                for name in field.name.split(',') {
                    fields.push(Field {
                        name: name.trim().to_string(),
                        kind: field.kind.clone(),
                        desc: field.desc.clone(),
                    });
                }
            } else {
                fields.push(field);
            }
        }
        fields
    }

    /// `GoogleDocstring._consume_returns_section` and the override of `NumpyDocstring`.
    fn consume_returns_section(&mut self) -> Vec<Field> {
        if self.numpy {
            return self.consume_fields(true, true, false);
        }
        let consumed = self.consume_to_next_section();
        let lines = dedent(&consumed);
        let Some(first) = lines.first() else {
            return Vec::new();
        };
        let split = partition_on_colon(first);
        let (mut kind, mut desc) = (String::new(), lines.clone());
        if split.colon {
            let after = split.after_line(first);
            desc = if after.text.is_empty() {
                lines[1..].to_vec()
            } else {
                std::iter::once(after).chain(lines[1..].iter().cloned()).collect()
            };
            kind = split.before;
        }
        let desc = self.describe(desc);
        vec![Field { name: String::new(), kind, desc }]
    }

    fn consume_section_header(&mut self) -> Line {
        let mut section = self.next();
        if self.numpy {
            if !DIRECTIVE_RE.is_match(&section.text) {
                // Consume the header underline.
                self.next();
            }
        } else if section_of(&section.text.trim_matches(':').to_lowercase()).is_some() {
            section.text = section.text.trim_matches(':').to_string();
        }
        section
    }

    fn consume_to_next_section(&mut self) -> Vec<Line> {
        self.consume_empty();
        let mut lines = Vec::new();
        while !self.is_section_break() {
            lines.push(self.next());
        }
        lines.extend(self.consume_empty());
        lines
    }

    fn current_indent(&self, peek_ahead: usize) -> usize {
        let mut at = peek_ahead;
        while let Some(line) = self.get(at) {
            if !line.text.is_empty() {
                return indent_chars(&line.text);
            }
            at += 1;
        }
        0
    }

    fn is_section_header(&self) -> bool {
        let Some(first) = self.get(0) else {
            return false;
        };
        let section = first.text.to_lowercase();
        if self.numpy {
            if section_of(&section).is_some()
                && let Some(underline) = self.get(1)
            {
                return NUMPY_SECTION_RE.is_match(&underline.text);
            }
            // `NumpyDocstring._directive_sections` is `['.. index::']`.
            return DIRECTIVE_RE.is_match(&section) && section.starts_with(".. index::");
        }
        if GOOGLE_SECTION_RE.is_match(&section) && section_of(section.trim_matches(':')).is_some() {
            let header_indent = indent_chars(&section);
            return self.current_indent(1) > header_indent;
        }
        false
    }

    fn is_section_break(&self) -> bool {
        let Some(line) = self.get(0) else {
            return true;
        };
        if self.is_section_header() {
            return true;
        }
        if self.numpy {
            let second_empty = self.get(1).is_some_and(|next| next.text.is_empty());
            if line.text.is_empty() && second_empty {
                return true;
            }
        }
        self.is_in_section && !line.text.is_empty() && !is_indented(&line.text, self.section_indent)
    }

    fn parse_attributes_section(&mut self) -> Vec<Line> {
        let mut lines = Vec::new();
        for field in self.consume_fields(true, false, false) {
            lines.push(Line::generated(format!(".. attribute:: {}", field.name)));
            lines.push(Line::generated(""));
            lines.extend(indent(&format_field("", "", &field.desc), 3));
            if !field.kind.is_empty() {
                lines.push(Line::generated(""));
                lines.extend(indent(&[Line::generated(format!(":type: {}", field.kind))], 3));
            }
            lines.push(Line::generated(""));
        }
        lines
    }

    /// `row` is the row of the section header, which the rubric takes as its origin.
    fn parse_generic_section(&mut self, label: &str, row: Option<usize>) -> Vec<Line> {
        let consumed = self.consume_to_next_section();
        let lines = dedent(&strip_empty(consumed));
        let mut header = Line::generated(format!(".. rubric:: {label}"));
        header.row = row;
        header.synth = header.text.len();
        if lines.is_empty() {
            vec![header, Line::generated("")]
        } else {
            let mut out = vec![header, Line::generated("")];
            out.extend(lines);
            out.push(Line::generated(""));
            out
        }
    }

    fn parse_methods_section(&mut self) -> Vec<Line> {
        let mut lines = Vec::new();
        for field in self.consume_fields(false, false, false) {
            lines.push(Line::generated(format!(".. method:: {}", field.name)));
            if !field.desc.is_empty() {
                lines.push(Line::generated(""));
                lines.extend(indent(&field.desc, 3));
            }
            lines.push(Line::generated(""));
        }
        lines
    }

    fn parse_raises_section(&mut self) -> Vec<Line> {
        let mut lines = Vec::new();
        for field in self.consume_fields(false, true, false) {
            let mut kind = field.kind.clone();
            if let Some(caps) = NAME_RE.captures(&kind)
                && let Some(name) = caps.name("name")
            {
                kind = name.as_str().to_string();
            } else if XREF_RE.is_match(&kind) {
                let pos = kind.find('`').map_or(0, |at| at + 1);
                kind = kind.get(pos..kind.len().saturating_sub(1)).unwrap_or("").to_string();
            }
            let kind = if kind.is_empty() { String::new() } else { format!(" {kind}") };
            let desc = strip_empty(field.desc);
            if desc.iter().any(|line| !line.text.is_empty()) {
                // One element holds the whole entry: `':raises T:' + ' ' + '\n    '.join(desc)`.
                let mut element = desc[0].prefixed(&format!(":raises{kind}: "));
                element.rest = desc[1..].iter().map(|line| line.prefixed("    ")).collect();
                lines.push(element);
            } else {
                lines.push(Line::generated(format!(":raises{kind}:")));
            }
        }
        if !lines.is_empty() {
            lines.push(Line::generated(""));
        }
        lines
    }

    fn parse_returns_section(&mut self) -> Vec<Line> {
        let fields = self.consume_returns_section();
        let multi = fields.len() > 1;
        let use_rtype = !multi;
        let mut lines: Vec<Line> = Vec::new();
        for field in &fields {
            let line = if use_rtype {
                format_field(&field.name, "", &field.desc)
            } else {
                format_field(&field.name, &field.kind, &field.desc)
            };
            if multi {
                if lines.is_empty() {
                    lines.extend(format_block(":returns: * ", &line, None));
                } else {
                    lines.extend(format_block("          * ", &line, None));
                }
            } else {
                if line.iter().any(|row| !row.text.is_empty()) {
                    lines.extend(format_block(":returns: ", &line, None));
                }
                if !field.kind.is_empty() && use_rtype {
                    lines.push(Line::generated(format!(":rtype: {}", field.kind)));
                    lines.push(Line::generated(""));
                }
            }
        }
        if lines.last().is_some_and(|last| !last.text.is_empty()) {
            lines.push(Line::generated(""));
        }
        lines
    }

    fn parse_see_also_section(&mut self) -> Vec<Line> {
        if !self.numpy {
            let lines = self.consume_to_next_section();
            return format_admonition("seealso", lines);
        }
        let lines = self.consume_to_next_section();
        match parse_numpydoc_see_also(&lines) {
            Some(out) => out,
            None => format_admonition("seealso", lines),
        }
    }
}

/// The result of `_partition_field_on_colon`, with the bytes of the line that the parts hold.
struct Partition {
    before: String,
    colon: bool,
    /// The bytes of the line from which `after` comes, without the whitespace around it.
    after_range: (usize, usize),
    after: String,
}

impl Partition {
    /// Returns `after` as a line with the place of its text in `line`.
    fn after_line(&self, line: &Line) -> Line {
        let (start, end) = self.after_range;
        let mut part = line.skip(start);
        part.text.truncate(end.saturating_sub(start).min(part.text.len()));
        part
    }
}

/// `GoogleDocstring._partition_field_on_colon`.
fn partition_on_colon(line: &Line) -> Partition {
    let text = line.text.as_str();
    let colon = colon_of(text);
    match colon {
        Some(at) => {
            let before = text[..at].trim().to_string();
            let rest = &text[at + 1..];
            let lead = rest.len() - rest.trim_start().len();
            let after = rest.trim();
            Partition {
                before,
                colon: true,
                after_range: (at + 1 + lead, at + 1 + lead + after.len()),
                after: after.to_string(),
            }
        }
        None => Partition {
            before: text.trim().to_string(),
            colon: false,
            after_range: (text.len(), text.len()),
            after: String::new(),
        },
    }
}

/// Returns the byte of the first single colon of `text` that lies outside a role, a literal and a link.
/// `_xref_or_code_regex.split` cuts `text`, and only the parts at even places count (`_partition_field_on_colon`).
pub(super) fn colon_of(text: &str) -> Option<usize> {
    let mut last = 0usize;
    for found in XREF_OR_CODE_RE.find_iter(text).flatten() {
        if let Some(at) = single_colon(&text[last..found.start()]) {
            return Some(last + at);
        }
        last = found.end();
    }
    single_colon(&text[last..]).map(|at| last + at)
}

/// Returns the byte of the first `:` in `text` that has no `:` next to it (`_single_colon_regex`).
fn single_colon(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    text.match_indices(':')
        .find(|&(at, _)| (at == 0 || bytes[at - 1] != b':') && bytes.get(at + 1) != Some(&b':'))
        .map(|(at, _)| at)
}

/// `GoogleDocstring._is_indented`.
fn is_indented(line: &str, indent: usize) -> bool {
    for (at, ch) in line.chars().enumerate() {
        if at >= indent {
            return true;
        }
        if !is_space(ch) {
            return false;
        }
    }
    false
}

/// `GoogleDocstring._dedent` with `full=False`.
fn dedent(lines: &[Line]) -> Vec<Line> {
    let min_indent =
        lines.iter().filter(|line| !line.text.is_empty()).map(|line| indent_chars(&line.text)).min().unwrap_or(0);
    lines.iter().map(|line| line.skip_chars(min_indent)).collect()
}

/// `GoogleDocstring._indent`.
fn indent(lines: &[Line], width: usize) -> Vec<Line> {
    let pad = " ".repeat(width);
    lines.iter().map(|line| line.prefixed(&pad)).collect()
}

/// `GoogleDocstring._strip_empty`.
fn strip_empty(mut lines: Vec<Line>) -> Vec<Line> {
    while lines.last().is_some_and(|line| line.text.is_empty()) {
        lines.pop();
    }
    let lead = lines.iter().take_while(|line| line.text.is_empty()).count();
    lines.drain(..lead);
    lines
}

/// `GoogleDocstring._escape_args_and_kwargs` and its override in `NumpyDocstring`.
fn escape_args_and_kwargs(name: &str, numpy: bool) -> String {
    if numpy && name.contains(", ") {
        return name.split(", ").map(|part| escape_args_and_kwargs(part, false)).collect::<Vec<_>>().join(", ");
    }
    if let Some(rest) = name.strip_prefix("**") {
        format!("\\*\\*{rest}")
    } else if let Some(rest) = name.strip_prefix('*') {
        format!("\\*{rest}")
    } else {
        name.to_string()
    }
}

/// The label that `_parse_examples_section` gives to `section`.
fn header_label(section: &str) -> String {
    match section {
        "example" => "Example".to_string(),
        "examples" => "Examples".to_string(),
        other => other.to_string(),
    }
}

/// `GoogleDocstring._is_list`.
fn is_list(lines: &[Line]) -> bool {
    let Some(first) = lines.first() else {
        return false;
    };
    if BULLET_RE.is_match(&first.text) || ENUMERATED_RE.is_match(&first.text) {
        return true;
    }
    if lines.len() < 2 || first.text.ends_with("::") {
        return false;
    }
    let indent = indent_chars(&first.text);
    let next_indent =
        lines[1..].iter().find(|line| !line.text.is_empty()).map_or(indent, |line| indent_chars(&line.text));
    next_indent > indent
}

/// `GoogleDocstring._fix_field_desc`.
fn fix_field_desc(desc: Vec<Line>) -> Vec<Line> {
    if is_list(&desc) {
        return std::iter::once(Line::generated("")).chain(desc).collect();
    }
    if desc.first().is_some_and(|first| first.text.ends_with("::")) {
        let block = &desc[1..];
        let indent_first = indent_chars(&desc[0].text);
        let block_indent = block.iter().find(|line| !line.text.is_empty()).map_or(0, |line| indent_chars(&line.text));
        if block_indent > indent_first {
            return std::iter::once(Line::generated("")).chain(desc).collect();
        }
        let mut out = vec![Line::generated(""), desc[0].clone()];
        out.extend(indent(block, 4));
        return out;
    }
    desc
}

/// `GoogleDocstring._format_admonition`.
fn format_admonition(admonition: &str, lines: Vec<Line>) -> Vec<Line> {
    let lines = strip_empty(lines);
    if lines.len() == 1 {
        vec![lines[0].trimmed().prefixed(&format!(".. {admonition}:: ")), Line::generated("")]
    } else if lines.is_empty() {
        vec![Line::generated(format!(".. {admonition}::")), Line::generated("")]
    } else {
        let mut out = vec![Line::generated(format!(".. {admonition}::")), Line::generated("")];
        out.extend(indent(&dedent(&lines), 3));
        out.push(Line::generated(""));
        out
    }
}

/// `GoogleDocstring._format_block`.
fn format_block(prefix: &str, lines: &[Line], padding: Option<&str>) -> Vec<Line> {
    if lines.is_empty() {
        return vec![Line::generated(prefix)];
    }
    let pad = padding.map_or_else(|| " ".repeat(prefix.chars().count()), ToString::to_string);
    lines
        .iter()
        .enumerate()
        .map(|(at, line)| {
            if at == 0 {
                let mut first = line.prefixed(prefix);
                first.text.truncate(first.text.trim_end().len());
                first
            } else if line.text.is_empty() {
                Line::generated("")
            } else {
                line.prefixed(&pad)
            }
        })
        .collect()
}

/// `GoogleDocstring._format_docutils_params`.
fn format_docutils_params(fields: Vec<Field>, field_role: &str, type_role: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    for field in fields {
        let desc = strip_empty(field.desc);
        if desc.iter().any(|line| !line.text.is_empty()) {
            let desc = fix_field_desc(desc);
            lines.extend(format_block(&format!(":{field_role} {}: ", field.name), &desc, None));
        } else {
            lines.push(Line::generated(format!(":{field_role} {}:", field.name)));
        }
        if !field.kind.is_empty() {
            lines.push(Line::generated(format!(":{type_role} {}: {}", field.name, field.kind)));
        }
    }
    lines.push(Line::generated(""));
    lines
}

/// `GoogleDocstring._format_field`.
fn format_field(name: &str, kind: &str, desc: &[Line]) -> Vec<Line> {
    let desc = strip_empty(desc.to_vec());
    let has_desc = desc.iter().any(|line| !line.text.is_empty());
    let separator = if has_desc { " -- " } else { "" };
    let field = if !name.is_empty() {
        if kind.is_empty() {
            format!("**{name}**{separator}")
        } else if kind.contains('`') {
            format!("**{name}** ({kind}){separator}")
        } else {
            format!("**{name}** (*{kind}*){separator}")
        }
    } else if !kind.is_empty() {
        if kind.contains('`') { format!("{kind}{separator}") } else { format!("*{kind}*{separator}") }
    } else {
        String::new()
    };
    if has_desc {
        let desc = fix_field_desc(desc);
        if desc[0].text.is_empty() {
            std::iter::once(Line::generated(field)).chain(desc).collect()
        } else {
            let mut out = vec![desc[0].prefixed(&field)];
            out.extend(desc[1..].iter().cloned());
            out
        }
    } else {
        vec![Line::generated(field)]
    }
}

/// `GoogleDocstring._format_fields`.
fn format_fields(field_type: &str, fields: &[Field]) -> Vec<Line> {
    let field_type = format!(":{}:", field_type.trim());
    let padding = " ".repeat(field_type.chars().count());
    let multi = fields.len() > 1;
    let mut lines: Vec<Line> = Vec::new();
    for field in fields {
        let line = format_field(&field.name, &field.kind, &field.desc);
        if multi {
            let prefix = if lines.is_empty() { format!("{field_type} * ") } else { format!("{padding} * ") };
            lines.extend(format_block(&prefix, &line, None));
        } else {
            lines.extend(format_block(&format!("{field_type} "), &line, None));
        }
    }
    if lines.last().is_some_and(|last| !last.text.is_empty()) {
        lines.push(Line::generated(""));
    }
    lines
}

/// `NumpyDocstring._parse_numpydoc_see_also_section`, which returns `None` where Python raises `ValueError`.
/// An item that a description follows keeps its rows in separate lines: docutils reads the same text.
fn parse_numpydoc_see_also(content: &[Line]) -> Option<Vec<Line>> {
    struct Item {
        name: String,
        role: Option<String>,
        desc: Vec<Line>,
    }
    fn parse_item_name(text: &str) -> Option<(String, Option<String>)> {
        let caps = NAME_RE.captures(text)?;
        // `groups()[1]` is the role.
        // Napoleon takes the group `name2` when there is no role, so a name in backquotes without a role is `None`.
        match caps.name("role") {
            Some(role) => Some((caps.name("name")?.as_str().to_string(), Some(role.as_str().to_string()))),
            None => Some((caps.name("name2").map_or("None", |name| name.as_str()).to_string(), None)),
        }
    }
    fn push_item(items: &mut Vec<Item>, name: Option<&str>, rest: &mut Vec<Line>) -> Option<()> {
        let Some(name) = name.filter(|name| !name.is_empty()) else {
            return Some(());
        };
        let (name, role) = parse_item_name(name)?;
        items.push(Item { name, role, desc: std::mem::take(rest) });
        Some(())
    }
    let mut items: Vec<Item> = Vec::new();
    let mut current: Option<String> = None;
    let mut rest: Vec<Line> = Vec::new();
    for line in content {
        if line.text.trim().is_empty() {
            continue;
        }
        let matched = NAME_RE.find(&line.text);
        if let Some(found) = matched.filter(|found| line.text[found.end()..].trim().starts_with(':')) {
            push_item(&mut items, current.as_deref(), &mut rest)?;
            current = Some(line.text[..found.end()].to_string());
            let tail = &line.text[found.end()..];
            let colon = tail.find(':').map_or(0, |at| at + 1);
            let desc = line.skip(found.end() + colon).trimmed();
            rest = if desc.text.is_empty() { Vec::new() } else { vec![desc] };
        } else if !line.text.starts_with(' ') {
            push_item(&mut items, current.as_deref(), &mut rest)?;
            current = None;
            if line.text.contains(',') {
                for func in line.text.split(',') {
                    if !func.trim().is_empty() {
                        push_item(&mut items, Some(func), &mut Vec::new())?;
                    }
                }
            } else if !line.text.trim().is_empty() {
                current = Some(line.text.clone());
            }
        } else if current.is_some() {
            rest.push(line.trimmed());
        }
    }
    push_item(&mut items, current.as_deref(), &mut rest)?;
    if items.is_empty() {
        return Some(Vec::new());
    }
    let mut lines: Vec<Line> = Vec::new();
    let mut last_had_desc = true;
    for item in items {
        let link = match &item.role {
            Some(role) => format!(":{role}:`{}`", item.name),
            None => format!(":py:obj:`{}`", item.name),
        };
        if !item.desc.is_empty() || last_had_desc {
            lines.push(Line::generated(""));
            lines.push(Line::generated(link));
        } else if let Some(last) = lines.last_mut() {
            last.text.push_str(", ");
            last.text.push_str(&link);
        }
        if item.desc.is_empty() {
            last_had_desc = false;
        } else {
            lines.extend(indent(&item.desc, 4));
            last_had_desc = true;
        }
    }
    lines.push(Line::generated(""));
    Some(format_admonition("seealso", lines))
}
