// SPDX-License-Identifier: MIT

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;

use crate::check::changes;
use crate::check::discovery::{SkipReason, display_path_of, is_checkable_file, key_of, targets};
use crate::check::engine::{self, Stdin};
use crate::check::structure;
use crate::fix::{self, FileChange, FixMode};
use crate::frontend::cli::{
    CommandResult, ConfigArgs, DiffArgs, ExitStatus, OutputOptions,
    output::{RenderMode, write_rendered},
};
use crate::infra::git::{git_root, has_head};
use crate::infra::paths::{relative_posix_path, resolve_path};
use crate::outcome::diagnostic::{ChangeFinding, PathFinding, Severity};
use crate::outcome::error::{Error, Result};
use crate::project::{Project, project_root};
use crate::rules::{Rule, Unreadable, is_rule_id, is_suppressible};
use crate::settings::baseline::{self, SyncOptions};
use crate::settings::config::{CliOverrides, Config};

const STDIN: &str = "-";

#[derive(clap::Args, Clone, Debug)]
#[expect(clippy::struct_excessive_bools, reason = "CLI flag struct maps directly to command-line switches")]
pub struct Args {
    /// Check these files and folders, or standard input for the path `-` with `--stdin-filename`.
    #[arg(value_name = "PATHS")]
    pub paths: Vec<String>,
    /// Skip the files that this glob matches, in addition to `exclude` of the configuration.
    #[arg(long, value_name = "GLOB", help_heading = "Files")]
    pub exclude: Vec<String>,
    /// With the path `-`, check standard input as this file.
    ///
    /// The name determines the language, the settings and the path in the output.
    #[arg(long, value_name = "PATH", help_heading = "Files")]
    pub stdin_filename: Option<String>,
    /// Print no note about a named file that the check skips, or about an empty list of files.
    #[arg(long, help_heading = "Files")]
    pub no_warn_ignored: bool,
    /// Print the files that the check reads, and check nothing.
    #[arg(long, help_heading = "Files")]
    pub show_files: bool,
    /// Check only these rules, which commas separate.
    ///
    /// The findings of `suppression` and `unreadable` still show.
    #[arg(long, value_name = "RULES", help_heading = "Rules")]
    pub select: Vec<String>,
    /// Disable every directive of Tersely, and report no finding about a directive.
    #[arg(long, help_heading = "Rules")]
    pub ignore_directives: bool,
    /// Apply the safe fixes, which change only blanks, and write the files.
    #[arg(long, help_heading = "Fixes")]
    pub fix: bool,
    /// With `--fix` or `--fix-dry-run`, also apply the unsafe fixes, which change words or delete an empty comment.
    #[arg(long, help_heading = "Fixes")]
    pub unsafe_fixes: bool,
    /// Print the changes of the fixes as a diff, and change no file.
    ///
    /// The exit status is 1 if there is a change.
    #[arg(long, help_heading = "Fixes")]
    pub fix_dry_run: bool,
    /// Record every error of the checked files in the suppressions file.
    #[arg(long, help_heading = "Suppressions file")]
    pub suppress_all: bool,
    /// Record only the errors of these rules, which commas separate.
    #[arg(long, value_name = "RULES", help_heading = "Suppressions file")]
    pub suppress_rule: Vec<String>,
    /// Lower each count of the suppressions file to the errors that remain.
    #[arg(long, help_heading = "Suppressions file")]
    pub prune_suppressions: bool,
    /// Use the suppressions file at this path, in place of `tersely-suppressions.json` at the root.
    #[arg(long, value_name = "PATH", help_heading = "Suppressions file")]
    pub suppressions_location: Option<PathBuf>,
    /// Do not exit 2 if the suppressions file records more errors than remain.
    #[arg(long, help_heading = "Suppressions file")]
    pub pass_on_unpruned_suppressions: bool,
    /// Check that the working tree differs from `HEAD` only in comments.
    ///
    /// It runs no rule, prints each place that differs in more than comments, and exits 1 if there is one.
    /// A docstring counts as a comment.
    /// A new file, a deleted file and a changed file whose comments Tersely does not read are such places.
    /// Without a path, it compares the whole repository.
    #[arg(long, help_heading = "Comparison with HEAD", conflicts_with_all = ["fix", "fix_dry_run", "unsafe_fixes", "suppress_all", "suppress_rule", "prune_suppressions", "show_settings", "show_files", "same_structure"])]
    pub comments_only: bool,
    /// Check that the Markdown files of the working tree differ from `HEAD` only in prose.
    ///
    /// It runs no rule, prints each place that differs in more than prose, and exits 1 if there is one.
    /// Blocks, code, the targets of links, HTML and hard line breaks are not prose.
    /// A new file and a deleted file are such places.
    /// Without a path, it compares the whole repository.
    #[arg(long, help_heading = "Comparison with HEAD", conflicts_with_all = ["fix", "fix_dry_run", "unsafe_fixes", "suppress_all", "suppress_rule", "prune_suppressions", "show_settings", "show_files", "comments_only"])]
    pub same_structure: bool,
    /// Print the settings as JSON, and check nothing.
    ///
    /// With the path of a file, it prints the settings of that file.
    #[arg(long, help_heading = "Settings")]
    pub show_settings: bool,
    #[command(flatten)]
    pub diff: DiffArgs,
    #[command(flatten)]
    pub settings: ConfigArgs,
    #[command(flatten)]
    pub output: OutputOptions,
}

