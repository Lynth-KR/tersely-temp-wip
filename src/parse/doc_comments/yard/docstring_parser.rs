// SPDX-License-Identifier: MIT
//! This module ports YARD's comment prefix stripping (`lib/yard/parser/ruby/ruby_parser.rb`).
//! It also ports `DocstringParser` (`lib/yard/docstring_parser.rb`) and nested tag/directive parsers.
//! Specifically, it covers `overload_tag.rb` and `MethodDirective#use_indented_text` in `directives.rb`.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use crate::outcome::diagnostic::Finding;
use crate::parse::doc_comments::malformed_finding;
use crate::parse::extract::{Comment, CommentLineOffset};
use crate::parse::ir::blocks::{Block, Kind, ReaderOutput, Skip};
use crate::parse::ir::map::{Place, Scope};
use crate::parse::markdown::Source;
use crate::text::position::LineNumber;

use super::default_factory::{
    BuiltinTag, ProjectContent, TagKind, builtin_tag, is_ruby_ws, parse_tag, parse_tag_with_name,
    parse_tag_with_options, parse_tag_with_title_and_text, parse_tag_with_types, parse_tag_with_types_and_name,
    parse_tag_with_types_and_title, project_content, slice_source, strip_source,
};
use super::{ProjectTags, commonmark};
use crate::parse::nesting::{MAX_LEVELS, NestingOverflow};

/// This regex reproduces `DocstringParser::META_MATCH` in `lib/yard/docstring_parser.rb:72`.
static META_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"(?i)\A@(!)?((?:[A-Za-z0-9_]\.?)+)(?:[ \t\r\n\x0B\x0C]+(.*))?\z"));

/// This regex reproduces `DocstringParser#detect_reference` in `lib/yard/docstring_parser.rb:305`.
static DETECT_REFERENCE_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(r"\A[ \t\r\n\x0B\x0C]*\(see [^ \t\r\n\x0B\x0C]+[ \t\r\n\x0B\x0C]*\)(?:[ \t\r\n\x0B\x0C]|\z)")
});

/// This regex reproduces the ref-tag check of `DocstringParser#create_tag` in `lib/yard/docstring_parser.rb:209`.
static REF_TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(
        r"\A[ \t\r\n\x0B\x0C]*(?:[^ \t\r\n\x0B\x0C]+[ \t\r\n\x0B\x0C]+)?\([ \t\r\n\x0B\x0C]*see[ \t\r\n\x0B\x0C]+[^ \t\r\n\x0B\x0C]+[ \t\r\n\x0B\x0C]*\)[ \t\r\n\x0B\x0C]*\z",
    )
});

/// Ports `DocstringParser#tag_is_directive?` (`lib/yard/docstring_parser.rb:251-254`).
fn tag_is_directive(tag_name: &str) -> bool {
    matches!(tag_name, "attribute" | "endgroup" | "group" | "macro" | "method" | "scope" | "visibility")
}

/// Strips the comment prefix of each line of `comment` as `on_comment` and `on_embdoc_*` in
/// `lib/yard/parser/ruby/ruby_parser.rb:628,649-667` do, returning the docstring `Source`.
pub(super) fn text_of(comment: &Comment) -> Source {
    let mut source = Source::default();
    let is_embdoc = matches!(
        comment.form,
        crate::parse::extract::CommentForm::Block(crate::parse::language::BlockCommentKind::RubyEmbdoc)
    );

    if is_embdoc {
        let last = comment.lines.len().saturating_sub(1);
        for (index, line) in comment.lines.iter().enumerate() {
            let is_end = index > 0 && index == last && line.text_with_syntax.starts_with("=end");
            if index == 0 || is_end {
                continue;
            }
            source.places.extend(line.places());
            source.text.push_str(&line.text_with_syntax);
            source.text.push('\n');
            source.places.push(None);
        }
        return source;
    }

    for (index, line) in comment.lines.iter().enumerate() {
        if index > 0 {
            source.text.push('\n');
            source.places.push(None);
        }
        // `on_comment` evaluates `comment.gsub(/^(\#+)\s{0,1}/, '').chomp`.
        let mut from = line.text_with_syntax.bytes().take_while(|&b| b == b'#').count();
        if from > 0
            && let Some(next) = line.text_with_syntax[from..].chars().next()
            && is_ruby_ws(next)
        {
            from += next.len_utf8();
        }
        let range = line.range_from(CommentLineOffset::new(from));
        source.places.extend(line.places_in(&range));
        source.text.push_str(line.text_in(&range));
    }
    source
}

