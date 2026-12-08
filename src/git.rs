// SPDX-License-Identifier: MIT
//! Runs Git subprocess commands for repository inspection, file listing, and trailer parsing.

use std::borrow::Cow;
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::error::{Error, Result};

/// Runs `git` with `args` in `root` and returns the bytes of standard output.
fn git_bytes(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|err| Error::git(format!("git failed: {err}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(Error::git(format!("git {} failed: {}", args.join(" "), stderr.trim())));
    }
    Ok(output.stdout)
}

/// Runs `git` with `args` in `root` and returns UTF-8 standard output.
pub(crate) fn git(root: &Path, args: &[&str]) -> Result<String> {
    String::from_utf8(git_bytes(root, args)?).map_err(|err| Error::git(format!("git output is not UTF-8: {err}")))
}

/// Splits NUL-terminated `bytes` of Git output into paths, replacing bytes that are not UTF-8.
fn nul_paths(bytes: &[u8]) -> impl Iterator<Item = String> {
    bytes
        .split(|&byte| byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| String::from_utf8_lossy(path).into_owned())
}

/// Reports whether the repository at `root` contains a `HEAD` commit.
pub(crate) fn has_head(root: &Path) -> bool {
    git(root, &["rev-parse", "--verify", "HEAD"]).is_ok()
}

/// Returns the root of the git repository that holds `folder`, if there is one.
pub(crate) fn git_root(folder: &Path) -> Option<PathBuf> {
    let out = git(folder, &["rev-parse", "--show-toplevel"]).ok()?;
    let text = out.trim();
    (!text.is_empty()).then(|| PathBuf::from(text))
}

/// Lists tracked and untracked non-ignored files under `subpaths` via `git ls-files`.
pub(crate) fn git_files(root: &Path, subpaths: &[&str]) -> Result<Vec<String>> {
    let mut args = vec!["ls-files", "-z", "--cached", "--others", "--exclude-standard"];
    if !subpaths.is_empty() {
        args.push("--");
        args.extend(subpaths);
    }
    Ok(nul_paths(&git_bytes(root, &args)?).collect())
}

const ADDS_FILE: &str = "the change adds the file";
const DELETES_FILE: &str = "the change deletes the file";

/// How the working tree differs from `HEAD` for a tracked file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Added,
    Deleted,
    Modified,
}

impl Status {
    /// Returns what a check says of a file that the change adds or deletes as a whole, or `None` for a modified file.
    pub(crate) fn whole_file_message(self) -> Option<&'static str> {
        match self {
            Self::Added => Some(ADDS_FILE),
            Self::Deleted => Some(DELETES_FILE),
            Self::Modified => None,
        }
    }
}

/// The files of a working tree that differ from `HEAD`, and the files that Git does not track yet.
pub(crate) struct HeadChanges {
    pub(crate) tracked: Vec<(String, Status)>,
    pub(crate) untracked: Vec<String>,
}

/// One difference between the working tree and `HEAD` that a check reports at a line of a file.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct HeadChange {
    pub(crate) path: String,
    pub(crate) line: usize,
    pub(crate) message: Cow<'static, str>,
}

impl HeadChange {
    pub(crate) fn new(path: impl Into<String>, line: usize, message: impl Into<Cow<'static, str>>) -> Self {
        Self { path: path.into(), line, message: message.into() }
    }

    /// Reports a file that the change adds and Git does not track yet.
    pub(crate) fn untracked(path: impl Into<String>) -> Self {
        Self::new(path, 1, ADDS_FILE)
    }
}

/// Lists the files under `paths` (all files when empty) that differ from `HEAD`, and the untracked ones.
pub(crate) fn head_changes(root: &Path, paths: &[String]) -> Result<HeadChanges> {
    let mut diff_args = vec!["diff", "HEAD", "--no-renames", "--name-status", "-z", "--"];
    diff_args.extend(paths.iter().map(String::as_str));
    let diff_out = git_bytes(root, &diff_args)?;
    let fields: Vec<String> = nul_paths(&diff_out).collect();
    let tracked = fields
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[status, path]| {
            let status = match status.as_str() {
                "A" => Status::Added,
                "D" => Status::Deleted,
                _ => Status::Modified,
            };
            (path.clone(), status)
        })
        .collect();

    let mut ls_args = vec!["ls-files", "--others", "--exclude-standard", "-z", "--"];
    ls_args.extend(paths.iter().map(String::as_str));
    let untracked = nul_paths(&git_bytes(root, &ls_args)?).collect();
    Ok(HeadChanges { tracked, untracked })
}

/// Parses Git trailers from commit message `lines` via `git interpret-trailers`.
pub(crate) fn interpret_trailers(lines: &[String]) -> HashSet<String> {
    let Ok(mut child) = Command::new("git")
        .args(["interpret-trailers", "--parse"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    else {
        return HashSet::new();
    };
    if let Some(mut stdin) = child.stdin.take() {
        let mut payload = lines.join("\n");
        payload.push('\n');
        let _ = stdin.write_all(payload.as_bytes());
    }
    let Ok(output) = child.wait_with_output() else {
        return HashSet::new();
    };
    if !output.status.success() {
        return HashSet::new();
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.split('\n').filter(|line| !line.trim().is_empty()).map(|line| line.trim_end().to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::ffi::OsStrExt;

    #[test]
    fn head_changes_lists_a_file_whose_name_is_not_utf8() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        git(root, &["init", "-q"])?;
        git(root, &["config", "user.name", "t"])?;
        git(root, &["config", "user.email", "t@t"])?;
        let name = std::ffi::OsStr::from_bytes(b"a\xff.py");
        fs::write(root.join(name), "x = 1\n")?;
        git(root, &["add", "."])?;
        git(root, &["commit", "-qm", "base"])?;
        fs::write(root.join(name), "x = 2\n")?;
        let changes = head_changes(root, &[])?;
        assert_eq!(changes.tracked.len(), 1);
        assert_eq!(git_files(root, &[])?.len(), 1);
        Ok(())
    }
}
