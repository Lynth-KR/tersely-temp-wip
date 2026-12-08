// SPDX-License-Identifier: MIT
//! Command-line adapter that runs `tersely check-msg` on a commit message file.

use std::fs;
use std::path::Path;

use crate::cli::{OutputOptions, check::report_findings, load_settings};
use crate::commit_msg::check_commit_message;

/// Checks a commit message file against prose rules while stripping known trailers and prefixes.
#[must_use]
pub fn cmd_check_msg(file: &Path, output: &OutputOptions, config_path: Option<&Path>, isolated: bool) -> i32 {
    let settings = match load_settings(config_path, isolated) {
        Ok(cfg) => cfg,
        Err(err) => {
            eprintln!("error: {err}");
            return 2;
        }
    };
    let raw = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(err) => {
            eprintln!("error: {}: {err}", file.display());
            return 2;
        }
    };

    let file_key = file.to_string_lossy().into_owned();
    let found = match check_commit_message(&file_key, &raw, &settings) {
        Ok(Some(items)) => items,
        Ok(None) => return 0,
        Err(err) => {
            eprintln!("error: {err}");
            return 2;
        }
    };

    match report_findings(&found, output, &settings) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {err}");
            2
        }
    }
}
