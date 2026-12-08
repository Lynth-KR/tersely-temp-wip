// SPDX-License-Identifier: MIT
//! Implements the `tersely rules` subcommand and rule documentation formatting.

use std::io::{self, Write};
use std::path::Path;

use crate::cli::load_settings;
use crate::diagnostic::Severity;
use crate::rules::{all_rules, default_severity, rule_text};

/// Lists all rules with configured severity or prints full documentation for `rules`.
#[must_use]
pub fn cmd_rules(rules: &[String], config_path: Option<&Path>, isolated: bool) -> i32 {
    let settings = match load_settings(config_path, isolated) {
        Ok(cfg) => cfg,
        Err(err) => {
            eprintln!("error: {err}");
            return 2;
        }
    };
    let known = all_rules();
    let unknown: Vec<&str> = rules.iter().map(String::as_str).filter(|rule| !known.contains_key(*rule)).collect();
    if !unknown.is_empty() {
        eprintln!("error: {}: not a rule ID: see `tersely rules`", unknown.join(", "));
        return 2;
    }
    if !rules.is_empty() {
        let texts: Vec<String> = rules
            .iter()
            .map(|rule| {
                let default = default_severity(rule).unwrap_or(Severity::Error);
                let shown = settings.severity.get(rule).copied().unwrap_or(default);
                rule_text(rule, shown, default)
            })
            .collect();
        let out = texts.join("\n");
        if let Err(err) = io::stdout().write_all(out.as_bytes()) {
            eprintln!("error: failed to write standard output: {err}");
            return 2;
        }
        return 0;
    }
    for (rule, description) in &known {
        let default = default_severity(rule).unwrap_or(Severity::Error);
        let shown = settings.severity.get(rule).copied().unwrap_or(default);
        let note = if shown == default { String::new() } else { format!(" (default {})", default.as_str()) };
        println!("{rule}: {}{note}: {description}", shown.as_str());
    }
    0
}
