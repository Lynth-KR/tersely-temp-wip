// SPDX-License-Identifier: MIT
//! This module defines the error type of Tersely and the `Result` with that error.

use std::fmt;
use std::io;
use std::path::Path;

#[derive(Debug)]
pub enum Error {
    Io { context: String, source: io::Error },
    Config(String),
    Baseline(String),
    Git(String),
    PathNotFound(String),
    Usage(String),
    Template(String),
    Lsp(String),
}

pub(crate) type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub(crate) fn io(context: impl Into<String>, source: io::Error) -> Self {
        Self::Io { context: context.into(), source }
    }

    pub(crate) fn path_io(path: &Path, source: io::Error) -> Self {
        Self::Io { context: path.display().to_string(), source }
    }

    pub(crate) fn config(message: impl Into<String>) -> Self {
        Self::Config(message.into())
    }

    /// Builds a suppressions file error.
    pub(crate) fn baseline(message: impl Into<String>) -> Self {
        Self::Baseline(message.into())
    }

    pub(crate) fn git(message: impl Into<String>) -> Self {
        Self::Git(message.into())
    }

    pub(crate) fn path_not_found(path: impl Into<String>) -> Self {
        Self::PathNotFound(path.into())
    }

    pub(crate) fn usage(message: impl Into<String>) -> Self {
        Self::Usage(message.into())
    }

    pub(crate) fn lsp(message: impl Into<String>) -> Self {
        Self::Lsp(message.into())
    }

    /// Builds an embedded template expansion error.
    pub(crate) fn template(message: impl Into<String>) -> Self {
        Self::Template(message.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { context, source } => write!(formatter, "{context}: {source}"),
            Self::PathNotFound(path) => write!(formatter, "{path} does not exist"),
            Self::Config(message)
            | Self::Baseline(message)
            | Self::Git(message)
            | Self::Usage(message)
            | Self::Template(message)
            | Self::Lsp(message) => write!(formatter, "{message}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Config(_)
            | Self::Baseline(_)
            | Self::Git(_)
            | Self::PathNotFound(_)
            | Self::Usage(_)
            | Self::Template(_)
            | Self::Lsp(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error as StdError;

    #[test]
    fn an_error_displays_its_message_and_only_an_io_error_has_a_source() {
        let io_error = Error::path_io(Path::new("a.toml"), io::Error::new(io::ErrorKind::PermissionDenied, "denied"));
        assert_eq!(io_error.to_string(), "a.toml: denied");
        assert!(io_error.source().is_some());

        let path_not_found = Error::path_not_found("missing.py");
        assert_eq!(path_not_found.to_string(), "missing.py does not exist");
        assert!(path_not_found.source().is_none());

        for (err, expected) in [
            (Error::config("bad cfg"), "bad cfg"),
            (Error::baseline("bad json"), "bad json"),
            (Error::git("git failed"), "git failed"),
            (Error::usage("bad flag"), "bad flag"),
            (Error::template("missing template"), "missing template"),
            (Error::lsp("closed"), "closed"),
        ] {
            assert_eq!(err.to_string(), expected);
            assert!(err.source().is_none());
        }
    }
}
