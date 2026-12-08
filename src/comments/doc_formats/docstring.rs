// SPDX-License-Identifier: MIT
//! Reader for Python docstrings in `google`, `numpy`, and `sphinx` styles.

use std::sync::OnceLock;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::comments::doc_formats::{DocFormat, DocStyle, DocstringStyle, Role, Row, char_to_byte_idx};
use crate::comments::extract::DOCSTRING;
use crate::comments::extract::Language;
use crate::text::{Tags, tag_of};

const DOCTEST: &str = ">>>";

fn role_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_fancy_regex(r":(?:[A-Za-z0-9]+[-_+:.])*[A-Za-z0-9]+:(?=`)"))
}

fn directive_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\.\. +([A-Za-z0-9]+(?:[-_+:.][A-Za-z0-9]+)*) ?::(?: +|\z)"))
}

fn footnote_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\.\. +\[[^\]]+\](?: +|\z)"))
}

fn field_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_fancy_regex(r"\A:(?![: ])(?:[^:\\]|\\.|:(?![ `]|\z))*(?<! ):(?: +|\z)"))
}

fn adornment_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_fancy_regex(r"\A([!-/:-@\[-`{-~])\1{2,}\s*\z"))
}

fn version_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\S+\s*"))
}

fn xref_or_code_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| {
        crate::compile_fancy_regex(
            r"(?:(?::(?:[a-zA-Z0-9]+[\-_+:.])*[a-zA-Z0-9]+:`.+?`)|(?:``.+?``)|(?::meta .+:.*)|(?:`.+?\s*(?<!\x00)<.*?>`))",
        )
    })
}

fn single_colon_re() -> &'static FancyRegex {
    static RE: OnceLock<FancyRegex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_fancy_regex(r"(?<!:):(?!:)"))
}

fn google_section_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A(?:\s|\w)+:\s*\z"))
}

fn numpy_underline_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r#"\A[=\-`:'"~^_*+#<>]{2,}\s*\z"#))
}

fn see_also_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let func_role = r":(?P<role>(py:)?\w+):";
        let func_backtick = r"`(?P<name>(?:~\w+\.)?[a-zA-Z0-9_\.-]+)`";
        let func_plain = r"(?P<name2>[a-zA-Z0-9_\.-]+)";
        let func_name = format!("({func_role}{func_backtick}|{func_plain})");
        let func_next = func_name.replace("role", "rolenext").replace("name", "namenext");
        let pattern = format!(
            r"\A\s*(?P<allfuncs>{func_name}(?P<morefuncs>([,]\s+{func_next})*))(?P<trailing>[,\.])?(?P<description>\s*:(\s+(?P<desc>\S+.*))?)?\s*\z"
        );
        crate::compile_regex(&pattern)
    })
}

fn list_marker_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A(?:[-*+]|\d+[.)]|#\.)\s"))
}

fn is_code_directive(name: &str) -> bool {
    matches!(
        name,
        "code"
            | "code-block"
            | "sourcecode"
            | "doctest"
            | "testcode"
            | "testoutput"
            | "testsetup"
            | "testcleanup"
            | "math"
            | "raw"
            | "parsed-literal"
            | "csv-table"
            | "productionlist"
            | "graphviz"
            | "digraph"
            | "index"
            | "meta"
    )
}

fn is_admonition(name: &str) -> bool {
    matches!(
        name,
        "attention"
            | "caution"
            | "danger"
            | "error"
            | "hint"
            | "important"
            | "note"
            | "tip"
            | "warning"
            | "seealso"
            | "todo"
    )
}

fn is_version_directive(name: &str) -> bool {
    matches!(name, "versionadded" | "versionchanged" | "deprecated")
}

fn is_type_field(name: &str) -> bool {
    matches!(name, "type" | "paramtype" | "vartype" | "rtype" | "meta")
}

fn is_field_section(name: &str) -> bool {
    matches!(
        name,
        "args"
            | "arguments"
            | "attributes"
            | "keyword args"
            | "keyword arguments"
            | "methods"
            | "other parameters"
            | "parameters"
            | "raise"
            | "raises"
            | "receive"
            | "receives"
            | "warn"
            | "warns"
    )
}

fn is_return_section(name: &str) -> bool {
    matches!(name, "return" | "returns" | "yield" | "yields")
}

fn is_text_section(name: &str) -> bool {
    matches!(
        name,
        "attention"
            | "caution"
            | "danger"
            | "error"
            | "example"
            | "examples"
            | "hint"
            | "important"
            | "note"
            | "notes"
            | "references"
            | "see also"
            | "tip"
            | "todo"
            | "warning"
            | "warnings"
    )
}

fn is_section(name: &str) -> bool {
    is_field_section(name) || is_return_section(name) || is_text_section(name)
}

