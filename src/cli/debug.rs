// SPDX-License-Identifier: MIT
//! This module implements the hidden subcommand `tersely debug`, which tests of the readers and the rules use.
//! Its output can change in any release.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;

use serde::Serialize;

use crate::cli::{CommandResult, ConfigArgs, ExitStatus};
use crate::comments::classify::read_rows;
use crate::comments::doc_formats::Role;
use crate::comments::extract::{comments_of, readable};
use crate::config::project_root;
use crate::discovery::targets;
use crate::document::widen;
use crate::engine::classify_source;
use crate::error::Error;
use crate::git::git_root;
use crate::paths::{relative_posix, resolve_path};
use crate::prose::rules::DEFINITIONS;
use crate::text::char_column;

/// This struct is a line of the output of `tersely debug roles`: a row of a comment block.
#[derive(Serialize)]
struct RoleRow<'a> {
    path: &'a str,
    /// This is the 1-based line number.
    line: usize,
    /// This is the index of the comment block in the file.
    block: usize,
    /// This is the name of the reader, or `comment` for a comment that no doc format reads.
    format: &'static str,
    role: Option<&'static str>,
    /// This is the 1-based character column where the prose starts, or `null` for a row without prose.
    start: Option<usize>,
    source: &'a str,
    /// This is the text that the reader gives.
    text: &'a str,
    /// This is the text of the row in the Markdown that the reader gets, or `null` when the row is not in it.
    markdown: Option<&'a str>,
}

const fn role_name(role: Role) -> &'static str {
    match role {
        Role::Prose => "prose",
        Role::Markup => "markup",
        Role::Code => "code",
    }
}

/// Prints one JSON object for each row of each comment block of the files under `paths`.
pub fn cmd_debug_roles(paths: &[String], config: &ConfigArgs) -> CommandResult {
    let root = resolve_path(&project_root());
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let cwd_resolved = resolve_path(&cwd);
    let mut resolver = config.resolver(&root)?;
    let in_git = git_root(std::path::Path::new(".")).is_some();
    let found = targets(&root, in_git, paths, &mut |key| resolver.for_path(key))?;

    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    for key in &found.paths {
        let settings = resolver.for_path(key)?;
        let kind = settings.kind(key);
        if !readable(&kind) {
            continue;
        }
        let Ok(data) = fs::read(root.join(key)) else {
            continue;
        };
        if data.contains(&0) {
            continue;
        }
        let text = String::from_utf8_lossy(&data);
        let Some(comments) = comments_of(&kind, &text) else {
            continue;
        };
        let source = classify_source(&kind, &text, &settings, comments);
        let rows = read_rows(
            &source.lines,
            &source.comments,
            &source.directives,
            settings.tags(),
            source.language,
            settings.doc_style(),
        );
        let markdown: HashMap<usize, &str> = source
            .classified
            .segments
            .iter()
            .flat_map(|segment| segment.pieces.iter())
            .map(|piece| (piece.line, piece.text.as_str()))
            .collect();
        let shown = relative_posix(&root.join(key), &cwd_resolved);
        for read in &rows {
            let row = &read.row;
            let line = source.lines.get(row.number - 1).map_or("", String::as_str);
            let start = match row.role {
                Some(Role::Prose) if !row.blank() => {
                    let (_, places) = row.apply_start();
                    places.first().copied().flatten().map(|offset| char_column(line, widen(offset)))
                }
                _ => None,
            };
            let entry = RoleRow {
                path: &shown,
                line: row.number,
                block: read.block,
                format: read.format,
                role: row.role.map(role_name),
                start,
                source: line,
                text: &row.text,
                markdown: markdown.get(&row.number).copied(),
            };
            let json = serde_json::to_string(&entry)
                .map_err(|err| Error::config(format!("failed to format a row as JSON: {err}")))?;
            writeln!(out, "{json}").map_err(|err| Error::io("failed to write standard output", err))?;
        }
    }
    out.flush().map_err(|err| Error::io("failed to write standard output", err))?;
    Ok(ExitStatus::Clean)
}

/// This struct is a line of the output of `tersely debug rules`: a rule of prose.
#[derive(Serialize)]
struct RuleRow {
    name: &'static str,
    reports_as: &'static str,
    level: &'static str,
    positive: &'static [&'static str],
    negative: &'static [&'static str],
}

/// Prints one JSON object for each rule of prose, `PassiveGet` included, with its examples, in the order of the names.
pub fn cmd_debug_rules() -> CommandResult {
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    for definition in DEFINITIONS {
        let entry = RuleRow {
            name: definition.name,
            reports_as: definition.reports_as(),
            level: definition.level.as_str(),
            positive: definition.examples.positive,
            negative: definition.examples.negative,
        };
        let json = serde_json::to_string(&entry)
            .map_err(|err| Error::config(format!("failed to format a rule as JSON: {err}")))?;
        writeln!(out, "{json}").map_err(|err| Error::io("failed to write standard output", err))?;
    }
    out.flush().map_err(|err| Error::io("failed to write standard output", err))?;
    Ok(ExitStatus::Clean)
}
