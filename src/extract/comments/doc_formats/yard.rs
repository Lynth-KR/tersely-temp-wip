// SPDX-License-Identifier: MIT
//! This module reads YARD doc comments in Ruby.

use std::ops::Range;
use std::sync::LazyLock;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::extract::comments::doc_formats::cmark::{Tool, body_roles};
use crate::extract::comments::doc_formats::inline::{Edit, in_span, skip_spaces, skip_word};
use crate::extract::comments::doc_formats::{DocFormat, DocStyle, Edited, Role, Row, RubyDocStyle, head_place};
use crate::extract::comments::extract::Language;
use crate::extract::text::Tags;

mod hybrid;
mod rdoc;

const TYPES_OPEN: &str = "[({<";
const TYPES_CLOSE: &str = ">})]";

/// The kind of a YARD tag name sets how the reader treats the rows of the tag.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// This variant represents a tag with types and a name, as for `param`, `attr` and the like.
    TypesAndName,
    /// This variant represents a tag with types, as for `return`, `raise` and the like.
    Types,
    /// This variant represents a tag whose text follows at once, as for `note`, `todo` and the like.
    Text,
    Option,
    /// This variant represents a tag whose value is a version, a name or a reference.
    /// These are `see`, `since`, `version`, `author`, `api` and `private`.
    /// YARD renders the text of such a tag, and Tersely reads the whole tag as markup (ADR 22, a rule of Tersely).
    Value,
    /// This variant represents the directive `parse`, whose body is code.
    Parse,
    Example,
    /// The tags of this kind hold nested tags: `attribute`, `macro` and `method`.
    Nested,
    Overload,
    /// This variant represents a directive with no body, as for `group`, `scope` and the like.
    Line,
}

impl Shape {
    fn of(name: &str) -> Option<Self> {
        match name {
            "param" | "attr" | "attr_reader" | "attr_writer" | "yieldparam" => Some(Self::TypesAndName),
            "return" | "raise" | "yield" | "yieldreturn" => Some(Self::Types),
            "abstract" | "deprecated" | "note" | "todo" => Some(Self::Text),
            "option" => Some(Self::Option),
            "see" | "since" | "version" | "author" | "api" | "private" => Some(Self::Value),
            "parse" => Some(Self::Parse),
            "example" => Some(Self::Example),
            "attribute" | "macro" | "method" => Some(Self::Nested),
            "overload" => Some(Self::Overload),
            "endgroup" | "group" | "scope" | "visibility" => Some(Self::Line),
            _ => None,
        }
    }

    /// Reports whether the tag is a directive without the `!` that marks a directive.
    fn is_old_directive(self) -> bool {
        matches!(self, Self::Nested | Self::Line)
    }
}

// `META_MATCH` in `docstring_parser.rb` has a `\w` that matches the ASCII word characters only.
static META_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A@(!)?((?:[A-Za-z0-9_]\.?)+)"));

/// Matches `\s` and `\S` of Ruby, which are ASCII only.
const SPACE: &str = r"[ \t\r\n\x0B\x0C]";
const NON_SPACE: &str = r"[^ \t\r\n\x0B\x0C]";

// `detect_reference` in `docstring_parser.rb`.
static REFERENCE_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(&format!(r"\A\(see {NON_SPACE}+{SPACE}*\)(?:{SPACE}|\z)")));

// `create_tag` in `docstring_parser.rb`.
static REF_TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::extract::compile_regex(&format!(
        r"\A{SPACE}*(?:{NON_SPACE}+{SPACE}+)?\({SPACE}*see{SPACE}+{NON_SPACE}+{SPACE}*\){SPACE}*\z"
    ))
});

// `ENCODING_LINE` and `FROZEN_STRING_LINE` in `source_parser.rb`, on the text of a comment line.
static MAGIC_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::extract::compile_regex(&format!(
        r"(?i)coding{SPACE}*[:=]{{1,2}}{SPACE}*[a-z0-9_\-]|frozen[-_]string[-_]literal:{SPACE}+(?:true|false)"
    ))
});

// `resolve_links_in_text` in `html_helper.rb` leaves `\{Name}` and `!{Name}` as text.
// So does `{|` of a block parameter.
static LINK_RE: LazyLock<FancyRegex> =
    LazyLock::new(|| crate::extract::compile_fancy_regex(r"(?<![\\!])\{(?![}|])([^\s{}]+)(?:\s+([^{}]*?\S))?\}"));

static CODE_PLUS_RE: LazyLock<FancyRegex> =
    LazyLock::new(|| crate::extract::compile_fancy_regex(r"(?<![\w+])\+(?=[^\s+])([^+\n]*?[^\s+]|[^\s+])\+(?![\w+])"));

/// This regex matches a backtick span, and a backtick without a closing one opens a span to the end of the line.
/// `UNIT_RE` in `text/mod.rs` reads a line the same way, so the text after a stray backtick stays as it is.
static SPAN_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"`[^`]*`?"));

static METHOD_NAME_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::extract::compile_regex(
        r"\A(?:[a-zA-Z_]\w*[!?=]?|\[\]=?|\*\*|[-+~]@?|[/%&|^`]|<[<=]?>?|>[>=]?|===?|=~|![~=]?)",
    )
});

static SINGLE_QUOTED_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A'.+?'"));

static DOUBLE_QUOTED_RE: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r#"\A".+?""#));

// The handlers in `lib/yard/handlers/ruby` document these statements.
// `MethodHandler` takes `def`, and `ClassHandler` and `ModuleHandler` take `class` and `module`.
// `ConstantHandler` takes `A = 1` and `A::B = 1`, and no `||=`.
// `ClassVariableHandler` takes `@@v = 1`, and `AttributeHandler` and `AliasHandler` take the rest.
// The handlers of `private`, `module_function` and `private_class_method` pass the docstring to the `def`.
// They do it in `process_decorator`.
static DEFINITION_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::extract::compile_regex(
        r"\A\s*(?:(?:(?:private|protected|public|module_function|private_class_method|public_class_method)(?:\s+|\s*\())+def\b|(?:def|class|module|attr_reader|attr_writer|attr_accessor|attr|alias_method|alias)\b|(?:::)?[A-Z]\w*(?:::[A-Z]\w*)*\s*=[^=~>]|@@\w+\s*=[^=~>])",
    )
});

// `ClassHandler` handles `class << self` and registers no docstring, and `AliasHandler` makes no object of a global.
static SINGLETON_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(r"\A\s*(?:class\s*<<|alias\s+\$)"));

// `DSLHandler` takes a call whose first argument names a method: `property :name`.
// `IGNORE_METHODS` in `dsl_handler_methods.rb` lists the calls that other handlers take.
static DSL_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::extract::compile_regex(r#"\A\s*[A-Za-z_@][\w:.@]*[?!]?(?:\s+|\s*\(\s*)(?::[A-Za-z_]|["'])"#)
});

static DSL_IGNORED_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::extract::compile_regex(
        r"\A\s*(?:alias|alias_method|autoload|attr|attr_accessor|attr_reader|attr_writer|extend|include|module_function|public|private|protected|private_constant|private_class_method|public_class_method|when|if|unless|elsif|while|until|case|return|raise|yield|require|require_relative|load|puts|print|p)\b",
    )
});

// `implicit_docstring?` in `dsl_handler_methods.rb`.
static IMPLICIT_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(r"\A@!?(?:method|attribute|overload|visibility|scope|return)\b"));

static DIRECTIVE_LINE_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(r"\A\s*#+ ?@!(?:\w\.?)+(?:\s|\z)"));

/// This struct holds where a list of types ends, and whether text comes before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TypesHead {
    has_before: bool,
    end: usize,
}

