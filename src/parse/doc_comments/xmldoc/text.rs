// SPDX-License-Identifier: MIT
//! This module strips the margin of a doc comment and produces the XML text that the compiler reads.
//!
//! The text retains the source place of each byte, so the later steps add no space and move none.
//! In a `/** */` comment, a line that contains only a delimiter produces no text.
//!
//! The rules follow Annex D.2 of the C# standard and the formats of `xmldoc/index` of Learn.
//! Roslyn writes the same text for the documentation file (`FormatComment` in `DocumentationCommentCompiler.cs`).
//! A run of `csc` 4.8 (.NET SDK 8.0.100) with `/doc` on a comment shows the text that it writes.
//! Where the documentation and `csc` 4.8 disagree, the reader follows the documentation.
//! The functions below state each place: the whitespace (`is_whitespace`), the blank after `/**`
//! (`first_line_content_start`) and the comment closer (`closer_start`).

use std::ops::Range;

use crate::parse::extract::{Comment, CommentLineOffset, comment_line_range};
use crate::parse::markdown::Source;

/// Returns the XML text of `comment` with the source place of each byte.
pub(super) fn source_of(comment: &Comment) -> Source {
    let line_texts: Vec<&str> = comment.lines.iter().map(|line| line.text_with_syntax.as_str()).collect();
    let content_ranges =
        if comment.form.is_c_block() { block_content_ranges(&line_texts) } else { line_content_ranges(&line_texts) };
    let mut source = Source::default();
    let mut is_first = true;
    for (line, content_range) in comment.lines.iter().zip(content_ranges) {
        let Some(content_range) = content_range else {
            continue;
        };
        if !is_first {
            source.text.push('\n');
            source.places.push(None);
        }
        is_first = false;
        source.places.extend(line.places_in(&content_range));
        source.text.push_str(line.text_in(&content_range));
    }
    source
}

/// Reports whether `ch` is whitespace of the C# standard (`Whitespace` in section 6.3.4).
/// That is a character of the category Zs, a tab, a vertical tab or a form feed.
/// The standard says this where Annex D.2 speaks of `Whitespace`.
/// `SyntaxFacts.IsWhitespace` in `CharacterInfo.cs` of Roslyn adds `U+FEFF` and `U+001A`.
/// Its own comment says that this is not to the spec, since neither is in Zs.
/// A run of `csc` 4.8 with `/doc` on `///` and each character shows that the formatter removes them after `///`.
/// The reader follows the standard, so both stay in the text.
/// `U+001A` is not a character of XML, and `malformed-doc-comment` reports it.
fn is_whitespace(ch: char) -> bool {
    matches!(
        ch,
        ' ' | '\t' | '\u{b}' | '\u{c}' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
    )
}

/// Returns the byte range of each line in a run of `///` lines that belongs to the XML.
/// Each range starts after the `///` comment marker and one blank.
/// This follows `WriteFormattedSingleLineComment` of `DocumentationCommentCompiler.cs`, as Annex D.2 says.
/// The reader removes the blank only when each line of the run has one.
/// So a bare `///` retains the blank of the other lines.
fn line_content_ranges(line_texts: &[&str]) -> Vec<Option<Range<CommentLineOffset>>> {
    let leading_blank = |line: &str| line.get(3..).and_then(|rest| rest.chars().next()).filter(|&ch| is_whitespace(ch));
    let all_have_blank = line_texts.iter().all(|line| leading_blank(line).is_some());
    line_texts
        .iter()
        .map(|line| {
            let blank_len = if all_have_blank { leading_blank(line).map_or(0, char::len_utf8) } else { 0 };
            Some(comment_line_range((3 + blank_len).min(line.len())..line.len()))
        })
        .collect()
}

