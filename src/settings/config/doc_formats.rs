// SPDX-License-Identifier: MIT
//! This module deserializes and validates the `[doc-formats]` table of a configuration file.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::Deserialize;

use crate::parse::{
    CustomDocFormat, CustomDocFormatError, CustomMarkerError, DocFormatByLanguage, DocFormatEntry, FileKind, LayerTags,
    NONE_VALUE, builtin_bindings_of, comment_language_ids,
};

use super::raw::check_layer_tags;

/// These are all language identifiers accepted as keys under `[doc-formats]`.
static ACCEPTED_LANGUAGE_IDS: LazyLock<Vec<&'static str>> = LazyLock::new(|| comment_language_ids().collect());

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCustomDocFormat {
    markers: Vec<String>,
    #[serde(default, rename = "prose-tags")]
    prose_tags: Vec<String>,
    #[serde(default, rename = "ignore-tags")]
    ignore_tags: Vec<String>,
}

impl RawCustomDocFormat {
    /// Returns the custom format of this table for `kind`.
    /// An error names no file, because `read_raw` adds the path to each error of the TOML parser.
    fn into_custom_format<E: serde::de::Error>(mut self, kind: FileKind) -> Result<CustomDocFormat, E> {
        let language_id = kind.id;
        check_layer_tags([("prose-tags", &mut self.prose_tags), ("ignore-tags", &mut self.ignore_tags)]).map_err(
            |invalid| E::custom(invalid.message(format_args!("doc-formats.{language_id}.{}", invalid.list_key))),
        )?;
        let layer_tags = LayerTags { prose: self.prose_tags, ignore: self.ignore_tags };
        CustomDocFormat::new(kind, self.markers, layer_tags)
            .map_err(|error| E::custom(custom_format_error_message(language_id, error)))
    }
}

/// This struct stores the `[doc-formats]` entries of a configuration file.
/// `inherit_from` merges them with the entries of the file that the configuration file extends.
#[derive(Clone, Debug, Default)]
pub(super) struct RawDocFormatByLanguage(BTreeMap<&'static str, DocFormatEntry>);

/// This struct deserializes a `[doc-formats]` key, verifying it names a comment-supporting language.
struct LanguageKey(FileKind);

impl<'de> Deserialize<'de> for LanguageKey {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let key = String::deserialize(deserializer)?;
        if let Some(kind) = FileKind::with_id(&key).filter(|kind| !kind.is_document()) {
            Ok(Self(kind))
        } else {
            Err(serde::de::Error::unknown_field(&key, &ACCEPTED_LANGUAGE_IDS))
        }
    }
}

/// This struct deserializes one `[doc-formats]` value (a format string or a custom markers table) for `kind`.
struct FormatValueSeed(FileKind);

impl<'de> serde::de::DeserializeSeed<'de> for FormatValueSeed {
    type Value = DocFormatEntry;

    fn deserialize<D: serde::Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        struct EntryVisitor(FileKind);

        impl<'de> serde::de::Visitor<'de> for EntryVisitor {
            type Value = DocFormatEntry;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a doc format name, \"none\", or a table { markers = [...] }")
            }

            fn visit_str<E: serde::de::Error>(self, name: &str) -> Result<Self::Value, E> {
                if name == NONE_VALUE {
                    return Ok(DocFormatEntry::Disabled);
                }
                let bindings = builtin_bindings_of(self.0.id);
                if bindings.is_empty() {
                    return Err(E::custom(format!(
                        "unknown variant `{name}`: `{}` has no built-in doc format; use `\"none\"` or a custom table `{{ markers = [...] }}`",
                        self.0.id
                    )));
                }
                bindings
                    .iter()
                    .find(|binding| binding.name == name)
                    .map(|binding| DocFormatEntry::Builtin(binding.name))
                    .ok_or_else(|| {
                        let accepted_values: Vec<String> = bindings
                            .iter()
                            .map(|binding| binding.name)
                            .chain([NONE_VALUE])
                            .map(|value| format!("`{value}`"))
                            .collect();
                        E::custom(format!(
                            "unknown variant `{name}`, expected one of {}, or a custom table `{{ markers = [...] }}`",
                            accepted_values.join(", ")
                        ))
                    })
            }

            fn visit_map<M: serde::de::MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
                let raw_format = RawCustomDocFormat::deserialize(serde::de::value::MapAccessDeserializer::new(map))?;
                raw_format.into_custom_format(self.0).map(DocFormatEntry::Custom)
            }
        }

        deserializer.deserialize_any(EntryVisitor(self.0))
    }
}

impl<'de> Deserialize<'de> for RawDocFormatByLanguage {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TableVisitor;

        impl<'de> serde::de::Visitor<'de> for TableVisitor {
            type Value = RawDocFormatByLanguage;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a table of doc formats by language")
            }

            fn visit_map<M: serde::de::MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                let mut entries = BTreeMap::new();
                while let Some(LanguageKey(kind)) = map.next_key()? {
                    let entry = map.next_value_seed(FormatValueSeed(kind))?;
                    entries.insert(kind.id, entry);
                }
                Ok(RawDocFormatByLanguage(entries))
            }
        }

        deserializer.deserialize_map(TableVisitor)
    }
}

impl RawDocFormatByLanguage {
    /// Prefers each language entry of `self` over the same language entry of `base`.
    pub(super) fn inherit_from(mut self, base: Self) -> Self {
        for (language_id, entry) in base.0 {
            self.0.entry(language_id).or_insert(entry);
        }
        self
    }

    pub(super) fn into_doc_formats(self) -> DocFormatByLanguage {
        DocFormatByLanguage::from_entries(self.0)
    }
}

fn custom_format_error_message(language_id: &str, error: CustomDocFormatError) -> String {
    match error {
        CustomDocFormatError::EmptyMarkers => {
            format!("doc-formats.{language_id}.markers is empty: list at least one custom doc marker")
        }
        CustomDocFormatError::DuplicateMarker(marker) => {
            format!("duplicate marker \"{marker}\" in doc-formats.{language_id}.markers: list each marker once")
        }
        CustomDocFormatError::InvalidMarker { marker, marker_error } => match marker_error {
            CustomMarkerError::NoComments => {
                format!("doc-formats.{language_id} does not support comments")
            }
            CustomMarkerError::InvalidCharacters => format!(
                "invalid marker \"{marker}\" in doc-formats.{language_id}.markers: a marker must be non-empty and contain no whitespace or control character"
            ),
            CustomMarkerError::UnsupportedForm(reason) => {
                format!("unsupported marker \"{marker}\" in doc-formats.{language_id}.markers: {reason}")
            }
            CustomMarkerError::DoesNotExtendOpener { supported_openers } => {
                let openers =
                    supported_openers.into_iter().map(|opener| format!("`{opener}`")).collect::<Vec<_>>().join(", ");
                format!(
                    "invalid marker \"{marker}\" in doc-formats.{language_id}.markers: each marker must extend one of {openers} by at least one character"
                )
            }
            CustomMarkerError::ContainsCloser { closer } => format!(
                "invalid marker \"{marker}\" in doc-formats.{language_id}.markers: a block marker cannot contain its closer `{closer}`"
            ),
        },
    }
}