fn scan_types(text: &str, opening: &str, closing: &str) -> Option<TypesHead> {
    let mut has_before = false;
    let mut has_item = false;
    let mut level: isize = 0;
    let mut seen_space = false;
    let mut last: Option<char> = None;
    let mut index = 0usize;

    while let Some(ch) = text[index..].chars().next() {
        if ch == '"' || ch == '\'' {
            let quoted =
                if ch == '"' { DOUBLE_QUOTED_RE.find(&text[index..]) } else { SINGLE_QUOTED_RE.find(&text[index..]) };
            if let Some(m) = quoted {
                has_item = true;
                index += m.end();
                continue;
            }
        }
        if level > 0
            && ch == '#'
            && let Some(method) = METHOD_NAME_RE.find(&text[index + 1..])
        {
            has_item = true;
            index += method.end() + 1;
            continue;
        }
        if opening.contains(ch) {
            if level > 0 {
                has_item = true;
            }
            level += 1;
        } else if closing.contains(ch) {
            // The `>` of `=>`, as in `Hash{Symbol => Object}`, closes no level.
            // So the types do not end inside the braces.
            if !(last == Some('=') && ch == '>') {
                level -= 1;
            }
            if level == 0 {
                return has_item.then_some(TypesHead { has_before, end: index + ch.len_utf8() });
            }
            has_item = true;
        } else if ch == ',' && level == 1 {
            has_item = true;
        } else if !ch.is_whitespace() && level == 0 {
            if seen_space && !has_item {
                return None;
            }
            has_before = true;
        } else if (ch == ' ' || ch == '\t') && level == 0 && has_before {
            seen_space = true;
        } else if level >= 1 {
            has_item = true;
        } else if level == 0 && ch == '\n' {
            return has_item.then_some(TypesHead { has_before, end: index + ch.len_utf8() });
        }
        last = Some(ch);
        index += ch.len_utf8();
    }
    None
}

fn types_head(text: &str, named: bool) -> Option<usize> {
    let found = scan_types(text, TYPES_OPEN, TYPES_CLOSE);
    let mut offset = found.map_or(0, |head| head.end);
    if found.is_some_and(|head| head.has_before) {
        return if named { Some(skip_spaces(text, offset)) } else { None };
    }
    if named {
        offset = skip_word(text, offset);
    }
    Some(skip_spaces(text, offset))
}

fn option_head(text: &str) -> usize {
    let offset = skip_word(text, 0);
    let rest = &text[offset..];
    let found = scan_types(rest, "[{<", "]}>");
    let mut start = found.map_or(0, |head| head.end);
    if !found.is_some_and(|head| head.has_before) {
        start = skip_word(rest, start);
    }
    start = skip_spaces(rest, start);
    if rest[start..].starts_with('(')
        && let Some(head) = scan_types(&rest[start..], "(", ")")
    {
        start = skip_spaces(rest, start + head.end);
    }
    offset + start
}

fn head_offset(shape: Shape, text: &str) -> Option<usize> {
    match shape {
        Shape::TypesAndName => types_head(text, true),
        Shape::Types => types_head(text, false),
        Shape::Option => Some(option_head(text)),
        Shape::Text => Some(skip_spaces(text, 0)),
        _ => None,
    }
}

/// Matches `\s` of Ruby, which is ASCII only.
fn is_space(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\r' | '\n' | '\x0B' | '\x0C')
}

/// Returns the byte length of the whitespace that leads `text`, as `/^\s*/` of Ruby counts it.
fn lead(text: &str) -> usize {
    text.len() - text.trim_start_matches(is_space).len()
}

/// Reports whether `text` holds only whitespace, as `/^\s*$/` of Ruby does.
fn is_empty(text: &str) -> bool {
    text.chars().all(is_space)
}

/// Returns the text of `row` after the `base` bytes of indent that the region of the row has removed.
fn logical(row: &Row, base: usize) -> &str {
    &row.text[base.min(lead(&row.text))..]
}

struct MetaMatch {
    has_bang: bool,
    /// This field says whether a tag of the project has this name, so that the reader leaves the rows of the tag alone.
    project: bool,
    shape: Option<Shape>,
    end: usize,
}

/// Matches the line of a tag as `META_MATCH` in `docstring_parser.rb` does, and returns where its name ends.
fn match_meta(row: &Row, base: usize, tags: &Tags) -> Option<MetaMatch> {
    // `META_MATCH` starts with `^@`, so the tag has no indent in the text of its region.
    let start = base.min(lead(&row.text));
    let rest = &row.text[start..];
    let caps = META_RE.captures(rest)?;
    let m = caps.get(0)?;
    if !rest[m.end()..].is_empty() && !rest[m.end()..].starts_with(is_space) {
        return None;
    }
    let name = caps.get(2)?.as_str();
    Some(MetaMatch {
        has_bang: caps.get(1).is_some(),
        project: tags.contains(name),
        shape: Shape::of(name),
        end: start + m.end(),
    })
}

/// This struct holds a tag that `split` found.
/// Its rows run from `index` to `end`.
/// The rows after `index` have `orig_indent` more bytes of indent than the region.
struct TagPiece {
    index: usize,
    end: usize,
    orig_indent: usize,
    found: MetaMatch,
}

enum Piece {
    /// The row is a line of the text of the docstring.
    Text(usize),
    Tag(TagPiece),
}

/// Splits the rows of a region into the text of the docstring and its tags, as `parse_content` does.
/// A tag ends at one of three lines.
/// The first has text and less indent than the first line after the tag line.
/// The second has text and no indent, and the third is the line of the next tag.
/// Blank lines belong to the tag until then.
fn split(rows: &[Row], base: usize, tags: &Tags) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut open: Option<(MetaMatch, usize, usize)> = None;
    let mut orig_indent = 0usize;
    let mut last_indent = 0usize;
    for index in 0..=rows.len() {
        let (indent, empty) = rows.get(index).map_or((0, true), |row| {
            let text = logical(row, base);
            (lead(text), is_empty(text))
        });
        let meta = rows.get(index).and_then(|row| match_meta(row, base, tags));
        if open.is_some()
            && ((indent < orig_indent && !empty)
                || index == rows.len()
                || (indent == 0 && !empty)
                || (indent <= last_indent && meta.is_some()))
            && let Some((found, first, last)) = open.take()
        {
            pieces.push(Piece::Tag(TagPiece { index: first, end: last + 1, orig_indent, found }));
            orig_indent = 0;
        }
        if let Some(found) = meta {
            open = Some((found, index, index));
        } else if let Some((_, _, last)) = open.as_mut() {
            if indent >= orig_indent && !empty {
                if orig_indent == 0 {
                    orig_indent = indent;
                }
                *last = index;
            }
        } else if index < rows.len() {
            pieces.push(Piece::Text(index));
        }
        last_indent = indent;
    }
    pieces
}

/// This enum names the markup that YARD reads the text of a docstring in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Syntax {
    /// `HybridMarkdown` of YARD 0.9.46 reads the text, and it is the default for `rdoc` and `markdown`.
    Hybrid,
    /// The text is `RDoc`, which `RDoc::Markup::Parser` parses.
    Rdoc,
    /// The text is Markdown of a CommonMark provider, which `pulldown-cmark` parses.
    Markdown,
}

/// This struct is a line of the text that a tool parses, and where it comes from.
#[derive(Clone, Copy)]
struct Line {
    row: usize,
    /// The line is the text of the row from this byte, because the parse of YARD has removed the bytes before.
    skip: usize,
    /// This field says whether the line is the first one of the description of a tag, which follows the head.
    head: bool,
}

impl Line {
    fn text(self, rows: &[Row]) -> &str {
        let text = &rows[self.row].text;
        &text[text.floor_char_boundary(self.skip)..]
    }
}

/// Removes the whitespace that `String#strip` removes from the start of the text of the lines.
fn strip(rows: &[Row], lines: &mut Vec<Line>) {
    while let Some(first) = lines.first_mut() {
        let text = first.text(rows);
        if is_empty(text) {
            lines.remove(0);
            continue;
        }
        first.skip += lead(text);
        return;
    }
}