#[derive(Serialize)]
struct ShownSettings<'a> {
    file: Option<String>,
    #[serde(flatten)]
    config: &'a Config,
}

/// This enum chooses whether a rule list option requires each named rule to be suppressible.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RuleListMode {
    Filter,
    Suppress,
}

/// Returns the rule IDs in `values`, the values of the option `option`.
/// Commas can separate rule IDs within each value.
/// Under `RuleListMode::Suppress`, each named rule must also have suppressible findings.
fn rule_list(values: &[String], option: &str, mode: RuleListMode) -> Result<Vec<String>> {
    let mut rules = Vec::new();
    for value in values {
        for part in value.split(',') {
            let trimmed = part.trim();
            if !trimmed.is_empty() {
                if !is_rule_id(trimmed) {
                    return Err(Error::usage(format!(
                        "{option} names \"{trimmed}\", which is not a rule ID: see `tersely rules`"
                    )));
                }
                if mode == RuleListMode::Suppress && !is_suppressible(trimmed) {
                    return Err(Error::usage(format!(
                        "{option} names \"{trimmed}\", whose findings cannot be suppressed"
                    )));
                }
                rules.push(trimmed.to_string());
            }
        }
    }
    Ok(rules)
}

fn overrides_of(args: &Args) -> Result<CliOverrides> {
    let selected_rules = rule_list(&args.select, "--select", RuleListMode::Filter)?;
    Ok(CliOverrides {
        min_severity: args.output.min_severity,
        exclude: args.exclude.clone(),
        select: selected_rules,
        use_directives: !args.ignore_directives,
        diff_algorithm: args.diff.diff_algorithm,
    })
}

fn replace_keys_with_display_paths(root: &Path, current_dir: &Path, findings: &mut [PathFinding]) {
    let resolved_current_dir = resolve_path(current_dir);
    // The findings of one file share one display path, which `relative_posix_path` computes once.
    let mut display_path_by_key: HashMap<Arc<str>, Arc<str>> = HashMap::new();
    for finding in findings.iter_mut() {
        if let Some(display_path) = display_path_by_key.get(&*finding.path) {
            finding.path = Arc::clone(display_path);
        } else {
            let display_path: Arc<str> =
                Arc::from(relative_posix_path(&root.join(&*finding.path), &resolved_current_dir));
            let key = std::mem::replace(&mut finding.path, Arc::clone(&display_path));
            display_path_by_key.insert(key, display_path);
        }
    }
}

/// Writes each warning recorded by `project` to standard error once with a `warning: ` prefix.
/// Because malformed `.vscode/settings.json` files are non-fatal, Tersely warns and omits only that source.
pub(crate) fn emit_warnings(project: &mut Project) {
    for warning in project.take_warnings() {
        eprintln!("warning: {warning}");
    }
}

/// This advice follows a note on the languages that `[doc-formats]` does not name.
const DOC_FORMATS_ADVICE: &str =
    "name the doc format of each such language in [doc-formats], or \"none\" where no doc tool reads its comments";

