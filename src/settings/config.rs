// SPDX-License-Identifier: MIT
//! This module loads the project configuration, applies its inheritance, and validates it.

mod doc_formats;
mod raw;
mod version;

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use clap::Args;
use serde::{Deserialize, Serialize};

use crate::infra::diff::DiffAlgorithm;
use crate::outcome::diagnostic::Severity;
use crate::outcome::error::{Error, Result};
use crate::parse::{
    DocFormatByLanguage, DocTags, DocstringStyle, FileKind, LayerTags, TagHandling, Tags, TagsByLanguage,
    comment_language_ids, reads,
};
use crate::rules::RuleOptions;
use crate::text::glob::matches_any_glob;

/// `CONFIG_FILE` is the name of the Tersely configuration file of a folder.
pub(crate) const CONFIG_FILE: &str = ".tersely.toml";
/// `PYPROJECT_FILE` is the name of the Python project file that can contain the configuration under `[tool.tersely]`.
pub(crate) const PYPROJECT_FILE: &str = "pyproject.toml";

/// `Config` contains the settings for a repository or folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Config {
    pub(crate) exclude: Vec<String>,
    pub(crate) trailers: Vec<String>,
    pub(crate) severity: BTreeMap<String, Severity>,
    pub(crate) per_file_severity: GlobSeverities,
    pub(crate) min_severity: Severity,
    pub(crate) line_length: usize,
    pub(crate) document_line_length: Option<usize>,
    pub(crate) fragment_words: usize,
    pub(crate) lowercase_words: Vec<String>,
    pub(crate) line_tags: Vec<String>,
    pub(crate) paragraph_tags: Vec<String>,
    /// This field contains the names that the project adds through `[doc-comments.<format>]` to each doc format whose
    /// reader reads those names.
    #[serde(flatten)]
    pub(crate) doc_tags: DocTags,
    /// The field contains the tags that the project adds to each doc format whose tags the comment layer reads, from
    /// `[doc-comments.<format>]`.
    #[serde(flatten)]
    pub(crate) layer_tags: BTreeMap<&'static str, LayerTags>,
    pub(crate) block_ignores: Vec<String>,
    pub(crate) token_ignores: Vec<String>,
    pub(crate) terms: BTreeMap<String, Vec<String>>,
    pub(crate) diff_algorithm: DiffAlgorithm,
    /// The field contains each glob of `associations` with its target language identifier.
    pub(crate) associations: GlobTable<String>,
    /// The field contains the doc format of each language, from `[doc-formats]`.
    pub(crate) doc_formats: DocFormatByLanguage,
    /// The field contains the role that `[rst] default-role` declares for text in one pair of backquotes with no role.
    pub(crate) rst_default_role: Option<String>,
    pub(crate) required_version: String,
    pub(crate) use_directives: bool,
    /// The field contains the rules that `--select` names, and an empty list selects every rule.
    /// No key of a configuration sets it.
    #[serde(skip)]
    pub(crate) selected: Vec<String>,
    #[serde(skip)]
    pub(crate) compiled: Compiled,
}

/// `Compiled` stores what `Config` builds from its lists when a check first requests it.
/// The comparison of two configurations excludes `Compiled`.
#[derive(Clone, Debug, Default)]
pub(crate) struct Compiled {
    tags: OnceLock<Tags>,
    go_tags: OnceLock<Tags>,
    block_ignores: OnceLock<Vec<crate::parse::IgnorePattern>>,
    token_ignores: OnceLock<Vec<crate::parse::IgnorePattern>>,
    tags_by_language: OnceLock<TagsByLanguage>,
}

impl PartialEq for Compiled {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Compiled {}

#[cfg(test)]
impl Config {
    /// Returns the defaults with the `[doc-formats]` of `DocFormatByLanguage::compiler_formats`.
    /// The tests that read code use them.
    pub(crate) fn for_tests() -> Self {
        Self { doc_formats: DocFormatByLanguage::compiler_formats(), ..Self::default() }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            exclude: Vec::new(),
            trailers: Vec::new(),
            severity: BTreeMap::new(),
            per_file_severity: GlobSeverities::default(),
            min_severity: Severity::Warning,
            line_length: 120,
            document_line_length: None,
            fragment_words: 3,
            lowercase_words: Vec::new(),
            line_tags: Vec::new(),
            paragraph_tags: Vec::new(),
            doc_tags: raw::default_doc_tags(),
            layer_tags: raw::default_layer_tags(),
            block_ignores: Vec::new(),
            token_ignores: Vec::new(),
            terms: BTreeMap::new(),
            diff_algorithm: DiffAlgorithm::Myers,
            associations: GlobTable::default(),
            doc_formats: DocFormatByLanguage::default(),
            rst_default_role: None,
            required_version: String::new(),
            use_directives: true,
            selected: Vec::new(),
            compiled: Compiled::default(),
        }
    }
}

