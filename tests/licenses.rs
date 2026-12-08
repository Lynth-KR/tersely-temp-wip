// SPDX-License-Identifier: MIT
//! Checks that `THIRD-PARTY-LICENSES.txt` holds the license of Go, and of each Go module and Rust crate that the binary
//! links.
//!
//! The wheels and the sdist carry the file (`license-files` in `pyproject.toml`).
//! The test needs Go and `cargo-about`, so it runs only when asked: `cargo test --test licenses -- --ignored`.
//! With `UPDATE_GENERATED=1`, the test writes the file instead.

use std::collections::BTreeSet;
use std::env;
use std::error::Error;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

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

#[test]
#[ignore = "needs Go and cargo-about"]
fn third_party_licenses_are_current() -> TestResult {
    let header = "The binary of Tersely links Go, the Go modules and the Rust crates below.\n\
                  `tests/licenses.rs` writes this file.\n";
    let expected = format!("{header}{}{}{}", go_toolchain_license()?, go_licenses()?, rust_licenses()?);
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