/// Returns the byte range of each line in a `/** */` comment that belongs to the XML, or `None` for a delimiter-only
/// line.
/// This follows `WriteFormattedMultiLineComment` of `DocumentationCommentCompiler.cs`, with the closer of Annex D.2.
fn block_content_ranges(line_texts: &[&str]) -> Vec<Option<Range<CommentLineOffset>>> {
    const OPENER_LEN: usize = 3;
    let last_index = line_texts.len() - 1;
    let closer_offset = closer_start(line_texts[last_index], if last_index == 0 { OPENER_LEN } else { 0 });
    let mut ranges: Vec<Option<Range<CommentLineOffset>>> = vec![None; line_texts.len()];
    let has_delimiter_only_last_line = last_index > 0
        && closer_offset.is_some_and(|offset| line_texts[last_index][..offset].chars().all(char::is_whitespace));
    let interior_end = if has_delimiter_only_last_line { last_index } else { line_texts.len() };
    let margin_len = shared_margin_len(&line_texts[..interior_end]);
    for (index, line) in line_texts[..interior_end].iter().enumerate() {
        let end = if index == last_index { closer_offset.unwrap_or(line.len()) } else { line.len() };
        let start =
            if index == 0 { first_line_content_start(line, line_texts.len() > 1) } else { Some(margin_len.min(end)) };
        ranges[index] = start.map(|start| comment_line_range(start.min(end)..end));
    }
    ranges
}

/// Returns the byte offset of the first star of the run of stars that ends in the `/` of the last `*/` of `line_text`.
/// Annex D.2 ends a comment with `ASTERISK+ '/'`, so the whole run belongs to the delimiter.
/// `xmldoc/index` of Learn calls `*/` the delimiter, and `TrimEndOfMultiLineComment` of Roslyn cuts at the first `*/`.
/// So `csc` 4.8 retains a star of `**/` in the text.
/// The reader follows the standard, the spec of the language, knowingly: the run of stars is the delimiter.
/// `floor` excludes the stars of the comment opener from the run.
fn closer_start(line_text: &str, floor: usize) -> Option<usize> {
    let slash_offset = line_text.rfind("*/")? + 1;
    let mut start = slash_offset - 1;
    while start > floor && line_text.as_bytes()[start - 1] == b'*' {
        start -= 1;
    }
    Some(start)
}

/// Returns the byte offset where the first line's XML starts, or `None` when the line contains only the comment opener.
/// `WriteFormattedMultiLineComment` skips a first line that is `/**` and blanks.
/// `xmldoc/index` of Learn says to ignore a whitespace character after `/**`.
/// `WriteFormattedMultiLineComment` removes a space only and retains a tab or `U+00A0` (a run of `csc` 4.8 shows it).
/// The reader follows Learn: if the first character after `/**` is whitespace, the reader removes that character.
fn first_line_content_start(line_text: &str, has_following_lines: bool) -> Option<usize> {
    let rest = &line_text[3..];
    if has_following_lines && rest.chars().all(char::is_whitespace) {
        return None;
    }
    Some(3 + rest.chars().next().filter(|&ch| is_whitespace(ch)).map_or(0, char::len_utf8))
}

/// Returns the length in bytes of the margin that every line from the second one shares, or 0 when they share none.
/// A margin is blanks, one star and blanks, and each line must repeat it.
/// `FindMultiLineCommentPattern` reads it from the second line.
/// `LongestCommonPrefix` shortens it to what each later line repeats.
/// A line that shares no star with it, such as an empty line, removes the margin of the whole comment.
/// A run of `csc` 4.8 shows that.
fn shared_margin_len(line_texts: &[&str]) -> usize {
    let Some(second_line) = line_texts.get(1) else { return 0 };
    let Some(mut margin) = margin_pattern(second_line) else { return 0 };
    for line_text in &line_texts[2..] {
        let shared_char_count = line_text.chars().zip(margin.chars()).take_while(|(left, right)| left == right).count();
        let shared_prefix: String = margin.chars().take(shared_char_count).collect();
        if shared_prefix.chars().all(char::is_whitespace) {
            return 0;
        }
        margin = shared_prefix;
    }
    margin.len()
}

