// SPDX-License-Identifier: MIT
//! This module loads the project configuration, applies its inheritance, and validates it.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, OnceLock};

use clap::Args;
use fancy_regex::Regex as FancyRegex;
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::diagnostic::Severity;
use crate::diff::DiffAlgorithm;
use crate::error::{Error, Result};
use crate::git::git_root;
use crate::paths::{clean_path, kind_path, matches, resolve_path};
use crate::prose::rules::alias_map;
use crate::rules::{RuleOptions, is_suppressible};
use proseloot::{
    DocStyle, DocstringStyle, IgnorePattern, JsDocStyle, LuaDocStyle, ReadOptions, RubyDocStyle, ScaladocStyle, Tags,
    compile_ignore_patterns,
};

/// `CONFIG_FILE` is the name of the Tersely configuration file of a folder.
pub(crate) const CONFIG_FILE: &str = ".tersely.toml";
/// `PYPROJECT_FILE` is the name of the Python project file that can hold the configuration under `[tool.tersely]`.
pub(crate) const PYPROJECT_FILE: &str = "pyproject.toml";

/// `Config` holds the settings for a repository or folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Config {
    pub(crate) exclude: Vec<String>,
    pub(crate) trailers: Vec<String>,
    pub(crate) severity: BTreeMap<String, Severity>,
    pub(crate) per_file_severity: GlobLevels,
    pub(crate) min_severity: Severity,
    pub(crate) line_length: usize,
    pub(crate) markdown_line_length: Option<usize>,
    pub(crate) fragment_words: usize,
    pub(crate) line_tags: Vec<String>,
    pub(crate) paragraph_tags: Vec<String>,
    pub(crate) block_ignores: Vec<String>,
    pub(crate) token_ignores: Vec<String>,
    pub(crate) terms: BTreeMap<String, Vec<String>>,
    pub(crate) diff_algorithm: DiffAlgorithm,
    pub(crate) extensions: BTreeMap<String, String>,
    pub(crate) docstring_style: DocstringStyle,
    pub(crate) lua_doc_style: LuaDocStyle,
    pub(crate) scaladoc_style: ScaladocStyle,
    pub(crate) js_doc_style: JsDocStyle,
    pub(crate) ruby_doc_style: RubyDocStyle,
    pub(crate) required_version: String,
    pub(crate) use_directives: bool,
    /// The rules that `--select` names, or none for every rule.
    /// No key of a configuration sets it.
    #[serde(skip)]
    pub(crate) selected: Vec<String>,
    #[serde(skip)]
    pub(crate) compiled: Compiled,
}

/// `Compiled` holds what `Config` builds from its lists the first time that a check asks for it.
/// It stays out of the comparison of two configurations.
#[derive(Clone, Debug, Default)]
pub(crate) struct Compiled {
    tags: OnceLock<Tags>,
    block_ignores: OnceLock<Vec<IgnorePattern>>,
    token_ignores: OnceLock<Vec<IgnorePattern>>,
    term_aliases: OnceLock<HashMap<String, String>>,
}

impl PartialEq for Compiled {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Compiled {}

impl Default for Config {
    fn default() -> Self {
        Self {
            exclude: Vec::new(),
            trailers: Vec::new(),
            severity: BTreeMap::new(),
            per_file_severity: GlobLevels::default(),
            min_severity: Severity::Warning,
            line_length: 120,
            markdown_line_length: None,
            fragment_words: 3,
            line_tags: Vec::new(),
            paragraph_tags: Vec::new(),
            block_ignores: Vec::new(),
            token_ignores: Vec::new(),
            terms: BTreeMap::new(),
            diff_algorithm: DiffAlgorithm::Myers,
            extensions: BTreeMap::new(),
            docstring_style: DocstringStyle::Google,
            lua_doc_style: LuaDocStyle::LuaCats,
            scaladoc_style: ScaladocStyle::Markdown,
            js_doc_style: JsDocStyle::JsDoc,
            ruby_doc_style: RubyDocStyle::Yard,
            required_version: String::new(),
            use_directives: true,
            selected: Vec::new(),
            compiled: Compiled::default(),
        }
    }
}

impl Config {
    /// Returns the path that determines the file kind after applying `extensions`.
    pub(crate) fn kind<'a>(&self, path: &'a str) -> Cow<'a, str> {
        kind_path(path, &self.extensions)
    }

    /// Returns the lowercase form of each other name in `terms` with its term, built on first use.
    /// A change to `terms` after the first call does not reach the result.
    pub(crate) fn term_aliases(&self) -> &HashMap<String, String> {
        self.compiled.term_aliases.get_or_init(|| alias_map(&self.terms))
    }

    pub(crate) fn rule_options(&self) -> RuleOptions {
        RuleOptions {
            line_length: self.line_length,
            markdown_line_length: self.markdown_line_length,
            fragment_words: self.fragment_words,
        }
    }

    pub(crate) fn doc_style(&self) -> DocStyle {
        DocStyle {
            docstring: self.docstring_style,
            lua_doc: self.lua_doc_style,
            scaladoc: self.scaladoc_style,
            js_doc: self.js_doc_style,
            ruby_doc: self.ruby_doc_style,
        }
    }

    /// Returns the options that `proseloot` reads a file with.
    pub(crate) fn reading(&self) -> ReadOptions<'_> {
        ReadOptions {
            doc_style: self.doc_style(),
            block_patterns: self.block_patterns(),
            token_patterns: self.token_patterns(),
            tags: self.tags(),
            // A comment of a directive of Tersely, such as `tersely: off`, holds no prose.
            directive_prefixes: &["tersely"],
        }
    }

    /// Returns the project line and paragraph tags, which a `Config` builds once.
    pub(crate) fn tags(&self) -> &Tags {
        self.compiled.tags.get_or_init(|| Tags::new(&self.line_tags, &self.paragraph_tags))
    }

    /// Returns the compiled `block-ignores`, which a `Config` builds once.
    pub(crate) fn block_patterns(&self) -> &[IgnorePattern] {
        self.compiled.block_ignores.get_or_init(|| compile_ignore_patterns(&self.block_ignores))
    }

    /// Returns the compiled `token-ignores`, which a `Config` builds once.
    pub(crate) fn token_patterns(&self) -> &[IgnorePattern] {
        self.compiled.token_ignores.get_or_init(|| compile_ignore_patterns(&self.token_ignores))
    }

    /// Returns the severity that each changed rule has in `path`.
    /// A glob of `per-file-severity` that matches the path overrides `severity`.
    /// When two matching globs set one rule, the glob that the file writes later wins.
    pub(crate) fn severities(&self, path: &str) -> Cow<'_, BTreeMap<String, Severity>> {
        let mut matching =
            self.per_file_severity.0.iter().filter(|(glob, _)| matches(path, std::slice::from_ref(glob))).peekable();
        if matching.peek().is_none() {
            return Cow::Borrowed(&self.severity);
        }
        let mut levels = self.severity.clone();
        for (_, rules) in matching {
            levels.extend(rules.iter().map(|(rule, level)| (rule.clone(), *level)));
        }
        Cow::Owned(levels)
    }

    /// Reports whether a check runs `rule`: `--select` names it, or `--select` is not there.
    pub(crate) fn runs(&self, rule: &str) -> bool {
        self.selected.is_empty() || self.selected.iter().any(|selected| selected == rule)
    }
}

