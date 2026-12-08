// SPDX-License-Identifier: MIT
//! Checks that `THIRD-PARTY-LICENSES.txt` holds the license of Go, of each linked Go module and Rust crate, and of each
//! ported tool.
//!
//! The wheels and the sdist carry the file (`license-files` in `pyproject.toml`).
//! The test needs Go and `cargo-about`, so it runs only when asked: `cargo test --test licenses -- --ignored`.
//! With `UPDATE_GENERATED=1`, the test writes the file instead.
//!
//! `tests/licenses/ports.toml` names each port, and the section "Ported code" comes from it.
//! A second test, which needs neither tool, checks that `REUSE.toml`, the SPDX line of each ported file and `LICENSES/`
//! say what `ports.toml` says.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::error::Error;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

const OUTPUT: &str = "THIRD-PARTY-LICENSES.txt";
const SEPARATOR: &str = "===============================================================================";
/// The names of the files of a Go module that hold its license and its notices.
const LICENSE_FILES: [&str; 4] = ["LICENSE", "LICENCE", "COPYING", "NOTICE"];
/// The operating systems of the wheels, because Go picks the files of a package by the target.
const GOOS: [&str; 3] = ["linux", "darwin", "windows"];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn run(command: &mut Command) -> TestResult<String> {
    let out = command.output()?;
    if !out.status.success() {
        return Err(format!("{command:?} failed: {}", String::from_utf8_lossy(&out.stderr)).into());
    }
    Ok(String::from_utf8(out.stdout)?)
}

/// Returns the files of `dir` that hold a license or a notice, sorted.
fn license_files(dir: &Path) -> TestResult<Vec<PathBuf>> {
    let mut files: Vec<PathBuf> =
        fs::read_dir(dir)?.map(|entry| entry.map(|entry| entry.path())).collect::<Result<_, _>>()?;
    files.retain(|file| {
        file.is_file()
            && file
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| LICENSE_FILES.iter().any(|prefix| name.to_uppercase().starts_with(prefix)))
    });
    files.sort();
    Ok(files)
}

/// Appends a section for each file of `files` to `text`, under the title `{title} ({file name})`.
fn write_sections(text: &mut String, title: &str, files: &[PathBuf]) -> TestResult {
    for file in files {
        let name = file.file_name().and_then(|name| name.to_str()).ok_or("a file name is not UTF-8")?;
        write!(text, "\n{SEPARATOR}\n\n{title} ({name})\n\n{}\n", fs::read_to_string(file)?)?;
    }
    Ok(())
}

/// Returns the license section of Go, whose runtime and standard library the archive of Vale holds.
///
/// `go list` gives no module for the packages of the standard library, so the license comes from `GOROOT`.
/// The title names no version, because the Go of a build can differ from the Go of CI, and its license does not.
fn go_toolchain_license() -> TestResult<String> {
    let goroot = run(Command::new("go").args(["env", "GOROOT"]))?;
    let files = license_files(Path::new(goroot.trim()))?;
    if files.is_empty() {
        return Err(format!("no license file in GOROOT {}", goroot.trim()).into());
    }
    let mut text = String::new();
    write_sections(&mut text, "Go, the runtime and the standard library", &files)?;
    Ok(text)
}

/// Returns the license section of each Go module that `cmd/tersely-vale-ffi` uses on any target.
fn go_licenses() -> TestResult<String> {
    // `build.rs` patches a copy of Vale here, with the files of `vale-patch/`.
    let vale = Path::new(env!("OUT_DIR")).join("vale-src");
    let mut modules = BTreeSet::new();
    for goos in GOOS {
        let listed = run(Command::new("go")
            .args(["list", "-deps", "-f", "{{with .Module}}{{.Path}}\t{{.Version}}\t{{.Dir}}{{end}}"])
            .arg("./cmd/tersely-vale-ffi")
            .current_dir(&vale)
            .env("GOOS", goos)
            .env("CGO_ENABLED", "1"))?;
        for line in listed.lines().filter(|line| !line.is_empty()) {
            let mut fields = line.split('\t');
            let (Some(path), Some(version), Some(dir)) = (fields.next(), fields.next(), fields.next()) else {
                return Err(format!("go list printed {line:?}").into());
            };
            modules.insert((path.to_string(), version.to_string(), PathBuf::from(dir)));
        }
    }
    // A shallow clone of the submodule, such as the checkout of CI, has no tags, so the commit names Vale.
    let commit = run(Command::new("git").args(["rev-parse", "HEAD"]).current_dir(root().join("vendor/vale")))?;
    let mut text = String::new();
    for (path, version, dir) in modules {
        // The main module is Vale itself, which has no version in Go.
        let version = if version.is_empty() { commit.trim().to_string() } else { version };
        let files = license_files(&dir)?;
        if files.is_empty() {
            return Err(format!("no license file in the Go module {path}@{version}").into());
        }
        write_sections(&mut text, &format!("{path} {version}"), &files)?;
    }
    Ok(text)
}

