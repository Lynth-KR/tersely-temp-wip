// SPDX-License-Identifier: MIT
//! Project configuration loading, inheritance, and validation.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use clap::Args;
use fancy_regex::Regex as FancyRegex;
use regex::Regex;
use serde::Serialize;

use crate::comments::doc_formats::{DocStyle, DocstringStyle, LuaDocStyle};
use crate::diagnostic::Severity;
use crate::error::{Error, Result};
use crate::git::git_root;
use crate::paths::{clean_path, kind_path, matches, resolve_path};
use crate::rules::{RuleOptions, is_suppressible};
use crate::text::Tags;

pub(crate) const CONFIG_KEYS: &[&str] = &[
    "block-ignores",
    "docstring-style",
    "exclude",
    "extend",
    "extensions",
    "fragment-words",
    "ignore",
    "line-length",
    "line-tags",
    "lua-doc-style",
    "markdown-line-length",
    "min-severity",
    "paragraph-tags",
    "per-file-ignores",
    "required-version",
    "select",
    "severity",
    "terms",
    "token-ignores",
    "trailers",
];

/// Settings for a repository or folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Config {
    pub(crate) exclude: Vec<String>,
    pub(crate) select: Vec<String>,
    pub(crate) ignore: Vec<String>,
    pub(crate) trailers: Vec<String>,
    pub(crate) per_file_ignores: BTreeMap<String, Vec<String>>,
    pub(crate) severity: BTreeMap<String, Severity>,
    pub(crate) min_severity: Severity,
    pub(crate) line_length: usize,
    pub(crate) markdown_line_length: Option<usize>,
    pub(crate) fragment_words: usize,
    pub(crate) line_tags: Vec<String>,
    pub(crate) paragraph_tags: Vec<String>,
    pub(crate) block_ignores: Vec<String>,
    pub(crate) token_ignores: Vec<String>,
    pub(crate) terms: BTreeMap<String, Vec<String>>,
    pub(crate) extensions: BTreeMap<String, String>,
    pub(crate) docstring_style: DocstringStyle,
    pub(crate) lua_doc_style: LuaDocStyle,
    pub(crate) required_version: String,
    pub(crate) use_directives: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            exclude: Vec::new(),
            select: Vec::new(),
            ignore: Vec::new(),
            trailers: Vec::new(),
            per_file_ignores: BTreeMap::new(),
            severity: BTreeMap::new(),
            min_severity: Severity::Warning,
            line_length: 120,
            markdown_line_length: None,
            fragment_words: 3,
            line_tags: Vec::new(),
            paragraph_tags: Vec::new(),
            block_ignores: Vec::new(),
            token_ignores: Vec::new(),
            terms: BTreeMap::new(),
            extensions: BTreeMap::new(),
            docstring_style: DocstringStyle::Google,
            lua_doc_style: LuaDocStyle::LuaCats,
            required_version: String::new(),
            use_directives: true,
        }
    }
}

impl Config {
    /// Returns the path that determines the file kind after applying `extensions`.
    pub(crate) fn kind<'a>(&self, path: &'a str) -> Cow<'a, str> {
        kind_path(path, &self.extensions)
    }

    /// Returns rule limit options extracted from this configuration.
    pub(crate) fn rule_options(&self) -> RuleOptions {
        RuleOptions {
            line_length: self.line_length,
            markdown_line_length: self.markdown_line_length,
            fragment_words: self.fragment_words,
        }
    }

    /// Returns doc comment dialect options extracted from this configuration.
    pub(crate) fn doc_style(&self) -> DocStyle {
        DocStyle { docstring: self.docstring_style, lua_doc: self.lua_doc_style }
    }

    /// Returns project line and paragraph tags as hash sets.
    pub(crate) fn tags(&self) -> Tags {
        Tags::new(self.line_tags.iter().cloned(), self.paragraph_tags.iter().cloned())
    }

    /// Reports whether `rule` applies to `path` under `select`, `ignore`, and `per-file-ignores`.
    pub(crate) fn rule_enabled(&self, path: &str, rule: &str) -> bool {
        if rule == "Suppression" {
            return true;
        }
        if (!self.select.is_empty() && !self.select.iter().any(|r| r == rule)) || self.ignore.iter().any(|r| r == rule)
        {
            return false;
        }
        !self
            .per_file_ignores
            .iter()
            .any(|(glob, rules)| rules.iter().any(|r| r == rule) && matches(path, std::slice::from_ref(glob)))
    }
}

