// SPDX-License-Identifier: MIT
//! Findings for Markdown files under the prose rules of `tersely`.

use std::collections::{BTreeMap, HashSet};
#[cfg(test)]
use std::fs;
#[cfg(test)]
use std::path::Path;
use std::sync::{Arc, OnceLock};

use regex::Regex;

use crate::comments::extract::Comment;
use crate::diagnostic::{Finding, Severity};
use crate::document::{Piece, Segment, Unit, View, byte_spans_to_char, markdown_segment};
use crate::ignores::{blank, compile_ignore_patterns, mask};
use crate::paths::fnmatchcase;
use crate::text::{Tags, label_of};

const MARKDOWN_GLOBS: &[&str] = &["*.md", "*.markdown"];

fn directive_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\s*<!--\s*(tersely:.*?)\s*-->\s*\z"))
}

fn vale_comment_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"(<!--\s*)(vale)\b"))
}

fn line_lead_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A[ \t]*(?:>[ \t]?)*(?:(?:[-*+]|\d{1,9}[.)])[ \t]+(?:\[[ xX]\][ \t]+)?)?"))
}

fn continuation_lead_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A[ \t]*(?:>[ \t]?)*[ \t]*"))
}

fn hard_break_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"(?: {2,}|\\)\z"))
}

fn trailing_directive_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\s*<!--\s*tersely:.*?-->\s*\\?\s*\z"))
}

/// Reports whether `path` matches a Markdown extension.
pub(crate) fn is_markdown(path: &str) -> bool {
    MARKDOWN_GLOBS.iter().any(|pat| fnmatchcase(path, pat))
}

/// Extracts `tersely:` directive comments from Markdown HTML blocks and inline HTML.
pub(crate) fn directive_comments(view: &View) -> BTreeMap<usize, Comment> {
    let mut found = BTreeMap::new();
    let re = directive_re();
    for (&number, text) in &view.html {
        if let Some(caps) = re.captures(text.trim_end_matches('\n')) {
            found.insert(
                number,
                Comment {
                    text: caps[1].to_string(),
                    marker: "<!--".to_string(),
                    code: false,
                    after_code: false,
                    column: 0,
                },
            );
        }
    }
    for (&number, pieces) in &view.inline_html {
        for text in pieces {
            if let Some(caps) = re.captures(text) {
                found.insert(
                    number,
                    Comment {
                        text: caps[1].to_string(),
                        marker: "<!--".to_string(),
                        code: false,
                        after_code: false,
                        column: 0,
                    },
                );
            }
        }
    }
    found
}

/// Returns line numbers carrying an inline `tersely:` directive after prose text.
pub(crate) fn inline_directive_lines(view: &View) -> HashSet<usize> {
    let re = directive_re();
    view.inline_html
        .iter()
        .filter(|(_, pieces)| pieces.iter().any(|text| re.is_match(text)))
        .map(|(&number, _)| number)
        .collect()
}

/// Reports standalone Vale comments such as `<!-- vale off -->` as `Suppression` errors.
pub(crate) fn vale_comments(view: &View, lines: &[String]) -> Vec<Finding> {
    let message = "Tersely does not read a comment of Vale: write a tersely: directive with a reason";
    let re = vale_comment_re();
    view.html
        .keys()
        .filter_map(|&number| {
            lines
                .get(number.saturating_sub(1))
                .filter(|line| re.is_match(line))
                .map(|_| Finding::new(number, "Suppression", message, Severity::Error, 1))
        })
        .collect()
}

