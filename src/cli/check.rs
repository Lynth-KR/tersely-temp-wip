// SPDX-License-Identifier: MIT
//! Command-line handler that drives the `check` subcommand.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use clap::Args;
use serde::Serialize;

use crate::baseline::{self, SyncOptions};
use crate::changes;
use crate::cli::{OutputOptions, output::write_rendered};
use crate::config::{Config, Resolver, load_config_file, project_root};
use crate::diagnostic::{Finding, Severity, source_order};
use crate::discovery::{SkipReason, is_checkable_file, key_of, shown_path, targets};
use crate::engine::run;
use crate::error::{Error, Result};
use crate::fix;
use crate::git::{git_root, has_head, toplevel as git_toplevel};
use crate::paths::{relative_posix, resolve_path};
use crate::rules::is_suppressible;
use crate::structure;

const STDIN: &str = "-";

/// Command-line options for `tersely check`.
#[derive(Args, Clone, Debug)]
#[expect(clippy::struct_excessive_bools, reason = "CLI flag struct maps directly to command-line switches")]
pub struct CheckArgs {
    /// Files or folders to check, or - for standard input.
    #[arg(value_name = "PATHS")]
    pub paths: Vec<String>,
    /// Skip files matching GLOB.
    #[arg(long, value_name = "GLOB")]
    pub exclude: Vec<String>,
    /// With path -, check standard input as PATH.
    #[arg(long, value_name = "PATH")]
    pub stdin_filename: Option<String>,
    /// Check only these comma-separated rules in place of configured `select`.
    #[arg(long, value_name = "RULES")]
    pub select: Vec<String>,
    /// Skip these comma-separated rules beside configured `ignore`.
    #[arg(long, value_name = "RULES")]
    pub ignore: Vec<String>,
    /// Suppress notes for skipped named files and empty file lists.
    #[arg(long)]
    pub no_warn_ignored: bool,
    /// Ignore Tersely directives and report no directive findings.
    #[arg(long)]
    pub ignore_directives: bool,
    /// Fix the findings that a safe fix covers, such as line breaks.
    #[arg(long)]
    pub fix: bool,
    /// With `--fix` or `--fix-dry-run`, also apply edits that change words, such as `[terms]`.
    #[arg(long)]
    pub unsafe_fixes: bool,
    /// Show the changes of the fixes as a diff without changing files.
    #[arg(long)]
    pub fix_dry_run: bool,
    /// Record every error of checked files in the suppressions file.
    #[arg(long)]
    pub suppress_all: bool,
    /// Record errors of these comma-separated rules in the suppressions file.
    #[arg(long, value_name = "RULES")]
    pub suppress_rule: Vec<String>,
    /// Lower each count of the suppressions file to remaining errors.
    #[arg(long)]
    pub prune_suppressions: bool,
    /// Path to the suppressions file.
    #[arg(long, value_name = "PATH")]
    pub suppressions_location: Option<PathBuf>,
    /// Do not stop when the suppressions file records more errors than remain.
    #[arg(long)]
    pub pass_on_unpruned_suppressions: bool,
    /// Check that the working tree differs from `HEAD` only in comments.
    #[arg(long)]
    pub comments_only: bool,
    /// Check that Markdown in the working tree differs from `HEAD` only in prose.
    #[arg(long)]
    pub same_structure: bool,
    /// Print resolved settings as JSON and exit.
    #[arg(long)]
    pub show_settings: bool,
    /// Print checked file paths and exit.
    #[arg(long)]
    pub show_files: bool,
    /// Show findings at or above this severity.
    #[arg(long, value_name = "LEVEL", value_parser = ["suggestion", "warning", "error"])]
    pub min_severity: Option<String>,
    /// Output format.
    #[arg(long, default_value = "text", value_parser = ["text", "grouped", "json", "github", "sarif"])]
    pub format: String,
    /// Print per-rule finding counts.
    #[arg(long)]
    pub statistics: bool,
    /// Write output to PATH instead of standard output.
    #[arg(long, value_name = "PATH")]
    pub output_file: Option<PathBuf>,
    /// Exit 1 when warnings exceed N.
    #[arg(long, value_name = "N")]
    pub max_warnings: Option<usize>,
    /// Exit 0 even when findings remain.
    #[arg(long)]
    pub exit_zero: bool,
    /// Read settings from PATH instead of discovering configuration.
    #[arg(long, value_name = "PATH")]
    pub config: Option<PathBuf>,
    /// Ignore configuration files and use defaults.
    #[arg(long)]
    pub isolated: bool,
}