/// Finds the repository or project root whose configuration applies.
pub(crate) fn project_root() -> PathBuf {
    if let Some(root) = git_root(Path::new(".")) {
        return root;
    }
    let here = resolve_path(&std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    for folder in here.ancestors() {
        if folder.join(".tersely.toml").is_file() || folder.join("pyproject.toml").is_file() {
            return folder.to_path_buf();
        }
    }
    here
}

/// Configuration options shared between the commands that read settings.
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

/// Settings from the command line that apply on top of each configuration that the resolver loads.
#[derive(Clone, Debug)]
pub(crate) struct CliOverrides {
    pub(crate) exclude: Vec<String>,
    pub(crate) select: Vec<String>,
    pub(crate) ignore: Vec<String>,
    pub(crate) use_directives: bool,
}

impl CliOverrides {
    fn apply(&self, config: &mut Config) {
        config.exclude.extend(self.exclude.iter().cloned());
        if !self.select.is_empty() {
            config.select.clone_from(&self.select);
        }
        config.ignore.extend(self.ignore.iter().cloned());
        config.use_directives = self.use_directives;
    }
}

/// Resolves per-folder configurations up to `root` and caches loaded tables.
pub(crate) struct Resolver {
    root: PathBuf,
    root_resolved: PathBuf,
    fixed: Option<Config>,
    overrides: Option<CliOverrides>,
    cache: HashMap<Option<PathBuf>, Arc<Config>>,
    folders: HashMap<PathBuf, Option<PathBuf>>,
}

impl Resolver {
    pub(crate) fn new(root: PathBuf, fixed: Option<Config>) -> Self {
        let root_resolved = resolve_path(&root);
        Self { root, root_resolved, fixed, overrides: None, cache: HashMap::new(), folders: HashMap::new() }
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
        let mut cur = resolve_path(folder);
        if !cur.starts_with(&self.root_resolved) {
            cur.clone_from(&self.root_resolved);
        }
        if let Some(cached) = self.folders.get(&cur) {
            return cached.clone();
        }
        let mut found = folder_config(&cur);
        if found.is_none()
            && cur != self.root_resolved
            && let Some(parent) = cur.parent()
        {
            found = self.folder_source(parent);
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
    let own = folder.join(".tersely.toml");
    if own.is_file() {
        return Some(own);
    }
    let pyproject = folder.join("pyproject.toml");
    if pyproject.is_file() {
        match read_table(&pyproject) {
            Ok(Some(_)) | Err(_) => return Some(pyproject),
            Ok(None) => {}
        }
    }
    None
}

type RawConfigTable = (toml::map::Map<String, toml::Value>, &'static str);

fn read_table(path: &Path) -> Result<Option<RawConfigTable>> {
    if !path.is_file() {
        return Err(Error::config(format!("{} does not exist", path.display())));
    }
    let raw = fs::read_to_string(path).map_err(|err| Error::path_io(path, err))?;
    let table: toml::Table =
        toml::from_str(&raw).map_err(|err| Error::config(format!("{} is not valid TOML: {err}", path.display())))?;
    if path.file_name().and_then(|s| s.to_str()) != Some("pyproject.toml") {
        return Ok(Some((table, "")));
    }
    let Some(tool_val) = table.get("tool") else {
        return Ok(None);
    };
    let Some(tool) = tool_val.as_table() else {
        return Err(Error::config(format!("[tool] in {} must be a table", path.display())));
    };
    let Some(tersely_val) = tool.get("tersely") else {
        return Ok(None);
    };
    let Some(tersely) = tersely_val.as_table() else {
        return Err(Error::config(format!("[tool.tersely] in {} must be a table", path.display())));
    };
    Ok(Some((tersely.clone(), "[tool.tersely] ")))
}

/// Loads settings from `path`, resolving relative `extend` chains and subdirectory globs.
pub(crate) fn load_config_file(path: &Path, root: Option<&Path>, depth: usize) -> Result<Config> {
    let Some((data, prefix)) = read_table(path)? else {
        return Ok(Config::default());
    };
    let mut own = parse_config(&data, path, prefix)?;
    let folder = resolve_path(path).parent().unwrap_or(path).to_path_buf();
    let mut base = String::new();
    if let Some(r) = root {
        let root_resolved = resolve_path(r);
        if folder != root_resolved
            && folder.starts_with(&root_resolved)
            && let Ok(rel) = folder.strip_prefix(&root_resolved)
        {
            base = format!("{}/", rel.to_string_lossy().replace('\\', "/"));
        }
    }
    if !base.is_empty() {
        own.exclude = own.exclude.into_iter().map(|g| format!("{base}{g}")).collect();
        own.per_file_ignores =
            own.per_file_ignores.into_iter().map(|(g, rules)| (format!("{base}{g}"), rules)).collect();
    }
    let Some(extend_val) = data.get("extend") else {
        return Ok(own);
    };
    let Some(extend) = extend_val.as_str() else {
        return Err(Error::config(format!(
            "{prefix}extend in {} must be the path of another configuration file",
            path.display()
        )));
    };
    if depth >= 10 {
        return Err(Error::config(format!("{prefix}extend in {} goes through more than 10 files", path.display())));
    }
    let parent_path = clean_path(&path.parent().unwrap_or_else(|| Path::new(".")).join(extend));
    let mut merged = load_config_file(&parent_path, root, depth + 1)?;
    apply_present_keys(&mut merged, &own, &data);
    Ok(merged)
}

fn apply_present_keys(target: &mut Config, own: &Config, data: &toml::map::Map<String, toml::Value>) {
    for key in data.keys() {
        match key.as_str() {
            "exclude" => target.exclude.clone_from(&own.exclude),
            "select" => target.select.clone_from(&own.select),
            "ignore" => target.ignore.clone_from(&own.ignore),
            "trailers" => target.trailers.clone_from(&own.trailers),
            "per-file-ignores" => target.per_file_ignores.clone_from(&own.per_file_ignores),
            "severity" => target.severity.clone_from(&own.severity),
            "min-severity" => target.min_severity = own.min_severity,
            "line-length" => target.line_length = own.line_length,
            "markdown-line-length" => target.markdown_line_length = own.markdown_line_length,
            "fragment-words" => target.fragment_words = own.fragment_words,
            "line-tags" => target.line_tags.clone_from(&own.line_tags),
            "paragraph-tags" => target.paragraph_tags.clone_from(&own.paragraph_tags),
            "block-ignores" => target.block_ignores.clone_from(&own.block_ignores),
            "token-ignores" => target.token_ignores.clone_from(&own.token_ignores),
            "terms" => target.terms.clone_from(&own.terms),
            "extensions" => target.extensions.clone_from(&own.extensions),
            "docstring-style" => target.docstring_style = own.docstring_style,
            "lua-doc-style" => target.lua_doc_style = own.lua_doc_style,
            "required-version" => target.required_version.clone_from(&own.required_version),
            _ => {}
        }
    }
}

fn parse_string_list(val: &toml::Value) -> Option<Vec<String>> {
    let arr = val.as_array()?;
    arr.iter().map(|item| item.as_str().map(str::to_string)).collect()
}

fn parse_min_usize(val: &toml::Value, min: i64) -> Option<usize> {
    let num = val.as_integer().filter(|&v| v >= min)?;
    usize::try_from(num).ok()
}

fn tag_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A(?:[@\\]?[A-Za-z][A-Za-z0-9_-]*|[A-Za-z][A-Za-z0-9_-]*:)\z"))
}

fn ext_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\w+\z"))
}

fn version_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A(\d+(?:\.\d+)*)(?:(a|b|rc)(\d+))?(?:\.dev(\d+))?\z"))
}

fn spec_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\s*(==|!=|>=|<=|>|<)\s*(\S+?)\s*\z"))
}

