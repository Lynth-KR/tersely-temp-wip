// SPDX-License-Identifier: MIT
//! This module reads the first line of a file and computes absolute, normalized and relative paths.

use std::borrow::Cow;
use std::path::{Component, Path, PathBuf};

/// Returns the first line of the file at `path`, read from at most its first 256 bytes.
pub(crate) fn first_line_of(path: &Path) -> Option<String> {
    use std::io::Read as _;
    // Linux 7.0 reads the same 256 bytes for a shebang (`BINPRM_BUF_SIZE` of `include/uapi/linux/binfmts.h`).
    let mut first_bytes = [0u8; 256];
    let mut file = std::fs::File::open(path).ok()?;
    let byte_count = file.read(&mut first_bytes).ok()?;
    let text = String::from_utf8_lossy(&first_bytes[..byte_count]);
    text.lines().next().map(str::to_string)
}

/// Removes Windows verbatim prefixes (`\\?\C:\...` and `\\?\UNC\...`) from `path`.
/// When `path` has no removable verbatim prefix, this function returns `None`.
/// Examples of such a `path` are a normal path, `\\?\C:`, and `\\?\Volume{...}`.
fn strip_verbatim_prefix(path: &str) -> Option<Cow<'_, str>> {
    let rest = path.strip_prefix(r"\\?\")?;
    if rest.get(..4).is_some_and(|prefix| prefix.eq_ignore_ascii_case(r"unc\")) && rest.len() > 4 {
        return Some(Cow::Owned(format!(r"\\{}", &rest[4..])));
    }
    if rest.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) && rest.get(1..3) == Some(r":\") {
        return Some(Cow::Borrowed(rest));
    }
    None
}

/// Removes a standard Windows verbatim prefix from `path` and returns the result.
/// When `path` is not valid UTF-8 or has no removable prefix, this function returns `path` unchanged.
fn unprefixed_path(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(strip_verbatim_prefix) {
        Some(stripped) => PathBuf::from(stripped.into_owned()),
        None => path,
    }
}

/// Returns the absolute `path` without `.` and `..`, with the symlinks of its longest existing prefix resolved.
/// On Windows, this function removes standard `\\?\` and `\\?\UNC\` verbatim prefixes.
/// Resolved paths then match normal paths across comparisons, display output, and subprocesses such as `git`.
/// Standard Win32 path limits (`MAX_PATH`, reserved device names, and trailing dots or spaces) apply after stripping.
/// The entry point of Tersely reads the current directory once and joins each relative path to it.
/// So this function never reads the current directory, and a relative `path` is a defect of the caller.
pub(crate) fn resolve_path(path: &Path) -> PathBuf {
    debug_assert!(path.is_absolute(), "{} is a relative path", path.display());
    // The operating system resolves a symlink before the `..` after it.
    // So if the text of an existing path loses its `..`, the result can name another file.
    if let Ok(canonical_path) = std::fs::canonicalize(path) {
        return unprefixed_path(canonical_path);
    }
    let lexical_path = normalized_path(path);
    let mut missing_names: Vec<std::ffi::OsString> = Vec::new();
    let mut prefix = lexical_path.as_path();
    loop {
        if let Ok(canonical_prefix) = std::fs::canonicalize(prefix) {
            let mut res = unprefixed_path(canonical_prefix);
            for name in missing_names.iter().rev() {
                res.push(name);
            }
            return normalized_path(&res);
        }
        let Some(name) = prefix.file_name() else {
            return lexical_path;
        };
        missing_names.push(name.to_os_string());
        let Some(parent) = prefix.parent() else {
            return lexical_path;
        };
        prefix = parent;
    }
}

/// Returns `path` with `.` and `..` components normalized without filesystem calls.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the enum belongs to the pinned Rust toolchain, so a new variant arrives only with a deliberate update"
)]
#[must_use]
pub(crate) fn normalized_path(path: &Path) -> PathBuf {
    let mut res = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(res.components().next_back(), Some(Component::Normal(_))) {
                    res.pop();
                } else if !res.has_root() {
                    res.push(component.as_os_str());
                }
            }
            other => res.push(other.as_os_str()),
        }
    }
    res
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PathStyle {
    Unix,
    Windows,
}