/// The table `per-file-severity`: each glob with the severities that it sets, in the order of the file.
/// The order decides between two globs that match one path and set one rule, so a map that sorts its keys cannot hold
/// it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct GlobLevels(pub(crate) Vec<(String, BTreeMap<String, Severity>)>);

impl<'de> Deserialize<'de> for GlobLevels {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct Ordered;
        impl<'de> serde::de::Visitor<'de> for Ordered {
            type Value = GlobLevels;
            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a table from a glob to a table from a rule ID to a severity")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> std::result::Result<GlobLevels, A::Error> {
                let mut entries = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    entries.push(entry);
                }
                Ok(GlobLevels(entries))
            }
        }
        deserializer.deserialize_map(Ordered)
    }
}

impl Serialize for GlobLevels {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (glob, levels) in &self.0 {
            map.serialize_entry(glob, levels)?;
        }
        map.end()
    }
}

/// Finds the repository or project root whose configuration applies.
pub(crate) fn project_root() -> PathBuf {
    if let Some(root) = git_root(Path::new(".")) {
        return root;
    }
    let here = resolve_path(&std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    for folder in here.ancestors() {
        if folder.join(CONFIG_FILE).is_file() || folder.join(PYPROJECT_FILE).is_file() {
            return folder.to_path_buf();
        }
    }
    here
}

/// `ConfigArgs` holds the configuration options that the commands that read settings share.
#[derive(Args, Clone, Debug, Default)]
pub struct ConfigArgs {
    /// Read settings from PATH instead of discovering configuration.
    #[arg(long, value_name = "PATH")]
    pub config: Option<PathBuf>,
    /// Ignore configuration files and use defaults.
    #[arg(long)]
    pub isolated: bool,
}

impl ConfigArgs {
    /// Returns the settings that replace the discovered configuration under `root`, or `None` to discover it.
    fn fixed(&self, root: &Path) -> Result<Option<Config>> {
        if self.isolated {
            return Ok(Some(Config::default()));
        }
        self.config.as_deref().map(|path| load_config_file(path, Some(root), 0)).transpose()
    }

    /// Returns the resolver of the configuration under `root` that these options select.
    pub(crate) fn resolver(&self, root: &Path) -> Result<Resolver> {
        Ok(Resolver::new(root.to_path_buf(), self.fixed(root)?))
    }
}

#[derive(Args, Clone, Debug, Default)]
pub struct DiffArgs {
    /// Diff with ALGORITHM in place of the `diff-algorithm` of the configuration.
    #[arg(long, value_enum, value_name = "ALGORITHM")]
    pub diff_algorithm: Option<DiffAlgorithm>,
}

/// `CliOverrides` holds the settings from the command line that apply on top of each configuration that the resolver
/// loads.
#[derive(Clone, Debug)]
pub(crate) struct CliOverrides {
    pub(crate) exclude: Vec<String>,
    pub(crate) select: Vec<String>,
    pub(crate) use_directives: bool,
    pub(crate) diff_algorithm: Option<DiffAlgorithm>,
}

impl Default for CliOverrides {
    /// Returns overrides that change nothing.
    fn default() -> Self {
        Self {
            exclude: Vec::new(),
            select: Vec::new(),
            use_directives: Config::default().use_directives,
            diff_algorithm: None,
        }
    }
}

impl CliOverrides {
    fn apply(&self, config: &mut Config) {
        config.exclude.extend(self.exclude.iter().cloned());
        config.selected.clone_from(&self.select);
        config.use_directives = self.use_directives;
        if let Some(algorithm) = self.diff_algorithm {
            config.diff_algorithm = algorithm;
        }
    }
}

/// `Resolver` resolves per-folder configurations up to `root` and caches loaded tables.
pub(crate) struct Resolver {
    root: PathBuf,
    root_resolved: PathBuf,
    fixed: Option<Config>,
    overrides: Option<CliOverrides>,
    cache: HashMap<Option<PathBuf>, Arc<Config>>,
    /// This map holds the configuration file of each folder under the name of the caller, before the path resolves.
    named_folders: HashMap<PathBuf, Option<PathBuf>>,
    /// This map holds the configuration file of each resolved folder.
    folders: HashMap<PathBuf, Option<PathBuf>>,
}

impl Resolver {
    pub(crate) fn new(root: PathBuf, fixed: Option<Config>) -> Self {
        let root_resolved = resolve_path(&root);
        Self {
            root,
            root_resolved,
            fixed,
            overrides: None,
            cache: HashMap::new(),
            named_folders: HashMap::new(),
            folders: HashMap::new(),
        }
    }

    /// Applies `overrides` to each configuration that this resolver loads.
    #[must_use]
    pub(crate) fn with_overrides(mut self, overrides: CliOverrides) -> Self {
        self.overrides = Some(overrides);
        self
    }

    pub(crate) fn source(&mut self, key: &str) -> Option<PathBuf> {
        if self.fixed.is_some() {
            return None;
        }
        let target = self.root.join(key);
        let parent = target.parent().unwrap_or(&self.root).to_path_buf();
        self.folder_source(&parent)
    }

    pub(crate) fn folder_source(&mut self, folder: &Path) -> Option<PathBuf> {
        if let Some(cached) = self.named_folders.get(folder) {
            return cached.clone();
        }
        let mut resolved = resolve_path(folder);
        // `resolved_folder_source` stops only at the root.
        // So a folder outside the root takes the configuration of the root.
        if !resolved.starts_with(&self.root_resolved) {
            resolved.clone_from(&self.root_resolved);
        }
        let found = self.resolved_folder_source(resolved);
        self.named_folders.insert(folder.to_path_buf(), found.clone());
        found
    }

    /// Finds the configuration file of the resolved folder `cur` or of its nearest ancestor under the root.
    fn resolved_folder_source(&mut self, cur: PathBuf) -> Option<PathBuf> {
        if let Some(cached) = self.folders.get(&cur) {
            return cached.clone();
        }
        let mut found = folder_config(&cur);
        if found.is_none()
            && cur != self.root_resolved
            && let Some(parent) = cur.parent()
        {
            found = self.resolved_folder_source(parent.to_path_buf());
        }
        self.folders.insert(cur, found.clone());
        found
    }

    pub(crate) fn load(&mut self, source: Option<&Path>) -> Result<Arc<Config>> {
        let key = source.map(Path::to_path_buf);
        if let Some(cfg) = self.cache.get(&key) {
            return Ok(Arc::clone(cfg));
        }
        let mut config = if let Some(fixed) = &self.fixed {
            fixed.clone()
        } else if let Some(path) = source {
            load_config_file(path, Some(&self.root), 0)?
        } else {
            Config::default()
        };
        if let Some(overrides) = &self.overrides {
            overrides.apply(&mut config);
        }
        let config = Arc::new(config);
        self.cache.insert(key, Arc::clone(&config));
        Ok(config)
    }

    pub(crate) fn for_path(&mut self, key: &str) -> Result<Arc<Config>> {
        let src = self.source(key);
        self.load(src.as_deref())
    }

    pub(crate) fn for_folder(&mut self, folder: &Path) -> Result<Arc<Config>> {
        let src = if self.fixed.is_some() { None } else { self.folder_source(folder) };
        self.load(src.as_deref())
    }
}

fn folder_config(folder: &Path) -> Option<PathBuf> {
    let own = folder.join(CONFIG_FILE);
    if own.is_file() {
        return Some(own);
    }
    let pyproject = folder.join(PYPROJECT_FILE);
    if pyproject.is_file() {
        match read_raw(&pyproject) {
            // An invalid `pyproject.toml` is still the configuration of its folder, so its error shows.
            // No parent configuration applies in its place.
            Ok(Some(_)) | Err(_) => return Some(pyproject),
            Ok(None) => {}
        }
    }
    None
}

/// `RawConfig` holds the keys of a configuration file as written, each present only when the file sets it.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case", expecting = "a table of settings")]
struct RawConfig {
    block_ignores: Option<Vec<String>>,
    diff_algorithm: Option<DiffAlgorithm>,
    docstring_style: Option<DocstringStyle>,
    exclude: Option<Vec<String>>,
    extend: Option<String>,
    extensions: Option<BTreeMap<String, String>>,
    #[serde(default, deserialize_with = "at_least::<_, 0>")]
    fragment_words: Option<usize>,
    js_doc_style: Option<JsDocStyle>,
    #[serde(default, deserialize_with = "at_least::<_, 1>")]
    line_length: Option<usize>,
    line_tags: Option<Vec<String>>,
    lua_doc_style: Option<LuaDocStyle>,
    scaladoc_style: Option<ScaladocStyle>,
    ruby_doc_style: Option<RubyDocStyle>,
    #[serde(default, deserialize_with = "at_least::<_, 1>")]
    markdown_line_length: Option<usize>,
    min_severity: Option<Severity>,
    paragraph_tags: Option<Vec<String>>,
    per_file_severity: Option<GlobLevels>,
    required_version: Option<String>,
    severity: Option<BTreeMap<String, Severity>>,
    terms: Option<BTreeMap<String, Vec<String>>>,
    token_ignores: Option<Vec<String>>,
    trailers: Option<Vec<String>>,
}

/// `RemovedKeys` holds the keys that a configuration no longer takes.
/// `RawConfig` does not hold them, so the list of its keys does not name them.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct RemovedKeys {
    ignore: Option<serde::de::IgnoredAny>,
    per_file_ignores: Option<serde::de::IgnoredAny>,
    select: Option<serde::de::IgnoredAny>,
}