/// Blanks `<!-- vale ... -->` markers, `block-ignores`, and masks `token-ignores` while keeping line numbers intact.
pub(crate) fn blanked(text: &str, block_ignores: &[String], token_ignores: &[String]) -> String {
    let text = vale_comment_re()
        .replace_all(text, |caps: &regex::Captures<'_>| format!("{}{}", &caps[1], " ".repeat(caps[2].chars().count())))
        .into_owned();

    let block_res = compile_ignore_patterns(block_ignores);
    let text = if block_res.is_empty() {
        text
    } else {
        let mut byte_spans = Vec::new();
        for re in &block_res {
            re.find_ranges(&text, &mut byte_spans);
        }
        if byte_spans.is_empty() { text } else { blank(&text, &byte_spans_to_char(&text, &byte_spans)) }
    };

    let token_res = compile_ignore_patterns(token_ignores);
    if token_res.is_empty() {
        return text;
    }
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    for line in &mut lines {
        let mut byte_spans = Vec::new();
        for re in &token_res {
            re.find_ranges(line, &mut byte_spans);
        }
        if !byte_spans.is_empty() {
            *line = mask(line, &byte_spans_to_char(line, &byte_spans));
        }
    }
    lines.join("\n")
}

/// Converts Markdown lines into a single `Segment` with ignores blanked and project labels stripped.
pub(crate) fn segment_of_file(
    lines: &[String],
    block_ignores: &[String],
    token_ignores: &[String],
    tags: &Tags,
) -> Segment {
    let joined = lines.join("\n");
    let clean_lines: Vec<String> =
        blanked(&joined, block_ignores, token_ignores).split('\n').map(str::to_string).collect();
    let mut segment = markdown_segment(&clean_lines);
    for piece in &mut segment.pieces {
        let (kind, rest) = label_of(&piece.text, tags);
        if kind == Some("line") {
            *piece = Piece { line: piece.line, text: String::new(), columns: Vec::new() };
        } else if kind == Some("paragraph") {
            let rest_owned = rest.to_string();
            let trimmed = piece.text.trim_start();
            let indent_bytes = piece.text.len() - trimmed.len();
            let indent_chars = piece.text[..indent_bytes].chars().count();
            let start_bytes = piece.text.len() - rest_owned.len();
            let start_chars = piece.text[..start_bytes].chars().count();
            let mut columns = piece.columns[..indent_chars].to_vec();
            columns.extend_from_slice(&piece.columns[start_chars..]);
            let new_text = format!("{}{}", &piece.text[..indent_bytes], rest_owned);
            *piece = Piece { line: piece.line, text: new_text, columns };
        }
    }
    segment
}

/// Populates `unit.raw` with lead-stripped line text and character column offsets.
pub(crate) fn lead_free(units: &mut [Unit], lines: &[String]) {
    for unit in units {
        let numbers = unit.line_numbers();
        let mut unit_raw = BTreeMap::new();
        for &number in &numbers {
            let line = &lines[number - 1];
            let re = if number == numbers[0] { line_lead_re() } else { continuation_lead_re() };
            let end_byte = re.find(line).map_or(0, |m| m.end());
            let end_chars = line[..end_byte].chars().count();
            unit_raw.insert(number, (line[end_byte..].to_string(), end_chars));
        }
        unit.raw = Arc::new(unit_raw);
    }
}

/// Removes inline `tersely:` directives from line ends so line width ignores trailing directives.
pub(crate) fn strip_inline_directives(view: &View, lines: &[String]) -> Vec<String> {
    let kept = inline_directive_lines(view);
    let trailing_re = trailing_directive_re();
    lines
        .iter()
        .enumerate()
        .map(|(idx, line)| {
            let number = idx + 1;
            if kept.contains(&number) { trailing_re.replace(line, "").into_owned() } else { line.clone() }
        })
        .collect()
}

/// Returns 1-based line numbers ending with a Markdown hard line break.
pub(crate) fn hard_break_lines(lines: &[String]) -> HashSet<usize> {
    let hard_re = hard_break_re();
    lines.iter().enumerate().filter_map(|(idx, line)| hard_re.is_match(line).then_some(idx + 1)).collect()
}

/// Normalizes line endings in `text` to `\n` and splits it into lines.
pub(crate) fn lines_of_text(text: &str) -> Vec<String> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    normalized.split('\n').map(str::to_string).collect()
}

/// Reads and normalizes the lines of one Markdown file from `given` or disk.
#[cfg(test)]
pub(crate) fn read_file_lines(
    root: &Path,
    path: &str,
    given: Option<&BTreeMap<String, String>>,
) -> Option<Vec<String>> {
    let text = if let Some(in_mem) = given.and_then(|map| map.get(path)) {
        in_mem.clone()
    } else {
        let file = root.join(path);
        if !file.is_file() {
            return None;
        }
        let bytes = fs::read(&file).ok()?;
        String::from_utf8_lossy(&bytes).into_owned()
    };
    Some(lines_of_text(&text))
}