impl Config {
    pub(crate) fn rule_options(&self) -> RuleOptions<'_> {
        RuleOptions {
            line_length: self.line_length,
            document_line_length: self.document_line_length,
            fragment_words: self.fragment_words,
            lowercase_words: &self.lowercase_words,
        }
    }

    /// Returns the settings that the parse layer reads, with the patterns and the tags that a `Config` builds once.
    pub(crate) fn parse_settings(&self) -> crate::parse::Settings<'_> {
        let compiled = &self.compiled;
        crate::parse::Settings {
            block_ignores: compiled
                .block_ignores
                .get_or_init(|| crate::parse::compile_ignore_patterns(&self.block_ignores)),
            token_ignores: compiled
                .token_ignores
                .get_or_init(|| crate::parse::compile_ignore_patterns(&self.token_ignores)),
            tags: compiled.tags.get_or_init(|| Tags::new(&self.line_tags, &self.paragraph_tags)),
            go_tags: compiled.go_tags.get_or_init(|| Tags::new(&self.line_tags, &self.paragraph_tags).for_go()),
            doc_tags: &self.doc_tags,
            formats: &self.doc_formats,
            rst_default_role: self.rst_default_role.as_deref(),
            use_directives: self.use_directives,
            tags_by_language: compiled.tags_by_language.get_or_init(|| self.tags_by_language()),
        }
    }

    /// Returns the tags of the comment layer in the doc comments of each language.
    /// A format whose reader reads the names of the project passes only its labels, such as `Takes:`.
    fn tags_by_language(&self) -> TagsByLanguage {
        let mut tags = TagsByLanguage::default();
        for language_id in comment_language_ids() {
            if let Some(custom_format) = self.doc_formats.custom_format_of(language_id) {
                tags.insert(language_id, custom_format.layer_tags().tags());
                continue;
            }
            let Some(format) = FileKind::with_id(language_id).and_then(|kind| self.doc_formats.format_of(kind)) else {
                continue;
            };
            let own = match format.tag_handling {
                TagHandling::Reader(_) => self.doc_tags.project_tags_of(format.key).labels(),
                TagHandling::Layer => self.layer_tags.get(format.key).map(LayerTags::tags).unwrap_or_default(),
            };
            tags.insert(language_id, own);
        }
        tags
    }

    /// Fails when a tag of `[doc-comments.docstring]` is the header of a section of the Google style.
    /// napoleon, and Griffe in `mkdocstrings-google`, read such a header in their own way whatever the project names.
    /// The check waits for the whole configuration, because a configuration that it extends can name the style.
    fn check_docstring_labels(&self, path: &Path) -> Result<()> {
        let (is_builtin_section, tool): (fn(&str) -> bool, &str) = match self.doc_formats.python_docstring_style() {
            Some(DocstringStyle::Google) => (reads::google, "napoleon"),
            Some(DocstringStyle::MkdocstringsGoogle) => (reads::griffe_google, "Griffe"),
            _ => return Ok(()),
        };
        let docstring = self.layer_tags.get("docstring").cloned().unwrap_or_default();
        for (key, tags) in [("prose-tags", &docstring.prose), ("ignore-tags", &docstring.ignore)] {
            if let Some(tag) = tags.iter().find(|tag| is_builtin_section(tag)) {
                return Err(Error::config(format!(
                    "the label \"{tag}\" in doc-comments.docstring.{key} of {} opens a section of the Google style, which {tool} reads in its own way: delete it",
                    path.display()
                )));
            }
        }
        Ok(())
    }

    /// Returns the severity that each changed rule has in `path`.
    /// A glob of `per-file-severity` that matches the path overrides `severity`.
    /// When two matching globs set one rule, the glob that appears later in the configuration file overrides the other.
    pub(crate) fn severities(&self, path: &str) -> Cow<'_, BTreeMap<String, Severity>> {
        let mut matching = self
            .per_file_severity
            .0
            .iter()
            .filter(|(glob, _)| matches_any_glob(path, std::slice::from_ref(glob)))
            .peekable();
        if matching.peek().is_none() {
            return Cow::Borrowed(&self.severity);
        }
        let mut severities = self.severity.clone();
        for (_, rules) in matching {
            severities.extend(rules.iter().map(|(rule, severity)| (rule.clone(), *severity)));
        }
        Cow::Owned(severities)
    }

    /// Reports whether a check runs `rule`: `--select` names it, or `--select` is not there.
    pub(crate) fn runs(&self, rule: &str) -> bool {
        self.selected.is_empty() || self.selected.iter().any(|selected| selected == rule)
    }
}

/// This is a table from a glob to a value, in the order of the file, such as `per-file-severity` and `associations`.
/// The order decides between two globs that match one path, so a map that sorts its keys cannot preserve it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GlobTable<V>(pub(crate) Vec<(String, V)>);