impl RemovedKeys {
    /// Fails with the replacement of the first key that the configuration at `path` holds.
    fn check(&self, path: &Path) -> Result<()> {
        let shown = path.display();
        let (key, replacement) = if self.select.is_some() {
            (
                "select",
                "a project takes every rule: write `--select RULES` on the command line to see some of them, or lower the level of a rule in `severity`",
            )
        } else if self.ignore.is_some() {
            (
                "ignore",
                "no setting turns a rule off: lower the level of the rule to \"suggestion\" in `severity`, or write a `tersely: ignore[Rule] reason` directive for one place",
            )
        } else if self.per_file_ignores.is_some() {
            (
                "per-file-ignores",
                "no setting turns a rule off: lower the level of the rule for the files of a glob in `per-file-severity`, such as `\"*.md\" = { LineBreak = \"suggestion\" }`, or write a `tersely: ignore[Rule] reason` directive for one place",
            )
        } else {
            return Ok(());
        };
        Err(Error::config(format!("{key} in {shown} is removed: {replacement}")))
    }
}

/// Reads a count that is at least `MIN`, and says so in the error for any other value.
fn at_least<'de, D: serde::Deserializer<'de>, const MIN: usize>(
    deserializer: D,
) -> std::result::Result<Option<usize>, D::Error> {
    struct AtLeast<const MIN: usize>;

    impl<const MIN: usize> serde::de::Visitor<'_> for AtLeast<MIN> {
        type Value = usize;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            if MIN == 0 { f.write_str("an integer of 0 or more") } else { f.write_str("a positive integer") }
        }

        fn visit_i64<E: serde::de::Error>(self, value: i64) -> std::result::Result<usize, E> {
            usize::try_from(value)
                .ok()
                .filter(|&count| count >= MIN)
                .ok_or_else(|| E::invalid_value(serde::de::Unexpected::Signed(value), &self))
        }
    }

    deserializer.deserialize_any(AtLeast::<MIN>).map(Some)
}

