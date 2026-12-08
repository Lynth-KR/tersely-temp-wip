// SPDX-License-Identifier: MIT
//! This module caches the Vale style rules and stages the `.vale.ini` of each project in a temporary place.

use std::collections::BTreeMap;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use crate::assets::VALE_RULE_FILES;
use crate::error::{Error, Result};

/// Makes the error of a step that failed, as `failed to <what>: <cause>`.
fn failed<E: std::fmt::Display>(what: impl std::fmt::Display) -> impl FnOnce(E) -> Error {
    move |err| Error::vale(format!("failed to {what}: {err}"))
}

const VALE_VERSION: &str = "3.29.0";

/// Returns the folder that holds the cache of the Vale rules.
///
/// The folder is never relative, so the cache never lands in the folder that Tersely checks.
fn vale_cache_dir() -> PathBuf {
    let var = |name| env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute());
    cache_dir_in(var("XDG_CACHE_HOME"), var("LOCALAPPDATA"), env::home_dir(), cfg!(windows))
        .join("tersely")
        .join("vale")
        .join(VALE_VERSION)
}

/// Picks the base of the cache.
/// The order is the XDG folder, `LOCALAPPDATA` on Windows, the home folder, and the temporary folder.
fn cache_dir_in(
    xdg: Option<PathBuf>,
    local_app_data: Option<PathBuf>,
    home: Option<PathBuf>,
    windows: bool,
) -> PathBuf {
    let local_app_data = local_app_data.filter(|_| windows);
    xdg.or(local_app_data)
        .or_else(|| home.filter(|path| path.is_absolute()).map(|path| path.join(".cache")))
        .unwrap_or_else(env::temp_dir)
}

/// Hashes `bytes` with 64-bit FNV-1a, which gives the same value on every platform and Rust version.
fn fnv1a(hash: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(hash, |hash, &byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}

/// Returns the stamp of the embedded rule files as a hex string.
fn rules_digest() -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325;
    for (name, content) in VALE_RULE_FILES {
        hash = fnv1a(hash, name.as_bytes());
        hash = fnv1a(hash, b"\0");
        hash = fnv1a(hash, content.as_bytes());
    }
    format!("{hash:016x}")
}

/// Ensures the embedded Vale rules are unpacked in the cache and returns `StylesPath`.
pub(crate) fn prepare_vale_styles() -> Result<PathBuf> {
    prepare_styles_in(&vale_cache_dir(), &rules_digest(), VALE_RULE_FILES)
}

/// Unpacks `files` as the style `Tersely` under `cache` and returns `StylesPath`.
///
/// Each stamp has its own `StylesPath`, which appears whole by one rename and never changes after.
/// So two versions of Tersely that run at the same time never see each other's rules or a folder half written.
fn prepare_styles_in(cache: &Path, digest: &str, files: &[(&str, &str)]) -> Result<PathBuf> {
    let styles = cache.join("styles").join(digest);
    if styles.is_dir() {
        return Ok(styles);
    }
    let parent = cache.join("styles");
    fs::create_dir_all(&parent).map_err(failed(format!("create {}", parent.display())))?;
    let staged = tempfile::Builder::new().prefix(".new-").tempdir_in(&parent).map_err(failed("stage Vale rules"))?;
    let rules = staged.path().join("Tersely");
    fs::create_dir(&rules).map_err(failed("create the style Tersely"))?;
    for (name, content) in files {
        fs::write(rules.join(name), content).map_err(failed(format!("write rule {name}")))?;
    }
    if let Err(err) = fs::rename(staged.path(), &styles)
        && !styles.is_dir()
    {
        return Err(failed(format!("move the Vale rules to {}", styles.display()))(err));
    }
    Ok(styles)
}