/// Ports `DocstringParser#detect_reference` (`lib/yard/docstring_parser.rb:304-312`).
fn detect_reference(source: &Source) -> Source {
    if let Some(m) = DETECT_REFERENCE_RE.find(&source.text) {
        slice_source(source, m.end()..source.text.len())
    } else {
        source.clone()
    }
}

struct ParsedTag {
    at_place: Option<Place>,
    is_directive: bool,
    name: String,
    buf: Source,
}

struct ParsedContent {
    body: Source,
    tags: Vec<ParsedTag>,
}

/// Splits `source` into body text and tags via `DocstringParser#parse_content`
/// (`lib/yard/docstring_parser.rb:128-186`).
fn parse_content(source: &Source) -> ParsedContent {
    // `content = content.split(/\r?\n/)` drops trailing empty lines.
    let mut lines: Vec<Range<usize>> = Vec::new();
    let mut pos = 0usize;
    let bytes = source.text.as_bytes();
    while pos < bytes.len() {
        let nl = source.text[pos..].find('\n').map_or(bytes.len(), |rel| pos + rel);
        let end = if nl > pos && bytes[nl - 1] == b'\r' { nl - 1 } else { nl };
        lines.push(pos..end);
        pos = nl + 1;
    }
    while lines.last().is_some_and(Range::is_empty) {
        lines.pop();
    }
    if lines.is_empty() {
        return ParsedContent { body: Source::default(), tags: Vec::new() };
    }

    let mut docstring = Source::default();
    let mut tags = Vec::new();

    let mut last_indent = 0usize;
    let mut orig_indent = 0usize;
    let mut directive = false;
    let mut last_line_range: Option<Range<usize>> = None;
    let mut tag_name: Option<String> = None;
    let mut tag_at_place: Option<Place> = None;
    let mut tag_buf: Vec<Source> = Vec::new();

    // This loop chains one sentinel empty line after `lines`, as `(content + ['']).each_with_index` does in Ruby.
    for slot in lines.iter().cloned().map(Some).chain(std::iter::once(None)) {
        let done = slot.is_none();
        let line_range = slot.unwrap_or(0..0);
        let line = if done { "" } else { &source.text[line_range.clone()] };
        let indent = line.len() - line.trim_start_matches(is_ruby_ws).len();
        let empty = line.trim_matches(is_ruby_ws).is_empty();
        let meta = META_RE.captures(line);

        // The guide says that a tag continues on lines "indented by more than one space"
        // (https://rubydoc.info/gems/yard/file/docs/Tags.md#multi-line-tags).
        // `DocstringParser#parse_content` of YARD 0.9.47 continues a tag on a line with `indent >= orig_indent`.
        // `orig_indent` is the indent of the first continuation line, so one space already continues the tag.
        // The reader follows the guide, so a line with one space ends the tag, and the line is text of the body.
        if let Some(name) = tag_name.as_ref()
            && (((indent < orig_indent && !empty) || done || (indent <= 1 && !empty))
                || (indent <= last_indent && meta.is_some()))
        {
            let buf = join_source_lines(&tag_buf);
            tags.push(ParsedTag { at_place: tag_at_place, is_directive: directive, name: name.clone(), buf });
            tag_name = None;
            tag_buf.clear();
            directive = false;
            orig_indent = 0;
        }

        if let Some(caps) = meta {
            directive = caps.get(1).is_some();
            tag_name = caps.get(2).map(|m| m.as_str().to_string());
            tag_at_place = source.places.get(line_range.start).copied().flatten();
            let rest = caps.get(3).map_or_else(Source::default, |m| {
                slice_source(source, line_range.start + m.start()..line_range.start + m.end())
            });
            tag_buf = vec![rest];
        } else if tag_name.is_some() && indent >= orig_indent && !empty {
            if orig_indent == 0 {
                orig_indent = indent;
            }
            let last_empty =
                last_line_range.as_ref().is_some_and(|r| source.text[r.clone()].chars().all(|c| c == ' ' || c == '\t'));
            if last_empty {
                tag_buf.push(Source::default());
            }
            let strip = leading_space_tab_prefix(line, orig_indent);
            tag_buf.push(slice_source(source, line_range.start + strip..line_range.end));
        } else if tag_name.is_none() {
            if !done {
                docstring.text.push_str(line);
                docstring.places.extend_from_slice(&source.places[line_range.clone()]);
            }
            docstring.text.push('\n');
            docstring.places.push(None);
        }

        last_indent = indent;
        last_line_range = Some(line_range);
    }

    ParsedContent { body: docstring, tags }
}

