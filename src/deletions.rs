// SPDX-License-Identifier: MIT
//! Comment-block diffs across git worktrees for auditing comment deletions.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::sync::LazyLock;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;
use similar::{DiffTag, capture_diff_slices};

use crate::config::{CliOverrides, Config, Resolver};
use crate::diff::DiffAlgorithm;
use crate::error::{Error, Result};
use crate::extract::comments::classify::blocks;
use crate::extract::comments::extract::{comments_of, language_of};
use crate::git::{git, show_texts};

/// One comment block of an old file that a new version modifies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ChangedBlock {
    pub(crate) first: usize,
    pub(crate) lines: Vec<String>,
    pub(crate) old_text: String,
    pub(crate) tree: PerTree,
}

/// One comment block of the base commit and its replacement in each changing worktree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Change {
    pub(crate) path: String,
    pub(crate) first: usize,
    pub(crate) old: Vec<String>,
    pub(crate) old_text: String,
    pub(crate) per_tree: BTreeMap<char, PerTree>,
}

/// What one worktree did to a comment block of the base commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PerTree {
    pub(crate) touched: HashSet<usize>,
    pub(crate) new: Vec<String>,
    pub(crate) new_text: String,
}

static WORD_REGEX: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"[A-Za-z0-9_]+(?:'[A-Za-z]+)?"));

static SENTENCE_END_REGEX: LazyLock<FancyRegex> = LazyLock::new(|| crate::compile_fancy_regex(r"(?<=[.!?])\s+"));

/// Returns each comment block of `old` that `new` alters, using `kind` and `config`.
///
/// It returns `None` when Tersely reads no comments of `old`, and no block when it reads none of `new`.
fn changed_blocks(old: &str, new: &str, kind: &str, config: &Config) -> Option<Vec<ChangedBlock>> {
    let comments = comments_of(kind, old)?;
    let Some(new_comments) = comments_of(kind, new) else {
        return Some(Vec::new());
    };
    let lines: Vec<String> = old.lines().map(str::to_string).collect();
    let line_views: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let mut mapping: BTreeMap<usize, usize> = BTreeMap::new();
    let mut touched: Vec<usize> = Vec::new();
    for op in capture_diff_slices(config.diff_algorithm.algorithm(), &line_views, &new_lines) {
        let (tag, old_range, new_range) = op.as_tag_tuple();
        if tag == DiffTag::Equal {
            for (i, j) in old_range.zip(new_range) {
                mapping.insert(i, j);
            }
        } else if !old_range.is_empty() {
            touched.extend(old_range);
        } else {
            if let Some(prev) = old_range.start.checked_sub(1) {
                touched.push(prev);
            }
            touched.push(old_range.start);
        }
    }
    touched.sort_unstable();
    touched.dedup();

    let mut found = Vec::new();
    for block in blocks(&lines, &comments, language_of(kind), Some(config.doc_style())) {
        let start = block[0] - 1;
        let end = block[block.len() - 1] - 1;
        let own: HashSet<usize> = touched[touched.partition_point(|&idx| idx < start)..]
            .iter()
            .take_while(|&&idx| idx <= end)
            .map(|&idx| idx - start)
            .collect();
        if own.is_empty() {
            continue;
        }
        let before = mapping.range(..start).next_back().map(|(_, &j)| j);
        let after = mapping.range((end + 1)..).next().map(|(_, &j)| j);
        let new_start = before.map_or(0, |j| j + 1);
        let new_end = after.unwrap_or(new_lines.len());
        let old_text = block.iter().map(|number| comments[number].text.as_str()).collect::<Vec<_>>().join(" ");
        let new_text = (new_start..new_end)
            .filter_map(|index| new_comments.get(&(index + 1)).map(|c| c.text.as_str()))
            .collect::<Vec<_>>()
            .join(" ");
        found.push(ChangedBlock {
            first: block[0],
            lines: lines[start..=end].to_vec(),
            old_text,
            tree: PerTree {
                touched: own,
                new: new_lines.get(new_start..new_end).unwrap_or(&[]).iter().map(|line| (*line).to_string()).collect(),
                new_text,
            },
        });
    }
    Some(found)
}

/// Collects changed comment blocks and unreadable modified paths across `worktrees` against `base`.
pub(crate) fn collect(
    base: &str,
    worktrees: &[(char, PathBuf)],
    algorithm: Option<DiffAlgorithm>,
) -> Result<(Vec<Change>, Vec<String>)> {
    let mut changes: BTreeMap<(String, usize), Change> = BTreeMap::new();
    let mut unread: BTreeSet<String> = BTreeSet::new();

    for (label, folder) in worktrees {
        let overrides = CliOverrides { diff_algorithm: algorithm, ..CliOverrides::default() };
        let mut resolver = Resolver::new(folder.clone(), None).with_overrides(overrides);
        let diff_out = git(folder, &["diff", "--name-only", "-z", base])?;
        let files: Vec<&str> =
            diff_out.split('\0').filter(|path| !path.is_empty() && folder.join(path).is_file()).collect();
        for (path, old) in files.iter().zip(show_texts(folder, base, &files)?) {
            let file = folder.join(path);
            let config = resolver.for_path(path)?;
            let new_src = fs::read_to_string(&file).map_err(|err| Error::path_io(&file, err))?;
            let kind = config.kind(path);
            let Some(found) = changed_blocks(&old, &new_src, &kind, &config) else {
                unread.insert((*path).to_string());
                continue;
            };
            for block in found {
                let change = changes.entry(((*path).to_string(), block.first)).or_insert_with(|| Change {
                    path: (*path).to_string(),
                    first: block.first,
                    old: block.lines,
                    old_text: block.old_text,
                    per_tree: BTreeMap::new(),
                });
                change.per_tree.insert(*label, block.tree);
            }
        }
    }

    Ok((changes.into_values().collect(), unread.into_iter().collect()))
}

