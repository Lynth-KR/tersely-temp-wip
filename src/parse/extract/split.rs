// SPDX-License-Identifier: MIT
//! This module finds where a plain comment or a blank line splits doc comments that a doc tool reads as one text.
//!
//! A doc tool can read two doc comments as one text although a plain comment or a blank line separates them.
//! The reader treats each doc comment as a separate block.
//! So extraction assigns `Comment::split` to the doc comment after the split.
//! The language determines which of the two separators the tool permits.
//! Each language has a function for its rule.
//! `rust.rs` finds the splits of Rust, because only its scan reads the attributes.

use crate::text::position::{ByteInLine, LineNumber};

use super::doc::SplitRule;
use super::{Comment, CommentKind, Cut, Split};

/// Assigns `Comment::split` to each doc comment that a plain comment or a blank line splits from the one before it.
/// `rule` specifies how the active doc tool joins consecutive doc comments.
pub(super) fn mark(rule: SplitRule, comments: &mut [Comment], source_lines: &[&str]) {
    match rule {
        // `rust.rs` finds the splits of Rust, and `extract` assigns them.
        SplitRule::None | SplitRule::Rust => {}
        SplitRule::Swift => swift(comments, source_lines),
        SplitRule::Zig => zig(comments, source_lines),
        SplitRule::CSharp => csharp(comments, source_lines),
        SplitRule::Dart => dart(comments, source_lines),
        SplitRule::Lua => lua(comments, source_lines),
    }
}

/// Returns what appears first between the doc comments `before` and `next` of `comments`.
/// No code appears between the two.
/// If nothing appears between them, the result is `None`.
/// If a blank line immediately follows `before`, the result is that blank line.
/// Otherwise, the result is the first plain comment.
fn first_split_between(comments: &[Comment], before: usize, next: usize) -> Option<Split> {
    let before_end_line = comments[before].lines.last()?.number;
    let after = if next > before + 1 { comments[before + 1].lines.first()? } else { comments[next].lines.first()? };
    if after.number > before_end_line.next() {
        Some(Split { line: before_end_line.next(), offset: ByteInLine::ZERO, cut: Cut::BlankLine })
    } else if next > before + 1 {
        Some(Split { line: after.number, offset: after.start, cut: Cut::Plain })
    } else {
        None
    }
}

/// Finds the splits of the doc comments of a Swift file.
///
/// In `toRawComment` of `lib/AST/RawComment.cpp`, the compiler decides where a doc comment starts and ends.
/// The function spans lines 73 to 124.
/// It reads the comments between two tokens in order.
/// A plain comment, `//` or `/* */`, joins no text to the doc comment, and the function skips it (lines 102 to 105).
/// But the plain comment sets `LastEnd`, the last line of the comments so far (line 104).
/// A doc comment sets it too (line 119).
/// If a doc comment (`///` or `/** */`) starts more than one line after `LastEnd`, it clears the group.
/// Lines 115 and 116 contain that test.
/// So a plain comment between two doc comments preserves the group, and a blank line before a doc comment clears it.
/// A blank line before a plain comment does not clear the group.
/// A doc comment right after another one, such as a `///` run and a `/** */`, is a block of its own.
/// It is not a split.
///
/// A comment after code on its line starts a new run of comments, and it joins no group before it.
/// A doc comment after code starts a group, because the compiler attaches it to the item after it.
/// A line of code between two comments splits the run.
/// No comment appears between two consecutive comments, so each line there that is not blank is code.
fn swift(comments: &mut [Comment], source_lines: &[&str]) {
    let is_blank_line = |line_index: usize| source_lines.get(line_index).is_none_or(|text| text.trim().is_empty());
    let mut open_doc_index: Option<usize> = None;
    let mut last_comment_end: Option<LineNumber> = None;
    for index in 0..comments.len() {
        let (Some(first_line), Some(last_line)) = (comments[index].lines.first(), comments[index].lines.last()) else {
            continue;
        };
        let (first_number, last_number) = (first_line.number, last_line.number);
        let joins_previous = !comments[index].follows_code
            && last_comment_end.is_some_and(|end| (end.index() + 1..first_number.index()).all(is_blank_line))
            && !has_code_between(&comments[index - 1], &comments[index], source_lines);
        if !joins_previous {
            open_doc_index = None;
        }
        if comments[index].kind == CommentKind::Doc {
            if open_doc_index.is_some() && last_comment_end.is_some_and(|end| first_number > end.next()) {
                open_doc_index = None;
            }
            if let Some(before) = open_doc_index {
                comments[index].split = first_split_between(comments, before, index);
            }
            open_doc_index = Some(index);
        }
        last_comment_end = Some(last_number);
    }
}

