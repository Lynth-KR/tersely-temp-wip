// SPDX-License-Identifier: MIT
//! This module deserializes raw TOML configuration files, validates their values, and resolves `extend` chains.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;
use serde::Deserialize;

use crate::infra::diff::DiffAlgorithm;
use crate::infra::paths::{normalized_path, resolve_path};
use crate::outcome::diagnostic::Severity;
use crate::outcome::error::{Error, Result};
use crate::parse::{
    DocFormat, DocTags, FORMATS, FileKind, KEYS, LayerTags, ProjectTags, TagConvention, TagHandling, doc_format_named,
};
use crate::rules::{is_rule_id, is_suppressible};

use super::doc_formats::RawDocFormatByLanguage;
use super::version;
use super::{Compiled, Config, GlobSeverities, GlobTable, PYPROJECT_FILE, chain_globs};

/// `RawConfig` contains the keys of a configuration file as written, each present only when the file sets it.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case", expecting = "a table of settings")]
pub(super) struct RawConfig {
    block_ignores: Option<Vec<String>>,
    diff_algorithm: Option<DiffAlgorithm>,
    doc_comments: Option<RawDocComments>,
    doc_formats: Option<RawDocFormatByLanguage>,
    exclude: Option<Vec<String>>,
    extend: Option<String>,
    extend_associations: Option<GlobTable<String>>,
    extend_per_file_severity: Option<GlobSeverities>,
    associations: Option<GlobTable<String>>,
    #[serde(default, deserialize_with = "deserialize_at_least::<_, 0>")]
    fragment_words: Option<usize>,
    #[serde(default, deserialize_with = "deserialize_at_least::<_, 1>")]
    line_length: Option<usize>,
    line_tags: Option<Vec<String>>,
    lowercase_words: Option<Vec<String>>,
    #[serde(default, deserialize_with = "deserialize_at_least::<_, 1>")]
    document_line_length: Option<usize>,
    min_severity: Option<Severity>,
    paragraph_tags: Option<Vec<String>>,
    per_file_severity: Option<GlobSeverities>,
    required_version: Option<String>,
    rst: Option<RawRst>,
    severity: Option<BTreeMap<String, Severity>>,
    terms: Option<BTreeMap<String, Vec<String>>>,
    token_ignores: Option<Vec<String>>,
    trailers: Option<Vec<String>>,
}

/// `RawRst` contains the table `[rst]`, with the settings of the reader of reStructuredText.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case", expecting = "a table of settings of reStructuredText")]
struct RawRst {
    default_role: Option<String>,
}

/// `RawTags` contains the lists of one table of `[doc-comments]` as written, each present only when the table sets it.
/// A format whose names the comment layer reads accepts no `code-tags`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawTags {
    #[serde(rename = "prose-tags")]
    prose: Option<Vec<String>>,
    #[serde(rename = "code-tags")]
    code: Option<Vec<String>>,
    #[serde(rename = "ignore-tags")]
    ignore: Option<Vec<String>>,
}

/// `RawLayerTags` contains the lists of a table of `[doc-comments]` whose names the comment layer reads.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawLayerTags {
    #[serde(rename = "prose-tags")]
    prose: Option<Vec<String>>,
    #[serde(rename = "ignore-tags")]
    ignore: Option<Vec<String>>,
}

impl RawTags {
    /// Prefers each list of `self` over the same list of `base`.
    fn inherit_from(self, base: Self) -> Self {
        Self { prose: self.prose.or(base.prose), code: self.code.or(base.code), ignore: self.ignore.or(base.ignore) }
    }

    /// Returns each list that the table sets, with its key.
    fn lists_mut(&mut self) -> impl Iterator<Item = (&'static str, &mut Vec<String>)> {
        [("prose-tags", &mut self.prose), ("code-tags", &mut self.code), ("ignore-tags", &mut self.ignore)]
            .into_iter()
            .filter_map(|(key, list)| list.as_mut().map(|list| (key, list)))
    }

    fn into_tags(self) -> ProjectTags {
        ProjectTags::new(self.prose.unwrap_or_default(), self.code.unwrap_or_default(), self.ignore.unwrap_or_default())
    }
}

impl RawLayerTags {
    /// Prefers each list of `self` over the same list of `base`.
    fn inherit_from(self, base: Self) -> Self {
        Self { prose: self.prose.or(base.prose), ignore: self.ignore.or(base.ignore) }
    }

