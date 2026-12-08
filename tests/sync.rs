// SPDX-License-Identifier: MIT
//! Checks that the generated files of the repository match their sources.
//!
//! `.claude/skills` and `.claude/agents` are what `tersely init` writes from `ai/`.
//! The plugin reads them from the repository, so git tracks them.
//! `.claude-plugin/plugin.json` carries the version of the crate and the list of agents.
//! With `UPDATE_GENERATED=1`, the test writes the generated files instead, and deletes each file that no source makes.

use std::collections::BTreeMap;
use std::env;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use regex::Regex;

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

const GENERATED_ROOTS: [&str; 2] = [".claude/skills", ".claude/agents"];
const PLUGIN: &str = ".claude-plugin/plugin.json";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Returns each file under `dir`, by its path relative to `base`.
fn files_under(base: &Path, dir: &Path, out: &mut Vec<PathBuf>) -> TestResult {
    if !dir.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            files_under(base, &path, out)?;
        } else {
            out.push(path.strip_prefix(base)?.to_path_buf());
        }
    }
    Ok(())
}

/// Returns `text` with its `version` and `agents` fields replaced, and every other byte kept.
fn plugin_manifest(text: &str, version: &str, agents: &[String]) -> TestResult<String> {
    // The list keeps a space after each comma, as the manifest has it.
    let listed: Vec<String> = agents.iter().map(serde_json::to_string).collect::<Result<_, _>>()?;
    let fields = [
        (r#"("version"\s*:\s*)"[^"]*""#, serde_json::to_string(version)?),
        (r#"("agents"\s*:\s*)\[[^\]]*\]"#, format!("[{}]", listed.join(", "))),
    ];
    let mut text = text.to_string();
    for (pattern, value) in fields {
        let re = Regex::new(pattern)?;
        let caps = re.captures(&text).ok_or_else(|| format!("{PLUGIN} has no field for {pattern}"))?;
        let whole = caps.get(0).ok_or("no match")?;
        let replaced = format!("{}{}{value}{}", &text[..whole.start()], &caps[1], &text[whole.end()..]);
        text = replaced;
    }
    Ok(text)
}

/// Returns the text of each generated file from its source, by its path relative to the repository.
fn expected_files() -> TestResult<BTreeMap<PathBuf, String>> {
    let tmp = tempfile::tempdir()?;
    let status = Command::new(env!("CARGO_BIN_EXE_tersely")).arg("init").arg("--dir").arg(tmp.path()).output()?;
    assert!(status.status.success(), "{}", String::from_utf8_lossy(&status.stderr));
    let mut generated = Vec::new();
    for dir in GENERATED_ROOTS {
        files_under(tmp.path(), &tmp.path().join(dir), &mut generated)?;
    }
    let mut expected = BTreeMap::new();
    let mut agents = Vec::new();
    for rel in generated {
        if rel.starts_with(".claude/agents") {
            agents.push(format!("./{}", rel.to_str().ok_or("a path is not UTF-8")?));
        }
        expected.insert(rel.clone(), fs::read_to_string(tmp.path().join(&rel))?);
    }
    agents.sort();
    let plugin = fs::read_to_string(root().join(PLUGIN))?;
    expected.insert(PathBuf::from(PLUGIN), plugin_manifest(&plugin, env!("CARGO_PKG_VERSION"), &agents)?);
    Ok(expected)
}

#[test]
fn generated_files_match_their_sources() -> TestResult {
    let root = root();
    let expected = expected_files()?;
    let update = env::var_os("UPDATE_GENERATED").is_some_and(|value| value == "1");
    let mut stale = Vec::new();
    for (rel, text) in &expected {
        let path = root.join(rel);
        if fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            stale.push(rel.clone());
            if update {
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(&path, text)?;
            }
        }
    }
    let mut present = Vec::new();
    for dir in GENERATED_ROOTS {
        files_under(&root, &root.join(dir), &mut present)?;
    }
    let extra: Vec<PathBuf> = present.into_iter().filter(|rel| !expected.contains_key(rel)).collect();
    if update {
        for rel in &extra {
            fs::remove_file(root.join(rel))?;
        }
        return Ok(());
    }
    assert!(
        stale.is_empty() && extra.is_empty(),
        "out of sync: {stale:?}, unexpected: {extra:?}; run `UPDATE_GENERATED=1 cargo test --test sync`"
    );
    Ok(())
}

#[test]
fn plugin_manifest_keeps_the_other_bytes() -> TestResult {
    let text = "{\n  \"version\": \"0.0.1\",\n  \"x\": 1,\n  \"agents\": [\"a\"]\n}\n";
    let agents = ["./b.md".to_string(), "./c.md".to_string()];
    assert_eq!(
        plugin_manifest(text, "9.9.9", &agents)?,
        "{\n  \"version\": \"9.9.9\",\n  \"x\": 1,\n  \"agents\": [\"./b.md\", \"./c.md\"]\n}\n"
    );
    assert!(plugin_manifest("{}", "1", &agents).is_err());
    Ok(())
}