fn parse_list_fields(
    data: &toml::map::Map<String, toml::Value>,
    cfg: &mut Config,
    path: &Path,
    prefix: &str,
) -> Result<()> {
    for key in
        ["block-ignores", "exclude", "ignore", "line-tags", "paragraph-tags", "select", "token-ignores", "trailers"]
    {
        if let Some(val) = data.get(key) {
            let list = parse_string_list(val).ok_or_else(|| {
                Error::config(format!("{prefix}{key} in {} must be a list of strings", path.display()))
            })?;
            match key {
                "block-ignores" => cfg.block_ignores = list,
                "exclude" => cfg.exclude = list,
                "ignore" => cfg.ignore = list,
                "line-tags" => cfg.line_tags = list,
                "paragraph-tags" => cfg.paragraph_tags = list,
                "select" => cfg.select = list,
                "token-ignores" => cfg.token_ignores = list,
                "trailers" => cfg.trailers = list,
                _ => {}
            }
        }
    }

    let re = tag_re();
    for (key, list) in [("line-tags", &cfg.line_tags), ("paragraph-tags", &cfg.paragraph_tags)] {
        for tag in list {
            if !re.is_match(tag) {
                return Err(Error::config(format!(
                    "invalid tag \"{tag}\" in {prefix}{key} of {}: write a name such as \"@contract\", or a label such as \"Returns:\"",
                    path.display()
                )));
            }
        }
    }
    cfg.line_tags = cfg.line_tags.iter().map(|t| t.trim_start_matches(['@', '\\']).to_string()).collect();
    cfg.paragraph_tags = cfg.paragraph_tags.iter().map(|t| t.trim_start_matches(['@', '\\']).to_string()).collect();

    for (key, list) in [("block-ignores", &cfg.block_ignores), ("token-ignores", &cfg.token_ignores)] {
        for pattern in list {
            if let Err(err) = FancyRegex::new(pattern) {
                return Err(Error::config(format!(
                    "invalid regular expression \"{pattern}\" in {prefix}{key} of {}: {err}",
                    path.display()
                )));
            }
        }
    }

    for (key, list) in [("ignore", &cfg.ignore), ("select", &cfg.select)] {
        for rule in list {
            if !is_suppressible(rule) {
                return Err(Error::config(format!("unknown rule \"{rule}\" in {prefix}{key} of {}", path.display())));
            }
        }
    }
    Ok(())
}

