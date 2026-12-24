// SPDX-License-Identifier: MIT
//! This module finds the comments of a source file, and distinguishes a doc comment from a plain comment.
//!
//! Each line of a comment is its source text, from the first byte of the comment on that line to its last byte there.
//! `text_with_syntax` retains the comment delimiters, so each byte retains its source place.
//! `uncomment` computes the range of each line without its comment syntax (`Line::uncommented`) for `ignores`, plain
//! comments and the rules of layout.
//! Each doc comment reader parses the comment by its own doc tool rules.

pub(crate) mod doc;
mod go;
mod griffe;
pub(crate) mod powershell;
mod python;
mod ruby;
mod rust;
mod scanner;
mod split;
mod svelte;
mod tokens;
mod treesitter;
mod uncomment;
mod unquote;
mod value;

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Range;

use crate::parse::ir::map::{Place, places_on_line};
use crate::parse::kind::{FileKind, Reading};
use crate::parse::language::{BlockCommentKind, BlockSyntax, Language, LineCommentKind};
use crate::text::position::{ByteInLine, ByteOffset, CharColumn, CharCount, LineNumber, raw_byte_range};
pub(crate) use doc::{CustomMarkers, DocSyntax, DocSyntaxByLanguage};
use powershell::Places;
pub(crate) use tokens::{code_lines, parse_code};
#[cfg(test)]
pub(crate) use value::escape_at;
pub(crate) use value::{ValueChar, docstring_value};

/// This enum says whether a comment is a doc comment, by its opener, its place or its content.
/// The reader of plain comments also reads a doc comment that no doc format of the project reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CommentKind {
    Plain,
    Doc,
}

/// This struct is the part of a comment on one source line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) number: LineNumber,
    /// This is the byte offset in the source line of the first byte of `text_with_syntax`.
    pub(crate) start: ByteInLine,
    /// This is the count of characters in the source line before `text_with_syntax`.
    /// A column counts these characters.
    /// Code can precede a doc comment on its line, and a character of the code can occupy more than one byte.
    pub(crate) chars_before: CharCount,
    /// This is the text of the comment on the line, with its comment syntax, such as the opener, a margin of `*` and
    /// the closer.
    /// It ends before the line end and before a `\r` there.
    pub(crate) text_with_syntax: String,
    /// This is `text_with_syntax` before a pattern of `block-ignores` or `token-ignores` masked a part of it.
    /// It is `None` when no pattern masked a part.
    /// A mask has one ASCII character for each byte of the text that it replaces.
    /// So a column counts the characters of this text.
    pub(crate) unmasked_text: Option<String>,
    /// This is true when a match of `block-ignores` replaced the first character of the uncommented text with a blank.
    pub(crate) starts_with_ignored_block: bool,
    /// This is the byte range of the uncommented text inside `text_with_syntax`.
    pub(crate) uncommented: Range<CommentLineOffset>,
}

/// This marker type names `Line::text_with_syntax` for `ByteOffset<CommentLineBytes>`.
/// `Line::source_offset_of` converts such an offset to an offset in the source line.
pub(crate) struct CommentLineBytes;

/// This is a byte offset in `Line::text_with_syntax`.
pub(crate) type CommentLineOffset = ByteOffset<CommentLineBytes>;

/// Returns `range`, whose bounds are byte offsets in `Line::text_with_syntax`, as a range of `CommentLineOffset`.
#[must_use]
pub(crate) fn comment_line_range(range: Range<usize>) -> Range<CommentLineOffset> {
    CommentLineOffset::new(range.start)..CommentLineOffset::new(range.end)
}

impl Line {
    #[must_use]
    pub(crate) fn uncommented_text(&self) -> &str {
        self.text_in(&self.uncommented)
    }

    #[must_use]
    fn whole_range(&self) -> Range<CommentLineOffset> {
        CommentLineOffset::ZERO..CommentLineOffset::new(self.text_with_syntax.len())
    }

    #[must_use]
    pub(crate) fn text_from(&self, position: CommentLineOffset) -> &str {
        &self.text_with_syntax[position.get()..]
    }