/// Gives the marks that the parser of the markup gives the text of the lines.
fn marks_of(rows: &[Row], lines: &[Line], syntax: Syntax) -> Vec<Option<rdoc::Mark>> {
    if syntax != Syntax::Markdown {
        let texts: Vec<&str> = lines.iter().map(|line| line.text(rows)).collect();
        return if syntax == Syntax::Hybrid { hybrid::marks(&texts) } else { rdoc::marks(&texts) };
    }
    let text: Vec<Row> = lines
        .iter()
        .map(|line| Row::new(rows[line.row].number, line.text(rows).to_string(), Vec::new(), "#"))
        .collect();
    body_roles(&text, Tool::Yard)
        .into_iter()
        .map(|role| match role {
            Some(Role::Code) => Some(rdoc::Mark::Verbatim),
            Some(Role::Markup) => Some(rdoc::Mark::Syntax),
            _ => None,
        })
        .collect()
}

/// Decides the rows of the lines with the marks that the parser of `RDoc` gives their text.
/// `tagged` says that the lines are the description of a tag.
fn apply(rows: &mut [Row], lines: &[Line], tagged: bool, syntax: Syntax) {
    let marks = marks_of(rows, lines, syntax);
    for (line, mark) in lines.iter().zip(marks) {
        let skip = line.skip.min(rows[line.row].text.len());
        let row = &mut rows[line.row];
        let blank = is_empty(&row.text[skip..]);
        match mark {
            Some(rdoc::Mark::Verbatim) => row.code(),
            Some(rdoc::Mark::Syntax) if tagged => row.tag_markup(),
            Some(rdoc::Mark::Syntax) => row.markup(),
            Some(rdoc::Mark::Heading(start)) if line.head => row.prose_from(skip + start, true),
            // ADR 22 of Tersely: a title that the tool renders is prose, and Markdown reads it as a heading.
            Some(rdoc::Mark::Heading(start)) => {
                retitle(row, skip + start);
                if tagged {
                    row.tag_continuation();
                }
            }
            Some(rdoc::Mark::Label(start)) => {
                // The label is the term of a definition list, as the head of a tag is the name of its tag.
                if is_empty(&row.text[(skip + start).min(row.text.len())..]) {
                    if tagged { row.tag_markup() } else { row.markup() }
                } else {
                    row.prose_from(skip + start, tagged);
                }
            }
            None if line.head => row.head_at(skip),
            None if blank => {}
            None if tagged => row.tag_continuation(),
            None if lead(&row.text) > 0 => row.prose(),
            None => {}
        }
    }
}

/// Reads the text of a docstring, which is the lines of a region outside its tags.
fn read_text(rows: &mut [Row], mut lines: Vec<Line>, syntax: Syntax) {
    strip(rows, &mut lines);
    // `detect_reference` in `docstring_parser.rb` takes a docstring that opens with `(see Name)` for a reference.
    if let Some(first) = lines.first_mut()
        && let Some(found) = REFERENCE_RE.find(first.text(rows))
    {
        let row = first.row;
        first.skip += found.end();
        if is_empty(first.text(rows)) {
            rows[row].markup();
            lines.remove(0);
        } else {
            strip(rows, &mut lines);
            apply(rows, &lines, false, syntax);
            if let Some(first) = lines.first() {
                rows[first.row].prose_from(first.skip, false);
            }
            return;
        }
    }
    apply(rows, &lines, false, syntax);
}

/// Reads the rows of a region, which is a docstring with tags, as `parse_content` of YARD does.
/// `base` is the indent that the region has removed from its rows.
fn read_region(rows: &mut [Row], base: usize, tags: &Tags, syntax: Syntax) {
    let mut text = Vec::new();
    for piece in split(rows, base, tags) {
        match piece {
            Piece::Text(row) => text.push(Line { row, skip: base.min(lead(&rows[row].text)), head: false }),
            Piece::Tag(tag) => read_tag(rows, base, &tag, tags, syntax),
        }
    }
    read_text(rows, text, syntax);
}

/// Decides every row of a tag as markup, because YARD drops the tag.
fn drop_tag(rows: &mut [Row], tag: &TagPiece) {
    for row in &mut rows[tag.index..tag.end] {
        row.tag_markup();
    }
}

/// Reads a tag that holds a description, and gives the rows of the head markup and the rows of the text prose.
fn read_described(rows: &mut [Row], base: usize, tag: &TagPiece, shape: Shape, syntax: Syntax) {
    let (index, end) = (tag.index, tag.end);
    let first = rows[index].text[tag.found.end..].trim_start_matches(is_space);
    let tag_end = rows[index].text.len() - first.len();
    let Some((last, column)) = head_place(rows, index, end, tag_end, |text| head_offset(shape, text)) else {
        // `parse_tag_with_types` raises `TagFormatError`, and `create_tag` drops the tag.
        drop_tag(rows, tag);
        return;
    };
    let mut buf = vec![&rows[index].text[tag.found.end..]];
    buf.extend(rows[index + 1..end].iter().map(|row| logical(row, base + tag.orig_indent)));
    if REF_TAG_RE.is_match(&buf.join("\n")) {
        // `create_tag` turns a text like `(see Name)` into a reference to another tag.
        drop_tag(rows, tag);
        return;
    }
    for row in &mut rows[index..last] {
        row.tag_markup();
    }
    let skip = base + tag.orig_indent;
    let mut lines: Vec<Line> =
        (last + 1..end).map(|row| Line { row, skip: skip.min(lead(&rows[row].text)), head: false }).collect();
    if is_empty(&rows[last].text[column..]) {
        rows[last].tag_markup();
        strip(rows, &mut lines);
    } else {
        // The first line of the description has no indent, because `parse_tag` strips the text of the tag.
        lines.insert(0, Line { row: last, skip: column, head: true });
    }
    apply(rows, &lines, true, syntax);
}

/// Makes the text of `row` from byte `from` a Markdown heading, so that a rendered title is a heading.
/// The title of `@example` starts after the name of the tag, because `example.erb` shows it as text.
fn retitle(row: &mut Row, from: usize) {
    let rest = row.text[from..].trim_start_matches(is_space);
    let start = row.text.len() - rest.len();
    let title = rest.trim_end_matches(is_space);
    if title.is_empty() {
        row.tag_markup();
        return;
    }
    let mut edit = Edit::new(&row.text, &row.columns);
    edit.put("# ", None);
    edit.drop(start);
    edit.keep(start + title.len());
    edit.drop(row.text.len());
    if let Some((text, columns)) = edit.done() {
        row.text = text;
        row.columns = columns;
    }
    row.prose_from(0, false);
}

/// Reads the rows of the tag `tag` of a region.
fn read_tag(rows: &mut [Row], base: usize, tag: &TagPiece, tags: &Tags, syntax: Syntax) {
    let found = &tag.found;
    if found.project {
        return;
    }
    let (index, end) = (tag.index, tag.end);
    let directive = found.has_bang || found.shape.is_some_and(Shape::is_old_directive);
    match found.shape {
        Some(Shape::Parse) if found.has_bang => {
            for later in &mut rows[index..end] {
                later.code();
            }
        }
        Some(Shape::Example) if !directive => {
            // `example.erb` shows the title as text and the rest of the tag as code.
            retitle(&mut rows[index], found.end);
            for later in &mut rows[index + 1..end] {
                later.code();
            }
        }
        Some(shape @ (Shape::Nested | Shape::Overload)) => {
            // The text of the tag is a docstring of its own, after the signature on the line of the tag.
            // `use_indented_text` of `MethodDirective` and `OverloadTag#parse_tag` parse it again.
            rows[index].tag_markup();
            // `OverloadTag#parse_tag` takes the width of the leading whitespace of its text.
            // That width counts the newline of a blank line after the signature.
            // Each line loses that many bytes of indent.
            let blank = shape == Shape::Overload && rows.get(index + 1).is_some_and(|row| is_empty(&row.text));
            read_region(
                &mut rows[index + 1..end],
                base + tag.orig_indent + usize::from(blank && index + 1 < end),
                tags,
                syntax,
            );
        }
        // ADR 22 of Tersely, not a rule of YARD: the value of such a tag is no prose, though the templates show it.
        Some(Shape::Line | Shape::Value) => drop_tag(rows, tag),
        Some(shape) if !directive => read_described(rows, base, tag, shape, syntax),
        // `create_tag` and `create_directive` drop a tag or a directive that the library does not know.
        _ => drop_tag(rows, tag),
    }
}