fn leading_space_tab_prefix(line: &str, count: usize) -> usize {
    let bytes = line.as_bytes();
    if bytes.len() >= count && bytes[..count].iter().all(|&b| b == b' ' || b == b'\t') { count } else { 0 }
}

fn join_source_lines(lines: &[Source]) -> Source {
    let mut out = Source::default();
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            out.text.push('\n');
            out.places.push(None);
        }
        out.text.push_str(&line.text);
        out.places.extend_from_slice(&line.places);
    }
    out
}

/// Ports `OverloadTag#parse_tag` (`lib/yard/tags/overload_tag.rb:43-51`), returning the nested docstring `Source`.
fn overload_parse_tag(source: &Source) -> Source {
    let Some(nl) = source.text.find('\n') else {
        return Source::default();
    };
    let rest = slice_source(source, nl + 1..source.text.len());
    let numspaces = rest.text.len() - rest.text.trim_start_matches(is_ruby_ws).len();
    if numspaces == 0 {
        return rest;
    }
    let mut out = Source::default();
    let mut pos = 0usize;
    while pos <= rest.text.len() {
        let nl = rest.text[pos..].find('\n').map_or(rest.text.len(), |rel| pos + rel);
        let line = &rest.text[pos..nl];
        let strip = leading_space_tab_prefix(line, numspaces);
        out.text.push_str(&rest.text[pos + strip..nl]);
        out.places.extend_from_slice(&rest.places[pos + strip..nl]);
        if nl < rest.text.len() {
            out.text.push('\n');
            out.places.push(rest.places[nl]);
            pos = nl + 1;
        } else {
            break;
        }
    }
    out
}

/// Formats `malformed-doc-comment` at the `@` of a built-in tag that YARD rejects with `TagFormatError`.
fn malformed_tag_finding(comment: &Comment, place: Option<Place>, name: &str, hint: &str) -> Option<Finding> {
    let message = format!("YARD rejects `{name}` with `TagFormatError` and drops it: {hint}");
    Some(malformed_finding(&comment.lines, place?, message))
}

/// This regex matches a variable of a macro, `MacroObject::MACRO_MATCH` (`lib/yard/code_objects/macro_object.rb:30`):
/// `$0`, `$1`, `${N-M}` and `$*`, with the backslash that escapes it.
/// The class comment of `MacroDirective` (`lib/yard/tags/directives.rb`) names `$&` for the full source line, and
/// `MACRO_MATCH` and the comment of `MacroObject.expand` name `$*`.
/// The two documents disagree, and the reader treats both as variables.
static MACRO_VARIABLE_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"(\\)?\$(?:\{(?:-?[0-9]+|\*)-?(?:-?[0-9]+)?\}|-?[0-9]+|\*|&)"));

