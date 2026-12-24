// SPDX-License-Identifier: MIT AND Apache-2.0
//! This module strips the delimiters and the margin from the text of a TypeDoc comment.
//!
//! The manual is silent on the margin.
//! TSDoc names it as the whitespace, the star and the one space that start each line.
//! So this module removes the same three from every line.
//! Therefore it follows `lexBlockComment2` in `src/lib/converter/comments/blockLexer.ts` of TypeDoc 0.28.20 only for
//! the comment opener and the comment closer.
//!
//! The tool does not match TSDoc here.
//! `lexBlockComment2` reads the indent of the first line after the comment opener.
//! It removes from each line as much whitespace as that indent has (`skipIndent`).
//! It removes the star only if the comment has stars (`discoverIndent`).
//! So in a comment without stars, a deeper line retains the rest of its indent, and Markdown reads four spaces as an
//! indented code block.
//! This module follows TSDoc with one rule, so such a line is prose.
//!
//! This file ports code of TypeDoc (Apache License 2.0), and Tersely changed it.

use std::ops::Range;

use crate::parse::extract::{Comment, CommentLineOffset, comment_line_range};
use crate::parse::markdown::Source;

/// This struct is the text of a comment without its delimiters and margins, with a line feed between two lines.
pub(super) struct Body {
    /// A line feed of this text has no place.
    pub(super) source: Source,
    /// The lexer reads this range of the text of `source`.
    /// The range excludes the whitespace at the edges of the comment.
    pub(super) range: Range<usize>,
}

/// Reports whether `ch` is whitespace for the regular expression `\s` of JavaScript, which the lexer uses.
pub(super) fn is_space(ch: char) -> bool {
    matches!(
        ch,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

/// Reports whether only whitespace precedes the byte `at` of `text` on its line.
/// TSDoc says that a block tag is the first element of its line.
pub(super) fn first_on_line(text: &str, at: usize) -> bool {
    let line_start = text[..at].rfind('\n').map_or(0, |feed| feed + 1);
    text[line_start..at].chars().all(is_space)
}

/// Returns the text of `comment` without its delimiters and margins.
///
/// - The comment opener consumes `/*` and one star, and the comment closer consumes `*/`, as `lexBlockComment2` does.
///   So `/*** A. */` has the text `A.`, because its third star is the star of the margin.
/// - Each line loses its leading whitespace, then a star and one space.
pub(super) fn body_of(comment: &Comment) -> Body {
    let last_index = comment.lines.len().saturating_sub(1);
    let bounds: Vec<Range<CommentLineOffset>> = comment
        .lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let text = line.text_with_syntax.as_str();
            let end =
                if index == last_index { text.strip_suffix("*/").map_or(text.len(), str::len) } else { text.len() };
            let start = if index == 0 { comment.syntax_opener().len().min(end) } else { 0 };
            comment_line_range(start..end)
        })
        .collect();
    let mut source = Source::default();
    for (index, (line, range)) in comment.lines.iter().zip(&bounds).enumerate() {
        if index > 0 {
            source.text.push('\n');
            source.places.push(None);
        }
        let body = line.text_in(range);
        let mut at = range.start + (body.len() - body.trim_start_matches(is_space).len());
        if line.text_in(&(at..range.end)).starts_with('*') {
            at += 1;
            if line.text_in(&(at..range.end)).starts_with(' ') {
                at += 1;
            }
        }
        let rest = at..range.end;
        source.places.extend(line.places_in(&rest));
        source.text.push_str(line.text_in(&rest));
    }
    let trimmed = source.text.trim_start_matches(is_space);
    let begin = source.text.len() - trimmed.len();
    let end = begin + trimmed.trim_end_matches(is_space).len();
    Body { source, range: begin..end }
}
