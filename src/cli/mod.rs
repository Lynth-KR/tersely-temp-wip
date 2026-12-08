// SPDX-License-Identifier: MIT
//! Command-line handlers and output rendering for the `tersely` binary.

pub mod check;
pub mod check_msg;
pub mod deletions;
pub mod init;
mod output;
pub mod rules;

pub use output::OutputFormat;

use std::path::PathBuf;
use std::sync::Arc;

use clap::Args;

pub use crate::config::ConfigArgs;
use crate::config::{Config, project_root};
use crate::diagnostic::Severity;
use crate::error::Result;
use crate::paths::resolve_path;

/// The exit status of a command that ran to its end.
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
    /// Returns the exit code of the process.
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

/// The result of a command: its exit status, or the error that stopped it.
pub type CommandResult = std::result::Result<ExitStatus, Box<dyn std::error::Error>>;

/// Output options shared between `check` and `check-msg`.
#[derive(Args, Clone, Debug)]
pub struct OutputOptions {
    /// Show findings at or above this severity.
    #[arg(long, value_name = "LEVEL")]
    pub min_severity: Option<Severity>,
    /// Output format.
    #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
    pub format: OutputFormat,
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

pub(crate) fn load_settings(args: &ConfigArgs) -> Result<Arc<Config>> {
    let root = resolve_path(&project_root());
    args.resolver(&root)?.for_folder(&root)
}