/// Marks the prose that a variable of a macro in `source` produced as code, in `blocks`.
/// The docstring of a macro contains the text that YARD expands at a call.
/// So a variable means a value of the call, as a reference does, and it is not a word.
/// A backslash before the `$` escapes the variable (`I have \$2.00 USD`), and the text stays prose.
fn mark_macro_variables(source: &Source, blocks: &mut [Block]) {
    let mut variables = BTreeSet::new();
    for captures in MACRO_VARIABLE_RE.captures_iter(&source.text) {
        if let Some(whole) = captures.get(0)
            && captures.get(1).is_none()
        {
            variables.extend(source.places[whole.range()].iter().flatten().copied());
        }
    }
    if variables.is_empty() {
        return;
    }
    for block in blocks {
        let mut cells = commonmark::cells_of(block);
        for cell in &mut cells {
            if cell.kind == Kind::Prose && cell.place.is_some_and(|place| variables.contains(&place)) {
                cell.kind = Kind::Masked;
            }
        }
        block.runs = commonmark::runs_from_cells(&cells);
    }
}

/// Marks non-blank source lines of `source` in `skips` as `Skip::Code`.
fn mark_code_lines(source: &Source, skips: &mut BTreeMap<LineNumber, Skip>) {
    let mut pos = 0usize;
    while pos < source.text.len() {
        let nl = source.text[pos..].find('\n').map_or(source.text.len(), |rel| pos + rel);
        let line = &source.text[pos..nl];
        if !line.trim_matches(is_ruby_ws).is_empty() {
            for place in source.places[pos..nl].iter().flatten() {
                skips.insert(place.line, Skip::Code);
            }
        }
        pos = nl + 1;
    }
}

/// Parses `source` as a YARD docstring (`DocstringParser#parse` in `lib/yard/docstring_parser.rb:112-121`).
/// This function appends blocks, lists, skipped lines, markup, and findings into `out`.
/// `depth` counts the levels that open around `source`: each nested docstring and each list or block quote adds one.
/// A comment that nests past `MAX_LEVELS` is an error that names the opener of the level past the limit.
pub(super) fn parse_docstring(
    comment: &Comment,
    source: &Source,
    tags: &ProjectTags,
    depth: usize,
    out: &mut ReaderOutput,
) -> Result<(), NestingOverflow> {
    let raw = detect_reference(source);
    let content = parse_content(&raw);
    let body = strip_source(&content.body);
    if !body.text.is_empty() {
        append_body(&body, depth, out)?;
    }

    for tag in content.tags {
        if REF_TAG_RE.is_match(&tag.buf.text) {
            continue;
        }
        let tag_kind = if tag.is_directive || tag_is_directive(&tag.name) { TagKind::Directive } else { TagKind::Tag };
        match builtin_tag(&tag.name, tag_kind) {
            Some(BuiltinTag::Text) => {
                let text = parse_tag(&tag.buf);
                if !text.text.is_empty() {
                    append_body(&text, depth, out)?;
                }
            }
            Some(BuiltinTag::Name) => {
                let text = parse_tag_with_name(&tag.buf);
                if !text.text.is_empty() {
                    append_body(&text, depth, out)?;
                }
            }
            Some(BuiltinTag::TypesAndName) => {
                let text = parse_tag_with_types_and_name(&tag.buf);
                if !text.text.is_empty() {
                    append_body(&text, depth, out)?;
                }
            }
            Some(BuiltinTag::Types) => {
                let typed = parse_tag_with_types(&tag.buf);
                if typed.has_name_before_types
                    && let Some(finding) = malformed_tag_finding(
                        comment,
                        tag.at_place,
                        &format!("@{}", tag.name),
                        "write the type list before any description",
                    )
                {
                    out.findings.push(finding);
                }
                if !typed.description.text.is_empty() {
                    append_body(&typed.description, depth, out)?;
                }
            }
            Some(BuiltinTag::Option) => {
                let text = parse_tag_with_options(&tag.buf);
                if !text.text.is_empty() {
                    append_body(&text, depth, out)?;
                }
            }
            Some(BuiltinTag::Example) => {
                if tag.buf.text.is_empty()
                    && let Some(finding) =
                        malformed_tag_finding(comment, tag.at_place, "@example", "add a title or body")
                {
                    out.findings.push(finding);
                }
                let titled = parse_tag_with_title_and_text(&tag.buf);
                if let Some(title) = titled.title {
                    append_example_title(&title, depth, out)?;
                }
                mark_code_lines(&titled.desc, &mut out.skips);
            }
            Some(BuiltinTag::Overload) => {
                let nested = overload_parse_tag(&tag.buf);
                if !nested.text.is_empty() {
                    nest(depth, tag.at_place)?;
                    parse_docstring(comment, &nested, tags, depth + 1, out)?;
                }
            }
            Some(BuiltinTag::MethodDirective) => {
                // This branch ports `MethodDirective#use_indented_text` (`lib/yard/tags/directives.rb:402-410`).
                if tag.buf.text.is_empty()
                    && let Some(finding) = malformed_tag_finding(comment, tag.at_place, "@!method", "add a signature")
                {
                    out.findings.push(finding);
                }
                let titled = parse_tag_with_title_and_text(&tag.buf);
                if !titled.desc.text.is_empty() {
                    nest(depth, tag.at_place)?;
                    parse_docstring(comment, &titled.desc, tags, depth + 1, out)?;
                }
            }
            Some(BuiltinTag::NestedDirective) => nested_directive(comment, &tag, tags, depth, out)?,
            Some(BuiltinTag::ParseDirective) => {
                mark_code_lines(&tag.buf, &mut out.skips);
            }
            Some(BuiltinTag::Value | BuiltinTag::StateDirective) => {
                out.add_value_lines(&tag.buf.text, &tag.buf.places);
            }
            None => handle_unknown_tag(&tag, tags, depth, out)?,
        }
    }
    Ok(())
}