fn parse_severity_and_limits(
    data: &toml::map::Map<String, toml::Value>,
    cfg: &mut Config,
    path: &Path,
    prefix: &str,
) -> Result<()> {
    if let Some(val) = data.get("severity") {
        let tbl = val.as_table().ok_or_else(|| {
            Error::config(format!("{prefix}severity in {} must be a table of rule IDs", path.display()))
        })?;
        for (rule, level_val) in tbl {
            if !is_suppressible(rule) {
                return Err(Error::config(format!(
                    "unknown rule \"{rule}\" in {prefix}severity of {}",
                    path.display()
                )));
            }
            let level_str = level_val.as_str().unwrap_or("");
            let sev = Severity::parse(level_str).ok_or_else(|| {
                Error::config(format!(
                    "{prefix}severity.{rule} in {} must be one of suggestion, warning, error",
                    path.display()
                ))
            })?;
            cfg.severity.insert(rule.clone(), sev);
        }
    }

    if let Some(val) = data.get("min-severity") {
        let level = val.as_str().unwrap_or("");
        cfg.min_severity = Severity::parse(level).ok_or_else(|| {
            Error::config(format!(
                "{prefix}min-severity in {} must be one of suggestion, warning, error",
                path.display()
            ))
        })?;
    }

    if let Some(val) = data.get("line-length") {
        cfg.line_length = parse_min_usize(val, 1).ok_or_else(|| {
            Error::config(format!("{prefix}line-length in {} must be a positive integer", path.display()))
        })?;
    }

    if let Some(val) = data.get("markdown-line-length") {
        cfg.markdown_line_length = Some(parse_min_usize(val, 1).ok_or_else(|| {
            Error::config(format!("{prefix}markdown-line-length in {} must be a positive integer", path.display()))
        })?);
    }

    if let Some(val) = data.get("fragment-words") {
        cfg.fragment_words = parse_min_usize(val, 0).ok_or_else(|| {
            Error::config(format!("{prefix}fragment-words in {} must be an integer of 0 or more", path.display()))
        })?;
    }
    Ok(())
}

