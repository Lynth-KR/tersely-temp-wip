// SPDX-License-Identifier: MIT
//! This module computes and applies the edits of the findings that have a fix.
//! Examples are the blank for `marker-space`, the replacement for `terms` and the deletion for `empty-comment`.
//! No edit changes where a sentence starts or ends, because only the author knows that.

mod lines;
mod rule_edits;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::ops::Range;
use std::path::Path;

use rayon::prelude::*;
use similar::TextDiff;

use crate::check::engine::{CheckOutcome, Stdin, check_text, run_with_texts};
use crate::infra::diff::DiffAlgorithm;
use crate::outcome::diagnostic::{Finding, FixKind, PathFinding};
use crate::outcome::error::{Error, Result};
use crate::parse::{Parsed, Reading, parse};
use crate::project::{File, Head, Project};
use crate::rules::{Rule, Unreadable};
use crate::text::position::{ByteOffset, SourceFile, raw_byte_range};

use lines::TextLines;
use rule_edits::{empty_comment_edit, replacement_edit};

// The cap stops two fixes that undo each other from looping forever.
const FIX_ROUNDS: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FixMode {
    SafeOnly,
    IncludeUnsafe,
}

impl FixMode {
    pub(crate) fn from_unsafe(include_unsafe: bool) -> Self {
        if include_unsafe { Self::IncludeUnsafe } else { Self::SafeOnly }
    }

    pub(super) fn includes_unsafe(self) -> bool {
        self == Self::IncludeUnsafe
    }
}

/// An `Edit` replaces the UTF-8 bytes in `range` of a source file with `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Edit {
    pub(crate) range: Range<ByteOffset<SourceFile>>,
    pub(crate) text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FileChange {
    pub(crate) old_text: String,
    pub(crate) new_text: String,
}

/// A `FixOutcome` is the result of applying multi-round fixes across checked files.
pub(crate) struct FixOutcome {
    pub(crate) findings: Vec<PathFinding>,
    pub(crate) changes: BTreeMap<String, FileChange>,
    /// These are the identifiers of the languages that `[doc-formats]` does not name, in the files that the fix did not
    /// change for that reason.
    pub(crate) undeclared_languages: BTreeSet<&'static str>,
    /// These are the paths of `CheckOutcome::unparsed_paths`.
    pub(crate) unparsed_paths: BTreeSet<String>,
}

/// Returns the languages of `DocFormatByLanguage::undeclared_languages` in `text`, the text of `file`.
/// The fix must not change a file with such a language.
/// The check reads each comment of such a language as a plain comment, which can be a wrong reading of a doc comment.
/// A wrong reading damages nothing in a check, but a fix by it can change a name of code in a doc comment.
fn undeclared_languages_of(file: &File, text: &str) -> BTreeSet<&'static str> {
    file.kind.map(|kind| file.config.doc_formats.undeclared_languages(kind, text)).unwrap_or_default()
}

/// Reports whether fixes must skip `file` with `text`.
/// Tersely skips reStructuredText files and files containing languages omitted from `[doc-formats]`.
fn skips_fixes(file: &File, text: &str) -> bool {
    !undeclared_languages_of(file, text).is_empty() || file.kind.is_some_and(|kind| kind.reading == Reading::Rst)
}

/// Computes the edits that `fix_mode` allows for `findings`, the findings of `file` with the text `text`.
fn edits_of<'a>(
    file: &File,
    text: &str,
    findings: impl IntoIterator<Item = &'a Finding>,
    fix_mode: FixMode,
) -> Vec<Edit> {
    let allowed_findings: Vec<&Finding> =
        findings.into_iter().filter(|finding| finding.fix == FixKind::Safe || fix_mode.includes_unsafe()).collect();
    finding_edits_of(file, text, &allowed_findings).into_iter().flatten().collect()
}