#[derive(Serialize)]
struct ShownSettings<'a> {
    file: Option<String>,
    #[serde(flatten)]
    config: &'a Config,
}

impl CheckArgs {
    fn into_output_options(self) -> OutputOptions {
        OutputOptions {
            min_severity: self.min_severity,
            format: self.format,
            statistics: self.statistics,
            output_file: self.output_file,
            max_warnings: self.max_warnings,
            exit_zero: self.exit_zero,
        }
    }
}

fn rule_list(values: &[String], option: &str) -> Result<Vec<String>> {
    let mut rules = Vec::new();
    for value in values {
        for part in value.split(',') {
            let trimmed = part.trim();
            if !trimmed.is_empty() {
                if !is_suppressible(trimmed) {
                    return Err(Error::usage(format!(
                        "{option} names \"{trimmed}\", which is not a rule ID: see `tersely rules`"
                    )));
                }
                rules.push(trimmed.to_string());
            }
        }
    }
    Ok(rules)
}

fn with_arguments(mut config: Config, args: &CheckArgs) -> Result<Config> {
    let selected = rule_list(&args.select, "--select")?;
    let ignored = rule_list(&args.ignore, "--ignore")?;
    config.exclude.extend(args.exclude.iter().cloned());
    if !selected.is_empty() {
        config.select = selected;
    }
    config.ignore.extend(ignored);
    config.use_directives = !args.ignore_directives;
    Ok(config)
}

fn map_shown_paths(root: &Path, cwd: &Path, found: &mut [(String, Finding)]) {
    let cwd_resolved = resolve_path(cwd);
    let mut cache: HashMap<String, String> = HashMap::new();
    for (path, _) in found.iter_mut() {
        if let Some(cached) = cache.get(path.as_str()) {
            path.clone_from(cached);
        } else {
            let shown = relative_posix(&root.join(path.as_str()), &cwd_resolved);
            cache.insert(path.clone(), shown.clone());
            *path = shown;
        }
    }
}

/// Renders and writes findings according to `output` and returns exit status `0` or `1`.
pub(crate) fn report_findings(found: &[(String, Finding)], output: &OutputOptions, config: &Config) -> Result<i32> {
    report_findings_to(found, output, config, false)
}

fn report_findings_to(
    found: &[(String, Finding)],
    output: &OutputOptions,
    config: &Config,
    use_stderr: bool,
) -> Result<i32> {
    let floor = output.min_severity.as_deref().and_then(Severity::parse).unwrap_or(config.min_severity).rank();
    let mut shown: Vec<&(String, Finding)> = found.iter().filter(|(_, f)| f.severity.rank() >= floor).collect();
    shown.sort_by(|a, b| source_order(a, b));

    if let Some(ref out_path) = output.output_file {
        let file = fs::File::create(out_path).map_err(|err| Error::path_io(out_path, err))?;
        let mut writer = io::BufWriter::new(file);
        write_rendered(&mut writer, &shown, &output.format, output.statistics)
            .map_err(|err| Error::path_io(out_path, err))?;
        writer.flush().map_err(|err| Error::path_io(out_path, err))?;
    } else if use_stderr {
        let stderr = io::stderr();
        let mut writer = io::BufWriter::new(stderr.lock());
        write_rendered(&mut writer, &shown, &output.format, output.statistics)
            .map_err(|err| Error::io("failed to write standard error", err))?;
        writer.flush().map_err(|err| Error::io("failed to write standard error", err))?;
    } else {
        let stdout = io::stdout();
        let mut writer = io::BufWriter::new(stdout.lock());
        write_rendered(&mut writer, &shown, &output.format, output.statistics)
            .map_err(|err| Error::io("failed to write standard output", err))?;
        writer.flush().map_err(|err| Error::io("failed to write standard output", err))?;
    }

    let warnings = found.iter().filter(|(_, f)| f.severity == Severity::Warning).count();
    let failed = found.iter().any(|(_, f)| f.severity == Severity::Error)
        || output.max_warnings.is_some_and(|max| warnings > max);
    Ok(i32::from(failed && !output.exit_zero))
}

