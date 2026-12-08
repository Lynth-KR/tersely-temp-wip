// SPDX-License-Identifier: MIT
//! Runs Git subprocess commands for repository inspection, file listing, and trailer parsing.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::error::{Error, Result};

/// Runs `git` with `args` in `root` and returns UTF-8 standard output.
pub(crate) fn git(root: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|err| Error::git(format!("git failed: {err}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(Error::git(format!("git {} failed: {}", args.join(" "), stderr.trim())));
    }
    String::from_utf8(output.stdout).map_err(|err| Error::git(format!("git output is not UTF-8: {err}")))
}

/// Reports whether the repository at `root` contains a `HEAD` commit.
pub(crate) fn has_head(root: &Path) -> bool {
    Command::new("git")
        .args(["rev-parse", "--verify", "HEAD"])
        .current_dir(root)
        .output()
        .is_ok_and(|out| out.status.success())
}

/// Returns the root of the enclosing git repository if present.
pub(crate) fn git_root() -> Option<PathBuf> {
    let output = Command::new("git").args(["rev-parse", "--show-toplevel"]).output().ok()?;
    if output.status.success() {
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !text.is_empty() {
            return Some(PathBuf::from(text));
        }
    }
    None
}

/// Returns the repository root directory reported by `git rev-parse --show-toplevel` from `folder`.
pub(crate) fn toplevel(folder: &Path) -> Result<String> {
    let out = git(folder, &["rev-parse", "--show-toplevel"])?;
    Ok(out.trim().to_string())
}

/// Lists tracked and untracked non-ignored files under `subpaths` via `git ls-files`.
pub(crate) fn git_files(root: &Path, subpaths: &[&str]) -> Result<Vec<String>> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(root).args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"]);
    if !subpaths.is_empty() {
        cmd.arg("--");
        cmd.args(subpaths);
    }
    let output = cmd.output().map_err(|err| Error::git(format!("git ls-files failed: {err}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(Error::git(format!("git ls-files failed: {stderr}")));
    }
    let items = output
        .stdout
        .split(|&b| b == 0)
        .filter(|slice| !slice.is_empty())
        .map(|slice| String::from_utf8_lossy(slice).into_owned())
        .collect();
    Ok(items)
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
