// SPDX-License-Identifier: MIT
//! This module ports YARD's tag factory (`lib/yard/tags/default_factory.rb`) and tag library
//! (`lib/yard/tags/library.rb`), and applies project tag overrides (`[doc-comments.yard]`).

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use crate::parse::markdown::Source;

use super::ProjectTags;
use crate::parse::doc_comments::{MatchCase, TagList};

/// This constant ports `DefaultFactory::TYPELIST_OPENING_CHARS` in `lib/yard/tags/default_factory.rb:5`.
pub(super) const TYPELIST_OPENING_CHARS: &str = "[({<";

/// This constant ports `DefaultFactory::TYPELIST_CLOSING_CHARS` in `lib/yard/tags/default_factory.rb:6`.
pub(super) const TYPELIST_CLOSING_CHARS: &str = ">})]";

/// This regex reproduces `CodeObjects::METHODNAMEMATCH` in `lib/yard/code_objects/base.rb:61` (unanchored, ASCII `\w`).
static METHOD_NAME_HEAD_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(
        r"(?:[a-zA-Z_](?-u:\w)*[!?=]?|[-+~]@|<<|>>|=~|===?|![=~]?|<=>|[<>]=?|\*\*|[-/+%^&*~`|]|\[\]=?)",
    )
});

/// This regex matches a single-line quoted segment.
/// `extract_types_and_name_from_text_unstripped` (`default_factory.rb:150`) contains the pattern of this regex.
static DOUBLE_QUOTED_LINE_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r#""[^\n]+?""#));
static SINGLE_QUOTED_LINE_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"'[^\n]+?'"));

/// Matches Ruby ASCII whitespace `\s`.
pub(super) fn is_ruby_ws(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\r' | '\n' | '\x0B' | '\x0C')
}

pub(super) fn slice_source(source: &Source, range: Range<usize>) -> Source {
    Source { text: source.text[range.clone()].to_string(), places: source.places[range].to_vec() }
}

/// Strips leading and trailing Ruby ASCII whitespace from `source`, preserving source places.
pub(super) fn strip_source(source: &Source) -> Source {
    let trimmed_start = source.text.trim_start_matches(is_ruby_ws);
    let start = source.text.len() - trimmed_start.len();
    let trimmed = trimmed_start.trim_end_matches(is_ruby_ws);
    let end = start + trimmed.len();
    slice_source(source, start..end)
}

/// This enum classifies the built-in tags and directives from `lib/yard/tags/library.rb:312-625`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BuiltinTag {
    /// `@abstract`, `@deprecated`, `@note`, `@todo` and `@!group` use `parse_tag`.
    Text,
    /// `@param`, `@attr`, `@attr_reader`, `@attr_writer` and `@yieldparam` use `parse_tag_with_types_and_name`.
    TypesAndName,
    /// `@return`, `@raise`, `@yield` and `@yieldreturn` use `parse_tag_with_types`.
    Types,
    /// `@option` uses `parse_tag_with_options`.
    Option,
    /// `@example` uses `parse_tag_with_title_and_text`.
    /// The title is a heading of prose, and the content is code.
    Example,
    /// `@overload` uses `OverloadTag#parse_tag`.
    /// `signature` becomes `Dropped`, and the indented content is a nested docstring.
    Overload,
    /// `@see` uses `parse_tag_with_name`.
    /// The name is a reference, and the rest is a description of prose.
    /// The tag list of the guide specifies a URL or a code object as the name.
    /// It also names "an optional description at the end".
    Name,
    /// `@api`, `@author`, `@private`, `@since` and `@version` have a value and produce no block (`yard/README.md`).
    Value,
    /// `@!method` uses `with_title_and_text`.
    /// `signature` becomes `Dropped`, and the indented content is a nested docstring.
    MethodDirective,
    /// `@!attribute` and `@!macro` use `with_types_and_title`.
    /// The header becomes `Dropped`, and the reader recurses on the content.
    NestedDirective,
    /// `@!parse` contains code and produces no block.
    ParseDirective,
    /// `@!endgroup`, `@!scope` and `@!visibility` are state directives.
    /// Their argument is a value or none, so they produce no block.
    StateDirective,
}