    #[must_use]
    pub(crate) fn range_from(&self, position: CommentLineOffset) -> Range<CommentLineOffset> {
        position..self.whole_range().end
    }

    #[must_use]
    pub(crate) fn text_in(&self, range: &Range<CommentLineOffset>) -> &str {
        &self.text_with_syntax[raw_byte_range(range)]
    }

    /// Returns the slice of `text_with_syntax` at `range`, or `None` when `range` is not a range of it.
    #[must_use]
    pub(crate) fn checked_text_in(&self, range: &Range<CommentLineOffset>) -> Option<&str> {
        self.text_with_syntax.get(raw_byte_range(range))
    }

    #[must_use]
    pub(crate) fn source_offset_of(&self, position: CommentLineOffset) -> ByteInLine {
        self.start + position.get()
    }

    #[must_use]
    pub(crate) fn source_range_of(&self, range: &Range<CommentLineOffset>) -> Range<ByteInLine> {
        self.source_offset_of(range.start)..self.source_offset_of(range.end)
    }

    /// Returns the byte offset in `text_with_syntax` of `source_offset`, a byte offset in the source line.
    /// For an offset before `start`, it returns the start of `text_with_syntax`.
    /// It does not bound an offset past `end`.
    #[must_use]
    fn comment_offset_of(&self, source_offset: ByteInLine) -> CommentLineOffset {
        CommentLineOffset::new(source_offset - self.start)
    }

    /// Returns the byte range in `text_with_syntax` of `source_range`, a byte range in the source line.
    /// A bound before `start` becomes the start of `text_with_syntax`.
    /// A bound past `end` stays past the end of `text_with_syntax`.
    /// Then the result is not a range of `text_with_syntax`.
    #[must_use]
    pub(crate) fn comment_range_of(&self, source_range: &Range<ByteInLine>) -> Range<CommentLineOffset> {
        self.comment_offset_of(source_range.start)..self.comment_offset_of(source_range.end)
    }

    /// Returns the column that a finding reports for `source_offset`, a byte offset in the source line.
    /// The column counts the characters before the comment and the characters of the comment before the offset.
    #[must_use]
    pub(crate) fn column_of(&self, source_offset: ByteInLine) -> CharColumn {
        let offset = self.comment_offset_of(source_offset).get();
        let unmasked_text = self.unmasked_text.as_ref().unwrap_or(&self.text_with_syntax);
        let chars_in_comment = unmasked_text.get(..offset).map_or(offset, |text| text.chars().count());
        CharColumn::after(CharCount::new(self.chars_before.get() + chars_in_comment))
    }

    #[must_use]
    pub(crate) fn place_at(&self, position: CommentLineOffset) -> Place {
        Place::new(self.number, self.source_offset_of(position))
    }

    /// Returns the source place of each byte of `text_with_syntax` at `range`.
    /// Every byte of a character stores the place of that character.
    #[must_use]
    pub(crate) fn places_in(&self, range: &Range<CommentLineOffset>) -> Vec<Option<Place>> {
        places_on_line(self.number, self.text_in(range), self.source_offset_of(range.start))
    }

    /// Returns the source place of each byte of `text_with_syntax`.
    #[must_use]
    pub(crate) fn places(&self) -> Vec<Option<Place>> {
        self.places_in(&self.whole_range())
    }

    /// Returns the byte offset in the source line after the last byte of `text_with_syntax`.
    #[must_use]
    pub(crate) fn end(&self) -> ByteInLine {
        self.start + self.text_with_syntax.len()
    }
}

/// Returns the column of `place`, a byte of one of `lines`, as a finding reports it.
pub(crate) fn column_in<'a>(lines: impl IntoIterator<Item = &'a Line>, place: Place) -> CharColumn {
    let line = lines.into_iter().find(|line| line.number == place.line);
    line.map_or(CharColumn::FIRST, |line| line.column_of(place.offset))
}

