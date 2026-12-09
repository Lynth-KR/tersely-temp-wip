// SPDX-License-Identifier: MIT
//! This module strips comment delimiters, indentation, and decorative star runs from raw comment tokens.

use std::sync::LazyLock;

use regex::Regex;

use super::{BANNER_RUN, is_banner};

static LUA_LONG_BRACKET_REGEX: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A--\[(=*)\["));

pub(super) fn doc_block_marker(raw: &str) -> Option<&'static str> {
    if raw.starts_with("/*!") {
        Some("!")
    } else if let Some(rest) = raw.strip_prefix("/**") {
        if rest.starts_with('*') || rest.starts_with('/') { None } else { Some("*") }
    } else {
        None
    }
}

/// Splits a line comment starting with `base` into its marker run and body text.
/// The first character of `base` is ASCII, so the run of it has as many bytes as characters.
pub(super) fn split_line_comment<'a>(raw: &'a str, base: &str) -> (&'a str, &'a str) {
    let Some(&first) = base.as_bytes().first() else {
        return ("", raw);
    };
    let run = raw.bytes().take_while(|&byte| byte == first).count();
    if base == "//" && (run == 3 || raw.starts_with("//!")) {
        let len = 3.min(raw.len());
        let rest = &raw[len..];
        return (&raw[..len], rest.strip_prefix(' ').unwrap_or(rest));
    }
    let base_chars = base.chars().count();
    // A longer run, such as `#####`, keeps its characters, so `is_banner` can find the banner.
    if base_chars < run && run < BANNER_RUN && raw[run..].trim().is_empty() {
        return (&raw[..run], "");
    }
    let extra_bytes = usize::from(base == "//" && matches!(raw.as_bytes().get(2), Some(b'/' | b'!')));
    let old_bytes = (base.len() + extra_bytes).min(raw.len());
    let old = &raw[old_bytes..];
    if run <= base_chars || raw[run..].trim().is_empty() || is_banner(old) {
        return (&raw[..old_bytes], old.strip_prefix(' ').unwrap_or(old));
    }
    let rest = &raw[run..];
    (&raw[..run], rest.strip_prefix(' ').unwrap_or(rest))
}

/// Returns the byte length of the whitespace that leads `line`.
fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn dedent_lines<'a>(lines: &[&'a str]) -> Vec<&'a str> {
    let common = lines.iter().filter(|line| !line.trim().is_empty()).map(|line| indent_of(line)).min().unwrap_or(0);
    lines.iter().map(|line| &line[line.floor_char_boundary(common)..]).collect()
}

fn strip_leading_star(line: &str) -> &str {
    let trimmed = line.trim_start();
    if let Some(after) = trimmed.strip_prefix('*') {
        if let Some(ws) = after.chars().next()
            && ws.is_whitespace()
        {
            return &after[ws.len_utf8()..];
        }
        return after;
    }
    trimmed
}

/// Reports whether a line of a block comment carries no leading star.
fn is_plain(line: &str) -> bool {
    let trimmed = line.trim_start();
    !trimmed.starts_with('*') || trimmed.starts_with("*/")
}

fn or_blank(mut lines: Vec<String>) -> Vec<String> {
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Returns the lines of `body` trimmed, and one empty line for an empty body.
fn trimmed_lines(body: &str) -> Vec<String> {
    or_blank(body.lines().map(|line| line.trim().to_string()).collect())
}

fn block_lines(body: &str) -> Vec<String> {
    let raw: Vec<&str> = body.lines().collect();
    if raw.is_empty() {
        return Vec::new();
    }
    let common = raw[1..]
        .iter()
        .filter(|line| is_plain(line) && !line.trim().is_empty())
        .map(|line| indent_of(line))
        .min()
        .unwrap_or(0);
    let middle: Vec<&str> = raw[1..]
        .iter()
        .map(|&line| if is_plain(line) { &line[line.floor_char_boundary(common)..] } else { strip_leading_star(line) })
        .collect();
    let mut result = vec![raw[0].trim().to_string()];
    for line in dedent_lines(&middle) {
        result.push(line.trim_end().to_string());
    }
    result
}

fn strip_star_runs(raw: &str, body: &str, lines: &mut [String]) {
    if let Some(first_raw) = body.lines().next() {
        let first = first_raw.trim();
        if first.starts_with('*') && !first.trim_matches('*').is_empty() && !is_banner(first) {
            lines[0] = first.trim_start_matches('*').trim().to_string();
        }
    }
    if let Some(last) = lines.last_mut()
        && raw.ends_with("*/")
        && last.ends_with('*')
        && !last.trim_matches('*').is_empty()
        && !is_banner(last)
    {
        *last = last.trim_end_matches('*').trim_end().to_string();
    }
}

fn line_comment_parts(raw: &str, base: &str) -> (String, Vec<String>) {
    let split: Vec<&str> = raw.lines().collect();
    let first = split.first().copied().unwrap_or("");
    let (marker, text) = split_line_comment(first, base);
    let mut parts = vec![text.to_string()];
    if split.len() > 1 {
        for &line in &split[1..] {
            let stripped = line.trim_start();
            if stripped.starts_with(base) {
                parts.push(split_line_comment(stripped, base).1.to_string());
            } else {
                parts.push(line.to_string());
            }
        }
    }
    (marker.to_string(), parts)
}

/// Strips delimiters and leading stars from a raw comment token and returns `(marker, lines)`.
pub(super) fn strip_comment_delimiters(raw: &str) -> (String, Vec<String>) {
    if raw.starts_with("//") {
        return line_comment_parts(raw, "//");
    }
    if raw.starts_with('#') {
        return line_comment_parts(raw, "#");
    }
    if let Some(caps) = LUA_LONG_BRACKET_REGEX.captures(raw) {
        let full = caps.get(0).map_or(0, |m| m.end());
        let eq = caps.get(1).map_or("", |m| m.as_str());
        let suffix = format!("]{eq}]");
        let body = raw[full..].strip_suffix(&suffix).unwrap_or(&raw[full..]);
        return ("--[[".to_string(), trimmed_lines(body));
    }
    if raw.starts_with("--") {
        let (marker, text) = split_line_comment(raw, "--");
        return (marker.to_string(), vec![text.to_string()]);
    }
    if let Some(rest) = raw.strip_prefix("<!--") {
        let body = rest.strip_suffix("-->").unwrap_or(rest);
        return ("<!--".to_string(), trimmed_lines(body));
    }
    if raw.starts_with("/*") {
        let doc = doc_block_marker(raw);
        let body_start = if doc.is_some() { 3 } else { 2 };
        let after_open = &raw[body_start..];
        let body = after_open.strip_suffix("*/").unwrap_or(after_open);
        let mut lines = block_lines(body);
        if doc.is_none() && !lines.is_empty() {
            strip_star_runs(raw, body, &mut lines);
        }
        let lines = or_blank(lines);
        let marker = match doc {
            Some(m) => format!("/*{m}"),
            None => "/*".to_string(),
        };
        return (marker, lines);
    }
    (String::new(), vec![raw.trim().to_string()])
}