/// Classifies each row of a YARD doc comment as prose, markup, or code, with the text read in `syntax`.
fn read_yard_as(rows: &mut [Row], tags: &Tags, syntax: Syntax) {
    // `on_comment` in `ruby_parser.rb` takes these lines at the start of a file for no comment.
    let magic = rows.iter().take_while(|row| is_magic(&row.text)).count();
    for row in &mut rows[..magic] {
        row.markup();
    }
    read_region(&mut rows[magic..], 0, tags, syntax);
}

/// This enum holds the edits of `clean_yard`.
enum YardEdit {
    /// This edit drops the bytes of the range.
    Drop(Range<usize>),
    /// This edit turns the byte at the index into a backtick.
    Tick(usize),
}

impl YardEdit {
    /// Orders the edits by place, and a drop before a tick at the same place.
    fn key(&self) -> (usize, bool) {
        match self {
            Self::Drop(range) => (range.start, false),
            Self::Tick(at) => (*at, true),
        }
    }
}

/// Rewrites YARD `{Name}`, `{Name text}`, and `+code+` inline spans into Markdown spans.
fn clean_yard(text: &str, columns: &[Option<u32>]) -> Option<Edited> {
    let spans: Vec<(usize, usize)> = SPAN_RE.find_iter(text).map(|m| (m.start(), m.end())).collect();
    let mut edits: Vec<YardEdit> = Vec::new();
    for caps in LINK_RE.captures_iter(text).flatten() {
        let Some(m) = caps.get(0) else {
            continue;
        };
        if in_span(&spans, m.start()) {
            continue;
        }
        if let Some(label) = caps.get(2) {
            edits.push(YardEdit::Drop(m.start()..label.start()));
            edits.push(YardEdit::Drop(m.end() - 1..m.end()));
        } else {
            edits.push(YardEdit::Tick(m.start()));
            edits.push(YardEdit::Tick(m.end() - 1));
        }
    }
    for m in CODE_PLUS_RE.find_iter(text).flatten() {
        if !in_span(&spans, m.start()) {
            edits.push(YardEdit::Tick(m.start()));
            edits.push(YardEdit::Tick(m.end() - 1));
        }
    }
    // A link and a `+code+` span can overlap, and a dropped character stays dropped.
    edits.sort_by_key(YardEdit::key);
    let mut edit = Edit::new(text, columns);
    for item in edits {
        match item {
            YardEdit::Drop(range) => {
                edit.keep(range.start);
                edit.drop(range.end);
            }
            YardEdit::Tick(at) if at >= edit.cursor() => edit.swap(at, "`"),
            YardEdit::Tick(_) => {}
        }
    }
    edit.done()
}

/// Returns the text of the comment on `line`, as `on_comment` in `ruby_parser.rb` strips the `#` signs and a space.
fn comment_text(line: &str) -> Option<&str> {
    let rest = line.trim_start().strip_prefix('#')?;
    let rest = rest.trim_start_matches('#');
    Some(rest.strip_prefix(is_space).unwrap_or(rest))
}

/// Reports whether the comment text is an encoding line or a frozen string line.
fn is_magic(text: &str) -> bool {
    MAGIC_RE.is_match(text)
}

/// Reports whether the source line is a line that YARD takes for no comment at the start of a file.
/// `SHEBANG_LINE` in `source_parser.rb` needs the `!` right after the `#`, which the text of a row does not show.
fn is_magic_line(line: &str) -> bool {
    line.trim_start().strip_prefix("#!").is_some_and(|rest| !rest.starts_with(is_space) && !rest.is_empty())
        || comment_text(line).is_some_and(is_magic)
}

/// Reports whether only lines of magic comments and blank lines come before the line `number` (counted from 1).
fn opens_file(lines: &[String], number: usize) -> bool {
    lines[..number.saturating_sub(1).min(lines.len())].iter().all(|line| line.trim().is_empty() || is_magic_line(line))
}

/// Reports whether the code that follows the comment is a statement that a handler of YARD documents.
fn documents_code(code: &str, comment: &[&str]) -> bool {
    if SINGLETON_RE.is_match(code) {
        return false;
    }
    if DEFINITION_RE.is_match(code) {
        return true;
    }
    // `DSLHandlerMethods#handle_comments` registers a method for the other calls, when the comment asks for it.
    let asks = comment.first().is_some_and(|line| line.trim_start().starts_with("##"))
        || comment.iter().any(|line| comment_text(line).is_some_and(|text| IMPLICIT_TAG_RE.is_match(text)));
    asks && DSL_RE.is_match(code) && !DSL_IGNORED_RE.is_match(code)
}

/// Reports whether a Ruby comment block belongs to YARD before a definition or holds a directive.
fn matches_block(lines: &[String], block: &[usize]) -> bool {
    let Some(first_line) = block.first().and_then(|&number| number.checked_sub(1)).and_then(|idx| lines.get(idx))
    else {
        return false;
    };
    if !first_line.trim_start().starts_with('#') {
        return false;
    }
    let comment: Vec<&str> = block
        .iter()
        .filter_map(|&number| number.checked_sub(1).and_then(|idx| lines.get(idx)))
        .map(String::as_str)
        .collect();
    // `add_comment` in `ruby_parser.rb` takes a comment that ends with a line `#-` for no docstring.
    if comment.last().is_some_and(|line| line.trim() == "#-") {
        return false;
    }
    if comment.first().is_some_and(|line| is_magic_line(line))
        && block.first().is_some_and(|&number| opens_file(lines, number))
    {
        return true;
    }
    if comment.iter().any(|line| DIRECTIVE_LINE_RE.is_match(line)) {
        return true;
    }
    let Some(&last) = block.last() else {
        return false;
    };
    let mut below = last;
    // `insert_comments` in `ruby_parser.rb` looks for the comment of a statement on the two lines above it.
    // So one blank line can stand between them.
    if let Some(line) = lines.get(below)
        && line.trim().is_empty()
    {
        below += 1;
    }
    lines.get(below).is_some_and(|code| documents_code(code, &comment))
}

pub(crate) struct Yard;

