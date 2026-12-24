// SPDX-License-Identifier: MIT
//! A project names the doc format of each language in `[doc-formats]`, by the identifier of the language in VS Code.
//!
//! A language does not determine its doc tool.
//! A project can use a doc tool of its own in any language.
//! So the parse layer reads a doc comment with a reader only where the project names a format or custom markers.
//! A key with the value `"none"` states that no doc tool reads the comments of its language.
//! Where a language with a built-in doc format in Tersely has no key, each of its comments is a plain comment.
//! The fix then does not change its files.
//! `LANGUAGE_DOC_FORMATS` states the built-in values of each identifier.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::LazyLock;

use serde::Serialize;

use super::doc_comments::Format;
use super::doc_comments::docstring::Style as DocstringStyle;
use super::doc_comments::table::{
    CUSTOM, DARTDOC, DOCC, DOXYGEN, GODOC, GRIFFE_DOCSTRING, JAVADOC, JSDOC, KDOC, LUACATS, PHPDOC, PSHELP, RUSTDOC,
    SCALADOC, SPHINX_DOCSTRING, TYPEDOC, XMLDOC, YARD, ZIGDOC,
};
use super::extract::doc as doc_syntax;
use super::extract::{
    CustomMarkerError, CustomMarkerKind, CustomMarkers, DocSyntax, DocSyntaxByLanguage, classify_custom_marker,
    code_kinds,
};
use super::kind::FileKind;
use super::line_opening::Tags;

/// This is the value of `[doc-formats]` that names no doc format for a language.
pub(crate) const NONE_VALUE: &str = "none";

/// This struct pairs a `[doc-formats]` value with the body `Format` and extraction `DocSyntax` that it selects.
#[derive(Clone, Copy)]
pub(crate) struct DocFormatBinding {
    pub(crate) name: &'static str,
    pub(crate) format: &'static Format,
    pub(crate) syntax: &'static DocSyntax,
}

impl DocFormatBinding {
    const fn new(name: &'static str, format: &'static Format, syntax: &'static DocSyntax) -> Self {
        Self { name, format, syntax }
    }
}

const PYTHON_DOC_FORMATS: &[DocFormatBinding] = &[
    DocFormatBinding::new("google", &SPHINX_DOCSTRING, &doc_syntax::SPHINX_DOCSTRING),
    DocFormatBinding::new("numpy", &SPHINX_DOCSTRING, &doc_syntax::SPHINX_DOCSTRING),
    DocFormatBinding::new("sphinx", &SPHINX_DOCSTRING, &doc_syntax::SPHINX_DOCSTRING),
    DocFormatBinding::new("mkdocstrings-google", &GRIFFE_DOCSTRING, &doc_syntax::GRIFFE_DOCSTRING),
    DocFormatBinding::new("mkdocstrings-numpy", &GRIFFE_DOCSTRING, &doc_syntax::GRIFFE_DOCSTRING),
    DocFormatBinding::new("mkdocstrings-sphinx", &GRIFFE_DOCSTRING, &doc_syntax::GRIFFE_DOCSTRING),
];

struct LanguageEntry {
    language_id: &'static str,
    bindings: &'static [DocFormatBinding],
}

const fn language_entry(language_id: &'static str, bindings: &'static [DocFormatBinding]) -> LanguageEntry {
    LanguageEntry { language_id, bindings }
}

