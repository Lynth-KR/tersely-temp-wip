// SPDX-License-Identifier: MIT
//! The extraction layer reads a file into the prose and the comments that the lint side checks.
//! The lint side reaches it only through the items that this file re-exports.

mod comments;
mod document;
mod error;
mod glob;
mod ignores;
mod markdown;
mod prose;
mod read;
mod roles;
mod text;
mod tokens;

// Reading: from a file kind, its text and the options to what Tersely read, and from that to a view.
pub(crate) use comments::classify::blocks;
pub(crate) use comments::doc_formats::{
    DocStyle, DocstringStyle, JsDocStyle, LuaDocStyle, RubyDocStyle, ScaladocStyle,
};
pub(crate) use comments::extract::{comments_of, language_of, readable};
pub(crate) use document::ensure_placeable;
pub(crate) use error::Error;
pub(crate) use ignores::{IgnorePattern, compile_ignore_patterns};
pub(crate) use markdown::{
    directive_comments, hard_break_lines, inline_directive_lines, is_document, is_markdown, is_rst, lead_free,
    strip_inline_directives,
};
pub(crate) use prose::{Format, comment_format, read_segments};
pub(crate) use read::{CodeRead, DocumentRead, ReadOptions, read_code, read_document, read_markdown};
pub(crate) use roles::{RoleRow, role_rows};
pub(crate) use text::Tags;

// The model: what a reader makes and the rules read.
pub(crate) use comments::classify::{Classified, NotProseReason};
pub(crate) use document::{Scope, Segment, Span, Tag, Unit, View, markdown_segment};
pub(crate) use prose::markdown::shape;

// Comment syntax, for the fix and the rules that rewrite or measure a comment line.
pub(crate) use comments::extract::{Comment, DOCSTRING, Language, is_c_block};
pub(crate) use markdown::HARD_BREAK_RE;
pub(crate) use text::{
    CONTINUATION_LEAD_RE, LINE_LEAD_RE, LIST_ITEM_RE, blank_spans, char_column, directive_find_first,
    directive_find_ranges, directive_strip_all, is_license, replace_spans_with_code,
};

// Code tokens, for the check of the changes that edit only comments.
pub(crate) use tokens::{code_lines, parse_code};

pub(crate) use glob::glob_matches;

// What the tests of the lint side build their units and views with.
#[cfg(test)]
pub(crate) use document::{Place, RawLine, places_of};
#[cfg(test)]
pub(crate) use prose::markdown::Markdown;
#[cfg(test)]
pub(crate) use prose::sentences::sentences;
#[cfg(test)]
pub(crate) use text::TagKind;

#[expect(clippy::expect_used, reason = "compiled once from a static literal regex pattern")]
fn compile_regex(pattern: &str) -> regex::Regex {
    regex::Regex::new(pattern).expect("valid static regex")
}

#[expect(clippy::expect_used, reason = "compiled once from a static literal fancy-regex pattern")]
fn compile_fancy_regex(pattern: &str) -> fancy_regex::Regex {
    fancy_regex::Regex::new(pattern).expect("valid static fancy-regex")
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    /// Returns `source` with the comments, the string literals and the character literals replaced by spaces.
    fn code_of(source: &str) -> String {
        let bytes = source.as_bytes();
        let mut out = String::with_capacity(source.len());
        let mut at = 0;
        while at < bytes.len() {
            let rest = &source[at..];
            let skipped = if rest.starts_with("//") {
                rest.find('\n').unwrap_or(rest.len())
            } else if rest.starts_with("/*") {
                rest.find("*/").map_or(rest.len(), |end| end + 2)
            } else if let Some(raw) = raw_string_len(rest) {
                raw
            } else if rest.starts_with('"') {
                quoted_len(rest)
            } else if rest.starts_with("'\"'") {
                3
            } else {
                0
            };
            if skipped == 0 {
                let ch = rest.chars().next().unwrap_or(' ');
                out.push(ch);
                at += ch.len_utf8();
            } else {
                out.extend(rest[..skipped].chars().map(|ch| if ch == '\n' { '\n' } else { ' ' }));
                at += skipped;
            }
        }
        out
    }

    /// Returns the byte length of the raw string that starts `rest`, or `None` when none starts it.
    fn raw_string_len(rest: &str) -> Option<usize> {
        let body = rest.strip_prefix('r')?;
        let hashes = body.len() - body.trim_start_matches('#').len();
        let open = body[hashes..].strip_prefix('"')?;
        let close = format!("\"{}", "#".repeat(hashes));
        let end = open.find(&close).map_or(open.len(), |end| end + close.len());
        Some(1 + hashes + 1 + end)
    }

    /// Returns the byte length of the string literal that starts `rest`.
    fn quoted_len(rest: &str) -> usize {
        let mut escaped = false;
        for (at, ch) in rest.char_indices().skip(1) {
            match ch {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => return at + 1,
                _ => {}
            }
        }
        rest.len()
    }

    fn rust_files(dir: &Path, found: &mut Vec<std::path::PathBuf>) -> std::io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir() {
                rust_files(&path, found)?;
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                found.push(path);
            }
        }
        Ok(())
    }

    #[test]
    fn extraction_refers_to_nothing_outside_itself() -> Result<(), Box<dyn std::error::Error>> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/extract");
        let mut files = Vec::new();
        rust_files(&root, &mut files)?;
        assert!(files.len() > 50, "the walk found only {} files", files.len());
        let mut outside = Vec::new();
        for path in files {
            let code = code_of(&fs::read_to_string(&path)?);
            for (index, line) in code.lines().enumerate() {
                for (at, _) in line.match_indices("crate::") {
                    let own = line[at..].starts_with("crate::extract::") || line[at..].starts_with("crate::extract;");
                    let after_word = line[..at].chars().next_back().is_some_and(|ch| ch.is_alphanumeric() || ch == '_');
                    if !own && !after_word {
                        outside.push(format!("{}:{}: {}", path.strip_prefix(&root)?.display(), index + 1, line.trim()));
                    }
                }
            }
        }
        assert!(outside.is_empty(), "paths outside src/extract:\n{}", outside.join("\n"));
        Ok(())
    }

    #[test]
    fn the_scan_skips_comments_and_literals() {
        let code =
            code_of("use crate::a; // crate::b\nlet s = \"crate::c\"; let r = r#\"crate::d\"#; let q = '\"'; crate::e");
        let found: Vec<&str> = code.match_indices("crate::").map(|(at, _)| &code[at..at + 8]).collect();
        assert_eq!(found, ["crate::a", "crate::e"]);
    }
}
