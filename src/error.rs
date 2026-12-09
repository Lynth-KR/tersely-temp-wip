// SPDX-License-Identifier: MIT
//! Defines the structured error enum and shared result type across all layers.

use std::fmt;
use std::io;
use std::path::Path;

/// Structured error type shared across all `tersely` layers.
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

/// Convenience result alias using `tersely`'s structured `Error`.
pub(crate) type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// Builds an I/O error carrying a descriptive context string.
    pub(crate) fn io(context: impl Into<String>, source: io::Error) -> Self {
        Self::Io { context: context.into(), source }
    }

    /// Builds an I/O error carrying a file system `path` as context.
    pub(crate) fn path_io(path: &Path, source: io::Error) -> Self {
        Self::Io { context: path.display().to_string(), source }
    }

    /// Builds a configuration parsing or validation error.
    pub(crate) fn config(message: impl Into<String>) -> Self {
        Self::Config(message.into())
    }

    /// Builds a suppressions baseline file error.
    pub(crate) fn baseline(message: impl Into<String>) -> Self {
        Self::Baseline(message.into())
    }

    /// Builds a Git command or repository state error.
    pub(crate) fn git(message: impl Into<String>) -> Self {
        Self::Git(message.into())
    }

    /// Builds a missing explicit target path error.
    pub(crate) fn path_not_found(path: impl Into<String>) -> Self {
        Self::PathNotFound(path.into())
    }

    /// Builds a CLI usage or flag validation error.
    pub(crate) fn usage(message: impl Into<String>) -> Self {
        Self::Usage(message.into())
    }

    /// Builds a language server error.
    pub(crate) fn lsp(message: impl Into<String>) -> Self {
        Self::Lsp(message.into())
    }

    /// Builds an embedded template expansion error.
    pub(crate) fn template(message: impl Into<String>) -> Self {
        Self::Template(message.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { context, source } => write!(f, "{context}: {source}"),
            Self::PathNotFound(path) => write!(f, "{path} does not exist"),
            Self::Config(msg)
            | Self::Baseline(msg)
            | Self::Git(msg)
            | Self::Usage(msg)
            | Self::Template(msg)
            | Self::Lsp(msg) => write!(f, "{msg}"),
        }
    }
}

impl From<crate::extract::Error> for Error {
    fn from(error: crate::extract::Error) -> Self {
        match error {
            crate::extract::Error::Io { path, source } => Self::Io { context: path, source },
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error as StdError;

    #[test]
    fn display_preserves_exact_messages_and_io_source() {
        let with_path = Error::path_io(Path::new("a.toml"), io::Error::new(io::ErrorKind::PermissionDenied, "denied"));
        assert_eq!(with_path.to_string(), "a.toml: denied");
        assert!(with_path.source().is_some());

        let missing = Error::path_not_found("missing.py");
        assert_eq!(missing.to_string(), "missing.py does not exist");
        assert!(missing.source().is_none());

        let from_extraction = Error::from(crate::extract::Error::Io {
            path: "a.md".to_string(),
            source: io::Error::new(io::ErrorKind::InvalidData, "too large"),
        });
        assert_eq!(from_extraction.to_string(), "a.md: too large");
        assert!(matches!(&from_extraction, Error::Io { context, .. } if context == "a.md"));
        assert!(from_extraction.source().is_some());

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
