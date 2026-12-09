// SPDX-License-Identifier: MIT
//! Discovers checked files, respects excludes and `.gitignore`, and formats relative display paths.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::config::Config;
use crate::error::{Error, Result};
use crate::extract::comments::extract::readable;
use crate::extract::markdown;
use crate::git::git_files;
use crate::paths::{kind_path, matches, relative_posix, resolve_path};

/// Explains why target discovery skipped an explicitly named file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SkipReason {
    Excluded,
    Unsupported,
}

/// One explicitly named file path skipped by target discovery.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SkippedTarget {
    pub(crate) raw: String,
    pub(crate) reason: SkipReason,
}

/// Discovered target file keys paired with skipped explicit inputs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TargetDiscovery {
    pub(crate) paths: Vec<String>,
    pub(crate) skipped: Vec<SkippedTarget>,
}

/// Reports whether Tersely reads `path` as code comments or as a document after applying `extensions`.
pub(crate) fn supported(path: &str, extensions: &BTreeMap<String, String>) -> bool {
    let kind = kind_path(path, extensions);
    readable(&kind) || markdown::is_document(&kind)
}

/// Reports whether `key` exists on disk under `root` and is readable and not excluded under `settings`.
pub(crate) fn is_checkable_file(root: &Path, key: &str, settings: &Config) -> bool {
    root.join(key).is_file() && !matches(key, &settings.exclude) && supported(key, &settings.extensions)
}

/// Returns `file` relative to `root` with forward slashes.
pub(crate) fn key_of(root: &Path, file: &Path) -> String {
    relative_posix(file, root)
}

/// Returns `key` relative to the current working directory for display.
pub(crate) fn shown_path(root: &Path, key: &str) -> String {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    relative_posix(&root.join(key), &resolve_path(&cwd))
}

/// Walks `dir` without entering a symbolic link to a folder, so the files match those of `git ls-files`.
fn walk_non_dot(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let mut folders = Vec::new();
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).map_err(|err| Error::path_io(dir, err))? {
        let entry = entry.map_err(|err| Error::path_io(dir, err))?;
        let name = entry.file_name();
        let path = entry.path();
        let kind = entry.file_type().map_err(|err| Error::path_io(&path, err))?;
        if kind.is_dir() {
            if !name.to_string_lossy().starts_with('.') {
                folders.push((name, path));
            }
        } else if kind.is_file() || (kind.is_symlink() && path.is_file()) {
            files.push((name, path));
        }
    }
    files.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    folders.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    out.extend(files.into_iter().map(|(_, p)| p));
    for (_, sub) in folders {
        walk_non_dot(&sub, out)?;
    }
    Ok(())
}

fn files_under(root: &Path, in_git: bool, folder: &Path) -> Result<Vec<PathBuf>> {
    let root_resolved = resolve_path(root);
    let folder_resolved = resolve_path(folder);
    if in_git && folder_resolved.starts_with(&root_resolved) {
        let sub = key_of(&root_resolved, &folder_resolved);
        let subpaths: &[&str] = if sub == "." { &[] } else { &[sub.as_str()] };
        let listed = git_files(&root_resolved, subpaths)?;
        return Ok(listed.into_iter().map(|name| root_resolved.join(name)).collect());
    }
    let mut found = Vec::new();
    walk_non_dot(&folder_resolved, &mut found)?;
    Ok(found)
}

/// Discovers target file keys from `given` paths and records skipped explicit files without printing.
pub(crate) fn targets<F>(root: &Path, in_git: bool, given: &[String], config_of: &mut F) -> Result<TargetDiscovery>
where
    F: FnMut(&str) -> Result<Arc<Config>>,
{
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let root_resolved = resolve_path(root);
    let mut result = TargetDiscovery::default();
    let mut seen = HashSet::new();
    let default_paths = vec![".".to_string()];
    let raw_list = if given.is_empty() { &default_paths } else { given };

    for raw in raw_list {
        let path = if Path::new(raw).is_absolute() { PathBuf::from(raw) } else { cwd.join(raw) };
        if path.is_dir() {
            for file in files_under(&root_resolved, in_git, &path)? {
                let key = key_of(&root_resolved, &file);
                let cfg = config_of(&key)?;
                if supported(&key, &cfg.extensions) && !matches(&key, &cfg.exclude) && seen.insert(key.clone()) {
                    result.paths.push(key);
                }
            }
        } else if path.is_file() {
            let key = key_of(&root_resolved, &resolve_path(&path));
            let cfg = config_of(&key)?;
            if matches(&key, &cfg.exclude) {
                result.skipped.push(SkippedTarget { raw: raw.clone(), reason: SkipReason::Excluded });
            } else if !supported(&key, &cfg.extensions) {
                result.skipped.push(SkippedTarget { raw: raw.clone(), reason: SkipReason::Unsupported });
            } else if seen.insert(key.clone()) {
                result.paths.push(key);
            }
        } else {
            return Err(Error::path_not_found(raw));
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_records_excluded_and_unsupported_files() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = resolve_path(dir.path());
        fs::write(root.join("keep.py"), "# Good.\n")?;
        fs::write(root.join("skip.py"), "# Bad.\n")?;
        fs::write(root.join("data.bin"), "binary\n")?;
        let given = vec![
            root.join("keep.py").display().to_string(),
            root.join("skip.py").display().to_string(),
            root.join("data.bin").display().to_string(),
        ];
        let cfg = Arc::new(Config { exclude: vec!["skip.py".to_string()], ..Config::default() });
        let discovered = targets(&root, false, &given, &mut |_| Ok(Arc::clone(&cfg)))?;
        assert_eq!(discovered.paths, vec!["keep.py".to_string()]);
        assert_eq!(
            discovered.skipped,
            vec![
                SkippedTarget { raw: given[1].clone(), reason: SkipReason::Excluded },
                SkippedTarget { raw: given[2].clone(), reason: SkipReason::Unsupported },
            ]
        );
        Ok(())
    }

    #[test]
    fn a_failed_directory_read_names_the_directory() -> std::result::Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir()?;
        let root = resolve_path(dir.path());
        let locked = root.join("locked");
        fs::create_dir(&locked)?;
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000))?;
        let result = files_under(&root, false, &root);
        let denied = fs::read_dir(&locked).is_err();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755))?;
        if denied {
            let err = result.err().ok_or("expected a read error")?;
            assert!(err.to_string().contains("locked"), "{err}");
        }
        Ok(())
    }
}