/// Returns each word in `new` absent from `old`, ignoring case and keeping first spellings.
fn new_words(old: &[String], new: &[String]) -> Vec<String> {
    let re = &*WORD_REGEX;
    let mut known: HashSet<String> = HashSet::new();
    for line in old {
        for m in re.find_iter(line) {
            known.insert(m.as_str().to_ascii_lowercase());
        }
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for line in new {
        for m in re.find_iter(line) {
            let word = m.as_str();
            let low = word.to_ascii_lowercase();
            if !known.contains(&low) && seen.insert(low) {
                out.push(word.to_string());
            }
        }
    }
    out
}

/// Splits comment `text` into sentences with collapsed whitespace.
fn sentences(text: &str) -> Vec<String> {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return Vec::new();
    }
    let re = &*SENTENCE_END_REGEX;
    let mut out = Vec::new();
    let mut last = 0usize;
    for m in re.find_iter(&collapsed).flatten() {
        let part = &collapsed[last..m.start()];
        if !part.is_empty() {
            out.push(part.to_string());
        }
        last = m.end();
    }
    let tail = &collapsed[last..];
    if !tail.is_empty() {
        out.push(tail.to_string());
    }
    out
}

/// Returns each sentence in `new` absent verbatim from `old`, preserving first appearance order.
fn changed_sentences(old: &str, new: &str) -> Vec<String> {
    let known: HashSet<String> = sentences(old).into_iter().collect();
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for sentence in sentences(new) {
        if !known.contains(&sentence) && seen.insert(sentence.clone()) {
            out.push(sentence);
        }
    }
    out
}