    /// Returns each list that the table sets, with its key.
    fn lists_mut(&mut self) -> impl Iterator<Item = (&'static str, &mut Vec<String>)> {
        [("prose-tags", &mut self.prose), ("ignore-tags", &mut self.ignore)]
            .into_iter()
            .filter_map(|(key, list)| list.as_mut().map(|list| (key, list)))
    }

    fn into_tags(self) -> LayerTags {
        LayerTags { prose: self.prose.unwrap_or_default(), ignore: self.ignore.unwrap_or_default() }
    }
}

/// `RawDocComments` contains the tables of `[doc-comments]` as written, by the key of their format.
/// The table of doc formats decides the keys, and whether a table has the lists of `RawTags` or of `RawLayerTags`.
#[derive(Clone, Debug, Default)]
struct RawDocComments {
    readers: BTreeMap<&'static str, RawTags>,
    layers: BTreeMap<&'static str, RawLayerTags>,
}

/// This struct is a key of `[doc-comments]`, which names a doc format of the table of formats.
/// The key checks itself as serde reads it, so an error of an unknown key points to the key.
struct FormatKey(&'static DocFormat);

impl<'de> Deserialize<'de> for FormatKey {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let key = String::deserialize(deserializer)?;
        doc_format_named(&key).map(FormatKey).ok_or_else(|| serde::de::Error::unknown_field(&key, &KEYS))
    }
}

impl<'de> Deserialize<'de> for RawDocComments {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct Tables;

        impl<'de> serde::de::Visitor<'de> for Tables {
            type Value = RawDocComments;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a table of doc formats")
            }

            fn visit_map<M: serde::de::MapAccess<'de>>(self, mut map: M) -> std::result::Result<Self::Value, M::Error> {
                let mut raw = RawDocComments::default();
                while let Some(FormatKey(format)) = map.next_key()? {
                    match format.tag_handling {
                        TagHandling::Reader(_) => {
                            raw.readers.insert(format.key, map.next_value()?);
                        }
                        TagHandling::Layer => {
                            raw.layers.insert(format.key, map.next_value()?);
                        }
                    }
                }
                Ok(raw)
            }
        }

        deserializer.deserialize_map(Tables)
    }
}

/// This struct pairs the reader-handled and comment-layer-handled doc comment tag tables built from `[doc-comments]` or
/// the defaults.
struct DocCommentTables {
    doc_tags: DocTags,
    layer_tags: BTreeMap<&'static str, LayerTags>,
}

impl RawDocComments {
    /// Prefers each list of each format of `self` over the same list of `base`.
    fn inherit_from(mut self, base: Self) -> Self {
        for (key, tags) in base.readers {
            let own = self.readers.remove(key).unwrap_or_default();
            self.readers.insert(key, own.inherit_from(tags));
        }
        for (key, tags) in base.layers {
            let own = self.layers.remove(key).unwrap_or_default();
            self.layers.insert(key, own.inherit_from(tags));
        }
        self
    }