/// This enum says where the value of a `doc` attribute is, relative to a Rust doc comment of the same style and list.
/// rustdoc joins the doc comments and these values into one text, in the order of the source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DocValuePosition {
    /// No value precedes the comment, and the text continues with another doc comment or ends.
    None,
    /// No value precedes the comment, and the text continues with a value right after it.
    Next,
    /// A value precedes the comment.
    Earlier,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DocstringPrefix {
    None,
    LowerR,
    UpperR,
    LowerU,
    UpperU,
}

impl DocstringPrefix {
    #[must_use]
    pub(crate) const fn is_raw(self) -> bool {
        matches!(self, Self::LowerR | Self::UpperR)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DocstringQuote {
    Single,
    Double,
    TripleSingle,
    TripleDouble,
}

impl DocstringQuote {
    #[must_use]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Single => "'",
            Self::Double => "\"",
            Self::TripleSingle => "'''",
            Self::TripleDouble => "\"\"\"",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DocstringSyntax {
    pub(crate) kind: DocstringKind,
    pub(crate) prefix: DocstringPrefix,
    pub(crate) quote: DocstringQuote,
}

impl DocstringSyntax {
    /// Returns the literal opener of this Python docstring, combining its prefix and quotation marks.
    #[must_use]
    pub(crate) const fn opener(self) -> &'static str {
        // `lexical_opener` borrows these literals, so it allocates no string for a docstring.
        match (self.prefix, self.quote) {
            (DocstringPrefix::None, DocstringQuote::Single) => "'",
            (DocstringPrefix::None, DocstringQuote::Double) => "\"",
            (DocstringPrefix::None, DocstringQuote::TripleSingle) => "'''",
            (DocstringPrefix::None, DocstringQuote::TripleDouble) => "\"\"\"",
            (DocstringPrefix::LowerR, DocstringQuote::Single) => "r'",
            (DocstringPrefix::LowerR, DocstringQuote::Double) => "r\"",
            (DocstringPrefix::LowerR, DocstringQuote::TripleSingle) => "r'''",
            (DocstringPrefix::LowerR, DocstringQuote::TripleDouble) => "r\"\"\"",
            (DocstringPrefix::UpperR, DocstringQuote::Single) => "R'",
            (DocstringPrefix::UpperR, DocstringQuote::Double) => "R\"",
            (DocstringPrefix::UpperR, DocstringQuote::TripleSingle) => "R'''",
            (DocstringPrefix::UpperR, DocstringQuote::TripleDouble) => "R\"\"\"",
            (DocstringPrefix::LowerU, DocstringQuote::Single) => "u'",
            (DocstringPrefix::LowerU, DocstringQuote::Double) => "u\"",
            (DocstringPrefix::LowerU, DocstringQuote::TripleSingle) => "u'''",
            (DocstringPrefix::LowerU, DocstringQuote::TripleDouble) => "u\"\"\"",
            (DocstringPrefix::UpperU, DocstringQuote::Single) => "U'",
            (DocstringPrefix::UpperU, DocstringQuote::Double) => "U\"",
            (DocstringPrefix::UpperU, DocstringQuote::TripleSingle) => "U'''",
            (DocstringPrefix::UpperU, DocstringQuote::TripleDouble) => "U\"\"\"",
        }
    }
}

/// This enum records the syntactic form of a comment, which the extraction determines once when it reads the comment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CommentForm {
    /// The comment is a run of one or more line comments with a specific lexical opener.
    Line(LineCommentKind),
    Block(BlockCommentKind),
    Docstring(DocstringSyntax),
}

impl CommentForm {
    /// Returns the form of `piece_text`, a comment of `language`, from the comment delimiters of the language.
    /// It returns `None` when no delimiter of the language opens `piece_text`.
    fn of_piece(language: Language, piece_text: &str) -> Option<Self> {
        let delimiters = language.comment_delimiters();
        // The block openers `#=`, `#[[`, and `--[[` share a prefix with the line openers `#` or `--`.
        let block_kind = delimiters.block_syntaxes.iter().find_map(|syntax| syntax.block_kind_of(piece_text));
        block_kind.map(Self::Block).or_else(|| {
            let line_kind = delimiters.line_kinds.iter().find(|line_kind| piece_text.starts_with(line_kind.opener()));
            line_kind.copied().map(Self::Line)
        })
    }