/// These are the languages with a built-in doc format in Tersely, in the order in which the configuration prints them.
/// The keys are the identifiers of `kind.rs`, because `[doc-formats]` names a language by its identifier.
/// If a language has a built-in doc format, the parse layer reads its doc comments only where the project names a
/// format for that language.
/// This is also true for a language whose compiler defines the doc comments.
/// A project can use a doc tool of its own in any language.
static LANGUAGE_DOC_FORMATS: &[LanguageEntry] = &[
    language_entry("rust", &[DocFormatBinding::new("rustdoc", &RUSTDOC, &doc_syntax::RUSTDOC)]),
    language_entry("c", &[DocFormatBinding::new("doxygen", &DOXYGEN, &doc_syntax::DOXYGEN)]),
    language_entry("cpp", &[DocFormatBinding::new("doxygen", &DOXYGEN, &doc_syntax::DOXYGEN)]),
    language_entry("objective-c", &[DocFormatBinding::new("docc", &DOCC, &doc_syntax::CLANG_DOCC)]),
    language_entry("objective-cpp", &[DocFormatBinding::new("docc", &DOCC, &doc_syntax::CLANG_DOCC)]),
    language_entry("go", &[DocFormatBinding::new("godoc", &GODOC, &doc_syntax::GODOC)]),
    language_entry("javascript", &[DocFormatBinding::new("jsdoc", &JSDOC, &doc_syntax::JSDOC)]),
    language_entry("javascriptreact", &[DocFormatBinding::new("jsdoc", &JSDOC, &doc_syntax::JSDOC)]),
    language_entry("typescript", &[DocFormatBinding::new("typedoc", &TYPEDOC, &doc_syntax::TYPEDOC)]),
    language_entry("typescriptreact", &[DocFormatBinding::new("typedoc", &TYPEDOC, &doc_syntax::TYPEDOC)]),
    language_entry("java", &[DocFormatBinding::new("javadoc", &JAVADOC, &doc_syntax::JAVADOC)]),
    language_entry("kotlin", &[DocFormatBinding::new("kdoc", &KDOC, &doc_syntax::KDOC)]),
    language_entry("csharp", &[DocFormatBinding::new("xmldoc", &XMLDOC, &doc_syntax::XMLDOC)]),
    language_entry("swift", &[DocFormatBinding::new("docc", &DOCC, &doc_syntax::SWIFT_DOCC)]),
    language_entry("scala", &[DocFormatBinding::new("scaladoc", &SCALADOC, &doc_syntax::SCALADOC)]),
    language_entry("dart", &[DocFormatBinding::new("dartdoc", &DARTDOC, &doc_syntax::DARTDOC)]),
    language_entry("zig", &[DocFormatBinding::new("zigdoc", &ZIGDOC, &doc_syntax::ZIGDOC)]),
    language_entry("powershell", &[DocFormatBinding::new("pshelp", &PSHELP, &doc_syntax::PSHELP)]),
    language_entry("ruby", &[DocFormatBinding::new("yard", &YARD, &doc_syntax::YARD)]),
    language_entry("lua", &[DocFormatBinding::new("luacats", &LUACATS, &doc_syntax::LUACATS)]),
    language_entry("php", &[DocFormatBinding::new("phpdoc", &PHPDOC, &doc_syntax::PHPDOC)]),
    language_entry("python", PYTHON_DOC_FORMATS),
];

/// Returns the bindings of the built-in doc formats of the language `language_id`, or none where Tersely has no format.
pub(crate) fn builtin_bindings_of(language_id: &str) -> &'static [DocFormatBinding] {
    LANGUAGE_DOC_FORMATS.iter().find(|entry| entry.language_id == language_id).map_or(&[], |entry| entry.bindings)
}

fn builtin_binding_of(language_id: &str, format_name: &str) -> Option<&'static DocFormatBinding> {
    builtin_bindings_of(language_id).iter().find(|binding| binding.name == format_name)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CustomDocFormatError {
    EmptyMarkers,
    DuplicateMarker(String),
    InvalidMarker { marker: String, marker_error: CustomMarkerError },
}

/// This struct stores the validated custom doc comment configuration for one language.
/// Its `syntax` always results from `CustomDocFormat::new`, which derives it from `markers`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CustomDocFormat {
    markers: Vec<String>,
    layer_tags: LayerTags,
    syntax: DocSyntax,
}

impl CustomDocFormat {
    pub(crate) fn new(
        kind: FileKind,
        markers: Vec<String>,
        layer_tags: LayerTags,
    ) -> Result<Self, CustomDocFormatError> {
        if markers.is_empty() {
            return Err(CustomDocFormatError::EmptyMarkers);
        }
        let mut seen_markers = HashSet::new();
        let mut custom_markers = CustomMarkers::default();
        for marker in &markers {
            if !seen_markers.insert(marker.as_str()) {
                return Err(CustomDocFormatError::DuplicateMarker(marker.clone()));
            }
            match classify_custom_marker(kind, marker) {
                Ok(CustomMarkerKind::Line) => custom_markers.line_markers.push(marker.clone()),
                Ok(CustomMarkerKind::Block) => custom_markers.block_markers.push(marker.clone()),
                Err(marker_error) => {
                    return Err(CustomDocFormatError::InvalidMarker { marker: marker.clone(), marker_error });
                }
            }
        }
        Ok(Self { markers, layer_tags, syntax: DocSyntax::custom(custom_markers) })
    }

