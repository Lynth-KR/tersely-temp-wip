// SPDX-License-Identifier: MIT
//! Command-line handlers and output rendering for the `tersely` binary.

pub mod check;
pub mod check_msg;
pub mod deletions;
pub mod init;
mod output;
pub mod rules;

use std::path::{Path, PathBuf};

use crate::config::{Config, Resolver, load_config_file, project_root};
use crate::error::Result;
use crate::paths::resolve_path;

/// Output options shared between `check` and `check-msg`.
#[derive(Clone, Debug)]
pub struct OutputOptions {
    pub min_severity: Option<String>,
    pub format: String,
    pub statistics: bool,
    pub output_file: Option<PathBuf>,
    pub max_warnings: Option<usize>,
    pub exit_zero: bool,
}

impl Default for OutputOptions {
    fn default() -> Self {
        Self {
            min_severity: None,
            format: "text".to_string(),
            statistics: false,
            output_file: None,
            max_warnings: None,
            exit_zero: false,
        }
    }
}

pub(crate) fn load_settings(config_path: Option<&Path>, isolated: bool) -> Result<Config> {
    if isolated {
        return Ok(Config::default());
    }
    if let Some(path) = config_path {
        return load_config_file(path, None, 0);
    }
    let root = resolve_path(&project_root());
    let mut resolver = Resolver::new(root.clone(), None, Box::new(Ok));
    resolver.for_folder(&root)
}
