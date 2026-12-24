// SPDX-License-Identifier: MIT
//! This module models the project under its root: the configuration of each folder and the facts about each file.

mod vim;
mod vscode;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::infra::git::git_root;
use crate::infra::paths::{first_line_of, resolve_path};
use crate::outcome::error::Result;
use crate::parse::{FileKind, shebang_extension};
use crate::settings::config::{
    CONFIG_FILE, CliOverrides, Config, ConfigArgs, PYPROJECT_FILE, folder_config, load_config_file,
};
use crate::text::glob::matches_any_glob;

/// `VSCODE_SETTINGS` is the workspace settings path relative to the project root.
pub(crate) const VSCODE_SETTINGS: &str = ".vscode/settings.json";

/// Returns the root of the repository that contains `current_dir`.
/// Outside a repository, it returns the nearest folder from `current_dir` up that has a configuration file.
pub(crate) fn project_root(current_dir: &Path) -> PathBuf {
    if let Some(root) = git_root(current_dir) {
        return root;
    }
    let resolved_current_dir = resolve_path(current_dir);
    for folder in resolved_current_dir.ancestors() {
        if folder.join(CONFIG_FILE).is_file() || folder.join(PYPROJECT_FILE).is_file() {
            return folder.to_path_buf();
        }
    }
    resolved_current_dir
}

impl ConfigArgs {
    /// Returns the settings that replace the discovered configuration under `root`, or `None` to discover it.
    fn fixed_config(&self, root: &Path) -> Result<Option<Config>> {
        if self.isolated {
            return Ok(Some(Config::default()));
        }
        self.config.as_deref().map(|path| load_config_file(path, Some(root), 0)).transpose()
    }

    /// Returns the project under `root` with the configuration that these options select.
    pub(crate) fn project(&self, root: &Path) -> Result<Project> {
        Ok(Project::new(root.to_path_buf(), self.fixed_config(root)?).with_isolated(self.isolated))
    }
}

/// This struct is the project under `root`.
/// It finds the configuration of each folder up to the root and caches the loaded tables.
/// It also provides the facts about each file.
pub(crate) struct Project {
    root: PathBuf,
    resolved_root: PathBuf,
    fixed_config: Option<Config>,
    is_isolated: bool,
    overrides: Option<CliOverrides>,
    config_by_source: HashMap<Option<PathBuf>, Arc<Config>>,
    /// This map stores the configuration file of each folder under the unresolved path that the caller passes.
    source_by_folder: HashMap<PathBuf, Option<PathBuf>>,
    source_by_resolved_folder: HashMap<PathBuf, Option<PathBuf>>,
    vscode_associations: Option<vscode::VsCodeAssociations>,
    warnings: Vec<String>,
}

impl Project {
    pub(crate) fn new(root: PathBuf, fixed_config: Option<Config>) -> Self {
        let resolved_root = resolve_path(&root);
        Self {
            root,
            resolved_root,
            fixed_config,
            is_isolated: false,
            overrides: None,
            config_by_source: HashMap::new(),
            source_by_folder: HashMap::new(),
            source_by_resolved_folder: HashMap::new(),
            vscode_associations: None,
            warnings: Vec::new(),
        }
    }

    /// Marks whether this project skips `.vscode/settings.json`, as `--isolated` requires.
    /// `--isolated` replaces the configuration of Tersely through the argument `fixed_config` of `Project::new`.
    #[must_use]
    pub(crate) fn with_isolated(mut self, is_isolated: bool) -> Self {
        self.is_isolated = is_isolated;
        self
    }