    /// Checks each name of the lists of each format, and drops the marker before the name.
    fn check(&mut self, shown: &impl std::fmt::Display) -> Result<()> {
        for format in FORMATS {
            match &format.tag_handling {
                TagHandling::Reader(convention) => {
                    if let Some(tags) = self.readers.get_mut(format.key) {
                        check_names(tags.lists_mut(), format.key, convention, shown)?;
                    }
                }
                TagHandling::Layer => {
                    if let Some(tags) = self.layers.get_mut(format.key) {
                        check_layer_tags(tags.lists_mut()).map_err(|invalid| {
                            let place = format_args!("doc-comments.{}.{} of {shown}", format.key, invalid.list_key);
                            Error::config(invalid.message(place))
                        })?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Returns the names of each format, with the default of each format that the file does not name.
    fn into_tables(self) -> DocCommentTables {
        let mut doc_tags = default_doc_tags();
        for (key, tags) in self.readers {
            doc_tags.insert(key, tags.into_tags());
        }
        let mut layer_tags = default_layer_tags();
        layer_tags.extend(self.layers.into_iter().map(|(key, tags)| (key, tags.into_tags())));
        DocCommentTables { doc_tags, layer_tags }
    }
}

/// Returns the names of each format whose reader reads them, with no name in any list.
/// Each format has its key, so `--show-settings` lists each format.
pub(super) fn default_doc_tags() -> DocTags {
    let mut tags = DocTags::default();
    for format in FORMATS {
        if let TagHandling::Reader(_) = format.tag_handling {
            tags.insert(format.key, ProjectTags::default());
        }
    }
    tags
}

/// Returns the tags of each format whose tags the comment layer reads, with no tag in any list.
pub(super) fn default_layer_tags() -> BTreeMap<&'static str, LayerTags> {
    FORMATS
        .iter()
        .filter(|format| matches!(format.tag_handling, TagHandling::Layer))
        .map(|format| (format.key, LayerTags::default()))
        .collect()
}

/// Removes the marker of each name of `prose-tags`, `code-tags` and `ignore-tags` of `[doc-comments.<table>]` with
/// `convention.strip_marker`, and checks the name with `convention.is_valid`.
/// A label such as `Takes:` stays as written in `prose-tags` and `ignore-tags`, and the comment layer reads it.
/// A name that the format reads itself is an error, because no project list changes how the format reads it.
fn check_names<'a>(
    lists: impl IntoIterator<Item = (&'static str, &'a mut Vec<String>)>,
    table: &str,
    convention: &TagConvention,
    shown: &impl std::fmt::Display,
) -> Result<()> {
    let TagConvention { tool, noun, example, strip_marker, is_valid, reads } = *convention;
    for (key, names) in lists {
        for name in names.iter_mut() {
            if key != "code-tags" && LABEL_RE.is_match(name) {
                continue;
            }
            *name = strip_marker(name).to_string();
            if !is_valid(name) {
                return Err(Error::config(format!(
                    "invalid {noun} \"{name}\" in doc-comments.{table}.{key} of {shown}: write a name such as \"{example}\""
                )));
            }
            if reads(name) {
                return Err(Error::config(format!(
                    "the {noun} \"{name}\" in doc-comments.{table}.{key} of {shown} belongs to {tool}, which reads it in its own way: delete it"
                )));
            }
        }
    }
    Ok(())
}

/// This struct is a tag that has neither the form of a name nor that of a label.
pub(super) struct InvalidLayerTag {
    pub(super) list_key: &'static str,
    tag: String,
}

impl InvalidLayerTag {
    /// Returns the message for the user, where `place` states where the tag is.
    pub(super) fn message(&self, place: impl std::fmt::Display) -> String {
        let tag = &self.tag;
        format!("invalid tag \"{tag}\" in {place}: write a name such as \"@contract\", or a label such as \"Takes:\"")
    }
}

/// Checks each tag of `lists`, the `prose-tags` and `ignore-tags` of a format, and removes its marker.
/// The reader of that format has no tags of its own, so the tags follow the same rules as the top-level tags.
pub(super) fn check_layer_tags<'a>(
    lists: impl IntoIterator<Item = (&'static str, &'a mut Vec<String>)>,
) -> std::result::Result<(), InvalidLayerTag> {
    for (list_key, tags) in lists {
        for tag in tags.iter_mut() {
            if !TAG_RE.is_match(tag) {
                return Err(InvalidLayerTag { list_key, tag: tag.clone() });
            }
            *tag = tag.trim_start_matches(['@', '\\']).to_string();
        }
    }
    Ok(())
}

/// `RemovedKeys` contains the keys that a configuration no longer accepts.
/// `RawConfig` does not contain them, so the list of its keys does not name them.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct RemovedKeys {
    ignore: Option<serde::de::IgnoredAny>,
    per_file_ignores: Option<serde::de::IgnoredAny>,
    select: Option<serde::de::IgnoredAny>,
}

impl RemovedKeys {
    /// Fails with the replacement of the first key that the configuration at `path` contains.
    fn check(&self, path: &Path) -> Result<()> {
        let shown = path.display();
        let (key, replacement) = if self.select.is_some() {
            (
                "select",
                "a project includes every rule: write `--select RULES` on the command line to see some of them, or lower the level of a rule in `severity`",
            )
        } else if self.ignore.is_some() {
            (
                "ignore",
                "no setting disables a rule: lower the level of the rule to \"suggestion\" in `severity`, or write a `tersely-ignore[Rule]: reason` directive for one place",
            )
        } else if self.per_file_ignores.is_some() {
            (
                "per-file-ignores",
                "no setting disables a rule: lower the level of the rule for the files of a glob in `per-file-severity`, such as `\"*.md\" = { ambiguous-sentence-boundary = \"suggestion\" }`, or write a `tersely-ignore[Rule]: reason` directive for one place",
            )
        } else {
            return Ok(());
        };
        Err(Error::config(format!("{key} in {shown} is removed: {replacement}")))
    }
}

/// Reads a count that is at least `MIN`, and says so in the error for any other value.
fn deserialize_at_least<'de, D: serde::Deserializer<'de>, const MIN: usize>(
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

/// `Pyproject` is the part of `pyproject.toml` that contains the configuration.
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
    /// Prefers each key of `self` over the same key of `base`.
    fn inherit_from(self, base: Self) -> Self {
        Self {
            block_ignores: self.block_ignores.or(base.block_ignores),
            diff_algorithm: self.diff_algorithm.or(base.diff_algorithm),
            doc_comments: match (self.doc_comments, base.doc_comments) {
                (Some(own), Some(base)) => Some(own.inherit_from(base)),
                (own, base) => own.or(base),
            },
            doc_formats: match (self.doc_formats, base.doc_formats) {
                (Some(own), Some(base)) => Some(own.inherit_from(base)),
                (own, base) => own.or(base),
            },
            exclude: self.exclude.or(base.exclude),
            extend: None,
            // The first glob of `associations` that matches a path decides the kind of the file.
            // So the added globs of this configuration appear first and override those of its base.
            extend_associations: chain_globs(self.extend_associations, base.extend_associations),
            // For `per-file-severity`, the later of two matching globs decides the severity of a rule that both set.
            // So the added globs of this configuration appear last and override those of its base.
            extend_per_file_severity: chain_globs(base.extend_per_file_severity, self.extend_per_file_severity),
            associations: self.associations.or(base.associations),
            fragment_words: self.fragment_words.or(base.fragment_words),
            line_length: self.line_length.or(base.line_length),
            line_tags: self.line_tags.or(base.line_tags),
            lowercase_words: self.lowercase_words.or(base.lowercase_words),
            document_line_length: self.document_line_length.or(base.document_line_length),
            min_severity: self.min_severity.or(base.min_severity),
            paragraph_tags: self.paragraph_tags.or(base.paragraph_tags),
            per_file_severity: self.per_file_severity.or(base.per_file_severity),
            required_version: self.required_version.or(base.required_version),
            rst: match (self.rst, base.rst) {
                (Some(own), Some(base)) => Some(RawRst { default_role: own.default_role.or(base.default_role) }),
                (own, base) => own.or(base),
            },
            severity: match (self.severity, base.severity) {
                (Some(own), Some(mut base)) => {
                    base.extend(own);
                    Some(base)
                }
                (own, base) => own.or(base),
            },
            terms: self.terms.or(base.terms),
            token_ignores: self.token_ignores.or(base.token_ignores),
            trailers: self.trailers.or(base.trailers),
        }
    }

    /// Assigns each key that the file does not set its default.
    pub(super) fn into_config(self) -> Config {
        let default = Config::default();
        let tables = self.doc_comments.map_or_else(
            || DocCommentTables { doc_tags: default.doc_tags, layer_tags: default.layer_tags },
            RawDocComments::into_tables,
        );
        Config {
            exclude: self.exclude.unwrap_or(default.exclude),
            trailers: self.trailers.unwrap_or(default.trailers),
            severity: self.severity.unwrap_or(default.severity),
            per_file_severity: chain_globs(self.per_file_severity, self.extend_per_file_severity)
                .unwrap_or(default.per_file_severity),
            min_severity: self.min_severity.unwrap_or(default.min_severity),
            line_length: self.line_length.unwrap_or(default.line_length),
            document_line_length: self.document_line_length.or(default.document_line_length),
            fragment_words: self.fragment_words.unwrap_or(default.fragment_words),
            lowercase_words: self.lowercase_words.unwrap_or(default.lowercase_words),
            line_tags: self.line_tags.unwrap_or(default.line_tags),
            paragraph_tags: self.paragraph_tags.unwrap_or(default.paragraph_tags),
            doc_tags: tables.doc_tags,
            layer_tags: tables.layer_tags,
            block_ignores: self.block_ignores.unwrap_or(default.block_ignores),
            token_ignores: self.token_ignores.unwrap_or(default.token_ignores),
            terms: self.terms.unwrap_or(default.terms),
            diff_algorithm: self.diff_algorithm.unwrap_or(default.diff_algorithm),
            associations: chain_globs(self.extend_associations, self.associations).unwrap_or(default.associations),
            doc_formats: self.doc_formats.map_or(default.doc_formats, RawDocFormatByLanguage::into_doc_formats),
            rst_default_role: self.rst.and_then(|table| table.default_role),
            required_version: self.required_version.unwrap_or(default.required_version),
            use_directives: default.use_directives,
            selected: default.selected,
            compiled: Compiled::default(),
        }
    }

    /// Prepends `base` to the globs that name a path, for a configuration file in a subfolder of the root.
    fn prefix_globs(&mut self, base: &str) {
        if let Some(exclude) = self.exclude.take() {
            self.exclude = Some(exclude.into_iter().map(|glob| format!("{base}{glob}")).collect());
        }
        for table in [&mut self.associations, &mut self.extend_associations] {
            if let Some(kinds) = table.take() {
                *table = Some(kinds.prefix_globs(base));
            }
        }
        for table in [&mut self.per_file_severity, &mut self.extend_per_file_severity] {
            if let Some(severities) = table.take() {
                *table = Some(severities.prefix_globs(base));
            }
        }
    }

    /// Checks what the deserialization does not, and removes the marker of each tag outside `[doc-formats]`.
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
        if let Some(table) = self.doc_comments.as_mut() {
            table.check(&shown)?;
        }
        if let Some(role) = self.rst.as_ref().and_then(|table| table.default_role.as_deref())
            && !ROLE_NAME_RE.is_match(role)
        {
            return Err(Error::config(format!(
                "invalid role \"{role}\" in default-role of [rst] in {shown}: write the name of a role, such as \"code\" or \"py:obj\""
            )));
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
        // A severity of `off` suppresses the findings of a rule, so a rule whose findings cannot be suppressed has no
        // severity to set.
        for rule in self.severity.iter().flat_map(BTreeMap::keys) {
            if !is_rule_id(rule) {
                return Err(Error::config(format!("unknown rule \"{rule}\" in severity of {shown}")));
            }
            if !is_suppressible(rule) {
                return Err(Error::config(format!(
                    "the severity of \"{rule}\" in {shown} cannot change, because its findings cannot be suppressed"
                )));
            }
        }
        for (key, table) in [
            ("per-file-severity", &self.per_file_severity),
            ("extend-per-file-severity", &self.extend_per_file_severity),
        ] {
            for (glob, severities) in table.iter().flat_map(|table| &table.0) {
                for rule in severities.keys() {
                    if !is_rule_id(rule) {
                        return Err(Error::config(format!(
                            "unknown rule \"{rule}\" for \"{glob}\" in {key} of {shown}"
                        )));
                    }
                    if !is_suppressible(rule) {
                        return Err(Error::config(format!(
                            "the severity of \"{rule}\" for \"{glob}\" in {key} of {shown} cannot change, because its \
                             findings cannot be suppressed"
                        )));
                    }
                }
            }
        }
        // Values of `associations` are Visual Studio Code language identifiers.
        // Because of that, configuration loading fails on an unknown identifier.
        for (key, table) in [("associations", &self.associations), ("extend-associations", &self.extend_associations)] {
            for (glob, id) in table.iter().flat_map(|table| &table.0) {
                if glob.is_empty() {
                    return Err(Error::config(format!(
                        "{key} in {shown} has an empty glob: write a glob such as \"*.inc\""
                    )));
                }
                if FileKind::with_id(id).is_none() {
                    return Err(Error::config(format!(
                        "unknown language \"{id}\" for \"{glob}\" in {key} of {shown}: write a VS Code language identifier that Tersely reads, such as \"cpp\" or \"markdown\""
                    )));
                }
            }
        }
        if let Some(terms) = &self.terms {
            check_terms(terms, path)?;
        }
        // The default of `required-version` is the empty string, which asks for no version.
        if let Some(required) = self.required_version.as_deref().filter(|required| !required.is_empty()) {
            let current = env!("CARGO_PKG_VERSION");
            let meets_requirement = version::meets(current, required)
                .map_err(|err| Error::config(format!("required-version in {shown}: {err}")))?;
            if !meets_requirement {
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
    let mut seen_aliases: HashSet<String> = HashSet::new();
    let lowercase_terms: HashSet<String> = terms.keys().map(|term| term.to_lowercase()).collect();
    for (term, aliases) in terms {
        for name in std::iter::once(term).chain(aliases.iter()) {
            if name.trim().is_empty() {
                return Err(Error::config(format!("an empty name for \"{term}\" in terms of {shown}")));
            }
        }
        for alias in aliases {
            let lowercase_alias = alias.to_lowercase();
            if seen_aliases.contains(&lowercase_alias) || lowercase_terms.contains(&lowercase_alias) {
                return Err(Error::config(format!(
                    "\"{alias}\" in terms of {shown} is in two places: name it once, as a term or as another name"
                )));
            }
            seen_aliases.insert(lowercase_alias);
        }
    }
    Ok(())
}

/// A label of a doc format is a name and a colon, such as `Takes:`, as the top-level tags accept it.
static LABEL_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A[A-Za-z][A-Za-z0-9_-]*:\z"));

static TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A(?:[@\\]?[A-Za-z][A-Za-z0-9_-]*|[A-Za-z][A-Za-z0-9_-]*:)\z"));

/// This matches the name of a role, which `simplename` of `docutils/parsers/rst/states.py` defines.
/// A role that the reader does not know, such as one of an extension of Sphinx, is no error.
/// Its text is code, as the text of an explicit role that the reader does not know is.
static ROLE_NAME_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A\w+(?:[-._+:]\w+)*\z"));

#[derive(Clone, Copy)]
enum SettingsTable {
    TopLevel,
    ToolTersely,
}

pub(super) fn read_raw(path: &Path) -> Result<Option<RawConfig>> {
    if !path.is_file() {
        return Err(Error::config(format!("{} does not exist", path.display())));
    }
    let raw = fs::read_to_string(path).map_err(|err| Error::path_io(path, err))?;
    let invalid =
        |err: toml::de::Error| Error::config(format!("{} is not a valid configuration: {err}", path.display()));
    let table = if path.file_name().and_then(|name| name.to_str()) == Some(PYPROJECT_FILE) {
        SettingsTable::ToolTersely
    } else {
        SettingsTable::TopLevel
    };
    if let Some(removed) = parse_settings::<RemovedKeys>(&raw, table).map_err(invalid)? {
        removed.check(path)?;
    }
    parse_settings(&raw, table).map_err(invalid)
}

/// Reads the settings of type `T` from a configuration file, or from `[tool.tersely]` of a `pyproject.toml`.
fn parse_settings<T: serde::de::DeserializeOwned>(
    raw: &str,
    table: SettingsTable,
) -> std::result::Result<Option<T>, toml::de::Error> {
    match table {
        SettingsTable::ToolTersely => {
            let pyproject: Pyproject<T> = toml::from_str(raw)?;
            Ok(pyproject.tool.and_then(|tool| tool.tersely))
        }
        SettingsTable::TopLevel => toml::from_str(raw).map(Some),
    }
}

/// This constant caps the number of configuration files in one `extend` chain so that a cycle terminates with an error.
const MAX_EXTEND_FILES: usize = 10;

pub(super) fn load_raw(path: &Path, root: Option<&Path>, depth: usize) -> Result<RawConfig> {
    let Some(mut own) = read_raw(path)? else {
        return Ok(RawConfig::default());
    };
    own.check(path)?;
    let folder = resolve_path(path).parent().unwrap_or(path).to_path_buf();
    if let Some(root_path) = root {
        let resolved_root = resolve_path(root_path);
        if folder != resolved_root
            && folder.starts_with(&resolved_root)
            && let Ok(relative_path) = folder.strip_prefix(&resolved_root)
        {
            own.prefix_globs(&format!("{}/", relative_path.to_string_lossy().replace('\\', "/")));
        }
    }
    let Some(extend) = own.extend.take() else {
        return Ok(own);
    };
    // Without this limit, a cycle of `extend` recurses without end.
    if depth + 1 >= MAX_EXTEND_FILES {
        return Err(Error::config(format!("extend in {} chains more than {MAX_EXTEND_FILES} files", path.display())));
    }
    let parent_path = normalized_path(&path.parent().unwrap_or_else(|| Path::new(".")).join(extend));
    Ok(own.inherit_from(load_raw(&parent_path, root, depth + 1)?))
}
