// SPDX-License-Identifier: MIT AND (MIT OR Apache-2.0)
//! This module finds the comments of a Rust source.
//! It also finds which doc comments are the attributes of one item.
//! It reads the tokens of `rustc_lexer` 1.99.1.
//!
//! The lexer produces each comment as a token, a plain comment and a doc comment alike.
//! The text of an unclosed block comment extends to the end of the file (`block_comment`, `terminated: false`).
//! The parser of rustc reads a doc comment as an attribute.
//! A plain comment is not a token of the parser.
//! So two doc comments with only comments, blanks and attributes between them are the attributes of one item.
//! Any other token ends the list of attributes.
//! `parse_outer_attributes` in `compiler/rustc_parse/src/parser/attr.rs` of rustc 1.99.1 implements that rule.
//! rustdoc reads the attributes of one list as one text.
//! The reader does not read them as one text.
//! Each run of doc comments that nothing splits is a block of its own.
//! The scan only finds where a plain comment, a blank line or an attribute splits two doc comments of one style.
//! `Comment::split` records that place.
//! The inner doc comments right after the `{` of a body are a separate list, because the `{` ends the preceding list.

use ra_ap_rustc_lexer::{DocStyle, FrontmatterAllowed, TokenKind, strip_shebang, tokenize};

use super::{CommentForm, Cut, DocValuePosition, Piece, Split};
use crate::parse::ir::map::Place;
use crate::parse::language::{BlockCommentKind, LineCommentKind};
use crate::text::position::{ByteInLine, LineNumber};

/// This struct pairs the extracted Rust comment pieces with the places of unreasoned `allow` and `expect` attributes.
pub(super) struct RustExtraction<'a> {
    pub(super) pieces: Vec<Piece<'a>>,
    pub(super) unreasoned_lint_attributes: Vec<Place>,
}

/// This struct is a token of the lexer with its bytes in the source.
struct Token {
    kind: TokenKind,
    start: usize,
    end: usize,
}

/// This struct reads the tokens in order, and tracks the doc comments of the open list of attributes.
struct Scan<'a> {
    text: &'a str,
    row_starts: Vec<usize>,
    pieces: Vec<Piece<'a>>,
    /// These are the indexes in `pieces` of the doc comments of the open list of attributes, with their styles.
    pending: Vec<(usize, usize)>,
    /// This is the row where the last token of code ends.
    code_row: Option<usize>,
    /// For each style, this is true when the open list contains a `doc` attribute with a value of that style.
    /// `#[...]` is an outer attribute, and `#![...]` is an inner attribute.
    /// Each value is a part of the text of its style.
    has_doc_value: [bool; 2],
    /// For each style of doc comment (outer, inner), this is true when the open list contains one.
    seen: [bool; 2],
    /// For each style, this is the first thing that appears since the last doc comment of that style.
    /// It is a plain comment, a blank line or an attribute, with its row and its byte offset in the row.
    cut: [Option<(usize, usize, Cut)>; 2],
}