/// Removes `reStructuredText` role prefixes before backtick spans while keeping `columns`.
pub(crate) fn drop_roles(text: &str, columns: &[Option<usize>]) -> (String, Vec<Option<usize>>) {
    let mut out_text = String::with_capacity(text.len());
    let mut out_cols = Vec::with_capacity(columns.len());
    let mut last_byte = 0usize;
    let mut last_char = 0usize;
    for m in role_re().find_iter(text).flatten() {
        let start = m.start();
        let end = m.end();
        if start > last_byte {
            let kept = &text[last_byte..start];
            let kept_chars = kept.chars().count();
            out_text.push_str(kept);
            out_cols.extend_from_slice(&columns[last_char..last_char + kept_chars]);
            last_char += kept_chars;
        }
        last_char += text[start..end].chars().count();
        last_byte = end;
    }
    if last_byte < text.len() {
        out_text.push_str(&text[last_byte..]);
        out_cols.extend_from_slice(&columns[last_char..]);
    }
    (out_text, out_cols)
}

/// Removes the shared indent from lines after the first, matching `inspect.cleandoc`.
pub(crate) fn dedent(rows: &mut [Row]) {
    let Some((first, rest)) = rows.split_first_mut() else {
        return;
    };
    let lead = first.indent();
    first.trim_leading_chars(lead);
    let common = rest.iter().filter(|row| !row.blank()).map(Row::indent).min().unwrap_or(0);
    if common == 0 {
        return;
    }
    for row in rest.iter_mut() {
        let cut = common.min(row.indent());
        row.trim_leading_chars(cut);
    }
}

fn starts_block(rows: &[Row], index: usize) -> bool {
    index == 0 || rows[index - 1].blank() || rows[index - 1].explicit
}

fn block_end(rows: &[Row], start: usize, indent: usize) -> usize {
    let mut end = start;
    for (offset, row) in rows[start..].iter().enumerate() {
        if row.blank() {
            continue;
        }
        if row.indent() <= indent {
            break;
        }
        end = start + offset + 1;
    }
    end
}

fn title_underline(title: &str, line: &str) -> bool {
    adornment_re().is_match(line).unwrap_or(false)
        && !adornment_re().is_match(title).unwrap_or(false)
        && (line.chars().count() >= title.chars().count() || line.chars().count() >= 4)
}

fn mark_literal(rows: &mut [Row], index: usize) {
    let keep_len = {
        let text = rows[index].text.trim_end();
        if !text.ends_with("::") || (index + 1 < rows.len() && !rows[index + 1].blank()) {
            return;
        }
        if text == "::" {
            None
        } else {
            let head = &text[..text.len() - 2];
            let keep_bytes = if head.ends_with(' ') { head.trim_end().len() } else { head.len() + 1 };
            Some(keep_bytes)
        }
    };
    match keep_len {
        None => rows[index].decide(Role::Markup, 0, false, false),
        Some(bytes) => {
            let trimmed = rows[index].text.trim_end();
            let kept_text = trimmed[..bytes].to_string();
            let kept_chars = kept_text.chars().count();
            rows[index].text = kept_text;
            rows[index].columns.truncate(kept_chars);
        }
    }
    let indent = rows[index].indent();
    let end = block_end(rows, index + 1, indent);
    for follower in &mut rows[index + 1..end] {
        if !follower.blank() && follower.role.is_none() {
            follower.decide(Role::Code, 0, false, false);
        }
    }
}

fn mark_explicit(rows: &mut [Row], index: usize) -> usize {
    rows[index].explicit = true;
    let indent = rows[index].indent();
    let end = block_end(rows, index + 1, indent);
    let byte_indent = char_to_byte_idx(&rows[index].text, indent);
    let dir_match = directive_re().captures(&rows[index].text[byte_indent..]).and_then(|caps| {
        let full = caps.get(0)?;
        let name = caps.get(1)?;
        Some((byte_indent + full.end(), name.as_str().to_lowercase()))
    });
    let foot_end = footnote_re().find(&rows[index].text[byte_indent..]).map(|m| byte_indent + m.end());

    let Some((dir_end, name)) = dir_match else {
        let trimmed_len = rows[index].text.trim_end().len();
        if let Some(f_end) = foot_end
            && f_end < trimmed_len
        {
            rows[index].decide(Role::Prose, f_end, true, false);
            return index + 1;
        }
        for body in &mut rows[index..end] {
            body.explicit = true;
            if body.role.is_none() {
                body.decide(Role::Markup, 0, false, false);
            }
        }
        return end;
    };

    let trimmed_len = rows[index].text.trim_end().len();
    let mut start = dir_end;
    if is_version_directive(&name) {
        let argument = &rows[index].text[dir_end..trimmed_len];
        start += version_re().find(argument).map_or(argument.len(), |m| m.end());
    } else if !is_admonition(&name) {
        start = rows[index].text.len();
    }
    if start < trimmed_len {
        rows[index].decide(Role::Prose, start, true, false);
    } else {
        rows[index].decide(Role::Markup, 0, false, false);
    }

    let mut options = index + 1;
    while options < end && !rows[options].blank() {
        let opt_indent = char_to_byte_idx(&rows[options].text, rows[options].indent());
        if !field_re().is_match(&rows[options].text[opt_indent..]).unwrap_or(false) {
            break;
        }
        rows[options].decide(Role::Markup, 0, false, false);
        rows[options].explicit = true;
        options += 1;
    }

    let body_role = if is_code_directive(&name) {
        Some(if name == "index" || name == "meta" { Role::Markup } else { Role::Code })
    } else {
        None
    };
    for body in &mut rows[index + 1..end] {
        body.explicit = true;
        if let Some(role) = body_role
            && body.role.is_none()
            && !body.blank()
        {
            body.decide(role, 0, false, false);
        }
    }
    options
}

