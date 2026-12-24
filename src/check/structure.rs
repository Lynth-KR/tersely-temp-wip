// SPDX-License-Identifier: MIT
//! This module contains the structure-comparison check, which verifies that Markdown changes edit only prose.

use std::fs;
use std::path::Path;

use crate::infra::diff::changed_line_numbers;
use crate::infra::git::{TrackedChange, WorkingTreeChanges, texts_at, working_tree_changes};
use crate::outcome::diagnostic::ChangeFinding;
use crate::outcome::error::{Error, Result};
use crate::parse::{Reading, shape};
use crate::project::{Head, Project};
use crate::text::position::LineNumber;

const STRUCTURE_EDIT_MESSAGE: &str = "the change edits the structure of the Markdown, not only its prose";

/// Returns the structural marks of each Markdown text in document order.
fn shapes(texts: &[&str]) -> Vec<Vec<(LineNumber, String)>> {
    texts.iter().map(|text| shape(text)).collect()
}

/// This struct pairs a modified Markdown path with its text at `HEAD` and in the working tree.
struct MarkdownRevision {
    path: String,
    old_text: String,
    new_text: String,
}

/// Reports whether the check reads `path`, a file under `root`, as Markdown under its configuration.
fn is_markdown_file(root: &Path, path: &str, project: &mut Project) -> Result<bool> {
    let file = project.file(path, Head::Disk(&root.join(path)))?;
    Ok(file.kind.is_some_and(|kind| kind.reading == Reading::Markdown))
}

/// Reports working-tree Markdown edits against `HEAD` that alter document structure.
pub(crate) fn structure_changes(root: &Path, paths: &[String], project: &mut Project) -> Result<Vec<ChangeFinding>> {
    let WorkingTreeChanges { tracked, untracked } = working_tree_changes(root, paths)?;
    let mut findings: Vec<ChangeFinding> = Vec::new();
    let mut modified_paths: Vec<String> = Vec::new();

    for TrackedChange { path, status } in tracked {
        if !is_markdown_file(root, &path, project)? {
            continue;
        }
        if let Some(message) = status.whole_file_message() {
            findings.push(ChangeFinding::new(path, LineNumber::FIRST, message));
        } else {
            modified_paths.push(path);
        }
    }
    for path in untracked {
        if is_markdown_file(root, &path, project)? {
            findings.push(ChangeFinding::untracked(path));
        }
    }

    let modified_names: Vec<&str> = modified_paths.iter().map(String::as_str).collect();
    let mut revisions: Vec<MarkdownRevision> = Vec::with_capacity(modified_paths.len());
    for (path, old_text) in modified_paths.iter().zip(texts_at(root, "HEAD", &modified_names)?) {
        let new_text = fs::read_to_string(root.join(path)).map_err(|err| Error::io(path, err))?;
        revisions.push(MarkdownRevision { path: path.clone(), old_text, new_text });
    }

    if !revisions.is_empty() {
        let mut texts: Vec<&str> = Vec::with_capacity(revisions.len() * 2);
        for revision in &revisions {
            texts.push(revision.old_text.as_str());
            texts.push(revision.new_text.as_str());
        }
        let document_shapes = shapes(&texts);
        for (index, revision) in revisions.iter().enumerate() {
            let mut changed_numbers = changed_line_numbers(
                &document_shapes[2 * index],
                &document_shapes[2 * index + 1],
                project.load_for_path(&revision.path)?.diff_algorithm,
            );
            changed_numbers.sort_unstable();
            // Several blocks can start on one line, such as a list, its item and the paragraph of the item.
            // So separate changes can have the same line, and one finding reports them.
            changed_numbers.dedup();
            findings.extend(
                changed_numbers
                    .into_iter()
                    .map(|number| ChangeFinding::new(revision.path.as_str(), number, STRUCTURE_EDIT_MESSAGE)),
            );
        }
    }

    findings.sort();
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::diff::DiffAlgorithm;
    use crate::infra::git::git;
    use crate::settings::config::{Config, GlobTable};

    #[test]
    fn shapes_detects_prose_preservation_and_structural_edits() {
        let base = "# Title\n\nA **bold** claim with `code` and a [link](http://a.example).\n";
        let prose = "# Title\n\nSee [the page](http://a.example) for `code`, a plain claim.\n";
        let heading = "## Title\n\nA **bold** claim with `code` and a [link](http://a.example).\n";

        let document_shapes = shapes(&[base, prose, heading]);
        assert_eq!(changed_line_numbers(&document_shapes[0], &document_shapes[1], DiffAlgorithm::default()), []);
        assert_eq!(
            changed_line_numbers(&document_shapes[0], &document_shapes[2], DiffAlgorithm::default()),
            [LineNumber::new(1)]
        );
    }

    #[test]
    fn a_file_that_associations_map_to_markdown_has_its_structure_checked()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        git(root, &["init", "-q"])?;
        git(root, &["config", "user.name", "t"])?;
        git(root, &["config", "user.email", "t@t"])?;
        fs::write(root.join("guide.md.ko"), "# Title\n\nOld text.\n")?;
        git(root, &["add", "guide.md.ko"])?;
        git(root, &["commit", "-qm", "base"])?;

        fs::write(root.join("guide.md.ko"), "## Title\n\nNew text.\n")?;
        let associations = GlobTable(vec![("*.md.ko".to_string(), "markdown".to_string())]);
        let config = Config { associations, ..Config::default() };
        let findings = structure_changes(root, &[], &mut Project::new(root.to_path_buf(), Some(config)))?;
        assert_eq!(findings, vec![ChangeFinding::new("guide.md.ko", LineNumber::new(1), STRUCTURE_EDIT_MESSAGE)]);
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

        let findings = structure_changes(root, &[], &mut Project::new(root.to_path_buf(), None))?;
        assert_eq!(
            findings,
            vec![
                ChangeFinding::new("a.md", LineNumber::new(1), STRUCTURE_EDIT_MESSAGE),
                ChangeFinding::new("b.md", LineNumber::new(1), "the change deletes the file"),
                ChangeFinding::untracked("c.md"),
            ]
        );
        Ok(())
    }
}
