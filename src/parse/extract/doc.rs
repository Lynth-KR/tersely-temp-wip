// SPDX-License-Identifier: MIT
//! This module defines `DocSyntax`, the extraction rules by which a doc tool or compiler recognizes, joins, and splits
//! doc comments.
//!
//! Each `DocFormatBinding` pairs a `[doc-formats]` value with a body `Format` and a `DocSyntax`, isolating doc-tool
//! conventions from language grammars.
//! Extraction is a layer below the doc formats.
//! So it reads from `DocSyntaxByLanguage` the syntaxes that the project selects.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;

use super::{CommentForm, CommentKind};
use crate::parse::kind::FileKind;
use crate::parse::language::BlockCommentKind;

/// This map contains the doc syntax that the project selects for the identifier of each language.
/// A language without an entry has only plain comments.
#[derive(Clone, Debug, Default)]
pub(crate) struct DocSyntaxByLanguage<'a>(BTreeMap<&'static str, &'a DocSyntax>);

impl<'a> DocSyntaxByLanguage<'a> {
    pub(crate) fn syntax_of_kind(&self, kind: FileKind) -> Option<&'a DocSyntax> {
        self.0.get(kind.id).copied()
    }
}

impl<'a> FromIterator<(&'static str, &'a DocSyntax)> for DocSyntaxByLanguage<'a> {
    fn from_iter<I: IntoIterator<Item = (&'static str, &'a DocSyntax)>>(entries: I) -> Self {
        Self(entries.into_iter().collect())
    }
}

/// This regex matches the opener of a long comment of Lua and the blanks after it up to an `@`.
/// The blanks are the characters that the pattern class `%s` of Lua matches: a space, `\t`, `\n`, `\v`, `\f` or `\r`.
static LUA_LONG_DOC_REGEX: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A--\[=*\[[ \t\n\x0B\x0C\r]*@"));

/// This enum specifies how a doc tool classifies the opener of a block comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BlockOpenerRule {
    /// No opener of a block comment marks a doc comment for this tool.
    /// A block comment can still be a doc comment by `accepts_lua_long_doc` or `accepts_position_doc`.
    None,
    /// If `DocSyntax::openers` contains the opener, a comment that starts with `/*!` has the opener `/*!`.
    /// Under the same condition, a comment that starts with `/**`, but not with `/***` or `/**/`, has the opener `/**`.
    CStandard,
    /// This rule includes `CStandard`, and a comment that starts with `/***` has the opener `/**`.
    CStarRuns,
    /// This rule includes `CStarRuns`, and `/**/` opens an empty `/**` doc comment.
    CStarRunsAndEmpty,
    /// PHP 8.4 requires whitespace after `/**` (`"/**"{WHITESPACE}` in `Zend/zend_language_scanner.l`).
    CPhpWhitespace,
    /// This variant contains the block markers that the project configures, sorted longest-first for matching.
    Custom(Vec<String>),
}

/// This enum specifies how a doc tool extracts the opener of a line comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LineOpenerRule {
    /// A line opener is the full run of its leading marker character.
    /// When `openers` lists `//!`, a line starting with `//!` has `//!` as its opener.
    Exact,
    /// Any run of three or more `/` characters opens a doc line, and the full run is the opener.
    SlashRuns,
    /// Any line starting with `///` (including `////`) has `///` as its opener (`lib/Markup/LineList.cpp`).
    SwiftSlashRun,
    /// Unless a `---` line is a banner frame of four or more `-` characters, it opens a `LuaCATS` doc line.
    LuaTripleDash,
    /// A `#:` line that is a doc comment by its position receives `#:` as its opener.
    /// So the variable comments of autodoc form their own run.
    PythonHashColon,
    /// This variant contains the line markers that the project configures, sorted longest-first for matching.
    Custom(Vec<String>),
}

/// This enum specifies how consecutive line comments join into one run for a doc tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RunJoinRule {
    SameOpener,
    /// Doxygen joins consecutive `///` and `//!` lines into one comment.
    DoxygenSlashPair,
    /// Consecutive lines starting with `///` (including `////`) join into one comment.
    SlashRuns,
}

