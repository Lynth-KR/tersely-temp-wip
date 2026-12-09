// SPDX-License-Identifier: MIT
//! This module implements the hidden subcommand `tersely debug`, which tests of the readers use.
//! Its output can change in any release.

use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;

use serde::Serialize;

use crate::cli::{CommandResult, ConfigArgs, ExitStatus};
use crate::config::project_root;
use crate::discovery::targets;
use crate::error::Error;
use crate::extract::{RoleRow, read_code, readable, role_rows};
use crate::git::git_root;
use crate::paths::{relative_posix, resolve_path};

/// This struct is a line of the output of `tersely debug roles`: a row of a comment block.
#[derive(Serialize)]
struct RoleLine<'a> {
    path: &'a str,
    #[serde(flatten)]
    row: &'a RoleRow,
}

/// Prints one JSON object for each row of each comment block of the files under `paths`.
pub fn cmd_debug_roles(paths: &[String], config: &ConfigArgs) -> CommandResult {
    let root = resolve_path(&project_root());
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let cwd_resolved = resolve_path(&cwd);
    let mut resolver = config.resolver(&root)?;
    let in_git = git_root(std::path::Path::new(".")).is_some();
    let found = targets(&root, in_git, paths, &mut |key| resolver.for_path(key))?;

    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    for key in &found.paths {
        let settings = resolver.for_path(key)?;
        let kind = settings.kind(key);
        if !readable(&kind) {
            continue;
        }
        let Ok(data) = fs::read(root.join(key)) else {
            continue;
        };
        if data.contains(&0) {
            continue;
        }
        let text = String::from_utf8_lossy(&data);
        let options = settings.reading();
        let Some(source) = read_code(&kind, &text, &options) else {
            continue;
        };
        let rows = role_rows(&source, &options);
        let shown = relative_posix(&root.join(key), &cwd_resolved);
        for row in &rows {
            let entry = RoleLine { path: &shown, row };
            let json = serde_json::to_string(&entry)
                .map_err(|err| Error::config(format!("failed to format a row as JSON: {err}")))?;
            writeln!(out, "{json}").map_err(|err| Error::io("failed to write standard output", err))?;
        }
    }
    out.flush().map_err(|err| Error::io("failed to write standard output", err))?;
    Ok(ExitStatus::Clean)
}
