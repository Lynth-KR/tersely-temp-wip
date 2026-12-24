// SPDX-License-Identifier: MIT
//! This module implements the `tersely deletions` subcommand, which compares comment deletions across worktrees.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::frontend::cli::{CommandResult, DiffArgs, ExitStatus};
use crate::outcome::error::Error;

/// Prints comment blocks changed in `worktrees` relative to `base`.
/// It labels the worktrees alphabetically, starting from `A`.
pub fn run(base: &str, worktrees: &[PathBuf], diff: &DiffArgs, current_dir: &Path) -> CommandResult {
    // The report names each worktree as the user provided it, and `collect` reads it at its absolute path.
    let worktrees_as_given: Vec<(char, PathBuf)> = ('A'..).zip(worktrees.iter().cloned()).collect();
    let absolute_worktrees: Vec<(char, PathBuf)> =
        worktrees_as_given.iter().map(|(label, worktree)| (*label, current_dir.join(worktree))).collect();
    let comparison = crate::check::deletions::collect(base, &absolute_worktrees, diff.diff_algorithm)?;
    let report = crate::check::deletions::render(&comparison, &worktrees_as_given);
    io::stdout().write_all(report.as_bytes()).map_err(|err| Error::io("failed to write standard output", err))?;
    Ok(ExitStatus::Clean)
}
