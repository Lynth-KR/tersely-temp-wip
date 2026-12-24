// SPDX-License-Identifier: MIT
//! This is the library crate of the `tersely` prose and comment linter.

// `tests/architecture.rs` assigns a layer to each of these modules, and checks that a module uses only lower layers.
// It also lists the folders whose modules do not use each other.
mod check;
mod fix;
pub mod frontend;
mod infra;
mod outcome;
pub(crate) mod parse;
mod project;
mod prose;
mod rules;
mod settings;
mod text;

pub use outcome::error::Error;

#[expect(clippy::expect_used, reason = "compiled once from a static literal regex pattern")]
pub(crate) fn compile_regex(pattern: &str) -> regex::Regex {
    regex::Regex::new(pattern).expect("valid static regex")
}

#[expect(clippy::expect_used, reason = "compiled once from a static literal fancy-regex pattern")]
pub(crate) fn compile_fancy_regex(pattern: &str) -> fancy_regex::Regex {
    fancy_regex::Regex::new(pattern).expect("valid static fancy-regex")
}

#[expect(clippy::expect_used, reason = "compiled once from a static literal regex pattern")]
pub(crate) fn compile_bytes_regex(pattern: &str) -> regex::bytes::Regex {
    regex::bytes::Regex::new(pattern).expect("valid static regex")
}
