// SPDX-License-Identifier: MIT
//! This module orchestrates rule evaluation and streaming prose checks.

mod file;
mod pipeline;

pub(crate) use pipeline::{CheckOutcome, Stdin, check_text, run, run_with_texts};

#[cfg(test)]
mod tests;
