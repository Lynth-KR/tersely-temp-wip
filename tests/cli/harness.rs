// SPDX-License-Identifier: MIT
//! The tests share these CLI runners, temporary repositories, and output parsers.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub(crate) type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

pub(crate) const PHRASAL: &str =
    "An idiomatic phrasal verb: 'leave out'. Use a verb with the exact meaning, such as omit or exclude.";
pub(crate) const PLEASE: &str = "Courtesy word: 'Please'. Cut it and write the instruction.";
pub(crate) const COMMENT_FILE: &str = "# Do not leave out a step.\n# Please run the loader.\n# This is robust.\n";
pub(crate) const MARKDOWN_FILE: &str = "Do not leave out a step.\n\nPlease run the loader.\n\nThis is robust.\n";

/// These are the languages that have a doc format in Tersely, and `doc_formats` names each of them.
const DOC_LANGUAGES: [&str; 22] = [
    "c",
    "cpp",
    "objective-c",
    "objective-cpp",
    "go",
    "javascript",
    "javascriptreact",
    "typescript",
    "typescriptreact",
    "java",
    "kotlin",
    "csharp",
    "swift",
    "scala",
    "dart",
    "zig",
    "powershell",
    "ruby",
    "lua",
    "php",
    "python",
    "rust",
];

/// Returns the table `[doc-formats]` with the values `formats`, and `"none"` for each other language of
/// `DOC_LANGUAGES`.
fn doc_formats(formats: &[(&str, &str)]) -> String {
    let mut table = String::from("[doc-formats]\n");
    for id in DOC_LANGUAGES {
        let value = formats.iter().find(|(language, _)| *language == id).map_or("none", |(_, value)| *value);
        table.extend([id, " = \"", value, "\"\n"]);
    }
    table
}

/// These are the formats of the languages whose compilers define their doc comments.
const COMPILER_FORMATS: [(&str, &str); 4] =
    [("rust", "rustdoc"), ("go", "godoc"), ("zig", "zigdoc"), ("powershell", "pshelp")];

/// This configuration names a format for each language of its list, for the tests that read doc comments.
/// Each other language has `"none"`, so its doc comments are plain comments.
pub(crate) static DOC_FORMATS: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    let mut formats = vec![
        ("c", "doxygen"),
        ("cpp", "doxygen"),
        ("java", "javadoc"),
        ("csharp", "xmldoc"),
        ("swift", "docc"),
        ("javascript", "jsdoc"),
        ("typescript", "typedoc"),
        ("kotlin", "kdoc"),
        ("dart", "dartdoc"),
        ("python", "google"),
        ("ruby", "yard"),
        ("scala", "scaladoc"),
    ];
    formats.extend(COMPILER_FORMATS);
    doc_formats(&formats)
});

/// This configuration names the formats of the languages whose compilers define their doc comments, and `"none"` for
/// each other language.
/// A configuration file of a test receives it for each language that the file does not name.
/// So a test that writes a configuration for another purpose does not need to name the formats.
static DEFAULT_FORMATS: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| doc_formats(&COMPILER_FORMATS));

/// Returns `config` with `DOC_FORMATS` after it, unless it names formats of its own.
pub(crate) fn add_formats(config: &str) -> String {
    if config.contains("[doc-formats]") { config.to_string() } else { format!("{config}\n{}", *DOC_FORMATS) }
}

/// Returns the content of the configuration file `relative_path` with the value of `DEFAULT_FORMATS` for each language
/// that it does not name under `[doc-formats]`.
/// A test that checks a missing value of `[doc-formats]` writes its file with `fs::write`.
fn add_default_formats(relative_path: &str, content: &str) -> String {
    let header = match Path::new(relative_path).file_name().and_then(|name| name.to_str()) {
        Some(".tersely.toml") => "[doc-formats]\n",
        Some("pyproject.toml") if content.contains("[tool.tersely") => "[tool.tersely.doc-formats]\n",
        _ => return content.to_string(),
    };
    let missing_lines: String = DEFAULT_FORMATS
        .lines()
        .skip(1)
        .filter(|line| line.split_once(" = ").is_some_and(|(id, _)| !names_language(content, header, id)))
        .flat_map(|line| [line, "\n"])
        .collect();
    match content.find(header) {
        Some(header_start) => {
            let table_start = header_start + header.len();
            format!("{}{missing_lines}{}", &content[..table_start], &content[table_start..])
        }
        None => format!("{content}\n{header}{missing_lines}"),
    }
}

/// Reports whether `content` names the language `id` in its table that `header` opens.
fn names_language(content: &str, header: &str, id: &str) -> bool {
    let Some(header_start) = content.find(header) else { return false };
    let table = &content[header_start + header.len()..];
    let table = table.find("\n[").map_or(table, |end| &table[..end]);
    table.lines().any(|line| line.split_once('=').is_some_and(|(key, _)| key.trim().trim_matches('"') == id))
}

pub(crate) struct CliRun {
    pub(crate) code: i32,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ParsedFinding {
    pub(crate) path: String,
    pub(crate) line_number: usize,
    pub(crate) column: usize,
    pub(crate) severity: String,
    pub(crate) rule: String,
    pub(crate) message: String,
}

pub(crate) fn repository_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub(crate) fn tersely_binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_tersely"))
}

