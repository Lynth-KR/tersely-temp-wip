// SPDX-License-Identifier: MIT
//! This module runs `git` to find a repository, list its files and their changes, and read files at a revision.
//! It also parses the trailers of a commit message.

use std::collections::HashSet;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::outcome::diagnostic::{FILE_ADDED_MESSAGE, FILE_DELETED_MESSAGE};
use crate::outcome::error::{Error, Result};

/// Returns the standard output of `git` with `args`, run in `root`.
/// If `git` fails, this function returns an error.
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

/// Returns the standard output of `git` with `args`, run in `root`, as text.
/// If `git` fails or if its output is not UTF-8, this function returns an error.
pub(crate) fn git(root: &Path, args: &[&str]) -> Result<String> {
    String::from_utf8(git_bytes(root, args)?).map_err(|err| Error::git(format!("git output is not UTF-8: {err}")))
}

/// Splits NUL-terminated `bytes` of Git output into paths, replacing bytes that are not UTF-8.
fn nul_separated_paths(bytes: &[u8]) -> impl Iterator<Item = String> {
    bytes
        .split(|&byte| byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| String::from_utf8_lossy(path).into_owned())
}

/// Reports whether the repository at `root` has a commit at `HEAD`.
pub(crate) fn has_head(root: &Path) -> bool {
    git(root, &["rev-parse", "--verify", "HEAD"]).is_ok()
}

/// Returns the root of the working tree that contains `folder`.
/// When `folder` is outside a repository, this function returns `None`.
pub(crate) fn git_root(folder: &Path) -> Option<PathBuf> {
    let output = git(folder, &["rev-parse", "--show-toplevel"]).ok()?;
    let root = output.trim();
    (!root.is_empty()).then(|| PathBuf::from(root))
}

/// Lists the tracked and the untracked non-ignored files under `subpaths` that the working tree contains.
pub(crate) fn git_files(root: &Path, subpaths: &[&str]) -> Result<Vec<String>> {
    let mut args = vec!["ls-files", "-z", "--cached", "--others", "--exclude-standard"];
    if !subpaths.is_empty() {
        args.push("--");
        args.extend(subpaths);
    }
    let can_be_in_working_tree = |path: &String| {
        // `nul_separated_paths` replaces a byte that is not UTF-8, so the file system has no file of the new name.
        // The list retains such a file, and the check then reports that it cannot read the file.
        if path.contains(char::REPLACEMENT_CHARACTER) {
            return true;
        }
        // A file can replace the folder of a deleted file.
        // `try_exists` then fails because a part of the path is not a folder.
        // Another failure, such as a denied permission, does not prove that the file is absent.
        root.join(path).try_exists().unwrap_or_else(|err| err.kind() != ErrorKind::NotADirectory)
    };
    // `--cached` also lists a deleted file.
    // Both options list a symbolic link whose target is absent.
    Ok(nul_separated_paths(&git_bytes(root, &args)?).filter(can_be_in_working_tree).collect())
}

/// This is how the working tree differs from `HEAD` for a tracked file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FileStatus {
    Added,
    Deleted,
    Modified,
}

impl FileStatus {
    /// Returns what a check says of a file that the change adds or deletes as a whole, or `None` for a modified file.
    pub(crate) fn whole_file_message(self) -> Option<&'static str> {
        match self {
            Self::Added => Some(FILE_ADDED_MESSAGE),
            Self::Deleted => Some(FILE_DELETED_MESSAGE),
            Self::Modified => None,
        }
    }
}

/// This is a tracked file that differs from `HEAD`.
pub(crate) struct TrackedChange {
    pub(crate) path: String,
    pub(crate) status: FileStatus,
}

/// This contains the files of a working tree that differ from `HEAD`, and the files that Git does not track yet.
pub(crate) struct WorkingTreeChanges {
    pub(crate) tracked: Vec<TrackedChange>,
    pub(crate) untracked: Vec<String>,
}

/// Lists the files under `paths` that differ from `HEAD`, and the untracked ones.
/// An empty `paths` means all files.
pub(crate) fn working_tree_changes(root: &Path, paths: &[String]) -> Result<WorkingTreeChanges> {
    // A rename prints a status and two paths, which breaks the pairs of a status and a path that the loop reads.
    let mut diff_args = vec!["diff", "HEAD", "--no-renames", "--name-status", "-z", "--"];
    diff_args.extend(paths.iter().map(String::as_str));
    let diff_output = git_bytes(root, &diff_args)?;
    let fields: Vec<String> = nul_separated_paths(&diff_output).collect();
    let tracked = fields
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[status, path]| {
            let status = match status.as_str() {
                "A" => FileStatus::Added,
                "D" => FileStatus::Deleted,
                _ => FileStatus::Modified,
            };
            TrackedChange { path: path.clone(), status }
        })
        .collect();

    let mut ls_files_args = vec!["ls-files", "--others", "--exclude-standard", "-z", "--"];
    ls_files_args.extend(paths.iter().map(String::as_str));
    let untracked = nul_separated_paths(&git_bytes(root, &ls_files_args)?).collect();
    Ok(WorkingTreeChanges { tracked, untracked })
}