/// Reads lines of Markdown files in `paths` from `given` or disk, normalizing line endings to `\n`.
#[cfg(test)]
pub(crate) fn read_lines(
    root: &Path,
    paths: &[String],
    extensions: &BTreeMap<String, String>,
    exclude: &[String],
    given: Option<&BTreeMap<String, String>>,
) -> BTreeMap<String, Vec<String>> {
    let mut texts = BTreeMap::new();
    let mut sorted_paths: Vec<&String> = paths.iter().collect();
    sorted_paths.sort();
    for path in sorted_paths {
        let kind = crate::paths::kind_path(path, extensions);
        if !is_markdown(&kind) || crate::paths::matches(path, exclude) {
            continue;
        }
        if let Some(lines) = read_file_lines(root, path, given) {
            texts.insert(path.clone(), lines);
        }
    }
    texts
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;

    #[test]
    fn read_lines_normalizes_crlf_and_preserves_trailing_empty_line() -> Result<(), Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("a.md");
        fs::write(&file, "Line one.\r\n\r\nLine two.\r\n")?;
        let mut given = BTreeMap::new();
        given.insert("b.md".to_string(), "Line one.\r\n\r\nLine two.\r\n".to_string());
        let paths = vec!["a.md".to_string(), "b.md".to_string(), "skip.py".to_string()];
        let out = read_lines(dir.path(), &paths, &BTreeMap::new(), &[], Some(&given));
        assert_eq!(out["a.md"], vec!["Line one.", "", "Line two.", ""]);
        assert_eq!(out["b.md"], vec!["Line one.", "", "Line two.", ""]);
        assert!(!out.contains_key("skip.py"));
        Ok(())
    }

    #[test]
    fn segment_of_file_handles_unicode_token_ignores_and_labels() {
        let tags =
            Tags { paragraph: HashSet::from(["cause:".to_string()]), line: HashSet::from(["Guide:".to_string()]) };
        let token_ignores = vec![r"\bMathOpt\b".to_string()];
        let lines =
            vec!["\u{00a0}cause: café.".to_string(), "Guide: docs/a.md".to_string(), "Café MathOpt text.".to_string()];
        let seg = segment_of_file(&lines, &[], &token_ignores, &tags);
        assert_eq!(seg.pieces[0].text, "\u{00a0}café.");
        assert_eq!(seg.pieces[0].columns, vec![Some(0), Some(8), Some(9), Some(10), Some(11), Some(12)]);
        assert_eq!(seg.pieces[1].text, "");
        assert_eq!(seg.pieces[1].columns, Vec::new());
        assert_eq!(seg.pieces[2].text, "Café `_____` text.");
        assert_eq!(seg.pieces[2].columns.len(), seg.pieces[2].text.chars().count());
    }

    #[test]
    fn blanked_replaces_vale_comments_and_ignores() {
        let _ = (blank, mask);
        let block_ignores = vec![r"Skip block\.".to_string()];
        let text = "<!-- vale off -->\nSkip block.\nKeep.";
        let out = blanked(text, &block_ignores, &[]);
        assert_eq!(out, "<!--      off -->\n           \nKeep.");
    }

    #[test]
    fn lead_free_records_unicode_char_column() -> Result<(), Box<dyn Error>> {
        let mut unit = Unit::new(
            "text".to_string(),
            "Alpha.".to_string(),
            (0..6).map(|c| Some((1, c + 4))).collect(),
            vec![(0, 6)],
        );
        let lines = vec!["> - Alpha.".to_string()];
        let mut units = vec![unit];
        lead_free(&mut units, &lines);
        assert_eq!(units[0].raw.get(&1), Some(&("Alpha.".to_string(), 4)));
        unit = units.pop().ok_or("missing unit")?;
        assert_eq!(unit.line_numbers(), vec![1]);
        Ok(())
    }
}