impl Scan<'_> {
    fn row_of(&self, at: usize) -> usize {
        self.row_starts.partition_point(|&start| start <= at).saturating_sub(1)
    }

    /// Records a plain comment, a blank line or an attribute that starts at byte `at`.
    /// Each splits the doc comments around it.
    /// A blank line starts at the start of its row.
    fn split(&mut self, at: usize, cut: Cut) {
        let row = self.row_of(at);
        let column = if cut == Cut::BlankLine { 0 } else { at - self.row_starts[row] };
        for slot in &mut self.cut {
            slot.get_or_insert((row, column, cut));
        }
    }

    /// Adds the comment `token`, which is a doc comment of the style `doc_style` when the parser reads it as one.
    fn record_comment(&mut self, token: &Token, form: CommentForm, doc_style: Option<DocStyle>) {
        let row = self.row_of(token.start);
        let mut piece = Piece {
            line: LineNumber::of_index(row),
            start: ByteInLine::new(token.start - self.row_starts[row]),
            text: self.text[token.start..token.end].trim_end_matches(['\r', '\n']),
            form,
            follows_code: self.code_row == Some(row),
            split: None,
            doc_value_position: DocValuePosition::None,
            is_doc_by_position: false,
            ends_switch_case: false,
        };
        if let Some(style) = doc_style {
            let style = usize::from(style == DocStyle::Inner);
            // The first doc comment of its style in the list has nothing before it to split from.
            // The reader reads no doc comment after a `doc` value of its style.
            // So a split before such a comment affects no text.
            if std::mem::replace(&mut self.seen[style], true) && !self.has_doc_value[style] {
                piece.split = self.cut[style].map(|(row, column, cut)| Split {
                    line: LineNumber::of_index(row),
                    offset: ByteInLine::new(column),
                    cut,
                });
            }
            self.cut[style] = None;
            if self.has_doc_value[style] {
                piece.doc_value_position = DocValuePosition::Earlier;
            }
            self.pending.push((self.pieces.len(), style));
        }
        self.pieces.push(piece);
    }

    /// Records a `doc` attribute with a value of `style`.
    /// The attribute follows the last doc comment of that style.
    /// Only the first value of the list can have, right before it, a doc comment that no value precedes.
    fn record_doc_value(&mut self, style: usize) {
        if !std::mem::replace(&mut self.has_doc_value[style], true)
            && let Some(&(index, _)) = self.pending.iter().rev().find(|&&(_, pending_style)| pending_style == style)
        {
            self.pieces[index].doc_value_position = DocValuePosition::Next;
        }
    }

    /// Reads a token of code that is not part of an attribute, which ends the list of attributes before it.
    fn code(&mut self, token: &Token) {
        self.pending.clear();
        self.has_doc_value = [false; 2];
        self.seen = [false; 2];
        self.cut = [None; 2];
        self.code_row = Some(self.row_of(token.end.saturating_sub(1)));
    }
}

/// Scans `text` once to extract comment pieces and the places of `allow` and `expect` attributes that omit `reason`.
/// A doc comment has a `split` when something appears between it and the doc comment of its style before it.
/// That is a plain comment, a blank line or an attribute of the same list of attributes.
/// A doc comment after a `doc` value of its style has no `split`.
///
/// `parse_outer_attributes` reads a doc comment of either style into one list with every `#[...]` and `#![...]`.
/// The list appears before an item, so the first token after it starts the item.
/// The value of a `doc` attribute is a part of the text of the doc comments of its list that have its style.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the enum belongs to the pinned ra_ap_rustc_lexer, so a new variant arrives only with a deliberate update"
)]
pub(super) fn scan(text: &str) -> RustExtraction<'_> {
    // `rustc_parse::lexer` strips a shebang from a source file, and then allows a frontmatter (`StripTokens`).
    let begin = strip_shebang(text).unwrap_or(0);
    let mut tokens = Vec::new();
    let mut at = begin;
    for token in tokenize(&text[begin..], FrontmatterAllowed::Yes) {
        let end = at + usize::try_from(token.len).unwrap_or(usize::MAX);
        tokens.push(Token { kind: token.kind, start: at, end });
        at = end;
    }
    let row_starts = std::iter::once(0).chain(text.match_indices('\n').map(|(at, _)| at + 1)).collect();
    let mut scan = Scan {
        text,
        row_starts,
        pieces: Vec::new(),
        pending: Vec::new(),
        code_row: None,
        has_doc_value: [false; 2],
        seen: [false; 2],
        cut: [None; 2],
    };
    let mut unreasoned_lint_attributes = Vec::new();
    // This is the index of the token that closes the attribute that the loop is in.
    // Comments in that attribute are plain comments.
    let mut attribute_closer_index: Option<usize> = None;
    let mut index = 0;
    while index < tokens.len() {
        let token = &tokens[index];
        let is_in_attribute = attribute_closer_index.is_some_and(|closer_index| index <= closer_index);
        index += 1;
        match token.kind {
            TokenKind::Whitespace => {
                // A blank line is a second line feed, and its row is the row after the first.
                let blank = text[token.start..token.end]
                    .find('\n')
                    .filter(|at| text[token.start + at + 1..token.end].contains('\n'));
                if let Some(at) = blank.filter(|_| !is_in_attribute) {
                    scan.split(token.start + at + 1, Cut::BlankLine);
                }
            }
            TokenKind::LineComment { doc_style } | TokenKind::BlockComment { doc_style, .. } => {
                if doc_style.is_none() && !is_in_attribute {
                    scan.split(token.start, Cut::Plain);
                }
                let form = if matches!(token.kind, TokenKind::BlockComment { .. }) {
                    CommentForm::Block(BlockCommentKind::C)
                } else {
                    CommentForm::Line(LineCommentKind::SlashSlash)
                };
                scan.record_comment(token, form, doc_style.filter(|_| !is_in_attribute));
            }
            _ if is_in_attribute => scan.code_row = Some(scan.row_of(token.end.saturating_sub(1))),
            TokenKind::Pound => {
                // An attribute is `#` or `#!`, and a bracket that closes with its own `]`.
                let mut opener_index = skip_trivia(&tokens, index);
                let is_inner_attribute = tokens.get(opener_index).is_some_and(|next| next.kind == TokenKind::Bang);
                if is_inner_attribute {
                    opener_index = skip_trivia(&tokens, opener_index + 1);
                }
                if tokens.get(opener_index).is_none_or(|next| next.kind != TokenKind::OpenBracket) {
                    scan.code(token);
                    continue;
                }
                scan.split(token.start, Cut::Attribute);
                scan.code_row = Some(scan.row_of(token.end.saturating_sub(1)));
                let closer_index = matching_closer_index(tokens.iter(), opener_index).unwrap_or(tokens.len());
                let non_trivia: Vec<&Token> =
                    tokens[opener_index + 1..closer_index].iter().filter(|t| !is_trivia(t)).collect();
                let mut attribute_items = Vec::new();
                collect_attribute_items(text, &non_trivia, &mut attribute_items);
                if has_doc_value_attribute(text, &attribute_items) {
                    scan.record_doc_value(usize::from(is_inner_attribute));
                }
                if has_unreasoned_lint_attribute(text, &attribute_items) {
                    let row = scan.row_of(token.start);
                    unreasoned_lint_attributes.push(Place::new(
                        LineNumber::of_index(row),
                        ByteInLine::new(token.start - scan.row_starts[row]),
                    ));
                }
                // The comments inside the brackets are comments of the file, and the tokens are the attribute.
                attribute_closer_index = Some(closer_index);
            }
            _ => scan.code(token),
        }
    }
    RustExtraction { pieces: scan.pieces, unreasoned_lint_attributes }
}

