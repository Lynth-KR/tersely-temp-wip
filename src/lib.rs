// SPDX-License-Identifier: MIT
//! Library crate for the `tersely` prose and comment linter.

// Layer 0 holds foundational finding and error types.
mod diagnostic;
mod error;

// Layer 1 holds pure data, path, document, git, ignore, and text primitives.
mod assets;
mod diff;
mod document;
mod git;
mod ignores;
mod paths;
mod text;

// Layer 2 extracts and classifies source comments.
mod comments;

// Layer 3 adapts Markdown files, the formats of prose and the Vale FFI engine.
mod markdown;
#[expect(dead_code, reason = "the engine reads the formats of prose in a later change")]
mod prose;
mod vale;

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
