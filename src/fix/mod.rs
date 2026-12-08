// SPDX-License-Identifier: MIT
//! Computes and applies safe layout edits and unsafe term replacements using reusable Vale sessions.

mod comments;
mod markdown;
mod reflow;
mod terms;

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use similar::{Algorithm, TextDiff};

use crate::config::{Config, Resolver};
use crate::diagnostic::{Finding, source_order};
use crate::engine::{check_text, run_with_pool};
use crate::error::{Error, Result};
use crate::markdown::is_markdown;
use crate::rules::{is_layout_rule, sorted_unique};
use crate::text::lines_with_starts;
use crate::vale::ValePool;

use comments::comment_edits;
use markdown::markdown_edits;
use terms::unsafe_term_edits;

const FIX_ROUNDS: usize = 10;

/// Replacement of UTF-8 bytes in `start..end` of source text with `text`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Edit {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) text: String,
}

/// Result of applying multi-round automated fixes across checked files.
pub(crate) struct FixOutcome {
    pub(crate) findings: Vec<(String, Finding)>,
    pub(crate) changed: BTreeMap<String, (String, String)>,
}

pub(super) struct ReflowContext<'a> {
    pub(super) path: &'a str,
    pub(super) kind: &'a str,
    pub(super) lines: &'a [String],
    pub(super) starts: &'a [usize],
    pub(super) newline: &'a str,
    pub(super) layout: &'a HashSet<usize>,
    pub(super) config: &'a Config,
}

/// Computes edits for `found` in `text` at `path`, returning byte-indexed `Edit` entries.
pub(crate) fn edits_of(
    path: &str,
    text: &str,
    found: &[Finding],
    config: &Config,
    unsafe_fixes: bool,
    vale: &mut ValePool,
) -> Result<Vec<Edit>> {
    let layout: HashSet<usize> = found.iter().filter(|f| is_layout_rule(&f.rule)).map(|f| f.line).collect();
    if layout.is_empty() && !unsafe_fixes {
        return Ok(Vec::new());
    }
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let (lines, starts) = lines_with_starts(text);
    let lines: Vec<String> = lines.into_iter().map(str::to_string).collect();
    let kind = config.kind(path);
    let ctx = ReflowContext { path, kind: &kind, lines: &lines, starts: &starts, newline, layout: &layout, config };

    let mut edits = Vec::new();
    if !layout.is_empty() && !is_markdown(&kind) {
        edits.extend(comment_edits(&ctx, text, vale)?);
    }
    if !layout.is_empty() && is_markdown(&kind) {
        edits.extend(markdown_edits(&ctx, found, vale)?);
    }
    if unsafe_fixes {
        edits.extend(unsafe_term_edits(text, &lines, &starts, found, config));
    }
    Ok(edits)
}

/// Applies `edits` to `text` in byte order after dropping the repeats, and skips an edit that overlaps an earlier one.
pub(crate) fn apply(text: &str, edits: Vec<Edit>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for edit in sorted_unique(edits) {
        if edit.start < at {
            continue;
        }
        out.push_str(&text[at..edit.start]);
        out.push_str(&edit.text);
        at = edit.end;
    }
    out.push_str(&text[at..]);
    out
}

/// Iteratively computes and applies automated edits across `paths` up to convergence.
pub(crate) fn fix_all(
    root: &Path,
    paths: &[String],
    resolver: &mut Resolver,
    texts: &BTreeMap<String, String>,
    unsafe_fixes: bool,
) -> Result<FixOutcome> {
    fix_all_with_pool(root, paths, resolver, texts, unsafe_fixes, &mut ValePool::new())
}

