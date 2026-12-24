// SPDX-License-Identifier: MIT
//! Layer 7 runs a check.
//! It finds the files, checks each file, and compares a change with its base.

pub(crate) mod changes;
pub(crate) mod commit_msg;
pub(crate) mod deletions;
pub(crate) mod discovery;
pub(crate) mod engine;
pub(crate) mod structure;