impl DocFormat for Yard {
    fn languages(&self) -> &'static [Language] {
        &[Language::Ruby]
    }

    fn markers(&self) -> &'static [&'static str] {
        &["#", "##"]
    }

    /// `on_comment` in `ruby_parser.rb` joins the lines of `#` signs that start in one column.
    /// A line of `###` or more stays a block of its own, because it is mostly a banner.
    fn joins(&self, first: &str, marker: &str, _style: DocStyle) -> bool {
        matches!(first, "#" | "##") && matches!(marker, "#" | "##")
    }

    fn matches(&self, _style: DocStyle, lines: &[String], block: &[usize]) -> bool {
        matches_block(lines, block)
    }

    fn dedent(&self) -> bool {
        true
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, style: DocStyle) {
        let syntax = match style.ruby_doc {
            RubyDocStyle::Yard => Syntax::Hybrid,
            RubyDocStyle::YardRdoc => Syntax::Rdoc,
            RubyDocStyle::YardMarkdown => Syntax::Markdown,
        };
        read_yard_as(rows, tags, syntax);
    }

    fn clean(&self, text: &str, columns: &[Option<u32>]) -> Option<Edited> {
        clean_yard(text, columns)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;
    use crate::extract::comments::classify::{Classified, NotProseReason, classify, mark_code, own_code_lines};
    use crate::extract::comments::doc_formats::Role;
    use crate::extract::comments::doc_formats::testing::applied;
    use crate::extract::comments::extract::{comments_of, language_of};
    use crate::extract::document::places_of;

    fn row(number: usize, text: &str) -> Row {
        let cols = places_of(text, 0);
        Row::new(number, text.to_string(), cols, "#")
    }

    /// Reads `texts` as a YARD docstring, and returns `p` for a prose row, `c` for code, `m` for markup, `-` for blank.
    fn roles(texts: &[&str]) -> String {
        let mut rows: Vec<Row> = texts.iter().enumerate().map(|(index, text)| row(index + 1, text)).collect();
        read_yard(&mut rows, &Tags::default());
        rows.iter()
            .map(|row| match row.role {
                _ if is_empty(&row.text) => '-',
                Some(Role::Code) => 'c',
                Some(Role::Markup) => 'm',
                Some(Role::Prose) | None => 'p',
            })
            .collect()
    }

    // The cases of `roles` ran on YARD 0.9.46 with rdoc 6.6.3.1.
    // The string of each case shows what the tool renders: a verbatim block for `c`, text for `p`, and `m` for a drop.
    // Each test line had a closing word, and `YARD::Registry` with `RDoc::Markup::Parser.parse` said where it went.

    fn rdoc_style() -> DocStyle {
        DocStyle { ruby_doc: RubyDocStyle::YardRdoc, ..DocStyle::default() }
    }

    fn read_yard(rows: &mut [Row], tags: &Tags) {
        read_yard_as(rows, tags, Syntax::Rdoc);
    }

    #[test]
    fn reads_yard_tags_directives_nested_regions_and_code() {
        let tags = Tags::default();
        let mut rows = vec![
            row(1, "Does a thing."),
            row(2, "@param opts [Hash{Symbol => Object}, nil] The options."),
            row(3, "@option opts [Boolean] :ssl (true) Whether to use SSL."),
            row(4, "@example Using it"),
            row(5, "  client.get(url)"),
            row(6, "@overload get(url)"),
            row(7, "  Gets the page."),
            row(8, "  @return [String] The text."),
            row(9, "@!parse [ruby]"),
            row(10, "  attr_reader :name"),
            row(11, "@!group Reading"),
        ];
        read_yard(&mut rows, &tags);

        assert_eq!(rows[1].role, Some(Role::Prose));
        assert_eq!(&rows[1].text[rows[1].start..], "The options.");
        assert_eq!(rows[2].role, Some(Role::Prose));
        assert_eq!(&rows[2].text[rows[2].start..], "Whether to use SSL.");

        // `example.erb` shows the title as text and the rest of the tag as code.
        assert_eq!(rows[3].role, Some(Role::Prose));
        // The title becomes a Markdown heading, and the columns keep the place of the title.
        assert_eq!(&rows[3].text[rows[3].start..], "# Using it");
        assert_eq!(rows[4].role, Some(Role::Code));

        assert_eq!(rows[5].role, Some(Role::Markup));
        assert_eq!(rows[6].role, Some(Role::Prose));
        assert_eq!(rows[7].role, Some(Role::Prose));
        assert_eq!(&rows[7].text[rows[7].start..], "The text.");

        assert_eq!(rows[8].role, Some(Role::Code));
        assert_eq!(rows[9].role, Some(Role::Code));
        assert_eq!(rows[10].role, Some(Role::Markup));
    }

    #[test]
    fn an_indented_first_row_has_no_indent_and_the_next_row_is_verbatim() {
        // `parse` of `docstring_parser.rb` strips the text, so the first row loses its indent, and the second keeps it.
        // `parse` of `rdoc/markup/parser.rb` reads a token in a column right of the indent as `build_verbatim`.
        assert_eq!(roles(&["  Indented first.", "  second."]), "pc");
        assert_eq!(roles(&["  Indented first.", "second."]), "pp");
    }

    #[test]
    fn a_row_right_of_a_paragraph_row_is_verbatim_even_without_a_blank_row() {
        // `build_paragraph` ends at a token in another column, and `parse` makes `build_verbatim` of it.
        assert_eq!(roles(&["Para.", "  more.", "Para again."]), "pcp");
        assert_eq!(roles(&["Does it:", "  f(1)", "", "Then it ends."]), "pc-p");
    }

    #[test]
    fn rdoc_has_no_fences_and_no_tab_stops() {
        // The `tokenize` method of the parser has no fence token, and a tab opens a `:TEXT` token in column 0.
        assert_eq!(roles(&["```ruby", "f(1)", "```"]), "ppp");
        assert_eq!(roles(&["\tcode", "\tmore"]), "pp");
    }

    #[test]
    fn a_list_item_sets_the_column_of_the_verbatim_text_after_it() {
        // `build_list` reads the item with `parse(list_item, column)`, where `column` is the one of its text.
        assert_eq!(roles(&["* one", "  two", "    three", "* four"]), "ppcp");
        assert_eq!(roles(&["- one thing", "", "    and its second paragraph."]), "p-c");
        // The label `[term]` has its text in column 7, so a row in column 2 is right of the list.
        assert_eq!(roles(&["[term] text", "  more"]), "pc");
    }

    #[test]
    fn a_heading_a_rule_and_a_block_quote_are_syntax() {
        // `build_heading` takes the text after `=`, `parse` makes a `Rule` of `---`, and `>>>` opens a `BlockQuote`.
        let mut rows = vec![row(1, "== Title"), row(2, "text"), row(3, "---"), row(4, ">>>"), row(5, "quoted")];
        read_yard(&mut rows, &Tags::default());
        assert_eq!(rows[0].role, Some(Role::Prose));
        // ADR 22 turns a rendered title into a Markdown heading.
        assert_eq!(&rows[0].text[rows[0].start..], "# Title");
        assert_eq!(rows[1].role, None);
        assert_eq!(rows[2].role, Some(Role::Markup));
        assert_eq!(rows[3].role, Some(Role::Markup));
        assert_eq!(rows[4].role, None);
    }

    #[test]
    fn a_row_deeper_than_the_first_row_of_a_tag_is_verbatim() {
        // `parse_content` removes the indent of the first line after the tag line from each line.
        // The description is `RDoc` text, so a deeper line is verbatim.
        assert_eq!(roles(&["@param x [Integer] A number.", "  line two", "    line three"]), "ppc");
        assert_eq!(roles(&["@note A note:", "  ```ruby", "  f(1)", "  ```", "  Then it ends."]), "ppppp");
    }

    #[test]
    fn the_title_of_an_example_is_text_and_the_body_is_code() {
        // `example.erb` shows `tag.name` with `htmlify_line` and `tag.text` in a `pre`.
        assert_eq!(roles(&["@example A title", "  code", "", "  more"]), "pc-c");
        assert_eq!(roles(&["@example", "  code"]), "mc");
    }

    #[test]
    fn a_tag_that_yard_drops_is_markup_in_each_of_its_rows() {
        // `create_tag` warns about an unknown tag and drops it, and about a `TagFormatError`.
        // A text of the form `(see Name)` makes a `RefTagList` with no text.
        assert_eq!(roles(&["@foo bar", "  more", "Text."]), "mmp");
        assert_eq!(roles(&["@return Foo[Bar] text", "  more"]), "mm");
        assert_eq!(roles(&["@param x (see #y)", "@!param x y"]), "mm");
        // `\w` of Ruby matches the ASCII word characters only, so `@\u{e9}` is no tag.
        assert_eq!(roles(&["@\u{e9} Text."]), "p");
    }

    #[test]
    fn the_markdown_style_reads_the_body_and_each_tag_as_markdown() {
        // `HybridMarkdown` is the provider of `markdown` in `MARKUP_PROVIDERS`, and `Tool::Yard` follows it.
        let markdown = |texts: &[&str]| -> String {
            let mut rows: Vec<Row> = texts.iter().enumerate().map(|(index, text)| row(index + 1, text)).collect();
            read_yard_as(&mut rows, &Tags::default(), Syntax::Markdown);
            rows.iter()
                .map(|row| match row.role {
                    _ if is_empty(&row.text) => '-',
                    Some(Role::Code) => 'c',
                    Some(Role::Markup) => 'm',
                    Some(Role::Prose) | None => 'p',
                })
                .collect()
        };
        // A fence is code, and an indented row after a paragraph row continues it.
        assert_eq!(markdown(&["```ruby", "f(1)", "```", "Text.", "  more."]), "cccpp");
        assert_eq!(markdown(&["Text:", "", "    f(1)"]), "p-c");
        // The description of a tag is Markdown too.
        assert_eq!(markdown(&["@note A note:", "  ```ruby", "  f(1)", "  ```", "  Then it ends."]), "pcccp");
        assert_eq!(roles(&["@note A note:", "  ```ruby", "  f(1)", "  ```", "  Then it ends."]), "ppppp");
    }

    #[test]
    fn the_value_of_a_tag_is_markup_though_yard_shows_it() {
        // `tag.erb` shows the text of each tag that `parse_tag` makes with `htmlify_line`.
        // ADR 22 of Tersely, not YARD, makes the value of these tags markup.
        assert_eq!(roles(&["@since 1.0", "@author A. Name", "@see Foo#bar x", "@api private", "@private"]), "mmmmm");
    }

    #[test]
    fn a_docstring_that_opens_with_a_reference_has_no_text_of_its_own() {
        // `detect_reference` in `docstring_parser.rb`.
        assert_eq!(roles(&["(see Foo#bar)"]), "m");
        assert_eq!(roles(&["(see Foo#bar) Text.", "more"]), "pp");
        assert_eq!(roles(&["(see Foo#bar", "Text."]), "pp");
    }

    #[test]
    fn an_overload_counts_the_newline_of_a_blank_row_in_the_indent_that_it_removes() {
        // `OverloadTag#parse_tag` takes `numspaces` from `\A(\s*)`, which holds the newline of the blank row.
        // It removes that many spaces from each line, so the row with one space more is flush with the margin.
        assert_eq!(roles(&["@overload run(x)", "", " Gets the page.", "  second."]), "m-pp");
        assert_eq!(roles(&["@overload run(x)", " Gets the page.", "   second."]), "mpc");
    }

    #[test]
    fn the_lines_of_a_tag_end_at_a_line_with_less_indent() {
        // `parse_content` ends the tag at a line that is no blank and has less indent than the first line of the tag.
        assert_eq!(roles(&["Text.", "@note A note.", "  more note.", " Text after."]), "pppc");
        assert_eq!(roles(&["@note A note.", "", "Text after."]), "p-p");
    }

    #[test]
    fn the_magic_comments_at_the_start_of_a_file_are_no_docstring() {
        // `on_comment` in `ruby_parser.rb` does not take these lines for a comment.
        assert_eq!(roles(&["frozen_string_literal: true", "Does it."]), "mp");
        assert_eq!(roles(&["-*- coding: utf-8 -*-", "frozen-string-literal: false", "Does it."]), "mmp");
        assert_eq!(roles(&["Does it.", "frozen_string_literal: true"]), "pp");
        let lines: Vec<String> = ["# frozen_string_literal: true", "class A; end"].map(ToString::to_string).to_vec();
        assert!(matches_block(&lines, &[1]));
        // A shebang has the `!` right after the `#`, and the text of a row does not tell that from `# !`.
        let lines: Vec<String> = ["#!/usr/bin/env ruby", "class A; end"].map(ToString::to_string).to_vec();
        assert!(matches_block(&lines, &[1]));
        let lines: Vec<String> = ["# !important", "x = 1"].map(ToString::to_string).to_vec();
        assert!(!matches_block(&lines, &[1]));
    }

    #[test]
    fn cleans_yard_links_and_plus_code_with_unicode_columns() {
        let line = "See \u{03b1} {Client#get} and {Server the \u{03b2} server} or +foo_bar+ or `baz`, 2+3+4.";
        let cols = places_of(line, 0);
        let (cleaned, out_cols) = applied(clean_yard, line, &cols);
        assert_eq!(cleaned, "See \u{03b1} `Client#get` and the \u{03b2} server or `foo_bar` or `baz`, 2+3+4.");
        assert_eq!(out_cols.len(), cleaned.len());
    }

    #[test]
    fn matches_yard_blocks_before_definitions_or_with_directives() {
        let lines_def = vec!["# Does it.".to_string(), String::new(), "private def f; end".to_string()];
        assert!(matches_block(&lines_def, &[1]));

        let lines_dir = vec!["# @!group Reading".to_string(), "x = 1".to_string()];
        assert!(matches_block(&lines_dir, &[1]));

        let lines_plain = vec!["# Just a comment.".to_string(), "x = 1".to_string()];
        assert!(!matches_block(&lines_plain, &[1]));
    }

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn read(text: &str, tags: &Tags, style: DocStyle) -> Result<Classified, Box<dyn std::error::Error>> {
        let mut comments = comments_of("a.rb", text).ok_or("missing comments")?;
        let lines: Vec<String> = text.lines().map(ToString::to_string).collect();
        let language = language_of("a.rb");
        let own = own_code_lines(&lines, &comments, language, style);
        mark_code(&mut comments, &own);
        Ok(classify(&lines, &comments, &BTreeSet::new(), tags, language, style))
    }

    fn prose_of(text: &str, tags: &Tags, style: DocStyle) -> Result<Vec<String>, Box<dyn std::error::Error>> {
        Ok(read(text, tags, style)?.segments.iter().map(|segment| segment.text().trim().to_string()).collect())
    }

    fn tags(line: &[&str], paragraph: &[&str]) -> Tags {
        Tags::new(line.iter().copied(), paragraph.iter().copied())
    }

    fn owned(items: &[&str]) -> Vec<String> {
        items.iter().map(ToString::to_string).collect()
    }

    fn doc(body: &str) -> String {
        let mut out = String::from("# Does a thing.\n#\n");
        for line in body.split('\n') {
            out.push_str(&format!("# {line}\n").replace("# \n", "#\n"));
        }
        out.push_str("def f; end\n");
        out
    }

    #[test]
    fn the_head_of_each_tag_is_not_prose_and_the_description_is() -> TestResult {
        let heads = [
            ("@param url [String] ", "The URL of the request."),
            ("@param [Integer] timeout ", "The time of the request."),
            ("@param opts [Hash{Symbol => Object}, nil] ", "The options of the request."),
            ("@param [Array<String>, nil] names ", "The names of the request."),
            ("@param name ", "The name."),
            ("@option opts [Boolean] :ssl (true) ", "Whether to use SSL."),
            ("@option opts [String] :name ", "The name."),
            ("@return [Array<String>] ", "The lines."),
            ("@return [Hash{Symbol => String}, nil] ", "The map."),
            ("@return ", "The lines."),
            ("@raise [ArgumentError] ", "If the value is no number."),
            ("@yield [name, value] ", "Gives each pair."),
            ("@yieldparam [String] name ", "The name of the pair."),
            ("@yieldreturn [Boolean] ", "Whether to go on."),
            ("@note ", "This is a note."),
            ("@todo ", "Do the thing."),
            ("@deprecated ", "Use another method."),
            ("@abstract ", "Subclasses implement it."),
            ("@attr [String] name ", "The name."),
        ];
        for (head, description) in heads {
            let text = doc(&format!("{head}{description}"));
            assert_eq!(
                prose_of(&text, &Tags::default(), DocStyle::default())?,
                owned(&["Does a thing.", description]),
                "{head}"
            );
        }
        Ok(())
    }

    #[test]
    fn a_tag_without_text_is_no_prose() -> TestResult {
        let text = doc("@return [Boolean]\n@raise [ArgumentError]\n@private");
        assert_eq!(prose_of(&text, &Tags::default(), DocStyle::default())?, owned(&["Does a thing."]));
        Ok(())
    }

    #[test]
    fn a_tag_goes_over_its_indented_lines() -> TestResult {
        let tags = Tags::default();
        let text = doc("@param url [String] The URL of\n  the request.\n@return [String] The text of\n  the response.");
        assert_eq!(
            prose_of(&text, &tags, DocStyle::default())?,
            owned(&["Does a thing.", "The URL of\nthe request.", "The text of\nthe response."])
        );
        let text = doc("@param url [String]\n  The URL of the request.");
        assert_eq!(prose_of(&text, &tags, DocStyle::default())?, owned(&["Does a thing.", "The URL of the request."]));
        // The head has no types here, because `extract_types_and_name_from_text` ends at the newline of the name.
        // RDoc reads the text `[String] The URL of the request.` as an item with the label `[String]`.
        let text = doc("@param url\n  [String] The URL of the request.");
        assert_eq!(prose_of(&text, &tags, rdoc_style())?, owned(&["Does a thing.", "The URL of the request."]));
        // `HybridMarkdown` has no item with a `[label]`.
        assert_eq!(
            prose_of(&text, &tags, DocStyle::default())?,
            owned(&["Does a thing.", "[String] The URL of the request."])
        );
        Ok(())
    }

    #[test]
    fn a_line_of_a_tag_with_many_indented_lines_is_no_code() -> TestResult {
        let text = doc("@param url [String] The URL.\n      It has a long indent.\n\n      So has this paragraph.");
        assert_eq!(
            prose_of(&text, &Tags::default(), DocStyle::default())?,
            owned(&["Does a thing.", "The URL.\nIt has a long indent.\n\nSo has this paragraph."])
        );
        Ok(())
    }

    #[test]
    fn the_body_of_an_example_is_code() -> TestResult {
        let tags = Tags::default();
        let text =
            doc("@example Using it\n  client.get(url)\n  puts client.body\n\n  puts 1\n@return [String] The text.");
        assert_eq!(prose_of(&text, &tags, DocStyle::default())?, owned(&["Does a thing.", "# Using it", "The text."]));
        let text = doc("@example\n  client.get(url)\n@note A note.");
        assert_eq!(prose_of(&text, &tags, DocStyle::default())?, owned(&["Does a thing.", "A note."]));
        Ok(())
    }

    #[test]
    fn an_overload_and_a_directive_hold_a_docstring_of_their_own() -> TestResult {
        let text =
            doc("@overload get(url)\n  Gets the page.\n  @param url [String] The URL.\n  @return [String] The text.\n\
             @!attribute [r] name\n  The name of the thing.\n  @return [String] The text of the name.");
        assert_eq!(
            prose_of(&text, &Tags::default(), DocStyle::default())?,
            owned(&[
                "Does a thing.",
                "Gets the page.",
                "The URL.",
                "The text.",
                "The name of the thing.",
                "The text of the name.",
            ])
        );
        Ok(())
    }

    #[test]
    fn a_directive_comment_is_read_without_a_definition() -> TestResult {
        let tags = Tags::default();
        let text = "# @!method run(count)\n#   Runs it count times.\n#   @return [Integer] The result.\nbind :run\n";
        assert_eq!(prose_of(text, &tags, DocStyle::default())?, owned(&["Runs it count times.", "The result."]));
        let text = "# @!group Reading\n\nx = 1\n";
        assert_eq!(prose_of(text, &tags, DocStyle::default())?, Vec::<String>::new());
        Ok(())
    }

    #[test]
    fn the_names_of_a_group_and_a_scope_are_no_prose() -> TestResult {
        let text = "# @!group Reading the page\n# @!scope class\n# @!visibility private\n# @!endgroup\ndef f; end\n";
        assert_eq!(prose_of(text, &Tags::default(), DocStyle::default())?, Vec::<String>::new());
        Ok(())
    }

    #[test]
    fn a_link_and_code_are_marked_for_markdown() -> TestResult {
        let tags = Tags::default();
        let text = doc("See {Client#get} and {Server the server} or +foo_bar+ or `baz_qux`, 2+3+4.");
        assert_eq!(
            prose_of(&text, &tags, DocStyle::default())?,
            owned(&["Does a thing.\n\nSee `Client#get` and the server or `foo_bar` or `baz_qux`, 2+3+4."])
        );
        let text = doc("@return [String] The {Client} text.");
        assert_eq!(prose_of(&text, &tags, DocStyle::default())?, owned(&["Does a thing.", "The `Client` text."]));
        Ok(())
    }

    #[test]
    fn the_comment_before_a_definition_is_a_doc_comment() -> TestResult {
        let tags = Tags::default();
        for code in [
            "def f; end",
            "def self.f; end",
            "class A; end",
            "module A; end",
            "attr_reader :a",
            "attr_accessor :a, :b",
            "private def f; end",
            "A_CONSTANT = 1",
            "alias_method :a, :b",
            "alias a b",
            "@@v = 1",
            "private_class_method def self.k; end",
            "protected def f; end",
            "module_function def f; end",
            "private(def f; end)",
            "Foo = Struct.new(:a)",
            "A = 1 if x",
        ] {
            let text = format!("# Does it.\n# @param url [String] The URL.\n{code}\n");
            assert_eq!(prose_of(&text, &tags, DocStyle::default())?, owned(&["Does it.", "The URL."]), "{code}");
        }
        let text = "# Does it.\n# @param url [String] The URL.\n\ndef f; end\n";
        assert_eq!(prose_of(text, &tags, DocStyle::default())?, owned(&["Does it.", "The URL."]));
        Ok(())
    }

    #[test]
    fn another_comment_is_read_as_a_comment() -> TestResult {
        let tags = Tags::default();
        // These statements have no handler in `lib/yard/handlers/ruby`, so YARD documents nothing with the comment.
        // `A ||= 1` is an `opassign`, and `ConstantHandler` handles `assign`.
        // `ClassHandler` takes `class << self` for a scope and registers no docstring.
        // `process_decorator` passes the docstring to a `def` only.
        for code in [
            "x = 1",
            "puts 1",
            "if x",
            "\n\ndef f; end",
            "A ||= 1",
            "A += 1",
            "class << self",
            "alias $a $b",
            "private attr_reader :a",
            "private :f",
            "A == 1",
            "property :name",
        ] {
            let text = format!("# Does it.\n# @param url [String] The URL.\n{code}\n");
            assert_eq!(
                prose_of(&text, &tags, DocStyle::default())?,
                owned(&["Does it.\n@param url [String] The URL."]),
                "{code:?}"
            );
        }
        let text = "x = 1 # @param url [String] The URL.\n";
        assert_eq!(prose_of(text, &tags, DocStyle::default())?, owned(&["@param url [String] The URL."]));
        Ok(())
    }

    #[test]
    fn a_call_is_documented_when_the_comment_asks_for_a_method() -> TestResult {
        // `DSLHandlerMethods#handle_comments` registers a method for a call when the comment opens with `##`.
        // It does so too when the comment holds one of the tags of `implicit_docstring?`.
        // `IGNORE_METHODS` lists the calls that other handlers take.
        let tags = Tags::default();
        let docs = owned(&["Does it.", "The URL."]);
        for (comment, code) in [
            ("##\n# Does it.\n# @note The URL.", "property :name"),
            ("# Does it.\n# @return [String] The URL.", "property :name"),
            ("# Does it.\n# @return [String] The URL.", "memoize(\"name\")"),
            ("# Does it.\n# @return [String] The URL.", "Foo.define :name"),
        ] {
            let text = format!("{comment}\n{code}\n");
            assert_eq!(prose_of(&text, &tags, DocStyle::default())?, docs, "{code}");
        }
        let text = "# Does it.\n# @return [String] The URL.\ninclude Foo\n";
        assert_eq!(prose_of(text, &tags, DocStyle::default())?, owned(&["Does it.\n@return [String] The URL."]));
        Ok(())
    }

    #[test]
    fn lines_of_one_and_two_signs_join_and_a_dash_ends_the_docstring() -> TestResult {
        // `on_comment` in `ruby_parser.rb` takes `/^(\#+)\s{0,1}/` off each line and joins the lines of one column.
        // `add_comment` drops a comment whose last line is `#-`.
        let tags = Tags::default();
        let text = "## Does it.\n# @param url [String] The URL.\ndef f(url); end\n";
        assert_eq!(prose_of(text, &tags, DocStyle::default())?, owned(&["Does it.", "The URL."]));
        let lines: Vec<String> = ["# Does it.", "#-", "def f; end"].map(ToString::to_string).to_vec();
        assert!(!matches_block(&lines, &[1, 2]));
        let lines: Vec<String> = ["# Does it.", "def f; end"].map(ToString::to_string).to_vec();
        assert!(matches_block(&lines, &[1]));
        Ok(())
    }

    #[test]
    fn a_magic_comment_before_a_definition_is_no_prose() -> TestResult {
        // `on_comment` in `ruby_parser.rb` drops `SHEBANG_LINE`, `ENCODING_LINE` and `FROZEN_STRING_LINE`.
        // It does so before the first token of a file.
        let tags = Tags::default();
        let text = "# frozen_string_literal: true\nclass A; end\n";
        assert_eq!(prose_of(text, &tags, DocStyle::default())?, Vec::<String>::new());
        let text = "# frozen_string_literal: true\n\n# encoding: utf-8\n# Does it.\nclass A; end\n";
        assert_eq!(prose_of(text, &tags, DocStyle::default())?, owned(&["Does it."]));
        Ok(())
    }

    #[test]
    fn the_label_of_a_definition_list_is_no_sentence() -> TestResult {
        // RDoc makes a term of `term::` and `[term]`, and a description of the text that follows.
        let text = "# Does it:\n#\n# term::\n#   A description of it.\n# [other] Another description.\ndef f; end\n";
        assert_eq!(
            prose_of(text, &Tags::default(), rdoc_style())?,
            owned(&["Does it:", "A description of it.", "Another description."])
        );
        Ok(())
    }

    #[test]
    fn the_default_reads_the_text_as_hybrid_markdown_of_yard() -> TestResult {
        // `MARKUP_PROVIDERS` in `markup_helper.rb` lists `HybridMarkdown` first for `rdoc` and for `markdown`.
        // It reads a fence and two columns after a blank row as code, and an indented row of a paragraph as text.
        let text = "# Does it:\n#\n# ```ruby\n# client.get(url)\n# ```\n#\n#   puts client.body\n#\n\
                    # Then it ends.\n#   And its next row.\ndef f; end\n";
        assert_eq!(
            prose_of(text, &Tags::default(), DocStyle::default())?,
            owned(&["Does it:", "Then it ends.\n  And its next row."])
        );
        // Each style reads the same docstring in its own way.
        let text = "# Does it:\n#\n#   f(1)\n#\n# Then it ends.\ndef f; end\n";
        assert_eq!(prose_of(text, &Tags::default(), DocStyle::default())?, owned(&["Does it:", "Then it ends."]));
        let markdown = DocStyle { ruby_doc: RubyDocStyle::YardMarkdown, ..DocStyle::default() };
        assert_eq!(prose_of(text, &Tags::default(), markdown)?, owned(&["Does it:\n\nf(1)\n\nThen it ends."]));
        Ok(())
    }

    #[test]
    fn in_rdoc_an_indented_block_in_a_description_is_code_and_a_fence_is_text() -> TestResult {
        // With the `rdoc` library as the provider of YARD, the markup is `RDoc`.
        // It has no fences, and it reads an indented block after a blank row as code.
        let text = "# Does it.\n#\n# ```ruby\n# client.get(url)\n# ```\n#\n#     puts client.body\n#\n# Then it ends.\n\
                    def f; end\n";
        assert_eq!(
            prose_of(text, &Tags::default(), rdoc_style())?,
            owned(&["Does it.\n\n```ruby\nclient.get(url)\n```", "Then it ends."])
        );
        Ok(())
    }

    #[test]
    fn an_indent_right_of_the_text_of_a_list_item_is_code() -> TestResult {
        let text = "# Does it:\n#\n# - one thing\n#\n#     and its second paragraph.\ndef f; end\n";
        let classified = read(text, &Tags::default(), DocStyle::default())?;
        let prose: Vec<String> = classified.segments.iter().map(|segment| segment.text().trim().to_string()).collect();
        assert_eq!(prose, owned(&["Does it:\n\n- one thing"]));
        assert_eq!(classified.not_prose, BTreeMap::from([(5, NotProseReason::Code)]));
        Ok(())
    }

    #[test]
    fn the_tags_of_the_project_stay_on_top_of_the_format() -> TestResult {
        let text = doc("@contract x > 0\n@guide Notes The guide.\n@param url [String] The URL.");
        let style = DocStyle::default();
        let project = tags(&["contract"], &["guide"]);
        assert_eq!(prose_of(&text, &project, style)?, owned(&["Does a thing.", "Notes The guide.", "The URL."]));
        let project = tags(&["param"], &[]);
        assert_eq!(prose_of(&doc("@param url [String] The URL."), &project, style)?, owned(&["Does a thing."]));
        let project = tags(&[], &["Returns:"]);
        let text = doc("Returns: The value.\n@param url [String] The URL.");
        assert_eq!(prose_of(&text, &project, style)?, owned(&["Does a thing.", "The value.", "The URL."]));
        Ok(())
    }

    #[test]
    fn an_indent_in_a_tag_is_no_code_in_rdoc_and_in_markdown() -> TestResult {
        let text = "# Does it.\n#\n# @param x [Integer] A number.\n#\n#       Its second paragraph.\ndef f(x); end\n";
        assert_eq!(
            prose_of(text, &Tags::default(), DocStyle::default())?,
            owned(&["Does it.", "A number.\n\nIts second paragraph."])
        );
        Ok(())
    }

    #[test]
    fn rdoc_reads_an_indent_of_one_to_three_spaces_after_a_blank_line_as_code() -> TestResult {
        let tags = Tags::default();
        for indent in 1..=4 {
            let text = format!("# Does it:\n#\n#{}f(1)\n#\n# Then it ends.\ndef f; end\n", " ".repeat(indent + 1));
            assert_eq!(prose_of(&text, &tags, rdoc_style())?, owned(&["Does it:", "Then it ends."]), "indent {indent}");
        }
        let text = "# Does it:\n#   f(1)\n#\n# Then it ends.\ndef f; end\n";
        assert_eq!(prose_of(text, &tags, rdoc_style())?, owned(&["Does it:", "Then it ends."]));
        assert_eq!(read(text, &tags, rdoc_style())?.not_prose, BTreeMap::from([(2, NotProseReason::Code)]));
        Ok(())
    }

    #[test]
    fn a_stray_quote_at_the_end_of_a_row_skips_nothing_of_the_next_row() {
        // The quote on the first row closes nothing, and `'a]'` on the next row holds a bracket that is no closer.
        let text = "[Foo, '\n 'a]' x] n";
        assert_eq!(
            scan_types(text, TYPES_OPEN, TYPES_CLOSE),
            Some(TypesHead { has_before: false, end: text.find("] n").map_or(0, |at| at + 1) })
        );
    }

    #[test]
    fn a_tag_name_ends_at_a_space_or_at_the_end_of_the_row() {
        let tags = Tags::default();
        let end_of = |text: &str| match_meta(&row(1, text), 0, &tags).map(|found| found.end);
        assert_eq!(end_of("@param x"), Some(6));
        assert_eq!(end_of("@param"), Some(6));
        assert_eq!(end_of("@a.b.c x"), Some(6));
        assert_eq!(end_of("@a..b x"), None);
        assert_eq!(end_of("@param: x"), None);
    }

    #[test]
    fn an_escaped_link_stays_text() {
        // `resolve_links_in_text` in `html_helper.rb` drops the `\\` or the `!` of an escaped link and makes no link.
        let cleaned = |line: &str| applied(clean_yard, line, &places_of(line, 0)).0;
        assert_eq!(cleaned("See \\{Foo} and !{Bar} and {Baz}."), "See \\{Foo} and !{Bar} and `Baz`.");
        assert_eq!(cleaned("A block {|x| x} is no link."), "A block {|x| x} is no link.");
    }

    #[test]
    fn a_backtick_without_a_closing_one_hides_the_rest_of_the_line_from_the_cleaning() {
        let cleaned = |line: &str| applied(clean_yard, line, &places_of(line, 0)).0;
        assert_eq!(cleaned("A `stray tick and {Foo} and +bar+."), "A `stray tick and {Foo} and +bar+.");
        assert_eq!(cleaned("A `closed` tick and {Foo} and +bar+."), "A `closed` tick and `Foo` and `bar`.");
    }
}
