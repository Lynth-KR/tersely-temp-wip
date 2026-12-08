// SPDX-License-Identifier: MIT

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::Args;
use serde::Serialize;

use crate::baseline::{self, SyncOptions};
use crate::changes;
use crate::cli::{CommandResult, ConfigArgs, DiffArgs, ExitStatus, OutputOptions, output::write_rendered};
use crate::config::{CliOverrides, Config, Resolver, project_root};
use crate::diagnostic::{PathFinding, Severity};
use crate::discovery::{SkipReason, is_checkable_file, key_of, shown_path, targets};
use crate::engine::{Stdin, run};
use crate::error::{Error, Result};
use crate::fix::{self, Changed};
use crate::git::{HeadChange, git_root, has_head};
use crate::paths::{relative_posix, resolve_path};
use crate::rules::is_suppressible;
use crate::structure;

const STDIN: &str = "-";

#[derive(Args, Clone, Debug)]
#[expect(clippy::struct_excessive_bools, reason = "CLI flag struct maps directly to command-line switches")]
pub struct CheckArgs {
    /// Check these files and folders, or standard input for the path -.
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
    /// Use the suppressions file at PATH.
    #[arg(long, value_name = "PATH")]
    pub suppressions_location: Option<PathBuf>,
    /// Do not stop when the suppressions file records more errors than remain.
    #[arg(long)]
    pub pass_on_unpruned_suppressions: bool,
    /// Check that the working tree differs from `HEAD` only in comments.
    #[arg(long, conflicts_with_all = ["fix", "fix_dry_run", "unsafe_fixes", "suppress_all", "suppress_rule", "prune_suppressions", "show_settings", "show_files", "same_structure"])]
    pub comments_only: bool,
    /// Check that Markdown in the working tree differs from `HEAD` only in prose.
    #[arg(long, conflicts_with_all = ["fix", "fix_dry_run", "unsafe_fixes", "suppress_all", "suppress_rule", "prune_suppressions", "show_settings", "show_files", "comments_only"])]
    pub same_structure: bool,
    /// Print resolved settings as JSON and exit.
    #[arg(long)]
    pub show_settings: bool,
    /// Print checked file paths and exit.
    #[arg(long)]
    pub show_files: bool,
    #[command(flatten)]
    pub diff: DiffArgs,
    #[command(flatten)]
    pub output: OutputOptions,
    #[command(flatten)]
    pub settings: ConfigArgs,
}

#[derive(Serialize)]
struct ShownSettings<'a> {
    file: Option<String>,
    #[serde(flatten)]
    config: &'a Config,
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

fn overrides_of(args: &CheckArgs) -> Result<CliOverrides> {
    let selected = rule_list(&args.select, "--select")?;
    let ignored = rule_list(&args.ignore, "--ignore")?;
    Ok(CliOverrides {
        exclude: args.exclude.clone(),
        select: selected,
        ignore: ignored,
        use_directives: !args.ignore_directives,
        diff_algorithm: args.diff.diff_algorithm,
    })
}

fn map_shown_paths(root: &Path, cwd: &Path, found: &mut [PathFinding]) {
    let cwd_resolved = resolve_path(cwd);
    // The findings of one file share one shown path, which `relative_posix` computes once.
    let mut cache: HashMap<Arc<str>, Arc<str>> = HashMap::new();
    for entry in found.iter_mut() {
        if let Some(cached) = cache.get(&*entry.path) {
            entry.path = Arc::clone(cached);
        } else {
            let shown: Arc<str> = Arc::from(relative_posix(&root.join(&*entry.path), &cwd_resolved));
            let hidden = std::mem::replace(&mut entry.path, Arc::clone(&shown));
            cache.insert(hidden, shown);
        }
    }
}

/// Renders and writes findings according to `output` and returns whether any finding fails the check.
pub(crate) fn report_findings(found: &[PathFinding], output: &OutputOptions, config: &Config) -> Result<ExitStatus> {
    report_findings_to(found, output, config, Stream::Stdout)
}

/// This enum is the standard stream that the findings go to when there is no output file.
/// Standard output carries the fixed text of a file from standard input.
/// The findings go to standard error then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stream {
    Stdout,
    Stderr,
}

/// This enum tells where the rendered findings go, and what an error of writing there says.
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
    found: &[PathFinding],
    output: &OutputOptions,
    config: &Config,
    stream: Stream,
) -> Result<ExitStatus> {
    let floor = output.min_severity.unwrap_or(config.min_severity);
    let mut shown: Vec<&PathFinding> = found.iter().filter(|f| f.finding.severity >= floor).collect();
    shown.sort();

    let (sink, target): (Sink<'_>, Box<dyn Write>) = if let Some(out_path) = &output.output_file {
        let file = fs::File::create(out_path).map_err(|err| Error::path_io(out_path, err))?;
        (Sink::File(out_path), Box::new(file))
    } else {
        match stream {
            Stream::Stderr => (Sink::Stderr, Box::new(io::stderr().lock())),
            Stream::Stdout => (Sink::Stdout, Box::new(io::stdout().lock())),
        }
    };
    let mut writer = io::BufWriter::new(target);
    write_rendered(&mut writer, &shown, output.format, output.statistics).map_err(|err| sink.failure(err))?;
    writer.flush().map_err(|err| sink.failure(err))?;

    let warnings = found.iter().filter(|f| f.finding.severity == Severity::Warning).count();
    let failed = found.iter().any(|f| f.finding.severity == Severity::Error)
        || output.max_warnings.is_some_and(|max| warnings > max);
    Ok(ExitStatus::from_findings(failed && !output.exit_zero))
}