/// Returns `ids` in backticks, separated by commas.
fn quoted_names(ids: &BTreeSet<&str>) -> String {
    ids.iter().map(|id| format!("`{id}`")).collect::<Vec<_>>().join(", ")
}

/// Renders and writes `findings` according to `output` and returns whether any finding fails the check.
pub(crate) fn report_findings(findings: &[PathFinding], output: &OutputOptions, config: &Config) -> Result<ExitStatus> {
    report_findings_to(findings, output, config, Stream::Stdout)
}

/// This enum is the standard stream that receives the findings when there is no output file.
/// If standard output carries the fixed text of a file from standard input, standard error receives the findings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stream {
    Stdout,
    Stderr,
}

/// This enum specifies the destination of the rendered findings, and what an error of writing there says.
enum Sink<'a> {
    File(&'a Path),
    Stderr,
    Stdout,
}

impl Sink<'_> {
    fn failure(&self, err: io::Error) -> Error {
        match self {
            Self::File(path) => Error::path_io(path, err),
            Self::Stderr => Error::io("failed to write standard error", err),
            Self::Stdout => Error::io("failed to write standard output", err),
        }
    }
}

fn report_findings_to(
    findings: &[PathFinding],
    output: &OutputOptions,
    config: &Config,
    stream: Stream,
) -> Result<ExitStatus> {
    let mut visible_findings: Vec<&PathFinding> =
        findings.iter().filter(|item| item.finding.severity >= config.min_severity).collect();
    visible_findings.sort();

    let (sink, target): (Sink<'_>, Box<dyn Write>) = if let Some(output_path) = &output.output_file {
        let file = fs::File::create(output_path).map_err(|err| Error::path_io(output_path, err))?;
        (Sink::File(output_path), Box::new(file))
    } else {
        match stream {
            Stream::Stderr => (Sink::Stderr, Box::new(io::stderr().lock())),
            Stream::Stdout => (Sink::Stdout, Box::new(io::stdout().lock())),
        }
    };
    let mut writer = io::BufWriter::new(target);
    let render_mode = if output.statistics { RenderMode::Statistics } else { RenderMode::Findings };
    write_rendered(&mut writer, &visible_findings, output.format, render_mode).map_err(|err| sink.failure(err))?;
    writer.flush().map_err(|err| sink.failure(err))?;

    // `--min-severity` changes only the output, so a warning that it hides still counts against `--max-warnings`.
    let warning_count = findings.iter().filter(|item| item.finding.severity == Severity::Warning).count();
    let has_failure = findings.iter().any(|item| item.finding.severity == Severity::Error)
        || output.max_warnings.is_some_and(|max| warning_count > max);
    Ok(ExitStatus::from_findings(has_failure && !output.exit_zero))
}

fn suppress_findings(
    root: &Path,
    args: &Args,
    findings: Vec<PathFinding>,
    checked_paths: &[String],
    project: &mut Project,
    config: &Config,
) -> Result<baseline::SyncOutcome> {
    let location = match &args.suppressions_location {
        Some(path) => path.clone(),
        None => root.join(baseline::DEFAULT_FILE),
    };
    let rules: HashSet<String> =
        rule_list(&args.suppress_rule, "--suppress-rule", RuleListMode::Suppress)?.into_iter().collect();
    let options = SyncOptions {
        location: &location,
        suppress_all: args.suppress_all,
        suppress_rules: &rules,
        prune: args.prune_suppressions,
        runs_rule: &|rule| config.runs(rule),
    };
    let outcome = baseline::sync(findings, checked_paths, &options, |key| {
        !is_checkable_file(root, key, project).unwrap_or(false)
    })?;
    if let Some(count) = outcome.recorded_files {
        let name = location.file_name().and_then(|file_name| file_name.to_str()).unwrap_or("");
        eprintln!("note: {name} records the errors of {count} files");
    }
    Ok(outcome)
}