/// Reports whether code appears after `before` and before `next` on the last line of `before`, in a Swift or C# file.
fn has_code_between(before: &Comment, next: &Comment, source_lines: &[&str]) -> bool {
    let Some(last) = before.lines.last() else {
        return false;
    };
    let Some(line_text) = source_lines.get(last.number.index()) else {
        return false;
    };
    let end_offset = last.end().get();
    let next_offset =
        next.lines.first().filter(|line| line.number == last.number).map_or(line_text.len(), |line| line.start.get());
    line_text.get(end_offset..next_offset.max(end_offset)).is_some_and(|between| !between.trim().is_empty())
}

/// Finds the splits of the doc comments of a Zig file.
///
/// A run of `///` tokens with no other token between them is one text, and so is a run of `//!` tokens.
/// Blank lines and plain comments preserve the run because neither counts as a token.
/// A token of code ends the run.
/// Extraction joins lines that belong to the same run and have nothing between them.
/// So two doc comments of a run have a blank line or a plain comment between them.
///
/// The reference says that `//!` documents the container and `///` the item below it.
/// But `render_docs` of Autodoc in Zig 0.17.1 passes a `//!` run and the `///` run after it to the parser as one text.
/// `render_docs` stops only at a token that is not a doc comment.
/// The reader follows the reference, so a change of doc marker starts a new run.
/// This change is not a split.
///
/// The reader reads files that the compiler accepts.
/// In Zig 0.17.1, `std.zig.Tokenizer` starts an invalid token at a vertical tab, no-break space or byte order mark
/// between two tokens in the file.
/// Extraction does not follow the tokenizer in such a file.
fn zig(comments: &mut [Comment], source_lines: &[&str]) {
    let mut open_doc_index: Option<usize> = None;
    for index in 0..comments.len() {
        if index > 0 && has_token_between(&comments[index - 1], &comments[index], source_lines) {
            open_doc_index = None;
        }
        if comments[index].kind != CommentKind::Doc {
            continue;
        }
        if let Some(before) = open_doc_index.filter(|&before| comments[before].doc_marker == comments[index].doc_marker)
        {
            comments[index].split = first_split_between(comments, before, index);
        }
        open_doc_index = Some(index);
    }
}

/// Reports whether a token of code appears between the comments `before` and `next`.
/// The tokenizers of Zig and of Dart skip a space, a tab, a carriage return and a line feed between tokens.
fn has_token_between(before: &Comment, next: &Comment, source_lines: &[&str]) -> bool {
    let (Some(last), Some(first)) = (before.lines.last(), next.lines.first()) else {
        return false;
    };
    let is_blank = |text: &str| text.bytes().all(|byte| matches!(byte, b' ' | b'\t' | b'\r'));
    let line_text = |line_index: usize| source_lines.get(line_index).copied().unwrap_or_default();
    let end_offset = last.end().get();
    if last.number == first.number {
        return !is_blank(line_text(last.number.index()).get(end_offset..first.start.get()).unwrap_or_default());
    }
    !is_blank(line_text(last.number.index()).get(end_offset..).unwrap_or_default())
        || (last.number.index() + 1..first.number.index()).any(|line_index| !is_blank(line_text(line_index)))
        || !is_blank(line_text(first.number.index()).get(..first.start.get()).unwrap_or_default())
}

/// Finds the splits of the doc comments of a Dart file.
///
/// The spec of dartdoc joins the `///` lines that blank lines and plain comments separate (section 2.1).
/// `findDartDoc` in `parser_impl.dart` of `_fe_analyzer_shared` 111.0.0 reads the comments before a token of code.
/// A `/**` comment among them restarts the doc comment, as does the first `///` comment after it.
/// `_CharacterSequenceFromSingleLineComment` in `doc_comment_builder.dart` of analyzer 14.7.0 then reads each `///`
/// comment after that start and skips the plain comments.
/// So two `///` comments with no token of code and no `/**` between them are one text, and the reader reads each alone.
fn dart(comments: &mut [Comment], source_lines: &[&str]) {
    let mut open_doc_index: Option<usize> = None;
    for index in 0..comments.len() {
        if index > 0 && has_token_between(&comments[index - 1], &comments[index], source_lines) {
            open_doc_index = None;
        }
        if comments[index].kind != CommentKind::Doc {
            continue;
        }
        if comments[index].form.is_c_block() {
            open_doc_index = None;
            continue;
        }
        if let Some(before) = open_doc_index {
            comments[index].split = first_split_between(comments, before, index);
        }
        open_doc_index = Some(index);
    }
}

