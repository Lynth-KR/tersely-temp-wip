// SPDX-License-Identifier: MIT
//! One table names each doc format: its key, how it reads a doc comment, and how a Tersely directive looks in it.
//! A new format adds a reader, a `Format` with its entries in `FORMATS` and `KEYS` here, and a binding to its languages
//! in `src/parse/formats.rs`.

use std::sync::LazyLock;

use regex::Regex;

use super::{
    ProjectTags, custom, dartdoc, docc, docstring, doxygen, godoc, javadoc, jsdoc, kdoc, luacats, phpdoc, pshelp,
    rustdoc, scaladoc, typedoc, xmldoc, yard, zigdoc,
};
use crate::parse::extract::{Comment, GoContext};
use crate::parse::ir::blocks::{CodeMark, ReaderOutput};

/// This enum says how a format reads its doc comments.
/// Each variant except `Comment` names an exception and its cause.
pub(crate) enum ReaderDispatch {
    /// The reader needs only the comment and the names that the project adds under `[doc-comments.<key>]`.
    Comment(fn(&Comment, &ProjectTags) -> ReaderOutput),
    /// A Python docstring needs the default role of reStructuredText and the style that `[doc-formats]` names.
    Docstring(fn(&Comment, docstring::Style, &[&str], Option<&str>) -> ReaderOutput),
    /// Go reads a run of doc comments as one text, with the names and the imports of its file.
    Go(fn(&[&Comment], &GoContext) -> ReaderOutput),
    /// PowerShell reads a help block and the comments before the parameters of a function as one text.
    Help(fn(&[&Comment]) -> ReaderOutput),
}

/// This enum says how a Tersely directive looks in a doc comment of a format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DirectiveSyntax {
    /// The format has no syntax of a comment, so only a line that starts with `tersely-` is a directive.
    None,
    /// The text is Markdown, so a directive is an HTML comment.
    Markdown,
    /// The text is reStructuredText, so a directive is a comment of reStructuredText.
    Rst,
}

/// This enum says what reads the names that a project adds to a format under `[doc-comments.<key>]`.
pub(crate) enum TagHandling {
    /// The reader of the format reads them, in the three lists of `ProjectTags`.
    Reader(TagConvention),
    /// The comment layer reads them, as it reads the top-level tags in a plain comment.
    /// The format has no tags of its own, so the lists are `prose-tags` and `ignore-tags`.
    Layer,
}

/// This struct says what a name of a format is, so the configuration can check the names of a project.
pub(crate) struct TagConvention {
    /// This is the name of the format in a message.
    pub(crate) tool: &'static str,
    /// This is what a name of the format is, such as a command or a tag.
    pub(crate) noun: &'static str,
    /// This is a valid name of the format, for a message.
    pub(crate) example: &'static str,
    /// This drops the marker before a name, such as `@`.
    pub(crate) strip_marker: fn(&str) -> &str,
    /// This reports whether a name without its marker is a name of the format.
    pub(crate) is_valid: fn(&str) -> bool,
    /// This reports whether the format reads a name itself, so a project cannot add it.
    pub(crate) reads: fn(&str) -> bool,
}

pub(crate) struct Format {
    /// This is the key of the format under `[doc-comments]`, and the name of its reader.
    pub(crate) key: &'static str,
    pub(crate) reader: ReaderDispatch,
    pub(crate) directive_syntax: DirectiveSyntax,
    /// This is how the syntax of the format marks code in a sentence, or `None` if it has no such mark.
    /// A block that a parser of CommonMark or GFM has read uses backticks instead.
    pub(crate) code_mark: Option<CodeMark>,
    pub(crate) tag_handling: TagHandling,
}

