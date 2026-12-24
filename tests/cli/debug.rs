// SPDX-License-Identifier: MIT
//! This file tests the hidden subcommand `tersely debug`.

use crate::harness::{TestResult, run_cli};

#[test]
fn the_command_is_not_in_the_help() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    let run = run_cli(temp_dir.path(), &["--help"])?;
    assert!(!run.stdout.contains("debug"), "{}", run.stdout);
    Ok(())
}