/// Returns the longest prefix of `line` of blanks and at most one star, if it contains a star.
/// This follows `FindMultiLineCommentPattern` of `DocumentationCommentCompiler.cs`.
fn margin_pattern(line: &str) -> Option<String> {
    let mut has_star = false;
    let mut byte_len = 0;
    for ch in line.chars() {
        if is_whitespace(ch) {
            byte_len += ch.len_utf8();
        } else if !has_star && ch == '*' {
            byte_len += 1;
            has_star = true;
        } else {
            break;
        }
    }
    has_star.then(|| line[..byte_len].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::comments_of;
    use crate::parse::extract::CommentKind;

    /// Returns the text that the reader extracts from the first doc comment of the C# source `source`.
    fn extracted_text(source: &str) -> String {
        let comments = comments_of("A.cs", source).unwrap_or_default();
        let comment = comments.iter().find(|comment| comment.kind == CommentKind::Doc);
        comment.map(|comment| source_of(comment).text).unwrap_or_default()
    }

    // The expected texts of the next tests are the lines that `csc` 4.8 (.NET SDK 8.0.100) writes with `/doc` for the
    // same comments.
    // The formatter adds an indent to each line, and the texts omit it.

    #[test]
    fn leading_blank_after_marker_is_removed_when_each_line_has_one() {
        // The second line retains the second of its two blanks.
        assert_eq!(
            extracted_text("    /// <summary>\n    ///  Uniform margin.\n    /// </summary>\n    public void M() {}\n"),
            "<summary>\n Uniform margin.\n</summary>"
        );
        // The reader also removes a tab and the other whitespace of the standard.
        for blank in ['\t', '\u{b}', '\u{c}', '\u{a0}', '\u{2003}', '\u{3000}'] {
            assert_eq!(extracted_text(&format!("///{blank}A\n///{blank}B\nclass A {{}}\n")), "A\nB", "{blank:?}");
        }
        // `csc` 4.8 removes `U+FEFF` and `U+001A` after `///`, and the standard has neither in Zs, so they stay.
        // The zero width space is whitespace for neither `csc` 4.8 nor the standard.
        for ch in ['\u{200b}', '\u{180e}', '\u{feff}', '\u{1a}'] {
            assert_eq!(
                extracted_text(&format!("///{ch}A\n///{ch}B\nclass A {{}}\n")),
                format!("{ch}A\n{ch}B"),
                "{ch:?}"
            );
        }
    }

    #[test]
    fn one_line_without_the_blank_or_a_bare_marker_retains_the_blank_of_the_others() {
        assert_eq!(
            extracted_text("    /// <summary>\n    ///Mixed margin.\n    /// </summary>\n    public void M() {}\n"),
            " <summary>\nMixed margin.\n </summary>"
        );
        // The formatter counts a bare `///` as a line without the blank.
        assert_eq!(extracted_text("/// A\n///\n/// B\nclass A {}\n"), " A\n\n B");
    }

    #[test]
    fn a_block_comment_loses_the_margin_that_each_line_repeats() {
        // The reader removes the comment opener, one blank after it, the shared margin and the closer line.
        assert_eq!(
            extracted_text(
                "/** <summary>\n     *  Uniform block margin.\n     *   Two spaces after the shared margin.\n     *  </summary>\n     */\nclass A {}\n"
            ),
            "<summary>\nUniform block margin.\n Two spaces after the shared margin.\n</summary>"
        );
        assert_eq!(
            extracted_text("/**\n * <summary>\n *  a\n * b\n *c\n * </summary>\n */\nclass A {}\n"),
            " <summary>\n  a\n b\nc\n </summary>"
        );
        // A margin can contain tabs.
        // It contains at most one star, so a second star is text.
        assert_eq!(
            extracted_text("/**\n\t * <summary>\n\t * a\n\t * </summary>\n\t */\nclass A {}\n"),
            "<summary>\na\n</summary>"
        );
        assert_eq!(
            extracted_text("/**\n ** <summary>\n ** a\n ** </summary>\n */\nclass A {}\n"),
            "* <summary>\n* a\n* </summary>"
        );
    }

    #[test]
    fn a_block_comment_retains_each_margin_that_a_line_breaks() {
        // A comment with a second line without a star, with an empty line or without stars retains its margin.
        assert_eq!(
            extracted_text(
                "/**\n      <summary>\n      * Mixed block margin.\n        No star here.\n      </summary>\n    */\nclass A {}\n"
            ),
            "      <summary>\n      * Mixed block margin.\n        No star here.\n      </summary>"
        );
        assert_eq!(
            extracted_text("/**\n * <summary>\n * a\n\n * b\n * </summary>\n */\nclass A {}\n"),
            " * <summary>\n * a\n\n * b\n * </summary>"
        );
        assert_eq!(
            extracted_text("/** <summary>\n  a\n * b\n * </summary>\n */\nclass A {}\n"),
            "<summary>\n  a\n * b\n * </summary>"
        );
        assert_eq!(
            extracted_text("/**\n <summary>\n a\n </summary>\n */\nclass A {}\n"),
            " <summary>\n a\n </summary>"
        );
    }

    #[test]
    fn the_first_line_loses_one_space_after_the_opener_and_the_last_line_its_closer() {
        assert_eq!(
            extracted_text("/**\n * <summary>\n * a\n * b </summary> */\nclass A {}\n"),
            "<summary>\na\nb </summary> "
        );
        assert_eq!(extracted_text("/**<summary>x</summary>\n * y\n */\nclass A {}\n"), "<summary>x</summary>\ny");
        assert_eq!(extracted_text("/**  <summary>x</summary>\n * y\n */\nclass A {}\n"), " <summary>x</summary>\ny");
        // Learn says to ignore the first character after `/**` if it is whitespace, and `csc` 4.8 removes a space only.
        for blank in ['\t', '\u{a0}', '\u{3000}'] {
            assert_eq!(
                extracted_text(&format!("/**{blank}<summary>x</summary>\n * y\n */\nclass A {{}}\n")),
                "<summary>x</summary>\ny"
            );
        }
        assert_eq!(
            extracted_text("/**\u{feff}<summary>x</summary>\n * y\n */\nclass A {}\n"),
            "\u{feff}<summary>x</summary>\ny"
        );
        assert_eq!(extracted_text("/** <summary>x</summary> */\nclass A {}\n"), "<summary>x</summary> ");
        assert_eq!(
            extracted_text("/** <summary>a</summary>\n * <remarks>b</remarks> */\nclass A {}\n"),
            "<summary>a</summary>\n<remarks>b</remarks> "
        );
    }

    #[test]
    fn the_closer_is_the_whole_run_of_stars_before_its_slash() {
        // Annex D.2 spells the closer `ASTERISK+ '/'`, and Learn says that the text extends up to the `*/` delimiter.
        // `csc` 4.8 removes only `*/` and retains a star, as a run on the first three inputs shows.
        // The reader follows the standard.
        assert_eq!(extracted_text("/**<summary>x</summary>**/\nclass A {}\n"), "<summary>x</summary>");
        assert_eq!(extracted_text("/**\n * <summary>a</summary> **/\nclass A {}\n"), "<summary>a</summary> ");
        assert_eq!(extracted_text("/**\n * <summary>a</summary>\n **/\nclass A {}\n"), "<summary>a</summary>");
        // A closer after a star of the margin leaves an empty line, as it does for Roslyn.
        assert_eq!(
            extracted_text("/**\n * <summary>a\n * </summary>\n * */\nclass A {}\n"),
            "<summary>a\n</summary>\n"
        );
    }

    #[test]
    fn a_line_with_only_a_delimiter_produces_no_text() {
        let comments = comments_of("A.cs", "  /**\n   * a\n   */\n").unwrap_or_default();
        let source = source_of(&comments[0]);
        assert_eq!(source.text, "a");
    }

    #[test]
    fn each_byte_of_the_text_retains_its_place() {
        let comments = comments_of("A.cs", "    /// \u{e9}a\n    ///  b\n").unwrap_or_default();
        let source = source_of(&comments[0]);
        assert_eq!(source.text, "\u{e9}a\n b");
        let places: Vec<Option<(usize, usize)>> =
            source.places.iter().map(|place| place.map(|place| (place.line.get(), place.offset.get()))).collect();
        assert_eq!(places, [Some((1, 8)), Some((1, 8)), Some((1, 10)), None, Some((2, 8)), Some((2, 9))]);
    }
}