/// This enum specifies when a doc comment after code on its line joins doc lines below it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum JoinAfterCodeRule {
    Never,
    /// A `///` comment after code joins doc lines below it (rustc, Swift, Roslyn).
    TripleSlash,
    /// A `///` or `//!` comment after code joins doc lines below it (Clang / Objective-C DocC).
    TripleSlashOrBang,
    /// Any run of three or more `/` characters after code joins doc lines below it (Javadoc, dartdoc).
    SlashRuns,
    /// A `#` comment after code joins `#` lines below it at its column (YARD).
    Hash,
}

/// This enum specifies which `split-doc-comment` rule checks consecutive doc comments for a doc tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SplitRule {
    None,
    Rust,
    Swift,
    Zig,
    CSharp,
    Dart,
    Lua,
}

/// This enum selects how Python extraction collects docstrings when a Python doc format is active.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PythonDocstringMode {
    Sphinx,
    Griffe,
}

/// This struct groups validated custom doc comment markers by whether they open line or block comments.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct CustomMarkers {
    pub(crate) line_markers: Vec<String>,
    pub(crate) block_markers: Vec<String>,
}

/// This struct declares the extraction-time doc-comment rules of one doc tool or compiler frontend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DocSyntax {
    /// These openers mark a doc comment by exact match.
    pub(crate) openers: &'static [&'static str],
    pub(crate) block_opener_rule: BlockOpenerRule,
    pub(crate) line_opener_rule: LineOpenerRule,
    /// When true, a Lua long comment `--[=*[` whose text starts with `@` after blanks is a doc comment.
    pub(crate) accepts_lua_long_doc: bool,
    /// When true, a comment marked as a doc comment by its position (Go, YARD, PowerShell help, Sphinx `#:`) is `Doc`.
    pub(crate) accepts_position_doc: bool,
    pub(crate) run_join_rule: RunJoinRule,
    /// When true, consecutive line comments join only when they start at the same column (YARD 0.9.47).
    pub(crate) requires_same_column: bool,
    pub(crate) join_after_code_rule: JoinAfterCodeRule,
    pub(crate) split_rule: SplitRule,
    pub(crate) python_docstring_mode: Option<PythonDocstringMode>,
}

impl DocSyntax {
    const fn new(
        openers: &'static [&'static str],
        block_opener_rule: BlockOpenerRule,
        line_opener_rule: LineOpenerRule,
    ) -> Self {
        Self {
            openers,
            block_opener_rule,
            line_opener_rule,
            accepts_lua_long_doc: false,
            accepts_position_doc: false,
            run_join_rule: RunJoinRule::SameOpener,
            requires_same_column: false,
            join_after_code_rule: JoinAfterCodeRule::Never,
            split_rule: SplitRule::None,
            python_docstring_mode: None,
        }
    }

    pub(crate) fn custom(mut markers: CustomMarkers) -> Self {
        sort_longest_first(&mut markers.line_markers);
        sort_longest_first(&mut markers.block_markers);
        let line_opener_rule = if markers.line_markers.is_empty() {
            LineOpenerRule::Exact
        } else {
            LineOpenerRule::Custom(markers.line_markers)
        };
        let block_opener_rule = if markers.block_markers.is_empty() {
            BlockOpenerRule::None
        } else {
            BlockOpenerRule::Custom(markers.block_markers)
        };
        Self::new(&[], block_opener_rule, line_opener_rule)
    }

    const fn with_lua_long_doc(mut self) -> Self {
        self.accepts_lua_long_doc = true;
        self
    }

    const fn with_position_doc(mut self) -> Self {
        self.accepts_position_doc = true;
        self
    }

    const fn with_run_join_rule(mut self, run_join_rule: RunJoinRule) -> Self {
        self.run_join_rule = run_join_rule;
        self
    }

    const fn with_same_column(mut self) -> Self {
        self.requires_same_column = true;
        self
    }

    const fn with_join_after_code_rule(mut self, join_after_code_rule: JoinAfterCodeRule) -> Self {
        self.join_after_code_rule = join_after_code_rule;
        self
    }

    const fn with_split_rule(mut self, split_rule: SplitRule) -> Self {
        self.split_rule = split_rule;
        self
    }

    const fn with_python_docstring_mode(mut self, mode: PythonDocstringMode) -> Self {
        self.python_docstring_mode = Some(mode);
        self
    }

    pub(super) const fn uses_griffe_docstrings(&self) -> bool {
        matches!(self.python_docstring_mode, Some(PythonDocstringMode::Griffe))
    }
}