/// Returns the text of each of `paths` at `rev` through one `git cat-file --batch` process.
///
/// A path that has no blob at `rev`, or a blob that is not UTF-8, yields `None`.
#[expect(
    clippy::let_underscore_must_use,
    reason = "a write fails only when git stops reading, and the status of git then reports the failure"
)]
pub(crate) fn texts_or_none_at(root: &Path, rev: &str, paths: &[&str]) -> Result<Vec<Option<String>>> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    // `git cat-file --batch` reads one request on each line, so a path with a line feed needs its own `git show`.
    let batch_indexes: Vec<usize> = (0..paths.len()).filter(|&index| !paths[index].contains('\n')).collect();
    let mut requests = String::new();
    for &index in &batch_indexes {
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
    // Git can fill its output pipe while Tersely still writes the requests.
    // So a thread writes them while this thread reads the output.
    let writer = std::thread::spawn(move || stdin.write_all(requests.as_bytes()));
    let output = child.wait_with_output().map_err(|err| Error::git(format!("git failed: {err}")))?;
    let _ = writer.join();
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(Error::git(format!("git cat-file --batch failed: {}", stderr.trim())));
    }

    let mut texts: Vec<Option<String>> = vec![None; paths.len()];
    let mut unread_output = output.stdout.as_slice();
    for &index in &batch_indexes {
        let Some(header_end) = unread_output.iter().position(|&byte| byte == b'\n') else {
            break;
        };
        let header = String::from_utf8_lossy(&unread_output[..header_end]);
        unread_output = &unread_output[header_end + 1..];
        // For a path that `rev` lacks, the header is the request and `missing`.
        // The path can contain blanks and numbers, so only the end of the header has fixed fields.
        let mut fields = header.rsplitn(3, ' ');
        let (Some(size), Some(object_type)) = (fields.next(), fields.next()) else {
            continue;
        };
        let Ok(size) = size.parse::<usize>() else {
            continue;
        };
        let (contents, after_contents) = unread_output.split_at(size.min(unread_output.len()));
        unread_output = after_contents.strip_prefix(b"\n").unwrap_or(after_contents);
        if object_type == "blob" {
            texts[index] = String::from_utf8(contents.to_vec()).ok();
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
pub(crate) fn texts_at(root: &Path, rev: &str, paths: &[&str]) -> Result<Vec<String>> {
    let texts = texts_or_none_at(root, rev, paths)?;
    paths
        .iter()
        .zip(texts)
        .map(|(path, text)| match text {
            Some(text) => Ok(text),
            None => git(root, &["show", &format!("{rev}:{path}")]),
        })
        .collect()
}

/// Parses Git trailers from commit message `lines` via `git interpret-trailers`.
#[expect(
    clippy::let_underscore_must_use,
    reason = "a write fails only when git stops reading, and the status of git then decides the result"
)]
pub(crate) fn trailer_lines(lines: &[String]) -> HashSet<String> {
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
        let mut message = lines.join("\n");
        message.push('\n');
        let _ = stdin.write_all(message.as_bytes());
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

    // The file systems of macOS and Windows accept no such name.
    #[cfg(target_os = "linux")]
    #[test]
    fn working_tree_changes_and_git_files_list_a_file_whose_name_is_not_utf8()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::ffi::OsStrExt;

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
        let changes = working_tree_changes(root, &[])?;
        assert_eq!(changes.tracked.len(), 1);
        assert_eq!(git_files(root, &[])?.len(), 1);
        Ok(())
    }

    #[test]
    fn texts_at_and_texts_or_none_at_read_the_files_of_a_revision()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        git(root, &["init", "-q"])?;
        git(root, &["config", "user.name", "t"])?;
        git(root, &["config", "user.email", "t@t"])?;
        fs::write(root.join("a.txt"), "one\ntwo\n")?;
        fs::write(root.join("empty.txt"), "")?;
        fs::write(root.join("bad.bin"), b"\xff\xfe")?;
        git(root, &["add", "."])?;
        git(root, &["commit", "-qm", "base"])?;
        let texts = texts_or_none_at(root, "HEAD", &["a.txt", "gone.txt", "empty.txt", "bad.bin", "a.txt"])?;
        assert_eq!(
            texts,
            vec![Some("one\ntwo\n".to_string()), None, Some(String::new()), None, Some("one\ntwo\n".to_string()),]
        );
        // If the header of the missing path is split from its start, the field for the size of a file contains 64.
        assert_eq!(
            texts_or_none_at(root, "HEAD", &["build 10 64 bit.txt", "a.txt"])?,
            [None, Some("one\ntwo\n".to_string())]
        );
        assert!(texts_at(root, "HEAD", &["a.txt", "gone.txt"]).is_err());
        assert_eq!(texts_at(root, "HEAD", &["a.txt"])?, vec!["one\ntwo\n".to_string()]);
        Ok(())
    }

    // Windows accepts no line feed in the name of a file.
    #[cfg(unix)]
    #[test]
    fn texts_or_none_at_reads_a_file_whose_name_contains_a_line_feed()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        git(root, &["init", "-q"])?;
        git(root, &["config", "user.name", "t"])?;
        git(root, &["config", "user.email", "t@t"])?;
        fs::write(root.join("a.txt"), "one\n")?;
        fs::write(root.join("a\nb.txt"), "newline\n")?;
        git(root, &["add", "."])?;
        git(root, &["commit", "-qm", "base"])?;
        assert_eq!(
            texts_or_none_at(root, "HEAD", &["a\nb.txt", "a.txt"])?,
            [Some("newline\n".to_string()), Some("one\n".to_string())]
        );
        Ok(())
    }
}
