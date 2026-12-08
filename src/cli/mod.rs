// SPDX-License-Identifier: MIT
//! Command-line handlers and output rendering for the `tersely` binary.

pub mod check;
pub mod check_msg;
pub mod deletions;
pub mod init;
mod output;
pub mod rules;

use std::path::PathBuf;

use clap::Args;

pub use crate::config::ConfigArgs;
use crate::config::{Config, Resolver, load_config_file, project_root};
use crate::error::Result;
use crate::paths::resolve_path;

/// Output options shared between `check` and `check-msg`.
#[derive(Args, Clone, Debug)]
pub struct OutputOptions {
    /// Show findings at or above this severity.
    #[arg(long, value_name = "LEVEL", value_parser = ["suggestion", "warning", "error"])]
    pub min_severity: Option<String>,
    /// Output format.
    #[arg(long, default_value = "text", value_parser = ["text", "grouped", "json", "github", "sarif"])]
    pub format: String,
    /// Print per-rule finding counts.
    #[arg(long)]
    pub statistics: bool,
    /// Write output to PATH instead of standard output.
    #[arg(long, value_name = "PATH")]
    pub output_file: Option<PathBuf>,
    /// Exit 1 when warnings exceed N.
    #[arg(long, value_name = "N")]
    pub max_warnings: Option<usize>,
    /// Exit 0 even when findings remain.
    #[arg(long)]
    pub exit_zero: bool,
}

pub(crate) fn load_settings(args: &ConfigArgs) -> Result<Config> {
    if args.isolated {
        return Ok(Config::default());
    }
    if let Some(path) = &args.config {
        return load_config_file(path, None, 0);
    }
    let root = resolve_path(&project_root());
    let mut resolver = Resolver::new(root.clone(), None, Box::new(Ok));
    resolver.for_folder(&root)
}
