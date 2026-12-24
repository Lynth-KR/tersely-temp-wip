// SPDX-License-Identifier: MIT
//! This module computes comment-block diffs across git worktrees for auditing comment deletions.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::sync::LazyLock;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;
use similar::{DiffTag, capture_diff_slices};

use crate::infra::diff::DiffAlgorithm;
use crate::infra::git::{git, texts_at};
use crate::outcome::error::{Error, Result};
use crate::parse::{FileKind, uncommented_texts_of_each_comment};
use crate::project::{Head, Project};
use crate::settings::config::{CliOverrides, Config};
use crate::text::position::LineNumber;

/// This struct is one comment block of an old file that a worktree modifies.
#[derive(Clone, Debug, PartialEq, Eq)]
struct WorktreeBlock {
    first_number: LineNumber,
    old_lines: Vec<String>,
    old_text: String,
    worktree_change: WorktreeChange,
}

/// This struct is one comment block of the base commit and its replacement in each worktree that changes the block.
#[derive(Clone, Debug, PartialEq, Eq)]
struct BlockChange {
    path: String,
    first_number: LineNumber,
    old_lines: Vec<String>,
    old_text: String,
    by_worktree: BTreeMap<char, WorktreeChange>,
}

/// This struct records what one worktree did to a comment block of the base commit.
#[derive(Clone, Debug, PartialEq, Eq)]
struct WorktreeChange {
    touched_offsets: HashSet<usize>,
    new_lines: Vec<String>,
    new_text: String,
}

static WORD_REGEX: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"[A-Za-z0-9_]+(?:'[A-Za-z]+)?"));

static SENTENCE_END_REGEX: LazyLock<FancyRegex> = LazyLock::new(|| crate::compile_fancy_regex(r"(?<=[.!?])\s+"));

/// Returns each comment block of `old` that `new` alters, in the file `path` of the kind `kind`, under `config`.
///
/// If Tersely reads no comments of a file of the kind `kind`, the result is `None`.
fn changed_blocks(old: &str, new: &str, path: &str, kind: FileKind, config: &Config) -> Option<Vec<WorktreeBlock>> {
    let old_comments = uncommented_texts_of_each_comment(path, kind, old, &config.doc_formats)?;
    let new_comments = uncommented_texts_of_each_comment(path, kind, new, &config.doc_formats)?;
    // Two comments can share a line, such as `/* a */ code /* b */`, so a line retains the text of each.
    let mut new_texts: BTreeMap<LineNumber, Vec<&str>> = BTreeMap::new();
    for (number, text) in new_comments.iter().flatten() {
        new_texts.entry(*number).or_default().push(text);
    }
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let mut new_index_by_old_index: BTreeMap<usize, usize> = BTreeMap::new();
    let mut touched_indices: Vec<usize> = Vec::new();
    for op in capture_diff_slices(config.diff_algorithm.similar_algorithm(), &old_lines, &new_lines) {
        let (tag, old_range, new_range) = op.as_tag_tuple();
        if tag == DiffTag::Equal {
            for (i, j) in old_range.zip(new_range) {
                new_index_by_old_index.insert(i, j);
            }
        } else if !old_range.is_empty() {
            touched_indices.extend(old_range);
        } else {
            // An insertion after the last line of a block starts at the line after the block.
            // So the line before the insertion marks the block too.
            if let Some(previous_index) = old_range.start.checked_sub(1) {
                touched_indices.push(previous_index);
            }
            touched_indices.push(old_range.start);
        }
    }
    touched_indices.sort_unstable();
    touched_indices.dedup();

    let mut blocks = Vec::new();
    for block in old_comments.iter().filter(|block| !block.is_empty()) {
        let start_index = block[0].0.index();
        let end_index = block[block.len() - 1].0.index();
        let touched_offsets: HashSet<usize> = touched_indices[touched_indices.partition_point(|&i| i < start_index)..]
            .iter()
            .take_while(|&&i| i <= end_index)
            .map(|&i| i - start_index)
            .collect();
        if touched_offsets.is_empty() {
            continue;
        }
        let previous_mapped = new_index_by_old_index.range(..start_index).next_back().map(|(_, &j)| j);
        let next_mapped = new_index_by_old_index.range((end_index + 1)..).next().map(|(_, &j)| j);
        let new_start_index = previous_mapped.map_or(0, |j| j + 1);
        let new_end_index = next_mapped.unwrap_or(new_lines.len());
        let old_text = block.iter().map(|(_, text)| text.as_str()).collect::<Vec<_>>().join(" ");
        let new_text = (new_start_index..new_end_index)
            .filter_map(|index| new_texts.get(&LineNumber::of_index(index)))
            .flatten()
            .copied()
            .collect::<Vec<_>>()
            .join(" ");
        blocks.push(WorktreeBlock {
            first_number: block[0].0,
            old_lines: old_lines[start_index..=end_index].iter().map(|line| (*line).to_string()).collect(),
            old_text,
            worktree_change: WorktreeChange {
                touched_offsets,
                new_lines: new_lines
                    .get(new_start_index..new_end_index)
                    .unwrap_or(&[])
                    .iter()
                    .map(|line| (*line).to_string())
                    .collect(),
                new_text,
            },
        });
    }
    Some(blocks)
}