/// Does the work of `fix_all` with `vale`.
fn fix_all_with_pool(
    root: &Path,
    paths: &[String],
    resolver: &mut Resolver,
    texts: &BTreeMap<String, String>,
    unsafe_fixes: bool,
    vale: &mut ValePool,
) -> Result<FixOutcome> {
    let mut current = texts.clone();
    let mut old: BTreeMap<String, String> = BTreeMap::new();
    let mut found = run_with_pool(root, paths, resolver, &current, vale)?;
    // The first round fixes every file with findings, and then only the files that the last round changed.
    let mut todo: Option<Vec<String>> = None;

    for _ in 0..FIX_ROUNDS {
        // `found` stays sorted by path.
        // Only the findings of a changed file can differ after a round.
        let mut changed_paths: Vec<String> = Vec::new();
        for group in found.chunk_by(|a, b| a.0 == b.0) {
            let path = &group[0].0;
            if todo.as_ref().is_some_and(|todo| todo.binary_search(path).is_err()) {
                continue;
            }
            let items: Vec<Finding> = group.iter().map(|(_, finding)| finding.clone()).collect();
            let text = if let Some(in_mem) = current.get(path) {
                in_mem.clone()
            } else {
                let bytes = fs::read(root.join(path)).map_err(|err| Error::io(path, err))?;
                String::from_utf8_lossy(&bytes).into_owned()
            };
            let settings = resolver.for_path(path)?;
            let edits = edits_of(path, &text, &items, &settings, unsafe_fixes, vale)?;
            let new = apply(&text, edits);
            if new != text {
                old.entry(path.clone()).or_insert(text);
                current.insert(path.clone(), new);
                changed_paths.push(path.clone());
            }
        }
        if changed_paths.is_empty() {
            break;
        }
        let rechecked = run_with_pool(root, &changed_paths, resolver, &current, vale)?;
        found.retain(|(path, _)| changed_paths.binary_search(path).is_err());
        found.extend(rechecked);
        found.sort_by(source_order);
        todo = Some(changed_paths);
    }

    let changed = old
        .into_iter()
        .map(|(path, orig)| {
            let updated = current.remove(&path).unwrap_or_default();
            (path, (orig, updated))
        })
        .collect();
    Ok(FixOutcome { findings: found, changed })
}

/// Iteratively computes and applies automated edits to one in-memory buffer up to convergence.
pub(crate) fn fix_text(
    path: &str,
    text: &str,
    settings: &Config,
    unsafe_fixes: bool,
    vale: &mut ValePool,
) -> Result<(Vec<Finding>, String)> {
    let mut current = text.to_string();
    let mut found = check_text(path, &current, settings, vale)?;
    for _ in 0..FIX_ROUNDS {
        let edits = edits_of(path, &current, &found, settings, unsafe_fixes, vale)?;
        let next = apply(&current, edits);
        if next == current {
            break;
        }
        current = next;
        found = check_text(path, &current, settings, vale)?;
    }
    Ok((found, current))
}