fn suppress_findings(
    root: &Path,
    args: &CheckArgs,
    found: Vec<(String, Finding)>,
    checked: &HashSet<String>,
    resolver: &mut Resolver,
) -> Result<baseline::SyncOutcome> {
    let location = match &args.suppressions_location {
        Some(path) => path.clone(),
        None => root.join(baseline::DEFAULT_FILE),
    };
    let rules: HashSet<String> = rule_list(&args.suppress_rule, "--suppress-rule")?.into_iter().collect();
    let opts = SyncOptions {
        location: &location,
        suppress_all: args.suppress_all,
        suppress_rules: &rules,
        prune: args.prune_suppressions,
    };
    let outcome = baseline::sync(found, checked, &opts, |key| {
        let Ok(settings) = resolver.for_path(key) else {
            return true;
        };
        !is_checkable_file(root, key, &settings)
    })?;
    if let Some(count) = outcome.recorded_files {
        let name = location.file_name().and_then(|s| s.to_str()).unwrap_or("");
        eprintln!("note: {name} records the errors of {count} files");
    }
    Ok(outcome)
}

fn head_comparison<F>(args: &CheckArgs, option: &str, find: F) -> i32
where
    F: FnOnce(&Path, &[String]) -> Result<Vec<(String, usize, String)>>,
{
    let writing = [
        ("--fix", args.fix),
        ("--fix-dry-run", args.fix_dry_run),
        ("--unsafe-fixes", args.unsafe_fixes),
        ("--suppress-all", args.suppress_all),
        ("--suppress-rule", !args.suppress_rule.is_empty()),
        ("--prune-suppressions", args.prune_suppressions),
        ("--show-settings", args.show_settings),
        ("--show-files", args.show_files),
        ("--comments-only", args.comments_only && option != "--comments-only"),
        ("--same-structure", args.same_structure && option != "--same-structure"),
    ];
    let mut clashes: Vec<&str> = writing.iter().filter_map(|&(name, set)| set.then_some(name)).collect();
    if args.paths.iter().any(|p| p.as_str() == STDIN) {
        clashes.push(STDIN);
    }
    if !clashes.is_empty() {
        eprintln!("error: {option} does not go with {}", clashes.join(", "));
        return 2;
    }

    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let start = args.paths.first().map_or_else(|| cwd.clone(), |p| cwd.join(p));
    let folder = if start.is_dir() {
        start
    } else {
        start.parent().filter(|p| !p.as_os_str().is_empty()).map_or_else(|| cwd.clone(), Path::to_path_buf)
    };
    let Ok(raw_top) = git_toplevel(&folder) else {
        eprintln!("error: {} is not in a git repository", folder.display());
        return 2;
    };
    let root = PathBuf::from(&raw_top);
    if !has_head(&root) {
        eprintln!("error: {raw_top} has no commit to compare with");
        return 2;
    }
    let root_resolved = resolve_path(&root);
    let rel_paths: Vec<String> =
        args.paths.iter().map(|p| key_of(&root_resolved, &resolve_path(&cwd.join(p)))).filter(|k| k != ".").collect();

    let found = match find(&root, &rel_paths) {
        Ok(items) => items,
        Err(err) => {
            eprintln!("error: {err}");
            return 2;
        }
    };
    for (path, line, message) in &found {
        println!("{path}:{line}: {message}");
    }
    i32::from(!found.is_empty())
}

fn build_resolver(root: &Path, args: &CheckArgs) -> Result<(Resolver, Config)> {
    with_arguments(Config::default(), args)?;
    let fixed = if args.isolated {
        Some(Config::default())
    } else if let Some(ref cfg_path) = args.config {
        Some(load_config_file(cfg_path, Some(root), 0)?)
    } else {
        None
    };
    let adjust_args = args.clone();
    let mut resolver = Resolver::new(root.to_path_buf(), fixed, Box::new(move |cfg| with_arguments(cfg, &adjust_args)));
    let config = resolver.for_folder(root)?;
    Ok((resolver, config))
}