/// This array contains one format for each key, in the order of the settings that `--show-settings` prints.
pub(crate) static FORMATS: [&Format; 17] = [
    &DOXYGEN,
    &JAVADOC,
    &XMLDOC,
    &DOCC,
    &JSDOC,
    &TYPEDOC,
    &KDOC,
    &DARTDOC,
    &LUACATS,
    &PHPDOC,
    &SCALADOC,
    &YARD,
    &SPHINX_DOCSTRING,
    &RUSTDOC,
    &GODOC,
    &ZIGDOC,
    &PSHELP,
];

/// These are the keys of `FORMATS`, which a message of serde lists.
pub(crate) static KEYS: [&str; 17] = [
    "doxygen",
    "javadoc",
    "xmldoc",
    "docc",
    "jsdoc",
    "typedoc",
    "kdoc",
    "dartdoc",
    "luacats",
    "phpdoc",
    "scaladoc",
    "yard",
    "docstring",
    "rustdoc",
    "godoc",
    "zigdoc",
    "pshelp",
];

#[must_use]
pub(crate) fn format(key: &str) -> Option<&'static Format> {
    FORMATS.iter().copied().find(|format| format.key == key)
}

/// Returns `name` without the `@` or `\` before a command of Doxygen.
fn strip_command_marker(name: &str) -> &str {
    name.strip_prefix('@').or_else(|| name.strip_prefix('\\')).unwrap_or(name)
}

fn strip_at_sign(name: &str) -> &str {
    name.strip_prefix('@').unwrap_or(name)
}

/// Returns `name` as written, for a format whose names carry no marker.
fn unchanged_name(name: &str) -> &str {
    name
}

/// Returns `name` without the `@!` before a directive of YARD or the `@` before a tag.
fn strip_yard_marker(name: &str) -> &str {
    name.strip_prefix("@!").or_else(|| name.strip_prefix('@')).unwrap_or(name)
}

/// A command of Doxygen is a run of letters, digits and underscores after its `@` or `\`.
static COMMAND_NAME_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A[A-Za-z0-9_]+\z"));
/// The name of an element of the XML documentation is a letter or `_`, and then letters, digits, `_`, `.` and `-`.
/// A name with a prefix is another name than the one without, so the setting accepts no `:`.
static XML_NAME_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A[\p{Alphabetic}_][\p{Alphabetic}\p{N}_.-]*\z"));
/// The name of a callout of Swift is the text before the colon of a bullet item.
/// It contains no colon and no line feed, and no blank appears at either end.
static SWIFT_CALLOUT_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A[^\s:](?:[^:\n]*[^\s:])?\z"));
/// A tag of JSDoc is a run of characters other than blanks, as `toTags` in `lib/jsdoc/doclet.js` reads its title.
/// A name of the configuration contains no `@` and no brace, so that it names a block tag and an inline tag alike.
static JSDOC_TAG_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A[^\s@{}]+\z"));
/// A tag of TypeDoc is an ASCII letter and then ASCII letters, digits and dashes, as its lexer reads it.
static TYPEDOC_TAG_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A[A-Za-z][A-Za-z0-9-]*\z"));
/// A tag of YARD follows `DocstringParser::META_MATCH` (`((?:\w\.?)+)` with ASCII `\w`).
static YARD_TAG_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A(?:[A-Za-z0-9_]\.?)+\z"));

/// This format reads the doc comments that `[doc-formats]` marks with custom markers, as GitHub Flavored Markdown.
pub(crate) static CUSTOM: Format = Format {
    key: "custom",
    reader: ReaderDispatch::Comment(|comment, _| custom::read(comment)),
    directive_syntax: DirectiveSyntax::Markdown,
    code_mark: Some(CodeMark::Backticks),
    tag_handling: TagHandling::Layer,
};

