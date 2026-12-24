// SPDX-License-Identifier: MIT
//! This module implements the `tersely rules` subcommand.
//! The subcommand lists the rules or prints the documentation of some rules.

use std::fmt::Write as _;
use std::io::{self, Write};
use std::path::Path;

use crate::frontend::cli::{CommandResult, ConfigArgs, ExitStatus, load_config};
use crate::outcome::diagnostic::Severity;
use crate::outcome::error::Error;
use crate::rules::{all_rules, default_severity, rule_page};
use crate::settings::config::{CliOverrides, Config};

struct RuleSeverity {
    default: Severity,
    configured: Severity,
}

/// Lists all rules with configured severity or prints full documentation for `rules`.
#[expect(clippy::let_underscore_must_use, reason = "a write to a String cannot fail")]
pub fn run(rules: &[String], config_args: &ConfigArgs, current_dir: &Path) -> CommandResult {
    let config = load_config(config_args, CliOverrides::default(), current_dir)?;
    let known_rules = all_rules();
    let unknown_rules: Vec<&str> =
        rules.iter().map(String::as_str).filter(|rule| !known_rules.contains_key(*rule)).collect();
    if !unknown_rules.is_empty() {
        return Err(Error::usage(format!("{}: not a rule ID: see `tersely rules`", unknown_rules.join(", "))));
    }
    let report = if rules.is_empty() {
        let mut listing = String::new();
        for (rule, description) in &known_rules {
            let severity = severity_of(rule, &config);
            let note = if severity.configured == severity.default {
                String::new()
            } else {
                format!(" (default {})", severity.default.as_str())
            };
            let _ = writeln!(listing, "{rule}: {}{note}: {description}", severity.configured.as_str());
        }
        listing
    } else {
        let pages: Vec<String> =
            rules.iter().map(|rule| rule_page(rule, severity_of(rule, &config).configured)).collect();
        pages.join("\n")
    };
    io::stdout().write_all(report.as_bytes()).map_err(|err| Error::io("failed to write standard output", err))?;
    Ok(ExitStatus::Clean)
}

fn severity_of(rule: &str, config: &Config) -> RuleSeverity {
    let default = default_severity(rule).unwrap_or(Severity::Error);
    let configured = config.severity.get(rule).copied().unwrap_or(default);
    RuleSeverity { default, configured }
}