fn print_settings(root: &Path, cwd: &Path, args: &CheckArgs, resolver: &mut Resolver, config: &Config) -> i32 {
    let given: Vec<&String> = args.paths.iter().filter(|p| p.as_str() != STDIN).collect();
    let key = given.first().map(|p| key_of(root, &resolve_path(&cwd.join(p))));
    let shown = match &key {
        Some(k) => resolver.for_path(k),
        None => Ok(config.clone()),
    };
    let shown = match shown {
        Ok(cfg) => cfg,
        Err(err) => {
            eprintln!("error: {err}");
            return 2;
        }
    };
    let file = if let Some(ref p) = args.config {
        Some(p.to_string_lossy().into_owned())
    } else if args.isolated {
        None
    } else {
        let src = match &key {
            Some(k) => resolver.source(k),
            None => resolver.folder_source(root),
        };
        src.map(|p| p.to_string_lossy().into_owned())
    };
    let payload = ShownSettings { file, config: &shown };
    let json = match serde_json::to_string_pretty(&payload) {
        Ok(text) => text,
        Err(err) => {
            eprintln!("error: failed to format settings as JSON: {err}");
            return 2;
        }
    };
    println!("{json}");
    0
}

type CollectedInputs = (Vec<String>, BTreeMap<String, String>, bool);

fn collect_inputs(
    root: &Path,
    cwd: &Path,
    in_git: bool,
    args: &CheckArgs,
    resolver: &mut Resolver,
) -> Result<CollectedInputs> {
    let given: Vec<String> = args.paths.iter().filter(|p| p.as_str() != STDIN).cloned().collect();
    let has_stdin = args.paths.iter().any(|p| p.as_str() == STDIN);
    if args.stdin_filename.is_some() && !has_stdin {
        return Err(Error::usage("--stdin-filename needs the path -"));
    }
    let mut texts = BTreeMap::new();
    if has_stdin {
        let Some(ref stdin_name) = args.stdin_filename else {
            return Err(Error::usage("reading standard input needs --stdin-filename"));
        };
        let mut buf = Vec::new();
        io::stdin().read_to_end(&mut buf).map_err(|err| Error::io("failed to read standard input", err))?;
        let key = key_of(root, &resolve_path(&cwd.join(stdin_name)));
        texts.insert(key, String::from_utf8_lossy(&buf).into_owned());
    }

    let mut paths = if !texts.is_empty() && given.is_empty() {
        Vec::new()
    } else {
        let discovery = targets(root, in_git, &given, &mut |k| resolver.for_path(k))?;
        if !args.no_warn_ignored {
            for item in &discovery.skipped {
                match item.reason {
                    SkipReason::Excluded => {
                        eprintln!("note: the configuration excludes {}, so it is not checked", item.raw);
                    }
                    SkipReason::Unsupported => {
                        eprintln!(
                            "note: Tersely does not read {}: it is not Markdown and has no comments that Tersely knows",
                            item.raw
                        );
                    }
                }
            }
        }
        discovery.paths
    };
    for key in texts.keys() {
        if !paths.contains(key) {
            paths.push(key.clone());
        }
    }
    Ok((paths, texts, has_stdin))
}

fn print_files(root: &Path, cwd: &Path, mut paths: Vec<String>) -> i32 {
    paths.sort();
    let cwd_resolved = resolve_path(cwd);
    let stdout = io::stdout();
    let mut writer = io::BufWriter::new(stdout.lock());
    for key in paths {
        let shown = relative_posix(&root.join(&key), &cwd_resolved);
        if let Err(err) = writeln!(writer, "{shown}") {
            eprintln!("error: failed to write standard output: {err}");
            return 2;
        }
    }
    if let Err(err) = writer.flush() {
        eprintln!("error: failed to write standard output: {err}");
        return 2;
    }
    0
}

fn emit_dry_run_diff(fixed_map: &BTreeMap<String, (String, String)>) -> i32 {
    let diff = fix::format_diff(fixed_map);
    if let Err(err) = io::stdout().write_all(diff.as_bytes()) {
        eprintln!("error: failed to write standard output: {err}");
        return 2;
    }
    i32::from(!diff.is_empty())
}