/// Returns what the parse layer reads from `text`, the text of `file`, or `None` for a file that it does not read.
fn parse_file(file: &File, text: &str) -> Option<Parsed> {
    parse(file.key.as_str(), file.kind?, text, &file.config.parse_settings())
}

/// Computes the edit of each finding in `findings` that has a fix, in the order of `findings`.
/// When Tersely skips fixes for the file, each entry is `None`.
/// When a finding produces no edit, its entry is also `None`.
pub(crate) fn finding_edits_of(file: &File, text: &str, findings: &[&Finding]) -> Vec<Option<Edit>> {
    if findings.is_empty() || skips_fixes(file, text) {
        return vec![None; findings.len()];
    }
    let TextLines { lines, line_starts } = TextLines::of(text);
    let parsed =
        findings.iter().any(|finding| finding.rule_id == "empty-comment").then(|| parse_file(file, text)).flatten();
    findings
        .iter()
        .map(|finding| match finding.fix {
            FixKind::Safe | FixKind::Unsafe if finding.rule_id == "empty-comment" => {
                parsed.as_ref().and_then(|parsed| empty_comment_edit(text, &lines, &line_starts, parsed, finding))
            }
            FixKind::Safe | FixKind::Unsafe => replacement_edit(&lines, &line_starts, finding),
            FixKind::None => None,
        })
        .collect()
}

/// Applies `edits` to `text` in byte order, and skips an edit that overlaps an earlier one.
/// Each edit replaces at least one byte, so a repeat of an edit overlaps it.
pub(crate) fn apply(text: &str, mut edits: Vec<Edit>) -> String {
    let mut result = String::with_capacity(text.len());
    let mut cursor = 0;
    edits.sort_unstable_by(|a, b| (a.range.start, a.range.end, &a.text).cmp(&(b.range.start, b.range.end, &b.text)));
    for edit in edits {
        let Range { start, end } = raw_byte_range(&edit.range);
        if start < cursor {
            continue;
        }
        result.push_str(&text[cursor..start]);
        result.push_str(&edit.text);
        cursor = end;
    }
    result.push_str(&text[cursor..]);
    result
}

/// This struct is a file that one round of the fix reads, with its findings.
struct FixTarget<'a> {
    file: File,
    text: String,
    findings: &'a [PathFinding],
}

/// This struct is a file whose text one round of the fix changed.
struct FixedFile {
    path: String,
    old_text: String,
    new_text: String,
}

impl FixTarget<'_> {
    /// Applies the edits of one round.
    /// When the edits do not change the text, this function returns `None`.
    fn fixed_file(self, fix_mode: FixMode) -> Option<FixedFile> {
        let Self { file, text, findings } = self;
        let edits = edits_of(&file, &text, findings.iter().map(|item| &item.finding), fix_mode);
        let new_text = apply(&text, edits);
        (new_text != text).then_some(FixedFile { path: file.key, old_text: text, new_text })
    }
}

/// Applies the fixes to the files of `paths` in rounds until no text changes, for at most `FIX_ROUNDS` rounds.
pub(crate) fn fix_all(
    root: &Path,
    paths: &[String],
    project: &mut Project,
    stdin: Option<&Stdin>,
    fix_mode: FixMode,
) -> Result<FixOutcome> {
    fix_all_with_texts(root, paths, project, Stdin::buffers(stdin), fix_mode)
}