    pub(crate) const fn is_line(self) -> bool {
        matches!(self, Self::Line(_))
    }

    pub(crate) const fn is_block(self) -> bool {
        matches!(self, Self::Block(_))
    }

    pub(crate) const fn is_c_block(self) -> bool {
        matches!(self, Self::Block(BlockCommentKind::C))
    }

    pub(crate) const fn is_docstring(self) -> bool {
        matches!(self, Self::Docstring(_))
    }

    pub(crate) const fn docstring_kind(self) -> Option<DocstringKind> {
        match self {
            Self::Docstring(syntax) => Some(syntax.kind),
            Self::Line(_) | Self::Block(_) => None,
        }
    }

    pub(crate) const fn is_raw_docstring(self) -> bool {
        match self {
            Self::Docstring(syntax) => syntax.prefix.is_raw(),
            Self::Line(_) | Self::Block(_) => false,
        }
    }

    /// Returns the lexical opener of this comment, independent of `[doc-formats]`.
    #[must_use]
    pub(crate) fn lexical_opener(self) -> Cow<'static, str> {
        match self {
            Self::Line(kind) => Cow::Borrowed(kind.opener()),
            Self::Block(kind) => kind.opener(),
            Self::Docstring(syntax) => Cow::Borrowed(syntax.opener()),
        }
    }
}

/// This struct is one comment: a block comment, a docstring, or a run of line comments on consecutive lines.
/// The lines of a run share one syntax opener, except where a doc tool joins lines with several openers.
/// Doxygen, for example, joins such lines (`doc::is_same_run`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Comment {
    pub(crate) kind: CommentKind,
    pub(crate) form: CommentForm,
    /// This is the doc-specific marker, such as `///`, `/**`, `#:` or `---`, when the active doc format adds one.
    pub(crate) doc_marker: Option<String>,
    /// This is true when code precedes the comment on its first line.
    pub(crate) follows_code: bool,
    /// This says what splits this doc comment from the one before it, when their doc tool reads the two as one text.
    /// Only the doc tools of the built-in formats of Rust, Swift, Zig, C#, Dart and Lua join doc comments in that way.
    /// It is `None` for every other format and for a doc comment that nothing splits.
    /// The reader skips a doc comment of Rust after a `doc` value of its style.
    /// So `split` is also `None` for such a comment.
    pub(crate) split: Option<Split>,
    /// This is `DocValuePosition::None` in every language except Rust.
    pub(crate) doc_value_position: DocValuePosition,
    /// This is true for the last comment before a `case` or `default` of a `switch` in JavaScript, TypeScript or Java.
    /// The first `case` counts too, although no case falls through to it.
    /// A `case` of Java with an arrow does not count.
    /// In JavaScript and TypeScript, it is also true for the last comment before the `}` of the only block of a case.
    /// ESLint and Checkstyle read a comment about a fall-through only there.
    pub(crate) ends_switch_case: bool,
    /// This is the kind of the code that contains the comment, which decides its doc format.
    /// It is the kind of the file, except in a component of Svelte, whose parts have their own kinds.
    pub(crate) code_kind: Option<FileKind>,
    pub(crate) lines: Vec<Line>,
}

impl Comment {
    /// Returns `doc_marker` when present, or the lexical opener of `form`.
    /// For Javadoc and dartdoc `////`, this returns `"////"` while extraction strips only three bytes.
    #[must_use]
    pub(crate) fn syntax_opener(&self) -> Cow<'_, str> {
        match &self.doc_marker {
            Some(marker) => Cow::Borrowed(marker.as_str()),
            None => self.form.lexical_opener(),
        }
    }

    /// Returns the comment as the source writes it, or `None` if no ignore pattern masked a part of it.
    pub(crate) fn source_comment(&self) -> Option<Self> {
        if self.lines.iter().all(|line| line.unmasked_text.is_none()) {
            return None;
        }
        let mut comment = self.clone();
        for line in &mut comment.lines {
            if let Some(source_text) = line.unmasked_text.take() {
                line.text_with_syntax = source_text;
            }
        }
        Some(comment)
    }
}