/// Formats `changes` and `unread` files across `worktrees` into a readable report.
pub(crate) fn render(changes: &[Change], unread: &[String], worktrees: &[(char, PathBuf)]) -> String {
    let labels: Vec<char> = worktrees.iter().map(|&(label, _)| label).collect();
    let shown_labels = labels.iter().map(char::to_string).collect::<Vec<_>>().join(" ");
    let mut rewrites = vec![0usize; labels.len()];
    let mut out: Vec<String> =
        worktrees.iter().map(|(label, folder)| format!("{label} = {}", folder.display())).collect();

    for (idx, change) in changes.iter().enumerate() {
        let number = idx + 1;
        let last = change.first + change.old.len().saturating_sub(1);
        out.push(String::new());
        out.push(format!("D{number} {}:{}-{last}", change.path, change.first));
        out.push(format!("  old ({shown_labels}):"));
        for (line_idx, line) in change.old.iter().enumerate() {
            let marks: String = labels
                .iter()
                .map(|label| {
                    let touched = change.per_tree.get(label).is_some_and(|tree| tree.touched.contains(&line_idx));
                    if touched { '-' } else { ' ' }
                })
                .collect();
            out.push(format!("  {marks} {:>5} {line}", change.first + line_idx));
        }
        for (label_idx, label) in labels.iter().enumerate() {
            if let Some(tree) = change.per_tree.get(label) {
                let new_lines = &tree.new;
                let added = new_words(&change.old, new_lines);
                let new_prose = tree.new_text.as_str();
                let rewritten_sentences = changed_sentences(&change.old_text, new_prose);
                if !rewritten_sentences.is_empty() {
                    rewrites[label_idx] += 1;
                }
                let mut header = format!("  new ({label}):");
                if new_lines.is_empty() {
                    header.push_str(" (deleted)");
                }
                for word in &added {
                    let _ = write!(header, " +{word}");
                }
                out.push(header);
                for line in new_lines {
                    out.push(format!("        {line}"));
                }
                for sentence in rewritten_sentences {
                    out.push(format!("      ~ {sentence}"));
                }
            } else {
                out.push(format!("  new ({label}): (unchanged)"));
            }
        }
    }

    if !unread.is_empty() {
        out.push(String::new());
        out.push("Tersely reads no comments in these changed files, so `git diff` shows them:".to_string());
        for path in unread {
            out.push(format!("  {path}"));
        }
    }

    let counts = labels
        .iter()
        .zip(rewrites.iter())
        .map(|(label, count)| format!("{label} {count}"))
        .collect::<Vec<_>>()
        .join(", ");
    out.push(String::new());
    out.push(format!("Blocks with changed sentences: {counts}"));
    out.push(String::new());
    out.join("\n")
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

    fn changed(old: &str, new: &str, kind: &str, config: &Config) -> Vec<ChangedBlock> {
        changed_blocks(old, new, kind, config).unwrap_or_default()
    }

    #[test]
    fn changed_blocks_diffs_the_lines_by_the_algorithm_of_the_configuration() {
        let lines = |spec: &str| spec.chars().map(|ch| format!("// k {ch}\n")).collect::<Vec<_>>().concat();
        let (old, new) = (lines("0210311"), lines("320221"));
        let touched = |algorithm| {
            let cfg = Config { diff_algorithm: algorithm, ..Config::default() };
            let mut touched: Vec<usize> =
                changed(&old, &new, "a.c", &cfg).into_iter().flat_map(|block| block.tree.touched).collect();
            touched.sort_unstable();
            touched
        };
        let found = [DiffAlgorithm::Myers, DiffAlgorithm::Patience, DiffAlgorithm::Histogram].map(touched);
        assert_ne!(found[0], found[1]);
        assert_ne!(found[0], found[2]);
        assert_ne!(found[1], found[2]);
    }

    #[test]
    fn changed_blocks_handles_deletions_rewrites_and_docstrings() {
        let cfg = Config::default();
        let trimmed = CPP.replace("// The chain so far.\n", "");
        assert_eq!(
            changed(CPP, &trimmed, "a.hpp", &cfg),
            vec![ChangedBlock {
                first: 1,
                lines: vec!["// The chain so far.".to_string(), "// Have lists its columns.".to_string(),],
                old_text: "The chain so far. Have lists its columns.".to_string(),
                tree: PerTree {
                    touched: HashSet::from([0]),
                    new: vec!["// Have lists its columns.".to_string()],
                    new_text: "Have lists its columns.".to_string(),
                },
            }]
        );

        let rewritten = CPP.replace("such ends", "non-integer ends");
        let found = changed(CPP, &rewritten, "a.hpp", &cfg);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].first, 8);
        assert_eq!(found[0].tree.touched, HashSet::from([1]));
        assert_eq!(found[0].tree.new[1], "// The functions that take non-integer ends match exactly.");

        let py_old = "def f():\n    \"\"\"Returns one.\n\n    The caller needs it.\n    \"\"\"\n    return 1\n";
        let py_new = "def f():\n    \"\"\"The caller needs it.\n    \"\"\"\n    return 1\n";
        let py_found = changed(py_old, py_new, "a.py", &cfg);
        assert_eq!(py_found.len(), 1);
        assert_eq!(py_found[0].tree.new, vec!["    \"\"\"The caller needs it.", "    \"\"\""]);
        assert_eq!(py_found[0].tree.new_text, "The caller needs it. ");

        assert_eq!(changed_blocks("a\n", "b\n", "a.unknown", &cfg), None);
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

        let wa = root.join("wa");
        let wb = root.join("wb");
        git(&main, &["worktree", "add", "-q", "--detach", wa.to_str().ok_or("non-UTF-8 worktree path")?, &base])?;
        git(&main, &["worktree", "add", "-q", "--detach", wb.to_str().ok_or("non-UTF-8 worktree path")?, &base])?;

        fs::write(wa.join("a.hpp"), CPP.replace("// The chain so far.\n", ""))?;
        fs::write(wb.join("a.hpp"), CPP.replace("such ends", "non-integer ends"))?;

        let worktrees = vec![('A', wa), ('B', wb)];
        let (changes, unread) = collect(&base, &worktrees, None)?;
        let report = render(&changes, &unread, &worktrees);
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
        let (changes, _) = collect("HEAD", &[('A', main.to_path_buf())], None)?;
        assert_eq!(changes.iter().map(|change| change.path.as_str()).collect::<Vec<_>>(), vec!["é.hpp"]);
        Ok(())
    }

    #[test]
    fn a_deleted_block_has_no_new_lines() {
        let new =
            CPP.replace("// Ends that are not integers.\n// The functions that take such ends match exactly.\n", "");
        let found = changed(CPP, &new, "a.hpp", &Config::default());
        assert_eq!(found.iter().map(|block| block.tree.new.clone()).collect::<Vec<_>>(), vec![Vec::<String>::new()]);
    }

    #[test]
    fn a_removed_line_touches_the_blocks_around_it_and_keeps_the_others_untouched() {
        let old = "// A.\n// B.\nint x;\n// C.\n";
        let kept = old.replace("// B.\n", "");
        let found = changed(old, &kept, "a.hpp", &Config::default());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].first, 1);
        assert_eq!(found[0].tree.touched, HashSet::from([1]));
        let inserted = old.replace("int x;\n", "int x;\nint y;\n");
        let found = changed(old, &inserted, "a.hpp", &Config::default());
        assert_eq!(found.iter().map(|block| block.first).collect::<Vec<_>>(), vec![4]);
        assert_eq!(changed(old, old, "a.hpp", &Config::default()).len(), 0);
    }
}
