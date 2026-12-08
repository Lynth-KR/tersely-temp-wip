// SPDX-License-Identifier: MIT
//! Holds shared CLI runners, temporary repositories, and output parsers.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub(crate) type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

pub(crate) const PHRASAL: &str = "An idiomatic phrasal verb: 'leave out'. Use the one verb that states the action.";
pub(crate) const PASSIVE: &str =
    "Passive voice. If the code shows the actor and the actor matters, name it in the active voice. Otherwise keep it.";
pub(crate) const COMMENT_FILE: &str =
    "# Do not leave out a step.\n# The file is read by the loader.\n# This is robust.\n";
pub(crate) const MARKDOWN_FILE: &str =
    "Do not leave out a step.\n\nThe file is read by the loader.\n\nThis is robust.\n";

/// One rule of prose as its TOML file states it.
pub(crate) struct RuleFile {
    pub(crate) name: String,
    pub(crate) level: String,
    pub(crate) positive: Vec<String>,
    pub(crate) negative: Vec<String>,
}

/// Reads the TOML files of the rules of prose, in the order of their names.
pub(crate) fn rule_files() -> TestResult<Vec<RuleFile>> {
    let mut paths: Vec<PathBuf> = Vec::new();
    for entry in fs::read_dir(repo_root().join("src/prose/rules/files"))? {
        let path = entry?.path();
        if path.extension().is_some_and(|extension| extension == "toml") {
            paths.push(path);
        }
    }
    paths.sort();
    let strings = |value: &toml::Value, key: &str| -> TestResult<Vec<String>> {
        let list = value["examples"][key].as_array().ok_or("examples without a list")?;
        Ok(list.iter().filter_map(|item| item.as_str().map(str::to_string)).collect())
    };
    let mut found = Vec::new();
    for path in paths {
        let value: toml::Value = toml::from_str(&fs::read_to_string(&path)?)?;
        let name = path.file_stem().and_then(|stem| stem.to_str()).ok_or("a file without a name")?.to_string();
        let level = value["level"].as_str().ok_or("a rule without a level")?.to_string();
        found.push(RuleFile {
            name,
            level,
            positive: strings(&value, "positive")?,
            negative: strings(&value, "negative")?,
        });
    }
    Ok(found)
}

pub(crate) struct CliRun {
    pub(crate) code: i32,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ParsedFinding {
    pub(crate) path: String,
    pub(crate) line: usize,
    pub(crate) column: usize,
    pub(crate) severity: String,
    pub(crate) rule: String,
    pub(crate) message: String,
}

pub(crate) fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub(crate) fn rust_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_tersely"))
}

pub(crate) fn path_str(path: &Path) -> TestResult<&str> {
    path.to_str().ok_or_else(|| format!("non-UTF-8 path: {}", path.display()).into())
}

pub(crate) fn ceiling_dir(dir: &Path) -> TestResult<String> {
    let resolved = dir.canonicalize()?;
    let parent = resolved.parent().ok_or("missing temporary directory parent")?;
    Ok(path_str(parent)?.to_string())
}

