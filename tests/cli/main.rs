// SPDX-License-Identifier: MIT
//! Runs end-to-end tests for the CLI, configuration, fixes, and prose invariants.

mod check;
mod common;
mod config_ignores;
mod debug_roles;
#[cfg(unix)]
mod discovery_links;
mod extract_directives;
mod fix;
mod formats_c_family;
mod formats_jvm;
mod formats_ruby_lua;
mod git_checks;
mod invariants;
mod prose_cli_packaging;
mod rules_prose;
mod spec_and_output;
mod subcommands;
mod suppressions;