fn mark_first_body(rows: &mut [Row], index: usize, end: usize) {
    for body in &mut rows[index + 1..end] {
        if body.blank() {
            continue;
        }
        if body.role.is_none() {
            body.begin = true;
            body.tagged = true;
        }
        return;
    }
}

fn mark_field(rows: &mut [Row], index: usize, match_start: usize, match_end: usize) -> usize {
    rows[index].explicit = true;
    let indent = rows[index].indent();
    let end = block_end(rows, index + 1, indent);
    let name = rows[index].text[match_start..match_end]
        .trim_matches([':', ' '])
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_lowercase();
    for body in &mut rows[index + 1..end] {
        body.explicit = true;
    }
    if is_type_field(&name) {
        for body in &mut rows[index..end] {
            if body.role.is_none() {
                body.decide(Role::Markup, 0, false, false);
            }
        }
        return end;
    }
    if rows[index].text[match_end..].trim().is_empty() {
        rows[index].decide(Role::Markup, 0, false, false);
        mark_first_body(rows, index, end);
    } else {
        rows[index].decide(Role::Prose, match_end, true, true);
    }
    index + 1
}

fn mark_rest(rows: &mut [Row], fields: bool) {
    let mut index = 0usize;
    while index < rows.len() {
        if rows[index].role.is_some() || rows[index].blank() {
            index += 1;
            continue;
        }
        let stripped = rows[index].text.trim();
        if stripped.starts_with(DOCTEST) {
            while index < rows.len() && !rows[index].blank() {
                rows[index].decide(Role::Code, 0, false, false);
                index += 1;
            }
            continue;
        }
        let block_start = starts_block(rows, index);
        if block_start && adornment_re().is_match(stripped).unwrap_or(false) {
            let over = index + 2 < rows.len()
                && !rows[index + 1].blank()
                && adornment_re().is_match(rows[index + 2].text.trim()).unwrap_or(false);
            let count = if over { 3 } else { 1 };
            for step in 0..count {
                rows[index + step].decide(Role::Markup, 0, false, false);
            }
            index += count;
            continue;
        }
        if block_start && index + 1 < rows.len() && title_underline(stripped, rows[index + 1].text.trim()) {
            rows[index].decide(Role::Markup, 0, false, false);
            rows[index + 1].decide(Role::Markup, 0, false, false);
            index += 2;
            continue;
        }
        let mut following = index + 1;
        if block_start && (stripped == ".." || stripped.starts_with(".. ")) {
            following = mark_explicit(rows, index);
        } else if fields && block_start {
            let byte_indent = char_to_byte_idx(&rows[index].text, rows[index].indent());
            if let Some(m) = field_re().find(&rows[index].text[byte_indent..]).ok().flatten() {
                following = mark_field(rows, index, byte_indent + m.start(), byte_indent + m.end());
            }
        }
        if rows[index].role == Some(Role::Prose) || rows[index].role.is_none() {
            mark_literal(rows, index);
        }
        index = following.max(index + 1);
    }
}

fn colon_of(text: &str) -> Option<usize> {
    let mut last = 0usize;
    for m in xref_or_code_re().find_iter(text).flatten() {
        let part = &text[last..m.start()];
        if let Some(found) = single_colon_re().find(part).ok().flatten() {
            return Some(last + found.start());
        }
        last = m.end();
    }
    let tail = &text[last..];
    single_colon_re().find(tail).ok().flatten().map(|found| last + found.start())
}

struct Section {
    name: String,
    header: usize,
    start: usize,
    end: usize,
}

fn next_content(rows: &[Row], index: usize) -> Option<usize> {
    (index..rows.len()).find(|&at| !rows[at].blank())
}

fn google_sections(rows: &[Row]) -> Vec<Section> {
    let mut headers = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        if row.role == Some(Role::Code) || !google_section_re().is_match(&row.text) {
            continue;
        }
        let name = row.text.trim().trim_end_matches(':').to_lowercase();
        if !is_section(&name) {
            continue;
        }
        if let Some(below) = next_content(rows, index + 1)
            && rows[below].indent() > row.indent()
        {
            headers.push((name, index));
        }
    }
    let mut found = Vec::with_capacity(headers.len());
    for (position, (name, header)) in headers.iter().enumerate() {
        let limit = headers.get(position + 1).map_or(rows.len(), |(_, idx)| *idx);
        let first = next_content(rows, header + 1);
        let end = match first {
            Some(first_idx) => {
                let base = rows[first_idx].indent();
                (first_idx..limit).find(|&at| !rows[at].blank() && rows[at].indent() < base).unwrap_or(limit)
            }
            None => limit,
        };
        found.push(Section { name: name.clone(), header: *header, start: header + 1, end });
    }
    found
}

