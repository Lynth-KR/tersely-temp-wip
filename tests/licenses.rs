// SPDX-License-Identifier: MIT
//! This test checks that `THIRD-PARTY-LICENSES.txt` contains the license of each linked Rust crate and of each ported
//! tool or data set.
//!
//! The wheels and the sdist contain the file (`license-files` in `pyproject.toml`).
//! The test needs `cargo-about`, so it runs only when asked: `cargo test --test licenses -- --ignored`.
//! With `UPDATE_GENERATED=1`, the test writes the file instead.
//!
//! `tests/licenses/ports.toml` names each port, and it is the source of the section "Ported code".
//! The other tests need no tool.
//! They check that `REUSE.toml`, the SPDX line of each ported file and `LICENSES/` agree with `ports.toml`.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::error::Error;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use serde::Deserialize;

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

const OUTPUT: &str = "THIRD-PARTY-LICENSES.txt";
const SEPARATOR: &str = "===============================================================================";

fn repository_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn run(command: &mut Command) -> TestResult<String> {
    let output = command.output()?;
    if !output.status.success() {
        return Err(format!("{command:?} failed: {}", String::from_utf8_lossy(&output.stderr)).into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

/// Returns the license sections of the Rust crates, which `cargo-about` gathers.
fn rust_licenses() -> TestResult<String> {
    let dir = repository_root().join("tests/licenses");
    run(Command::new(env!("CARGO"))
        .args(["about", "generate", "--locked", "-c"])
        .arg(dir.join("about.toml"))
        .arg(dir.join("about.hbs"))
        .current_dir(repository_root()))
}

/// A `Port` is one project whose code, rules or word lists Tersely ports, as `tests/licenses/ports.toml` names it.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Port {
    name: String,
    version: String,
    url: String,
    /// This field records the license of the upstream, or `None` for the public domain.
    spdx: Option<String>,
    /// This field records the `LicenseRef-` identifier of a public domain upstream, whose text is in `LICENSES/`.
    reuse_license: Option<String>,
    copyright: Vec<String>,
    upstream: Vec<String>,
    files: Vec<String>,
    /// The license text of the upstream is a file of `tests/licenses/ports/`.
    text: String,
    /// The NOTICE text of the upstream is a file of `tests/licenses/ports/`.
    notice: Option<String>,
    /// The license text of the upstream refers to these license texts of `LICENSES/`.
    #[serde(default)]
    extra_texts: Vec<String>,
}

#[derive(Deserialize)]
struct Ports {
    port: Vec<Port>,
}

fn ports() -> TestResult<Vec<Port>> {
    let file = fs::read_to_string(repository_root().join("tests/licenses/ports.toml"))?;
    Ok(toml::from_str::<Ports>(&file)?.port)
}

/// Returns the license section of each port, which `tests/licenses/ports.toml` names.
fn ported_licenses() -> TestResult<String> {
    let mut text = format!(
        "\n{SEPARATOR}\n\nPorted code\n\n\
         Tersely ports the code, the rules, the tables and the word lists of the tools below.\n\
         Each section names the tool, its version, the files that Tersely ports, the files of Tersely that hold the port,\n\
         and the license of the tool.\n"
    );
    let dir = repository_root().join("tests/licenses/ports");
    for port in ports()? {
        let license = port.spdx.as_deref().unwrap_or("public domain");
        write!(text, "\n{SEPARATOR}\n\n{} {} ({license})\n\nSource: {}\n", port.name, port.version, port.url)?;
        if !port.copyright.is_empty() {
            writeln!(text, "Copyright: {}", port.copyright.join("; "))?;
        }
        for (title, files) in [("Ported from", &port.upstream), ("Tersely files", &port.files)] {
            writeln!(text, "{title}:")?;
            for file in files {
                writeln!(text, "  - {file}")?;
            }
        }
        write!(text, "\n{}\n", fs::read_to_string(dir.join(&port.text))?)?;
        if let Some(notice) = &port.notice {
            write!(text, "\nNOTICE of {}\n\n{}\n", port.name, fs::read_to_string(dir.join(notice))?)?;
        }
        for extra in &port.extra_texts {
            write!(text, "\n{extra}\n\n{}\n", fs::read_to_string(repository_root().join(extra))?)?;
        }
    }
    Ok(text)
}

/// Returns the SPDX identifiers of the license `expression`, without the operators.
fn license_ids(expression: &str) -> BTreeSet<&str> {
    expression
        .split(|ch: char| ch.is_whitespace() || ch == '(' || ch == ')')
        .filter(|word| !word.is_empty() && !matches!(*word, "AND" | "OR" | "WITH"))
        .collect()
}

/// Returns the strings of `value`, which is a string or an array of strings in `REUSE.toml`.
fn strings(value: Option<&toml::Value>) -> Vec<String> {
    match value {
        Some(toml::Value::String(single)) => vec![single.clone()],
        Some(toml::Value::Array(items)) => items.iter().filter_map(|item| item.as_str().map(str::to_string)).collect(),
        _ => Vec::new(),
    }
}

#[test]
fn ported_files_say_what_ports_toml_says() -> TestResult {
    let root = repository_root();
    let dir = root.join("tests/licenses/ports");
    let mut ports_by_file: BTreeMap<String, Vec<Port>> = BTreeMap::new();
    for port in ports()? {
        assert!(!port.upstream.is_empty(), "{} names no upstream file", port.name);
        for text in std::iter::once(&port.text).chain(port.notice.as_ref()) {
            assert!(dir.join(text).is_file(), "{}: no text {text}", port.name);
        }
        for extra in &port.extra_texts {
            assert!(root.join(extra).is_file(), "{}: no text {extra}", port.name);
        }
        for file in &port.files {
            ports_by_file.entry(file.clone()).or_default().push(port.clone());
        }
    }
    let reuse: toml::Table = fs::read_to_string(root.join("REUSE.toml"))?.parse()?;
    let annotations = reuse["annotations"].as_array().ok_or("REUSE.toml has no annotations")?;
    // The texts of the upstream retain the license and the copyright of the upstream, not those of Tersely.
    for port in ports_by_file.values().flatten() {
        let license = port.spdx.as_deref().or(port.reuse_license.as_deref()).ok_or("a port has no license")?;
        let holders: BTreeSet<String> = if port.copyright.is_empty() {
            BTreeSet::from(["NONE".to_string()])
        } else {
            port.copyright.iter().cloned().collect()
        };
        for text in std::iter::once(&port.text).chain(port.notice.as_ref()) {
            let file = format!("tests/licenses/ports/{text}");
            let annotation = annotations
                .iter()
                .rev()
                .find(|annotation| strings(annotation.get("path")).contains(&file))
                .ok_or_else(|| format!("REUSE.toml has no annotation of {file}"))?;
            assert_eq!(
                annotation["SPDX-License-Identifier"].as_str(),
                Some(license),
                "REUSE.toml: the license of {file}"
            );
            let actual_holders: BTreeSet<String> =
                strings(annotation.get("SPDX-FileCopyrightText")).into_iter().collect();
            assert_eq!(actual_holders, holders, "REUSE.toml: the copyright of {file}");
            for id in license_ids(license) {
                assert!(root.join(format!("LICENSES/{id}.txt")).is_file(), "LICENSES/{id}.txt is missing for {file}");
            }
        }
    }
    for (file, ports) in &ports_by_file {
        // The license of a file is the license of Tersely and then each license of an upstream, once.
        let mut expressions = vec!["MIT".to_string()];
        let mut holders = BTreeSet::from(["2026 Lynth-KR".to_string()]);
        for port in ports {
            if let Some(spdx) = port.spdx.as_deref().filter(|spdx| !expressions.iter().any(|known| known == spdx)) {
                expressions.push(if spdx.contains(" OR ") { format!("({spdx})") } else { spdx.to_string() });
            }
            holders.extend(port.copyright.iter().cloned());
            // Under section 4(b) of the Apache License 2.0, a changed file must state that it changed.
            // This test also requires the name of the crate in that statement.
            let spdx = port.spdx.as_deref().unwrap_or_default();
            if spdx.starts_with("Apache-2.0") && !spdx.contains(" OR ") {
                assert!(fs::read_to_string(root.join(file))?.contains("Tersely changed"), "{file} says no change");
            }
        }
        let expected = expressions.join(" AND ");
        // The last annotation that matches a file applies, as `precedence = "override"` defines it.
        let annotation = annotations
            .iter()
            .rev()
            .find(|annotation| strings(annotation.get("path")).contains(file))
            .ok_or_else(|| format!("REUSE.toml has no annotation of {file}"))?;
        let actual_license = annotation["SPDX-License-Identifier"].as_str().unwrap_or_default();
        assert_eq!(actual_license, expected, "REUSE.toml: the license of {file}");
        let actual_holders: BTreeSet<String> = strings(annotation.get("SPDX-FileCopyrightText")).into_iter().collect();
        assert_eq!(actual_holders, holders, "REUSE.toml: the copyright of {file}");
        let content = fs::read_to_string(root.join(file))?;
        let expected_spdx_line = format!("// SPDX-License-Identifier: {expected}");
        assert_eq!(content.lines().next(), Some(expected_spdx_line.as_str()), "the SPDX line of {file}");
        for id in license_ids(&expected) {
            assert!(root.join(format!("LICENSES/{id}.txt")).is_file(), "LICENSES/{id}.txt is missing for {file}");
        }
    }
    Ok(())
}

/// Returns the terms of the license `expression` that `AND` joins at its top level.
fn and_terms(expression: &str) -> BTreeSet<&str> {
    expression.split(" AND ").map(str::trim).collect()
}

/// Returns MIT and the license of each port that has a file for which `matches_file` returns true.
fn license_terms(matches_file: impl Fn(&str) -> bool) -> TestResult<BTreeSet<String>> {
    let mut terms = BTreeSet::from(["MIT".to_string()]);
    for port in ports()? {
        if let Some(spdx) = port.spdx.filter(|_| port.files.iter().any(|file| matches_file(file))) {
            terms.insert(if spdx.contains(" OR ") { format!("({spdx})") } else { spdx });
        }
    }
    Ok(terms)
}

#[test]
fn the_package_license_names_tersely_and_each_port() -> TestResult {
    // The sources of a package contain its ports, so its license combines the license of Tersely and the license of
    // every port.
    let root = repository_root();
    let cases: [(&str, &str, BTreeSet<String>); 2] =
        [("Cargo.toml", "package", license_terms(|_| true)?), ("pyproject.toml", "project", license_terms(|_| true)?)];
    for (manifest, table, expected) in cases {
        let expected_terms: BTreeSet<&str> = expected.iter().map(String::as_str).collect();
        let manifest_table: toml::Table = fs::read_to_string(root.join(manifest))?.parse()?;
        let license = manifest_table[table]["license"].as_str().ok_or_else(|| format!("{manifest} has no license"))?;
        assert_eq!(and_terms(license), expected_terms, "the license of {manifest}");
    }
    Ok(())
}

#[test]
#[ignore = "needs cargo-about"]
fn third_party_licenses_are_current() -> TestResult {
    let header = "The binary of Tersely links the Rust crates below.\n\
                  It also holds code and data that Tersely ported from other tools (the section Ported code).\n\
                  `tests/licenses.rs` writes this file.\n";
    let expected = format!("{header}{}{}", ported_licenses()?, rust_licenses()?);
    let path = repository_root().join(OUTPUT);
    if env::var_os("UPDATE_GENERATED").is_some_and(|value| value == "1") {
        fs::write(&path, expected)?;
        return Ok(());
    }
    assert!(
        fs::read_to_string(&path).ok().as_deref() == Some(expected.as_str()),
        "{OUTPUT} is out of date: run `UPDATE_GENERATED=1 cargo test --test licenses -- --ignored`"
    );
    Ok(())
}
