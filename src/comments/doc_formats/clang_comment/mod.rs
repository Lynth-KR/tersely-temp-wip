// SPDX-License-Identifier: MIT
//! This module is the port of the comment parser of Clang, on which the reader of Doxygen comments stands.
//!
//! `commands.rs`, `lexer.rs` and `parser.rs` port files of LLVM, and the header of each names the files and the
//! changes.

pub(crate) mod commands;
pub(crate) mod lexer;
pub(crate) mod parser;
