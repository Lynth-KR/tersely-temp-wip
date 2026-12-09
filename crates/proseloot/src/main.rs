// SPDX-License-Identifier: MIT
//! The command `proseloot`: `proseloot dump FILE...` prints the prose of each file as one line of JSON.

use std::io::{self, BufWriter, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use proseloot::{
    DocStyle, ReadOptions, Tags, comment_format, compile_ignore_patterns, ensure_placeable, is_document, prosemap_json,
    read_code, read_document, read_segments, readable,
};
use rayon::prelude::*;

/// The number of files that read in parallel before their lines print.
const CHUNK_FILES: usize = 256;

/// Loot the prose of comments, doc comments and documents, and keep the source place of each byte.
#[derive(Parser)]
#[command(name = "proseloot", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Prints the prose of each file as one line of JSON (see the documentation of `proseloot::prosemap_json`).
    /// A file of a kind that proseloot does not read, or a binary file, prints nothing.
    Dump(DumpArgs),
}

#[derive(Args)]
struct DumpArgs {
    /// The files to read.
    /// The command does not walk a folder: list its files, for example with `git ls-files`.
    files: Vec<PathBuf>,
    /// A comment that starts with this name and a colon, such as `name: off`, is a directive of a tool, not prose.
    #[arg(long = "directive", value_name = "NAME")]
    directives: Vec<String>,
    /// Blank each match of this regular expression before the read.
    #[arg(long = "block-ignore", value_name = "REGEX")]
    block_ignores: Vec<String>,
    /// Read each match of this regular expression as inline code.
    #[arg(long = "token-ignore", value_name = "REGEX")]
    token_ignores: Vec<String>,
    /// A line that starts with this tag, such as `Version:`, holds no prose.
    #[arg(long = "line-tag", value_name = "TAG")]
    line_tags: Vec<String>,
    /// A paragraph that starts with this tag, such as `Note:`, is prose without the tag.
    #[arg(long = "paragraph-tag", value_name = "TAG")]
    paragraph_tags: Vec<String>,
}

fn main() -> ExitCode {
    let Command::Dump(args) = Cli::parse().command;
    dump(&args)
}

/// Prints the line of each file of `args`.
/// It returns failure when it cannot read a file or an option.
fn dump(args: &DumpArgs) -> ExitCode {
    let block_patterns = compile_ignore_patterns(&args.block_ignores);
    let token_patterns = compile_ignore_patterns(&args.token_ignores);
    if block_patterns.len() != args.block_ignores.len() || token_patterns.len() != args.token_ignores.len() {
        eprintln!("proseloot: an ignore is not a valid regular expression");
        return ExitCode::from(2);
    }
    let tags = Tags::new(args.line_tags.iter().cloned(), args.paragraph_tags.iter().cloned());
    let prefixes: Vec<&str> = args.directives.iter().map(String::as_str).collect();
    let options = ReadOptions {
        doc_style: DocStyle::default(),
        block_patterns: &block_patterns,
        token_patterns: &token_patterns,
        tags: &tags,
        directive_prefixes: &prefixes,
    };
    let mut out = BufWriter::new(io::stdout().lock());
    let mut failed = false;
    // The files of a chunk read in parallel, and their lines print in the order of the files.
    // A chunk bounds the lines in memory.
    for chunk in args.files.chunks(CHUNK_FILES) {
        let lines: Vec<Result<Option<String>, Failure>> =
            chunk.par_iter().map(|file| read_file(file, &options)).collect();
        for line in lines {
            match line {
                Ok(Some(line)) => {
                    if let Err(error) = writeln!(out, "{line}") {
                        return stopped(&error);
                    }
                }
                Ok(None) => {}
                Err(failure) => {
                    eprintln!("proseloot: {failure}");
                    failed = true;
                }
            }
        }
    }
    if let Err(error) = out.flush() {
        return stopped(&error);
    }
    if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

/// Why the dump of a file failed.
enum Failure {
    /// The command cannot read the file at this path.
    Read(String, io::Error),
    /// The file is too large for the places of its bytes.
    Size(proseloot::Error),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Read(path, error) => write!(f, "{path}: {error}"),
            Self::Size(error) => write!(f, "{error}"),
        }
    }
}

/// Reads `file` and returns its line of JSON.
/// It returns `None` for a file of a kind that proseloot does not read or a binary file, and the message of a failure.
fn read_file(file: &Path, options: &ReadOptions<'_>) -> Result<Option<String>, Failure> {
    let path = file.to_string_lossy();
    let document = is_document(&path);
    if !document && !readable(&path) {
        return Ok(None);
    }
    let bytes = std::fs::read(file).map_err(|error| Failure::Read(path.to_string(), error))?;
    // A NUL byte marks a binary file under the name of a kind of source code.
    if !document && bytes.contains(&0) {
        return Ok(None);
    }
    let text = String::from_utf8_lossy(&bytes);
    ensure_placeable(&path, text.len()).map_err(Failure::Size)?;
    Ok(file_line(&path, &text, options))
}

/// Returns the line of JSON of the file at `path`, or `None` when proseloot does not read its kind.
fn file_line(path: &str, text: &str, options: &ReadOptions<'_>) -> Option<String> {
    let map = if let Some(document) = read_document(path, text, options, true) {
        read_segments(document.format, document.segment.as_slice())
    } else {
        let code = read_code(path, text, options)?;
        read_segments(comment_format(), &code.classified.segments)
    };
    Some(prosemap_json(path, &map))
}

/// Ends the dump when stdout fails.
/// A closed pipe, as after `head`, is no failure.
fn stopped(error: &io::Error) -> ExitCode {
    if error.kind() == ErrorKind::BrokenPipe {
        ExitCode::SUCCESS
    } else {
        eprintln!("proseloot: {error}");
        ExitCode::FAILURE
    }
}