/// Reads the indented docstring of `@!attribute` or `@!macro`, and marks the variables of a macro in it.
fn nested_directive(
    comment: &Comment,
    tag: &ParsedTag,
    tags: &ProjectTags,
    depth: usize,
    out: &mut ReaderOutput,
) -> Result<(), NestingOverflow> {
    let desc = parse_tag_with_types_and_title(&tag.buf);
    if !desc.text.is_empty() {
        nest(depth, tag.at_place)?;
        let first = out.blocks.len();
        parse_docstring(comment, &desc, tags, depth + 1, out)?;
        if tag.name == "macro" {
            mark_macro_variables(&desc, &mut out.blocks[first..]);
        }
    }
    Ok(())
}

fn handle_unknown_tag(
    tag: &ParsedTag,
    tags: &ProjectTags,
    depth: usize,
    out: &mut ReaderOutput,
) -> Result<(), NestingOverflow> {
    match project_content(tags, &tag.name) {
        // The content of a tag that no list names is prose too.
        // YARD 0.9.47 warns and drops such content, and no documentation describes it, so it is a place of prose.
        Some(ProjectContent::Prose) | None => {
            let text = parse_tag(&tag.buf);
            if !text.text.is_empty() {
                append_body(&text, depth, out)?;
            }
        }
        Some(ProjectContent::Code) => {
            let text = strip_source(&tag.buf);
            if !text.text.is_empty() {
                out.blocks.push(code_block(&text));
            }
        }
        Some(ProjectContent::Markup) => {}
    }
    Ok(())
}

fn code_block(source: &Source) -> Block {
    Block::of_runs(Scope::Paragraph, source.runs_of_kind(Kind::Masked))
}

/// Checks that a nested docstring can open at the tag whose `@` is at `place`, inside `depth` levels.
fn nest(depth: usize, place: Option<Place>) -> Result<(), NestingOverflow> {
    if depth >= MAX_LEVELS { Err(NestingOverflow { place }) } else { Ok(()) }
}