fn numpy_sections(rows: &[Row]) -> Vec<Section> {
    let mut headers = Vec::new();
    for index in 0..rows.len().saturating_sub(1) {
        let row = &rows[index];
        if row.role != Some(Role::Code) && numpy_underline_re().is_match(rows[index + 1].text.trim()) {
            let name = row.text.trim().to_lowercase();
            if is_section(&name) {
                headers.push((name, index));
            }
        }
    }
    headers
        .iter()
        .enumerate()
        .map(|(position, (name, header))| Section {
            name: name.clone(),
            header: *header,
            start: header + 2,
            end: headers.get(position + 1).map_or(rows.len(), |(_, idx)| *idx),
        })
        .collect()
}

fn split_field(rows: &mut [Row], index: usize) -> bool {
    let row = &mut rows[index];
    let Some(colon) = colon_of(&row.text) else {
        row.decide(Role::Markup, 0, false, false);
        return false;
    };
    let mut start = colon + 1;
    let bytes = row.text.as_bytes();
    while start < bytes.len() && bytes[start] == b' ' {
        start += 1;
    }
    if start >= row.text.trim_end().len() {
        row.decide(Role::Markup, 0, false, false);
        return false;
    }
    row.decide(Role::Prose, start, true, true);
    true
}

fn google_fields(rows: &mut [Row], section: &Section) {
    let mut indent: Option<usize> = None;
    let mut waiting: Option<usize> = None;
    for index in section.start..section.end {
        if rows[index].blank() || rows[index].role.is_some() {
            continue;
        }
        let row_indent = rows[index].indent();
        if indent.is_none_or(|cur| row_indent <= cur) {
            indent = Some(row_indent);
            waiting = if split_field(rows, index) { None } else { Some(index) };
        } else if waiting.is_some() {
            rows[index].begin = true;
            rows[index].tagged = true;
            waiting = None;
        }
    }
}

fn google_returns(rows: &mut [Row], section: &Section) {
    let Some(first) = next_content(rows, section.start) else {
        return;
    };
    if first >= section.end || rows[first].role.is_some() {
        return;
    }
    if colon_of(&rows[first].text).is_none() {
        rows[first].begin = true;
        rows[first].tagged = true;
    } else if !split_field(rows, first) {
        mark_first_body(rows, first, section.end);
    }
}

fn numpy_fields(rows: &mut [Row], section: &Section) {
    let base =
        rows[section.start..section.end].iter().filter(|row| !row.blank() && row.role.is_none()).map(Row::indent).min();
    let Some(base) = base else {
        return;
    };
    let mut waiting = false;
    for row in &mut rows[section.start..section.end] {
        if row.blank() || row.role.is_some() {
            continue;
        }
        if row.indent() <= base {
            row.decide(Role::Markup, 0, false, false);
            waiting = true;
        } else if waiting {
            row.begin = true;
            row.tagged = true;
            waiting = false;
        }
    }
}

fn numpy_see_also(rows: &mut [Row], section: &Section) {
    let base =
        rows[section.start..section.end].iter().filter(|row| !row.blank() && row.role.is_none()).map(Row::indent).min();
    let Some(base) = base else {
        return;
    };
    let mut waiting = false;
    for row in &mut rows[section.start..section.end] {
        if row.blank() || row.role.is_some() {
            continue;
        }
        if row.indent() > base {
            if waiting {
                row.begin = true;
                row.tagged = true;
                waiting = false;
            }
            continue;
        }
        match see_also_re().captures(&row.text) {
            None => waiting = false,
            Some(caps) => {
                if let Some(desc) = caps.name("desc").filter(|m| !m.as_str().is_empty()) {
                    row.decide(Role::Prose, desc.start(), true, true);
                    waiting = false;
                } else {
                    row.decide(Role::Markup, 0, false, false);
                    waiting = true;
                }
            }
        }
    }
}

fn mark_sections(rows: &mut [Row], style: DocstringStyle) {
    let google = style == DocstringStyle::Google;
    let sections = if google { google_sections(rows) } else { numpy_sections(rows) };
    for section in &sections {
        for row in &mut rows[section.header..section.start] {
            row.decide(Role::Markup, 0, false, false);
        }
        if is_field_section(&section.name) {
            if google {
                google_fields(rows, section);
            } else {
                numpy_fields(rows, section);
            }
        } else if is_return_section(&section.name) {
            if google {
                google_returns(rows, section);
            } else {
                numpy_fields(rows, section);
            }
        } else if section.name == "see also" && !google {
            numpy_see_also(rows, section);
        }
    }
}