/// This enum distinguishes a regular YARD `@tag` from a `@!directive`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TagKind {
    Tag,
    Directive,
}

/// Finds the built-in YARD tag or directive named `name` (`lib/yard/tags/library.rb:312-625`).
pub(super) fn builtin_tag(name: &str, kind: TagKind) -> Option<BuiltinTag> {
    if kind == TagKind::Directive {
        return match name {
            "method" => Some(BuiltinTag::MethodDirective),
            "attribute" | "macro" => Some(BuiltinTag::NestedDirective),
            "parse" => Some(BuiltinTag::ParseDirective),
            // The text of `@!group` names the group, so it is prose.
            // See `GroupDirective` in `lib/yard/tags/directives.rb`.
            "group" => Some(BuiltinTag::Text),
            "endgroup" | "scope" | "visibility" => Some(BuiltinTag::StateDirective),
            _ => None,
        };
    }
    match name {
        "abstract" | "deprecated" | "note" | "todo" => Some(BuiltinTag::Text),
        "param" | "attr" | "attr_reader" | "attr_writer" | "yieldparam" => Some(BuiltinTag::TypesAndName),
        "return" | "raise" | "yield" | "yieldreturn" => Some(BuiltinTag::Types),
        "option" => Some(BuiltinTag::Option),
        "example" => Some(BuiltinTag::Example),
        "overload" => Some(BuiltinTag::Overload),
        "see" => Some(BuiltinTag::Name),
        "api" | "author" | "private" | "since" | "version" => Some(BuiltinTag::Value),
        _ => None,
    }
}

/// This enum represents what `[doc-comments.yard]` assigns to an unknown tag or directive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ProjectContent {
    Prose,
    Code,
    Markup,
}

pub(super) fn project_content(tags: &ProjectTags, name: &str) -> Option<ProjectContent> {
    tags.list_of(name, MatchCase::Exact).map(|list| match list {
        TagList::Prose => ProjectContent::Prose,
        TagList::Code => ProjectContent::Code,
        TagList::Ignore => ProjectContent::Markup,
    })
}

struct TypesScan {
    has_before: bool,
    has_list: bool,
    rest_start: usize,
}

/// Advances `text` by `char_count` Unicode scalar values so Ruby `i += $&.length` stays on char boundaries.
fn advance_chars(text: &str, char_count: usize) -> usize {
    text.char_indices().nth(char_count).map_or(text.len(), |(index, _)| index)
}

/// Ports `DefaultFactory#extract_types_and_name_from_text_unstripped` (`lib/yard/tags/default_factory.rb:138-189`).
fn scan_types_and_name_unstripped(text: &str, opening_types: &str, closing_types: &str) -> TypesScan {
    let mut e = 0usize;
    let mut before_empty = true;
    let mut list_len = 1usize;
    let mut first_item_empty = true;
    let mut level: isize = 0;
    let mut seen_space = false;
    let mut i = 0usize;
    let mut last_seen: Option<char> = None;

    while let Some(c) = text[i..].chars().next() {
        if c == '"' || c == '\'' {
            let pat = if c == '"' { &*DOUBLE_QUOTED_LINE_RE } else { &*SINGLE_QUOTED_LINE_RE };
            if let Some(m) = pat.find(&text[i..]) {
                first_item_empty = false;
                // This step follows Ruby `i += $&.length`.
                // It adds the matched character count, not the match end offset.
                i += advance_chars(&text[i..], m.as_str().chars().count());
                continue;
            }
        }

        if level > 0
            && c == '#'
            && let Some(m) = METHOD_NAME_HEAD_RE.find(&text[i + 1..])
        {
            first_item_empty = false;
            // This step follows Ruby `i += $&.length + 1` on `text[i + 1..-1] =~ CodeObjects::METHODNAMEMATCH`.
            i += advance_chars(&text[i..], m.as_str().chars().count() + 1);
            continue;
        } else if opening_types.contains(c) {
            if level > 0 {
                first_item_empty = false;
            }
            level += 1;
        } else if closing_types.contains(c) {
            if !(last_seen == Some('=') && c == '>') {
                level -= 1;
            }
            if level == 0 {
                e = i;
                break;
            }
            first_item_empty = false;
        } else if c == ',' && level == 1 {
            list_len += 1;
        } else if !is_ruby_ws(c) && level == 0 {
            if seen_space && list_len == 1 && first_item_empty {
                e = i;
                break;
            }
            before_empty = false;
        } else if (c == ' ' || c == '\t') && level == 0 && !before_empty {
            seen_space = true;
        } else if level >= 1 {
            first_item_empty = false;
        } else if level == 0 && c == '\n' {
            e = i;
            break;
        }

        last_seen = Some(c);
        i += c.len_utf8();
    }

    if list_len == 1 && first_item_empty {
        TypesScan { has_before: false, has_list: false, rest_start: 0 }
    } else {
        let after = e + text[e..].chars().next().map_or(0, char::len_utf8);
        TypesScan { has_before: !before_empty, has_list: true, rest_start: after.min(text.len()) }
    }
}

