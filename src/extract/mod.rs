// SPDX-License-Identifier: MIT
//! The extraction layer reads a file into the prose and the comments that the lint side checks.

pub(crate) mod comments;
pub(crate) mod document;
mod glob;
pub(crate) mod ignores;
pub(crate) mod markdown;
pub(crate) mod prose;
pub(crate) mod text;

pub(crate) use glob::glob_matches;