fn mark_definitions<F>(rows: &mut [Row], mut is_tag: F)
where
    F: FnMut(&str) -> bool,
{
    for index in 0..rows.len().saturating_sub(1) {
        let block_start = starts_block(rows, index);
        let is_def = {
            let row = &rows[index];
            let below = &rows[index + 1];
            row.role.is_none()
                && below.role.is_none()
                && !row.blank()
                && !below.blank()
                && below.indent() > row.indent()
                && !list_marker_re().is_match(row.text.trim_start())
                && !is_tag(&row.text)
                && block_start
        };
        if is_def {
            rows[index].decide(Role::Markup, 0, false, false);
            rows[index + 1].begin = true;
        }
    }
}

/// Classifies every non-blank line of a Python docstring as prose, markup, or code.
pub(crate) fn read_docstring<F>(rows: &mut [Row], style: DocstringStyle, is_tag: F)
where
    F: FnMut(&str) -> bool,
{
    dedent(rows);
    mark_rest(rows, style == DocstringStyle::Sphinx);
    if style != DocstringStyle::Sphinx {
        mark_sections(rows, style);
    }
    mark_definitions(rows, is_tag);
    for row in rows.iter_mut() {
        if row.role.is_none() && !row.blank() {
            row.role = Some(Role::Prose);
        }
    }
}

/// Format reader for Python docstrings.
pub(crate) struct Docstring;