fn sort_longest_first(markers: &mut [String]) {
    markers.sort_by(|left, right| right.len().cmp(&left.len()).then_with(|| left.cmp(right)));
}

// The doc openers follow these rules:
// - In C, C++ and Objective-C, `////`, `/***` and `/**/` open banner frames, so they stay plain comments even though
//   Clang reads them as doc comments.
// - The spec of the standard doclet of JDK 27 says that each line of a Markdown comment begins with optional whitespace
//   followed by `///`.
//   `javadoc` 25.0.5.1 reads `//// text` as the Markdown comment `/ text`.
// - Section 2.1 of the dartdoc spec names a comment that starts with `///`, and `findDartDoc` in `parser_impl.dart` of
//   `_fe_analyzer_shared` 111.0.0 accepts `////` too.
// - `/***` opens a doc comment for javac, Kotlin, Scala, TypeScript, Dart and Swift.
//   rustc, Roslyn, JSDoc 4 and Doxygen (with default `JAVADOC_BANNER = NO`) read it as a plain comment.
// - `/**/` is an empty doc comment in Swift (`getCommentKind` in `lib/AST/RawComment.cpp`), Dart (`findDartDoc`), and
//   Scala (`isDocComment` in `Comments.scala` of Scala 3.10.1).

pub(crate) static RUSTDOC: DocSyntax =
    DocSyntax::new(&["///", "//!", "/**", "/*!"], BlockOpenerRule::CStandard, LineOpenerRule::Exact)
        .with_join_after_code_rule(JoinAfterCodeRule::TripleSlash)
        .with_split_rule(SplitRule::Rust);

pub(crate) static DOXYGEN: DocSyntax =
    DocSyntax::new(&["///", "//!", "/**", "/*!"], BlockOpenerRule::CStandard, LineOpenerRule::Exact)
        .with_run_join_rule(RunJoinRule::DoxygenSlashPair);

// `getCommentKind` in `clang/lib/AST/RawCommentList.cpp` of llvmorg-23.1.7 classifies `///`, `//!`, `/**` and `/*!` as
// doc comments.
// Clang's `addComment` joins a doc comment after code with a doc comment on the next line.
pub(crate) static CLANG_DOCC: DocSyntax =
    DocSyntax::new(&["///", "//!", "/**", "/*!"], BlockOpenerRule::CStandard, LineOpenerRule::Exact)
        .with_join_after_code_rule(JoinAfterCodeRule::TripleSlashOrBang);

pub(crate) static SWIFT_DOCC: DocSyntax =
    DocSyntax::new(&["///", "/**"], BlockOpenerRule::CStarRunsAndEmpty, LineOpenerRule::SwiftSlashRun)
        .with_join_after_code_rule(JoinAfterCodeRule::TripleSlash)
        .with_split_rule(SplitRule::Swift);

pub(crate) static GODOC: DocSyntax =
    DocSyntax::new(&[], BlockOpenerRule::None, LineOpenerRule::Exact).with_position_doc();

// JSDoc 4.0.5 converts `/*!*` into `/**` in `pretreat` (`lib/jsdoc/src/parser.js`), for minifiers that retain `/*!`.
// Its guide states that a comment must start with `/**`, so Tersely reads `/*!*` as a plain comment.
pub(crate) static JSDOC: DocSyntax = DocSyntax::new(&["/**"], BlockOpenerRule::CStandard, LineOpenerRule::Exact);

pub(crate) static TYPEDOC: DocSyntax = DocSyntax::new(&["/**"], BlockOpenerRule::CStarRuns, LineOpenerRule::Exact);

pub(crate) static JAVADOC: DocSyntax = DocSyntax::new(&["/**"], BlockOpenerRule::CStarRuns, LineOpenerRule::SlashRuns)
    .with_run_join_rule(RunJoinRule::SlashRuns)
    .with_join_after_code_rule(JoinAfterCodeRule::SlashRuns);

pub(crate) static KDOC: DocSyntax = DocSyntax::new(&["/**"], BlockOpenerRule::CStarRuns, LineOpenerRule::Exact);

