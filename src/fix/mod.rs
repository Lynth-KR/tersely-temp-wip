// SPDX-License-Identifier: MIT
//! This module computes and applies safe layout edits and unsafe term replacements .

mod comments;
mod markdown;
mod reflow;
mod terms;

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use similar::TextDiff;

use crate::config::{Config, Resolver};
use crate::diagnostic::{Finding, PathFinding};
use crate::diff::DiffAlgorithm;
use crate::engine::{Reuse, Stdin, check_text_for_fix, run_for_fix};
use crate::error::{Error, Result};
use crate::markdown::{is_markdown, is_rst};
use crate::text::{lines_with_starts, sorted_unique};

use comments::comment_edits;
use markdown::markdown_edits;
use terms::term_edits;

// The cap stops two fixes that undo each other from looping forever.
const FIX_ROUNDS: usize = 10;

/// An `Edit` replaces the UTF-8 bytes in `start..end` of source text with `text`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Edit {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) text: String,
}

/// A `Changed` holds the text of a file before and after the fixes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Changed {
    pub(crate) before: String,
    pub(crate) after: String,
}

/// A `FixOutcome` is the result of applying multi-round automated fixes across checked files.
pub(crate) struct FixOutcome {
    pub(crate) findings: Vec<PathFinding>,
    pub(crate) changed: BTreeMap<String, Changed>,
}

pub(super) struct ReflowContext<'a> {
    pub(super) path: &'a str,
    pub(super) kind: &'a str,
    pub(super) lines: &'a [&'a str],
    pub(super) starts: &'a [usize],
    pub(super) newline: &'a str,
    pub(super) layout: &'a HashSet<usize>,
    pub(super) config: &'a Config,
}

/// Computes edits for `found` in `text` at `path`, returning byte-indexed `Edit` entries.
pub(crate) fn edits_of<'a>(
    path: &str,
    text: &str,
    found: impl IntoIterator<Item = &'a Finding> + Clone,
    config: &Config,
    unsafe_fixes: bool,
) -> Vec<Edit> {
    edits_from(path, text, found, config, unsafe_fixes, None)
}

/// Computes the edits of `edits_of`, with what the check read from `text` if `reuse` holds it.
fn edits_from<'a>(
    path: &str,
    text: &str,
    found: impl IntoIterator<Item = &'a Finding> + Clone,
    config: &Config,
    unsafe_fixes: bool,
    reuse: Option<Reuse>,
) -> Vec<Edit> {
    // Tersely reflows and compares the structure of Markdown only, so `--fix` leaves a reStructuredText file as it is.
    if is_rst(&config.kind(path)) {
        return Vec::new();
    }
    let layout: HashSet<usize> = found.clone().into_iter().filter(|f| f.is_layout()).map(|f| f.line).collect();
    if layout.is_empty() && !unsafe_fixes {
        return Vec::new();
    }
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let (line_refs, starts) = lines_with_starts(text);

    let mut edits = Vec::new();
    if !layout.is_empty() {
        let kind = config.kind(path);
        let ctx =
            ReflowContext { path, kind: &kind, lines: &line_refs, starts: &starts, newline, layout: &layout, config };
        if is_markdown(&kind) {
            edits.extend(markdown_edits(&ctx, found.clone(), reuse));
        } else {
            edits.extend(comment_edits(&ctx, text, reuse));
        }
    }
    if unsafe_fixes {
        edits.extend(term_edits(text, &line_refs, &starts, found, config).into_iter().flatten());
    }
    edits
}

/// Computes the replacement of each finding in `found` that a `[terms]` alias covers, in the order of `found`.
/// The entry of a finding that has no replacement to make is `None`.
/// It splits the lines of `text` once for all of `found`, and not once for each finding.
pub(crate) fn term_edits_of(text: &str, found: &[&Finding], config: &Config) -> Vec<Option<Edit>> {
    let (lines, starts) = lines_with_starts(text);
    term_edits(text, &lines, &starts, found.iter().copied(), config)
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
    stdin: Option<&Stdin>,
    unsafe_fixes: bool,
) -> Result<FixOutcome> {
    fix_all_with_texts(root, paths, resolver, Stdin::buffers(stdin), unsafe_fixes)
}

