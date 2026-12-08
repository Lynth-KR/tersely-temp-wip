// SPDX-License-Identifier: MIT
//! Structure-comparison check verifying that Markdown changes edit only prose.

use std::fs;
use std::path::Path;

use serde::Deserialize;

use crate::config::Resolver;
use crate::diff::differences;
use crate::error::{Error, Result};
use crate::git::{HeadChange, HeadChanges, TrackedChange, head_changes, show_texts};
use crate::markdown;
use crate::vale::run_vale_structure;

/// The finding reports this message when the structure of the Markdown changes.
pub(crate) const EDITS: &str = "the change edits the structure of the Markdown, not only its prose";

#[derive(Deserialize)]
struct ValeShapeMark {
    line: usize,
    key: String,
}

/// Returns the structural marks of each Markdown text in document order.
pub(crate) fn shapes(texts: &[&str]) -> Result<Vec<Vec<(usize, String)>>> {
    if texts.is_empty() {
        return Ok(Vec::new());
    }
    let value = run_vale_structure(texts)?;
    let parsed: Vec<Option<Vec<ValeShapeMark>>> =
        serde_json::from_value(value).map_err(|err| Error::vale(format!("failed to parse structure marks: {err}")))?;
    Ok(parsed
        .into_iter()
        .map(|marks| marks.unwrap_or_default().into_iter().map(|mark| (mark.line, mark.key)).collect())
        .collect())
}

/// A modified Markdown file with its text at `HEAD` and in the working tree.
struct Pair {
    path: String,
    old: String,
    new: String,
}

/// Reports working-tree Markdown edits against `HEAD` that alter document structure.
pub(crate) fn structure_changes(root: &Path, paths: &[String], resolver: &mut Resolver) -> Result<Vec<HeadChange>> {
    let HeadChanges { tracked, untracked } = head_changes(root, paths)?;
    let mut out: Vec<HeadChange> = Vec::new();
    let mut modified: Vec<String> = Vec::new();

    for TrackedChange { path, status } in tracked {
        if !markdown::is_markdown(&path) {
            continue;
        }
        if let Some(message) = status.whole_file_message() {
            out.push(HeadChange::new(path, 1, message));
        } else {
            modified.push(path);
        }
    }
    out.extend(untracked.into_iter().filter(|path| markdown::is_markdown(path)).map(HeadChange::untracked));

    let names: Vec<&str> = modified.iter().map(String::as_str).collect();
    let mut pairs: Vec<Pair> = Vec::with_capacity(modified.len());
    for (path, old) in modified.iter().zip(show_texts(root, "HEAD", &names)?) {
        let new = fs::read_to_string(root.join(path)).map_err(|err| Error::io(path, err))?;
        pairs.push(Pair { path: path.clone(), old, new });
    }

    if !pairs.is_empty() {
        let mut texts: Vec<&str> = Vec::with_capacity(pairs.len() * 2);
        for pair in &pairs {
            texts.push(pair.old.as_str());
            texts.push(pair.new.as_str());
        }
        let found = shapes(&texts)?;
        if found.len() != pairs.len() * 2 {
            return Err(Error::vale(format!(
                "tersely-vale structure returned {} shapes for {} documents",
                found.len(),
                pairs.len() * 2
            )));
        }
        for (index, pair) in pairs.iter().enumerate() {
            let mut lines =
                differences(&found[2 * index], &found[2 * index + 1], resolver.for_path(&pair.path)?.diff_algorithm);
            lines.sort_unstable();
            lines.dedup();
            out.extend(lines.into_iter().map(|line| HeadChange::new(pair.path.as_str(), line, EDITS)));
        }
    }

    out.sort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::DiffAlgorithm;
    use crate::git::git;

    #[test]
    fn shapes_detects_prose_preservation_and_structural_edits() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let base = "# Title\n\nA **bold** claim with `code` and a [link](http://a.example).\n";
        let prose = "# Title\n\nSee [the page](http://a.example) for `code`, a plain claim.\n";
        let heading = "## Title\n\nA **bold** claim with `code` and a [link](http://a.example).\n";

        let found = shapes(&[base, prose, heading])?;
        assert_eq!(differences(&found[0], &found[1], DiffAlgorithm::default()), Vec::<usize>::new());
        assert_eq!(differences(&found[0], &found[2], DiffAlgorithm::default()), vec![1]);
        Ok(())
    }

    #[test]
    fn structure_changes_checks_git_working_tree_markdown_files() -> std::result::Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        git(root, &["init", "-q"])?;
        git(root, &["config", "user.name", "t"])?;
        git(root, &["config", "user.email", "t@t"])?;
        fs::write(root.join("a.md"), "# Title\n\nOld text.\n")?;
        fs::write(root.join("b.md"), "Gone.\n")?;
        fs::write(root.join("a.py"), "x = 1\n")?;
        git(root, &["add", "a.md", "b.md", "a.py"])?;
        git(root, &["commit", "-qm", "base"])?;

        fs::write(root.join("a.md"), "## Title\n\nNew text.\n")?;
        fs::remove_file(root.join("b.md"))?;
        fs::write(root.join("c.md"), "New file.\n")?;
        fs::write(root.join("a.py"), "x = 2\n")?;

        let found = structure_changes(root, &[], &mut Resolver::new(root.to_path_buf(), None))?;
        assert_eq!(
            found,
            vec![
                HeadChange::new("a.md", 1, EDITS),
                HeadChange::new("b.md", 1, "the change deletes the file"),
                HeadChange::untracked("c.md"),
            ]
        );
        Ok(())
    }
}