impl PathStyle {
    const fn native() -> Self {
        if cfg!(windows) { Self::Windows } else { Self::Unix }
    }
}

#[derive(Debug)]
enum ParsedRoot<'a> {
    Unix,
    Drive(char),
    Unc { server: &'a str, share: &'a str },
    Verbatim(&'a str),
}

impl ParsedRoot<'_> {
    fn matches(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Unix, Self::Unix) => true,
            (Self::Drive(a), Self::Drive(b)) => a.eq_ignore_ascii_case(b),
            (Self::Unc { server, share }, Self::Unc { server: other_server, share: other_share }) => {
                server.eq_ignore_ascii_case(other_server) && share.eq_ignore_ascii_case(other_share)
            }
            (Self::Verbatim(a), Self::Verbatim(b)) => a == b,
            _ => false,
        }
    }

    fn posix_path(&self, segments: &[&str]) -> String {
        match self {
            Self::Unix => format!("/{}", segments.join("/")),
            Self::Drive(drive) => format!("{drive}:/{}", segments.join("/")),
            Self::Unc { server, share } => {
                if segments.is_empty() {
                    format!("//{server}/{share}")
                } else {
                    format!("//{server}/{share}/{}", segments.join("/"))
                }
            }
            Self::Verbatim(prefix) => {
                let posix_prefix = prefix.replace('\\', "/");
                if segments.is_empty() { posix_prefix } else { format!("{posix_prefix}/{}", segments.join("/")) }
            }
        }
    }
}

/// This struct pairs the parsed root of an absolute path with its normalized segments.
struct ParsedPath<'a> {
    root: ParsedRoot<'a>,
    segments: Vec<&'a str>,
}

/// Splits `text_after_root` on `separators` and collapses `.` and `..` segments against an absolute root.
fn normalized_segments<'a>(text_after_root: &'a str, separators: &[char]) -> Vec<&'a str> {
    let mut segments = Vec::new();
    for segment in text_after_root.split(separators) {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }
    segments
}

fn parse_absolute_path(path: &str, style: PathStyle) -> Option<ParsedPath<'_>> {
    if style == PathStyle::Unix {
        let text_after_root = path.strip_prefix('/')?;
        return Some(ParsedPath { root: ParsedRoot::Unix, segments: normalized_segments(text_after_root, &['/']) });
    }
    if let Some(rest) = path.strip_prefix(r"\\?\") {
        let root_end = rest.find(['\\', '/']).unwrap_or(rest.len());
        let prefix = &path[..4 + root_end];
        let text_after_root = &rest[root_end..];
        return Some(ParsedPath {
            root: ParsedRoot::Verbatim(prefix),
            segments: normalized_segments(text_after_root, &['\\', '/']),
        });
    }
    if let Some(rest) = path.strip_prefix(r"\\").or_else(|| path.strip_prefix("//")) {
        let rest = rest.trim_start_matches(['\\', '/']);
        let server_end = rest.find(['\\', '/'])?;
        let server = &rest[..server_end];
        let text_after_server = rest[server_end..].trim_start_matches(['\\', '/']);
        let share_end = text_after_server.find(['\\', '/']).unwrap_or(text_after_server.len());
        let share = &text_after_server[..share_end];
        if server.is_empty() || share.is_empty() {
            return None;
        }
        let text_after_root = &text_after_server[share_end..];
        return Some(ParsedPath {
            root: ParsedRoot::Unc { server, share },
            segments: normalized_segments(text_after_root, &['\\', '/']),
        });
    }
    let bytes = path.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'\\' | b'/') {
        let drive = char::from(bytes[0]);
        let text_after_root = &path[2..];
        return Some(ParsedPath {
            root: ParsedRoot::Drive(drive),
            segments: normalized_segments(text_after_root, &['\\', '/']),
        });
    }
    None
}