fn parse_styles_and_version(
    data: &toml::map::Map<String, toml::Value>,
    cfg: &mut Config,
    path: &Path,
    prefix: &str,
) -> Result<()> {
    if let Some(val) = data.get("docstring-style") {
        let style = val.as_str().unwrap_or("");
        cfg.docstring_style = DocstringStyle::parse(style).ok_or_else(|| {
            let names: Vec<_> = DocstringStyle::ALL.iter().map(|style| style.name()).collect();
            Error::config(format!("{prefix}docstring-style in {} must be one of {}", path.display(), names.join(", ")))
        })?;
    }

    if let Some(val) = data.get("lua-doc-style") {
        let style = val.as_str().unwrap_or("");
        cfg.lua_doc_style = LuaDocStyle::parse(style).ok_or_else(|| {
            let names: Vec<_> = LuaDocStyle::ALL.iter().map(|style| style.name()).collect();
            Error::config(format!("{prefix}lua-doc-style in {} must be one of {}", path.display(), names.join(", ")))
        })?;
    }

    if let Some(val) = data.get("extensions") {
        let err_msg = || {
            Error::config(format!(
                "{prefix}extensions in {} must be a table from an extension to an extension, such as inc = \"cpp\"",
                path.display()
            ))
        };
        let tbl = val.as_table().ok_or_else(err_msg)?;
        let re = ext_re();
        for (k, v_val) in tbl {
            let v = v_val.as_str().ok_or_else(err_msg)?;
            if !re.is_match(k) || !re.is_match(v) {
                return Err(err_msg());
            }
            cfg.extensions.insert(k.clone(), v.to_string());
        }
    }

    if let Some(val) = data.get("required-version") {
        let required = val.as_str().ok_or_else(|| {
            Error::config(format!(
                "{prefix}required-version in {} must be a string, such as \">=0.0.4\"",
                path.display()
            ))
        })?;
        cfg.required_version = required.to_string();
        if !required.is_empty() {
            let current = env!("CARGO_PKG_VERSION");
            let meets = version_meets(current, required)
                .map_err(|err| Error::config(format!("{prefix}required-version in {}: {err}", path.display())))?;
            if !meets {
                return Err(Error::config(format!(
                    "{prefix}required-version in {} asks for Tersely {required}, and this is {current}",
                    path.display()
                )));
            }
        }
    }
    Ok(())
}