fn head_comparison<F>(args: &Args, current_dir: &Path, option: &str, find_changes: F) -> Result<ExitStatus>
where
    F: FnOnce(&Path, &[String], &mut Project) -> Result<Vec<ChangeFinding>>,
{
    if args.paths.iter().any(|path| path.as_str() == STDIN) {
        return Err(Error::usage(format!("{option} cannot be combined with {STDIN}")));
    }

    let start = args.paths.first().map_or_else(|| current_dir.to_path_buf(), |path| current_dir.join(path));
    let folder = if start.is_dir() {
        start
    } else {
        start
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map_or_else(|| current_dir.to_path_buf(), Path::to_path_buf)
    };
    let Some(root) = git_root(&folder) else {
        return Err(Error::git(format!("{} is not in a git repository", folder.display())));
    };
    if !has_head(&root) {
        return Err(Error::git(format!("{} has no commit to compare with", root.display())));
    }
    let resolved_root = resolve_path(&root);
    let keys: Vec<String> = args
        .paths
        .iter()
        .map(|path| key_of(&resolved_root, &resolve_path(&current_dir.join(path))))
        .filter(|key| key != ".")
        .collect();

    let overrides = CliOverrides { diff_algorithm: args.diff.diff_algorithm, ..CliOverrides::default() };
    let mut project = args.settings.project(&root)?.with_overrides(overrides);
    let changes = find_changes(&root, &keys, &mut project)?;
    // Structural head checks call `project.file`, which lazily records `.vscode/settings.json` warnings.
    emit_warnings(&mut project);
    for change in &changes {
        println!("{}:{}: {}", change.path, change.line, change.message);
    }
    Ok(ExitStatus::from_findings(!changes.is_empty()))
}

/// This struct pairs the loaded project cache with the configuration of its root folder.
struct LoadedProject {
    project: Project,
    config: Arc<Config>,
}

fn build_project(root: &Path, args: &Args) -> Result<LoadedProject> {
    let overrides = overrides_of(args)?;
    let mut project = args.settings.project(root)?.with_overrides(overrides);
    let config = project.load_for_folder(root)?;
    Ok(LoadedProject { project, config })
}

fn print_settings(
    root: &Path,
    current_dir: &Path,
    args: &Args,
    project: &mut Project,
    config: &Arc<Config>,
) -> Result<ExitStatus> {
    let given: Vec<&String> = args.paths.iter().filter(|path| path.as_str() != STDIN).collect();
    let key = given.first().map(|path| key_of(root, &resolve_path(&current_dir.join(path))));
    let shown_config = match &key {
        Some(path_key) => project.load_for_path(path_key)?,
        None => Arc::clone(config),
    };
    let file = if let Some(ref config_path) = args.settings.config {
        Some(config_path.to_string_lossy().into_owned())
    } else if args.settings.isolated {
        None
    } else {
        let config_source = match &key {
            Some(path_key) => project.source(path_key),
            None => project.folder_source(root),
        };
        config_source.map(|path| path.to_string_lossy().into_owned())
    };
    let payload = ShownSettings { file, config: &shown_config };
    let json = serde_json::to_string_pretty(&payload)
        .map_err(|err| Error::config(format!("failed to format settings as JSON: {err}")))?;
    println!("{json}");
    Ok(ExitStatus::Clean)
}

/// This struct contains the files to check and the text that standard input provided for one of them.
struct Inputs {
    paths: Vec<String>,
    stdin: Option<Stdin>,
}

fn collect_inputs(
    root: &Path,
    current_dir: &Path,
    is_in_git: bool,
    args: &Args,
    project: &mut Project,
) -> Result<Inputs> {
    let given: Vec<String> = args.paths.iter().filter(|path| path.as_str() != STDIN).cloned().collect();
    let has_stdin = args.paths.iter().any(|path| path.as_str() == STDIN);
    if args.stdin_filename.is_some() && !has_stdin {
        return Err(Error::usage("--stdin-filename needs the path -"));
    }
    let mut stdin = None;
    if has_stdin {
        let Some(ref stdin_name) = args.stdin_filename else {
            return Err(Error::usage("reading standard input needs --stdin-filename"));
        };
        let mut bytes = Vec::new();
        io::stdin().read_to_end(&mut bytes).map_err(|err| Error::io("failed to read standard input", err))?;
        let key = key_of(root, &resolve_path(&current_dir.join(stdin_name)));
        stdin = Some(Stdin { path: key, text: String::from_utf8_lossy(&bytes).into_owned() });
    }

    // `targets` reads an empty list of paths as `.`.
    // So this branch skips the discovery, and a check of standard input alone checks no other file.
    let mut paths = if stdin.is_some() && given.is_empty() {
        Vec::new()
    } else {
        let discovery = targets(root, current_dir, is_in_git, &given, project)?;
        if !args.no_warn_ignored {
            for item in &discovery.skipped {
                match item.reason {
                    SkipReason::Excluded => {
                        eprintln!("note: the configuration excludes {}, so it is not checked", item.given_path);
                    }
                    SkipReason::Unsupported => {
                        eprintln!(
                            "note: Tersely does not read {}: it is not Markdown and has no comments that Tersely knows",
                            item.given_path
                        );
                    }
                }
            }
        }
        discovery.paths
    };
    if let Some(input) = &stdin
        && !paths.contains(&input.path)
    {
        paths.push(input.path.clone());
    }
    Ok(Inputs { paths, stdin })
}