/// Ports `DefaultFactory#extract_name_from_text` (`lib/yard/tags/default_factory.rb:101-103`).
/// This function removes the leading word (`text.strip.split(/\s+/, 2)`) and returns the remaining description slice.
pub(super) fn extract_name_from_text(source: &Source) -> Source {
    let stripped = strip_source(source);
    let mut iter = stripped.text.char_indices();
    let ws_start = iter.find(|&(_, ch)| is_ruby_ws(ch)).map_or(stripped.text.len(), |(index, _)| index);
    let rest_start = stripped.text[ws_start..]
        .char_indices()
        .find(|&(_, ch)| !is_ruby_ws(ch))
        .map_or(stripped.text.len(), |(index, _)| ws_start + index);
    slice_source(&stripped, rest_start..stripped.text.len())
}

/// This struct contains the title and remaining description extracted by `extract_title_and_desc_from_text`.
pub(super) struct TitledTagBody {
    pub(super) title: Option<Source>,
    pub(super) desc: Source,
}

/// This struct contains the description extracted by `parse_tag_with_types` and whether a name preceded the type list.
pub(super) struct TypedTagBody {
    pub(super) description: Source,
    pub(super) has_name_before_types: bool,
}

/// Ports `DefaultFactory#extract_title_and_desc_from_text` (`lib/yard/tags/default_factory.rb:105-117`).
pub(super) fn extract_title_and_desc_from_text(source: &Source) -> TitledTagBody {
    if source.text.is_empty() {
        return TitledTagBody { title: None, desc: Source::default() };
    }
    let bytes = source.text.as_bytes();
    if bytes.len() >= 2 && matches!(bytes[0], b' ' | b'\t') && bytes[1] == b'\n' {
        return TitledTagBody { title: None, desc: source.clone() };
    }
    let Some(nl) = source.text.find('\n') else {
        let title = strip_source(source);
        return TitledTagBody { title: (!title.text.is_empty()).then_some(title), desc: Source::default() };
    };
    let line_end = source.text[..nl].strip_suffix('\r').map_or(nl, str::len);
    let raw_title = slice_source(source, 0..line_end);
    let title = strip_source(&raw_title);
    let after = nl + 1;
    // `text.split(/\r?\n/)` drops trailing empty lines before `text.join("\n")`.
    let desc_raw = slice_source(source, after..source.text.len());
    let desc = trim_trailing_empty_lines(&desc_raw);
    TitledTagBody { title: (!title.text.is_empty()).then_some(title), desc }
}

/// Drops trailing empty lines to match Ruby `String#split(/\r?\n/).join("\n")`.
fn trim_trailing_empty_lines(source: &Source) -> Source {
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
    let mut out = Source::default();
    for (index, range) in lines.into_iter().enumerate() {
        if index > 0 {
            out.text.push('\n');
            out.places.push(None);
        }
        out.text.push_str(&source.text[range.clone()]);
        out.places.extend_from_slice(&source.places[range]);
    }
    out
}

/// Ports `DefaultFactory#parse_tag` (`lib/yard/tags/default_factory.rb:13-15`).
pub(super) fn parse_tag(source: &Source) -> Source {
    strip_source(source)
}