pub(crate) fn path_as_str(path: &Path) -> TestResult<&str> {
    path.to_str().ok_or_else(|| format!("non-UTF-8 path: {}", path.display()).into())
}

pub(crate) fn ceiling_dir(dir: &Path) -> TestResult<String> {
    let resolved = dir.canonicalize()?;
    let parent = resolved.parent().ok_or("missing temporary directory parent")?;
    Ok(path_as_str(parent)?.to_string())
}

pub(crate) fn run_cli_full(
    working_dir: &Path,
    args: &[&str],
    stdin_data: Option<&str>,
    envs: &[(&str, &str)],
) -> TestResult<CliRun> {
    let mut command = Command::new(tersely_binary());
    command.args(args).current_dir(working_dir).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (key, value) in envs {
        command.env(key, value);
    }
    if stdin_data.is_some() {
        command.stdin(Stdio::piped());
    } else {
        command.stdin(Stdio::null());
    }
    let mut child = command.spawn()?;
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

pub(crate) fn run_cli(working_dir: &Path, args: &[&str]) -> TestResult<CliRun> {
    run_cli_full(working_dir, args, None, &[])
}

pub(crate) fn run_cli_outside_git(working_dir: &Path, ceiling: &str, args: &[&str]) -> TestResult<CliRun> {
    run_cli_full(working_dir, args, None, &[("GIT_CEILING_DIRECTORIES", ceiling)])
}

pub(crate) fn run_check(working_dir: &Path, args: &[&str]) -> TestResult<CliRun> {
    let mut full_args = Vec::with_capacity(args.len() + 1);
    full_args.push("check");
    full_args.extend_from_slice(args);
    run_cli(working_dir, &full_args)
}

pub(crate) fn run_check_stdin(working_dir: &Path, args: &[&str], stdin_data: &str) -> TestResult<CliRun> {
    let mut full_args = Vec::with_capacity(args.len() + 1);
    full_args.push("check");
    full_args.extend_from_slice(args);
    run_cli_full(working_dir, &full_args, Some(stdin_data), &[])
}

pub(crate) fn run_check_outside_git(working_dir: &Path, ceiling: &str, args: &[&str]) -> TestResult<CliRun> {
    let mut full_args = Vec::with_capacity(args.len() + 1);
    full_args.push("check");
    full_args.extend_from_slice(args);
    run_cli_outside_git(working_dir, ceiling, &full_args)
}

/// Writes `content` to `relative_path` under `root`, and adds the formats of `add_default_formats` to a configuration
/// file.
pub(crate) fn write_file(root: &Path, relative_path: &str, content: &str) -> TestResult {
    let path = root.join(relative_path);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, add_default_formats(relative_path, content).as_bytes())?;
    Ok(())
}

pub(crate) fn write_files(root: &Path, files: &[(&str, &str)]) -> TestResult {
    for (relative_path, content) in files {
        write_file(root, relative_path, content)?;
    }
    Ok(())
}

pub(crate) fn git_run(working_dir: &Path, args: &[&str]) -> TestResult<String> {
    let output = Command::new("git")
        .arg("-c")
        .arg("commit.gpgsign=false")
        .args(args)
        .current_dir(working_dir)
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

pub(crate) fn git_init(working_dir: &Path) -> TestResult {
    fs::create_dir_all(working_dir)?;
    git_run(working_dir, &["init", "-q"])?;
    Ok(())
}

pub(crate) fn committed_repo(files: &[(&str, &str)]) -> TestResult<tempfile::TempDir> {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_files(temp_dir.path(), files)?;
    git_run(temp_dir.path(), &["add", "-A"])?;
    git_run(temp_dir.path(), &["commit", "-q", "-m", "base"])?;
    Ok(temp_dir)
}

pub(crate) fn parse_findings(stdout: &str) -> TestResult<Vec<ParsedFinding>> {
    let mut findings = Vec::new();
    for raw in stdout.lines() {
        let (location, after_location) = raw.split_once(": ").ok_or_else(|| format!("malformed output line: {raw}"))?;
        let (severity, rule_and_message) =
            after_location.split_once(": ").ok_or_else(|| format!("missing severity: {raw}"))?;
        let (column_text, line_text, path_text) = {
            let mut parts = location.rsplitn(3, ':');
            let column_text = parts.next().ok_or_else(|| format!("missing column: {raw}"))?;
            let line_text = parts.next().ok_or_else(|| format!("missing line: {raw}"))?;
            let path_text = parts.next().ok_or_else(|| format!("missing path: {raw}"))?;
            (column_text, line_text, path_text)
        };
        let rest = rule_and_message.strip_prefix('[').ok_or_else(|| format!("missing rule bracket: {raw}"))?;
        let (rule, message) = rest.split_once("] ").ok_or_else(|| format!("missing rule close: {raw}"))?;
        findings.push(ParsedFinding {
            path: path_text.to_string(),
            line_number: line_text.parse()?,
            column: column_text.parse()?,
            severity: severity.to_string(),
            rule: rule.to_string(),
            message: message.to_string(),
        });
    }
    Ok(findings)
}

pub(crate) fn parse_json(stdout: &str) -> TestResult<serde_json::Value> {
    Ok(serde_json::from_str(stdout)?)
}