fn write_fixed_outputs(
    root: &Path,
    fixed_map: &BTreeMap<String, (String, String)>,
    texts: &BTreeMap<String, String>,
    fix_flag: bool,
    has_stdin: bool,
) -> Result<bool> {
    let mut use_stderr = false;
    for (path, (_, new_text)) in fixed_map {
        if texts.contains_key(path) {
            io::stdout()
                .write_all(new_text.as_bytes())
                .map_err(|err| Error::io("failed to write standard output", err))?;
            use_stderr = true;
        } else {
            fs::write(root.join(path), new_text.as_bytes()).map_err(|err| Error::io(path, err))?;
        }
    }
    if fix_flag {
        let count = fixed_map.len();
        let plural = if count == 1 { "" } else { "s" };
        eprintln!("note: --fix changed {count} file{plural}");
        if has_stdin
            && fixed_map.is_empty()
            && let Some(orig) = texts.values().next()
        {
            io::stdout().write_all(orig.as_bytes()).map_err(|err| Error::io("failed to write standard output", err))?;
            use_stderr = true;
        }
    }
    Ok(use_stderr)
}

fn report_final_findings(
    root: &Path,
    unpruned: Vec<(String, String, usize, usize)>,
    found: &[(String, Finding)],
    out_opts: &OutputOptions,
    config: &Config,
    pass_unpruned: bool,
    use_stderr: bool,
) -> i32 {
    if !unpruned.is_empty() && !pass_unpruned {
        for (key, rule, recorded, now) in unpruned {
            eprintln!(
                "error: {}: the suppressions file records {recorded} {rule}, and {now} remain",
                shown_path(root, &key)
            );
        }
        eprintln!("error: run `tersely check --prune-suppressions` to update the suppressions file");
        let _ = report_findings_to(found, out_opts, config, use_stderr);
        return 2;
    }

    match report_findings_to(found, out_opts, config, use_stderr) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {err}");
            2
        }
    }
}

/// Executes `tersely check` and returns the process exit status.
#[must_use]
pub fn run_cli(args: CheckArgs) -> i32 {
    if args.comments_only {
        return head_comparison(&args, "--comments-only", changes::code_changes);
    }
    if args.same_structure {
        return head_comparison(&args, "--same-structure", structure::structure_changes);
    }
    let git = git_root();
    let root = resolve_path(&project_root());
    let (mut resolver, config) = match build_resolver(&root, &args) {
        Ok(pair) => pair,
        Err(err) => {
            eprintln!("error: {err}");
            return 2;
        }
    };

    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    if args.show_settings {
        return print_settings(&root, &cwd, &args, &mut resolver, &config);
    }

    let (paths, texts, has_stdin) = match collect_inputs(&root, &cwd, git.is_some(), &args, &mut resolver) {
        Ok(res) => res,
        Err(err) => {
            eprintln!("error: {err}");
            return 2;
        }
    };

    if args.show_files {
        return print_files(&root, &cwd, paths);
    }

    let fixing = args.fix || args.fix_dry_run;
    if args.unsafe_fixes && !fixing {
        eprintln!("error: --unsafe-fixes needs --fix or --fix-dry-run");
        return 2;
    }
    if paths.is_empty() && !args.no_warn_ignored {
        eprintln!("note: no file to check");
    }

    let (raw_found, fixed_map) = if fixing {
        match fix::fix_all(&root, &paths, &mut resolver, &texts, args.unsafe_fixes) {
            Ok(outcome) => (outcome.findings, outcome.changed),
            Err(err) => {
                eprintln!("error: {err}");
                return 2;
            }
        }
    } else {
        match run(&root, &paths, &mut resolver, &texts) {
            Ok(items) => (items, BTreeMap::new()),
            Err(err) => {
                eprintln!("error: {err}");
                return 2;
            }
        }
    };

    let checked_set: HashSet<String> = paths.iter().cloned().collect();
    let suppressed = match suppress_findings(&root, &args, raw_found, &checked_set, &mut resolver) {
        Ok(res) => res,
        Err(err) => {
            eprintln!("error: {err}");
            return 2;
        }
    };
    let mut raw_found = suppressed.findings;
    let unpruned = suppressed.unpruned;

    if args.fix_dry_run {
        return emit_dry_run_diff(&fixed_map);
    }

    let use_stderr = match write_fixed_outputs(&root, &fixed_map, &texts, args.fix, has_stdin) {
        Ok(flag) => flag,
        Err(err) => {
            eprintln!("error: {err}");
            return 2;
        }
    };

    map_shown_paths(&root, &cwd, &mut raw_found);
    let pass_unpruned = args.pass_on_unpruned_suppressions;
    let out_opts = args.into_output_options();
    report_final_findings(&root, unpruned, &raw_found, &out_opts, &config, pass_unpruned, use_stderr)
}
