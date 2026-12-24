// SPDX-License-Identifier: MIT
//! This module is the fallback character-by-character comment scanner for formats without a Tree-sitter grammar.

use crate::text::position::{ByteInLine, ByteOffset, LineNumber, SourceFile};

use super::{CommentForm, DocValuePosition, Piece};
use crate::parse::language::{BlockCommentKind, BlockSyntax, LineCommentPlacement, ScannerSyntax};

struct OpenBlockComment {
    kind: BlockCommentKind,
    closer: &'static str,
    start_in_file: ByteOffset<SourceFile>,
    line: LineNumber,
    start_in_line: ByteInLine,
    follows_code: bool,
}

fn plain_piece(line: LineNumber, start: ByteInLine, text: &str, form: CommentForm, follows_code: bool) -> Piece<'_> {
    Piece {
        line,
        start,
        text,
        form,
        follows_code,
        split: None,
        doc_value_position: DocValuePosition::None,
        is_doc_by_position: false,
        ends_switch_case: false,
    }
}

pub(super) fn scan<'a>(text: &'a str, syntax: &ScannerSyntax) -> Vec<Piece<'a>> {
    let mut pieces = Vec::new();
    let mut open_block: Option<OpenBlockComment> = None;
    let mut open_quote: Option<char> = None;
    let mut line_start = ByteOffset::<SourceFile>::ZERO;

    for (line_index, raw_line) in text.split_inclusive('\n').enumerate() {
        let line_number = LineNumber::of_index(line_index);
        let line = raw_line.strip_suffix('\n').unwrap_or(raw_line);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let mut has_code_before = false;
        let mut offset = 0usize;

        while offset < line.len() {
            let rest = &line[offset..];
            if let Some(open_comment) = &open_block {
                if let Some(relative_end) = rest.find(open_comment.closer) {
                    let block_end = offset + relative_end + open_comment.closer.len();
                    let file_end = line_start + block_end;
                    pieces.push(plain_piece(
                        open_comment.line,
                        open_comment.start_in_line,
                        &text[open_comment.start_in_file.get()..file_end.get()],
                        CommentForm::Block(open_comment.kind),
                        open_comment.follows_code,
                    ));
                    open_block = None;
                    offset = block_end;
                    continue;
                }
                break;
            }

            let Some(ch) = rest.chars().next() else {
                break;
            };
            if let Some(quote_char) = open_quote {
                if ch == '\\' {
                    offset += 1;
                    if let Some(escaped) = line[offset..].chars().next() {
                        offset += escaped.len_utf8();
                    }
                    continue;
                }
                if ch == quote_char {
                    open_quote = None;
                }
                offset += ch.len_utf8();
                continue;
            }
            if syntax.quotes.contains(ch) {
                open_quote = Some(ch);
                has_code_before = true;
                offset += ch.len_utf8();
                continue;
            }
            if let Some(block) = opening_block_syntax(syntax, rest) {
                open_block = Some(OpenBlockComment {
                    kind: block.shortest_kind(),
                    closer: block.shortest_closer(),
                    start_in_file: line_start + offset,
                    line: line_number,
                    start_in_line: ByteInLine::new(offset),
                    follows_code: has_code_before,
                });
                offset += block.shortest_opener().len();
                continue;
            }
            if let Some(&line_kind) =
                syntax.delimiters.line_kinds.iter().find(|line_kind| rest.starts_with(line_kind.opener()))
                && matches_placement(syntax.line_placement, ByteInLine::new(offset), has_code_before)
            {
                pieces.push(plain_piece(
                    line_number,
                    ByteInLine::new(offset),
                    rest,
                    CommentForm::Line(line_kind),
                    has_code_before,
                ));
                break;
            }
            has_code_before |= !ch.is_whitespace();
            offset += ch.len_utf8();
        }
        line_start += raw_line.len();
    }
    if let Some(open_comment) = open_block {
        let block_text = text[open_comment.start_in_file.get()..].trim_end_matches(['\r', '\n']);
        pieces.push(plain_piece(
            open_comment.line,
            open_comment.start_in_line,
            block_text,
            CommentForm::Block(open_comment.kind),
            open_comment.follows_code,
        ));
    }
    pieces
}

fn opening_block_syntax(syntax: &ScannerSyntax, rest: &str) -> Option<BlockSyntax> {
    syntax
        .delimiters
        .block_syntaxes
        .iter()
        .copied()
        .filter(|block| block.is_scannable())
        .find(|block| rest.starts_with(block.shortest_opener()))
}

/// Reports whether `placement` accepts a line comment whose opener starts at `opener_start`.
/// `has_code_before` states whether a byte of code that is not a blank appears before the opener on that line.
fn matches_placement(placement: LineCommentPlacement, opener_start: ByteInLine, has_code_before: bool) -> bool {
    match placement {
        LineCommentPlacement::Anywhere => true,
        LineCommentPlacement::FirstColumn => opener_start == ByteInLine::ZERO,
        LineCommentPlacement::AfterIndent => !has_code_before,
    }
}