/// Returns the license sections of the Rust crates, which `cargo-about` gathers.
fn rust_licenses() -> TestResult<String> {
    let dir = root().join("tests/licenses");
    run(Command::new(env!("CARGO"))
        .args(["about", "generate", "--locked", "-c"])
        .arg(dir.join("about.toml"))
        .arg(dir.join("about.hbs"))
        .current_dir(root()))
}

/// One tool whose code Tersely ports, as `tests/licenses/ports.toml` names it.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Port {
    name: String,
    version: String,
    url: String,
    /// The license of the upstream, or `None` for the public domain.
    spdx: Option<String>,
    /// The `LicenseRef-` identifier of a public domain upstream, whose text is in `LICENSES/`.
    reuse_license: Option<String>,
    copyright: Vec<String>,
    upstream: Vec<String>,
    files: Vec<String>,
    /// The license text of the upstream, a file of `tests/licenses/ports/`.
    text: String,
    /// The NOTICE text of the upstream, a file of `tests/licenses/ports/`.
    notice: Option<String>,
    /// The license texts of `LICENSES/` that the license text of the upstream refers to.
    #[serde(default)]
    extra_texts: Vec<String>,
}

#[derive(Deserialize)]
struct Ports {
    port: Vec<Port>,
}

fn ports() -> TestResult<Vec<Port>> {
    let file = fs::read_to_string(root().join("tests/licenses/ports.toml"))?;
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
    let dir = root().join("tests/licenses/ports");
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
            write!(text, "\n{extra}\n\n{}\n", fs::read_to_string(root().join(extra))?)?;
        }
    }
    Ok(text)
}

/// Returns the SPDX identifiers of the license `expression`, without the operators.
fn license_ids(expression: &str) -> BTreeSet<&str> {
    expression
        .split(|c: char| c.is_whitespace() || c == '(' || c == ')')
        .filter(|word| !word.is_empty() && !matches!(*word, "AND" | "OR" | "WITH"))
        .collect()
}

/// Returns the strings of `value`, which is a string or an array of strings in `REUSE.toml`.
fn strings(value: Option<&toml::Value>) -> Vec<String> {
    match value {
        Some(toml::Value::String(one)) => vec![one.clone()],
        Some(toml::Value::Array(all)) => all.iter().filter_map(|item| item.as_str().map(str::to_string)).collect(),
        _ => Vec::new(),
    }
}