/// This struct is what splits two consecutive doc comments that their doc tool reads as one text.
/// The reader reads each alone, so `split-doc-comment` reports the place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Split {
    /// This is the first line of what splits the two doc comments.
    pub(crate) line: LineNumber,
    /// This is the byte offset in that line where what splits them starts, and 0 for a blank line.
    pub(crate) offset: ByteInLine,
    pub(crate) cut: Cut,
}

/// This enum is what appears between two doc comments that the doc tool of the language reads as one text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cut {
    /// The cut is a comment that is not a doc comment.
    Plain,
    /// The cut is a blank line.
    BlankLine,
    /// The cut is an attribute, `#[...]` or `#![...]`.
    Attribute,
}

/// This struct is one import spec in a Go source file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GoImport {
    pub(crate) name: Option<String>,
    pub(crate) path: String,
}

/// This struct contains the package name, the imports, and the declared names of each declaration of a Go source file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct GoContext {
    pub(crate) package: Option<String>,
    pub(crate) imports: Vec<GoImport>,
    /// This maps the start line of each top-level declaration to its declared names.
    /// The map has such an entry for the package clause too, with the name of the package.
    /// When several declarations start on one line, the line maps to the first one.
    /// A comment on the line before documents that one.
    pub(crate) declared: BTreeMap<LineNumber, Vec<String>>,
}

/// Returns the package name, the imports, and the declared names of the Go source `text`.
#[must_use]
pub(crate) fn go_context(text: &str) -> GoContext {
    go::context(text)
}

/// This struct is the source text of one comment node that the extraction produces.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Piece<'a> {
    /// This is the source line of the first byte.
    line: LineNumber,
    start: ByteInLine,
    /// This runs from the first byte of the comment to its last byte, without the line end after it.
    text: &'a str,
    form: CommentForm,
    follows_code: bool,
    /// This is `Comment::split` for a Rust doc comment.
    split: Option<Split>,
    /// This is `Comment::doc_value_position` for a Rust doc comment.
    doc_value_position: DocValuePosition,
    /// This is true for a comment that is a doc comment by the place where it appears.
    /// An example is a `#:` comment of Python before a variable or after it.
    is_doc_by_position: bool,
    /// This is `Comment::ends_switch_case` for a comment of JavaScript, TypeScript or Java.
    ends_switch_case: bool,
}

/// This enum indicates what a Python string docstring documents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DocstringKind {
    /// The string is the docstring of a module, a class or a function, or an additional docstring.
    /// With the styles `mkdocstrings-*`, every docstring is an `Item`, also the string after an assignment.
    Item,
    /// The string follows an assignment and documents a variable.
    /// Sphinx removes the margin of such a string with `dedent_docstring`.
    /// It removes the margin of any other docstring with `prepare_docstring`.
    Assigned,
    /// The string documents a property of a class, and napoleon treats this string as the docstring of a variable.
    /// `is_property` in `python.rs` identifies the property.
    Property,
}