    #[must_use]
    pub(crate) fn syntax(&self) -> &DocSyntax {
        &self.syntax
    }

    #[must_use]
    pub(crate) fn layer_tags(&self) -> &LayerTags {
        &self.layer_tags
    }
}

impl Serialize for CustomDocFormat {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("markers", &self.markers)?;
        if !self.layer_tags.prose.is_empty() {
            map.serialize_entry("prose-tags", &self.layer_tags.prose)?;
        }
        if !self.layer_tags.ignore.is_empty() {
            map.serialize_entry("ignore-tags", &self.layer_tags.ignore)?;
        }
        map.end()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DocFormatEntry {
    /// The project explicitly disabled doc-comment parsing (`"none"`).
    Disabled,
    /// The project selected a built-in doc format by its static binding name.
    Builtin(&'static str),
    /// The project configured custom doc comment markers.
    /// Tersely parses the doc comments with these markers as GitHub Flavored Markdown.
    Custom(CustomDocFormat),
}

impl Serialize for DocFormatEntry {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Disabled => serializer.serialize_str(NONE_VALUE),
            Self::Builtin(name) => serializer.serialize_str(name),
            Self::Custom(custom_format) => custom_format.serialize(serializer),
        }
    }
}

/// This struct contains the value that the project names under `[doc-formats]` for the identifier of each language.
/// Tersely reads each comment of a file kind with `"none"` as a plain comment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct DocFormatByLanguage(BTreeMap<&'static str, DocFormatEntry>);

impl DocFormatByLanguage {
    /// Builds `DocFormatByLanguage` from validated per-language entries.
    pub(crate) fn from_entries(entries: BTreeMap<&'static str, DocFormatEntry>) -> Self {
        Self(entries)
    }

    #[must_use]
    pub(crate) fn custom_format_of(&self, language_id: &str) -> Option<&CustomDocFormat> {
        match self.0.get(language_id) {
            Some(DocFormatEntry::Custom(custom_format)) => Some(custom_format),
            Some(DocFormatEntry::Disabled | DocFormatEntry::Builtin(_)) | None => None,
        }
    }

    /// Returns the doc format that reads the doc comments of `kind`.
    /// It returns `None` for a kind without a configured format or whose value is `"none"`.
    #[must_use]
    pub(crate) fn format_of(&self, kind: FileKind) -> Option<&'static Format> {
        match self.0.get(kind.id)? {
            DocFormatEntry::Disabled => None,
            DocFormatEntry::Builtin(name) => builtin_binding_of(kind.id, name).map(|binding| binding.format),
            DocFormatEntry::Custom(_) => Some(&CUSTOM),
        }
    }

    /// Returns, for each language with an active format, the extraction syntax that recognizes its doc comments.
    #[must_use]
    pub(crate) fn doc_syntax_by_language(&self) -> DocSyntaxByLanguage<'_> {
        self.0
            .iter()
            .filter_map(|(&language_id, entry)| {
                let syntax = match entry {
                    DocFormatEntry::Disabled => return None,
                    DocFormatEntry::Builtin(name) => builtin_binding_of(language_id, name)?.syntax,
                    DocFormatEntry::Custom(custom_format) => custom_format.syntax(),
                };
                Some((language_id, syntax))
            })
            .collect()
    }

    /// Reports whether `kind` has a built-in doc format in Tersely and the project names no value for it.
    #[must_use]
    pub(crate) fn lacks(&self, kind: FileKind) -> bool {
        !builtin_bindings_of(kind.id).is_empty() && !self.0.contains_key(kind.id)
    }

    /// Returns the identifiers of the languages in `text`, a file of the kind `kind`, that `self` does not name.
    /// It returns only the languages that have a built-in doc format in Tersely.
    /// The parts of a component of Svelte have languages of their own, so each part with a comment counts.
    #[must_use]
    pub(crate) fn undeclared_languages(&self, kind: FileKind, text: &str) -> BTreeSet<&'static str> {
        code_kinds(kind, text).into_iter().filter(|part| self.lacks(*part)).map(|part| part.id).collect()
    }

    #[must_use]
    pub(crate) fn python_docstring_style(&self) -> Option<DocstringStyle> {
        match self.0.get("python") {
            Some(DocFormatEntry::Builtin(name)) => DocstringStyle::named(name),
            Some(DocFormatEntry::Disabled | DocFormatEntry::Custom(_)) | None => None,
        }
    }
}

