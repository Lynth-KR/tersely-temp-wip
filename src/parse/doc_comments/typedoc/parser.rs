// SPDX-License-Identifier: MIT AND Apache-2.0
//! This module groups the tokens of a TypeDoc comment into its parts, as the parser of TypeDoc 0.28.20 groups them.
//! The parts are the summary and each block tag, and each contains its display parts.
//!
//! Each rule names its function in `src/lib/converter/comments/parser.ts`.
//! These are `parseComment`, `blockTag`, `blockContent`, `inlineTag`, `exampleBlock` and `defaultBlockContent`.
//! The manual describes the tag kinds, and the parser settles the ends of the parts.
//!
//! This file ports code of TypeDoc (Apache License 2.0), and Tersely changed it.

use std::ops::Range;

use super::block_lexer::{Cell, Tok, Token};
use super::text::{first_on_line, is_space};

/// These are the block tags of TypeDoc 0.28.20, from `blockTags` in `src/lib/utils/options/tsdoc-defaults.ts`.
pub(super) const BLOCK_TAGS: &[&str] = &[
    "@defaultValue",
    "@deprecated",
    "@example",
    "@jsx",
    "@param",
    "@privateRemarks",
    "@remarks",
    "@returns",
    "@see",
    "@throws",
    "@typeParam",
    "@author",
    "@callback",
    "@category",
    "@categoryDescription",
    "@default",
    "@document",
    "@extends",
    "@augments",
    "@yields",
    "@group",
    "@groupDescription",
    "@import",
    "@inheritDoc",
    "@license",
    "@module",
    "@mergeModuleWith",
    "@prop",
    "@property",
    "@return",
    "@satisfies",
    "@since",
    "@sortStrategy",
    "@template",
    "@this",
    "@type",
    "@typedef",
    "@summary",
    "@preventInline",
    "@inlineType",
    "@preventExpand",
    "@expandType",
];

/// These are the inline tags of TypeDoc 0.28.20, from `inlineTags` in `tsdoc-defaults.ts`.
pub(super) const INLINE_TAGS: &[&str] =
    &["@link", "@inheritDoc", "@label", "@linkcode", "@linkplain", "@include", "@includeCode"];

/// These are the modifier tags of TypeDoc 0.28.20, from `modifierTags` in `tsdoc-defaults.ts`.
pub(super) const MODIFIER_TAGS: &[&str] = &[
    "@alpha",
    "@beta",
    "@eventProperty",
    "@experimental",
    "@internal",
    "@override",
    "@packageDocumentation",
    "@public",
    "@readonly",
    "@sealed",
    "@virtual",
    "@abstract",
    "@class",
    "@disableGroups",
    "@enum",
    "@event",
    "@expand",
    "@hidden",
    "@hideCategories",
    "@hideconstructor",
    "@hideGroups",
    "@ignore",
    "@inline",
    "@interface",
    "@namespace",
    "@function",
    "@overload",
    "@private",
    "@protected",
    "@reexport",
    "@showCategories",
    "@showGroups",
    "@useDeclaredType",
    "@primaryExport",
];

/// Reports whether `name`, with its `@`, is a tag of the defaults of TypeDoc.
pub(super) fn is_default(name: &str) -> bool {
    BLOCK_TAGS.contains(&name) || INLINE_TAGS.contains(&name) || MODIFIER_TAGS.contains(&name)
}

/// This struct is an inline tag: its `{`, its name, and its content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Inline {
    pub(super) open: usize,
    pub(super) name: String,
    pub(super) name_range: Range<usize>,
    pub(super) body: Vec<Cell>,
    /// This is the byte after the closing brace, or none for a tag that does not close.
    pub(super) close: Option<usize>,
}

/// This enum is a display part of the content of a part, as `CommentDisplayPart` of TypeDoc names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Piece {
    Text(Vec<Cell>),
    Code(Vec<Cell>),
    Inline(Inline),
    /// This variant is a tag of `code-tags` in the text, which stays one word of Masked text there.
    Word(Range<usize>),
}

/// This struct is the summary or a block tag, with its content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Part {
    /// This is the name of the block tag with its `@`, after the aliases of the parser, or empty for the summary.
    pub(super) name: String,
    /// This is the range of the name in the text, or an empty range for the summary.
    pub(super) name_range: Range<usize>,
    pub(super) content: Content,
}