    /// Returns and clears the warnings recorded while loading project settings.
    pub(crate) fn take_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.warnings)
    }

    /// Loads `.vscode/settings.json` once when needed.
    /// Because `--isolated` ignores all configuration files, this skips `.vscode/settings.json` when isolated.
    fn ensure_vscode_associations(&mut self) {
        if self.is_isolated || self.vscode_associations.is_some() {
            return;
        }
        let loaded_associations = vscode::load(&self.root.join(VSCODE_SETTINGS));
        self.warnings.extend(loaded_associations.warnings);
        self.vscode_associations = Some(loaded_associations.table);
    }

    /// Applies `overrides` to each configuration that this project loads.
    #[must_use]
    pub(crate) fn with_overrides(mut self, overrides: CliOverrides) -> Self {
        self.overrides = Some(overrides);
        self
    }

    pub(crate) fn source(&mut self, key: &str) -> Option<PathBuf> {
        if self.fixed_config.is_some() {
            return None;
        }
        let target = self.root.join(key);
        let parent = target.parent().unwrap_or(&self.root).to_path_buf();
        self.folder_source(&parent)
    }

    pub(crate) fn folder_source(&mut self, folder: &Path) -> Option<PathBuf> {
        // Discovery, grouping and each round of fixes call this function for each file.
        // `resolve_path` costs the system calls of `fs::canonicalize`, so this cache resolves each folder once.
        if let Some(config_source) = self.source_by_folder.get(folder) {
            return config_source.clone();
        }
        let mut resolved_folder = resolve_path(folder);
        // `resolved_folder_source` stops only at the root.
        // So a folder outside the root uses the configuration of the root.
        if !resolved_folder.starts_with(&self.resolved_root) {
            resolved_folder.clone_from(&self.resolved_root);
        }
        let config_source = self.resolved_folder_source(resolved_folder);
        self.source_by_folder.insert(folder.to_path_buf(), config_source.clone());
        config_source
    }

    /// Finds the configuration file of `resolved_folder` or of its nearest ancestor, up to and including the root.
    fn resolved_folder_source(&mut self, resolved_folder: PathBuf) -> Option<PathBuf> {
        // Folders share their ancestors, and `folder_config` reads the file system.
        // So this cache searches each ancestor once.
        if let Some(config_source) = self.source_by_resolved_folder.get(&resolved_folder) {
            return config_source.clone();
        }
        let mut config_source = folder_config(&resolved_folder);
        if config_source.is_none()
            && resolved_folder != self.resolved_root
            && let Some(parent) = resolved_folder.parent()
        {
            config_source = self.resolved_folder_source(parent.to_path_buf());
        }
        self.source_by_resolved_folder.insert(resolved_folder, config_source.clone());
        config_source
    }

    pub(crate) fn load(&mut self, source: Option<&Path>) -> Result<Arc<Config>> {
        let key = source.map(Path::to_path_buf);
        if let Some(config) = self.config_by_source.get(&key) {
            return Ok(Arc::clone(config));
        }
        let mut config = if let Some(fixed_config) = &self.fixed_config {
            fixed_config.clone()
        } else if let Some(path) = source {
            load_config_file(path, Some(&self.root), 0)?
        } else {
            Config::default()
        };
        if let Some(overrides) = &self.overrides {
            overrides.apply(&mut config);
        }
        let config = Arc::new(config);
        self.config_by_source.insert(key, Arc::clone(&config));
        Ok(config)
    }

    pub(crate) fn load_for_path(&mut self, key: &str) -> Result<Arc<Config>> {
        let source = self.source(key);
        self.load(source.as_deref())
    }

    pub(crate) fn load_for_folder(&mut self, folder: &Path) -> Result<Arc<Config>> {
        let source = if self.fixed_config.is_some() { None } else { self.folder_source(folder) };
        self.load(source.as_deref())
    }

    /// Returns the facts about the file `key`.
    /// `head` provides the head of the file when a source of the file kind reads it.
    /// `file` is the only method that obtains the kind of a file.
    /// So each layer obtains the kind that the sources of the project provide.
    pub(crate) fn file(&mut self, key: &str, head: Head<'_>) -> Result<File> {
        let config = self.load_for_path(key)?;
        self.ensure_vscode_associations();
        // Visual Studio Code `files.associations` patterns with `/` match the full `fsPath`, not relative keys.
        let absolute_path = self.resolved_root.join(key);
        let kind = kind_of(&config, self.vscode_associations.as_ref(), &absolute_path, key, head).kind;
        Ok(File { key: key.to_string(), config, kind })
    }
}