/// Finds the splits of the doc comments of a Lua file.
///
/// `bindDocs` in `script/parser/luadoc.lua` of `LuaLS` 3.19.4 reads every comment as a doc.
/// A plain comment without an annotation head is a description (`buildLuaDoc`).
/// `bindDocs` joins the docs of consecutive lines into one group.
/// A blank line or a line of code ends the group (`isNextLine`).
/// A doc after code on its line ends the group too (`isTailComment`).
/// So two doc comments with only plain comments on the lines between them form one group.
/// `buildLuaDoc` reads the annotation of a long comment, such as `--[[@as string]]`, as it reads a `---@as` line.
/// So such a comment is a doc comment of the group and splits nothing.
/// The reader reads each doc comment separately.
fn lua(comments: &mut [Comment], source_lines: &[&str]) {
    let mut open_doc_index: Option<usize> = None;
    for index in 0..comments.len() {
        let follows_immediately = index > 0
            && comments[index - 1].lines.last().zip(comments[index].lines.first()).is_some_and(|(last, first)| {
                first.number == last.number.next()
                    && !has_token_between(&comments[index - 1], &comments[index], source_lines)
            });
        if !follows_immediately || comments[index].follows_code {
            open_doc_index = None;
        }
        if comments[index].kind != CommentKind::Doc {
            continue;
        }
        if let Some(before) = open_doc_index
            && before + 1 < index
        {
            comments[index].split = first_split_between(comments, before, index);
        }
        open_doc_index = (!comments[index].follows_code).then_some(index);
    }
}