pub(crate) fn run_cli_full(
    cwd: &Path,
    args: &[&str],
    stdin_data: Option<&str>,
    envs: &[(&str, &str)],
) -> TestResult<CliRun> {
    let mut cmd = Command::new(rust_bin());
    cmd.args(args).current_dir(cwd).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (key, value) in envs {
        cmd.env(key, value);
    }
    if stdin_data.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    let mut child = cmd.spawn()?;
    if let Some(input) = stdin_data
        && let Some(mut pipe) = child.stdin.take()
    {
        pipe.write_all(input.as_bytes())?;
    }
    let output = child.wait_with_output()?;
    Ok(CliRun {
        code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

pub(crate) fn run_cli(cwd: &Path, args: &[&str]) -> TestResult<CliRun> {
    run_cli_full(cwd, args, None, &[])
}

pub(crate) fn run_cli_outside_git(cwd: &Path, ceiling: &str, args: &[&str]) -> TestResult<CliRun> {
    run_cli_full(cwd, args, None, &[("GIT_CEILING_DIRECTORIES", ceiling)])
}

pub(crate) fn run_check(cwd: &Path, args: &[&str]) -> TestResult<CliRun> {
    let mut full = Vec::with_capacity(args.len() + 1);
    full.push("check");
    full.extend_from_slice(args);
    run_cli(cwd, &full)
}

pub(crate) fn run_check_stdin(cwd: &Path, args: &[&str], stdin_data: &str) -> TestResult<CliRun> {
    let mut full = Vec::with_capacity(args.len() + 1);
    full.push("check");
    full.extend_from_slice(args);
    run_cli_full(cwd, &full, Some(stdin_data), &[])
}

pub(crate) fn run_check_outside_git(cwd: &Path, ceiling: &str, args: &[&str]) -> TestResult<CliRun> {
    let mut full = Vec::with_capacity(args.len() + 1);
    full.push("check");
    full.extend_from_slice(args);
    run_cli_outside_git(cwd, ceiling, &full)
}

pub(crate) fn write_file(root: &Path, rel: &str, content: &str) -> TestResult {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, content.as_bytes())?;
    Ok(())
}

pub(crate) fn write_files(root: &Path, files: &[(&str, &str)]) -> TestResult {
    for (rel, content) in files {
        write_file(root, rel, content)?;
    }
    Ok(())
}

pub(crate) fn git_run(cwd: &Path, args: &[&str]) -> TestResult<String> {
    let output = Command::new("git")
        .arg("-c")
        .arg("commit.gpgsign=false")
        .args(args)
        .current_dir(cwd)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@e")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@e")
        .output()?;
    if !output.status.success() {
        return Err(
            format!("git {:?} failed ({}): {}", args, output.status, String::from_utf8_lossy(&output.stderr)).into()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub(crate) fn git_init(cwd: &Path) -> TestResult {
    fs::create_dir_all(cwd)?;
    git_run(cwd, &["init", "-q"])?;
    Ok(())
}

pub(crate) fn committed_repo(files: &[(&str, &str)]) -> TestResult<tempfile::TempDir> {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_files(tmp.path(), files)?;
    git_run(tmp.path(), &["add", "-A"])?;
    git_run(tmp.path(), &["commit", "-q", "-m", "base"])?;
    Ok(tmp)
}

pub(crate) fn parse_findings(stdout: &str) -> TestResult<Vec<ParsedFinding>> {
    let mut out = Vec::new();
    for raw in stdout.lines() {
        let (loc, after_loc) = raw.split_once(": ").ok_or_else(|| format!("malformed output line: {raw}"))?;
        let (severity, rule_msg) = after_loc.split_once(": ").ok_or_else(|| format!("missing severity: {raw}"))?;
        let (col_str, line_str, path) = {
            let mut parts = loc.rsplitn(3, ':');
            let col_s = parts.next().ok_or_else(|| format!("missing column: {raw}"))?;
            let line_s = parts.next().ok_or_else(|| format!("missing line: {raw}"))?;
            let path_s = parts.next().ok_or_else(|| format!("missing path: {raw}"))?;
            (col_s, line_s, path_s)
        };
        let rest = rule_msg.strip_prefix('[').ok_or_else(|| format!("missing rule bracket: {raw}"))?;
        let (rule, message) = rest.split_once("] ").ok_or_else(|| format!("missing rule close: {raw}"))?;
        out.push(ParsedFinding {
            path: path.to_string(),
            line: line_str.parse()?,
            column: col_str.parse()?,
            severity: severity.to_string(),
            rule: rule.to_string(),
            message: message.to_string(),
        });
    }
    Ok(out)
}

pub(crate) fn parse_json(stdout: &str) -> TestResult<serde_json::Value> {
    Ok(serde_json::from_str(stdout)?)
}
