// SPDX-License-Identifier: MIT
//! Structure-comparison check verifying that Markdown changes edit only prose.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use serde::Deserialize;

use crate::difflib::differences;
use crate::error::{Error, Result};
use crate::git::git;
use crate::markdown;
use crate::vale::run_vale_structure;

/// Diagnostic message emitted when Markdown structure changes.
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

/// Reports working-tree Markdown edits against `HEAD` that alter document structure.
pub(crate) fn structure_changes(root: &Path, paths: &[String]) -> Result<Vec<(String, usize, String)>> {
    let mut diff_args = vec!["diff", "HEAD", "--no-renames", "--name-status", "-z", "--"];
    diff_args.extend(paths.iter().map(String::as_str));
    let diff_out = git(root, &diff_args)?;
    let fields: Vec<&str> = diff_out.split('\0').collect();

    let mut out: Vec<(String, usize, String)> = Vec::new();
    let mut pairs: Vec<(String, String, String)> = Vec::new();

    for &[status, path] in fields.as_chunks::<2>().0 {
        if !markdown::is_markdown(path) {
            continue;
        }
        if status == "A" || status == "D" {
            let msg = if status == "A" { "the change adds the file" } else { "the change deletes the file" };
            out.push((path.to_string(), 1, msg.to_string()));
            continue;
        }
        let old = git(root, &["show", &format!("HEAD:{path}")])?;
        let new = fs::read_to_string(root.join(path)).map_err(|err| Error::io(path, err))?;
        pairs.push((path.to_string(), old, new));
    }

    let mut ls_args = vec!["ls-files", "--others", "--exclude-standard", "-z", "--"];
    ls_args.extend(paths.iter().map(String::as_str));
    let untracked = git(root, &ls_args)?;
    for path in untracked.split('\0') {
        if !path.is_empty() && markdown::is_markdown(path) {
            out.push((path.to_string(), 1, "the change adds the file".to_string()));
        }
    }

    if !pairs.is_empty() {
        let mut texts: Vec<&str> = Vec::with_capacity(pairs.len() * 2);
        for (_, old, new) in &pairs {
            texts.push(old.as_str());
            texts.push(new.as_str());
        }
        let found = shapes(&texts)?;
        if found.len() != pairs.len() * 2 {
            return Err(Error::vale(format!(
                "tersely-vale structure returned {} shapes for {} documents",
                found.len(),
                pairs.len() * 2
            )));
        }
        for (index, (path, _, _)) in pairs.iter().enumerate() {
            let old = &found[2 * index];
            let new = &found[2 * index + 1];
            let mut seen = HashSet::new();
            for line in differences(old, new) {
                if seen.insert(line) {
                    out.push((path.clone(), line, EDITS.to_string()));
                }
            }
        }
    }

    out.sort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_detects_prose_preservation_and_structural_edits() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let base = "# Title\n\nA **bold** claim with `code` and a [link](http://a.example).\n";
        let prose = "# Title\n\nSee [the page](http://a.example) for `code`, a plain claim.\n";
        let heading = "## Title\n\nA **bold** claim with `code` and a [link](http://a.example).\n";

        let found = shapes(&[base, prose, heading])?;
        assert_eq!(differences(&found[0], &found[1]), Vec::<usize>::new());
        assert_eq!(differences(&found[0], &found[2]), vec![1]);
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

        let found = structure_changes(root, &[])?;
        assert_eq!(
            found,
            vec![
                ("a.md".to_string(), 1, EDITS.to_string()),
                ("b.md".to_string(), 1, "the change deletes the file".to_string()),
                ("c.md".to_string(), 1, "the change adds the file".to_string()),
            ]
        );
        Ok(())
    }
}
