// SPDX-License-Identifier: MIT
//! This test checks that the generated files of the repository match their sources.
//!
//! `.claude/skills`, `.claude/agents`, `.agents/skills` and `.agents/agents` are what `tersely init` writes from `ai/`.
//! Claude Code and Antigravity read them in this repository, so git tracks them.
//! With `UPDATE_GENERATED=1`, the test writes the generated files instead, and deletes each file that no source
//! produces.

use std::collections::BTreeMap;
use std::env;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

const GENERATED_ROOTS: [&str; 4] = [".claude/skills", ".claude/agents", ".agents/skills", ".agents/agents"];

fn repository_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Collects each file under `dir` into `files`, by its path relative to `base`.
fn collect_files_under(base: &Path, dir: &Path, files: &mut Vec<PathBuf>) -> TestResult {
    if !dir.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            collect_files_under(base, &path, files)?;
        } else {
            files.push(path.strip_prefix(base)?.to_path_buf());
        }
    }
    Ok(())
}

/// Returns the text of each generated file from its source, by its path relative to the repository.
fn expected_text_by_path() -> TestResult<BTreeMap<PathBuf, String>> {
    let temp_dir = tempfile::tempdir()?;
    let output = Command::new(env!("CARGO_BIN_EXE_tersely")).arg("init").arg("--dir").arg(temp_dir.path()).output()?;
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let mut generated_paths = Vec::new();
    for generated_root in GENERATED_ROOTS {
        collect_files_under(temp_dir.path(), &temp_dir.path().join(generated_root), &mut generated_paths)?;
    }
    let mut expected_text_by_path = BTreeMap::new();
    for relative_path in generated_paths {
        let text = fs::read_to_string(temp_dir.path().join(&relative_path))?;
        expected_text_by_path.insert(relative_path, text);
    }
    Ok(expected_text_by_path)
}

#[test]
fn generated_files_match_their_sources() -> TestResult {
    let root = repository_root();
    let expected_text_by_path = expected_text_by_path()?;
    let should_update = env::var_os("UPDATE_GENERATED").is_some_and(|value| value == "1");
    let mut stale_paths = Vec::new();
    for (relative_path, text) in &expected_text_by_path {
        let path = root.join(relative_path);
        if fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            stale_paths.push(relative_path.clone());
            if should_update {
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(&path, text)?;
            }
        }
    }
    let mut present_paths = Vec::new();
    for generated_root in GENERATED_ROOTS {
        collect_files_under(&root, &root.join(generated_root), &mut present_paths)?;
    }
    let extra_paths: Vec<PathBuf> =
        present_paths.into_iter().filter(|relative_path| !expected_text_by_path.contains_key(relative_path)).collect();
    if should_update {
        for relative_path in &extra_paths {
            fs::remove_file(root.join(relative_path))?;
        }
        return Ok(());
    }
    assert!(
        stale_paths.is_empty() && extra_paths.is_empty(),
        "out of sync: {stale_paths:?}, unexpected: {extra_paths:?}; run `UPDATE_GENERATED=1 cargo test --test sync`"
    );
    Ok(())
}