/// This struct contains the comment changes of worktrees against the base commit.
#[derive(Debug, Default)]
pub(crate) struct WorktreeComparison {
    changes: Vec<BlockChange>,
    /// The field contains each changed path whose comments Tersely does not read.
    unread: Vec<String>,
    /// The field contains each path that the base commit lacks, with the labels of the worktrees that add it.
    /// Each comment of such a file is new, so no block of the base describes it.
    added: BTreeMap<String, BTreeSet<char>>,
}

/// Collects changed comment blocks, unreadable modified paths and added paths across `worktrees` against `base`.
pub(crate) fn collect(
    base: &str,
    worktrees: &[(char, PathBuf)],
    algorithm: Option<DiffAlgorithm>,
) -> Result<WorktreeComparison> {
    let mut changes: BTreeMap<(String, LineNumber), BlockChange> = BTreeMap::new();
    let mut unread: BTreeSet<String> = BTreeSet::new();
    let mut added: BTreeMap<String, BTreeSet<char>> = BTreeMap::new();

    for (label, folder) in worktrees {
        let overrides = CliOverrides { diff_algorithm: algorithm, ..CliOverrides::default() };
        let mut project = Project::new(folder.clone(), None).with_overrides(overrides);
        // Without `--no-renames`, the new path of a renamed file is a path that `git show` cannot find in `base`.
        let added_output = git(folder, &["diff", "--name-only", "-z", "--no-renames", "--diff-filter=A", base])?;
        let new_paths: BTreeSet<&str> = added_output.split('\0').filter(|path| !path.is_empty()).collect();
        for path in &new_paths {
            added.entry((*path).to_string()).or_default().insert(*label);
        }
        let diff_output = git(folder, &["diff", "--name-only", "-z", "--no-renames", base])?;
        let modified_paths: Vec<&str> = diff_output
            .split('\0')
            // The diff also names each file that the worktree deleted, and such a file has no text to read.
            .filter(|path| !path.is_empty() && !new_paths.contains(path) && folder.join(path).is_file())
            .collect();
        for (path, old_text) in modified_paths.iter().zip(texts_at(folder, base, &modified_paths)?) {
            let disk_path = folder.join(path);
            let new_text = fs::read_to_string(&disk_path).map_err(|err| Error::path_io(&disk_path, err))?;
            let file = project.file(path, Head::Text(&new_text))?;
            let Some(blocks) =
                file.kind.and_then(|kind| changed_blocks(&old_text, &new_text, path, kind, &file.config))
            else {
                unread.insert((*path).to_string());
                continue;
            };
            for block in blocks {
                let change = changes.entry(((*path).to_string(), block.first_number)).or_insert_with(|| BlockChange {
                    path: (*path).to_string(),
                    first_number: block.first_number,
                    old_lines: block.old_lines,
                    old_text: block.old_text,
                    by_worktree: BTreeMap::new(),
                });
                change.by_worktree.insert(*label, block.worktree_change);
            }
        }
    }

    Ok(WorktreeComparison { changes: changes.into_values().collect(), unread: unread.into_iter().collect(), added })
}