pub(crate) static XMLDOC: DocSyntax =
    DocSyntax::new(&["///", "/**"], BlockOpenerRule::CStandard, LineOpenerRule::Exact)
        .with_join_after_code_rule(JoinAfterCodeRule::TripleSlash)
        .with_split_rule(SplitRule::CSharp);

pub(crate) static SCALADOC: DocSyntax =
    DocSyntax::new(&["/**"], BlockOpenerRule::CStarRunsAndEmpty, LineOpenerRule::Exact);

pub(crate) static DARTDOC: DocSyntax =
    DocSyntax::new(&["///", "/**"], BlockOpenerRule::CStarRunsAndEmpty, LineOpenerRule::SlashRuns)
        .with_run_join_rule(RunJoinRule::SlashRuns)
        .with_join_after_code_rule(JoinAfterCodeRule::SlashRuns)
        .with_split_rule(SplitRule::Dart);

pub(crate) static ZIGDOC: DocSyntax =
    DocSyntax::new(&["///", "//!"], BlockOpenerRule::None, LineOpenerRule::Exact).with_split_rule(SplitRule::Zig);

pub(crate) static PSHELP: DocSyntax =
    DocSyntax::new(&[], BlockOpenerRule::None, LineOpenerRule::Exact).with_position_doc();

pub(crate) static YARD: DocSyntax = DocSyntax::new(&[], BlockOpenerRule::None, LineOpenerRule::Exact)
    .with_position_doc()
    .with_same_column()
    .with_join_after_code_rule(JoinAfterCodeRule::Hash);

pub(crate) static LUACATS: DocSyntax = DocSyntax::new(&["---"], BlockOpenerRule::None, LineOpenerRule::LuaTripleDash)
    .with_lua_long_doc()
    .with_split_rule(SplitRule::Lua);

pub(crate) static PHPDOC: DocSyntax = DocSyntax::new(&["/**"], BlockOpenerRule::CPhpWhitespace, LineOpenerRule::Exact);

// `#:` comments become doc comments only by position (`python.rs` sets `is_doc_by_position`), not by opener alone.
pub(crate) static SPHINX_DOCSTRING: DocSyntax =
    DocSyntax::new(&[], BlockOpenerRule::None, LineOpenerRule::PythonHashColon)
        .with_position_doc()
        .with_python_docstring_mode(PythonDocstringMode::Sphinx);

pub(crate) static GRIFFE_DOCSTRING: DocSyntax = DocSyntax::new(&[], BlockOpenerRule::None, LineOpenerRule::Exact)
    .with_python_docstring_mode(PythonDocstringMode::Griffe);

/// Reports whether the first line of a C-style block comment opens a PHP 8.4 `T_DOC_COMMENT`.
/// PHP 8.4 requires whitespace after `/**` (`"/**"{WHITESPACE}` in `Zend/zend_language_scanner.l`), where whitespace is
/// space, tab, carriage return, or line feed.
pub(crate) fn is_php_docblock_opener(first_line: &str, has_more_lines: bool) -> bool {
    first_line
        .strip_prefix("/**")
        .is_some_and(|rest| rest.bytes().next().map_or(has_more_lines, |byte| matches!(byte, b' ' | b'\t' | b'\r')))
}

/// Reports whether `text` consists of one repeated ASCII byte, such as `///` or `###`.
fn is_uniform_ascii(text: &str) -> bool {
    let bytes = text.as_bytes();
    !bytes.is_empty() && bytes[0].is_ascii() && bytes.iter().all(|&byte| byte == bytes[0])
}

/// Returns the first custom marker in `markers` (sorted longest-first) that opens `text`.
/// It skips a marker for which `text` is a banner frame.
fn custom_marker_of<'a>(text: &str, markers: &'a [String], block_kind: Option<BlockCommentKind>) -> Option<&'a str> {
    for marker in markers {
        let Some(rest) = text.strip_prefix(marker.as_str()) else {
            continue;
        };
        // A uniform ASCII marker (such as `///` or `###`) does not match a longer run of the same character.
        // So banner frames remain plain comments.
        if is_uniform_ascii(marker) && rest.as_bytes().first() == marker.as_bytes().first() {
            continue;
        }
        // `/**` as a custom C-style block marker does not match the banner frames `/**/` and `/***`.
        // A project can list `/***` as a marker of its own, but `classify_custom_marker` rejects `/**/`.
        if block_kind == Some(BlockCommentKind::C) && marker == "/**" && (text == "/**/" || rest.starts_with('*')) {
            continue;
        }
        return Some(marker.as_str());
    }
    None
}