impl DocstringKind {
    /// Reports whether the docstring documents a variable.
    /// Sphinx 9.2.0 hands such a docstring to napoleon as the docstring of an attribute or of data.
    pub(crate) fn documents_variable(self) -> bool {
        matches!(self, Self::Assigned | Self::Property)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CustomMarkerKind {
    Line,
    Block,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CustomMarkerError {
    /// The file kind is a document with no comment syntax.
    NoComments,
    /// The marker is empty or contains whitespace or a control character.
    InvalidCharacters,
    /// The marker starts with a construct that the language does not treat as an extensible comment opener.
    UnsupportedForm(&'static str),
    /// The marker does not extend any supported comment opener of the language by at least one character.
    DoesNotExtendOpener {
        supported_openers: Vec<&'static str>,
    },
    ContainsCloser {
        closer: &'static str,
    },
}

/// Validates and classifies one custom doc comment `marker` for `kind` using the same lexical delimiter table as
/// extraction.
pub(crate) fn classify_custom_marker(kind: FileKind, marker: &str) -> Result<CustomMarkerKind, CustomMarkerError> {
    if kind.is_document() {
        return Err(CustomMarkerError::NoComments);
    }
    if marker.is_empty() || marker.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return Err(CustomMarkerError::InvalidCharacters);
    }
    let delimiters = match kind.reading {
        Reading::Code(language) => language.comment_delimiters(),
        Reading::Scanned(syntax) => &syntax.delimiters,
        Reading::Markdown | Reading::Rst => return Err(CustomMarkerError::NoComments),
    };
    for forbidden_marker_prefix in delimiters.forbidden_marker_prefixes {
        if marker.starts_with(forbidden_marker_prefix.prefix) {
            return Err(CustomMarkerError::UnsupportedForm(forbidden_marker_prefix.reason));
        }
    }
    for &block_syntax in delimiters.block_syntaxes {
        if let Some(reason) = block_syntax.unsupported_marker_reason(marker) {
            return Err(CustomMarkerError::UnsupportedForm(reason));
        }
    }
    let extensible_line_kinds = delimiters.line_kinds.iter().copied().filter(|line_kind| line_kind.is_extensible());
    let extensible_block_syntaxes =
        delimiters.block_syntaxes.iter().copied().filter(|block_syntax| block_syntax.is_extensible());
    let supported_openers = || -> Vec<&'static str> {
        extensible_line_kinds
            .clone()
            .map(LineCommentKind::opener)
            .chain(extensible_block_syntaxes.clone().map(BlockSyntax::shortest_opener))
            .collect()
    };
    // The block openers `#=`, `#[[`, and `--[[` share a prefix with the line openers `#` or `--`.
    for block_syntax in extensible_block_syntaxes.clone() {
        let (opener, closer) = (block_syntax.shortest_opener(), block_syntax.shortest_closer());
        if marker.starts_with(opener) {
            if marker.len() <= opener.len() {
                return Err(CustomMarkerError::DoesNotExtendOpener { supported_openers: supported_openers() });
            }
            if marker.contains(closer) {
                return Err(CustomMarkerError::ContainsCloser { closer });
            }
            return Ok(CustomMarkerKind::Block);
        }
    }
    for line_kind in extensible_line_kinds.clone() {
        let opener = line_kind.opener();
        if marker.starts_with(opener) && marker.len() > opener.len() {
            return Ok(CustomMarkerKind::Line);
        }
    }
    Err(CustomMarkerError::DoesNotExtendOpener { supported_openers: supported_openers() })
}

impl Piece<'_> {
    /// Returns the last line of the piece by a count of its line feeds.
    /// A line ends at `\n`, so a `\r\n` ends a line too.
    /// A lone `\r` was the line end of Mac OS 9, and Tersely does not read it as a line end.
    /// C#, Java, JavaScript and Python do read it as a line end, but tree-sitter counts its rows by `\n` too.
    fn last_line(&self) -> LineNumber {
        self.line.advance(self.text.matches('\n').count())
    }

    /// Returns the lines of the piece, with the count of characters before its first byte in `source_lines` and the
    /// uncommented range of each line.
    fn lines(&self, source_lines: &[&str], opener: &str, line_strip_len: usize) -> Vec<Line> {
        let line_prefix = source_lines.get(self.line.index()).and_then(|line| line.get(..self.start.get()));
        let raw_lines: Vec<&str> = self.text.split('\n').map(|text| text.strip_suffix('\r').unwrap_or(text)).collect();
        let uncommented_ranges = uncomment::uncommented_ranges(self.form, opener, line_strip_len, &raw_lines);
        raw_lines
            .into_iter()
            .zip(uncommented_ranges)
            .enumerate()
            .map(|(line_index, (text, uncommented))| Line {
                number: self.line.advance(line_index),
                start: if line_index == 0 { self.start } else { ByteInLine::ZERO },
                chars_before: if line_index == 0 {
                    CharCount::new(line_prefix.map_or(self.start.get(), |prefix| prefix.chars().count()))
                } else {
                    CharCount::default()
                },
                text_with_syntax: text.to_string(),
                unmasked_text: None,
                starts_with_ignored_block: false,
                uncommented,
            })
            .collect()
    }
}

/// This struct tracks the previous comment piece to decide whether the next line comment joins its run.
struct PreviousPiece {
    last_line: LineNumber,
    is_line: bool,
    start: ByteInLine,
}

/// Returns the places of help that a PowerShell file of the path `path` has.
fn places_of(path: &str) -> Places {
    match std::path::Path::new(path).extension().and_then(|extension| extension.to_str()) {
        Some("psd1") => Places::Data,
        Some("psm1") => Places::Module,
        _ => Places::Script,
    }
}

/// Returns the kind of the code around each comment of `text`, the source of a file of the kind `kind`, once each.
/// For a component of Svelte, it returns the kinds of the parts that contain comments, and for each other file `kind`.
#[must_use]
pub(crate) fn code_kinds(kind: FileKind, text: &str) -> Vec<FileKind> {
    if kind.language() != Some(Language::Svelte) {
        return vec![kind];
    }
    let mut kinds: Vec<FileKind> = Vec::new();
    for (part, _) in svelte::pieces(text) {
        if !kinds.iter().any(|known_kind| known_kind.id == part.id) {
            kinds.push(part);
        }
    }
    kinds
}

pub(crate) struct Extraction {
    pub(crate) comments: Vec<Comment>,
    /// These are the places of Rust `allow` and `expect` attributes that omit a `reason = ...` argument.
    pub(crate) unreasoned_lint_attributes: Vec<Place>,
    /// This is true for a Python file whose syntax the grammar of tree-sitter does not accept, so `comments` is empty.
    pub(crate) has_unparsed_syntax: bool,
}

#[must_use]
pub(crate) fn comments_with(
    path: &str,
    kind: FileKind,
    text: &str,
    doc_syntax_by_language: &DocSyntaxByLanguage<'_>,
) -> Option<Vec<Comment>> {
    extract(path, kind, text, doc_syntax_by_language).map(|extracted| extracted.comments)
}

/// Extracts the comments and unreasoned Rust lint attributes of `text`, the source of `path` of kind `kind`, under
/// `doc_syntax_by_language`.
/// It returns `None` for a document, which has no comments.
/// A comment is what the language defines, and a doc comment is what the doc syntax of its kind recognizes.
/// A kind without a doc syntax has only plain comments, whose openers are the comment syntax of the language.
/// The style of Python decides which strings are docstrings.
/// The styles of mkdocstrings use the docstrings that Griffe extracts, and every other style uses those of Sphinx.
/// Without a style, a docstring is a string and not a comment, as the language reads it.
#[must_use]
pub(crate) fn extract(
    path: &str,
    kind: FileKind,
    text: &str,
    doc_syntax_by_language: &DocSyntaxByLanguage<'_>,
) -> Option<Extraction> {
    let language = kind.language();
    let uses_griffe = doc_syntax_by_language.syntax_of_kind(kind).is_some_and(DocSyntax::uses_griffe_docstrings);
    let mut unreasoned_lint_attributes = Vec::new();
    let mut has_unparsed_syntax = false;
    let mut pieces: Vec<(FileKind, Piece<'_>)> = if language == Some(Language::Svelte) {
        svelte::pieces(text)
    } else {
        let language_pieces = match language {
            Some(Language::Python) => {
                let python_pieces = python::pieces(text, uses_griffe);
                has_unparsed_syntax = python_pieces.is_none();
                python_pieces.unwrap_or_default()
            }
            Some(Language::Go) => go::pieces(text),
            Some(Language::Ruby) => ruby::pieces(text),
            Some(Language::Rust) => {
                let rust_scan = rust::scan(text);
                unreasoned_lint_attributes = rust_scan.unreasoned_lint_attributes;
                rust_scan.pieces
            }
            Some(Language::PowerShell) => powershell::pieces(text, places_of(path)),
            Some(Language::Lua) => treesitter::lua_pieces(text),
            Some(language) => treesitter::treesitter_pieces(text, language),
            None => match kind.reading {
                Reading::Scanned(syntax) => scanner::scan(text, syntax),
                Reading::Code(_) | Reading::Markdown | Reading::Rst => return None,
            },
        };
        language_pieces.into_iter().map(|piece| (kind, piece)).collect()
    };
    // `strip_shebang` of `rustc_lexer` decides what a shebang is in Rust, and `#![...]` is not a shebang.
    // `ruby::pieces` itself drops a leading shebang of Ruby, as YARD 0.9.47 does (`filter_magic_comments`).
    if text.starts_with("#!") && !matches!(language, Some(Language::Ruby | Language::Rust)) {
        pieces.retain(|(_, piece)| piece.line > LineNumber::FIRST);
    }
    pieces.sort_by_key(|(_, piece)| (piece.line, piece.start));
    // The lines end at `\n`, and `piece.line` counts the same way, as `Piece::last_line` says.
    // So `last_line.next() == piece.line` below joins the comments of two lines, and two `///` lines that only a lone
    // `\r` separates stay two comments.
    let source_lines: Vec<&str> = text.split('\n').collect();
    let mut comments: Vec<Comment> = Vec::new();
    let mut previous_piece: Option<PreviousPiece> = None;
    for (part_kind, piece) in pieces {
        let active_syntax = doc_syntax_by_language.syntax_of_kind(part_kind);
        if active_syntax.is_none_or(|syntax| syntax.python_docstring_mode.is_none()) && piece.form.is_docstring() {
            continue;
        }
        let classification = doc::classify(active_syntax, piece.form, piece.text, piece.is_doc_by_position);
        let lexical_opener = piece.form.lexical_opener();
        let syntax_opener: Cow<'_, str> = match &classification.marker {
            Some(marker) => Cow::Borrowed(marker.as_str()),
            None => Cow::Borrowed(lexical_opener.as_ref()),
        };
        let line_strip_len = match (active_syntax, &classification.marker) {
            (Some(syntax), Some(marker)) => doc::line_doc_strip_len(syntax, marker),
            _ => lexical_opener.len(),
        };
        let joins_previous = piece.form.is_line()
            && !piece.follows_code
            && previous_piece.as_ref().is_some_and(|previous_piece| {
                previous_piece.is_line
                    && previous_piece.last_line.next() == piece.line
                    && (!active_syntax.is_some_and(|syntax| syntax.requires_same_column)
                        || previous_piece.start == piece.start)
            })
            && comments.last().is_some_and(|comment| {
                comment.code_kind == Some(part_kind)
                    && (!comment.follows_code
                        || doc::continues_after_code(active_syntax, comment.kind, &comment.syntax_opener()))
                    && doc::is_same_run(active_syntax, &comment.syntax_opener(), &syntax_opener)
            });
        previous_piece =
            Some(PreviousPiece { last_line: piece.last_line(), is_line: piece.form.is_line(), start: piece.start });
        if joins_previous && let Some(comment) = comments.last_mut() {
            comment.lines.extend(piece.lines(&source_lines, &syntax_opener, line_strip_len));
            // A line comment extends to the end of its line, so a value can follow only the last line of a run.
            comment.doc_value_position = piece.doc_value_position;
            // Each line of a run is a comment of its own for ESLint and Checkstyle, so the last line decides.
            comment.ends_switch_case = piece.ends_switch_case;
            continue;
        }
        let lines = piece.lines(&source_lines, &syntax_opener, line_strip_len);
        comments.push(Comment {
            kind: classification.kind,
            form: piece.form,
            doc_marker: classification.marker,
            follows_code: piece.follows_code,
            // rustdoc joins the doc comments of an item, and a reader of custom markers does not.
            split: piece
                .split
                .filter(|_| active_syntax.is_some_and(|syntax| syntax.split_rule == doc::SplitRule::Rust)),
            doc_value_position: piece.doc_value_position,
            ends_switch_case: piece.ends_switch_case,
            code_kind: Some(part_kind),
            lines,
        });
    }
    if let Some(syntax) = doc_syntax_by_language.syntax_of_kind(kind) {
        split::mark(syntax.split_rule, &mut comments, &source_lines);
    }
    Some(Extraction { comments, unreasoned_lint_attributes, has_unparsed_syntax })
}

#[cfg(test)]
mod tests;