/// `Pyproject` is the part of `pyproject.toml` that holds the configuration.
#[derive(Deserialize)]
#[serde(expecting = "a table")]
struct Pyproject<T> {
    tool: Option<PyprojectTool<T>>,
}

#[derive(Deserialize)]
#[serde(expecting = "a table")]
struct PyprojectTool<T> {
    tersely: Option<T>,
}

impl RawConfig {
    /// Lets each key of `self` win over the same key of `base`.
    fn overlay(self, base: Self) -> Self {
        Self {
            block_ignores: self.block_ignores.or(base.block_ignores),
            diff_algorithm: self.diff_algorithm.or(base.diff_algorithm),
            docstring_style: self.docstring_style.or(base.docstring_style),
            exclude: self.exclude.or(base.exclude),
            extend: None,
            extensions: self.extensions.or(base.extensions),
            fragment_words: self.fragment_words.or(base.fragment_words),
            line_length: self.line_length.or(base.line_length),
            line_tags: self.line_tags.or(base.line_tags),
            lua_doc_style: self.lua_doc_style.or(base.lua_doc_style),
            scaladoc_style: self.scaladoc_style.or(base.scaladoc_style),
            js_doc_style: self.js_doc_style.or(base.js_doc_style),
            ruby_doc_style: self.ruby_doc_style.or(base.ruby_doc_style),
            markdown_line_length: self.markdown_line_length.or(base.markdown_line_length),
            min_severity: self.min_severity.or(base.min_severity),
            paragraph_tags: self.paragraph_tags.or(base.paragraph_tags),
            per_file_severity: self.per_file_severity.or(base.per_file_severity),
            required_version: self.required_version.or(base.required_version),
            severity: self.severity.or(base.severity),
            terms: self.terms.or(base.terms),
            token_ignores: self.token_ignores.or(base.token_ignores),
            trailers: self.trailers.or(base.trailers),
        }
    }