/// Returns `path` without the standard verbatim prefix that a path of Windows can have.
fn unprefixed_path_text(path: &str, style: PathStyle) -> Cow<'_, str> {
    match style {
        PathStyle::Unix => Cow::Borrowed(path),
        PathStyle::Windows => strip_verbatim_prefix(path).unwrap_or(Cow::Borrowed(path)),
    }
}

/// Computes `target` relative to `base` with `/` separators under `style`.
/// Under `PathStyle::Windows`, this function removes Windows verbatim prefixes.
/// Passing `PathStyle::Windows` allows Linux tests to cover Windows paths directly.
fn relative_posix_path_for(target: &str, base: &str, style: PathStyle) -> String {
    let unprefixed_target = unprefixed_path_text(target, style);
    let unprefixed_base = unprefixed_path_text(base, style);
    let (Some(parsed_target), Some(parsed_base)) =
        (parse_absolute_path(&unprefixed_target, style), parse_absolute_path(&unprefixed_base, style))
    else {
        return if style == PathStyle::Windows {
            unprefixed_target.replace('\\', "/")
        } else {
            unprefixed_target.into_owned()
        };
    };
    if !parsed_target.root.matches(&parsed_base.root) {
        return parsed_target.root.posix_path(&parsed_target.segments);
    }
    let common_segment_count =
        parsed_target.segments.iter().zip(parsed_base.segments.iter()).take_while(|(a, b)| a == b).count();
    let mut relative_segments: Vec<&str> = vec![".."; parsed_base.segments.len() - common_segment_count];
    relative_segments.extend_from_slice(&parsed_target.segments[common_segment_count..]);
    if relative_segments.is_empty() { ".".to_string() } else { relative_segments.join("/") }
}

