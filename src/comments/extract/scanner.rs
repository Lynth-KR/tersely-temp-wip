// SPDX-License-Identifier: MIT
//! Fallback character-by-character comment scanner for formats without a Tree-sitter grammar.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use regex::Regex;

use crate::document::splitlines;

use super::Comment;
use super::delimiters::{doc_block_marker, split_line_comment};
use super::languages::Syntax;

fn char_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A'(?:\\[^']*|[^'\\])'"))
}

/// Scans comments from `text` using the fallback `syntax` rules.
pub(super) fn scan(text: &str, syntax: &Syntax) -> BTreeMap<usize, Comment> {
    let mut found = BTreeMap::new();
    let mut block: Option<(&str, &str)> = None;
    let mut block_marker = String::new();
    let mut quote: Option<char> = None;
    let char_re = char_regex();

    for (index, line) in splitlines(text).into_iter().enumerate() {
        let number = index + 1;
        if syntax.one_line_quotes {
            quote = None;
        }
        let mut parts: Vec<String> = Vec::new();
        let mut marker = String::new();
        let mut after_code = false;
        let mut column = 0usize;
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
            if ch == '\'' && syntax.chars {
                if let Some(matched) = char_re.find(&line[at..]) {
                    at += matched.end();
                } else {
                    at += ch.len_utf8();
                }
                continue;
            }
            if let Some(line_marker) = syntax.line
                && line[at..].starts_with(line_marker)
            {
                let after_blank = at == 0 || line[..at].chars().next_back().is_some_and(char::is_whitespace);
                let escaped = at > 0 && line[..at].ends_with('\\');
                if (line_marker != "#" || after_blank) && (line_marker != "%" || !escaped) {
                    if parts.is_empty() && !continued && !line[..at].trim().is_empty() {
                        after_code = true;
                        column = line[..at].chars().count();
                    }
                    if matches!(line_marker, "//" | "#" | "%") {
                        let (m, body) = split_line_comment(&line[at..], line_marker);
                        marker = m;
                        parts.push(body);
                    } else {
                        marker = line_marker.to_string();
                        parts.push(line[at + line_marker.len()..].to_string());
                    }
                    break;
                }
            }
            if let Some(&opener) = syntax.blocks.iter().find(|&&(open, _)| line[at..].starts_with(open)) {
                if parts.is_empty() && !continued && !line[..at].trim().is_empty() && !after_code {
                    after_code = true;
                    column = line[..at].chars().count();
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
            found.insert(number, Comment { text: text_part, marker, code: false, after_code, column });
        }
    }
    found
}