fn print_files(root: &Path, current_dir: &Path, mut paths: Vec<String>) -> Result<ExitStatus> {
    paths.sort();
    let resolved_current_dir = resolve_path(current_dir);
    let stdout = io::stdout();
    let mut writer = io::BufWriter::new(stdout.lock());
    for key in paths {
        let display_path = relative_posix_path(&root.join(&key), &resolved_current_dir);
        writeln!(writer, "{display_path}").map_err(|err| Error::io("failed to write standard output", err))?;
    }
    writer.flush().map_err(|err| Error::io("failed to write standard output", err))?;
    Ok(ExitStatus::Clean)
}

fn emit_dry_run_diff(change_by_path: &BTreeMap<String, FileChange>, project: &mut Project) -> Result<ExitStatus> {
    let mut algorithms = HashMap::new();
    for path in change_by_path.keys() {
        algorithms.insert(path.as_str(), project.load_for_path(path)?.diff_algorithm);
    }
    let diff = fix::format_diff(change_by_path, |path| algorithms[path]);
    io::stdout().write_all(diff.as_bytes()).map_err(|err| Error::io("failed to write standard output", err))?;
    Ok(ExitStatus::from_findings(!diff.is_empty()))
}

/// This enum chooses whether `write_fixed_outputs` writes fix summaries and echoes unchanged standard input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FixOutputMode {
    CheckOnly,
    ApplyFixes,
}

fn write_fixed_outputs(
    root: &Path,
    change_by_path: &BTreeMap<String, FileChange>,
    stdin: Option<&Stdin>,
    output_mode: FixOutputMode,
) -> Result<Stream> {
    let mut stream = Stream::Stdout;
    for (path, FileChange { new_text, .. }) in change_by_path {
        if stdin.is_some_and(|input| input.path == *path) {
            io::stdout()
                .write_all(new_text.as_bytes())
                .map_err(|err| Error::io("failed to write standard output", err))?;
            stream = Stream::Stderr;
        } else {
            fs::write(root.join(path), new_text.as_bytes()).map_err(|err| Error::io(path, err))?;
        }
    }
    if output_mode == FixOutputMode::ApplyFixes {
        let count = change_by_path.len();
        let plural = if count == 1 { "" } else { "s" };
        eprintln!("note: --fix changed {count} file{plural}");
        // With standard input, `--fix` writes the fixed text to standard output, also when no fix changes it.
        // An editor that pipes its buffer through the command uses the output as the new buffer.
        if change_by_path.is_empty()
            && let Some(input) = stdin
        {
            io::stdout()
                .write_all(input.text.as_bytes())
                .map_err(|err| Error::io("failed to write standard output", err))?;
            stream = Stream::Stderr;
        }
    }
    Ok(stream)
}

#[expect(clippy::let_underscore_must_use, reason = "a failure to write the findings keeps the status Failed")]
fn report_final_findings(
    unpruned: Vec<baseline::StaleEntry>,
    findings: &[PathFinding],
    output: &OutputOptions,
    config: &Config,
    passes_on_unpruned: bool,
    stream: Stream,
) -> Result<ExitStatus> {
    if !unpruned.is_empty() && !passes_on_unpruned {
        for stale in unpruned {
            eprintln!(
                "error: {}: the suppressions file records {} {}, and {} remain",
                stale.path, stale.recorded_count, stale.rule, stale.current_count
            );
        }
        eprintln!("error: run `tersely check --prune-suppressions` to update the suppressions file");
        // A failure to write the findings does not replace the status `Failed` with the error of the write.
        let _ = report_findings_to(findings, output, config, stream);
        return Ok(ExitStatus::Failed);
    }
    report_findings_to(findings, output, config, stream)
}