    /// Gives each key that the file does not set its default.
    fn into_config(self) -> Config {
        let default = Config::default();
        Config {
            exclude: self.exclude.unwrap_or(default.exclude),
            trailers: self.trailers.unwrap_or(default.trailers),
            severity: self.severity.unwrap_or(default.severity),
            per_file_severity: self.per_file_severity.unwrap_or(default.per_file_severity),
            min_severity: self.min_severity.unwrap_or(default.min_severity),
            line_length: self.line_length.unwrap_or(default.line_length),
            markdown_line_length: self.markdown_line_length.or(default.markdown_line_length),
            fragment_words: self.fragment_words.unwrap_or(default.fragment_words),
            line_tags: self.line_tags.unwrap_or(default.line_tags),
            paragraph_tags: self.paragraph_tags.unwrap_or(default.paragraph_tags),
            block_ignores: self.block_ignores.unwrap_or(default.block_ignores),
            token_ignores: self.token_ignores.unwrap_or(default.token_ignores),
            terms: self.terms.unwrap_or(default.terms),
            diff_algorithm: self.diff_algorithm.unwrap_or(default.diff_algorithm),
            extensions: self.extensions.unwrap_or(default.extensions),
            docstring_style: self.docstring_style.unwrap_or(default.docstring_style),
            lua_doc_style: self.lua_doc_style.unwrap_or(default.lua_doc_style),
            scaladoc_style: self.scaladoc_style.unwrap_or(default.scaladoc_style),
            js_doc_style: self.js_doc_style.unwrap_or(default.js_doc_style),
            ruby_doc_style: self.ruby_doc_style.unwrap_or(default.ruby_doc_style),
            required_version: self.required_version.unwrap_or(default.required_version),
            use_directives: default.use_directives,
            selected: default.selected,
            compiled: Compiled::default(),
        }
    }

    /// Puts `base` before the globs that name a path, for a file in a subfolder of the root.
    fn under(&mut self, base: &str) {
        if let Some(exclude) = self.exclude.take() {
            self.exclude = Some(exclude.into_iter().map(|glob| format!("{base}{glob}")).collect());
        }
        if let Some(levels) = self.per_file_severity.take() {
            self.per_file_severity =
                Some(GlobLevels(levels.0.into_iter().map(|(glob, rules)| (format!("{base}{glob}"), rules)).collect()));
        }
    }

    /// Checks what serde cannot, and drops the marker of each tag.
    fn check(&mut self, path: &Path) -> Result<()> {
        let shown = path.display();
        for (key, tags) in [("line-tags", &mut self.line_tags), ("paragraph-tags", &mut self.paragraph_tags)] {
            for tag in tags.iter().flatten() {
                if !TAG_RE.is_match(tag) {
                    return Err(Error::config(format!(
                        "invalid tag \"{tag}\" in {key} of {shown}: write a name such as \"@contract\", or a label such as \"Returns:\""
                    )));
                }
            }
            if let Some(tags) = tags {
                for tag in tags {
                    *tag = tag.trim_start_matches(['@', '\\']).to_string();
                }
            }
        }
        for (key, list) in [("block-ignores", &self.block_ignores), ("token-ignores", &self.token_ignores)] {
            for pattern in list.iter().flatten() {
                if let Err(err) = FancyRegex::new(pattern) {
                    return Err(Error::config(format!(
                        "invalid regular expression \"{pattern}\" in {key} of {shown}: {err}"
                    )));
                }
            }
        }
        for rule in self.severity.iter().flat_map(BTreeMap::keys) {
            if !is_suppressible(rule) {
                return Err(Error::config(format!("unknown rule \"{rule}\" in severity of {shown}")));
            }
        }
        for (glob, levels) in self.per_file_severity.iter().flat_map(|table| &table.0) {
            for rule in levels.keys() {
                if !is_suppressible(rule) {
                    return Err(Error::config(format!(
                        "unknown rule \"{rule}\" for \"{glob}\" in per-file-severity of {shown}"
                    )));
                }
            }
        }
        for (ext, target) in self.extensions.iter().flatten() {
            if !EXT_RE.is_match(ext) || !EXT_RE.is_match(target) {
                return Err(Error::config(format!(
                    "extensions in {shown} must be a table from an extension to an extension, such as inc = \"cpp\""
                )));
            }
        }
        if let Some(terms) = &self.terms {
            check_terms(terms, path)?;
        }
        if let Some(required) = self.required_version.as_deref().filter(|required| !required.is_empty()) {
            let current = env!("CARGO_PKG_VERSION");
            let meets = version_meets(current, required)
                .map_err(|err| Error::config(format!("required-version in {shown}: {err}")))?;
            if !meets {
                return Err(Error::config(format!(
                    "required-version in {shown} asks for Tersely {required}, and this is {current}"
                )));
            }
        }
        Ok(())
    }
}

/// Checks that each name of `terms` is not empty and appears once.
fn check_terms(terms: &BTreeMap<String, Vec<String>>, path: &Path) -> Result<()> {
    let shown = path.display();
    let mut seen: HashSet<String> = HashSet::new();
    let lower_keys: HashSet<String> = terms.keys().map(|k| k.to_lowercase()).collect();
    for (term, others) in terms {
        for name in std::iter::once(term).chain(others.iter()) {
            if name.trim().is_empty() {
                return Err(Error::config(format!("an empty name for \"{term}\" in terms of {shown}")));
            }
        }
        for other in others {
            let low = other.to_lowercase();
            if seen.contains(&low) || lower_keys.contains(&low) {
                return Err(Error::config(format!(
                    "\"{other}\" in terms of {shown} is in two places: name it once, as a term or as another name"
                )));
            }
            seen.insert(low);
        }
    }
    Ok(())
}

static TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A(?:[@\\]?[A-Za-z][A-Za-z0-9_-]*|[A-Za-z][A-Za-z0-9_-]*:)\z"));

static EXT_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A\w+\z"));

static VERSION_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A(\d+(?:\.\d+)*)(?:(a|b|rc)(\d+))?(?:\.dev(\d+))?\z"));

static SPEC_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A\s*(==|!=|>=|<=|>|<)\s*(\S+?)\s*\z"));

