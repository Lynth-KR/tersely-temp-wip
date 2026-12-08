// SPDX-License-Identifier: MIT
//! Implements the `tersely rules` subcommand and rule documentation formatting.

use std::fmt::Write as _;
use std::io::{self, Write};

use crate::cli::{CommandResult, ConfigArgs, ExitStatus, load_settings};
use crate::config::Config;
use crate::diagnostic::Severity;
use crate::error::{Error, Result};
use crate::rules::{all_rules, default_severity, rule_text};

/// Lists all rules with configured severity or prints full documentation for `rules`.
pub fn cmd_rules(rules: &[String], config: &ConfigArgs) -> CommandResult {
    list_rules(rules, config).map_err(Into::into)
}

fn list_rules(rules: &[String], config: &ConfigArgs) -> Result<ExitStatus> {
    let settings = load_settings(config)?;
    let known = all_rules();
    let unknown: Vec<&str> = rules.iter().map(String::as_str).filter(|rule| !known.contains_key(*rule)).collect();
    if !unknown.is_empty() {
        return Err(Error::usage(format!("{}: not a rule ID: see `tersely rules`", unknown.join(", "))));
    }
    let out = if rules.is_empty() {
        let mut out = String::new();
        for (rule, description) in &known {
            let (default, shown) = shown_severity(rule, &settings);
            let note = if shown == default { String::new() } else { format!(" (default {})", default.as_str()) };
            let _ = writeln!(out, "{rule}: {}{note}: {description}", shown.as_str());
        }
        out
    } else {
        let texts: Vec<String> = rules
            .iter()
            .map(|rule| {
                let (default, shown) = shown_severity(rule, &settings);
                rule_text(rule, shown, default)
            })
            .collect();
        texts.join("\n")
    };
    io::stdout().write_all(out.as_bytes()).map_err(|err| Error::io("failed to write standard output", err))?;
    Ok(ExitStatus::Clean)
}

/// Returns the default severity of `rule` and the severity that `settings` give it.
fn shown_severity(rule: &str, settings: &Config) -> (Severity, Severity) {
    let default = default_severity(rule).unwrap_or(Severity::Error);
    (default, settings.severity.get(rule).copied().unwrap_or(default))
}