impl DocFormat for Docstring {
    fn languages(&self) -> &'static [Language] {
        &[Language::Python]
    }

    fn markers(&self) -> &'static [&'static str] {
        &[DOCSTRING]
    }

    fn dedent(&self) -> bool {
        true
    }

    fn own_code(&self) -> bool {
        false
    }

    fn read(&self, rows: &mut [Row], tags: &Tags, style: DocStyle) {
        read_docstring(rows, style.docstring, |text| tag_of(text, tags).is_some());
    }

    fn clean(&self, text: &str, columns: &[Option<usize>]) -> (String, Vec<Option<usize>>) {
        drop_roles(text, columns)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::comments::classify::classify;
    use crate::comments::extract::comments_of;

    fn rows_from(lines: &[&str]) -> Vec<Row> {
        lines
            .iter()
            .enumerate()
            .map(|(idx, line)| {
                let cols = (0..line.chars().count()).map(Some).collect();
                Row::new(idx + 1, (*line).to_string(), cols, "\"\"\"".to_string())
            })
            .collect()
    }

    #[test]
    fn google_style_marks_sections_fields_and_rest_constructs() {
        let mut rows = rows_from(&[
            "Send a request.",
            "",
            "    Args:",
            "        url (str): The URL of the request.",
            "        retries:",
            "            How often the request retries.",
            "",
            "    Returns:",
            "        Response: The server response.",
            "",
            "    Usage::",
            "",
            "        answer = run(url)",
        ]);
        read_docstring(&mut rows, DocstringStyle::Google, |_| false);
        assert_eq!(rows[0].role, Some(Role::Prose));
        assert_eq!(rows[2].role, Some(Role::Markup));
        assert_eq!(rows[3].role, Some(Role::Prose));
        assert_eq!(&rows[3].text[rows[3].start..], "The URL of the request.");
        assert_eq!(rows[4].role, Some(Role::Markup));
        assert_eq!(rows[5].role, Some(Role::Prose));
        assert!(rows[5].begin);
        assert_eq!(rows[7].role, Some(Role::Markup));
        assert_eq!(rows[8].role, Some(Role::Prose));
        assert_eq!(&rows[8].text[rows[8].start..], "The server response.");
        assert_eq!(rows[10].text.trim(), "Usage:");
        assert_eq!(rows[12].role, Some(Role::Code));
    }

    #[test]
    fn numpy_style_marks_sections_fields_and_see_also() {
        let mut rows = rows_from(&[
            "Send a request.",
            "",
            "    Parameters",
            "    ----------",
            "    url : str",
            "        The URL of the request.",
            "",
            "    See Also",
            "    --------",
            "    fetch : Get the data.",
            "    post, put",
        ]);
        read_docstring(&mut rows, DocstringStyle::Numpy, |_| false);
        assert_eq!(rows[2].role, Some(Role::Markup));
        assert_eq!(rows[3].role, Some(Role::Markup));
        assert_eq!(rows[4].role, Some(Role::Markup));
        assert_eq!(rows[5].role, Some(Role::Prose));
        assert!(rows[5].begin);
        assert_eq!(rows[7].role, Some(Role::Markup));
        assert_eq!(rows[8].role, Some(Role::Markup));
        assert_eq!(rows[9].role, Some(Role::Prose));
        assert_eq!(&rows[9].text[rows[9].start..], "Get the data.");
        assert_eq!(rows[10].role, Some(Role::Markup));
    }

    #[test]
    fn sphinx_style_marks_fields_directives_doctests_and_roles() {
        let mut rows = rows_from(&[
            "Send a request.",
            "",
            "    :param url: The :class:`Url` here.",
            "    :type url: str",
            "    .. versionadded:: 2.1",
            "        The request retries.",
            "    .. code-block:: python",
            "       :linenos:",
            "",
            "       x = 1",
            "",
            "    >>> x",
            "    1",
        ]);
        read_docstring(&mut rows, DocstringStyle::Sphinx, |_| false);
        assert_eq!(rows[2].role, Some(Role::Prose));
        assert_eq!(&rows[2].text[rows[2].start..], "The :class:`Url` here.");
        assert_eq!(rows[3].role, Some(Role::Markup));
        assert_eq!(rows[4].role, Some(Role::Markup));
        assert_eq!(rows[5].role, Some(Role::Prose));
        assert_eq!(rows[6].role, Some(Role::Markup));
        assert_eq!(rows[7].role, Some(Role::Markup));
        assert_eq!(rows[9].role, Some(Role::Code));
        assert_eq!(rows[11].role, Some(Role::Code));
        assert_eq!(rows[12].role, Some(Role::Code));

        let (sliced, sliced_cols) = rows[2].apply_start();
        let (clean_text, clean_cols) = drop_roles(sliced, sliced_cols);
        assert_eq!(clean_text, "The `Url` here.");
        assert_eq!(clean_cols.len(), clean_text.chars().count());
    }

    #[test]
    fn drop_roles_and_dedent_handle_unicode_columns() {
        let line = "\u{03b1} :py:class:`Foo` \u{03b2}";
        let cols: Vec<Option<usize>> = (0..line.chars().count()).map(Some).collect();
        let (clean_text, clean_cols) = drop_roles(line, &cols);
        assert_eq!(clean_text, "\u{03b1} `Foo` \u{03b2}");
        assert_eq!(clean_cols.len(), clean_text.chars().count());

        let mut rows = rows_from(&["  \u{03b1}", "    \u{03b2}", "      \u{03b3}"]);
        dedent(&mut rows);
        assert_eq!(rows[0].text, "\u{03b1}");
        assert_eq!(rows[1].text, "\u{03b2}");
        assert_eq!(rows[2].text, "  \u{03b3}");
        assert_eq!(rows[2].columns, vec![Some(4), Some(5), Some(6)]);
    }

    #[test]
    fn marks_titles_transitions_definitions_and_empty_return_type() {
        let mut rows = rows_from(&[
            "requests.utils",
            "~~~~~~~~~~~~~~",
            "",
            "Unix (POSIX):",
            "    The home folder.",
            "",
            "----",
            "",
            "Returns:",
            "    Response:",
            "        The server response.",
        ]);
        read_docstring(&mut rows, DocstringStyle::Google, |_| false);
        assert_eq!(rows[0].role, Some(Role::Markup));
        assert_eq!(rows[1].role, Some(Role::Markup));
        assert_eq!(rows[3].role, Some(Role::Markup));
        assert_eq!(rows[4].role, Some(Role::Prose));
        assert!(rows[4].begin);
        assert_eq!(rows[6].role, Some(Role::Markup));
        assert_eq!(rows[8].role, Some(Role::Markup));
        assert_eq!(rows[9].role, Some(Role::Markup));
        assert_eq!(rows[10].role, Some(Role::Prose));
        assert!(rows[10].begin);
        assert!(rows[10].tagged);
    }

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// Returns the text that Vale gets for the comments of a Python file, as the pipeline reads it in `style`.
    fn prose(text: &str, style: DocstringStyle) -> Result<String, Box<dyn std::error::Error>> {
        let lines: Vec<String> = text.lines().map(ToString::to_string).collect();
        let comments = comments_of("a.py", text).ok_or("missing python comments")?;
        let style = DocStyle { docstring: style, ..DocStyle::default() };
        let classified = classify(&lines, &comments, &HashSet::new(), &Tags::default(), Some(Language::Python), style);
        Ok(classified.segments.iter().map(crate::document::Segment::text).collect::<Vec<_>>().join("\n\n"))
    }

    const SPHINX_DOCSTRING: &str = concat!(
        "\"\"\"Send a request.\n\n",
        ":param url: The URL of the request.\n",
        ":type url: str\n",
        ":param timeout: How long the request waits,\n",
        "    counted in seconds.\n\n",
        "    A second paragraph of the description.\n",
        ":vartype retries: int\n",
        ":raises ValueError: The URL is wrong.\n",
        ":returns:\n",
        "    The response of the server.\n",
        ":rtype: requests.Response\n",
        ":meta private:\n\n",
        ".. versionchanged:: 8.0 The timeout can be a tuple.\n",
        ".. versionadded:: 2.1\n",
        "    The request can retry.\n\n",
        ".. code-block:: python\n",
        "   :linenos:\n\n",
        "   result = compute(url)\n\n",
        ".. note::\n",
        "    Take care with the timeout.\n\n",
        "Run it like this::\n\n",
        "    answer = run(url)\n\n",
        ">>> run(url)\n",
        "['first', 'second']\n",
        "\"\"\"\n"
    );

    const GOOGLE_DOCSTRING: &str = concat!(
        "\"\"\"Send a request.\n\n",
        "Args:\n",
        "    url (str): The URL of the request.\n",
        "    timeout (float): How long the request waits,\n",
        "        counted in seconds.\n\n",
        "        A second paragraph of the description.\n",
        "    retries:\n",
        "        How often the request retries.\n\n",
        "Returns:\n",
        "    Response: The response of the server.\n\n",
        "Raises:\n",
        "    ValueError: The URL is wrong.\n\n",
        "Example:\n",
        "    >>> run(url)\n",
        "    ['first', 'second']\n\n",
        "    Run it twice.\n\n",
        ".. versionadded:: 2.1\n",
        "    The request can retry.\n\n",
        "Usage::\n\n",
        "    answer = run(url)\n",
        "\"\"\"\n"
    );

    const NUMPY_DOCSTRING: &str = concat!(
        "\"\"\"Send a request.\n\n",
        "Extended description of the request.\n\n",
        "Parameters\n",
        "----------\n",
        "url : str\n",
        "    The URL of the request.\n",
        "timeout, delay : float, optional\n",
        "    How long the request waits,\n",
        "    counted in seconds.\n\n",
        "    A second paragraph of the description.\n\n",
        "Returns\n",
        "-------\n",
        "requests.Response\n",
        "    The response of the server.\n\n",
        "See Also\n",
        "--------\n",
        "fetch : Get the data without a request.\n",
        "post, put\n\n",
        "Examples\n",
        "--------\n",
        ">>> run(url)\n",
        "['first', 'second']\n\n",
        "Run it twice.\n\n",
        "Heading\n",
        "=======\n\n",
        "Usage::\n\n",
        "    answer = run(url)\n",
        "\"\"\"\n"
    );

    const SPHINX_MARKUP: &[&str] = &[
        ":param url:",
        ":type url:",
        ":param timeout:",
        ":vartype",
        "int",
        ":raises ValueError:",
        ":returns:",
        ":rtype:",
        "requests.Response",
        ":meta",
        "private",
        ".. versionchanged::",
        "8.0",
        ".. versionadded::",
        "2.1",
        "code-block",
        "linenos",
        "result = compute(url)",
        ".. note::",
        "answer = run(url)",
        "::",
        ">>>",
        "['first', 'second']",
    ];

    const SPHINX_DESCRIPTIONS: &[&str] = &[
        "Send a request.",
        "The URL of the request.",
        "How long the request waits,\ncounted in seconds.",
        "A second paragraph of the description.",
        "The URL is wrong.",
        "The response of the server.",
        "The timeout can be a tuple.",
        "The request can retry.",
        "Take care with the timeout.",
        "Run it like this:",
    ];

    const GOOGLE_MARKUP: &[&str] = &[
        "Args:",
        "url (str):",
        "timeout (float):",
        "retries:",
        "Returns:",
        "Response:",
        "Raises:",
        "ValueError:",
        "Example:",
        ">>>",
        "['first', 'second']",
        ".. versionadded::",
        "2.1",
        "answer = run(url)",
    ];

    const GOOGLE_DESCRIPTIONS: &[&str] = &[
        "Send a request.",
        "The URL of the request.",
        "How long the request waits,\ncounted in seconds.",
        "A second paragraph of the description.",
        "How often the request retries.",
        "The response of the server.",
        "The URL is wrong.",
        "Run it twice.",
        "The request can retry.",
    ];

    const NUMPY_MARKUP: &[&str] = &[
        "Parameters",
        "----------",
        "url : str",
        "timeout, delay : float, optional",
        "Returns",
        "requests.Response",
        "See Also",
        "fetch :",
        "post, put",
        "Examples",
        ">>>",
        "['first', 'second']",
        "Heading",
        "=======",
        "answer = run(url)",
    ];

    const NUMPY_DESCRIPTIONS: &[&str] = &[
        "Send a request.",
        "Extended description of the request.",
        "The URL of the request.",
        "How long the request waits,\ncounted in seconds.",
        "A second paragraph of the description.",
        "The response of the server.",
        "Get the data without a request.",
        "Run it twice.",
    ];

    type StyleTable = (DocstringStyle, &'static str, &'static [&'static str], &'static [&'static str]);

    const DOCSTRINGS: [StyleTable; 3] = [
        (DocstringStyle::Sphinx, SPHINX_DOCSTRING, SPHINX_MARKUP, SPHINX_DESCRIPTIONS),
        (DocstringStyle::Google, GOOGLE_DOCSTRING, GOOGLE_MARKUP, GOOGLE_DESCRIPTIONS),
        (DocstringStyle::Numpy, NUMPY_DOCSTRING, NUMPY_MARKUP, NUMPY_DESCRIPTIONS),
    ];

    const STYLE_NAMES: [DocstringStyle; 3] = [DocstringStyle::Sphinx, DocstringStyle::Google, DocstringStyle::Numpy];

    #[test]
    fn a_prompt_marks_no_code_in_a_docstring_and_a_block_after_two_colons_does() -> TestResult {
        // The reStructuredText of a docstring has no prompt of a shell, so the doc tools read the line as text.
        let prompt = "\"\"\"Writes the file.\n\nRun it as follows:\n$ uv run x.py\n\"\"\"\n";
        assert!(prose(prompt, DocstringStyle::Google)?.contains("uv run x.py"));
        let block = "\"\"\"Writes the file.\n\nRun it as follows::\n\n    $ uv run x.py\n\"\"\"\n";
        assert!(!prose(block, DocstringStyle::Google)?.contains("uv run x.py"));
        Ok(())
    }

    #[test]
    fn the_markup_of_each_style_is_not_prose_and_each_description_is() -> TestResult {
        for (style, text, markup, descriptions) in DOCSTRINGS {
            let source = format!("def f(url):\n    {}\n    pass\n", text.replace('\n', "\n    "));
            let got = prose(&source, style)?;
            for item in markup {
                assert!(!got.contains(item), "{style:?}: markup {item:?} is prose in {got:?}");
            }
            for item in descriptions {
                assert!(got.contains(item), "{style:?}: description {item:?} is missing in {got:?}");
            }
        }
        Ok(())
    }

    #[test]
    fn the_style_decides_what_is_markup() -> TestResult {
        let fields = "\"\"\"Send it.\n\n:param url: The URL of the request.\n:rtype: requests.Response\n\"\"\"\n";
        let sections = "\"\"\"Send it.\n\nArgs:\n    url: The URL of the request.\n\"\"\"\n";
        assert!(prose(fields, DocstringStyle::Google)?.contains(":param url: The URL"));
        assert!(prose(fields, DocstringStyle::Numpy)?.contains(":rtype: requests.Response"));
        assert!(prose(sections, DocstringStyle::Sphinx)?.contains("url: The URL of the request."));
        assert!(!prose(sections, DocstringStyle::Google)?.contains("url:"));
        Ok(())
    }

    #[test]
    fn a_block_that_the_four_space_rule_called_code_is_prose_in_a_style_that_reads_it_so() -> TestResult {
        let text = "\"\"\"Send it.\n\nArgs:\n    url: The URL.\n        It holds the host and the path.\n\"\"\"\n";
        assert!(prose(text, DocstringStyle::Google)?.contains("The URL.\nIt holds the host and the path."));
        let text = "\"\"\"Send it.\n\n.. note::\n    Take care with the host.\n\"\"\"\n";
        assert!(prose(text, DocstringStyle::Sphinx)?.contains("Take care with the host."));
        Ok(())
    }

    #[test]
    fn a_line_of_a_style_that_a_docstring_does_not_use_is_plain_prose() -> TestResult {
        let text =
            "\"\"\"Send it.\n\nThe notes follow.\n\n    An aside in plain prose.\n\n    >>> run()\n    1\n\"\"\"\n";
        for style in STYLE_NAMES {
            let got = prose(text, style)?;
            assert!(got.contains("The notes follow."), "{style:?}: {got:?}");
            assert!(got.contains("An aside in plain prose."), "{style:?}: {got:?}");
            assert!(!got.contains(">>>"), "{style:?}: {got:?}");
        }
        Ok(())
    }

    #[test]
    fn a_title_a_doctest_and_a_literal_block_are_not_prose_in_any_style() -> TestResult {
        let text = concat!(
            "\"\"\"requests.utils\n~~~~~~~~~~~~~~\n\nThe helpers.\n\n>>> f()\n['a', 'b']\n\n",
            "Use it::\n\n    code()\n\nDone here.\n\n----\n\nEnd.\n\"\"\"\n"
        );
        for style in STYLE_NAMES {
            let got = prose(text, style)?;
            for markup in ["requests.utils", "~~~~", "[", "code()", "----", "::"] {
                assert!(!got.contains(markup), "{style:?}: markup {markup:?} is prose in {got:?}");
            }
            for description in ["The helpers.", "Use it:", "Done here.", "End."] {
                assert!(got.contains(description), "{style:?}: description {description:?} is missing in {got:?}");
            }
        }
        Ok(())
    }

    #[test]
    fn the_term_of_a_definition_list_is_not_prose_and_its_text_is() -> TestResult {
        let text = "\"\"\"Send it.\n\nUnix (POSIX):\n    The home folder of the user.\n\"\"\"\n";
        for style in STYLE_NAMES {
            let got = prose(text, style)?;
            assert!(!got.contains("Unix"), "{style:?}: {got:?}");
            assert!(got.contains("The home folder of the user."), "{style:?}: {got:?}");
        }
        Ok(())
    }
}