fn fix_all_with_texts(
    root: &Path,
    paths: &[String],
    resolver: &mut Resolver,
    mut current: BTreeMap<String, String>,
    unsafe_fixes: bool,
) -> Result<FixOutcome> {
    let mut old: BTreeMap<String, String> = BTreeMap::new();
    let mut checked = run_for_fix(root, paths, resolver, &current, true)?;
    let mut found = std::mem::take(&mut checked.found);
    // The first round fixes every file with findings, and then only the files that the last round changed.
    let mut todo: Option<Vec<String>> = None;

    for _ in 0..FIX_ROUNDS {
        // `found` stays sorted by path.
        // Only the findings of a changed file can differ after a round.
        let mut changed_paths: Vec<String> = Vec::new();
        for group in found.chunk_by(|a, b| a.path == b.path) {
            let path = &*group[0].path;
            if todo.as_ref().is_some_and(|todo| todo.binary_search_by(|p| p.as_str().cmp(path)).is_err()) {
                continue;
            }
            let text = if let Some(in_mem) = current.get(path) {
                in_mem.clone()
            } else {
                let bytes = fs::read(root.join(path)).map_err(|err| Error::io(path, err))?;
                String::from_utf8_lossy(&bytes).into_owned()
            };
            let settings = resolver.for_path(path)?;
            let edits = edits_from(
                path,
                &text,
                group.iter().map(|f| &f.finding),
                &settings,
                unsafe_fixes,
                checked.reuse.remove(path),
            );
            let new = apply(&text, edits);
            if new != text {
                old.entry(path.to_string()).or_insert(text);
                current.insert(path.to_string(), new);
                changed_paths.push(path.to_string());
            }
        }
        if changed_paths.is_empty() {
            break;
        }
        let rechecked = run_for_fix(root, &changed_paths, resolver, &current, true)?;
        found.retain(|f| changed_paths.binary_search_by(|p| p.as_str().cmp(&f.path)).is_err());
        found.extend(rechecked.found);
        checked.reuse.extend(rechecked.reuse);
        found.sort();
        todo = Some(changed_paths);
    }

    let changed = old
        .into_iter()
        .map(|(path, before)| {
            let after = current.remove(&path).unwrap_or_default();
            (path, Changed { before, after })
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
) -> Result<(Vec<Finding>, String)> {
    let mut current = text.to_string();
    let (mut found, mut reuse) = check_text_for_fix(path, &current, settings, true)?;
    for _ in 0..FIX_ROUNDS {
        let edits = edits_from(path, &current, &found, settings, unsafe_fixes, reuse);
        let next = apply(&current, edits);
        if next == current {
            break;
        }
        current = next;
        (found, reuse) = check_text_for_fix(path, &current, settings, true)?;
    }
    Ok((found, current))
}

/// Renders unified diffs for all modified files in `changed`, each diffed by the algorithm that `algorithm_of` names.
pub(crate) fn format_diff(changed: &BTreeMap<String, Changed>, algorithm_of: impl Fn(&str) -> DiffAlgorithm) -> String {
    let mut diff = String::new();
    for (path, Changed { before, after }) in changed {
        let old_lines: Vec<&str> = before.split_inclusive('\n').collect();
        let new_lines: Vec<&str> = after.split_inclusive('\n').collect();
        let text_diff = TextDiff::configure()
            .algorithm(algorithm_of(path).algorithm())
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
    use crate::engine::{classify_source, document_format, markdown_findings, run_with_texts, source_findings};
    use crate::markdown::segment_of_file;
    use crate::prose::{Rules, comment_format, findings, read_segments};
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
        let text = "int x;\r\n// Café holds\r\n// one entry. It works.\r\n";
        let cfg = Config::default();
        let comments = comments_of("a.cpp", text).ok_or("expected C++ comments")?;
        let source = classify_source("a.cpp", text, &cfg, comments);
        let view = read_segments(comment_format(), &source.classified.segments);
        let alerts = findings(&view, &source.lines, &Rules::new(&cfg.terms)?);
        let found = source_findings(&cfg.rule_filter("a.cpp"), &source, &view, &cfg, alerts);
        let edits = edits_of("a.cpp", text, &found, &cfg, false);
        let after = apply(text, edits);
        assert_eq!(after, "int x;\r\n// Café holds one entry.\r\n// It works.\r\n");
        Ok(())
    }

    #[test]
    fn edits_of_splits_markdown_sentences_with_unicode_and_unsafe_terms() -> std::result::Result<(), Box<dyn Error>> {
        let text = "> - Café audit. **Parse** it.\r\n";
        let mut terms = BTreeMap::new();
        terms.insert("check".to_string(), vec!["audit".to_string()]);
        let cfg = Config { terms, ..Config::default() };
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        let rules = Rules::new(&cfg.terms)?;
        let segment = segment_of_file(&lines, cfg.block_patterns(), cfg.token_patterns(), cfg.tags());
        let mut view = read_segments(document_format("a.md").ok_or("no format")?, &[segment]);
        let alerts = findings(&view, &lines, &rules);
        let found = markdown_findings(&cfg.rule_filter("a.md"), &lines, &mut view, alerts, &cfg);
        let edits = edits_of("a.md", text, &found, &cfg, true);
        let after = apply(text, edits);
        assert_eq!(after, "> - Café audit.\r\n>   **Parse** it.\r\n");

        let second_lines: Vec<String> = after.lines().map(str::to_string).collect();
        let second_segment = segment_of_file(&second_lines, cfg.block_patterns(), cfg.token_patterns(), cfg.tags());
        let mut second_view = read_segments(document_format("a.md").ok_or("no format")?, &[second_segment]);
        let second_alerts = findings(&second_view, &second_lines, &rules);
        let second_found =
            markdown_findings(&cfg.rule_filter("a.md"), &second_lines, &mut second_view, second_alerts, &cfg);
        let second_edits = edits_of("a.md", &after, &second_found, &cfg, true);
        let second_after = apply(&after, second_edits);
        assert_eq!(second_after, "> - Café check.\r\n>   **Parse** it.\r\n");

        let mut term_finding = Finding::new(1, "Terms", "replace", Severity::Warning, 10);
        term_finding.length = 5;
        term_finding.replacement = Some("check".to_string());
        let safe_only = edits_of("a.md", text, &[term_finding.clone()], &cfg, false);
        assert_eq!(safe_only, Vec::new());
        let unsafe_ed = edits_of("a.md", text, &[term_finding], &cfg, true);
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
        let outcome = fix_all_with_texts(dir.path(), &paths, &mut resolver, texts.clone(), true)?;
        assert_eq!(outcome.changed.keys().collect::<Vec<_>>(), ["a.md"]);

        let mut after = texts.clone();
        after.insert("a.md".to_string(), outcome.changed["a.md"].after.clone());
        let all = run_with_texts(dir.path(), &paths, &mut resolver, &after)?;
        assert_eq!(outcome.findings, all);
        assert!(outcome.findings.iter().any(|f| &*f.path == "b.md" && f.finding.rule == "PhrasalVerbs"));
        Ok(())
    }

    #[test]
    fn term_edits_of_gives_for_each_finding_the_edit_that_edits_of_gives_for_it_alone() {
        let text = "Run an audit.\nThen the review.\nAn audit again.\n";
        let terms = BTreeMap::from([("check".to_string(), vec!["audit".to_string()])]);
        let cfg = Config { terms, ..Config::default() };
        let finding = |line: usize, column: usize, length: usize, replacement: &str| {
            let mut finding = Finding::new(line, "Terms", "replace", Severity::Warning, column);
            finding.length = length;
            finding.replacement = Some(replacement.to_string());
            finding
        };
        // The second finding names a word that no alias covers.
        let found = [finding(1, 8, 5, "check"), finding(2, 10, 6, "check"), finding(3, 4, 5, "check")];
        let refs: Vec<&Finding> = found.iter().collect();
        let each = term_edits_of(text, &refs, &cfg);
        assert_eq!(each.iter().map(Option::is_some).collect::<Vec<_>>(), [true, false, true]);

        for (finding, edit) in found.iter().zip(each) {
            let alone = edits_of("a.md", text, std::slice::from_ref(finding), &cfg, true);
            assert_eq!(alone, edit.into_iter().collect::<Vec<_>>());
        }
    }

    #[test]
    fn fix_all_gives_the_same_outcome_when_it_runs_again() -> std::result::Result<(), Box<dyn Error>> {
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
        let before = run_with_texts(dir.path(), &paths, &mut resolver, &texts)?;
        assert!(before.iter().any(|f| &*f.path == "u.py" && f.finding.rule == "LineLength"));
        let outcome = fix_all_with_texts(dir.path(), &paths, &mut resolver, texts.clone(), true)?;
        assert_eq!(outcome.changed.keys().collect::<Vec<_>>(), ["a.md"]);

        let again = fix_all_with_texts(dir.path(), &paths, &mut resolver, texts.clone(), true)?;
        assert_eq!(again.findings, outcome.findings);
        Ok(())
    }

    #[test]
    fn fix_all_converges_and_formats_unified_diff() -> std::result::Result<(), Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        let terms = BTreeMap::from([("check".to_string(), vec!["audit".to_string()])]);
        let cfg = Config { terms, ..Config::default() };
        let mut resolver = Resolver::new(dir.path().to_path_buf(), Some(cfg));
        let stdin = Stdin { path: "a.md".to_string(), text: "- Run audit. Check output.\n".to_string() };
        let outcome = fix_all(dir.path(), &["a.md".to_string()], &mut resolver, Some(&stdin), true)?;
        assert_eq!(outcome.changed["a.md"].after, "- Run check.\n  Check output.\n");
        let diff = format_diff(&outcome.changed, |_| DiffAlgorithm::Myers);
        assert!(diff.contains("--- a/a.md\n"));
        assert!(diff.contains("+++ b/a.md\n"));
        assert!(diff.contains("+- Run check.\n"));
        Ok(())
    }

    fn one_diff(old: &str, new: &str) -> String {
        format_diff(
            &BTreeMap::from([("f.txt".to_string(), Changed { before: old.to_string(), after: new.to_string() })]),
            |_| DiffAlgorithm::Myers,
        )
    }

    #[test]
    fn format_diff_diffs_each_file_by_the_algorithm_of_its_path() {
        let pair = Changed { before: "0\n2\n1\n0\n3\n1\n1\n".to_string(), after: "3\n2\n0\n2\n2\n1\n".to_string() };
        let by =
            |path: &str, algorithm| format_diff(&BTreeMap::from([(path.to_string(), pair.clone())]), |_| algorithm);
        let (myers, patience) = (by("a.txt", DiffAlgorithm::Myers), by("b.txt", DiffAlgorithm::Patience));
        assert_ne!(myers, patience.replace("b.txt", "a.txt"));

        let both = BTreeMap::from([("a.txt".to_string(), pair.clone()), ("b.txt".to_string(), pair.clone())]);
        let mixed =
            format_diff(&both, |path| if path == "b.txt" { DiffAlgorithm::Patience } else { DiffAlgorithm::Myers });
        assert_eq!(mixed, format!("{myers}{patience}"));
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

    #[test]
    fn fix_leaves_a_restructuredtext_file_as_it_is() -> std::result::Result<(), Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        let terms = BTreeMap::from([("check".to_string(), vec!["audit".to_string()])]);
        let cfg = Config { terms, line_length: 30, ..Config::default() };
        let mut resolver = Resolver::new(dir.path().to_path_buf(), Some(cfg));
        let rst = "Run audit. Check the output of the audit, which is long enough to break the line.\n";
        let texts = BTreeMap::from([("a.rst".to_string(), rst.to_string()), ("a.md".to_string(), rst.to_string())]);
        let paths: Vec<String> = texts.keys().cloned().collect();
        let outcome = fix_all_with_texts(dir.path(), &paths, &mut resolver, texts, true)?;
        assert_eq!(outcome.changed.keys().collect::<Vec<_>>(), ["a.md"]);
        assert!(outcome.findings.iter().any(|f| &*f.path == "a.rst" && f.finding.rule == "Terms"));
        Ok(())
    }
}