/// The names of `[doc-comments.doxygen]` are the commands that a project adds to Doxygen, such as with `ALIASES` in its
/// `Doxyfile`.
/// A name has no `\` or `@`.
/// The setting `[doc-comments.doxygen]` of a configuration provides them.
/// The lists of the setting mean this:
/// - In `prose-tags`, the paragraph after each of these commands is prose, as after `\note`.
/// - In `code-tags`, each of these commands is a word of code in a sentence, such as `@true`.
/// - In `ignore-tags`, each of these commands and the rest of its line are not prose.
pub(crate) static DOXYGEN: Format = Format {
    key: "doxygen",
    reader: ReaderDispatch::Comment(doxygen::read),
    directive_syntax: DirectiveSyntax::None,
    code_mark: Some(CodeMark::Backticks),
    tag_handling: TagHandling::Reader(TagConvention {
        tool: "Doxygen",
        noun: "command",
        example: "@true",
        strip_marker: strip_command_marker,
        is_valid: |name| COMMAND_NAME_RE.is_match(name),
        reads: doxygen::reads,
    }),
};
pub(crate) static RUSTDOC: Format = Format {
    key: "rustdoc",
    reader: ReaderDispatch::Comment(|comment, _| rustdoc::read(comment)),
    directive_syntax: DirectiveSyntax::Markdown,
    code_mark: Some(CodeMark::Backticks),
    tag_handling: TagHandling::Layer,
};
pub(crate) static GODOC: Format = Format {
    key: "godoc",
    reader: ReaderDispatch::Go(godoc::read),
    directive_syntax: DirectiveSyntax::None,
    code_mark: Some(CodeMark::GoDocLink),
    tag_handling: TagHandling::Layer,
};
/// The reference and Autodoc define no tag.
/// So the comment layer applies the tags of `[doc-comments.zigdoc]` and its default tags, as in a plain comment.
/// A name of the project matches `@name` or `\name` (`match_tag`).
/// A label such as `Takes:` matches as written.
/// The comment layer removes a default label such as `TODO:` or `NOTE(name):` (`COMMENT_ANNOTATION_RE`).
/// Each matches at the start of a line.
pub(crate) static ZIGDOC: Format = Format {
    key: "zigdoc",
    reader: ReaderDispatch::Comment(|comment, _| zigdoc::read(comment)),
    directive_syntax: DirectiveSyntax::None,
    code_mark: Some(CodeMark::Backticks),
    tag_handling: TagHandling::Layer,
};
pub(crate) static PSHELP: Format = Format {
    key: "pshelp",
    reader: ReaderDispatch::Help(pshelp::read),
    directive_syntax: DirectiveSyntax::None,
    code_mark: None,
    tag_handling: TagHandling::Layer,
};
/// The names of `[doc-comments.javadoc]` are the tags that a project adds to Javadoc, as the `-tag` options and the
/// taglets of its build do.
/// The reader reads no setting of a build, as the section "Places of prose" of `doc_comments/README.md` says.
/// So the setting `[doc-comments.javadoc]` of a configuration provides them.
/// A name has no `@` and no braces.
/// The lists of the setting mean this:
/// - In `prose-tags`, the content of each of these tags is prose.
/// - In `code-tags`, the content of each of these tags is code.
/// - In `ignore-tags`, the content of each of these tags is not prose.
pub(crate) static JAVADOC: Format = Format {
    key: "javadoc",
    reader: ReaderDispatch::Comment(javadoc::read),
    directive_syntax: DirectiveSyntax::None,
    code_mark: Some(CodeMark::JavadocTag),
    tag_handling: TagHandling::Reader(TagConvention {
        tool: "Javadoc",
        noun: "tag",
        example: "apiNote",
        strip_marker: strip_at_sign,
        is_valid: javadoc::is_tag_name,
        reads: javadoc::reads,
    }),
};
/// The names of `[doc-comments.xmldoc]` are the elements that a project adds to the documentation, such as the unknown
/// tags that the documentation allows.
/// The setting `[doc-comments.xmldoc]` of a configuration provides them.
/// The lists of the setting mean this:
/// - In `prose-tags`, the content of each of these elements is prose, as the content of an element that no
///   documentation defines.
/// - In `code-tags`, the content of each of these elements is code, as the content of `c`.
/// - In `ignore-tags`, each of these elements and its content produce no block, as `inheritdoc` does.
pub(crate) static XMLDOC: Format = Format {
    key: "xmldoc",
    reader: ReaderDispatch::Comment(xmldoc::read),
    directive_syntax: DirectiveSyntax::Markdown,
    code_mark: Some(CodeMark::XmlElement),
    tag_handling: TagHandling::Reader(TagConvention {
        tool: "C#",
        noun: "element",
        example: "threadsafety",
        strip_marker: unchanged_name,
        is_valid: |name| XML_NAME_RE.is_match(name),
        reads: xmldoc::reads,
    }),
};
/// The names of `[doc-comments.docc]` are the callouts that a project adds to the documentation of DocC.
/// The reader reads one file and no build setting of a project.
/// So the setting `[doc-comments.docc]` of a configuration provides them.
/// A name is the text before the colon of the bullet item, such as `Safety` in `- Safety: ...`.
/// The lists of the setting mean this:
/// - In `prose-tags`, the description of each of these callouts is prose.
/// - In `code-tags`, the description of each of these callouts is code.
/// - In `ignore-tags`, the description of each of these callouts is not prose.
pub(crate) static DOCC: Format = Format {
    key: "docc",
    reader: ReaderDispatch::Comment(docc::read),
    directive_syntax: DirectiveSyntax::Markdown,
    code_mark: Some(CodeMark::Backticks),
    tag_handling: TagHandling::Reader(TagConvention {
        tool: "DocC",
        noun: "callout",
        example: "Safety",
        strip_marker: unchanged_name,
        is_valid: |name| SWIFT_CALLOUT_RE.is_match(name),
        reads: docc::reads,
    }),
};
/// This format reads the docstrings of the styles that contain reStructuredText.
pub(crate) static SPHINX_DOCSTRING: Format = Format {
    key: "docstring",
    reader: ReaderDispatch::Docstring(docstring::read),
    directive_syntax: DirectiveSyntax::Rst,
    code_mark: Some(CodeMark::DoubleBackticks),
    tag_handling: TagHandling::Layer,
};
/// This format reads the docstrings of the styles of mkdocstrings, which contain Markdown.
/// It has the key of `SPHINX_DOCSTRING`, because every style reads the tags of `[doc-comments.docstring]`.
/// `FORMATS` does not contain it, because that array lists each key once.
pub(crate) static GRIFFE_DOCSTRING: Format = Format {
    key: "docstring",
    reader: ReaderDispatch::Docstring(docstring::read),
    directive_syntax: DirectiveSyntax::Markdown,
    code_mark: Some(CodeMark::Backticks),
    tag_handling: TagHandling::Layer,
};
/// The names of `[doc-comments.jsdoc]` are the tags that a project adds to JSDoc, as its plugins and its templates do.
/// The reader reads no configuration of JSDoc, because a build can compute it and a file of its own cannot show it.
/// So the setting `[doc-comments.jsdoc]` of a configuration provides them.
/// A name has no `@` and no braces, and it names a block tag and an inline tag alike.
/// The lists of the setting mean this:
/// - In `prose-tags`, the content of each of these tags is prose.
/// - In `code-tags`, the content of each of these tags is code.
/// - In `ignore-tags`, the content of each of these tags is not prose.
pub(crate) static JSDOC: Format = Format {
    key: "jsdoc",
    reader: ReaderDispatch::Comment(jsdoc::read),
    directive_syntax: DirectiveSyntax::Markdown,
    code_mark: Some(CodeMark::Backticks),
    tag_handling: TagHandling::Reader(TagConvention {
        tool: "JSDoc",
        noun: "tag",
        example: "category",
        strip_marker: strip_at_sign,
        is_valid: |name| JSDOC_TAG_RE.is_match(name),
        reads: jsdoc::reads,
    }),
};
/// The names of `[doc-comments.typedoc]` are the tags that a project adds to TypeDoc, as its `tsdoc.json` or its
/// options `blockTags`, `inlineTags` and `modifierTags` do.
/// The reader reads neither, because a reader of one file does not read the build of its project.
/// So the setting `[doc-comments.typedoc]` of a configuration provides them.
/// A name has no `@` and no braces.
/// The lists of the setting mean this:
/// - In `prose-tags`, the content of each of these tags is prose.
/// - In `code-tags`, each of these tags is a word of code.
/// - In `ignore-tags`, the content of each of these tags is not prose.
pub(crate) static TYPEDOC: Format = Format {
    key: "typedoc",
    reader: ReaderDispatch::Comment(typedoc::read),
    directive_syntax: DirectiveSyntax::Markdown,
    code_mark: Some(CodeMark::Backticks),
    tag_handling: TagHandling::Reader(TagConvention {
        tool: "TypeDoc",
        noun: "tag",
        example: "apiNote",
        strip_marker: strip_at_sign,
        is_valid: |name| TYPEDOC_TAG_RE.is_match(name),
        reads: typedoc::reads,
    }),
};
/// The names of `[doc-comments.kdoc]` are the block tags that a project adds to KDoc.
/// Dokka renders a tag that it does not know as a section of its own, so a project names what its content is.
/// A name has no `@`.
/// The lists of the setting mean this:
/// - In `prose-tags`, the content of each of these tags is prose.
/// - In `code-tags`, the content of each of these tags is code.
/// - In `ignore-tags`, the content of each of these tags is not prose.
pub(crate) static KDOC: Format = Format {
    key: "kdoc",
    reader: ReaderDispatch::Comment(kdoc::read),
    directive_syntax: DirectiveSyntax::Markdown,
    code_mark: Some(CodeMark::Backticks),
    tag_handling: TagHandling::Reader(TagConvention {
        tool: "KDoc",
        noun: "tag",
        example: "apiNote",
        strip_marker: strip_at_sign,
        is_valid: kdoc::is_tag_name,
        reads: kdoc::reads,
    }),
};
/// The names of `[doc-comments.dartdoc]` are the directives that a project adds to dartdoc.
/// Dartdoc leaves a directive that it does not know in the text, so a project names what it contains.
/// A name has no `{@`, no `}` and no `@`.
/// The lists of the setting mean this:
/// - In `prose-tags`, the arguments of each of these directives are prose.
/// - In `code-tags`, each of these directives is code.
/// - In `ignore-tags`, each of these directives is not prose.
pub(crate) static DARTDOC: Format = Format {
    key: "dartdoc",
    reader: ReaderDispatch::Comment(dartdoc::read),
    directive_syntax: DirectiveSyntax::Markdown,
    code_mark: Some(CodeMark::Backticks),
    tag_handling: TagHandling::Reader(TagConvention {
        tool: "dartdoc",
        noun: "directive",
        example: "draft",
        strip_marker: unchanged_name,
        is_valid: dartdoc::is_tag_name,
        reads: dartdoc::reads,
    }),
};
/// The names of `[doc-comments.luacats]` are the tags that a project adds to the annotations.
/// A name has no `@`.
/// The lists of the setting mean this:
/// - In `prose-tags`, the rest of the line of each of these tags is prose.
/// - In `code-tags`, the rest of the line of each of these tags is code.
/// - In `ignore-tags`, the rest of the line of each of these tags is not prose.
pub(crate) static LUACATS: Format = Format {
    key: "luacats",
    reader: ReaderDispatch::Comment(luacats::read),
    directive_syntax: DirectiveSyntax::Markdown,
    code_mark: Some(CodeMark::Backticks),
    tag_handling: TagHandling::Reader(TagConvention {
        tool: "LuaLS",
        noun: "annotation",
        example: "note",
        strip_marker: unchanged_name,
        is_valid: luacats::is_tag_name,
        reads: luacats::reads,
    }),
};
/// The names of `[doc-comments.phpdoc]` are the tags that a project adds to `PHPDoc`.
/// A name has no `@` and no braces.
/// The lists of the setting mean this:
/// - In `prose-tags`, the content of each of these tags is prose.
/// - In `code-tags`, the content of each of these tags is code.
/// - In `ignore-tags`, the content of each of these tags is not prose.
pub(crate) static PHPDOC: Format = Format {
    key: "phpdoc",
    reader: ReaderDispatch::Comment(phpdoc::read),
    directive_syntax: DirectiveSyntax::Markdown,
    code_mark: None,
    tag_handling: TagHandling::Reader(TagConvention {
        tool: "PHPDoc",
        noun: "tag",
        example: "phpstan-impure",
        strip_marker: unchanged_name,
        is_valid: phpdoc::is_tag_name,
        reads: phpdoc::reads,
    }),
};
/// The names of `[doc-comments.scaladoc]` are the tags that a project adds to Scaladoc.
/// Scaladoc 3.10.1 drops the content of a tag that it does not know, and the reader reads it as prose.
/// So a project names what the content of such a tag is.
/// A name contains no blank, and the `@` before it is optional.
/// The lists of the setting mean this:
/// - In `prose-tags`, the content of each of these tags is prose.
/// - In `code-tags`, the content of each of these tags is code.
/// - In `ignore-tags`, the content of each of these tags is not prose.
pub(crate) static SCALADOC: Format = Format {
    key: "scaladoc",
    reader: ReaderDispatch::Comment(scaladoc::read),
    directive_syntax: DirectiveSyntax::Markdown,
    code_mark: Some(CodeMark::Backticks),
    tag_handling: TagHandling::Reader(TagConvention {
        tool: "Scaladoc",
        noun: "tag",
        example: "todo",
        strip_marker: strip_at_sign,
        is_valid: scaladoc::is_tag_name,
        reads: scaladoc::reads,
    }),
};
/// The names of `[doc-comments.yard]` are the tags that a project adds to YARD under `[doc-comments.yard]`.
/// A name has no `@` or `@!`.
/// The lists of the setting mean this:
/// - In `prose-tags`, the content of each of these tags is prose.
/// - In `code-tags`, the content of each of these tags is code.
/// - In `ignore-tags`, the content of each of these tags is not prose.
pub(crate) static YARD: Format = Format {
    key: "yard",
    reader: ReaderDispatch::Comment(yard::read),
    directive_syntax: DirectiveSyntax::Markdown,
    code_mark: Some(CodeMark::Backticks),
    tag_handling: TagHandling::Reader(TagConvention {
        tool: "YARD",
        noun: "tag",
        example: "custom",
        strip_marker: strip_yard_marker,
        is_valid: |name| YARD_TAG_RE.is_match(name),
        reads: yard::reads,
    }),
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_name_each_format_in_its_order() {
        let keys: Vec<&str> = FORMATS.iter().map(|format| format.key).collect();
        assert_eq!(keys, KEYS);
    }

    /// A message shows the example as a name that a project can write.
    #[test]
    fn a_project_can_add_the_example_of_each_format() {
        for format in FORMATS {
            if let TagHandling::Reader(convention) = &format.tag_handling {
                let name = (convention.strip_marker)(convention.example);
                assert!((convention.is_valid)(name), "{}: {name}", format.key);
                assert!(!(convention.reads)(name), "{}: {name}", format.key);
            }
        }
    }

    /// A new reader of Markdown with `DirectiveSyntax::None` compiles.
    /// Then a directive in an HTML comment has no effect.
    #[test]
    fn only_these_formats_read_no_directive_in_their_own_comment_syntax() {
        let keys: Vec<&str> = FORMATS
            .iter()
            .filter(|format| format.directive_syntax == DirectiveSyntax::None)
            .map(|format| format.key)
            .collect();
        assert_eq!(keys, ["doxygen", "javadoc", "godoc", "zigdoc", "pshelp"]);
    }
}
