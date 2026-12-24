// SPDX-License-Identifier: MIT
//! This module discovers checked files, respects excludes and `.gitignore`, and formats relative display paths.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::infra::git::git_files;
use crate::infra::paths::{relative_posix_path, resolve_path};
use crate::outcome::error::{Error, Result};
use crate::project::{File, Head, Project};
use crate::text::glob::matches_any_glob;

/// This enum explains why target discovery skipped an explicitly named file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SkipReason {
    Excluded,
    Unsupported,
}

/// This is one explicitly named file path that target discovery skipped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SkippedTarget {
    pub(crate) given_path: String,
    pub(crate) reason: SkipReason,
}

/// This contains the target file keys that discovery found, and the explicit inputs that it skipped.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TargetDiscovery {
    pub(crate) paths: Vec<String>,
    pub(crate) skipped: Vec<SkippedTarget>,
}

/// Returns the facts about `key`, a file under `root`, with the head of the file on the disk.
fn file_of(root: &Path, key: &str, project: &mut Project) -> Result<File> {
    project.file(key, Head::Disk(&root.join(key)))
}

/// Reports whether `key` exists on disk under `root`, and whether Tersely reads it and its configuration includes it.
pub(crate) fn is_checkable_file(root: &Path, key: &str, project: &mut Project) -> Result<bool> {
    if !root.join(key).is_file() {
        return Ok(false);
    }
    let file = file_of(root, key, project)?;
    Ok(!matches_any_glob(key, &file.config.exclude) && file.kind.is_some())
}

/// Returns `file` relative to `root` with forward slashes.
pub(crate) fn key_of(root: &Path, file: &Path) -> String {
    relative_posix_path(file, root)
}

/// Returns the path of the file `key` under `root` relative to `current_dir`, as the output shows it.
pub(crate) fn display_path_of(root: &Path, current_dir: &Path, key: &str) -> String {
    relative_posix_path(&root.join(key), &resolve_path(current_dir))
}

/// Walks `dir` without entering a symbolic link to a folder, so the files match those of `git ls-files`.
fn walk_non_dot(dir: &Path, paths: &mut Vec<PathBuf>) -> Result<()> {
    let mut folders = Vec::new();
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).map_err(|err| Error::path_io(dir, err))? {
        let entry = entry.map_err(|err| Error::path_io(dir, err))?;
        let name = entry.file_name();
        let path = entry.path();
        let file_type = entry.file_type().map_err(|err| Error::path_io(&path, err))?;
        if file_type.is_dir() {
            if !name.to_string_lossy().starts_with('.') {
                folders.push((name, path));
            }
        } else if file_type.is_file() || (file_type.is_symlink() && path.is_file()) {
            files.push((name, path));
        }
    }
    files.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    folders.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    paths.extend(files.into_iter().map(|(_, path)| path));
    for (_, subdir) in folders {
        walk_non_dot(&subdir, paths)?;
    }
    Ok(())
}

fn files_under(root: &Path, is_in_git: bool, folder: &Path) -> Result<Vec<PathBuf>> {
    let resolved_root = resolve_path(root);
    let resolved_folder = resolve_path(folder);
    if is_in_git && resolved_folder.starts_with(&resolved_root) {
        let subpath = key_of(&resolved_root, &resolved_folder);
        let subpaths: &[&str] = if subpath == "." { &[] } else { &[subpath.as_str()] };
        let git_paths = git_files(&resolved_root, subpaths)?;
        return Ok(git_paths.into_iter().map(|name| resolved_root.join(name)).collect());
    }
    let mut paths = Vec::new();
    walk_non_dot(&resolved_folder, &mut paths)?;
    Ok(paths)
}

/// Discovers target file keys from `given` paths and records skipped explicit files without printing.
pub(crate) fn targets(
    root: &Path,
    current_dir: &Path,
    is_in_git: bool,
    given: &[String],
    project: &mut Project,
) -> Result<TargetDiscovery> {
    let resolved_root = resolve_path(root);
    let mut discovery = TargetDiscovery::default();
    let mut seen = HashSet::new();
    let default_paths = vec![".".to_string()];
    let given_paths = if given.is_empty() { &default_paths } else { given };

    for given_path in given_paths {
        let path = current_dir.join(given_path);
        if path.is_dir() {
            for disk_path in files_under(&resolved_root, is_in_git, &path)? {
                let key = key_of(&resolved_root, &disk_path);
                let file = file_of(&resolved_root, &key, project)?;
                if file.kind.is_some() && !matches_any_glob(&key, &file.config.exclude) && seen.insert(key.clone()) {
                    discovery.paths.push(key);
                }
            }
        } else if path.is_file() {
            let key = key_of(&resolved_root, &resolve_path(&path));
            let file = file_of(&resolved_root, &key, project)?;
            if matches_any_glob(&key, &file.config.exclude) {
                discovery.skipped.push(SkippedTarget { given_path: given_path.clone(), reason: SkipReason::Excluded });
            } else if file.kind.is_none() {
                discovery
                    .skipped
                    .push(SkippedTarget { given_path: given_path.clone(), reason: SkipReason::Unsupported });
            } else if seen.insert(key.clone()) {
                discovery.paths.push(key);
            }
        } else {
            return Err(Error::path_not_found(given_path));
        }
    }
    Ok(discovery)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::config::Config;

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
        let config = Config { exclude: vec!["skip.py".to_string()], ..Config::default() };
        let discovery = targets(&root, &root, false, &given, &mut Project::new(root.clone(), Some(config)))?;
        assert_eq!(discovery.paths, vec!["keep.py".to_string()]);
        assert_eq!(
            discovery.skipped,
            vec![
                SkippedTarget { given_path: given[1].clone(), reason: SkipReason::Excluded },
                SkippedTarget { given_path: given[2].clone(), reason: SkipReason::Unsupported },
            ]
        );
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_directory_read_names_the_directory() -> std::result::Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir()?;
        let root = resolve_path(dir.path());
        let locked_dir = root.join("locked");
        fs::create_dir(&locked_dir)?;
        fs::set_permissions(&locked_dir, fs::Permissions::from_mode(0o000))?;
        let result = files_under(&root, false, &root);
        let is_denied = fs::read_dir(&locked_dir).is_err();
        fs::set_permissions(&locked_dir, fs::Permissions::from_mode(0o755))?;
        if is_denied {
            let err = result.err().ok_or("expected a read error")?;
            assert!(err.to_string().contains("locked"), "{err}");
        }
        Ok(())
    }
}