/// Splits `tokens` at depth-0 commas, returning each non-empty slice.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the enum belongs to the pinned ra_ap_rustc_lexer, so a new variant arrives only with a deliberate update"
)]
fn split_top_level_commas<'a>(tokens: &'a [&'a Token]) -> Vec<&'a [&'a Token]> {
    let mut parts = Vec::new();
    let mut part_start_index = 0usize;
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate() {
        match token.kind {
            TokenKind::OpenBrace | TokenKind::OpenParen | TokenKind::OpenBracket => depth += 1,
            TokenKind::CloseBrace | TokenKind::CloseParen | TokenKind::CloseBracket => {
                depth = depth.saturating_sub(1);
            }
            TokenKind::Comma if depth == 0 => {
                if part_start_index < index {
                    parts.push(&tokens[part_start_index..index]);
                }
                part_start_index = index + 1;
            }
            _ => {}
        }
    }
    if part_start_index < tokens.len() {
        parts.push(&tokens[part_start_index..]);
    }
    parts
}

/// Returns the index of the token in `tokens` that closes the delimiter at `opener_index`.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the enum belongs to the pinned ra_ap_rustc_lexer, so a new variant arrives only with a deliberate update"
)]
fn matching_closer_index<'t>(tokens: impl Iterator<Item = &'t Token>, opener_index: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (index, token) in tokens.enumerate().skip(opener_index) {
        match token.kind {
            TokenKind::OpenBrace | TokenKind::OpenParen | TokenKind::OpenBracket => depth += 1,
            TokenKind::CloseBrace | TokenKind::CloseParen | TokenKind::CloseBracket => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

/// Reports whether `tokens` starts with one of the identifiers `names` and then a token of `next_kind`.
fn starts_with_name(text: &str, tokens: &[&Token], names: &[&str], next_kind: TokenKind) -> bool {
    tokens.first().is_some_and(|token| token.kind == TokenKind::Ident && names.contains(&&text[token.start..token.end]))
        && tokens.get(1).is_some_and(|token| token.kind == next_kind)
}

/// Collects the effective attribute items inside `tokens`, unwrapping any `cfg_attr(cond, ...)` wrappers.
fn collect_attribute_items<'a>(text: &str, tokens: &'a [&'a Token], attribute_items: &mut Vec<&'a [&'a Token]>) {
    if !starts_with_name(text, tokens, &["cfg_attr"], TokenKind::OpenParen) {
        if !tokens.is_empty() {
            attribute_items.push(tokens);
        }
        return;
    }
    let closer_index = matching_closer_index(tokens.iter().copied(), 1).unwrap_or(tokens.len());
    let cfg_attr_arguments = tokens.get(2..closer_index).unwrap_or_default();
    for part in split_top_level_commas(cfg_attr_arguments).into_iter().skip(1) {
        collect_attribute_items(text, part, attribute_items);
    }
}

/// Reports whether any effective attribute item in `attribute_items` is a `doc` attribute with a value.
///
/// `attrs_to_doc_fragments` of rustdoc 1.99.1 (`compiler/rustc_resolve/src/rustdoc.rs`) treats each such attribute as a
/// fragment of the text of the item.
/// Examples of such attributes are `doc = "..."` and `doc = concat!(...)`.
/// `doc(hidden)` and the other forms contain no text.
/// When its condition is true, an attribute `cfg_attr(condition, doc = ...)` is a `doc` attribute with a value.
/// No token indicates whether the condition is true.
/// Therefore the function counts the attribute whether its condition is true or false, so that the rule does not need
/// to test the condition.
fn has_doc_value_attribute(text: &str, attribute_items: &[&[&Token]]) -> bool {
    attribute_items.iter().any(|item| starts_with_name(text, item, &["doc"], TokenKind::Eq))
}

/// Reports whether any effective attribute item in `attribute_items` is an `allow(...)` or `expect(...)` attribute
/// without a top-level `reason = ...` argument.
fn has_unreasoned_lint_attribute(text: &str, attribute_items: &[&[&Token]]) -> bool {
    attribute_items.iter().any(|item| {
        if !starts_with_name(text, item, &["allow", "expect"], TokenKind::OpenParen) {
            return false;
        }
        let closer_index = matching_closer_index(item.iter().copied(), 1).unwrap_or(item.len());
        let arguments = item.get(2..closer_index).unwrap_or_default();
        !split_top_level_commas(arguments)
            .into_iter()
            .any(|argument| starts_with_name(text, argument, &["reason"], TokenKind::Eq))
    })
}

/// Returns the index of the first token from `at` on that is neither a blank nor a plain comment.
fn skip_trivia(tokens: &[Token], mut at: usize) -> usize {
    while tokens.get(at).is_some_and(is_trivia) {
        at += 1;
    }
    at
}

/// Reports whether `token` is a blank or a plain comment, which the parser of rustc never sees.
fn is_trivia(token: &Token) -> bool {
    matches!(
        token.kind,
        TokenKind::Whitespace
            | TokenKind::LineComment { doc_style: None }
            | TokenKind::BlockComment { doc_style: None, .. }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pieces(text: &str) -> Vec<Piece<'_>> {
        scan(text).pieces
    }

    /// Returns the split of each doc comment of `text` as its line and its `Cut`.
    /// The entry of a doc comment without a split is `None`.
    fn splits(text: &str) -> Vec<Option<(usize, Cut)>> {
        splits_at(text).into_iter().map(|found| found.map(|(line, _, cut)| (line, cut))).collect()
    }

    /// Returns the split of each doc comment of `text` as its line, its byte column and its `Cut`.
    fn splits_at(text: &str) -> Vec<Option<(usize, usize, Cut)>> {
        pieces(text)
            .iter()
            .filter(|piece| ["//!", "///", "/*!", "/**"].iter().any(|open| piece.text.starts_with(open)))
            .map(|piece| piece.split.map(|split| (split.line.get(), split.offset.get(), split.cut)))
            .collect()
    }

    #[test]
    fn a_plain_comment_a_blank_line_or_an_attribute_splits_the_doc_comments_of_one_style() {
        let text = "/// a\n// plain\n/// b\n\n/// c\n#[derive(Debug)]\n/// d\npub struct S;\n";
        assert_eq!(splits(text), [None, Some((2, Cut::Plain)), Some((4, Cut::BlankLine)), Some((6, Cut::Attribute)),]);
        // The first of the things between two doc comments determines the line of the split.
        // A comment that follows the things between those doc comments splits nothing more.
        assert_eq!(
            splits("/// a\n\n// plain\n#[x]\n/// b\n/// c\nfn f() {}\n"),
            [None, Some((2, Cut::BlankLine)), None]
        );
        // A blank line that contains blanks is a blank line.
        // A block comment ends on its last row.
        assert_eq!(splits("/** a\n */\n  \n/** b */\nfn f() {}\n"), [None, Some((3, Cut::BlankLine))]);
        // The comment inside an attribute is part of the attribute.
        assert_eq!(splits("/// a\n#[x(\n// in\n)]\n/// b\nfn f() {}\n"), [None, Some((2, Cut::Attribute))]);
    }

    #[test]
    fn a_doc_comment_after_the_value_of_a_doc_attribute_has_no_split() {
        assert_eq!(
            splits("/// a\n\n/// b\n#[doc = \"x\"]\n/// c\n// plain\n/// d\nfn f() {}\n"),
            [None, Some((2, Cut::BlankLine)), None, None]
        );
    }

    #[test]
    fn an_attribute_that_the_file_does_not_close_ends_with_the_file() {
        // An editor sends such a text while the author writes the attribute.
        for text in ["/// a\n#[", "/// a\n#![", "/// a\n#[doc", "/// a\n#[allow(", "/// a\n#[cfg_attr(x, doc ="] {
            assert_eq!(pieces(text).len(), 1, "{text}");
        }
    }

    #[test]
    fn a_split_starts_at_the_column_of_its_first_byte() {
        assert_eq!(
            splits_at("    /// a\n    // plain\n    /// b\n\n    /// c\n  #[x]\n    /// d\n    fn f() {}\n"),
            [None, Some((2, 4, Cut::Plain)), Some((4, 0, Cut::BlankLine)), Some((6, 2, Cut::Attribute))]
        );
        assert_eq!(splits_at("/** a */ /* x */\n/** b */\nfn f() {}\n"), [None, Some((1, 9, Cut::Plain))]);
    }

    #[test]
    fn doc_comments_that_touch_split_nothing_whatever_their_openers() {
        for text in [
            "/// a\n/** b */\nfn f() {}\n",
            "/** a */\n/** b */\nfn f() {}\n",
            "/** a */ /** b */\nfn f() {}\n",
            "/// a\n//! b\nfn f() {}\n",
        ] {
            assert!(splits(text).iter().all(Option::is_none), "{text}");
        }
    }

    #[test]
    fn the_outer_doc_comments_and_the_inner_ones_after_the_brace_of_a_body_are_two_lists() {
        for text in [
            "/// a\nmod m {\n    //! b\n}\n",
            "/// a\nimpl<T: Fn() -> u8> X<{ 3 }> {\n    // plain\n    #![feature(x)]\n    //! b\n}\n",
            "/// a\nfn f() {\n\n    /*! b */\n}\n",
            "/// a\nstruct S {\n    //! b\n    f: u8,\n}\n",
        ] {
            assert!(splits(text).iter().all(Option::is_none), "{text}");
        }
        // The `//!` comments at the top of a file are a list of their own.
        // A plain comment splits them as it splits `///` comments.
        assert_eq!(
            splits("//! a\n// plain\n#![feature(x)]\n//! b\n\n/// c\nfn f() {}\n"),
            [None, Some((2, Cut::Plain)), None]
        );
        // An item that a doc comment follows has its own list.
        assert_eq!(splits("/// a\nfn f() {}\n\n/// b\nfn g() {}\n"), [None, None]);
        assert_eq!(splits("fn f() {\n    /// a\n}\n"), [None]);
    }

    #[test]
    fn a_doc_comment_records_where_the_first_value_of_a_doc_attribute_of_its_style_is() {
        use DocValuePosition::{Earlier, Next, None};
        let positions = |text: &str| pieces(text).iter().map(|piece| piece.doc_value_position).collect::<Vec<_>>();
        assert_eq!(positions("/// a\n#[doc = \"x\"]\n/// b\nfn f() {}\n"), [Next, Earlier]);
        assert_eq!(positions("#[doc = \"x\"]\n/// a\n\n// plain\n/// b\nfn f() {}\n"), [Earlier, None, Earlier]);
        // Only the last doc comment before the value touches it, whatever else is between the two.
        assert_eq!(positions("/// a\n/// b\n#[inline]\n// plain\n#[doc = \"x\"]\nfn f() {}\n"), [None, Next, None]);
        // Only the first value decides the position.
        assert_eq!(positions("/// a\n#[doc = \"x\"]\n#[doc = \"y\"]\nfn f() {}\n"), [Next]);
        assert_eq!(positions("#[doc = \"x\"]\n/// a\n#[doc = \"y\"]\nfn f() {}\n"), [Earlier]);
        // The value of an inner attribute joins the inner doc comments.
        // The value of an outer attribute joins the outer doc comments.
        assert_eq!(
            positions("//! a\n#![doc = \"x\"]\n//! b\n/// c\nfn f() {}\n/// d\nfn g() {}\n"),
            [Next, Earlier, None, None]
        );
        assert_eq!(positions("//! a\n#[doc = \"x\"]\n/// b\nfn f() {}\n"), [None, Earlier]);
        assert_eq!(positions("//! a\n#![cfg_attr(p, doc = \"x\")]\n/// b\nfn f() {}\n"), [Next, None]);
        assert_eq!(positions("/// a\n#[cfg_attr(p, doc = concat!(\"x\", \"y\"))]\nfn f() {}\n"), [Next]);
        assert_eq!(
            positions("/// a\n#[doc(hidden)]\n#[cfg_attr(p, inline, doc(hidden))]\n/// b\nfn f() {}\n"),
            [None, None]
        );
        // The next item has its own list.
        assert_eq!(positions("/// a\n#[doc = \"x\"]\nfn f() {}\n/// b\nfn g() {}\n"), [Next, None]);
    }

    #[test]
    fn a_comment_after_code_is_known_from_the_tokens_and_a_block_comment_that_nothing_closes_runs_to_the_end() {
        let comment_pieces = pieces("let s = \"a\nb\"; /// x\nfn f() {} /* y */\n/* open\nfn g() {}\n");
        assert_eq!(comment_pieces.iter().map(|piece| piece.follows_code).collect::<Vec<_>>(), [true, true, false]);
        assert_eq!(comment_pieces[2].text, "/* open\nfn g() {}");
        // A shebang is not a comment.
        // `#![...]` is not a shebang.
        assert_eq!(pieces("#!/usr/bin/env run\n// c\n").len(), 1);
        assert_eq!(pieces("#![feature(x)] // c\n").len(), 1);
        // The comments inside an attribute are comments of the file.
        // None of them is a doc comment of an item.
        let comment_pieces =
            pieces("#![allow(\n    // inside\n    a::b, /// odd\n    // next\n)]\n/// doc\nfn f() {}\n");
        assert!(comment_pieces.iter().all(|piece| piece.split.is_none()));
        assert_eq!(
            comment_pieces.iter().map(|piece| piece.follows_code).collect::<Vec<_>>(),
            [false, true, false, false]
        );
    }

    #[test]
    fn unreasoned_lint_attributes_are_extracted_from_tokens_only() {
        let places = |text: &str| {
            scan(text)
                .unreasoned_lint_attributes
                .into_iter()
                .map(|place| (place.line.get(), place.offset.get()))
                .collect::<Vec<_>>()
        };
        // String literals and comments are not Rust attributes.
        assert_eq!(places("pub const S: &str = \"#[allow(unused)]\";\n// #[expect(dead_code)]\n"), []);
        assert_eq!(places("    #[allow(dead_code)]\nfn f() {}\n"), [(1, 4)]);
        assert_eq!(places("#![expect(clippy::foo, reason = \"contains ] bracket\")]\n"), []);
        // A lint name containing `reason` does not count as a `reason = ...` argument.
        assert_eq!(places("#[allow(my_reason_lint)]\nfn f() {}\n"), [(1, 0)]);
        // The scan still finds the `reason = ...` argument of a multiline attribute that is longer than six lines.
        let long_expect = "#[expect(\n    a,\n    b,\n    c,\n    d,\n    e,\n    f,\n    reason = \"kept\"\n)]\n";
        assert_eq!(places(long_expect), []);
        // The scan unwraps `cfg_attr` and checks its `allow` and `expect` items at depth 0.
        assert_eq!(places("#[cfg_attr(test, allow(dead_code))]\nfn f() {}\n"), [(1, 0)]);
        assert_eq!(places("#[cfg_attr(test, allow(dead_code, reason = \"helper\"))]\nfn f() {}\n"), []);
        assert_eq!(places("#[cfg_attr(a, cfg_attr(b, expect(unused)))]\nfn f() {}\n"), [(1, 0)]);
    }
}
