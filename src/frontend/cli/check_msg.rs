// SPDX-License-Identifier: MIT

use std::fs;
use std::path::Path;

use crate::check::commit_msg::check_commit_message;
use crate::frontend::cli::{CommandResult, ConfigArgs, ExitStatus, OutputOptions, check::report_findings, load_config};
use crate::outcome::error::Error;
use crate::settings::config::CliOverrides;

/// Checks a commit message file against prose rules while stripping known trailers and prefixes.
pub fn run(file: &Path, output: &OutputOptions, config_args: &ConfigArgs, current_dir: &Path) -> CommandResult {
    let overrides = CliOverrides { min_severity: output.min_severity, ..CliOverrides::default() };
    let config = load_config(config_args, overrides, current_dir)?;
    let raw = fs::read_to_string(file).map_err(|err| Error::path_io(file, err))?;

    let file_key = file.to_string_lossy().into_owned();
    let Some(findings) = check_commit_message(&file_key, &raw, &config)? else {
        return Ok(ExitStatus::Clean);
    };
    report_findings(&findings, output, &config)
}