fn suppress_findings(
    root: &Path,
    args: &CheckArgs,
    found: Vec<PathFinding>,
    checked: &[String],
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

fn head_comparison<F>(args: &CheckArgs, option: &str, find: F) -> Result<ExitStatus>
where
    F: FnOnce(&Path, &[String], &mut Resolver) -> Result<Vec<HeadChange>>,
{
    if args.paths.iter().any(|p| p.as_str() == STDIN) {
        return Err(Error::usage(format!("{option} does not go with {STDIN}")));
    }

    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let start = args.paths.first().map_or_else(|| cwd.clone(), |p| cwd.join(p));
    let folder = if start.is_dir() {
        start
    } else {
        start.parent().filter(|p| !p.as_os_str().is_empty()).map_or_else(|| cwd.clone(), Path::to_path_buf)
    };
    let Some(root) = git_root(&folder) else {
        return Err(Error::git(format!("{} is not in a git repository", folder.display())));
    };
    if !has_head(&root) {
        return Err(Error::git(format!("{} has no commit to compare with", root.display())));
    }
    let root_resolved = resolve_path(&root);
    let rel_paths: Vec<String> =
        args.paths.iter().map(|p| key_of(&root_resolved, &resolve_path(&cwd.join(p)))).filter(|k| k != ".").collect();

    let overrides = CliOverrides { diff_algorithm: args.diff.diff_algorithm, ..CliOverrides::default() };
    let mut resolver = args.settings.resolver(&root)?.with_overrides(overrides);
    let found = find(&root, &rel_paths, &mut resolver)?;
    for change in &found {
        println!("{}:{}: {}", change.path, change.line, change.message);
    }
    Ok(ExitStatus::from_findings(!found.is_empty()))
}

fn build_resolver(root: &Path, args: &CheckArgs) -> Result<(Resolver, Arc<Config>)> {
    let overrides = overrides_of(args)?;
    let mut resolver = args.settings.resolver(root)?.with_overrides(overrides);
    let config = resolver.for_folder(root)?;
    Ok((resolver, config))
}

fn print_settings(
    root: &Path,
    cwd: &Path,
    args: &CheckArgs,
    resolver: &mut Resolver,
    config: &Arc<Config>,
) -> Result<ExitStatus> {
    let given: Vec<&String> = args.paths.iter().filter(|p| p.as_str() != STDIN).collect();
    let key = given.first().map(|p| key_of(root, &resolve_path(&cwd.join(p))));
    let shown = match &key {
        Some(k) => resolver.for_path(k)?,
        None => Arc::clone(config),
    };
    let file = if let Some(ref p) = args.settings.config {
        Some(p.to_string_lossy().into_owned())
    } else if args.settings.isolated {
        None
    } else {
        let src = match &key {
            Some(k) => resolver.source(k),
            None => resolver.folder_source(root),
        };
        src.map(|p| p.to_string_lossy().into_owned())
    };
    let payload = ShownSettings { file, config: &shown };
    let json = serde_json::to_string_pretty(&payload)
        .map_err(|err| Error::config(format!("failed to format settings as JSON: {err}")))?;
    println!("{json}");
    Ok(ExitStatus::Clean)
}

/// This struct holds the files to check and the text that standard input gave for one of them.
struct Inputs {
    paths: Vec<String>,
    stdin: Option<Stdin>,
}

fn collect_inputs(root: &Path, cwd: &Path, in_git: bool, args: &CheckArgs, resolver: &mut Resolver) -> Result<Inputs> {
    let given: Vec<String> = args.paths.iter().filter(|p| p.as_str() != STDIN).cloned().collect();
    let has_stdin = args.paths.iter().any(|p| p.as_str() == STDIN);
    if args.stdin_filename.is_some() && !has_stdin {
        return Err(Error::usage("--stdin-filename needs the path -"));
    }
    let mut stdin = None;
    if has_stdin {
        let Some(ref stdin_name) = args.stdin_filename else {
            return Err(Error::usage("reading standard input needs --stdin-filename"));
        };
        let mut buf = Vec::new();
        io::stdin().read_to_end(&mut buf).map_err(|err| Error::io("failed to read standard input", err))?;
        let key = key_of(root, &resolve_path(&cwd.join(stdin_name)));
        stdin = Some(Stdin { path: key, text: String::from_utf8_lossy(&buf).into_owned() });
    }

    let mut paths = if stdin.is_some() && given.is_empty() {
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
    if let Some(input) = &stdin
        && !paths.contains(&input.path)
    {
        paths.push(input.path.clone());
    }
    Ok(Inputs { paths, stdin })
}

fn print_files(root: &Path, cwd: &Path, mut paths: Vec<String>) -> Result<ExitStatus> {
    paths.sort();
    let cwd_resolved = resolve_path(cwd);
    let stdout = io::stdout();
    let mut writer = io::BufWriter::new(stdout.lock());
    for key in paths {
        let shown = relative_posix(&root.join(&key), &cwd_resolved);
        writeln!(writer, "{shown}").map_err(|err| Error::io("failed to write standard output", err))?;
    }
    writer.flush().map_err(|err| Error::io("failed to write standard output", err))?;
    Ok(ExitStatus::Clean)
}

fn emit_dry_run_diff(fixed_map: &BTreeMap<String, Changed>, resolver: &mut Resolver) -> Result<ExitStatus> {
    let mut algorithms = HashMap::new();
    for path in fixed_map.keys() {
        algorithms.insert(path.as_str(), resolver.for_path(path)?.diff_algorithm);
    }
    let diff = fix::format_diff(fixed_map, |path| algorithms[path]);
    io::stdout().write_all(diff.as_bytes()).map_err(|err| Error::io("failed to write standard output", err))?;
    Ok(ExitStatus::from_findings(!diff.is_empty()))
}

fn write_fixed_outputs(
    root: &Path,
    fixed_map: &BTreeMap<String, Changed>,
    stdin: Option<&Stdin>,
    fix_flag: bool,
) -> Result<Stream> {
    let mut stream = Stream::Stdout;
    for (path, Changed { after: new_text, .. }) in fixed_map {
        if stdin.is_some_and(|input| input.path == *path) {
            io::stdout()
                .write_all(new_text.as_bytes())
                .map_err(|err| Error::io("failed to write standard output", err))?;
            stream = Stream::Stderr;
        } else {
            fs::write(root.join(path), new_text.as_bytes()).map_err(|err| Error::io(path, err))?;
        }
    }
    if fix_flag {
        let count = fixed_map.len();
        let plural = if count == 1 { "" } else { "s" };
        eprintln!("note: --fix changed {count} file{plural}");
        if fixed_map.is_empty()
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

fn report_final_findings(
    root: &Path,
    unpruned: Vec<baseline::Stale>,
    found: &[PathFinding],
    out_opts: &OutputOptions,
    config: &Config,
    pass_unpruned: bool,
    stream: Stream,
) -> Result<ExitStatus> {
    if !unpruned.is_empty() && !pass_unpruned {
        for stale in unpruned {
            eprintln!(
                "error: {}: the suppressions file records {} {}, and {} remain",
                shown_path(root, &stale.path),
                stale.recorded,
                stale.rule,
                stale.now
            );
        }
        eprintln!("error: run `tersely check --prune-suppressions` to update the suppressions file");
        // A failure to write the findings does not replace the status `Failed` with the error of the write.
        let _ = report_findings_to(found, out_opts, config, stream);
        return Ok(ExitStatus::Failed);
    }
    report_findings_to(found, out_opts, config, stream)
}

pub fn run_cli(args: &CheckArgs) -> CommandResult {
    if args.comments_only {
        return head_comparison(args, "--comments-only", changes::code_changes);
    }
    if args.same_structure {
        return head_comparison(args, "--same-structure", structure::structure_changes);
    }
    let git = git_root(Path::new("."));
    let root = resolve_path(&project_root());
    let (mut resolver, config) = build_resolver(&root, args)?;

    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    if args.show_settings {
        return print_settings(&root, &cwd, args, &mut resolver, &config);
    }

    let Inputs { paths, stdin } = collect_inputs(&root, &cwd, git.is_some(), args, &mut resolver)?;

    if args.show_files {
        return print_files(&root, &cwd, paths);
    }

    let fixing = args.fix || args.fix_dry_run;
    if args.unsafe_fixes && !fixing {
        return Err(Error::usage("--unsafe-fixes needs --fix or --fix-dry-run"));
    }
    if paths.is_empty() && !args.no_warn_ignored {
        eprintln!("note: no file to check");
    }

    let (raw_found, fixed_map) = if fixing {
        let outcome = fix::fix_all(&root, &paths, &mut resolver, stdin.as_ref(), args.unsafe_fixes)?;
        (outcome.findings, outcome.changed)
    } else {
        (run(&root, &paths, &mut resolver, stdin.as_ref())?, BTreeMap::new())
    };

    let suppressed = suppress_findings(&root, args, raw_found, &paths, &mut resolver)?;
    let mut raw_found = suppressed.findings;
    let unpruned = suppressed.unpruned;

    if args.fix_dry_run {
        return emit_dry_run_diff(&fixed_map, &mut resolver);
    }

    let stream = write_fixed_outputs(&root, &fixed_map, stdin.as_ref(), args.fix)?;

    map_shown_paths(&root, &cwd, &mut raw_found);
    let pass_unpruned = args.pass_on_unpruned_suppressions;
    report_final_findings(&root, unpruned, &raw_found, &args.output, &config, pass_unpruned, stream)
}