pub(super) struct DocClassification {
    pub(super) kind: CommentKind,
    /// This is the doc-specific marker, such as `///`, `/**`, `#:` or `---`, when the doc tool adds one.
    pub(super) marker: Option<String>,
}

/// Classifies a comment piece of `form` and source `text` under `syntax`, returning its `CommentKind` and any
/// doc-specific marker beyond the language's lexical opener.
pub(super) fn classify(
    syntax: Option<&DocSyntax>,
    form: CommentForm,
    text: &str,
    is_doc_by_position: bool,
) -> DocClassification {
    let Some(syntax) = syntax else {
        return DocClassification { kind: CommentKind::Plain, marker: None };
    };
    match form {
        CommentForm::Docstring(_) => DocClassification { kind: CommentKind::Doc, marker: None },
        CommentForm::Block(block_kind) => {
            if let Some(marker) = block_doc_marker(text, syntax, block_kind) {
                DocClassification { kind: CommentKind::Doc, marker: Some(marker.to_string()) }
            } else if (syntax.accepts_lua_long_doc
                && matches!(block_kind, BlockCommentKind::LuaLong { .. })
                && LUA_LONG_DOC_REGEX.is_match(text))
                || (syntax.accepts_position_doc && is_doc_by_position)
            {
                DocClassification { kind: CommentKind::Doc, marker: None }
            } else {
                DocClassification { kind: CommentKind::Plain, marker: None }
            }
        }
        CommentForm::Line(_) => {
            if let Some(marker) = line_doc_marker(text, syntax, is_doc_by_position) {
                DocClassification { kind: CommentKind::Doc, marker: Some(marker.to_string()) }
            } else if syntax.accepts_position_doc && is_doc_by_position {
                DocClassification { kind: CommentKind::Doc, marker: None }
            } else {
                DocClassification { kind: CommentKind::Plain, marker: None }
            }
        }
    }
}

fn block_doc_marker<'a>(text: &str, syntax: &'a DocSyntax, block_kind: BlockCommentKind) -> Option<&'a str> {
    let is_c_block = block_kind == BlockCommentKind::C;
    match &syntax.block_opener_rule {
        BlockOpenerRule::Custom(markers) => custom_marker_of(text, markers, Some(block_kind)),
        BlockOpenerRule::CPhpWhitespace if is_c_block => php_block_doc_marker(text),
        BlockOpenerRule::CStandard | BlockOpenerRule::CStarRuns | BlockOpenerRule::CStarRunsAndEmpty if is_c_block => {
            let candidate = if syntax.block_opener_rule == BlockOpenerRule::CStarRunsAndEmpty && text == "/**/" {
                "/**"
            } else if text.starts_with("/*!") {
                "/*!"
            } else if let Some(rest) = text.strip_prefix("/**")
                && !rest.starts_with('/')
                && (!rest.starts_with('*') || syntax.block_opener_rule != BlockOpenerRule::CStandard)
            {
                "/**"
            } else {
                return None;
            };
            syntax.openers.contains(&candidate).then_some(candidate)
        }
        BlockOpenerRule::None
        | BlockOpenerRule::CPhpWhitespace
        | BlockOpenerRule::CStandard
        | BlockOpenerRule::CStarRuns
        | BlockOpenerRule::CStarRunsAndEmpty => None,
    }
}

/// Returns `"/**"` when `text` opens a PHP 8.4 `T_DOC_COMMENT`, or `None` for a plain block comment.
/// So `/**/`, `/***` and `/**x` open plain comments.
fn php_block_doc_marker(text: &str) -> Option<&'static str> {
    let (first_line, has_more_lines) = match text.split_once('\n') {
        Some((head, _)) => (head.strip_suffix('\r').unwrap_or(head), true),
        None => (text, false),
    };
    is_php_docblock_opener(first_line, has_more_lines).then_some("/**")
}