fn append_body(source: &Source, depth: usize, out: &mut ReaderOutput) -> Result<(), NestingOverflow> {
    out.append(commonmark::blocks(source, depth)?);
    Ok(())
}

fn append_example_title(source: &Source, depth: usize, out: &mut ReaderOutput) -> Result<(), NestingOverflow> {
    out.append(commonmark::example_title(source, depth)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::extract::{CommentKind, DocValuePosition, Line, comment_line_range};

    fn parse_text(raw: &str) -> ReaderOutput {
        let lines: Vec<Line> = raw
            .split('\n')
            .enumerate()
            .map(|(i, text)| {
                let text_with_syntax = format!("# {text}");
                let uncommented = comment_line_range(1..text_with_syntax.len());
                Line {
                    number: LineNumber::of_index(i),
                    start: crate::text::position::ByteInLine::ZERO,
                    chars_before: crate::text::position::CharCount::default(),
                    text_with_syntax,
                    unmasked_text: None,
                    starts_with_ignored_block: false,
                    uncommented,
                }
            })
            .collect();
        let comment = Comment {
            kind: CommentKind::Doc,
            form: crate::parse::extract::CommentForm::Line(crate::parse::language::LineCommentKind::Hash),
            doc_marker: None,
            follows_code: false,
            split: None,
            doc_value_position: DocValuePosition::None,
            ends_switch_case: false,
            code_kind: crate::parse::FileKind::with_id("ruby"),
            lines,
        };
        let source = text_of(&comment);
        let mut output = ReaderOutput::default();
        let tags = ProjectTags::default();
        assert!(parse_docstring(&comment, &source, &tags, 0, &mut output).is_ok());
        output
    }

    fn shapes(raw: &str) -> Vec<(Scope, String)> {
        parse_text(raw)
            .blocks
            .into_iter()
            .map(|b| {
                let mut s = String::new();
                for r in &b.runs {
                    match r.kind {
                        Kind::Break(_) => s.push('|'),
                        Kind::Prose => s.push_str(&r.text),
                        Kind::Masked => {
                            s.push('`');
                            s.push_str(&r.text);
                            s.push('`');
                        }
                        Kind::Dropped => {}
                    }
                }
                (b.scope, s)
            })
            .collect()
    }

    #[test]
    fn docstring_spec_parse_tags_dedent_examples_and_whitespace() {
        // This test ports all 8 cases of `docstring_parser_spec.rb` `#parse`.
        let multi = "\
@param name Hello world
  how are you?
@param name2
  this is a new line
@param name3 and this
  is a new paragraph:

  right here.";
        assert_eq!(
            shapes(multi),
            [
                (Scope::Paragraph, "Hello world|how are you?".into()),
                (Scope::Paragraph, "this is a new line".into()),
                (Scope::Paragraph, "and this|is a new paragraph:".into()),
                (Scope::Paragraph, "right here.".into()),
            ]
        );

        let dedent = "@note test\n  one two three\nrest of docstring";
        assert_eq!(
            shapes(dedent),
            [(Scope::Paragraph, "rest of docstring".into()), (Scope::Paragraph, "test|one two three".into())]
        );

        let embedded = "\
test string here
@example code

  def foo(x, y, z)
  end

  class A; end

more stuff";
        let example_output = parse_text(embedded);
        assert_eq!(
            example_output
                .blocks
                .iter()
                .map(|b| b.runs.iter().map(|r| if r.kind.is_break() { "|" } else { &r.text }).collect::<String>())
                .collect::<Vec<_>>(),
            ["test string here|more stuff", "code"]
        );
        assert_eq!(example_output.skips.keys().map(|line| line.get()).collect::<Vec<_>>(), [4, 5, 7]);

        // The block contains no blank before `baz`, because Markdown removes the indent of a continuation line.
        assert_eq!(
            shapes("@param name\n  some value\n  foo bar\n   baz"),
            [(Scope::Paragraph, "some value|foo bar|baz".into())]
        );

        assert_eq!(
            shapes("@foo1 bar1\n@foo2 bar2\n@foo3 bar3"),
            [(Scope::Paragraph, "bar1".into()), (Scope::Paragraph, "bar2".into()), (Scope::Paragraph, "bar3".into()),]
        );

        let no_blocks: [(Scope, String); 0] = [];
        assert_eq!(shapes("@author bar1\n@api bar2\nHello world"), [(Scope::Paragraph, "Hello world".into())]);
        assert_eq!(shapes("@hello world"), [(Scope::Paragraph, "world".into())]);
        assert_eq!(shapes("@api private   \t   "), no_blocks);
    }

    #[test]
    fn docstring_spec_tag_names_legacy_directives_and_state() {
        // This test ports parts of `docstring_parser_spec.rb`.
        // The parts are the custom library, `#text`, `#tags`, `#directives`, and `#state`.
        let no_blocks: [(Scope, String); 0] = [];
        for tag in ["testing", "valid", "is_a", "is_A", "__"] {
            assert_eq!(shapes(&format!("@{tag} foo bar")), [(Scope::Paragraph, "foo bar".into())]);
        }

        for invalid in ["@", "@return@", "@p,aram", "@x-y", "@.x.y.z"] {
            let input = format!("{invalid} foo bar");
            assert_eq!(shapes(&input), [(Scope::Paragraph, input)]);
        }

        assert_eq!(shapes("@x.y.z foo bar"), [(Scope::Paragraph, "foo bar".into())]);
        assert_eq!(shapes("@dir1 info"), [(Scope::Paragraph, "info".into())]);

        // All 7 unprefixed legacy directives parse as directives rather than unknown tags.
        for dir in ["endgroup", "scope", "visibility"] {
            assert_eq!(shapes(&format!("@{dir} class")), no_blocks);
        }
        // The text of `@group` names the group, so it is prose.
        assert_eq!(shapes("@group class"), [(Scope::Paragraph, "class".into())]);
        assert_eq!(shapes("@attribute [r] x\n  Attr doc."), [(Scope::Paragraph, "Attr doc.".into())]);
        assert_eq!(shapes("@macro [attach] m\n  Macro doc."), [(Scope::Paragraph, "Macro doc.".into())]);
        assert_eq!(shapes("@method f()\n  Meth doc."), [(Scope::Paragraph, "Meth doc.".into())]);

        assert_eq!(shapes("@!dir2 class"), [(Scope::Paragraph, "class".into())]);
        assert_eq!(
            shapes("Foo\n@param foo x y z\nBar"),
            [(Scope::Paragraph, "Foo|Bar".into()), (Scope::Paragraph, "x y z".into())]
        );
        assert_eq!(shapes("Foo\n@!scope class\n@!visibility private\nBar"), [(Scope::Paragraph, "Foo|Bar".into())]);
        assert_eq!(shapes("@!scope class"), no_blocks);
    }

    #[test]
    fn unanchored_method_name_and_quoted_slice_length_match_yard() {
        // YARD 0.9.47 `default_factory.rb:150,156` uses unanchored `METHODNAMEMATCH` and advances by `$&.length`.
        assert_eq!(shapes("@param x [Foo #] desc here"), [(Scope::Paragraph, "[Foo #] desc here".into())]);
        assert_eq!(shapes("@param [Foo #] desc here"), [(Scope::Paragraph, "#] desc here".into())]);
        assert_eq!(
            shapes("@return [Array<#>] desc here words"),
            [(Scope::Paragraph, "Array<#>] desc here words".into())]
        );
        assert_eq!(shapes("@param x [Foo ##] desc here"), [(Scope::Paragraph, "[Foo ##] desc here".into())]);
        assert_eq!(shapes("@param x [Foo #] a] rest"), [(Scope::Paragraph, "rest".into())]);
        assert_eq!(shapes("@param x [Foo # a] rest"), [(Scope::Paragraph, "rest".into())]);
        assert_eq!(shapes("@param x [\"\" \"ab]c\"] desc"), [(Scope::Paragraph, "c\"] desc".into())]);
    }
}