fn parse_terms_and_ignores(
    data: &toml::map::Map<String, toml::Value>,
    cfg: &mut Config,
    path: &Path,
    prefix: &str,
) -> Result<()> {
    if let Some(val) = data.get("terms") {
        let err_msg = || {
            Error::config(format!(
                "{prefix}terms in {} must be a table from a term to a list of other names",
                path.display()
            ))
        };
        let tbl = val.as_table().ok_or_else(err_msg)?;
        let mut parsed_terms = BTreeMap::new();
        for (term, others_val) in tbl {
            let others = parse_string_list(others_val).ok_or_else(err_msg)?;
            parsed_terms.insert(term.clone(), others);
        }
        let mut seen: HashSet<String> = HashSet::new();
        let lower_keys: HashSet<String> = parsed_terms.keys().map(|k| k.to_lowercase()).collect();
        for (term, others) in &parsed_terms {
            for name in std::iter::once(term).chain(others.iter()) {
                if name.trim().is_empty() {
                    return Err(Error::config(format!(
                        "an empty name for \"{term}\" in {prefix}terms of {}",
                        path.display()
                    )));
                }
            }
            for other in others {
                let low = other.to_lowercase();
                if seen.contains(&low) || lower_keys.contains(&low) {
                    return Err(Error::config(format!(
                        "\"{other}\" in {prefix}terms of {} is in two places: name it once, as a term or as another name",
                        path.display()
                    )));
                }
                seen.insert(low);
            }
        }
        cfg.terms = parsed_terms;
    }

    if let Some(val) = data.get("per-file-ignores") {
        let err_msg = || {
            Error::config(format!(
                "{prefix}per-file-ignores in {} must be a table of lists of rule IDs",
                path.display()
            ))
        };
        let tbl = val.as_table().ok_or_else(err_msg)?;
        for (glob, rules_val) in tbl {
            let rules = parse_string_list(rules_val).ok_or_else(err_msg)?;
            for rule in &rules {
                if !is_suppressible(rule) {
                    return Err(Error::config(format!(
                        "unknown rule \"{rule}\" for \"{glob}\" in {prefix}per-file-ignores of {}",
                        path.display()
                    )));
                }
            }
            cfg.per_file_ignores.insert(glob.clone(), rules);
        }
    }
    Ok(())
}

fn parse_config(data: &toml::map::Map<String, toml::Value>, path: &Path, prefix: &str) -> Result<Config> {
    for key in data.keys() {
        if !CONFIG_KEYS.contains(&key.as_str()) {
            return Err(Error::config(format!(
                "unknown key \"{key}\" in {prefix}{}: the keys are {}",
                path.display(),
                CONFIG_KEYS.join(", ")
            )));
        }
    }
    let mut cfg = Config::default();
    parse_list_fields(data, &mut cfg, path, prefix)?;
    parse_severity_and_limits(data, &mut cfg, path, prefix)?;
    parse_styles_and_version(data, &mut cfg, path, prefix)?;
    parse_terms_and_ignores(data, &mut cfg, path, prefix)?;
    Ok(cfg)
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct VersionKey {
    release: [u64; 4],
    phase: (u8, u64),
    dev: u64,
}

fn version_key(text: &str) -> Result<VersionKey> {
    let caps = version_re()
        .captures(text)
        .ok_or_else(|| Error::config(format!("\"{text}\" is not a version, such as 0.0.4")))?;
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
    let dev = caps.get(4).and_then(|m| m.as_str().parse::<u64>().ok()).unwrap_or(1 << 30);
    Ok(VersionKey { release, phase, dev })
}

pub(crate) fn version_meets(version: &str, specifier: &str) -> Result<bool> {
    let re = spec_re();
    let have = version_key(version)?;
    for clause in specifier.split(',') {
        let caps = re
            .captures(clause)
            .ok_or_else(|| Error::config(format!("\"{}\" is not a comparison, such as >=0.0.4", clause.trim())))?;
        let target = version_key(&caps[2])?;
        let ok = match &caps[1] {
            "==" => have == target,
            "!=" => have != target,
            ">=" => have >= target,
            "<=" => have <= target,
            ">" => have > target,
            "<" => have < target,
            _ => false,
        };
        if !ok {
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
    fn the_default_style_is_google() {
        assert_eq!(Config::default().docstring_style, DocstringStyle::Google);
    }
}