#[cfg(test)]
impl DocFormatByLanguage {
    /// Returns the formats of Rust, Go, Zig, and PowerShell, whose compilers define their doc comments.
    /// Each other configurable language has `"none"`.
    pub(crate) fn compiler_formats() -> Self {
        let compiler_languages = ["rust", "go", "zig", "powershell"];
        Self(
            LANGUAGE_DOC_FORMATS
                .iter()
                .map(|&LanguageEntry { language_id, bindings }| {
                    let entry = if compiler_languages.contains(&language_id) {
                        DocFormatEntry::Builtin(bindings[0].name)
                    } else {
                        DocFormatEntry::Disabled
                    };
                    (language_id, entry)
                })
                .collect(),
        )
    }

    /// Returns the formats of `all`, with the Python style `style`.
    /// If `style` is `None`, the result has the first Python style.
    pub(crate) fn with_python_style(style: Option<DocstringStyle>) -> Self {
        let mut formats = Self::all();
        if let Some(name) =
            DocstringStyle::NAMES.iter().find(|name| style.is_some() && DocstringStyle::named(name) == style)
        {
            formats.0.insert("python", DocFormatEntry::Builtin(name));
        }
        formats
    }

    /// Returns the formats that name the first value of each language identifier, for the tests of the readers.
    pub(crate) fn all() -> Self {
        Self(
            LANGUAGE_DOC_FORMATS
                .iter()
                .map(|entry| (entry.language_id, DocFormatEntry::Builtin(entry.bindings[0].name)))
                .collect(),
        )
    }

    /// Returns the formats that name each `(language_id, format_name)` pair, for the tests.
    pub(crate) fn of(pairs: &[(&str, &str)]) -> Self {
        let resolve_pair = |language_id: &str, format_name: &str| {
            let kind = FileKind::with_id(language_id)?;
            if format_name == NONE_VALUE {
                return Some((kind.id, DocFormatEntry::Disabled));
            }
            Some((kind.id, DocFormatEntry::Builtin(builtin_binding_of(kind.id, format_name)?.name)))
        };
        Self(pairs.iter().filter_map(|(language_id, format_name)| resolve_pair(language_id, format_name)).collect())
    }

    pub(crate) fn with_custom_format(
        mut self,
        language_id: &str,
        markers: &[&str],
        prose_tags: &[&str],
        ignore_tags: &[&str],
    ) -> Self {
        if let Some(kind) = FileKind::with_id(language_id)
            && let Ok(custom_format) = CustomDocFormat::new(
                kind,
                markers.iter().map(ToString::to_string).collect(),
                LayerTags {
                    prose: prose_tags.iter().map(ToString::to_string).collect(),
                    ignore: ignore_tags.iter().map(ToString::to_string).collect(),
                },
            )
        {
            self.0.insert(kind.id, DocFormatEntry::Custom(custom_format));
        }
        self
    }
}

impl Serialize for DocFormatByLanguage {
    /// Writes each built-in configurable identifier with its value or `null`, then any other configured language.
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        for &LanguageEntry { language_id, .. } in LANGUAGE_DOC_FORMATS {
            map.serialize_entry(language_id, &self.0.get(language_id))?;
        }
        for (&language_id, entry) in &self.0 {
            if builtin_bindings_of(language_id).is_empty() {
                map.serialize_entry(language_id, entry)?;
            }
        }
        map.end()
    }
}

/// These are the tags that a project adds to a format whose reader has no tags of its own.
/// Such formats are Python docstrings, rustdoc, Go doc, Zig doc comments and the comment-based help of PowerShell.
/// The comment layer reads them, as it reads the top-level tags in a plain comment.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct LayerTags {
    /// The text after each of these tags is prose.
    #[serde(rename = "prose-tags")]
    pub(crate) prose: Vec<String>,
    /// Each of these tags and the rest of its line are not prose.
    #[serde(rename = "ignore-tags")]
    pub(crate) ignore: Vec<String>,
}

