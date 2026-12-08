// SPDX-License-Identifier: MIT
//! Strips comment delimiters, indentation, and decorative star runs from raw comment tokens.

use std::sync::OnceLock;

use regex::Regex;

use crate::document::splitlines;

use super::{BANNER_RUN, is_banner};

fn lua_long_bracket_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A--\[(=*)\["))
}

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
pub(super) fn split_line_comment(raw: &str, base: &str) -> (String, String) {
    let Some(ch) = base.chars().next() else {
        return (String::new(), raw.to_string());
    };
    let run_chars = raw.chars().take_while(|&c| c == ch).count();
    let run_bytes: usize = raw.chars().take(run_chars).map(char::len_utf8).sum();
    if base == "//" && (run_chars == 3 || raw.starts_with("//!")) {
        let len = 3.min(raw.len());
        let rest = &raw[len..];
        return (raw[..len].to_string(), rest.strip_prefix(' ').unwrap_or(rest).to_string());
    }
    let base_chars = base.chars().count();
    if base_chars < run_chars && run_chars < BANNER_RUN && raw[run_bytes..].trim().is_empty() {
        return (raw[..run_bytes].to_string(), String::new());
    }
    let extra_bytes = usize::from(base == "//" && matches!(raw.as_bytes().get(2), Some(b'/' | b'!')));
    let old_bytes = (base.len() + extra_bytes).min(raw.len());
    let old = &raw[old_bytes..];
    if run_chars <= base_chars || raw[run_bytes..].trim().is_empty() || is_banner(old) {
        return (raw[..old_bytes].to_string(), old.strip_prefix(' ').unwrap_or(old).to_string());
    }
    let rest = &raw[run_bytes..];
    (raw[..run_bytes].to_string(), rest.strip_prefix(' ').unwrap_or(rest).to_string())
}

fn byte_of_char(text: &str, char_idx: usize) -> usize {
    if char_idx == 0 {
        return 0;
    }
    text.char_indices().nth(char_idx).map_or(text.len(), |(byte, _)| byte)
}

fn indent_chars(line: &str) -> usize {
    line.chars().take_while(|c| c.is_whitespace()).count()
}

fn dedent_lines(lines: &[String]) -> Vec<String> {
    let common = lines.iter().filter(|line| !line.trim().is_empty()).map(|line| indent_chars(line)).min().unwrap_or(0);
    lines
        .iter()
        .map(|line| {
            let byte = byte_of_char(line, common);
            line[byte..].to_string()
        })
        .collect()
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

fn block_lines(body: &str) -> Vec<String> {
    let raw = splitlines(body);
    if raw.is_empty() {
        return Vec::new();
    }
    let mut is_plain = Vec::with_capacity(raw.len().saturating_sub(1));
    let mut plain_inputs = Vec::new();
    for &line in &raw[1..] {
        let trimmed = line.trim_start();
        if trimmed.starts_with('*') && !trimmed.starts_with("*/") {
            is_plain.push(false);
        } else {
            is_plain.push(true);
            plain_inputs.push(line.to_string());
        }
    }
    let mut plain = dedent_lines(&plain_inputs).into_iter();
    let mut middle = Vec::with_capacity(raw.len().saturating_sub(1));
    for (&line, plain_flag) in raw[1..].iter().zip(is_plain) {
        if plain_flag {
            middle.push(plain.next().unwrap_or_default());
        } else {
            middle.push(strip_leading_star(line).to_string());
        }
    }
    let mut result = vec![raw[0].trim().to_string()];
    for line in dedent_lines(&middle) {
        result.push(line.trim_end().to_string());
    }
    result
}

fn strip_star_runs(raw: &str, body: &str, lines: &mut [String]) {
    if let Some(first_raw) = splitlines(body).first() {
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
    let split = splitlines(raw);
    let first = split.first().copied().unwrap_or("");
    let (marker, text) = split_line_comment(first, base);
    let mut parts = vec![text];
    if split.len() > 1 {
        for &line in &split[1..] {
            let stripped = line.trim_start();
            if stripped.starts_with(base) {
                parts.push(split_line_comment(stripped, base).1);
            } else {
                parts.push(line.to_string());
            }
        }
    }
    (marker, parts)
}

/// Strips delimiters and leading stars from a raw comment token and returns `(marker, lines)`.
pub(super) fn strip_comment_delimiters(raw: &str) -> (String, Vec<String>) {
    if raw.starts_with("//") {
        return line_comment_parts(raw, "//");
    }
    if raw.starts_with('#') {
        return line_comment_parts(raw, "#");
    }
    if let Some(caps) = lua_long_bracket_regex().captures(raw) {
        let full = caps.get(0).map_or(0, |m| m.end());
        let eq = caps.get(1).map_or("", |m| m.as_str());
        let suffix = format!("]{eq}]");
        let body = raw[full..].strip_suffix(&suffix).unwrap_or(&raw[full..]);
        let mut lines: Vec<String> = splitlines(body).into_iter().map(|s| s.trim().to_string()).collect();
        if lines.is_empty() {
            lines.push(String::new());
        }
        return ("--[[".to_string(), lines);
    }
    if raw.starts_with("--") {
        let (marker, text) = split_line_comment(raw, "--");
        return (marker, vec![text]);
    }
    if let Some(rest) = raw.strip_prefix("<!--") {
        let body = rest.strip_suffix("-->").unwrap_or(rest);
        let mut lines: Vec<String> = splitlines(body).into_iter().map(|s| s.trim().to_string()).collect();
        if lines.is_empty() {
            lines.push(String::new());
        }
        return ("<!--".to_string(), lines);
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
        if lines.is_empty() {
            lines.push(String::new());
        }
        let marker = match doc {
            Some(m) => format!("/*{m}"),
            None => "/*".to_string(),
        };
        return (marker, lines);
    }
    (String::new(), vec![raw.trim().to_string()])
}