fn fix_all_with_texts(
    root: &Path,
    paths: &[String],
    project: &mut Project,
    mut texts: BTreeMap<String, String>,
    fix_mode: FixMode,
) -> Result<FixOutcome> {
    let mut originals: BTreeMap<String, String> = BTreeMap::new();
    let mut undeclared_languages = BTreeSet::new();
    let CheckOutcome { mut findings, unparsed_paths, .. } = run_with_texts(root, paths, project, &texts)?;
    // The first round fixes every file with findings.
    // Each later round fixes only the files that the previous round changed.
    let mut pending_paths: Option<Vec<String>> = None;

    for _ in 0..FIX_ROUNDS {
        // `findings` stays sorted by path.
        // Only the findings of a changed file can differ after a round.
        let mut targets: Vec<FixTarget<'_>> = Vec::new();
        for group in findings.chunk_by(|a, b| a.path == b.path) {
            let path = &*group[0].path;
            if pending_paths
                .as_ref()
                .is_some_and(|pending| pending.binary_search_by(|candidate| candidate.as_str().cmp(path)).is_err())
            {
                continue;
            }
            // The check did not read such a file, and the fix cannot read it either.
            if group.iter().any(|item| item.finding.rule_id == Unreadable.id()) {
                continue;
            }
            let text = if let Some(in_memory_text) = texts.get(path) {
                in_memory_text.clone()
            } else {
                let bytes = fs::read(root.join(path)).map_err(|err| Error::io(path, err))?;
                String::from_utf8_lossy(&bytes).into_owned()
            };
            let file = project.file(path, Head::Text(&text))?;
            let languages = undeclared_languages_of(&file, &text);
            if !languages.is_empty() {
                undeclared_languages.extend(languages);
                continue;
            }
            targets.push(FixTarget { file, text, findings: group });
        }
        let fixed_files: Vec<FixedFile> =
            targets.into_par_iter().filter_map(|target| target.fixed_file(fix_mode)).collect();
        let changed_paths: Vec<String> = fixed_files.iter().map(|fixed_file| fixed_file.path.clone()).collect();
        for FixedFile { path, old_text, new_text } in fixed_files {
            originals.entry(path.clone()).or_insert(old_text);
            texts.insert(path, new_text);
        }
        if changed_paths.is_empty() {
            break;
        }
        let recheck_outcome = run_with_texts(root, &changed_paths, project, &texts)?;
        findings.retain(|item| changed_paths.binary_search_by(|candidate| candidate.as_str().cmp(&item.path)).is_err());
        findings.extend(recheck_outcome.findings);
        findings.sort();
        pending_paths = Some(changed_paths);
    }

    let changes = originals
        .into_iter()
        .map(|(path, old_text)| {
            let new_text = texts.remove(&path).unwrap_or_default();
            (path, FileChange { old_text, new_text })
        })
        .collect();
    Ok(FixOutcome { findings, changes, undeclared_languages, unparsed_paths })
}

/// Applies the fixes to one in-memory buffer in rounds until the text stays the same, for at most `FIX_ROUNDS` rounds.
/// Each round retains the kind of `file`.
/// The rules of Vim read the first word of each line, also in a comment.
/// So a fix of a comment can change the kind that these rules assign to the text.
/// A project specifies such a kind with `associations`.
pub(crate) fn fix_text(file: &File, text: &str, fix_mode: FixMode) -> Result<String> {
    let mut current_text = text.to_string();
    let mut findings = check_text(file, &current_text)?;
    for _ in 0..FIX_ROUNDS {
        let edits = edits_of(file, &current_text, &findings, fix_mode);
        let next_text = apply(&current_text, edits);
        if next_text == current_text {
            break;
        }
        current_text = next_text;
        findings = check_text(file, &current_text)?;
    }
    Ok(current_text)
}