/// These are the tags that the comment layer applies inside the doc comments of each language identifier.
/// A format whose reader reads the names of the project passes only its labels, such as `Takes:`, to the comment layer.
/// The top-level tags of the project apply only to plain comments and to documents.
#[derive(Clone, Debug, Default)]
pub(crate) struct TagsByLanguage(BTreeMap<&'static str, Tags>);

static NO_TAGS: LazyLock<Tags> = LazyLock::new(|| Tags::new::<&str>(&[], &[]));

impl TagsByLanguage {
    #[must_use]
    pub(crate) fn tags_of_language(&self, language_id: &str) -> &Tags {
        self.0.get(language_id).unwrap_or(&NO_TAGS)
    }

    pub(crate) fn insert(&mut self, language_id: &'static str, tags: Tags) {
        self.0.insert(language_id, tags);
    }
}

impl LayerTags {
    /// Returns the tags of the comment layer from every name and label of `self`.
    pub(crate) fn tags(&self) -> Tags {
        Tags::new(&self.ignore, &self.prose)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_entry_has_an_identifier_of_its_own_that_a_file_kind_has() {
        let mut seen_language_ids = HashSet::new();
        for LanguageEntry { language_id, bindings } in LANGUAGE_DOC_FORMATS {
            assert!(seen_language_ids.insert(language_id), "{language_id} has two entries");
            assert!(FileKind::with_id(language_id).is_some(), "{language_id} names no file kind");
            assert!(!bindings.is_empty(), "{language_id} has no binding");
        }
    }

    #[test]
    fn the_react_identifiers_have_keys_of_their_own() {
        let formats = DocFormatByLanguage::of(&[("javascript", "jsdoc"), ("typescript", "typedoc")]);
        let format_key =
            |name: &str| FileKind::from_name(name).and_then(|kind| formats.format_of(kind)).map(|format| format.key);
        assert_eq!((format_key("a.js"), format_key("a.jsx")), (Some("jsdoc"), None));
        assert_eq!((format_key("a.ts"), format_key("a.tsx")), (Some("typedoc"), None));
        let react_formats = DocFormatByLanguage::of(&[("javascriptreact", "jsdoc"), ("typescriptreact", "typedoc")]);
        let react_format_key = |name: &str| {
            FileKind::from_name(name).and_then(|kind| react_formats.format_of(kind)).map(|format| format.key)
        };
        assert_eq!((react_format_key("a.js"), react_format_key("a.jsx")), (None, Some("jsdoc")));
        assert_eq!((react_format_key("a.ts"), react_format_key("a.tsx")), (None, Some("typedoc")));
    }

    #[test]
    fn a_language_that_defines_its_doc_comments_needs_a_key_too() -> Result<(), &'static str> {
        let no_declaration = DocFormatByLanguage::default();
        for (name, key) in [("a.rs", "rustdoc"), ("a.go", "godoc"), ("a.zig", "zigdoc"), ("a.ps1", "pshelp")] {
            let kind = FileKind::from_name(name).ok_or(name)?;
            assert_eq!(no_declaration.format_of(kind).map(|format| format.key), None, "{name}");
            assert!(no_declaration.lacks(kind), "{name}");
            let one_declaration = DocFormatByLanguage::of(&[(kind.id, key)]);
            assert_eq!(one_declaration.format_of(kind).map(|format| format.key), Some(key), "{name}");
            assert!(!one_declaration.lacks(kind), "{name}");
        }
        Ok(())
    }

    #[test]
    fn python_bindings_match_docstring_style_names_and_docc_separates_syntaxes() -> Result<(), &'static str> {
        let python_names: Vec<&str> = PYTHON_DOC_FORMATS.iter().map(|binding| binding.name).collect();
        assert_eq!(python_names, crate::parse::doc_comments::docstring::Style::NAMES);

        let formats = DocFormatByLanguage::of(&[("swift", "docc"), ("objective-c", "docc")]);
        let swift_kind = FileKind::from_name("a.swift").ok_or("missing swift")?;
        let objective_c_kind = FileKind::from_name("a.m").ok_or("missing objc")?;
        assert_eq!(formats.format_of(swift_kind).map(|format| format.key), Some("docc"));
        assert_eq!(formats.format_of(objective_c_kind).map(|format| format.key), Some("docc"));
        let doc_syntax_by_language = formats.doc_syntax_by_language();
        assert!(doc_syntax_by_language.syntax_of_kind(swift_kind).is_some());
        assert_ne!(
            doc_syntax_by_language.syntax_of_kind(swift_kind),
            doc_syntax_by_language.syntax_of_kind(objective_c_kind)
        );
        Ok(())
    }
}
