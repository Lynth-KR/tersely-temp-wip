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

use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::Args;

use crate::infra::paths::resolve_path;
use crate::outcome::diagnostic::Severity;
use crate::outcome::error::{Error, Result};
use crate::project::project_root;
use crate::settings::config::{CliOverrides, Config};
pub use crate::settings::config::{ConfigArgs, DiffArgs};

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

    pub(crate) fn from_findings(has_findings: bool) -> Self {
        if has_findings { Self::Findings } else { Self::Clean }
    }
}

pub type CommandResult = std::result::Result<ExitStatus, Error>;

/// This struct contains the output options that `check` and `check-msg` share.
#[derive(Args, Clone, Debug)]
pub struct OutputOptions {
    /// Show the findings of this severity and above.
    #[arg(long, value_name = "LEVEL", help_heading = "Output")]
    pub min_severity: Option<Severity>,
    /// Print the findings in this format.
    #[arg(long, value_enum, default_value_t = OutputFormat::Text, help_heading = "Output")]
    pub format: OutputFormat,
    /// Print the number of findings of each rule, in place of the findings.
    #[arg(long, help_heading = "Output")]
    pub statistics: bool,
    /// Write the findings to this file, in place of standard output.
    #[arg(long, value_name = "PATH", help_heading = "Output")]
    pub output_file: Option<PathBuf>,
    /// Exit 1 if more than this number of warnings remain.
    #[arg(long, value_name = "N", help_heading = "Output")]
    pub max_warnings: Option<usize>,
    /// Exit 0 whatever findings remain.
    #[arg(long, help_heading = "Output")]
    pub exit_zero: bool,
}

pub(crate) fn load_config(
    config_args: &ConfigArgs,
    overrides: CliOverrides,
    current_dir: &Path,
) -> Result<Arc<Config>> {
    let root = resolve_path(&project_root(current_dir));
    config_args.project(&root)?.with_overrides(overrides).load_for_folder(&root)
}