/// Renders unified diffs for all modified files in `changes`, each diffed by the algorithm that `algorithm_of` names.
#[expect(clippy::let_underscore_must_use, reason = "a write to a String cannot fail")]
pub(crate) fn format_diff(
    changes: &BTreeMap<String, FileChange>,
    algorithm_of: impl Fn(&str) -> DiffAlgorithm,
) -> String {
    let mut diff = String::new();
    for (path, FileChange { old_text, new_text }) in changes {
        let old_lines: Vec<&str> = old_text.split_inclusive('\n').collect();
        let new_lines: Vec<&str> = new_text.split_inclusive('\n').collect();
        let text_diff = TextDiff::configure()
            .algorithm(algorithm_of(path).similar_algorithm())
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
    use crate::settings::config::Config;
    use std::error::Error;

    #[test]
    fn apply_deduplicates_drops_overlaps_and_handles_utf8() -> std::result::Result<(), Box<dyn Error>> {
        let text = "Café audit and café.";
        let first_start = ByteOffset::new("Café ".len());
        let first_end = first_start + "audit".len();
        let second_start = ByteOffset::new(text.rfind("café").ok_or("missing lowercase café")?);
        let second_end = second_start + "café".len();
        let edits = vec![
            Edit { range: first_start..first_end, text: "check".to_string() },
            Edit { range: first_start..first_end, text: "check".to_string() },
            Edit { range: first_start + 1..first_end, text: "skip".to_string() },
            Edit { range: second_start..second_end, text: "coffee".to_string() },
        ];
        assert_eq!(apply(text, edits), "Café check and coffee.");
        Ok(())
    }

    #[test]
    fn edits_of_inserts_a_blank_with_crlf_and_unicode() -> std::result::Result<(), Box<dyn Error>> {
        let text = "int x;\r\n//Café holds one entry. It works.\r\n";
        let config = Config::for_tests();
        let findings = check_text(&File::of("a.cpp", text, &config), text)?;
        let edits = edits_of(&File::of("a.cpp", text, &config), text, &findings, FixMode::SafeOnly);
        assert_eq!(apply(text, edits), "int x;\r\n// Café holds one entry. It works.\r\n");
        Ok(())
    }

    #[test]
    fn edits_of_replaces_a_term_only_as_an_unsafe_fix() -> std::result::Result<(), Box<dyn Error>> {
        let text = "Café audit. `Parse` it.\r\n";
        let terms = BTreeMap::from([("check".to_string(), vec!["audit".to_string()])]);
        let config = Config { terms, ..Config::for_tests() };
        let file = File::of("a.md", text, &config);
        let findings = check_text(&file, text)?;
        assert_eq!(edits_of(&file, text, &findings, FixMode::SafeOnly), Vec::new());
        let unsafe_edits = edits_of(&file, text, &findings, FixMode::IncludeUnsafe);
        assert_eq!(apply(text, unsafe_edits), "Café check. `Parse` it.\r\n");
        Ok(())
    }

    #[test]
    fn fix_all_rechecks_only_the_changed_files_and_reports_the_findings_of_all()
    -> std::result::Result<(), Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        let terms = BTreeMap::from([("check".to_string(), vec!["audit".to_string()])]);
        let config = Config { terms, ..Config::for_tests() };
        let mut project = Project::new(dir.path().to_path_buf(), Some(config));
        let texts = BTreeMap::from([
            ("a.md".to_string(), "Run audit. Check output.\n".to_string()),
            ("b.md".to_string(), "Do not leave out a step.\n".to_string()),
            ("c.md".to_string(), "Run the check.\n".to_string()),
        ]);
        let paths: Vec<String> = texts.keys().cloned().collect();
        let outcome = fix_all_with_texts(dir.path(), &paths, &mut project, texts.clone(), FixMode::IncludeUnsafe)?;
        assert_eq!(outcome.changes.keys().collect::<Vec<_>>(), ["a.md"]);

        let mut fixed_texts = texts.clone();
        fixed_texts.insert("a.md".to_string(), outcome.changes["a.md"].new_text.clone());
        let all_findings = run_with_texts(dir.path(), &paths, &mut project, &fixed_texts)?.findings;
        assert_eq!(outcome.findings, all_findings);
        assert!(outcome.findings.iter().any(|item| &*item.path == "b.md" && item.finding.rule_id == "phrasal-verbs"));
        Ok(())
    }

    #[test]
    fn finding_edits_of_edits_each_finding_with_a_fix_in_a_file_that_the_fix_supports()
    -> std::result::Result<(), Box<dyn Error>> {
        let text =
            "#Missing space.\n# TODO:Missing blank.\n# todo: Lowercase keyword.\n# Run the audit.\nx = 1\n#\ny = 2\n";
        let terms = BTreeMap::from([("check".to_string(), vec!["audit".to_string()])]);
        let config = Config { terms, ..Config::for_tests() };
        let file = File::of("a.py", text, &config);
        let findings = check_text(&file, text)?;
        let fixable: Vec<&Finding> = findings.iter().filter(|finding| finding.fix != FixKind::None).collect();
        let rules: Vec<_> = fixable.iter().map(|finding| finding.rule_id).collect();
        assert_eq!(rules, ["marker-space", "comment-annotation", "comment-annotation", "terms", "empty-comment"]);
        assert!(finding_edits_of(&file, text, &fixable).iter().all(Option::is_some));

        for skipped_file in [File::of("a.py", text, &Config::default()), File::of("a.rst", text, &config)] {
            assert_eq!(finding_edits_of(&skipped_file, text, &fixable), vec![None; fixable.len()]);
        }
        Ok(())
    }

    #[test]
    fn the_diff_of_fix_all_contains_the_changed_line() -> std::result::Result<(), Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        let terms = BTreeMap::from([("check".to_string(), vec!["audit".to_string()])]);
        let config = Config { terms, ..Config::for_tests() };
        let mut project = Project::new(dir.path().to_path_buf(), Some(config));
        let stdin = Stdin { path: "a.md".to_string(), text: "Run audit. Check output.\n".to_string() };
        let outcome = fix_all(dir.path(), &["a.md".to_string()], &mut project, Some(&stdin), FixMode::IncludeUnsafe)?;
        assert_eq!(outcome.changes["a.md"].new_text, "Run check. Check output.\n");
        let diff = format_diff(&outcome.changes, |_| DiffAlgorithm::Myers);
        assert!(diff.contains("--- a/a.md\n"));
        assert!(diff.contains("+++ b/a.md\n"));
        assert!(diff.contains("+Run check. Check output.\n"));
        Ok(())
    }

    fn one_diff(old: &str, new: &str) -> String {
        format_diff(
            &BTreeMap::from([(
                "f.txt".to_string(),
                FileChange { old_text: old.to_string(), new_text: new.to_string() },
            )]),
            |_| DiffAlgorithm::Myers,
        )
    }

    #[test]
    fn format_diff_diffs_each_file_by_the_algorithm_of_its_path() {
        let change =
            FileChange { old_text: "0\n2\n1\n0\n3\n1\n1\n".to_string(), new_text: "3\n2\n0\n2\n2\n1\n".to_string() };
        let diff_with =
            |path: &str, algorithm| format_diff(&BTreeMap::from([(path.to_string(), change.clone())]), |_| algorithm);
        let (myers, patience) = (diff_with("a.txt", DiffAlgorithm::Myers), diff_with("b.txt", DiffAlgorithm::Patience));
        assert_ne!(myers, patience.replace("b.txt", "a.txt"));

        let both = BTreeMap::from([("a.txt".to_string(), change.clone()), ("b.txt".to_string(), change.clone())]);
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
        let config = Config { terms, ..Config::for_tests() };
        let mut project = Project::new(dir.path().to_path_buf(), Some(config));
        let rst = "Run the audit.\n";
        let texts = BTreeMap::from([("a.rst".to_string(), rst.to_string()), ("a.md".to_string(), rst.to_string())]);
        let paths: Vec<String> = texts.keys().cloned().collect();
        let outcome = fix_all_with_texts(dir.path(), &paths, &mut project, texts, FixMode::IncludeUnsafe)?;
        assert_eq!(outcome.changes.keys().collect::<Vec<_>>(), ["a.md"]);
        assert!(outcome.findings.iter().any(|item| &*item.path == "a.rst" && item.finding.rule_id == "terms"));
        Ok(())
    }
}