pub fn run(args: &Args, current_dir: &Path) -> CommandResult {
    if args.comments_only {
        return head_comparison(args, current_dir, "--comments-only", changes::code_changes);
    }
    if args.same_structure {
        return head_comparison(args, current_dir, "--same-structure", structure::structure_changes);
    }
    let repository_root = git_root(current_dir);
    let root = resolve_path(&project_root(current_dir));
    let LoadedProject { mut project, config } = build_project(&root, args)?;

    if args.show_settings {
        return print_settings(&root, current_dir, args, &mut project, &config);
    }

    let Inputs { paths, stdin } = collect_inputs(&root, current_dir, repository_root.is_some(), args, &mut project)?;
    // Discovery calls `project.file`, which lazily loads `.vscode/settings.json` and records any parse warnings.
    emit_warnings(&mut project);

    if args.show_files {
        return print_files(&root, current_dir, paths);
    }

    let is_fixing = args.fix || args.fix_dry_run;
    if args.unsafe_fixes && !is_fixing {
        return Err(Error::usage("--unsafe-fixes needs --fix or --fix-dry-run"));
    }
    if paths.is_empty() && !args.no_warn_ignored {
        eprintln!("note: no file to check");
    }

    let (findings_before_suppression, change_by_path, unparsed_paths) = if is_fixing {
        let outcome =
            fix::fix_all(&root, &paths, &mut project, stdin.as_ref(), FixMode::from_unsafe(args.unsafe_fixes))?;
        if !outcome.undeclared_languages.is_empty() {
            let names = quoted_names(&outcome.undeclared_languages);
            eprintln!("note: --fix changed no file with comments of {names}: {DOC_FORMATS_ADVICE}");
        }
        (outcome.findings, outcome.changes, outcome.unparsed_paths)
    } else {
        let outcome = engine::run(&root, &paths, &mut project, stdin.as_ref())?;
        if !outcome.undeclared_languages.is_empty() {
            let names = quoted_names(&outcome.undeclared_languages);
            eprintln!("note: the check read each comment of {names} as a plain comment: {DOC_FORMATS_ADVICE}");
        }
        (outcome.findings, BTreeMap::new(), outcome.unparsed_paths)
    };
    // The syntax can be newer than the grammar, so the author cannot always fix the file, and this is not a finding.
    for path in &unparsed_paths {
        let display_path = display_path_of(&root, current_dir, path);
        eprintln!("note: Tersely cannot parse the syntax of {display_path}, so it read no comment of the file");
    }
    // A check of only `-` skips the discovery, so this drains the warnings of `.vscode/settings.json` after the run.
    emit_warnings(&mut project);

    // The check counted no errors in a file that it cannot parse or read.
    // So the suppressions file must retain the records of such a file.
    let unreadable_paths: HashSet<Arc<str>> = findings_before_suppression
        .iter()
        .filter(|item| item.finding.rule_id == Unreadable.id())
        .map(|item| Arc::clone(&item.path))
        .collect();
    let checked_paths: Vec<String> = paths
        .into_iter()
        .filter(|path| !unparsed_paths.contains(path) && !unreadable_paths.contains(path.as_str()))
        .collect();
    let sync_outcome =
        suppress_findings(&root, args, findings_before_suppression, &checked_paths, &mut project, &config)?;
    let mut findings = sync_outcome.findings;
    let mut unpruned = sync_outcome.unpruned;

    if args.fix_dry_run {
        return emit_dry_run_diff(&change_by_path, &mut project);
    }

    let fix_output_mode = if args.fix { FixOutputMode::ApplyFixes } else { FixOutputMode::CheckOnly };
    let stream = write_fixed_outputs(&root, &change_by_path, stdin.as_ref(), fix_output_mode)?;

    replace_keys_with_display_paths(&root, current_dir, &mut findings);
    for stale in &mut unpruned {
        stale.path = display_path_of(&root, current_dir, &stale.path);
    }
    report_final_findings(unpruned, &findings, &args.output, &config, args.pass_on_unpruned_suppressions, stream)
}
