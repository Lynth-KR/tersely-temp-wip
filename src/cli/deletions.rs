// SPDX-License-Identifier: MIT
//! This module implements the `tersely deletions` subcommand, which compares comment deletions across worktrees.

use std::io::{self, Write};
use std::path::PathBuf;

use crate::cli::{CommandResult, DiffArgs, ExitStatus};
use crate::error::Error;

/// Prints comment blocks changed in `worktrees` relative to `base`, labeled alphabetically starting from `A`.
pub fn cmd_deletions(base: &str, worktrees: &[PathBuf], diff: &DiffArgs) -> CommandResult {
    let labeled: Vec<(char, PathBuf)> = ('A'..).zip(worktrees.iter().cloned()).collect();
    let (changes, unread) = crate::deletions::collect(base, &labeled, diff.diff_algorithm)?;
    let rendered = crate::deletions::render(&changes, &unread, &labeled);
    io::stdout().write_all(rendered.as_bytes()).map_err(|err| Error::io("failed to write standard output", err))?;
    Ok(ExitStatus::Clean)
}