impl<V> GlobTable<V> {
    /// Prepends `base` to each glob, for a configuration in a subfolder of the root.
    fn prefix_globs(self, base: &str) -> Self {
        GlobTable(self.0.into_iter().map(|(glob, value)| (format!("{base}{glob}"), value)).collect())
    }
}

/// Returns the globs of `first` and then the globs of `then`, or the one of them that a configuration sets.
fn chain_globs<V>(first: Option<GlobTable<V>>, then: Option<GlobTable<V>>) -> Option<GlobTable<V>> {
    match (first, then) {
        (Some(mut first), Some(then)) => {
            first.0.extend(then.0);
            Some(first)
        }
        (first, then) => first.or(then),
    }
}

impl<V> Default for GlobTable<V> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

/// This is the table `per-file-severity`, which contains each glob with the severities that it sets.
pub(crate) type GlobSeverities = GlobTable<BTreeMap<String, Severity>>;

impl<'de, V: Deserialize<'de>> Deserialize<'de> for GlobTable<V> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct Ordered<V>(std::marker::PhantomData<V>);
        impl<'de, V: Deserialize<'de>> serde::de::Visitor<'de> for Ordered<V> {
            type Value = GlobTable<V>;
            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a table from a glob to a value")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<GlobTable<V>, A::Error> {
                let mut entries = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    entries.push(entry);
                }
                Ok(GlobTable(entries))
            }
        }
        deserializer.deserialize_map(Ordered(std::marker::PhantomData))
    }
}

impl<V: Serialize> Serialize for GlobTable<V> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (glob, value) in &self.0 {
            map.serialize_entry(glob, value)?;
        }
        map.end()
    }
}

/// `ConfigArgs` contains the configuration options that the commands that read settings share.
#[derive(Args, Clone, Debug, Default)]
pub struct ConfigArgs {
    /// Read the settings from this file, in place of the configuration of the project.
    #[arg(long, value_name = "PATH", help_heading = "Settings")]
    pub config: Option<PathBuf>,
    /// Use the default settings, and read no configuration and no `.vscode/settings.json`.
    #[arg(long, help_heading = "Settings")]
    pub isolated: bool,
}

impl ConfigArgs {
    /// Returns these options with a relative `config` joined to `current_dir`.
    /// The functions of `paths` accept only absolute paths, and only the entry point knows the current directory.
    #[must_use]
    pub fn with_absolute_paths(mut self, current_dir: &Path) -> Self {
        self.config = self.config.map(|config| current_dir.join(config));
        self
    }
}

#[derive(Args, Clone, Debug, Default)]
pub struct DiffArgs {
    /// Use this algorithm for the diffs, in place of `diff-algorithm` of the configuration.
    #[arg(long, value_enum, value_name = "ALGORITHM", help_heading = "Settings")]
    pub diff_algorithm: Option<DiffAlgorithm>,
}

/// `CliOverrides` contains the settings from the command line that apply on top of each configuration that the project
/// loads.
#[derive(Clone, Debug)]
pub(crate) struct CliOverrides {
    pub(crate) min_severity: Option<Severity>,
    pub(crate) exclude: Vec<String>,
    pub(crate) select: Vec<String>,
    pub(crate) use_directives: bool,
    pub(crate) diff_algorithm: Option<DiffAlgorithm>,
}

impl Default for CliOverrides {
    /// Returns overrides that change nothing.
    fn default() -> Self {
        Self {
            min_severity: None,
            exclude: Vec::new(),
            select: Vec::new(),
            use_directives: Config::default().use_directives,
            diff_algorithm: None,
        }
    }
}

impl CliOverrides {
    pub(crate) fn apply(&self, config: &mut Config) {
        if let Some(min_severity) = self.min_severity {
            config.min_severity = min_severity;
        }
        config.exclude.extend(self.exclude.iter().cloned());
        config.selected.clone_from(&self.select);
        config.use_directives = self.use_directives;
        if let Some(algorithm) = self.diff_algorithm {
            config.diff_algorithm = algorithm;
        }
    }
}

/// Returns the configuration file of `folder` itself, without its ancestors.
pub(crate) fn folder_config(folder: &Path) -> Option<PathBuf> {
    let own = folder.join(CONFIG_FILE);
    if own.is_file() {
        return Some(own);
    }
    let pyproject = folder.join(PYPROJECT_FILE);
    if pyproject.is_file() {
        match raw::read_raw(&pyproject) {
            // An invalid `pyproject.toml` is still the configuration of its folder, so its error shows.
            // No parent configuration applies in its place.
            Ok(Some(_)) | Err(_) => return Some(pyproject),
            Ok(None) => {}
        }
    }
    None
}

/// Loads settings from `path`, resolving relative `extend` chains and subdirectory globs.
pub(crate) fn load_config_file(path: &Path, root: Option<&Path>, depth: usize) -> Result<Config> {
    let config = raw::load_raw(path, root, depth)?.into_config();
    config.check_docstring_labels(path)?;
    Ok(config)
}

#[cfg(test)]
mod tests;
