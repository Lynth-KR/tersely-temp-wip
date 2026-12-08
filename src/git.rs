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

/// A tracked file that differs from `HEAD`.
pub(crate) struct TrackedChange {
    pub(crate) path: String,
    pub(crate) status: Status,
}

/// The files of a working tree that differ from `HEAD`, and the files that Git does not track yet.
pub(crate) struct HeadChanges {
    pub(crate) tracked: Vec<TrackedChange>,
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
            TrackedChange { path: path.clone(), status }
        })
        .collect();

    let mut ls_args = vec!["ls-files", "--others", "--exclude-standard", "-z", "--"];
    ls_args.extend(paths.iter().map(String::as_str));
    let untracked = nul_paths(&git_bytes(root, &ls_args)?).collect();
    Ok(HeadChanges { tracked, untracked })
}

/// Returns the text of each of `paths` at `rev` through one `git cat-file --batch` process.
///
/// A path that has no blob at `rev`, or a blob that is not UTF-8, gives `None`.
pub(crate) fn show_many(root: &Path, rev: &str, paths: &[&str]) -> Result<Vec<Option<String>>> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let batched: Vec<usize> = (0..paths.len()).filter(|&index| !paths[index].contains('\n')).collect();
    let mut requests = String::new();
    for &index in &batched {
        requests.push_str(rev);
        requests.push(':');
        requests.push_str(paths[index]);
        requests.push('\n');
    }
    let mut child = Command::new("git")
        .args(["cat-file", "--batch"])
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| Error::git(format!("git failed: {err}")))?;
    let mut stdin = child.stdin.take().ok_or_else(|| Error::git("git cat-file has no standard input"))?;
    let writer = std::thread::spawn(move || stdin.write_all(requests.as_bytes()));
    let output = child.wait_with_output().map_err(|err| Error::git(format!("git failed: {err}")))?;
    let _ = writer.join();
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(Error::git(format!("git cat-file --batch failed: {}", stderr.trim())));
    }

    let mut texts: Vec<Option<String>> = vec![None; paths.len()];
    let mut rest = output.stdout.as_slice();
    for &index in &batched {
        let Some(end) = rest.iter().position(|&byte| byte == b'\n') else {
            break;
        };
        let header = String::from_utf8_lossy(&rest[..end]);
        rest = &rest[end + 1..];
        let mut fields = header.rsplitn(3, ' ');
        let (Some(size), Some(kind)) = (fields.next(), fields.next()) else {
            continue;
        };
        let Ok(size) = size.parse::<usize>() else {
            continue;
        };
        let (body, after) = rest.split_at(size.min(rest.len()));
        rest = after.strip_prefix(b"\n").unwrap_or(after);
        if kind == "blob" {
            texts[index] = String::from_utf8(body.to_vec()).ok();
        }
    }
    for (index, path) in paths.iter().enumerate() {
        if path.contains('\n') {
            texts[index] = git(root, &["show", &format!("{rev}:{path}")]).ok();
        }
    }
    Ok(texts)
}

/// Returns the text of each of `paths` at `rev`, or the error of `git show` for the first that is not text.
pub(crate) fn show_texts(root: &Path, rev: &str, paths: &[&str]) -> Result<Vec<String>> {
    let found = show_many(root, rev, paths)?;
    paths
        .iter()
        .zip(found)
        .map(|(path, text)| match text {
            Some(text) => Ok(text),
            None => git(root, &["show", &format!("{rev}:{path}")]),
        })
        .collect()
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

    #[test]
    fn show_many_reads_blobs_in_one_process_and_maps_the_rest_to_none()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        git(root, &["init", "-q"])?;
        git(root, &["config", "user.name", "t"])?;
        git(root, &["config", "user.email", "t@t"])?;
        fs::write(root.join("a.txt"), "one\ntwo\n")?;
        fs::write(root.join("empty.txt"), "")?;
        fs::write(root.join("bad.bin"), b"\xff\xfe")?;
        fs::write(root.join("a\nb.txt"), "newline\n")?;
        git(root, &["add", "."])?;
        git(root, &["commit", "-qm", "base"])?;
        let found = show_many(root, "HEAD", &["a.txt", "gone.txt", "empty.txt", "bad.bin", "a\nb.txt", "a.txt"])?;
        assert_eq!(
            found,
            vec![
                Some("one\ntwo\n".to_string()),
                None,
                Some(String::new()),
                None,
                Some("newline\n".to_string()),
                Some("one\ntwo\n".to_string()),
            ]
        );
        assert!(show_texts(root, "HEAD", &["a.txt", "gone.txt"]).is_err());
        assert_eq!(show_texts(root, "HEAD", &["a.txt"])?, vec!["one\ntwo\n".to_string()]);
        Ok(())
    }
}