/// Renders unified diffs for all modified files in `changed`.
pub(crate) fn format_diff(changed: &BTreeMap<String, (String, String)>) -> String {
    let mut diff = String::new();
    for (path, (old_text, new_text)) in changed {
        let old_lines: Vec<&str> = old_text.split_inclusive('\n').collect();
        let new_lines: Vec<&str> = new_text.split_inclusive('\n').collect();
        let text_diff = TextDiff::configure()
            .algorithm(Algorithm::RawMyers)
            .newline_terminated(true)
            .diff_slices(&old_lines, &new_lines);
        let _ = write!(
            diff,
            "{}",
            text_diff.unified_diff().context_radius(3).header(&format!("a/{path}"), &format!("b/{path}"))
        );
    }
    diff
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comments::extract::comments_of;
    use crate::diagnostic::Severity;
    use crate::engine::{classify_source, markdown_findings, source_findings};
    use crate::markdown::segment_of_file;
    use crate::vale::{prepare_vale_styles, read_prose};
    use std::error::Error;

    #[test]
    fn apply_deduplicates_drops_overlaps_and_handles_utf8() -> std::result::Result<(), Box<dyn Error>> {
        let text = "Café audit and café.";
        let start1 = "Café ".len();
        let end1 = start1 + "audit".len();
        let start2 = text.rfind("café").ok_or("missing lowercase café")?;
        let end2 = start2 + "café".len();
        let edits = vec![
            Edit { start: start1, end: end1, text: "check".to_string() },
            Edit { start: start1, end: end1, text: "check".to_string() },
            Edit { start: start1 + 1, end: end1, text: "skip".to_string() },
            Edit { start: start2, end: end2, text: "coffee".to_string() },
        ];
        assert_eq!(apply(text, edits), "Café check and coffee.");
        Ok(())
    }

    #[test]
    fn edits_of_reflows_comments_with_crlf_and_unicode() -> std::result::Result<(), Box<dyn Error>> {
        let styles = prepare_vale_styles()?;
        let text = "int x;\r\n// Café holds\r\n// one entry. It works.\r\n";
        let cfg = Config::default();
        let comments = comments_of("a.cpp", text).ok_or("expected C++ comments")?;
        let source = classify_source("a.cpp", text, &cfg, comments);
        let mut segs = BTreeMap::new();
        segs.insert("a.cpp".to_string(), source.classified.segments.clone());
        let sources = BTreeMap::from([("a.cpp".to_string(), source.lines.as_slice())]);
        let (views, alerts) = read_prose(&styles, &segs, &sources, &cfg.terms)?;
        let found = source_findings("a.cpp", &source, &views["a.cpp"], &cfg, alerts["a.cpp"].clone());
        let mut vale = ValePool::new();
        let edits = edits_of("a.cpp", text, &found, &cfg, false, &mut vale)?;
        let after = apply(text, edits);
        assert_eq!(after, "int x;\r\n// Café holds one entry.\r\n// It works.\r\n");
        Ok(())
    }

    #[test]
    fn edits_of_splits_markdown_sentences_with_unicode_and_unsafe_terms() -> std::result::Result<(), Box<dyn Error>> {
        let styles = prepare_vale_styles()?;
        let text = "> - Café audit. **Parse** it.\r\n";
        let mut terms = BTreeMap::new();
        terms.insert("check".to_string(), vec!["audit".to_string()]);
        let cfg = Config { terms, ..Config::default() };
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        let mut segs = BTreeMap::new();
        segs.insert(
            "a.md".to_string(),
            vec![segment_of_file(&lines, cfg.block_patterns(), cfg.token_patterns(), cfg.tags())],
        );
        let sources = BTreeMap::from([("a.md".to_string(), lines.as_slice())]);
        let (views, alerts) = read_prose(&styles, &segs, &sources, &cfg.terms)?;
        let mut view = views["a.md"].clone();
        let found = markdown_findings("a.md", &lines, &mut view, alerts["a.md"].clone(), &cfg);
        let mut vale = ValePool::new();
        let edits = edits_of("a.md", text, &found, &cfg, true, &mut vale)?;
        let after = apply(text, edits);
        assert_eq!(after, "> - Café audit.\r\n>   **Parse** it.\r\n");

        let second_lines: Vec<String> = after.lines().map(str::to_string).collect();
        let mut second_segs = BTreeMap::new();
        second_segs.insert(
            "a.md".to_string(),
            vec![segment_of_file(&second_lines, cfg.block_patterns(), cfg.token_patterns(), cfg.tags())],
        );
        let second_sources = BTreeMap::from([("a.md".to_string(), second_lines.as_slice())]);
        let (second_views, second_alerts) = read_prose(&styles, &second_segs, &second_sources, &cfg.terms)?;
        let mut second_view = second_views["a.md"].clone();
        let second_found =
            markdown_findings("a.md", &second_lines, &mut second_view, second_alerts["a.md"].clone(), &cfg);
        let second_edits = edits_of("a.md", &after, &second_found, &cfg, true, &mut vale)?;
        let second_after = apply(&after, second_edits);
        assert_eq!(second_after, "> - Café check.\r\n>   **Parse** it.\r\n");

        let mut term_finding = Finding::new(1, "Terms", "replace", Severity::Warning, 10);
        term_finding.length = 5;
        term_finding.replacement = Some("check".to_string());
        let safe_only = edits_of("a.md", text, &[term_finding.clone()], &cfg, false, &mut vale)?;
        assert_eq!(safe_only, Vec::new());
        let unsafe_ed = edits_of("a.md", text, &[term_finding], &cfg, true, &mut vale)?;
        assert_eq!(apply(text, unsafe_ed), "> - Café check. **Parse** it.\r\n");
        Ok(())
    }

    #[test]
    fn fix_all_rechecks_only_the_changed_files_and_reports_the_findings_of_all()
    -> std::result::Result<(), Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        let terms = BTreeMap::from([("check".to_string(), vec!["audit".to_string()])]);
        let cfg = Config { terms, ..Config::default() };
        let mut resolver = Resolver::new(dir.path().to_path_buf(), Some(cfg));
        let texts = BTreeMap::from([
            ("a.md".to_string(), "- Run audit. Check output.\n".to_string()),
            ("b.md".to_string(), "Do not leave out a step.\n".to_string()),
            ("c.md".to_string(), "Run the check.\n".to_string()),
        ]);
        let paths: Vec<String> = texts.keys().cloned().collect();
        let outcome = fix_all(dir.path(), &paths, &mut resolver, &texts, true)?;
        assert_eq!(outcome.changed.keys().collect::<Vec<_>>(), ["a.md"]);

        let mut after = texts.clone();
        after.insert("a.md".to_string(), outcome.changed["a.md"].1.clone());
        let all = run_with_pool(dir.path(), &paths, &mut resolver, &after, &mut ValePool::new())?;
        assert_eq!(outcome.findings, all);
        assert!(outcome.findings.iter().any(|(path, finding)| path == "b.md" && finding.rule == "PhrasalVerbs"));
        Ok(())
    }

    #[test]
    fn fix_all_does_not_read_an_unchanged_file_again_in_a_later_round() -> std::result::Result<(), Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        let terms = BTreeMap::from([("check".to_string(), vec!["audit".to_string()])]);
        let cfg = Config { terms, line_length: 80, ..Config::default() };
        let mut resolver = Resolver::new(dir.path().to_path_buf(), Some(cfg));
        let trailing =
            "x = 1  # a comment after the code stays on its line, however long it grows, so a fix cannot break it.";
        let texts = BTreeMap::from([
            ("a.md".to_string(), "- Run audit. Check output.\n".to_string()),
            ("u.py".to_string(), format!("{trailing}\n")),
        ]);
        let paths: Vec<String> = texts.keys().cloned().collect();
        let before = run_with_pool(dir.path(), &paths, &mut resolver, &texts, &mut ValePool::new())?;
        assert!(before.iter().any(|(path, finding)| path == "u.py" && finding.rule == "LineLength"));
        let outcome = fix_all(dir.path(), &paths, &mut resolver, &texts, true)?;
        assert_eq!(outcome.changed.keys().collect::<Vec<_>>(), ["a.md"]);

        let mut counted = ValePool::new();
        let again = fix_all_with_pool(dir.path(), &paths, &mut resolver, &texts, true, &mut counted)?;
        assert_eq!(again.findings, outcome.findings);
        // The check, the fix of each file, the check of `a.md` again, and the second fix of `a.md` alone.
        assert_eq!(counted.calls, 5);
        Ok(())
    }

    #[test]
    fn fix_all_converges_and_formats_unified_diff() -> std::result::Result<(), Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        let terms = BTreeMap::from([("check".to_string(), vec!["audit".to_string()])]);
        let cfg = Config { terms, ..Config::default() };
        let mut resolver = Resolver::new(dir.path().to_path_buf(), Some(cfg));
        let texts = BTreeMap::from([("a.md".to_string(), "- Run audit. Check output.\n".to_string())]);
        let outcome = fix_all(dir.path(), &["a.md".to_string()], &mut resolver, &texts, true)?;
        assert_eq!(outcome.changed["a.md"].1, "- Run check.\n  Check output.\n");
        let diff = format_diff(&outcome.changed);
        assert!(diff.contains("--- a/a.md\n"));
        assert!(diff.contains("+++ b/a.md\n"));
        assert!(diff.contains("+- Run check.\n"));
        Ok(())
    }

    fn one_diff(old: &str, new: &str) -> String {
        format_diff(&BTreeMap::from([("f.txt".to_string(), (old.to_string(), new.to_string()))]))
    }

    #[test]
    fn format_diff_is_empty_for_equal_texts() {
        assert_eq!(one_diff("one\ntwo\n", "one\ntwo\n"), "");
    }

    #[test]
    fn format_diff_splits_far_changes_into_hunks_with_three_lines_of_context() {
        let diff = one_diff("a\nb\nc\nd\ne\nf\ng\nh\ni\nj\n", "a\nx\nc\nd\ne\nf\ng\nh\ni\ny\n");
        let expected = "\
--- a/f.txt
+++ b/f.txt
@@ -1,5 +1,5 @@
 a
-b
+x
 c
 d
 e
@@ -7,4 +7,4 @@
 g
 h
 i
-j
+y
";
        assert_eq!(diff, expected);
    }

    #[test]
    fn format_diff_handles_empty_old_text_and_a_missing_final_newline() {
        assert_eq!(
            one_diff("", "hello"),
            "--- a/f.txt\n+++ b/f.txt\n@@ -0,0 +1 @@\n+hello\n\\ No newline at end of file\n"
        );
        assert_eq!(
            one_diff("a\n", "a\nb"),
            "--- a/f.txt\n+++ b/f.txt\n@@ -1 +1,2 @@\n a\n+b\n\\ No newline at end of file\n"
        );
    }
}
