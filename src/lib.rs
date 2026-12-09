// SPDX-License-Identifier: MIT
//! Library crate for the `tersely` prose and comment linter.

// Layer 0 holds the finding type and the extraction layer.
// Extraction reads files into prose and comments, and it refers to nothing outside `extract`.
mod diagnostic;
mod extract;

// Layer 1 holds the error type, which wraps the error of extraction.
mod error;

// Layer 2 holds pure data, path, git, diff, and helper primitives.
mod assets;
mod diff;
mod git;
mod paths;
mod util;

// Layer 3 holds the rules of prose, which run on the units that extraction reads.
mod prose;

// Layer 4 defines the extensible rule trait and built-in rules.
mod rules;

// Layer 5 handles configuration, inline suppressions, and baseline files.
mod baseline;
mod config;
mod suppress;

// Layer 6 runs file discovery, commit checks, the lint pipeline, and diff-structure checks.
mod changes;
mod commit_msg;
mod deletions;
mod discovery;
mod engine;
mod structure;

// Layer 7 implements the auto-fix engine.
mod fix;

// Layer 8 implements CLI subcommands, output formatters, and the LSP server.
pub mod cli;
pub mod lsp;

pub use error::Error;

#[expect(clippy::expect_used, reason = "compiled once from a static literal regex pattern")]
pub(crate) fn compile_regex(pattern: &str) -> regex::Regex {
    regex::Regex::new(pattern).expect("valid static regex")
}

#[expect(clippy::expect_used, reason = "compiled once from a static literal fancy-regex pattern")]
pub(crate) fn compile_fancy_regex(pattern: &str) -> fancy_regex::Regex {
    fancy_regex::Regex::new(pattern).expect("valid static fancy-regex")
}