fn read_raw(path: &Path) -> Result<Option<RawConfig>> {
    if !path.is_file() {
        return Err(Error::config(format!("{} does not exist", path.display())));
    }
    let raw = fs::read_to_string(path).map_err(|err| Error::path_io(path, err))?;
    let invalid =
        |err: toml::de::Error| Error::config(format!("{} is not a valid configuration: {err}", path.display()));
    let in_pyproject = path.file_name().and_then(|s| s.to_str()) == Some(PYPROJECT_FILE);
    if let Some(removed) = parse_settings::<RemovedKeys>(&raw, in_pyproject).map_err(invalid)? {
        removed.check(path)?;
    }
    parse_settings(&raw, in_pyproject).map_err(invalid)
}

/// Reads the settings of type `T` from a configuration file, or from `[tool.tersely]` of a `pyproject.toml`.
fn parse_settings<T: serde::de::DeserializeOwned>(
    raw: &str,
    in_pyproject: bool,
) -> std::result::Result<Option<T>, toml::de::Error> {
    if in_pyproject {
        let pyproject: Pyproject<T> = toml::from_str(raw)?;
        return Ok(pyproject.tool.and_then(|tool| tool.tersely));
    }
    toml::from_str(raw).map(Some)
}

/// Loads settings from `path`, resolving relative `extend` chains and subdirectory globs.
pub(crate) fn load_config_file(path: &Path, root: Option<&Path>, depth: usize) -> Result<Config> {
    Ok(load_raw(path, root, depth)?.into_config())
}

fn load_raw(path: &Path, root: Option<&Path>, depth: usize) -> Result<RawConfig> {
    let Some(mut own) = read_raw(path)? else {
        return Ok(RawConfig::default());
    };
    own.check(path)?;
    let folder = resolve_path(path).parent().unwrap_or(path).to_path_buf();
    if let Some(r) = root {
        let root_resolved = resolve_path(r);
        if folder != root_resolved
            && folder.starts_with(&root_resolved)
            && let Ok(rel) = folder.strip_prefix(&root_resolved)
        {
            own.under(&format!("{}/", rel.to_string_lossy().replace('\\', "/")));
        }
    }
    let Some(extend) = own.extend.take() else {
        return Ok(own);
    };
    if depth >= 10 {
        return Err(Error::config(format!("extend in {} goes through more than 10 files", path.display())));
    }
    let parent_path = clean_path(&path.parent().unwrap_or_else(|| Path::new(".")).join(extend));
    Ok(own.overlay(load_raw(&parent_path, root, depth + 1)?))
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct VersionKey {
    release: [u64; 4],
    phase: (u8, u64),
    dev: u64,
}

fn version_key(text: &str) -> Result<VersionKey> {
    let caps = VERSION_RE
        .captures(text)
        .ok_or_else(|| Error::config(format!("\"{text}\" is not a version, such as 0.0.4")))?;
    // THE IMPLEMENTATION BELOW IS NON-OBVIOUS AND NEEDS A COMMENT EXPLAINING THE RATIONALE.
    let mut release = [0u64; 4];
    for (idx, part) in caps[1].split('.').enumerate() {
        if idx < 4 {
            release[idx] =
                part.parse().map_err(|_| Error::config(format!("\"{text}\" is not a version, such as 0.0.4")))?;
        }
    }
    let phase = match caps.get(2).map(|m| m.as_str()) {
        Some("a") => (0, caps[3].parse::<u64>().unwrap_or(0)),
        Some("b") => (1, caps[3].parse::<u64>().unwrap_or(0)),
        Some("rc") => (2, caps[3].parse::<u64>().unwrap_or(0)),
        _ => (3, 0),
    };
    // A release sorts after each of its `.dev` versions, such as `0.0.4` after `0.0.4.dev1`.
    let dev = caps.get(4).and_then(|m| m.as_str().parse::<u64>().ok()).unwrap_or(1 << 30);
    Ok(VersionKey { release, phase, dev })
}

/// `Comparison` is the comparison of a specifier such as `>=0.0.4`.
#[derive(Clone, Copy)]
enum Comparison {
    Equal,
    NotEqual,
    AtLeast,
    AtMost,
    Above,
    Below,
}

impl Comparison {
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "==" => Self::Equal,
            "!=" => Self::NotEqual,
            ">=" => Self::AtLeast,
            "<=" => Self::AtMost,
            ">" => Self::Above,
            "<" => Self::Below,
            _ => return None,
        })
    }

    fn holds(self, have: VersionKey, target: VersionKey) -> bool {
        match self {
            Self::Equal => have == target,
            Self::NotEqual => have != target,
            Self::AtLeast => have >= target,
            Self::AtMost => have <= target,
            Self::Above => have > target,
            Self::Below => have < target,
        }
    }
}