/// This enum names the source that decided the kind of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
enum KindSource {
    /// A glob of `associations` in the configuration matches the path.
    Association { glob: String },
    /// A pattern of `files.associations` in `.vscode/settings.json` matches the path.
    VsCode { pattern: String },
    /// The filetype rules of Vim decide the language of the file.
    Vim,
    /// The file has no extension, and its shebang names the program that runs it.
    Shebang,
    /// The name of the file, such as its extension, decides the kind.
    Name,
}

/// This struct pairs the detected kind of a file with the source that decided it.
/// A kind of `None` means that Tersely does not read the file.
#[derive(Clone, Debug, PartialEq, Eq)]
struct DetectedKind {
    kind: Option<FileKind>,
    kind_source: KindSource,
}

/// This struct contains the facts about one file of the project: its configuration and its kind.
/// The layers above the project receive these facts and do not derive them again from the path.
#[derive(Clone, Debug)]
pub(crate) struct File {
    pub(crate) key: String,
    pub(crate) config: Arc<Config>,
    /// A kind of `None` means that Tersely does not read the file.
    pub(crate) kind: Option<FileKind>,
}

/// This enum says where a source of the kind reads the head of the file, when it needs it.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Head<'a> {
    /// This variant provides the text that the check reads, such as a buffer of the editor.
    Text(&'a str),
    Disk(&'a Path),
}

impl Head<'_> {
    fn first_line(self) -> Option<String> {
        match self {
            Head::Text(text) => text.lines().next().map(str::to_string),
            Head::Disk(path) => first_line_of(path),
        }
    }

    /// Returns the first `max` lines as Vim reads them into a buffer.
    /// The format of the lines depends on each line feed of the file, so the disk branch reads the whole file.
    fn lines(self, max: usize) -> Vec<String> {
        match self {
            Head::Text(text) => vim::buffer_lines(text, max),
            Head::Disk(path) => std::fs::read(path)
                .map(|bytes| vim::buffer_lines(&String::from_utf8_lossy(&bytes), max))
                .unwrap_or_default(),
        }
    }
}

#[cfg(test)]
impl File {
    /// Returns the facts about `key` under `config` alone, with `text` as its text, for the tests of the layers above.
    pub(crate) fn of(key: &str, text: &str, config: &Config) -> Self {
        let config = Arc::new(config.clone());
        let kind = kind_of(&config, None, Path::new(key), key, Head::Text(text)).kind;
        Self { key: key.to_string(), config, kind }
    }
}

/// Returns the kind of the file `key` from the first deciding source.
/// Sources run in fixed order: `associations`, `.vscode/settings.json`, Vim, shebang, and name.
/// When a source decides that Tersely omits the file, the search stops, and the `kind` of the result is `None`.
#[must_use]
fn kind_of(
    config: &Config,
    vscode_associations: Option<&vscode::VsCodeAssociations>,
    absolute_path: &Path,
    key: &str,
    head: Head<'_>,
) -> DetectedKind {
    kind_from_association(config, key, head)
        .or_else(|| {
            vscode_associations.and_then(|associations| kind_from_vscode(associations, absolute_path, key, head))
        })
        .or_else(|| vim::detect(key, head))
        .or_else(|| kind_from_shebang(key, head))
        .unwrap_or_else(|| kind_from_name(key))
}

/// Decides the kind of a file that a glob of `associations` matches.
fn kind_from_association(config: &Config, key: &str, head: Head<'_>) -> Option<DetectedKind> {
    let (glob, id) =
        config.associations.0.iter().find(|(glob, _)| matches_any_glob(key, std::slice::from_ref(glob)))?;
    let kind = FileKind::for_id(id, key, || head.first_line());
    Some(DetectedKind { kind, kind_source: KindSource::Association { glob: glob.clone() } })
}