/// Ports `DefaultFactory#parse_tag_with_name` (`lib/yard/tags/default_factory.rb:22-25`) and `extract_name_from_text`
/// (`:101-103`), and returns the text after the name.
/// In `text.strip.split(/\s+/, 2)`, the name is the first word.
/// The text is the remainder after the first run of whitespace, including a line break.
pub(super) fn parse_tag_with_name(source: &Source) -> Source {
    let stripped = strip_source(source);
    let text = &stripped.text;
    let start = match text.find(is_ruby_ws) {
        Some(at) => text.len() - text[at..].trim_start_matches(is_ruby_ws).len(),
        None => text.len(),
    };
    slice_source(&stripped, start..text.len())
}

/// Ports `DefaultFactory#parse_tag_with_types` (`lib/yard/tags/default_factory.rb:33-37`).
/// `has_name_before_types` marks a name before types (`@return Foo[Bar] text`).
/// The caller emits `malformed-doc-comment` when `has_name_before_types` is true and reads `description` as prose
/// (`yard/README.md`).
pub(super) fn parse_tag_with_types(source: &Source) -> TypedTagBody {
    let scan = scan_types_and_name_unstripped(&source.text, TYPELIST_OPENING_CHARS, TYPELIST_CLOSING_CHARS);
    let description = if scan.has_list {
        strip_source(&slice_source(source, scan.rest_start..source.text.len()))
    } else {
        strip_source(source)
    };
    TypedTagBody { description, has_name_before_types: scan.has_list && scan.has_before }
}

/// Ports `DefaultFactory#parse_tag_with_types_and_name` (`lib/yard/tags/default_factory.rb:45-49`).
pub(super) fn parse_tag_with_types_and_name(source: &Source) -> Source {
    let scan = scan_types_and_name_unstripped(&source.text, TYPELIST_OPENING_CHARS, TYPELIST_CLOSING_CHARS);
    let rest = if scan.has_list {
        strip_source(&slice_source(source, scan.rest_start..source.text.len()))
    } else {
        strip_source(source)
    };
    if scan.has_list && scan.has_before { rest } else { extract_name_from_text(&rest) }
}

/// Ports `DefaultFactory#parse_tag_with_types_and_title` (`lib/yard/tags/default_factory.rb:57-68`).
/// `@!attribute` and `@!macro` use this function.
/// It returns the nested docstring source.
pub(super) fn parse_tag_with_types_and_title(source: &Source) -> Source {
    let scan = scan_types_and_name_unstripped(&source.text, TYPELIST_OPENING_CHARS, TYPELIST_CLOSING_CHARS);
    let rest = if scan.has_list { slice_source(source, scan.rest_start..source.text.len()) } else { source.clone() };
    if scan.has_list && scan.has_before { rest } else { extract_title_and_desc_from_text(&rest).desc }
}

/// Ports `DefaultFactory#parse_tag_with_title_and_text` (`lib/yard/tags/default_factory.rb:70-73`).
pub(super) fn parse_tag_with_title_and_text(source: &Source) -> TitledTagBody {
    extract_title_and_desc_from_text(source)
}

/// Ports `DefaultFactory#parse_tag_with_types_name_and_default` (`lib/yard/tags/default_factory.rb:75-87`).
pub(super) fn parse_tag_with_types_name_and_default(source: &Source) -> Source {
    // This function cannot allow `()` in types here, matching `default_factory.rb:76-78`.
    let scan = scan_types_and_name_unstripped(&source.text, "[{<", "]}>");
    let rest = if scan.has_list {
        strip_source(&slice_source(source, scan.rest_start..source.text.len()))
    } else {
        strip_source(source)
    };
    let rest = if scan.has_list && scan.has_before { rest } else { extract_name_from_text(&rest) };
    if rest.text.starts_with('(') {
        let default_scan = scan_types_and_name_unstripped(&rest.text, "(", ")");
        if default_scan.has_list {
            return strip_source(&slice_source(&rest, default_scan.rest_start..rest.text.len()));
        }
    }
    rest
}

/// Ports `DefaultFactory#parse_tag_with_options` (`lib/yard/tags/default_factory.rb:89-92`).
pub(super) fn parse_tag_with_options(source: &Source) -> Source {
    let rest = extract_name_from_text(source);
    parse_tag_with_types_name_and_default(&rest)
}