/// Returns each word in `new` absent from `old`, ignoring case and preserving first spellings.
fn new_words(old: &[String], new: &[String]) -> Vec<String> {
    let mut old_words: HashSet<String> = HashSet::new();
    for line in old {
        for matched_word in WORD_REGEX.find_iter(line) {
            old_words.insert(matched_word.as_str().to_ascii_lowercase());
        }
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut added_words = Vec::new();
    for line in new {
        for matched_word in WORD_REGEX.find_iter(line) {
            let word = matched_word.as_str();
            let lower = word.to_ascii_lowercase();
            if !old_words.contains(&lower) && seen.insert(lower) {
                added_words.push(word.to_string());
            }
        }
    }
    added_words
}

/// Splits comment `text` into sentences with collapsed whitespace.
fn sentences(text: &str) -> Vec<String> {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return Vec::new();
    }
    let mut result = Vec::new();
    let mut start = 0usize;
    for separator in SENTENCE_END_REGEX.find_iter(&collapsed).flatten() {
        let sentence = &collapsed[start..separator.start()];
        if !sentence.is_empty() {
            result.push(sentence.to_string());
        }
        start = separator.end();
    }
    let tail = &collapsed[start..];
    if !tail.is_empty() {
        result.push(tail.to_string());
    }
    result
}

/// Returns each sentence in `new` absent verbatim from `old`, preserving first appearance order.
fn changed_sentences(old: &str, new: &str) -> Vec<String> {
    let old_sentences: HashSet<String> = sentences(old).into_iter().collect();
    let mut seen: HashSet<String> = HashSet::new();
    let mut new_sentences = Vec::new();
    for sentence in sentences(new) {
        if !old_sentences.contains(&sentence) && seen.insert(sentence.clone()) {
            new_sentences.push(sentence);
        }
    }
    new_sentences
}

