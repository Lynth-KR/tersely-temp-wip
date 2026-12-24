// SPDX-License-Identifier: MIT
//! This module implements the hidden subcommand `tersely debug`, which tests of the readers use.
//! Its output can change in any release.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::check::discovery::targets;
use crate::frontend::cli::{CommandResult, ConfigArgs, ExitStatus, check::emit_warnings};
use crate::infra::git::git_root;
use crate::infra::paths::{relative_posix_path, resolve_path};
use crate::outcome::error::{Error, Result};
use crate::project::{Head, Project, project_root};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JudgeMode {
    Rows,
    Timing,
}

struct DebugTargets {
    root: PathBuf,
    resolved_current_dir: PathBuf,
    project: Project,
    keys: Vec<String>,
}

fn discover_targets(paths: &[String], config_args: &ConfigArgs, current_dir: &Path) -> Result<DebugTargets> {
    let root = resolve_path(&project_root(current_dir));
    let resolved_current_dir = resolve_path(current_dir);
    let mut project = config_args.project(&root)?;
    let is_in_git = git_root(current_dir).is_some();
    let discovery = targets(&root, current_dir, is_in_git, paths, &mut project)?;
    // Target discovery triggers lazy loading of `.vscode/settings.json`, so this call emits warnings once here.
    emit_warnings(&mut project);
    Ok(DebugTargets { root, resolved_current_dir, project, keys: discovery.paths })
}

/// Prints the units that the rules read in the files under `paths`.
/// A line with the file precedes the units of each file.
pub fn print_prose(paths: &[String], config_args: &ConfigArgs, current_dir: &Path) -> CommandResult {
    let DebugTargets { root, resolved_current_dir, mut project, keys } =
        discover_targets(paths, config_args, current_dir)?;
    let stdout = io::stdout();
    let mut writer = io::BufWriter::new(stdout.lock());
    for key in &keys {
        let Ok(data) = fs::read(root.join(key)) else {
            continue;
        };
        if data.contains(&0) {
            continue;
        }
        let text = String::from_utf8_lossy(&data);
        let file = project.file(key, Head::Text(&text))?;
        let display_path = relative_posix_path(&root.join(key), &resolved_current_dir);
        let parse_settings = file.config.parse_settings();
        writeln!(writer, "== {display_path}").map_err(|err| Error::io("failed to write standard output", err))?;
        for line in
            file.kind.map(|kind| crate::parse::debug_prose(key, kind, &text, &parse_settings)).unwrap_or_default()
        {
            writeln!(writer, "{line}").map_err(|err| Error::io("failed to write standard output", err))?;
        }
    }
    writer.flush().map_err(|err| Error::io("failed to write standard output", err))?;
    Ok(ExitStatus::Clean)
}

/// Prints a line for each block that the parse layer reads in the files under `paths`.
pub fn print_blocks(paths: &[String], config_args: &ConfigArgs, current_dir: &Path) -> CommandResult {
    let DebugTargets { root, resolved_current_dir, mut project, keys } =
        discover_targets(paths, config_args, current_dir)?;
    let stdout = io::stdout();
    let mut writer = io::BufWriter::new(stdout.lock());
    for key in &keys {
        let Ok(data) = fs::read(root.join(key)) else {
            continue;
        };
        if data.contains(&0) {
            continue;
        }
        let text = String::from_utf8_lossy(&data);
        let file = project.file(key, Head::Text(&text))?;
        let display_path = relative_posix_path(&root.join(key), &resolved_current_dir);
        let parse_settings = file.config.parse_settings();
        for line in
            file.kind.map(|kind| crate::parse::debug_blocks(key, kind, &text, &parse_settings)).unwrap_or_default()
        {
            writeln!(writer, "{display_path}:{line}")
                .map_err(|err| Error::io("failed to write standard output", err))?;
        }
    }
    writer.flush().map_err(|err| Error::io("failed to write standard output", err))?;
    Ok(ExitStatus::Clean)
}

/// This struct is a line of the output of `tersely debug judge`: a row of a plain comment and its judgment.
#[derive(Serialize)]
struct JudgeLine<'a> {
    path: &'a str,
    #[serde(flatten)]
    row: &'a crate::parse::JudgedLine,
}

struct CommentTimingInput {
    rows: Vec<Option<String>>,
    is_doc_comment: bool,
}

/// Prints one JSON object for each row of each plain comment of the files under `paths`.
/// The object contains what the judgment of the shape decided for the row.
/// With `JudgeMode::Timing`, this function instead prints how many rows reached the judgment.
/// It also prints the time required for each of those rows.
pub fn print_judgments(
    paths: &[String],
    config_args: &ConfigArgs,
    mode: JudgeMode,
    current_dir: &Path,
) -> CommandResult {
    let DebugTargets { root, resolved_current_dir, mut project, keys } =
        discover_targets(paths, config_args, current_dir)?;
    let stdout = io::stdout();
    let mut writer = io::BufWriter::new(stdout.lock());
    let mut write_line =
        |text: &str| writeln!(writer, "{text}").map_err(|err| Error::io("failed to write standard output", err));
    let mut timing_inputs: Vec<CommentTimingInput> = Vec::new();
    for key in &keys {
        let Ok(data) = fs::read(root.join(key)) else {
            continue;
        };
        if data.contains(&0) {
            continue;
        }
        let text = String::from_utf8_lossy(&data);
        let file = project.file(key, Head::Text(&text))?;
        let display_path = relative_posix_path(&root.join(key), &resolved_current_dir);
        let rows = file
            .kind
            .map(|kind| crate::parse::debug_judge(key, kind, &text, &file.config.parse_settings()))
            .unwrap_or_default();
        if mode == JudgeMode::Timing {
            // The rows of one comment form one input of the judgment, as the reader of plain comments produces them.
            let mut current_input = None;
            for row in rows {
                if current_input != Some(row.input) {
                    current_input = Some(row.input);
                    timing_inputs.push(CommentTimingInput { rows: Vec::new(), is_doc_comment: row.doc });
                }
                if let Some(input) = timing_inputs.last_mut() {
                    input.rows.push(row.reached.then_some(row.text));
                }
            }
            continue;
        }
        for row in &rows {
            let json = serde_json::to_string(&JudgeLine { path: &display_path, row })
                .map_err(|err| Error::io("failed to write standard output", io::Error::other(err)))?;
            write_line(&json)?;
        }
    }
    if mode == JudgeMode::Timing {
        let runs: Vec<crate::parse::ShapeRun<'_>> = timing_inputs
            .iter()
            .map(|input| crate::parse::ShapeRun {
                texts: input.rows.iter().map(Option::as_deref).collect(),
                is_doc_comment: input.is_doc_comment,
            })
            .collect();
        let timing = crate::parse::time_shapes(&runs);
        let nanos_per_row = timing.elapsed.as_nanos() / u128::try_from(timing.row_count.max(1)).unwrap_or(1);
        write_line(&format!("{} rows, {nanos_per_row} ns for each row", timing.row_count))?;
    }
    writer.flush().map_err(|err| Error::io("failed to write standard output", err))?;
    Ok(ExitStatus::Clean)
}
