// SPDX-License-Identifier: MIT
//! Command-line adapter that runs `tersely check-msg` on a commit message file.

use std::fs;
use std::path::Path;

use crate::cli::{CommandResult, ConfigArgs, ExitStatus, OutputOptions, check::report_findings, load_settings};
use crate::commit_msg::check_commit_message;
use crate::error::{Error, Result};

/// Checks a commit message file against prose rules while stripping known trailers and prefixes.
pub fn cmd_check_msg(file: &Path, output: &OutputOptions, config: &ConfigArgs) -> CommandResult {
    check_msg(file, output, config).map_err(Into::into)
}

fn check_msg(file: &Path, output: &OutputOptions, config: &ConfigArgs) -> Result<ExitStatus> {
    let settings = load_settings(config)?;
    let raw = fs::read_to_string(file).map_err(|err| Error::path_io(file, err))?;

    let file_key = file.to_string_lossy().into_owned();
    let Some(found) = check_commit_message(&file_key, &raw, &settings)? else {
        return Ok(ExitStatus::Clean);
    };
    report_findings(&found, output, &settings)
}