/// Decides the kind of a file that a pattern of `.vscode/settings.json` matches.
/// If Tersely omits the mapped identifier, this function returns `DetectedKind { kind: None, .. }`.
/// That result blocks Vim, shebang, and name rules.
fn kind_from_vscode(
    associations: &vscode::VsCodeAssociations,
    absolute_path: &Path,
    key: &str,
    head: Head<'_>,
) -> Option<DetectedKind> {
    let association_match = associations.match_path(&absolute_path.to_string_lossy())?;
    let kind = FileKind::for_id(association_match.id, key, || head.first_line());
    Some(DetectedKind { kind, kind_source: KindSource::VsCode { pattern: association_match.pattern.to_string() } })
}

/// Decides the kind of a file with no extension and a shebang that names a program of a language that Tersely reads.
fn kind_from_shebang(key: &str, head: Head<'_>) -> Option<DetectedKind> {
    let filename = &key[key.rfind('/').map_or(0, |slash| slash + 1)..];
    if filename.rfind('.').is_some_and(|dot| dot > 0) {
        return None;
    }
    let extension = shebang_extension(&head.first_line()?)?;
    Some(DetectedKind { kind: FileKind::from_name(&format!("{key}.{extension}")), kind_source: KindSource::Shebang })
}

fn kind_from_name(key: &str) -> DetectedKind {
    DetectedKind { kind: FileKind::from_name(key), kind_source: KindSource::Name }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::config::GlobTable;

    fn config_with_associations(pairs: &[(&str, &str)]) -> Config {
        let associations = pairs.iter().map(|(glob, extension)| ((*glob).to_string(), (*extension).to_string()));
        Config { associations: GlobTable(associations.collect()), ..Config::default() }
    }

    fn kind(config: &Config, key: &str, text: &str) -> Option<FileKind> {
        kind_of(config, None, Path::new(key), key, Head::Text(text)).kind
    }

    #[test]
    fn the_first_matching_glob_of_associations_sets_the_language_id() {
        let config = config_with_associations(&[
            ("*.md.ko", "markdown"),
            ("*.py.ko", "python"),
            ("*.inc", "cpp"),
            ("*.ko", "restructuredtext"),
        ]);
        assert_eq!(kind(&config, "docs/guide.md.ko", ""), FileKind::from_name("docs/guide.md.md"));
        assert_eq!(kind(&config, "src/tool.py.ko", ""), FileKind::from_name("src/tool.py.py"));
        assert_eq!(kind(&config, "notes.ko", ""), FileKind::from_name("notes.rst"));
        assert_eq!(kind(&config, "include/foo.inc", ""), FileKind::from_name("include/foo.cpp"));
        assert_eq!(kind(&config, "dir.inc/foo", ""), None);
        assert_eq!(kind(&config, "foo.rs", ""), FileKind::from_name("foo.rs"));
        assert_eq!(
            kind(&config_with_associations(&[("Containerfile", "shellscript")]), "Containerfile", ""),
            FileKind::from_name("a.sh")
        );
        assert_eq!(
            kind(&config_with_associations(&[(".hidden", "markdown")]), ".hidden", ""),
            FileKind::from_name("a.md")
        );
        let detected_kind = kind_of(&config, None, Path::new("notes.ko"), "notes.ko", Head::Text(""));
        assert_eq!(detected_kind.kind_source, KindSource::Association { glob: "*.ko".to_string() });

        // `shellscript` selects zsh for `.zsh` files and zsh shebangs, and Bash otherwise.
        let shell_config = config_with_associations(&[("*.zsh", "shellscript"), ("scripts/*", "shellscript")]);
        assert_eq!(kind(&shell_config, "run.zsh", ""), FileKind::from_name("a.zsh"));
        assert_eq!(kind(&shell_config, "scripts/run", "#!/usr/bin/env zsh\n"), FileKind::from_name("a.zsh"));
        assert_eq!(kind(&shell_config, "scripts/run", "#!/bin/bash\n"), FileKind::from_name("a.sh"));
    }

    #[test]
    fn a_file_without_an_extension_receives_the_language_of_its_shebang() {
        let config = Config::default();
        let kind_of_name = |name: &str| FileKind::from_name(name);
        assert_eq!(kind(&config, "bin/run", "#!/bin/bash"), kind_of_name("a.sh"));
        assert_eq!(kind(&config, "bin/run", "#! /bin/sh -e"), kind_of_name("a.sh"));
        assert_eq!(kind(&config, "bin/run", "#!/usr/bin/env zsh"), kind_of_name("a.zsh"));
        assert_eq!(kind(&config, "bin/run", "#!/usr/bin/env pwsh"), kind_of_name("a.ps1"));
        assert_eq!(kind(&config, "bin/run", "#!/usr/bin/pwsh -NoProfile"), kind_of_name("a.ps1"));
        assert_eq!(kind(&config, "bin/run", "#!/usr/bin/env powershell"), kind_of_name("a.ps1"));
        assert_eq!(kind(&config, "bin/run", "#!/usr/bin/env -S bash -eu"), kind_of_name("a.sh"));
        assert_eq!(kind(&config, "bin/run", "#!/usr/bin/env -u HOME LC_ALL=C ksh"), kind_of_name("a.sh"));
        assert_eq!(kind(&config, "bin/run", "#!/usr/bin/env python3 -u"), kind_of_name("a.py"));
        assert_eq!(kind(&config, "bin/run", "#!/opt/py/bin/python3.13"), kind_of_name("a.py"));
        assert_eq!(kind(&config, "bin/run", "#!/usr/bin/env ruby"), kind_of_name("a.rb"));
        assert_eq!(kind(&config, "bin/run", "#!/usr/bin/env node"), kind_of_name("a.js"));
        assert_eq!(kind(&config, "bin/run", "#!/usr/bin/lua5.4"), kind_of_name("a.lua"));
        assert_eq!(kind(&config, "bin/run", "#!/usr/bin/perl -w"), None);
        assert_eq!(kind(&config, "bin/run", "echo #!/bin/bash"), None);
        assert_eq!(kind(&config, "bin/run.txt", "#!/bin/bash"), None);
        assert_eq!(
            kind_of(&config, None, Path::new("bin/run"), "bin/run", Head::Text("#!/bin/bash")).kind_source,
            KindSource::Shebang
        );
        assert_eq!(
            kind_of(&config, None, Path::new("bin/run"), "bin/run", Head::Text("")).kind_source,
            KindSource::Name
        );
    }

    #[test]
    fn vim_detection_decides_c_family_and_inc_after_associations() -> std::result::Result<(), Box<dyn std::error::Error>>
    {
        let config = Config::default();
        assert_eq!(
            kind_of(&config, None, Path::new("a.h"), "a.h", Head::Text("int x;")),
            DetectedKind { kind: FileKind::with_id("c"), kind_source: KindSource::Vim }
        );
        assert_eq!(
            kind_of(&config, None, Path::new("a.h"), "a.h", Head::Text("using Foo = int;")),
            DetectedKind { kind: FileKind::with_id("cpp"), kind_source: KindSource::Vim }
        );
        assert_eq!(
            kind_of(&config, None, Path::new("a.h"), "a.h", Head::Text("@interface Foo\n@end")),
            DetectedKind { kind: FileKind::with_id("objective-cpp"), kind_source: KindSource::Vim }
        );
        assert_eq!(
            kind_of(&config, None, Path::new("a.m"), "a.m", Head::Text("// ObjC comment.")),
            DetectedKind { kind: FileKind::with_id("objective-c"), kind_source: KindSource::Vim }
        );
        assert_eq!(
            kind_of(&config, None, Path::new("a.m"), "a.m", Head::Text("% MATLAB comment.")),
            DetectedKind { kind: None, kind_source: KindSource::Vim }
        );
        assert_eq!(
            kind_of(&config, None, Path::new("a.mm"), "a.mm", Head::Text("#import <Foundation/Foundation.h>")),
            DetectedKind { kind: FileKind::with_id("objective-cpp"), kind_source: KindSource::Vim }
        );
        assert_eq!(
            kind_of(&config, None, Path::new("a.mm"), "a.mm", Head::Text(".TH FOO 1")),
            DetectedKind { kind: None, kind_source: KindSource::Vim }
        );
        assert_eq!(
            kind_of(&config, None, Path::new("a.inc"), "a.inc", Head::Text("<?php\n// Note.\n")),
            DetectedKind { kind: FileKind::with_id("php"), kind_source: KindSource::Vim }
        );
        assert_eq!(
            kind_of(&config, None, Path::new("a.inc"), "a.inc", Head::Text("plain text")),
            DetectedKind { kind: None, kind_source: KindSource::Vim }
        );

        let override_config = config_with_associations(&[("*.h", "cpp")]);
        assert_eq!(
            kind_of(&override_config, None, Path::new("a.h"), "a.h", Head::Text("int x;")),
            DetectedKind {
                kind: FileKind::with_id("cpp"),
                kind_source: KindSource::Association { glob: "*.h".to_string() }
            }
        );

        let dir = tempfile::tempdir()?;
        let header = dir.path().join("a.h");
        std::fs::write(&header, "@interface FromDisk\n@end\n")?;
        assert_eq!(
            kind_of(&config, None, Path::new("a.h"), "a.h", Head::Disk(&header)),
            DetectedKind { kind: FileKind::with_id("objective-cpp"), kind_source: KindSource::Vim }
        );
        Ok(())
    }

    #[test]
    fn vscode_settings_sits_between_associations_and_vim_and_respects_isolated()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = resolve_path(dir.path());
        std::fs::create_dir_all(root.join(".vscode"))?;
        std::fs::create_dir_all(root.join("sub/.vscode"))?;
        std::fs::write(
            root.join(".vscode/settings.json"),
            r#"{
                // Treat headers as C++ and `.foo` as unsupported `matlab`.
                "files.associations": {
                    "*.h": "cpp",
                    "*.foo": "matlab",
                    "*.m": "matlab",
                }
            }"#,
        )?;
        // `Project` must ignore the `.vscode/settings.json` of a subfolder.
        std::fs::write(root.join("sub/.vscode/settings.json"), r#"{"files.associations":{"*.rs":"markdown"}}"#)?;

        let mut project = Project::new(root.clone(), None);
        assert_eq!(project.file("a.h", Head::Text("int x;\n"))?.kind, FileKind::with_id("cpp"));
        // For an unsupported identifier, `kind_of` skips Vim, and the kind is `None`.
        assert_eq!(project.file("a.m", Head::Text("// ObjC.\n"))?.kind, None);
        assert_eq!(project.file("a.foo", Head::Text("x\n"))?.kind, None);
        assert_eq!(project.file("sub/a.rs", Head::Text("// Rust.\n"))?.kind, FileKind::with_id("rust"));
        assert_eq!(project.take_warnings(), Vec::<String>::new());

        let config = config_with_associations(&[("*.h", "c")]);
        let mut project_with_config = Project::new(root.clone(), Some(config));
        assert_eq!(project_with_config.file("a.h", Head::Text("using Foo = int;\n"))?.kind, FileKind::with_id("c"));

        // `--isolated` ignores `.vscode/settings.json`, so Vim decides `a.h`.
        let mut isolated_project = Project::new(root.clone(), Some(Config::default())).with_isolated(true);
        assert_eq!(isolated_project.file("a.h", Head::Text("int x;\n"))?.kind, FileKind::with_id("c"));

        // For a broken `.vscode/settings.json`, `Project` warns once and skips only that source.
        std::fs::write(root.join(".vscode/settings.json"), "{ broken")?;
        let mut broken_project = Project::new(root, None);
        assert_eq!(broken_project.file("a.h", Head::Text("int x;\n"))?.kind, FileKind::with_id("c"));
        assert_eq!(broken_project.take_warnings().len(), 1);
        assert_eq!(broken_project.file("b.h", Head::Text("int x;\n"))?.kind, FileKind::with_id("c"));
        assert_eq!(broken_project.take_warnings(), Vec::<String>::new());
        Ok(())
    }
}
