// SPDX-License-Identifier: MIT
//! Implements the `tersely deletions` subcommand comparing comment deletions across worktrees.

use std::io::{self, Write};
use std::path::PathBuf;

use crate::cli::{CommandResult, ExitStatus};
use crate::error::{Error, Result};

/// Prints comment blocks changed in `worktrees` relative to `base`, labeled alphabetically starting from `A`.
pub fn cmd_deletions(base: &str, worktrees: &[PathBuf]) -> CommandResult {
    print_deletions(base, worktrees).map_err(Into::into)
}

fn print_deletions(base: &str, worktrees: &[PathBuf]) -> Result<ExitStatus> {
    let labeled: Vec<(char, PathBuf)> = ('A'..).zip(worktrees.iter().cloned()).collect();
    let (changes, unread) = crate::deletions::collect(base, &labeled)?;
    let rendered = crate::deletions::render(&changes, &unread, &labeled);
    io::stdout().write_all(rendered.as_bytes()).map_err(|err| Error::io("failed to write standard output", err))?;
    Ok(ExitStatus::Clean)
}