/// Finds the splits of the doc comments of a C# file.
///
/// Roslyn assigns to a declaration the doc comments among its leading trivia, from the last one back, in
/// `GetDocumentationCommentTriviaFromSyntaxNode` of `SourceDocumentationCommentUtils.cs` (Visual Studio 2022 17.8).
/// A blank line is `EndOfLineTrivia`, and the function permits a blank line to appear between doc comments ("These can
/// legally appear between doc comments").
/// `GetDocumentationCommentXml` of `DocumentationCommentCompiler.cs` writes the doc comments of the declaration one
/// after the other into one `member` element.
/// Any other trivia, such as a plain comment, ends the walk: the doc comments before it are not documentation.
/// The compiler warns CS1587 for them.
/// So a plain comment between two doc comments joins nothing, and only a blank line between them joins them.
/// Doc comments that touch, such as a `///` run and a `/** */`, are two blocks and are not a split.
///
/// A doc comment after code on its line is trailing trivia of that code, so it joins nothing.
fn csharp(comments: &mut [Comment], source_lines: &[&str]) {
    let is_blank_line = |line_index: usize| source_lines.get(line_index).is_none_or(|text| text.trim().is_empty());
    for index in 1..comments.len() {
        let (before, next) = (&comments[index - 1], &comments[index]);
        if before.kind != CommentKind::Doc || next.kind != CommentKind::Doc || before.follows_code || next.follows_code
        {
            continue;
        }
        let (Some(before_last), Some(next_first)) = (before.lines.last(), next.lines.first()) else {
            continue;
        };
        let (before_end_line, next_start_line) = (before_last.number, next_first.number);
        if next_start_line > before_end_line.next()
            && (before_end_line.index() + 1..next_start_line.index()).all(is_blank_line)
            && !has_code_between(before, next, source_lines)
        {
            comments[index].split =
                Some(Split { line: before_end_line.next(), offset: ByteInLine::ZERO, cut: Cut::BlankLine });
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::parse::comments_of;
    use crate::parse::extract::CommentKind;

    /// Returns the first line of each doc comment of the Lua source `source`, with the line of its split.
    fn lua_splits(source: &str) -> Vec<(usize, Option<usize>)> {
        let comments = comments_of("a.lua", source).unwrap_or_default();
        comments
            .iter()
            .filter(|comment| comment.kind == CommentKind::Doc)
            .filter_map(|comment| {
                Some((comment.lines.first()?.number.get(), comment.split.map(|split| split.line.get())))
            })
            .collect()
    }

    #[test]
    fn a_plain_comment_between_two_runs_of_lua_doc_lines_is_a_split() {
        assert_eq!(lua_splits("--- A.\n-- plain\n--- B.\nlocal b\n"), [(1, None), (3, Some(2))]);
        assert_eq!(lua_splits("--- A.\n-- one\n--[[ two ]]\n--- B.\nlocal b\n"), [(1, None), (4, Some(2))]);
        // A line of dashes alone is a plain comment, so it splits the run around it.
        assert_eq!(lua_splits("--- A.\n--------\n--- B.\nlocal b\n"), [(1, None), (3, Some(2))]);
        // A `----` line with text is a doc line.
        // `---` alone is an empty doc line.
        assert_eq!(lua_splits("--- A.\n---\n---- item\nlocal b\n"), [(1, None)]);
    }

    #[test]
    fn a_long_comment_with_an_annotation_is_no_split_and_a_plain_comment_next_to_it_is() {
        assert_eq!(lua_splits("--- A.\n--[[@as string]]\n--- B.\nlocal b\n"), [(1, None), (2, None), (3, None)]);
        assert_eq!(
            lua_splits("--- A.\n-- plain\n--[[@as string]]\n--- B.\nlocal b\n"),
            [(1, None), (3, Some(2)), (4, None)]
        );
        assert_eq!(
            lua_splits("--- A.\n--[[@as string]]\n-- plain\n--- B.\nlocal b\n"),
            [(1, None), (2, None), (4, Some(3))]
        );
    }

    #[test]
    fn a_blank_line_code_or_a_doc_after_code_between_two_runs_of_lua_doc_lines_is_no_split() {
        assert_eq!(lua_splits("--- A.\n\n--- B.\nlocal b\n"), [(1, None), (3, None)]);
        assert_eq!(lua_splits("--- A.\n-- plain\n\n--- B.\nlocal b\n"), [(1, None), (4, None)]);
        assert_eq!(lua_splits("--- A.\nlocal a\n--- B.\nlocal b\n"), [(1, None), (3, None)]);
        assert_eq!(lua_splits("--- A.\nlocal a -- c\n--- B.\nlocal b\n"), [(1, None), (3, None)]);
        assert_eq!(lua_splits("local a ---@type T\n-- plain\n--- B.\nlocal b\n"), [(1, None), (3, None)]);
        // A banner of dashes frames plain comments and no doc comment.
        assert_eq!(lua_splits("--------\n-- Helpers\n--------\nlocal a\n"), []);
    }

    #[test]
    fn a_long_comment_of_lua_is_a_doc_comment_when_an_annotation_opens_it() {
        let kinds = |source: &str| -> Vec<CommentKind> {
            comments_of("a.lua", source).unwrap_or_default().into_iter().map(|comment| comment.kind).collect()
        };
        assert_eq!(kinds("local a = f() --[[@as string]]\n"), [CommentKind::Doc]);
        assert_eq!(kinds("local a = f() --[==[ \n @as string[] ]==]\n"), [CommentKind::Doc]);
        assert_eq!(kinds("--[[ text @as ]]\n"), [CommentKind::Plain]);
        assert_eq!(kinds("---[[@as string]]\n"), [CommentKind::Doc]);
    }

    /// Returns the first line of each doc comment of the Dart source `source`, with the line of its split.
    fn dart_splits(source: &str) -> Vec<(usize, Option<usize>)> {
        let comments = comments_of("a.dart", source).unwrap_or_default();
        comments
            .iter()
            .filter(|comment| comment.kind == CommentKind::Doc)
            .filter_map(|comment| {
                Some((comment.lines.first()?.number.get(), comment.split.map(|split| split.line.get())))
            })
            .collect()
    }

    #[test]
    fn a_blank_line_or_a_plain_comment_between_two_dart_doc_comments_is_a_split() {
        assert_eq!(dart_splits("/// A.\n\n/// B.\nint b;\n"), [(1, None), (3, Some(2))]);
        assert_eq!(dart_splits("/// A.\n// plain\n/// B.\nint b;\n"), [(1, None), (3, Some(2))]);
        assert_eq!(dart_splits("/// A.\n/* plain */\n\n/// B.\nint b;\n"), [(1, None), (4, Some(2))]);
        // A `////` comment starts with `///`, so it is a doc comment of the run.
        assert_eq!(dart_splits("/// A.\n//// B.\nint b;\n"), [(1, None)]);
        assert_eq!(dart_splits("/// A.\n\n//// B.\nint b;\n"), [(1, None), (3, Some(2))]);
    }

    #[test]
    fn code_or_a_block_doc_comment_between_two_dart_doc_comments_is_no_split() {
        assert_eq!(dart_splits("/// A.\nint a;\n\n/// B.\nint b;\n"), [(1, None), (4, None)]);
        assert_eq!(dart_splits("/// A.\n\n/** B. */\n\n/// C.\nint c;\n"), [(1, None), (3, None), (5, None)]);
        assert_eq!(dart_splits("/** A. */\n/// B.\nint b;\n"), [(1, None), (2, None)]);
        // A `///` comment after code attaches the `///` lines under it.
        assert_eq!(dart_splits("int a; /// A.\n/// B.\nint b;\n"), [(1, None)]);
        assert_eq!(dart_splits("/**/\nint a;\n"), [(1, None)]);
    }
}