fn line_doc_marker<'a>(text: &'a str, syntax: &'a DocSyntax, is_doc_by_position: bool) -> Option<&'a str> {
    match &syntax.line_opener_rule {
        LineOpenerRule::Exact => {
            if syntax.openers.contains(&"//!") && text.starts_with("//!") {
                return Some("//!");
            }
            let first = text.bytes().next()?;
            let run = text.bytes().take_while(|&byte| byte == first).count();
            let candidate = &text[..run];
            syntax.openers.contains(&candidate).then_some(candidate)
        }
        LineOpenerRule::SlashRuns => {
            let run = text.bytes().take_while(|&byte| byte == b'/').count();
            (run >= 3).then_some(&text[..run])
        }
        // The Swift compiler reads `////` as `///` followed by a `/` (`getLineList` in `lib/Markup/LineList.cpp`).
        LineOpenerRule::SwiftSlashRun => text.starts_with("///").then_some("///"),
        LineOpenerRule::LuaTripleDash => lua_line_doc_marker(text),
        LineOpenerRule::PythonHashColon => (is_doc_by_position && text.starts_with("#:")).then_some("#:"),
        LineOpenerRule::Custom(markers) => custom_marker_of(text, markers, None),
    }
}

/// Returns the byte length to strip from each line of a line doc comment with `doc_marker` under `syntax`.
pub(super) fn line_doc_strip_len(syntax: &DocSyntax, doc_marker: &str) -> usize {
    match &syntax.line_opener_rule {
        LineOpenerRule::SlashRuns => "///".len(),
        LineOpenerRule::Exact
        | LineOpenerRule::SwiftSlashRun
        | LineOpenerRule::LuaTripleDash
        | LineOpenerRule::PythonHashColon
        | LineOpenerRule::Custom(_) => doc_marker.len(),
    }
}

/// Returns the opener of a line comment of Lua whose text is `text`, when the comment is a doc comment of `LuaCATS`.
/// The wiki of `LuaLS` names `---` as the prefix of an annotation ("Annotations").
/// So the opener is the three dashes, and the dashes after them are text.
/// For example, `---- item` contains the item `- item`.
/// A line of four dashes or more and nothing else is the frame of a banner.
/// It opens a doc comment in LDoc 1.5.0 (`start_comment_` in `ldoc/lang.lua`), and it means nothing to `LuaLS`.
/// So it is a plain comment, and `banner` reports it.
/// The rejected alternative classifies the frame as a doc comment.
/// Then the frame receives no `banner`, and `split-doc-comment` reports the plain comments that it frames.
fn lua_line_doc_marker(text: &str) -> Option<&'static str> {
    let line = text.trim_end();
    let is_banner_frame = line.len() >= 4 && line.bytes().all(|byte| byte == b'-');
    (text.starts_with("---") && !is_banner_frame).then_some("---")
}

fn is_three_slashes_or_more(opener: &str) -> bool {
    opener.starts_with("///")
}

/// Reports whether a line comment of `kind` with `opener` after code joins the lines below it under `syntax`.
pub(super) fn continues_after_code(syntax: Option<&DocSyntax>, kind: CommentKind, opener: &str) -> bool {
    let Some(syntax) = syntax else {
        return false;
    };
    kind == CommentKind::Doc
        && match syntax.join_after_code_rule {
            JoinAfterCodeRule::Never => false,
            JoinAfterCodeRule::TripleSlash => opener == "///",
            JoinAfterCodeRule::TripleSlashOrBang => opener == "///" || opener == "//!",
            JoinAfterCodeRule::SlashRuns => is_three_slashes_or_more(opener),
            JoinAfterCodeRule::Hash => opener.starts_with('#'),
        }
}

/// Reports whether consecutive line comments with these openers belong to one run under `syntax`.
pub(super) fn is_same_run(syntax: Option<&DocSyntax>, previous_opener: &str, next_opener: &str) -> bool {
    if previous_opener == next_opener {
        return true;
    }
    let Some(syntax) = syntax else {
        return false;
    };
    match syntax.run_join_rule {
        RunJoinRule::SameOpener => false,
        RunJoinRule::DoxygenSlashPair => {
            ["///", "//!"].contains(&previous_opener) && ["///", "//!"].contains(&next_opener)
        }
        RunJoinRule::SlashRuns => is_three_slashes_or_more(previous_opener) && is_three_slashes_or_more(next_opener),
    }
}
