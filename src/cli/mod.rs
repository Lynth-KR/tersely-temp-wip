// SPDX-License-Identifier: MIT
//! The command-line handlers and the output rendering of the `tersely` binary live in this module.

pub mod check;
pub mod check_msg;
pub mod debug;
pub mod deletions;
pub mod init;
mod output;
pub mod rules;

pub use output::OutputFormat;

use std::path::PathBuf;
use std::sync::Arc;

use clap::Args;

use crate::config::{Config, project_root};
pub use crate::config::{ConfigArgs, DiffArgs};
use crate::diagnostic::Severity;
use crate::error::{Error, Result};
use crate::paths::resolve_path;

/// This enum is the exit status of a command that ran to its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitStatus {
    /// The command found nothing that fails it.
    Clean,
    /// The command found something that fails it.
    Findings,
    /// The command printed its own errors and failed.
    Failed,
}

impl ExitStatus {
    #[must_use]
    pub fn code(self) -> i32 {
        match self {
            Self::Clean => 0,
            Self::Findings => 1,
            Self::Failed => 2,
        }
    }

    pub(crate) fn from_findings(found: bool) -> Self {
        if found { Self::Findings } else { Self::Clean }
    }
}

pub type CommandResult = std::result::Result<ExitStatus, Error>;

/// This struct holds the output options that `check` and `check-msg` share.
#[derive(Args, Clone, Debug)]
pub struct OutputOptions {
    /// Show findings at or above this severity.
    #[arg(long, value_name = "LEVEL")]
    pub min_severity: Option<Severity>,
    /// Print the findings in this format.
    #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
    pub format: OutputFormat,
    /// Print per-rule finding counts.
    #[arg(long)]
    pub statistics: bool,
    /// Write output to PATH instead of standard output, or instead of standard error when `--fix` reads standard input.
    #[arg(long, value_name = "PATH")]
    pub output_file: Option<PathBuf>,
    /// Exit 1 when warnings exceed N.
    #[arg(long, value_name = "N")]
    pub max_warnings: Option<usize>,
    /// Exit 0 even when findings remain.
    #[arg(long)]
    pub exit_zero: bool,
}

pub(crate) fn load_settings(args: &ConfigArgs) -> Result<Arc<Config>> {
    let root = resolve_path(&project_root());
    args.resolver(&root)?.for_folder(&root)
}