fn version_meets(version: &str, specifier: &str) -> Result<bool> {
    let re = &*SPEC_RE;
    let have = version_key(version)?;
    for clause in specifier.split(',') {
        let not_a_comparison = || Error::config(format!("\"{}\" is not a comparison, such as >=0.0.4", clause.trim()));
        let caps = re.captures(clause).ok_or_else(not_a_comparison)?;
        let comparison = Comparison::parse(&caps[1]).ok_or_else(not_a_comparison)?;
        if !comparison.holds(have, version_key(&caps[2])?) {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_version_checks_pep440() -> std::result::Result<(), Box<dyn std::error::Error>> {
        assert!(version_meets("0.0.4", ">=0.0.4,<0.1")?);
        assert!(!version_meets("0.0.4", ">=0.0.5")?);
        assert!(version_meets("0.0.4a1", "<0.0.4")?);
        assert!(version_meets("0.0.4.dev1", "<0.0.4")?);
        assert!(!version_meets("0.0.4.dev1", "<0.0.4a0")?);
        Ok(())
    }

    type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

    fn load_text(text: &str) -> std::result::Result<Config, Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join(".tersely.toml");
        fs::write(&path, text)?;
        Ok(load_config_file(&path, Some(tmp.path()), 0)?)
    }

    fn rejected(text: &str) -> TestResult {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join(".tersely.toml");
        fs::write(&path, text)?;
        assert!(load_config_file(&path, Some(tmp.path()), 0).is_err(), "{text}");
        Ok(())
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_string()).collect()
    }

    #[test]
    fn the_terms_in_the_configuration() -> TestResult {
        let config = load_text("[terms]\nrow = [\"record\", \"entry\"]\n")?;
        assert_eq!(config.terms, BTreeMap::from([("row".to_string(), strings(&["record", "entry"]))]));
        for text in [
            "terms = [\"row\"]\n",
            "[terms]\nrow = \"record\"\n",
            "[terms]\nrow = [\"record\"]\ncell = [\"Record\"]\n",
            "[terms]\nrow = [\"record\"]\nrecord = [\"entry\"]\n",
            "[terms]\nrow = [\" \"]\n",
        ] {
            rejected(text)?;
        }
        Ok(())
    }

    #[test]
    fn the_tags_in_the_configuration() -> TestResult {
        let config = load_text("line-tags = [\"@exposed\"]\nparagraph-tags = [\"contract\"]\n")?;
        assert_eq!((config.line_tags, config.paragraph_tags), (strings(&["exposed"]), strings(&["contract"])));
        rejected("line-tags = \"exposed\"\n")?;
        let config = load_text("line-tags = [\"Guide:\"]\nparagraph-tags = [\"cause:\"]\n")?;
        assert_eq!((config.line_tags, config.paragraph_tags), (strings(&["Guide:"]), strings(&["cause:"])));
        for wrong in ["Two words:", "Guide::", ":"] {
            rejected(&format!("line-tags = [\"{wrong}\"]\n"))?;
        }
        Ok(())
    }

    #[test]
    fn the_patterns_are_in_the_configuration() -> TestResult {
        let config = load_text("block-ignores = ['(?s)a.*b']\ntoken-ignores = ['x+']\n")?;
        assert_eq!((config.block_ignores, config.token_ignores), (strings(&["(?s)a.*b"]), strings(&["x+"])));
        for text in
            ["block-ignores = \"a\"\n", "token-ignores = [1]\n", "block-ignores = ['(a']\n", "token-ignores = ['[']\n"]
        {
            rejected(text)?;
        }
        Ok(())
    }

    #[test]
    fn the_diff_algorithm_of_the_configuration_takes_the_four_names_of_git_and_defaults_to_myers() -> TestResult {
        assert_eq!(load_text("")?.diff_algorithm, DiffAlgorithm::Myers);
        for (name, algorithm) in [
            ("myers", DiffAlgorithm::Myers),
            ("minimal", DiffAlgorithm::Minimal),
            ("patience", DiffAlgorithm::Patience),
            ("histogram", DiffAlgorithm::Histogram),
        ] {
            assert_eq!(load_text(&format!("diff-algorithm = \"{name}\"\n"))?.diff_algorithm, algorithm);
        }
        Ok(())
    }

    #[test]
    fn an_unknown_diff_algorithm_in_the_configuration_fails_with_the_four_names() -> TestResult {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join(".tersely.toml");
        fs::write(&path, "diff-algorithm = \"bogus\"\n")?;
        let message = load_config_file(&path, Some(tmp.path()), 0).err().map(|err| err.to_string()).unwrap_or_default();
        for name in ["myers", "minimal", "patience", "histogram"] {
            assert!(message.contains(&format!("`{name}`")), "{message}");
        }
        Ok(())
    }

    #[test]
    fn the_flag_of_the_diff_algorithm_wins_over_the_key() -> TestResult {
        let mut config = load_text("diff-algorithm = \"patience\"\n")?;
        CliOverrides::default().apply(&mut config);
        assert_eq!(config.diff_algorithm, DiffAlgorithm::Patience);
        CliOverrides { diff_algorithm: Some(DiffAlgorithm::Histogram), ..CliOverrides::default() }.apply(&mut config);
        assert_eq!(config.diff_algorithm, DiffAlgorithm::Histogram);
        Ok(())
    }

    fn load_error(text: &str) -> std::result::Result<String, Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join(".tersely.toml");
        fs::write(&path, text)?;
        Ok(load_config_file(&path, Some(tmp.path()), 0).err().map(|err| err.to_string()).unwrap_or_default())
    }

    #[test]
    fn a_key_that_turns_rules_off_is_an_error_that_names_its_replacement() -> TestResult {
        for (text, key, replacement) in [
            ("select = [\"Modals\"]\n", "select", "`--select RULES`"),
            ("ignore = [\"Modals\"]\n", "ignore", "`severity`"),
            ("[per-file-ignores]\n\"*.py\" = [\"Modals\"]\n", "per-file-ignores", "`per-file-severity`"),
        ] {
            let message = load_error(text)?;
            assert!(message.contains(&format!("{key} in ")) && message.contains("is removed"), "{message}");
            assert!(message.contains(replacement), "{message}");
        }
        Ok(())
    }

    #[test]
    fn a_level_is_error_warning_or_suggestion() -> TestResult {
        let config = load_text(
            "[severity]\nModals = \"suggestion\"\n[per-file-severity]\n\"*.md\" = { LineBreak = \"error\" }\n",
        )?;
        assert_eq!(config.severity.get("Modals"), Some(&Severity::Suggestion));
        assert_eq!(config.severities("a.md").get("LineBreak"), Some(&Severity::Error));
        for level in ["off", "none", "ignore", "Error", ""] {
            rejected(&format!("[severity]\nModals = \"{level}\"\n"))?;
            rejected(&format!("[per-file-severity]\n\"*.md\" = {{ Modals = \"{level}\" }}\n"))?;
        }
        rejected("[per-file-severity]\n\"*.md\" = { NoSuchRule = \"warning\" }\n")?;
        rejected("[per-file-severity]\n\"*.md\" = { Suppression = \"suggestion\" }\n")?;
        rejected("[severity]\nSuppression = \"suggestion\"\n")?;
        rejected("[per-file-severity]\n\"*.md\" = [\"Modals\"]\n")?;
        Ok(())
    }

    #[test]
    fn per_file_severity_overrides_severity_only_for_the_files_that_its_glob_matches() -> TestResult {
        let config = load_text(
            "[severity]\nModals = \"error\"\nSemicolon = \"suggestion\"\n[per-file-severity]\n\"*.md\" = { Modals = \"suggestion\" }\n",
        )?;
        let in_md = config.severities("docs/a.md");
        assert_eq!(
            (in_md.get("Modals"), in_md.get("Semicolon")),
            (Some(&Severity::Suggestion), Some(&Severity::Suggestion))
        );
        let in_py = config.severities("a.py");
        assert_eq!(
            (in_py.get("Modals"), in_py.get("Semicolon")),
            (Some(&Severity::Error), Some(&Severity::Suggestion))
        );
        assert!(matches!(in_py, Cow::Borrowed(_)));
        Ok(())
    }

    #[test]
    fn of_two_globs_that_set_one_rule_the_glob_that_the_file_writes_later_wins() -> TestResult {
        let config = load_text(
            "[per-file-severity]\n\"*.md\" = { Modals = \"suggestion\" }\n\"docs/*\" = { Modals = \"error\", Semicolon = \"suggestion\" }\n",
        )?;
        let levels = config.severities("docs/a.md");
        assert_eq!(levels.get("Modals"), Some(&Severity::Error));
        assert_eq!(levels.get("Semicolon"), Some(&Severity::Suggestion));
        assert_eq!(config.severities("a.md").get("Modals"), Some(&Severity::Suggestion));
        let written_backwards = load_text(
            "[per-file-severity]\n\"docs/*\" = { Modals = \"error\" }\n\"*.md\" = { Modals = \"suggestion\" }\n",
        )?;
        assert_eq!(written_backwards.severities("docs/a.md").get("Modals"), Some(&Severity::Suggestion));
        Ok(())
    }

    #[test]
    fn the_globs_of_per_file_severity_match_from_the_folder_of_the_configuration() -> TestResult {
        let tmp = tempfile::tempdir()?;
        fs::create_dir(tmp.path().join("sub"))?;
        let path = tmp.path().join("sub").join(".tersely.toml");
        fs::write(&path, "[per-file-severity]\n\"tests/*\" = { Modals = \"suggestion\" }\n")?;
        let config = load_config_file(&path, Some(tmp.path()), 0)?;
        assert_eq!(config.severities("sub/tests/a.py").get("Modals"), Some(&Severity::Suggestion));
        assert_eq!(config.severities("tests/a.py").get("Modals"), None);
        Ok(())
    }

    #[test]
    fn select_is_a_flag_and_no_key_sets_it() -> TestResult {
        let mut config = load_text("")?;
        assert!(config.runs("Modals") && config.runs("Suppression"));
        CliOverrides { select: strings(&["Modals"]), ..CliOverrides::default() }.apply(&mut config);
        assert!(config.runs("Modals") && !config.runs("Semicolon"));
        assert!(!serde_json::to_string(&config)?.contains("select"));
        Ok(())
    }

    #[test]
    fn the_default_style_is_google() {
        assert_eq!(Config::default().docstring_style, DocstringStyle::Google);
        assert_eq!(Config::default().scaladoc_style, ScaladocStyle::Markdown);
        assert_eq!(Config::default().ruby_doc_style, RubyDocStyle::Yard);
    }

    #[test]
    fn a_config_builds_its_tags_and_patterns_once() {
        let config = Config {
            line_tags: vec!["Guide:".to_string()],
            block_ignores: vec!["a+".to_string()],
            ..Config::default()
        };
        assert!(std::ptr::eq(config.tags(), config.tags()));
        assert!(std::ptr::eq(config.block_patterns(), config.block_patterns()));
        assert_eq!(config.tags().kind_of("Guide:"), Some(proseloot::TagKind::Line));
        assert_eq!(config.block_patterns().len(), 1);
        assert!(config.token_patterns().is_empty());
        assert_eq!(
            config,
            Config {
                line_tags: vec!["Guide:".to_string()],
                block_ignores: vec!["a+".to_string()],
                ..Config::default()
            }
        );
    }
}