#[expect(clippy::let_underscore_must_use, reason = "a write to a String cannot fail")]
pub(crate) fn render(comparison: &WorktreeComparison, worktrees: &[(char, PathBuf)]) -> String {
    let WorktreeComparison { changes, unread, added } = comparison;
    let labels: Vec<char> = worktrees.iter().map(|&(label, _)| label).collect();
    let shown_labels = labels.iter().map(char::to_string).collect::<Vec<_>>().join(" ");
    let mut rewrites = vec![0usize; labels.len()];
    let mut output_lines: Vec<String> =
        worktrees.iter().map(|(label, folder)| format!("{label} = {}", folder.display())).collect();

    for (index, change) in changes.iter().enumerate() {
        let block_ordinal = index + 1;
        let first_number = change.first_number.get();
        let last_number = first_number + change.old_lines.len().saturating_sub(1);
        output_lines.push(String::new());
        output_lines.push(format!("D{block_ordinal} {}:{first_number}-{last_number}", change.path));
        output_lines.push(format!("  old ({shown_labels}):"));
        for (line_offset, line) in change.old_lines.iter().enumerate() {
            let marks: String = labels
                .iter()
                .map(|label| {
                    let is_touched = change
                        .by_worktree
                        .get(label)
                        .is_some_and(|worktree| worktree.touched_offsets.contains(&line_offset));
                    if is_touched { '-' } else { ' ' }
                })
                .collect();
            output_lines.push(format!("  {marks} {:>5} {line}", first_number + line_offset));
        }
        for (label_index, label) in labels.iter().enumerate() {
            if let Some(worktree) = change.by_worktree.get(label) {
                let new_lines = &worktree.new_lines;
                let added_words = new_words(&change.old_lines, new_lines);
                let new_prose = worktree.new_text.as_str();
                let rewritten_sentences = changed_sentences(&change.old_text, new_prose);
                if !rewritten_sentences.is_empty() {
                    rewrites[label_index] += 1;
                }
                let mut header = format!("  new ({label}):");
                if new_lines.is_empty() {
                    header.push_str(" (deleted)");
                }
                for word in &added_words {
                    let _ = write!(header, " +{word}");
                }
                output_lines.push(header);
                for line in new_lines {
                    output_lines.push(format!("        {line}"));
                }
                for sentence in rewritten_sentences {
                    output_lines.push(format!("      ~ {sentence}"));
                }
            } else {
                output_lines.push(format!("  new ({label}): (unchanged)"));
            }
        }
    }

    if !unread.is_empty() {
        output_lines.push(String::new());
        output_lines.push("Tersely reads no comments in these changed files, so `git diff` shows them:".to_string());
        for path in unread {
            output_lines.push(format!("  {path}"));
        }
    }

    if !added.is_empty() {
        output_lines.push(String::new());
        output_lines.push("These files are new since the base, so each of their comments is new:".to_string());
        for (path, adders) in added {
            let label_strings: Vec<String> = adders.iter().map(char::to_string).collect();
            output_lines.push(format!("  {path} ({})", label_strings.join(" ")));
        }
    }

    let counts = labels
        .iter()
        .zip(rewrites.iter())
        .map(|(label, count)| format!("{label} {count}"))
        .collect::<Vec<_>>()
        .join(", ");
    output_lines.push(String::new());
    output_lines.push(format!("Blocks with changed sentences: {counts}"));
    output_lines.push(String::new());
    output_lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const CPP: &str = concat!(
        "// The chain so far.\n",
        "// Have lists its columns.\n",
        "template <typename Have>\n",
        "struct Chain {};\n",
        "\n",
        "int x;  // A counter.\n",
        "\n",
        "// Ends that are not integers.\n",
        "// The functions that take such ends match exactly.\n",
        "concept A = true;\n",
    );

    fn changed(old: &str, new: &str, path: &str, config: &Config) -> Vec<WorktreeBlock> {
        FileKind::from_name(path).and_then(|kind| changed_blocks(old, new, path, kind, config)).unwrap_or_default()
    }

    #[test]
    fn changed_blocks_diffs_the_lines_by_the_algorithm_of_the_configuration() {
        let build_lines = |spec: &str| spec.chars().map(|ch| format!("// k {ch}\n")).collect::<Vec<_>>().concat();
        let (old, new) = (build_lines("0210311"), build_lines("320221"));
        let touched_with = |algorithm| {
            let config = Config { diff_algorithm: algorithm, ..Config::for_tests() };
            let mut offsets: Vec<usize> = changed(&old, &new, "a.c", &config)
                .into_iter()
                .flat_map(|block| block.worktree_change.touched_offsets)
                .collect();
            offsets.sort_unstable();
            offsets
        };
        let offsets_by_algorithm =
            [DiffAlgorithm::Myers, DiffAlgorithm::Patience, DiffAlgorithm::Histogram].map(touched_with);
        assert_ne!(offsets_by_algorithm[0], offsets_by_algorithm[1]);
        assert_ne!(offsets_by_algorithm[0], offsets_by_algorithm[2]);
        assert_ne!(offsets_by_algorithm[1], offsets_by_algorithm[2]);
    }

    #[test]
    fn changed_blocks_handles_deletions_rewrites_and_docstrings() {
        // Without a style of Python, a docstring is a string and not a comment.
        let config = Config {
            doc_formats: crate::parse::DocFormatByLanguage::of(&[("python", "google"), ("cpp", "none")]),
            ..Config::for_tests()
        };
        let trimmed = CPP.replace("// The chain so far.\n", "");
        assert_eq!(
            changed(CPP, &trimmed, "a.hpp", &config),
            vec![WorktreeBlock {
                first_number: LineNumber::new(1),
                old_lines: vec!["// The chain so far.".to_string(), "// Have lists its columns.".to_string(),],
                old_text: "The chain so far. Have lists its columns.".to_string(),
                worktree_change: WorktreeChange {
                    touched_offsets: HashSet::from([0]),
                    new_lines: vec!["// Have lists its columns.".to_string()],
                    new_text: "Have lists its columns.".to_string(),
                },
            }]
        );

        let rewritten = CPP.replace("such ends", "non-integer ends");
        let blocks = changed(CPP, &rewritten, "a.hpp", &config);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].first_number, LineNumber::new(8));
        assert_eq!(blocks[0].worktree_change.touched_offsets, HashSet::from([1]));
        assert_eq!(
            blocks[0].worktree_change.new_lines[1],
            "// The functions that take non-integer ends match exactly."
        );

        let py_old = "def f():\n    \"\"\"Returns one.\n\n    The caller needs it.\n    \"\"\"\n    return 1\n";
        let py_new = "def f():\n    \"\"\"The caller needs it.\n    \"\"\"\n    return 1\n";
        let py_blocks = changed(py_old, py_new, "a.py", &config);
        assert_eq!(py_blocks.len(), 1);
        assert_eq!(py_blocks[0].worktree_change.new_lines, vec!["    \"\"\"The caller needs it.", "    \"\"\""]);
        assert_eq!(py_blocks[0].worktree_change.new_text, "The caller needs it. ");

        assert_eq!(FileKind::from_name("a.unknown"), None);
    }

    #[test]
    fn new_words_and_changed_sentences_detect_edits() {
        let old = vec!["// Copy the buffer before the call, because the callback can free it.".to_string()];
        assert_eq!(new_words(&old, &["// The callback can free the buffer.".to_string()]), Vec::<String>::new());
        assert_eq!(
            new_words(&old, &["// The callee frees the buffer, so the callee frees it.".to_string()]),
            vec!["callee", "frees", "so"]
        );

        let old_prose = "Copy the buffer before the call. The callback can free it.";
        assert_eq!(changed_sentences(old_prose, "The callback   can free it."), Vec::<String>::new());
        assert_eq!(
            changed_sentences(
                "Returns a bool by value, so that reading a string does not copy it. Ends here.",
                "Reading a string does not copy it. Ends here."
            ),
            vec!["Reading a string does not copy it."]
        );
    }

    #[test]
    fn collect_and_render_match_worktree_deletion_report() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let main = root.join("main");
        fs::create_dir(&main)?;
        git(&main, &["init", "-q"])?;
        git(&main, &["config", "user.name", "t"])?;
        git(&main, &["config", "user.email", "t@t"])?;
        fs::write(main.join("a.hpp"), CPP)?;
        git(&main, &["add", "a.hpp"])?;
        git(&main, &["commit", "-qm", "base"])?;
        let base = git(&main, &["rev-parse", "HEAD"])?.trim().to_string();

        let worktree_a = root.join("wa");
        let worktree_b = root.join("wb");
        git(
            &main,
            &["worktree", "add", "-q", "--detach", worktree_a.to_str().ok_or("non-UTF-8 worktree path")?, &base],
        )?;
        git(
            &main,
            &["worktree", "add", "-q", "--detach", worktree_b.to_str().ok_or("non-UTF-8 worktree path")?, &base],
        )?;

        fs::write(worktree_a.join("a.hpp"), CPP.replace("// The chain so far.\n", ""))?;
        fs::write(worktree_b.join("a.hpp"), CPP.replace("such ends", "non-integer ends"))?;

        let worktrees = vec![('A', worktree_a), ('B', worktree_b)];
        let comparison = collect(&base, &worktrees, None)?;
        let report = render(&comparison, &worktrees);
        assert!(report.contains("D1 a.hpp:1-2\n  old (A B):\n  -      1 // The chain so far.\n"));
        assert!(report.contains("  new (A):\n        // Have lists its columns.\n  new (B): (unchanged)\n"));
        assert!(report.contains("D2 a.hpp:8-9\n"));
        assert!(report.contains("   -     9 // The functions that take such ends match exactly.\n"));
        assert!(report.contains("  new (B): +non +integer\n"));
        assert!(report.contains(
            "        // The functions that take non-integer ends match exactly.\n\
             \x20     ~ The functions that take non-integer ends match exactly.\n"
        ));
        assert!(report.ends_with("\nBlocks with changed sentences: A 0, B 1\n"));
        Ok(())
    }

    #[test]
    fn collect_reports_a_file_whose_name_git_would_quote() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let main = dir.path();
        git(main, &["init", "-q"])?;
        git(main, &["config", "user.name", "t"])?;
        git(main, &["config", "user.email", "t@t"])?;
        git(main, &["config", "core.quotePath", "true"])?;
        fs::write(main.join("é.hpp"), "// A.\n// B.\nint x;\n")?;
        git(main, &["add", "."])?;
        git(main, &["commit", "-qm", "base"])?;
        fs::write(main.join("é.hpp"), "// B.\nint x;\n")?;
        let comparison = collect("HEAD", &[('A', main.to_path_buf())], None)?;
        assert_eq!(comparison.changes.iter().map(|change| change.path.as_str()).collect::<Vec<_>>(), vec!["é.hpp"]);
        Ok(())
    }

    #[test]
    fn collect_lists_a_file_that_the_base_lacks_as_added() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let main = dir.path();
        git(main, &["init", "-q"])?;
        git(main, &["config", "user.name", "t"])?;
        git(main, &["config", "user.email", "t@t"])?;
        fs::write(main.join("old.hpp"), "// A.\nint x;\n")?;
        git(main, &["add", "."])?;
        git(main, &["commit", "-qm", "base"])?;
        let base = git(main, &["rev-parse", "HEAD"])?.trim().to_string();
        git(main, &["mv", "old.hpp", "moved.hpp"])?;
        fs::write(main.join("new.txt"), "text\n")?;
        git(main, &["add", "."])?;
        git(main, &["commit", "-qm", "later"])?;
        let worktrees = [('A', main.to_path_buf())];
        let comparison = collect(&base, &worktrees, None)?;
        assert_eq!(comparison.changes, []);
        assert_eq!(comparison.added.keys().map(String::as_str).collect::<Vec<_>>(), vec!["moved.hpp", "new.txt"]);
        let report = render(&comparison, &worktrees);
        assert!(report.contains(
            "These files are new since the base, so each of their comments is new:\n  moved.hpp (A)\n  new.txt (A)\n"
        ));
        Ok(())
    }

    #[test]
    fn a_deleted_block_has_no_new_lines() {
        let new =
            CPP.replace("// Ends that are not integers.\n// The functions that take such ends match exactly.\n", "");
        let blocks = changed(CPP, &new, "a.hpp", &Config::for_tests());
        assert_eq!(
            blocks.iter().map(|block| block.worktree_change.new_lines.clone()).collect::<Vec<_>>(),
            vec![Vec::<String>::new()]
        );
    }

    #[test]
    fn a_removed_line_touches_the_blocks_around_it_and_leaves_the_others_untouched() {
        let old = "// A.\n// B.\nint x;\n// C.\n";
        let without_second = old.replace("// B.\n", "");
        let blocks = changed(old, &without_second, "a.hpp", &Config::for_tests());
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].first_number, LineNumber::new(1));
        assert_eq!(blocks[0].worktree_change.touched_offsets, HashSet::from([1]));
        let with_insertion = old.replace("int x;\n", "int x;\nint y;\n");
        let blocks = changed(old, &with_insertion, "a.hpp", &Config::for_tests());
        assert_eq!(blocks.iter().map(|block| block.first_number).collect::<Vec<_>>(), vec![LineNumber::new(4)]);
        assert_eq!(changed(old, old, "a.hpp", &Config::for_tests()).len(), 0);
    }
}
