// SPDX-License-Identifier: MIT
//! This module is the fallback character-by-character comment scanner for formats without a Tree-sitter grammar.

use super::Comment;
use super::delimiters::{doc_block_marker, split_line_comment};
use super::languages::Syntax;
use std::collections::BTreeMap;

/// Scans comments from `text` using the fallback `syntax` rules.
pub(super) fn scan(text: &str, syntax: &Syntax) -> BTreeMap<usize, Comment> {
    let mut found = BTreeMap::new();
    let mut block: Option<(&str, &str)> = None;
    let mut block_marker = String::new();
    let mut quote: Option<char> = None;

    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        if syntax.one_line_quotes {
            quote = None;
        }
        let mut parts: Vec<String> = Vec::new();
        let mut marker = String::new();
        let mut after_code: Option<usize> = None;
        let continued = block.is_some();
        let mut at = 0usize;

        while at < line.len() {
            if let Some((_, close)) = block {
                if marker.is_empty() {
                    marker.clone_from(&block_marker);
                }
                if let Some(rel_end) = line[at..].find(close) {
                    let end = at + rel_end;
                    parts.push(line[at..end].to_string());
                    at = end + close.len();
                    block = None;
                    continue;
                }
                parts.push(line[at..].to_string());
                break;
            }

            let Some(ch) = line[at..].chars().next() else {
                break;
            };
            if let Some(q) = quote {
                if ch == '\\' {
                    at += 1;
                    if let Some(escaped) = line[at..].chars().next() {
                        at += escaped.len_utf8();
                    }
                    continue;
                }
                if ch == q {
                    quote = None;
                }
                at += ch.len_utf8();
                continue;
            }
            if syntax.quotes.contains(ch) {
                quote = Some(ch);
                at += ch.len_utf8();
                continue;
            }
            if let Some(line_marker) = syntax.line
                && line[at..].starts_with(line_marker)
            {
                let after_blank = at == 0 || line[..at].chars().next_back().is_some_and(char::is_whitespace);
                let escaped = at > 0 && line[..at].ends_with('\\');
                // A `#` inside a value, such as `a#b` in YAML or TOML, opens no comment.
                // An escaped `\%` in TeX opens none either.
                if (line_marker != "#" || after_blank) && (line_marker != "%" || !escaped) {
                    if parts.is_empty() && !continued && !line[..at].trim().is_empty() {
                        after_code = Some(at);
                    }
                    if matches!(line_marker, "//" | "#" | "%") {
                        let (m, body) = split_line_comment(&line[at..], line_marker);
                        marker = m.to_string();
                        parts.push(body.to_string());
                    } else {
                        marker = line_marker.to_string();
                        parts.push(line[at + line_marker.len()..].to_string());
                    }
                    break;
                }
            }
            if let Some(&opener) = syntax.blocks.iter().find(|&&(open, _)| line[at..].starts_with(open)) {
                if parts.is_empty() && !continued && !line[..at].trim().is_empty() && after_code.is_none() {
                    after_code = Some(at);
                }
                let open_at = at;
                block = Some(opener);
                block_marker = opener.0.to_string();
                at += opener.0.len();
                if opener.0 == "/*"
                    && let Some(doc) = doc_block_marker(&line[open_at..])
                {
                    block_marker = format!("/*{doc}");
                    at += 1;
                }
                continue;
            }
            at += ch.len_utf8();
        }

        if !parts.is_empty() {
            let mut text_part =
                parts.iter().map(|part| part.trim()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
            if let Some(after) = text_part.strip_prefix('*')
                && !after.starts_with('/')
            {
                text_part = if let Some(ws) = after.chars().next()
                    && ws.is_whitespace()
                {
                    after[ws.len_utf8()..].to_string()
                } else {
                    after.to_string()
                };
            }
            found.insert(number, Comment { text: text_part, marker, code: false, after_code });
        }
    }
    found
}