#[test]
fn ported_files_say_what_ports_toml_says() -> TestResult {
    let dir = root().join("tests/licenses/ports");
    let mut by_file: BTreeMap<String, Vec<Port>> = BTreeMap::new();
    for port in ports()? {
        assert!(!port.upstream.is_empty(), "{} names no upstream file", port.name);
        for text in std::iter::once(&port.text).chain(port.notice.as_ref()) {
            assert!(dir.join(text).is_file(), "{}: no text {text}", port.name);
        }
        for extra in &port.extra_texts {
            assert!(root().join(extra).is_file(), "{}: no text {extra}", port.name);
        }
        for file in &port.files {
            by_file.entry(file.clone()).or_default().push(port.clone());
        }
    }
    let reuse: toml::Table = fs::read_to_string(root().join("REUSE.toml"))?.parse()?;
    let annotations = reuse["annotations"].as_array().ok_or("REUSE.toml has no annotations")?;
    // The texts of the upstream carry the license and the copyright of the upstream, not those of Tersely.
    for port in by_file.values().flatten() {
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
            let found: BTreeSet<String> = strings(annotation.get("SPDX-FileCopyrightText")).into_iter().collect();
            assert_eq!(found, holders, "REUSE.toml: the copyright of {file}");
            for id in license_ids(license) {
                assert!(root().join(format!("LICENSES/{id}.txt")).is_file(), "LICENSES/{id}.txt is missing for {file}");
            }
        }
    }
    for (file, ports) in &by_file {
        // The license of a file is the license of Tersely and then each license of an upstream, once.
        let mut expressions = vec!["MIT".to_string()];
        let mut holders = BTreeSet::from(["2026 Lynth-KR".to_string()]);
        for port in ports {
            if let Some(spdx) = port.spdx.as_deref().filter(|spdx| !expressions.iter().any(|known| known == spdx)) {
                expressions.push(if spdx.contains(" OR ") { format!("({spdx})") } else { spdx.to_string() });
            }
            holders.extend(port.copyright.iter().cloned());
            // Apache License 2.0, section 4(b): a changed file says that it changed.
            let spdx = port.spdx.as_deref().unwrap_or_default();
            if spdx.starts_with("Apache-2.0") && !spdx.contains(" OR ") {
                assert!(fs::read_to_string(root().join(file))?.contains("Tersely changed"), "{file} says no change");
            }
        }
        let expected = expressions.join(" AND ");
        // The last annotation of a file wins, as `precedence = "override"` makes it.
        let annotation = annotations
            .iter()
            .rev()
            .find(|annotation| strings(annotation.get("path")).contains(file))
            .ok_or_else(|| format!("REUSE.toml has no annotation of {file}"))?;
        let found = annotation["SPDX-License-Identifier"].as_str().unwrap_or_default();
        assert_eq!(found, expected, "REUSE.toml: the license of {file}");
        let found: BTreeSet<String> = strings(annotation.get("SPDX-FileCopyrightText")).into_iter().collect();
        assert_eq!(found, holders, "REUSE.toml: the copyright of {file}");
        let header = fs::read_to_string(root().join(file))?;
        let line = format!("// SPDX-License-Identifier: {expected}");
        assert_eq!(header.lines().next(), Some(line.as_str()), "the SPDX line of {file}");
        for id in license_ids(&expected) {
            assert!(root().join(format!("LICENSES/{id}.txt")).is_file(), "LICENSES/{id}.txt is missing for {file}");
        }
    }
    Ok(())
}

/// Returns the terms of the license `expression` that `AND` joins at its top level.
fn and_terms(expression: &str) -> BTreeSet<&str> {
    expression.split(" AND ").map(str::trim).collect()
}

#[test]
fn the_package_license_names_tersely_and_each_port() -> TestResult {
    // The sources of the package hold the ports, so its license is the license of Tersely and each license of a port.
    let mut expected = BTreeSet::from(["MIT".to_string()]);
    for port in ports()? {
        if let Some(spdx) = port.spdx {
            expected.insert(if spdx.contains(" OR ") { format!("({spdx})") } else { spdx });
        }
    }
    let expected: BTreeSet<&str> = expected.iter().map(String::as_str).collect();
    for (manifest, table) in [("Cargo.toml", "package"), ("pyproject.toml", "project")] {
        let parsed: toml::Table = fs::read_to_string(root().join(manifest))?.parse()?;
        let license = parsed[table]["license"].as_str().ok_or_else(|| format!("{manifest} has no license"))?;
        assert_eq!(and_terms(license), expected, "the license of {manifest}");
    }
    Ok(())
}

#[test]
#[ignore = "needs Go and cargo-about"]
fn third_party_licenses_are_current() -> TestResult {
    let header = "The binary of Tersely links Go, the Go modules and the Rust crates below.\n\
                  It also holds code that Tersely ported from other tools (the section Ported code).\n\
                  `tests/licenses.rs` writes this file.\n";
    let expected =
        format!("{header}{}{}{}{}", ported_licenses()?, go_toolchain_license()?, go_licenses()?, rust_licenses()?);
    let path = root().join(OUTPUT);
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
