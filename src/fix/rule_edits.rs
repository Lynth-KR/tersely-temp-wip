// SPDX-License-Identifier: MIT
//! This module computes the edit of a finding that has a fix.
//! An edit replaces the characters that the finding covers, or it deletes an empty comment.

use crate::outcome::diagnostic::Finding;
use crate::parse::{CommentShape, Parsed};
use crate::rules::empty_comment::is_empty_comment;
use crate::text::position::{ByteOffset, SourceFile, byte_range_of_chars};

use super::Edit;

/// Returns the replacement edit for one `finding`.
/// When `finding` names no replacement, this function returns `None`.
/// When the line or character range of `finding` is outside `lines`, this function also returns `None`.
pub(super) fn replacement_edit(
    lines: &[&str],
    line_starts: &[ByteOffset<SourceFile>],
    finding: &Finding,
) -> Option<Edit> {
    let replacement = finding.replacement.as_ref()?;
    let line_index = finding.line.index();
    let range_in_line = byte_range_of_chars(lines.get(line_index)?, finding.column, finding.length)?;
    let line_start = line_starts[line_index];
    let range = line_start + range_in_line.start.get()..line_start + range_in_line.end.get();
    Some(Edit { range, text: replacement.clone() })
}

/// Returns the deletion edit for the empty comment that `finding` reports.
/// The edit deletes the comment and its lines.
/// A docstring stays, because a function or a class can need it as its only statement.
/// A comment that shares a line with code stays too, because the deletion of its lines deletes that code.
pub(super) fn empty_comment_edit(
    text: &str,
    lines: &[&str],
    line_starts: &[ByteOffset<SourceFile>],
    parsed: &Parsed,
    finding: &Finding,
) -> Option<Edit> {
    let comment = parsed.comments.iter().find(|comment| {
        comment.lines.first().is_some_and(|first| first.number == finding.line)
            && is_empty_comment(comment, lines, &parsed.prose)
            && !comment.form.is_docstring()
    })?;
    comment_deletion_edit(text, lines, line_starts, comment)
}

/// If code shares a line with `comment`, this function returns `None`.
/// Otherwise, it returns the edit that deletes `comment` and its lines.
fn comment_deletion_edit(
    text: &str,
    lines: &[&str],
    line_starts: &[ByteOffset<SourceFile>],
    comment: &CommentShape,
) -> Option<Edit> {
    let has_surrounding_code = comment.lines.iter().any(|line| {
        lines.get(line.number.index()).is_some_and(|source| {
            !source[..line.comment_with_syntax.start.get()].trim().is_empty()
                || !source[line.comment_with_syntax.end.get()..].trim().is_empty()
        })
    });
    if comment.follows_code || has_surrounding_code {
        return None;
    }
    let start = *line_starts.get(comment.lines.first()?.number.index())?;
    let next_line_index = comment.lines.last()?.number.next().index();
    let end = line_starts.get(next_line_index).copied().unwrap_or(ByteOffset::new(text.len()));
    Some(Edit { range: start..end, text: String::new() })
}