fn terms_rule(terms: &BTreeMap<String, Vec<String>>) -> Result<String> {
    let mut out = String::from(
        "extends: substitution\n\
         message: \"Use the term of the project, '%s', in place of '%s'.\"\n\
         level: warning\nignorecase: true\nnonword: true\nswap:\n",
    );
    for (term, others) in terms {
        for other in others {
            let pattern = format!(r"\b{}\b", regex::escape(other));
            let pat_json = serde_json::to_string(&pattern).map_err(failed("encode term pattern"))?;
            let term_json = serde_json::to_string(term).map_err(failed("encode term"))?;
            let _ = writeln!(out, "  {pat_json}: {term_json}");
        }
    }
    Ok(out)
}

fn vale_config(styles: &Path) -> String {
    format!("StylesPath = {}\nMinAlertLevel = suggestion\n\n[*.md]\nBasedOnStyles = Tersely\n", styles.display())
}

/// Writes a temporary `.vale.ini` (and `Terms.yml` when needed) and returns the tempdir and config path.
pub(super) fn stage_vale_config(
    styles: &Path,
    terms: &BTreeMap<String, Vec<String>>,
) -> Result<(tempfile::TempDir, PathBuf)> {
    let tmp = tempfile::Builder::new().prefix("tersely-vale-").tempdir().map_err(failed("create Vale tempdir"))?;
    let active_styles = if terms.is_empty() {
        styles.to_path_buf()
    } else {
        let local_styles = tmp.path().join("styles");
        let local_tersely = local_styles.join("Tersely");
        fs::create_dir_all(&local_tersely).map_err(failed("create terms dir"))?;
        let src_tersely = styles.join("Tersely");
        for entry in fs::read_dir(&src_tersely).map_err(failed("read styles"))? {
            let entry = entry.map_err(failed("read style entry"))?;
            let path = entry.path();
            if path.is_file() {
                fs::copy(&path, local_tersely.join(entry.file_name())).map_err(failed("copy style file"))?;
            }
        }
        fs::write(local_tersely.join("Terms.yml"), terms_rule(terms)?).map_err(failed("write Terms.yml"))?;
        local_styles
    };

    let ini_path = tmp.path().join(".vale.ini");
    fs::write(&ini_path, vale_config(&active_styles)).map_err(failed("write .vale.ini"))?;
    Ok((tmp, ini_path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stamp_is_a_64_bit_fnv_1a_in_hex() {
        const BASIS: u64 = 0xcbf2_9ce4_8422_2325;
        assert_eq!(fnv1a(BASIS, b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(BASIS, b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a(BASIS, b"foobar"), 0x8594_4171_f739_67e8);
        let stamp = rules_digest();
        assert_eq!(stamp.len(), 16);
        assert!(stamp.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }

    fn abs(path: &str) -> PathBuf {
        env::temp_dir().join(path)
    }

    #[test]
    fn the_cache_base_follows_xdg_then_local_app_data_then_home_then_the_temporary_folder() {
        let (xdg, local, home) = (Some(abs("xdg")), Some(abs("local")), Some(abs("home")));
        assert_eq!(cache_dir_in(xdg.clone(), local.clone(), home.clone(), true), env::temp_dir().join("xdg"));
        assert_eq!(cache_dir_in(None, local.clone(), home.clone(), true), env::temp_dir().join("local"));
        assert_eq!(cache_dir_in(None, local.clone(), home.clone(), false), env::temp_dir().join("home/.cache"));
        assert_eq!(cache_dir_in(None, None, None, true), env::temp_dir());
        assert_eq!(cache_dir_in(None, None, Some(PathBuf::from("relative")), false), env::temp_dir());
    }

    #[test]
    fn a_styles_path_keeps_its_rules_when_another_version_prepares_the_cache()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let cache = tempfile::tempdir()?;
        let old = prepare_styles_in(cache.path(), "old", &[("Rule.yml", "old rule")])?;
        let new = prepare_styles_in(cache.path(), "new", &[("Rule.yml", "new rule")])?;
        assert_eq!(fs::read_to_string(old.join("Tersely/Rule.yml"))?, "old rule");
        assert_eq!(fs::read_to_string(new.join("Tersely/Rule.yml"))?, "new rule");
        assert_eq!(prepare_styles_in(cache.path(), "old", &[("Rule.yml", "old rule")])?, old);
        Ok(())
    }
}
