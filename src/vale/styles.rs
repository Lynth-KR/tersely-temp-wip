// SPDX-License-Identifier: MIT
//! Manages cached Vale style rules and temporary per-project `.vale.ini` staging.

use std::collections::BTreeMap;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::assets::VALE_RULE_FILES;
use crate::error::{Error, Result};

const VALE_VERSION: &str = "3.29.0";

fn vale_cache_dir() -> PathBuf {
    let base = env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()).map_or_else(
        || {
            let home = env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from);
            home.join(".cache")
        },
        PathBuf::from,
    );
    base.join("tersely").join("vale").join(VALE_VERSION)
}

fn rules_digest() -> String {
    let mut hasher = Sha256::new();
    for (name, content) in VALE_RULE_FILES {
        hasher.update(name.as_bytes());
        hasher.update(b"\0");
        hasher.update(content.as_bytes());
    }
    let bytes = hasher.finalize();
    let mut hex = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

/// Ensures the embedded Vale rules are unpacked in the cache and returns `StylesPath`.
pub(crate) fn prepare_vale_styles() -> Result<PathBuf> {
    let styles = vale_cache_dir().join("styles");
    fs::create_dir_all(&styles).map_err(|err| Error::vale(format!("failed to create {}: {err}", styles.display())))?;
    let rules = styles.join("Tersely");
    let digest = rules_digest();
    let stamp = rules.join(".digest");
    if stamp.is_file()
        && let Ok(existing) = fs::read_to_string(&stamp)
        && existing == digest
    {
        return Ok(styles);
    }
    let staged = tempfile::Builder::new()
        .prefix(".Tersely-new-")
        .tempdir_in(&styles)
        .map_err(|err| Error::vale(format!("failed to stage Vale rules: {err}")))?;
    for (name, content) in VALE_RULE_FILES {
        fs::write(staged.path().join(name), content)
            .map_err(|err| Error::vale(format!("failed to write rule {name}: {err}")))?;
    }
    fs::write(staged.path().join(".digest"), &digest)
        .map_err(|err| Error::vale(format!("failed to write rule digest: {err}")))?;

    let retired = tempfile::Builder::new()
        .prefix(".Tersely-old-")
        .tempdir_in(&styles)
        .map_err(|err| Error::vale(format!("failed to create retire dir: {err}")))?;
    let _ = fs::rename(&rules, retired.path().join("Tersely"));
    let staged_path = staged.keep();
    if fs::rename(&staged_path, &rules).is_err() {
        let _ = fs::remove_dir_all(&staged_path);
    }
    Ok(styles)
}

fn escape_regex_literal(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if matches!(
            ch,
            '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$' | '#' | '&' | '-' | '~'
        ) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn terms_rule(terms: &BTreeMap<String, Vec<String>>) -> Result<String> {
    let mut out = String::from(
        "extends: substitution\n\
         message: \"Use the term of the project, '%s', in place of '%s'.\"\n\
         level: warning\nignorecase: true\nnonword: true\nswap:\n",
    );
    for (term, others) in terms {
        for other in others {
            let pattern = format!(r"\b{}\b", escape_regex_literal(other));
            let pat_json = serde_json::to_string(&pattern)
                .map_err(|err| Error::vale(format!("failed to encode term pattern: {err}")))?;
            let term_json =
                serde_json::to_string(term).map_err(|err| Error::vale(format!("failed to encode term: {err}")))?;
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
    let tmp = tempfile::Builder::new()
        .prefix("tersely-vale-")
        .tempdir()
        .map_err(|err| Error::vale(format!("failed to create Vale tempdir: {err}")))?;
    let active_styles = if terms.is_empty() {
        styles.to_path_buf()
    } else {
        let local_styles = tmp.path().join("styles");
        let local_tersely = local_styles.join("Tersely");
        fs::create_dir_all(&local_tersely).map_err(|err| Error::vale(format!("failed to create terms dir: {err}")))?;
        let src_tersely = styles.join("Tersely");
        for entry in fs::read_dir(&src_tersely).map_err(|err| Error::vale(format!("failed to read styles: {err}")))? {
            let entry = entry.map_err(|err| Error::vale(format!("failed to read style entry: {err}")))?;
            let path = entry.path();
            if path.is_file() {
                fs::copy(&path, local_tersely.join(entry.file_name()))
                    .map_err(|err| Error::vale(format!("failed to copy style file: {err}")))?;
            }
        }
        fs::write(local_tersely.join("Terms.yml"), terms_rule(terms)?)
            .map_err(|err| Error::vale(format!("failed to write Terms.yml: {err}")))?;
        local_styles
    };

    let ini_path = tmp.path().join(".vale.ini");
    fs::write(&ini_path, vale_config(&active_styles))
        .map_err(|err| Error::vale(format!("failed to write .vale.ini: {err}")))?;
    Ok((tmp, ini_path))
}
