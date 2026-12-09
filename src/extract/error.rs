// SPDX-License-Identifier: MIT
//! Defines the error that extraction reports.

use std::fmt;
use std::io;

/// The error that extraction reports.
#[derive(Debug)]
pub(crate) enum Error {
    /// A text that extraction cannot read, with the `path` that names it.
    Io { path: String, source: io::Error },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{path}: {source}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
        }
    }
}

pub(crate) type Result<T> = std::result::Result<T, Error>;