/// Returns the path of the absolute `target` relative to the absolute `base`, with `/` between its names.
/// For `base` itself, the result is `.`.
/// When `target` and `base` are on different roots, the result is `target` in POSIX form.
/// On Windows, this function removes verbatim prefixes (`\\?\` and `\\?\UNC\`) before comparison and formatting.
#[must_use]
pub(crate) fn relative_posix_path(target: &Path, base: &Path) -> String {
    debug_assert!(target.is_absolute(), "{} is a relative path", target.display());
    debug_assert!(base.is_absolute(), "{} is a relative path", base.display());
    relative_posix_path_for(&target.to_string_lossy(), &base.to_string_lossy(), PathStyle::native())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalized_path_collapses_current_and_parent_components() {
        assert_eq!(normalized_path(Path::new("a/b/../c/./d")), PathBuf::from("a/c/d"));
        assert_eq!(normalized_path(Path::new("../a/b/..")), PathBuf::from("../a"));
        #[cfg(unix)]
        {
            assert_eq!(normalized_path(Path::new("/a/b/../c/./d")), PathBuf::from("/a/c/d"));
            assert_eq!(normalized_path(Path::new("/../a")), PathBuf::from("/a"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn resolve_path_follows_a_symlink_before_the_parent_component_after_it() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = std::fs::canonicalize(dir.path())?;
        std::fs::create_dir_all(root.join("real/sub"))?;
        std::fs::create_dir(root.join("other"))?;
        std::fs::write(root.join("real/a.md"), "")?;
        std::fs::write(root.join("other/a.md"), "")?;
        std::os::unix::fs::symlink(root.join("real/sub"), root.join("other/link"))?;
        assert_eq!(resolve_path(&root.join("other/link/../a.md")), root.join("real/a.md"));
        // The operating system opens no file at a path through a missing folder.
        // So only the text of the path determines the result.
        assert_eq!(resolve_path(&root.join("missing/../real/a.md")), root.join("real/a.md"));
        assert_eq!(resolve_path(&root.join("other/link/new.md")), root.join("real/sub/new.md"));
        Ok(())
    }

    #[test]
    fn strip_verbatim_prefix_handles_drive_unc_and_device_paths() {
        assert_eq!(strip_verbatim_prefix(r"\\?\C:\proj\src\a.rs").as_deref(), Some(r"C:\proj\src\a.rs"));
        assert_eq!(strip_verbatim_prefix(r"\\?\c:\proj").as_deref(), Some(r"c:\proj"));
        assert_eq!(strip_verbatim_prefix(r"\\?\C:"), None);
        assert_eq!(strip_verbatim_prefix(r"\\?\UNC\server\share\a.rs").as_deref(), Some(r"\\server\share\a.rs"));
        assert_eq!(strip_verbatim_prefix(r"\\?\unc\server\share").as_deref(), Some(r"\\server\share"));
        assert_eq!(strip_verbatim_prefix(r"\\?\Volume{1234}\a.rs"), None);
        assert_eq!(strip_verbatim_prefix(r"C:\proj\a.rs"), None);
        assert_eq!(strip_verbatim_prefix("/a/b/c.rs"), None);
        assert_eq!(unprefixed_path(PathBuf::from(r"\\?\C:\proj\a.rs")), PathBuf::from(r"C:\proj\a.rs"));
        assert_eq!(unprefixed_path(PathBuf::from(r"\\?\UNC\server\share\a.rs")), PathBuf::from(r"\\server\share\a.rs"));
    }

    #[test]
    fn relative_posix_path_handles_windows_verbatim_drives_and_unc() {
        let windows_relative_path =
            |target: &str, base: &str| relative_posix_path_for(target, base, PathStyle::Windows);
        assert_eq!(windows_relative_path(r"\\?\C:\proj\src\a.rs", r"\\?\C:\proj"), "src/a.rs");
        assert_eq!(windows_relative_path(r"\\?\C:\proj\src\a.rs", r"C:\proj"), "src/a.rs");
        assert_eq!(windows_relative_path(r"C:\proj\src\a.rs", r"\\?\C:\proj"), "src/a.rs");
        assert_eq!(windows_relative_path(r"\\?\c:\proj\src/a.rs", r"\\?\C:\proj"), "src/a.rs");
        assert_eq!(windows_relative_path(r"\\?\C:\proj", r"\\?\C:\proj"), ".");
        assert_eq!(windows_relative_path(r"\\?\C:\other\a.rs", r"\\?\C:\proj"), "../other/a.rs");
        assert_eq!(windows_relative_path(r"\\?\C:\proj\sub\..\src\.\a.rs", r"\\?\C:\proj"), "src/a.rs");
        assert_eq!(windows_relative_path(r"\\?\C:\proj\a.rs", r"\\?\C:\"), "proj/a.rs");
        assert_eq!(windows_relative_path(r"\\?\D:\other\a.rs", r"\\?\C:\proj"), "D:/other/a.rs");
        assert_eq!(
            windows_relative_path(r"\\?\UNC\server\share\proj\src\a.rs", r"\\?\UNC\server\share\proj"),
            "src/a.rs"
        );
        assert_eq!(windows_relative_path(r"\\?\UNC\SERVER\Share\proj\src\a.rs", r"\\server\share\proj"), "src/a.rs");
        assert_eq!(windows_relative_path(r"\\?\UNC\server\share\..\a.rs", r"\\?\UNC\server\share"), "a.rs");
        assert_eq!(windows_relative_path(r"\\?\UNC\other\share\a.rs", r"\\?\C:\proj"), "//other/share/a.rs");
        assert_eq!(
            windows_relative_path(r"\\?\UNC\server\share2\a.rs", r"\\?\UNC\server\share1\proj"),
            "//server/share2/a.rs"
        );
    }

    #[cfg(unix)]
    #[test]
    fn relative_posix_path_computes_nested_sibling_and_same_paths() {
        assert_eq!(relative_posix_path(Path::new("/a/b/c.rs"), Path::new("/a")), "b/c.rs");
        assert_eq!(relative_posix_path(Path::new("//a/b/c.rs"), Path::new("/a")), "b/c.rs");
        assert_eq!(relative_posix_path(Path::new("/a/b"), Path::new("/a/b")), ".");
        assert_eq!(relative_posix_path(Path::new("/a/c/d.rs"), Path::new("/a/b")), "../c/d.rs");
        assert_eq!(relative_posix_path(Path::new("/a/b"), Path::new("/")), "a/b");
    }
}