/// This struct pairs a token kind with its retained cells on the title line of a fenced `@example`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TitleToken {
    pub(super) kind: Tok,
    pub(super) cells: Vec<Cell>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct UnclosedInlineTag {
    pub(super) open_offset: usize,
    pub(super) name: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UnclosedTagMode {
    Report,
    Silent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Content {
    /// These are the display parts of the content.
    Pieces(Vec<Piece>),
    /// This is the content of an `@example` with a fence: its title on the tag line and its display parts.
    Fenced { title: Vec<TitleToken>, pieces: Vec<Piece> },
    /// This is the content of an `@example` without a fence: the cells of its caption and of all its tokens.
    Unfenced { caption: Option<Vec<Cell>>, all: Vec<Cell> },
    /// This is the content of `@default` or `@defaultValue` with no code and no inline tag.
    /// TypeDoc converts this content into code.
    Value(Vec<Cell>),
}

pub(super) struct Parser<'a> {
    pub(super) text: &'a str,
    pub(super) tokens: Vec<Token>,
    pub(super) pos: usize,
    /// These are the names of `code-tags` of the project that TypeDoc does not know, with their `@`.
    pub(super) code_tags: Vec<String>,
    /// These are the inline tags with no closing brace that the parser warns about.
    pub(super) unclosed: Vec<UnclosedInlineTag>,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn done(&self) -> bool {
        self.pos >= self.tokens.len()
    }

    fn token_text(&self, token: &Token) -> String {
        token.cells(self.text).into_iter().map(|cell| cell.ch).collect()
    }

    /// Returns the name of the tag `token` with its `@`.
    /// [`jsDocCompatibility`](https://typedoc.org/documents/Options.Comments.html#jsdoccompatibility) says that TypeDoc
    /// rewrites `@inheritdoc` to `@inheritDoc`, the spelling of TSDoc.
    /// `blockContent` in TypeDoc 0.28.20 does so for a block tag only, and `inlineTag` leaves `{@inheritdoc}` an
    /// unknown inline tag, with a warning and no inheritance.
    /// Because the manual covers every `@inheritdoc` while TypeDoc handles only block ones, the reader renames both.
    fn tag_name(&self, token: &Token) -> String {
        let name = self.token_text(token);
        if name == "@inheritdoc" { "@inheritDoc".to_string() } else { name }
    }

    /// Returns the main description and the block tags of the comment, as `parseComment` returns them.
    pub(super) fn parts(&mut self) -> Vec<Part> {
        let mut parts = vec![Part {
            name: String::new(),
            name_range: 0..0,
            content: Content::Pieces(self.content(UnclosedTagMode::Report)),
        }];
        while !self.done() {
            parts.push(self.block_tag());
        }
        parts
    }

    /// Reads the block tag at the position, as `blockTag` does.
    /// `@return` becomes `@returns`, and `tag_name` renames `@inheritdoc` to `@inheritDoc`.
    fn block_tag(&mut self) -> Part {
        let token = self.tokens[self.pos].clone();
        self.pos += 1;
        let name = match self.tag_name(&token).as_str() {
            "@return" => "@returns".to_string(),
            other => other.to_string(),
        };
        let content = match name.as_str() {
            "@example" => self.example(),
            // `jsDocCompatibility.defaultTag` is true by default, so the parser reads these two in
            // `defaultBlockContent`.
            "@default" | "@defaultValue" => self.default_value(),
            _ => Content::Pieces(self.content(UnclosedTagMode::Report)),
        };
        Part { name, name_range: token.range, content }
    }

    /// Reads the content of `@example`, as `exampleBlock` does.
    /// The parser first reads the content with no warnings to find its end.
    /// A content with a code part that starts with three backticks has a fence: the tag line is its title, and the rest
    /// is Markdown.
    /// `jsDocCompatibility.exampleTag` is true by default, so any other content is code, with a caption of one line in
    /// `<caption>` as its title.
    fn example(&mut self) -> Content {
        let start = self.pos;
        let pieces = self.content(UnclosedTagMode::Silent);
        let end = self.pos;
        self.pos = start;
        let is_fenced = pieces.iter().any(|piece| matches!(piece, Piece::Code(cells) if starts_with_fence(cells)));
        if is_fenced {
            let title = self.title(end);
            return Content::Fenced { title, pieces: self.content(UnclosedTagMode::Report) };
        }
        let mut all = Vec::new();
        while self.pos < end {
            all.extend(self.tokens[self.pos].cells(self.text));
            self.pos += 1;
        }
        let first = all.iter().position(|cell| !is_space(cell.ch)).unwrap_or(all.len());
        let last = all.iter().rposition(|cell| !is_space(cell.ch)).map_or(first, |at| at + 1);
        let all = all[first..last].to_vec();
        Content::Unfenced { caption: caption(&all), all }
    }

    /// Returns the tokens of the tag line of an `@example` with a fence, as its title, up to the token `end`.
    /// This method consumes the line feed after the title as well.
    /// Although `block_lexer` emits no line feed in a text token, this split stays for parity with `exampleBlock`.
    fn title(&mut self, end: usize) -> Vec<TitleToken> {
        let mut title = Vec::new();
        while self.pos < end {
            let token = self.tokens[self.pos].clone();
            if token.kind == Tok::NewLine {
                self.pos += 1;
                break;
            }
            if token.kind == Tok::Text
                && let Some(feed) = self.text[token.range.clone()].find('\n')
            {
                let split = token.range.start + feed;
                let head = Token { kind: Tok::Text, range: token.range.start..split, dropped: token.dropped.clone() };
                title.push(TitleToken { kind: Tok::Text, cells: head.cells(self.text) });
                self.tokens[self.pos].range.start = split + 1;
                break;
            }
            title.push(TitleToken { kind: token.kind, cells: token.cells(self.text) });
            self.pos += 1;
        }
        title
    }

    /// Reads the content of `@default` or `@defaultValue`, as `defaultBlockContent` does.
    /// A content with a code part or an inline tag is Markdown, and any other content is code.
    fn default_value(&mut self) -> Content {
        let start = self.pos;
        let pieces = self.content(UnclosedTagMode::Silent);
        let end = self.pos;
        self.pos = start;
        if pieces.iter().any(|piece| matches!(piece, Piece::Code(_) | Piece::Inline(_))) {
            return Content::Pieces(self.content(UnclosedTagMode::Report));
        }
        let mut all = Vec::new();
        while self.pos < end {
            all.extend(self.tokens[self.pos].cells(self.text));
            self.pos += 1;
        }
        Content::Value(all)
    }

    /// Reads the display parts of a content up to the next block tag, as `blockContent` does.
    /// A block tag that is the first element of its line ends the content.
    /// TSDoc says that a block tag is the first element on a line.
    /// See [Tag kinds](https://tsdoc.org/pages/spec/tag_kinds/#block-tags).
    /// `blockContent` in TypeDoc 0.28.20 ends the content at any block tag, also after text on its line.
    /// It ends it at an unknown tag too.
    /// Its branch that treats an unknown tag after text as a modifier never runs.
    /// The flag `atNewLine` starts true, and no code sets it to false.
    /// It produces the summary `Summary with` and the tag `@unknown` for `Summary with @unknown More words.`.
    /// The reader follows TSDoc, so a tag after other text on its line is text.
    /// A modifier tag stays where it appears, as in TypeDoc and in the example of TSDoc (`@public @sealed`).
    /// `unclosed_tag_mode` is `UnclosedTagMode::Silent` for the lookahead pass of `exampleBlock` and
    /// `defaultBlockContent`.
    fn content(&mut self, unclosed_tag_mode: UnclosedTagMode) -> Vec<Piece> {
        let mut pieces: Vec<Piece> = Vec::new();
        while let Some(token) = self.peek().cloned() {
            match token.kind {
                Tok::NewLine => {
                    pieces.push(Piece::Text(vec![Cell { ch: '\n', at: Some(token.range.start) }]));
                }
                Tok::Text | Tok::Close => pieces.push(Piece::Text(token.cells(self.text))),
                Tok::Code => pieces.push(Piece::Code(token.cells(self.text))),
                Tok::Tag => {
                    let name = self.tag_name(&token);
                    if MODIFIER_TAGS.contains(&name.as_str()) {
                    } else if !is_default(&name) && self.code_tags.contains(&name) {
                        pieces.push(Piece::Word(token.range.clone()));
                    } else if first_on_line(self.text, token.range.start) {
                        break;
                    } else {
                        pieces.push(Piece::Text(token.cells(self.text)));
                    }
                }
                // TypeDoc always drops a type annotation, which is redundant in TypeScript.
                Tok::Type => {}
                Tok::Open => {
                    self.inline(&mut pieces, unclosed_tag_mode);
                    continue;
                }
            }
            self.pos += 1;
        }
        trim(pieces)
    }

    /// Reads the inline tag whose `{` is at the position, as `inlineTag` does.
    /// If no tag name follows the `{` after optional whitespace on its line, the `{` is text.
    /// The first closing brace ends the tag, whatever opens before it.
    /// A tag with no closing brace consumes the rest of the comment.
    /// When a tag name follows `{` directly at the end of a comment, the tag name becomes text and produces no warning.
    /// When whitespace separates `{` from a tag name at the end, `{ @link` still opens an unclosed inline tag.
    fn inline(&mut self, pieces: &mut Vec<Piece>, unclosed_tag_mode: UnclosedTagMode) {
        let open = self.tokens[self.pos].clone();
        self.pos += 1;
        let brace = open.cells(self.text);
        let Some(next) = self.peek().cloned().filter(|token| matches!(token.kind, Tok::Text | Tok::Tag)) else {
            pieces.push(Piece::Text(brace));
            return;
        };
        self.pos += 1;
        let name_token = if next.kind == Tok::Text {
            let is_blank = self.token_text(&next).chars().all(is_space);
            match self.peek().cloned() {
                Some(tag) if is_blank && tag.kind == Tok::Tag => {
                    self.pos += 1;
                    tag
                }
                _ => {
                    let mut cells = brace;
                    cells.extend(next.cells(self.text));
                    pieces.push(Piece::Text(cells));
                    return;
                }
            }
        } else if self.done() {
            let mut cells = brace;
            cells.extend(next.cells(self.text));
            pieces.push(Piece::Text(cells));
            return;
        } else {
            next
        };
        let mut body = Vec::new();
        while let Some(token) = self.peek().cloned() {
            if token.kind == Tok::Close {
                break;
            }
            self.pos += 1;
            if token.kind == Tok::NewLine {
                body.push(Cell { ch: '\n', at: Some(token.range.start) });
            } else {
                body.extend(token.cells(self.text));
            }
        }
        let close = if let Some(token) = self.peek().cloned() {
            self.pos += 1;
            Some(token.range.end)
        } else {
            None
        };
        let name = self.tag_name(&name_token);
        if close.is_none() && unclosed_tag_mode == UnclosedTagMode::Report {
            // Report the raw tag name from the source rather than the normalized `name` (`@inheritdoc` vs
            // `@inheritDoc`).
            self.unclosed.push(UnclosedInlineTag { open_offset: open.range.start, name: self.token_text(&name_token) });
        }
        pieces.push(Piece::Inline(Inline { open: open.range.start, name, name_range: name_token.range, body, close }));
    }
}

/// Reports whether the cells of a code part start with three backticks.
fn starts_with_fence(cells: &[Cell]) -> bool {
    cells.len() >= 3 && cells[..3].iter().all(|cell| cell.ch == '`')
}

/// Returns the caption of the trimmed text `all` of an `@example` without a fence.
/// The caption is the text between `<caption>` and `</caption>` at the start of `all`, on one line.
/// Only whitespace and then a line feed or the end can follow it.
/// This is the expression `/^\s*<caption>(.*?)<\/caption>\s*(\n|$)/` of `exampleBlock`.
fn caption(all: &[Cell]) -> Option<Vec<Cell>> {
    let text: String = all.iter().map(|cell| cell.ch).collect();
    let rest = text.strip_prefix("<caption>")?;
    let line_end = rest.find(['\n', '\r', '\u{2028}', '\u{2029}']).unwrap_or(rest.len());
    // The lazy `(.*?)` tries each `</caption>` on the first line in turn, until the rest of the text fits.
    for (close, _) in rest[..line_end].match_indices("</caption>") {
        let after = &rest[close + "</caption>".len()..];
        // `\s*` can consume the line feed and then yield it to `\n`.
        // So whitespace that contains a line feed fits, and so does whitespace up to the end.
        let spaces: String = after.chars().take_while(|&ch| is_space(ch)).collect();
        if spaces.len() == after.len() || spaces.contains('\n') {
            let skip = "<caption>".chars().count();
            return Some(all[skip..skip + rest[..close].chars().count()].to_vec());
        }
    }
    None
}

/// Joins the adjacent text parts and drops the empty ones, as the end of `blockContent` does.
/// It also trims the whitespace at the start of the first part and at the end of the last part.
/// The content of each inline tag loses the whitespace at both of its ends too.
fn trim(pieces: Vec<Piece>) -> Vec<Piece> {
    let mut joined: Vec<Piece> = Vec::new();
    for piece in pieces {
        if let (Piece::Text(cells), Some(Piece::Text(last))) = (&piece, joined.last_mut()) {
            last.extend(cells.iter().copied());
        } else {
            joined.push(piece);
        }
    }
    let count = joined.len();
    let mut res = Vec::with_capacity(count);
    for (index, mut piece) in joined.into_iter().enumerate() {
        let is_inline = matches!(piece, Piece::Inline(_));
        let cells = match &mut piece {
            Piece::Text(cells) | Piece::Code(cells) => Some(cells),
            Piece::Inline(inline) => Some(&mut inline.body),
            Piece::Word(_) => None,
        };
        if let Some(cells) = cells {
            if index == 0 || is_inline {
                let first = cells.iter().position(|cell| !is_space(cell.ch)).unwrap_or(cells.len());
                cells.drain(..first);
            }
            if index + 1 == count || is_inline {
                let last = cells.iter().rposition(|cell| !is_space(cell.ch)).map_or(0, |at| at + 1);
                cells.truncate(last);
            }
        }
        if !matches!(&piece, Piece::Text(cells) if cells.is_empty()) {
            res.push(piece);
        }
    }
    res
}
