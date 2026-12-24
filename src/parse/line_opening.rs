// SPDX-License-Identifier: MIT
//! This module reads what can open a line:
//!
//! - A directive of Tersely or of another tool
//! - A tag of the project
//! - A note of Go
//! - A comment annotation
//!
//! A line that contains a license marker has no prose, so this module finds the marker anywhere in the line.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

/// This pattern matches the head of a directive of Tersely.
/// The head is `tersely-` and its kind, such as `tersely-ignore`.
pub(super) const DIRECTIVE_HEAD: &str = r"tersely-[a-z]+(?:-[a-z]+)*";

/// This matches a Tersely directive head before a rule list, a colon, a blank, a code span or the end of the text.
static DIRECTIVE_START_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(&format!(r"\A{DIRECTIVE_HEAD}(?:\[|:|\s|\z|{CODE})")));

/// Reports whether a directive of Tersely opens `text`.
pub(super) fn opens_with_directive(text: &str) -> bool {
    DIRECTIVE_START_RE.is_match(text)
}

/// Reports whether an HTML comment with a directive of Tersely opens `text`.
pub(super) fn opens_with_html_directive(text: &str) -> bool {
    text.strip_prefix("<!--").is_some_and(|comment| opens_with_directive(comment.trim_start()))
}

/// Reports whether a directive of Tersely opens `text`, as written or in an HTML comment.
pub(super) fn opens_with_plain_or_html_directive(text: &str) -> bool {
    opens_with_directive(text) || opens_with_html_directive(text)
}

/// This matches a marker of the license or the copyright of a file that REUSE reads.
static LICENSE_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"SPDX-License-Identifier:|SPDX-FileCopyrightText:|REUSE-Ignore(Start|End)"));

/// Reports whether `text` contains a marker of the license or the copyright of a file that REUSE reads.
pub(crate) fn is_license(text: &str) -> bool {
    LICENSE_RE.is_match(text)
}

/// A separator between another tool's directive and its reason, such as ESLint's `--` or IWYU's `//`, is not prose.
/// A blank is not prose either.
const DIRECTIVE_MARKS: [char; 6] = [' ', '\t', '#', ':', '-', '/'];

/// The text of a code span reads as this character, which no head of a directive, tag or license marker contains.
pub(super) const CODE: char = '\u{1}';

/// This enum says how a tag of the project treats the text after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TagKind {
    /// The tag and the rest of its line are not prose.
    Line,
    /// The tag opens a paragraph of prose.
    Paragraph,
}

/// This struct stores one label tag, which ends with a colon, and the treatment of that tag.
#[derive(Clone, Debug)]
struct LabelTag {
    label: String,
    kind: TagKind,
}

/// This struct is the match of a tag at the start of a line, with the trimmed text that follows the tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TagMatch<'a> {
    pub(crate) kind: TagKind,
    pub(crate) rest: &'a str,
}

/// These are the tags of the project, from the settings `line-tags` and `paragraph-tags`.
/// The settings `ignore-tags` and `prose-tags` of a doc format also supply its tags (`formats.rs`).
/// A tag is a label that ends with a colon, such as `Safety:`, or the name of a doc tag without its `@` or `\`.
#[derive(Clone, Debug, Default)]
pub(crate) struct Tags {
    kinds: HashMap<String, TagKind>,
    /// These are the tags that end with a colon, in the order of their names, so each run tries them in the same order.
    labels: Vec<LabelTag>,
    /// This is true for the tags of a Go file, where the notes of `go/doc` open a line as well.
    reads_go_notes: bool,
}

impl Tags {
    /// Builds the tags from the names of the line tags and of the paragraph tags.
    /// A line tag overrides a paragraph tag of the same name.
    pub(crate) fn new<S: AsRef<str>>(line_tags: &[S], paragraph_tags: &[S]) -> Self {
        let mut kinds: HashMap<String, TagKind> = HashMap::new();
        for tag in paragraph_tags {
            kinds.insert(tag.as_ref().to_string(), TagKind::Paragraph);
        }
        for tag in line_tags {
            kinds.insert(tag.as_ref().to_string(), TagKind::Line);
        }
        let mut labels: Vec<LabelTag> = kinds
            .iter()
            .filter(|(label, _)| label.ends_with(':'))
            .map(|(label, &kind)| LabelTag { label: label.clone(), kind })
            .collect();
        labels.sort_unstable_by(|left, right| left.label.cmp(&right.label));
        Self { kinds, labels, reads_go_notes: false }
    }

    /// Returns these tags with the notes of `go/doc`, for the plain comments of a Go file.
    pub(crate) fn for_go(&self) -> Self {
        Self { reads_go_notes: true, ..self.clone() }
    }

    /// Reports whether `go/doc` can read a note at the start of the line `line_index` of `comment`.
    /// Only the tags of a Go file read notes.
    /// `readNotes` of go1.27.4 (`go/doc/reader.go`) matches `noteCommentRx` at the start of each `ast.Comment`.
    /// Each `//` line is a separate comment.
    /// A `/* */` comment starts only at its first line.
    pub(crate) fn reads_note_at(&self, comment: &crate::parse::extract::Comment, line_index: usize) -> bool {
        self.reads_go_notes && (line_index == 0 || !comment.form.is_c_block())
    }

    /// Returns the kind of the label that opens `text` after its blanks, and the text after it without its blanks.
    /// A label ends the text or a blank follows it, so `Guide:` does not open `Guide:s`.
    pub(crate) fn label_of<'a>(&self, text: &'a str) -> Option<TagMatch<'a>> {
        let trimmed = text.trim_start();
        self.labels.iter().find_map(|label_tag| {
            let after = trimmed.strip_prefix(label_tag.label.as_str())?;
            (after.is_empty() || after.starts_with([' ', '\t']))
                .then(|| TagMatch { kind: label_tag.kind, rest: after.trim_start() })
        })
    }
}

/// Returns the tags of the comment layer from the labels of `prose` and `ignore`.
/// The reader of the doc format reads the names of doc tags itself.
pub(crate) fn tags_of_labels(prose: &[String], ignore: &[String]) -> Tags {
    let only_labels =
        |list: &[String]| -> Vec<String> { list.iter().filter(|tag| tag.ends_with(':')).cloned().collect() };
    Tags::new(&only_labels(ignore), &only_labels(prose))
}

static DOC_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A\s*[@\\]([A-Za-z][\w-]*)(\[[^\]]*\])?(?:\s|\z)"));

/// In `COMMENT_ANNOTATION_RE`, these keywords open a comment annotation in capitals.
/// In `annotation_candidate`, they match in any letter case when a colon or an owner follows.
const CASE_INSENSITIVE_ANNOTATION_KEYWORDS: &str = "TODO|FIXME";

/// These keywords open a comment annotation only in capitals, because in lowercase they are ordinary words of prose.
const UPPERCASE_ANNOTATION_KEYWORDS: &str = "XXX|HACK|OPTIMIZE|REVIEW|NOTE|BUG";

/// This matches a comment annotation, such as `TODO:` or `FIXME(name):`, which opens a paragraph in each project.
static COMMENT_ANNOTATION_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(&format!(
        r"\A((?:{CASE_INSENSITIVE_ANNOTATION_KEYWORDS}|{UPPERCASE_ANNOTATION_KEYWORDS})(?:\([^)]*\))?:)(?:\s|\z)"
    ))
});

/// This matches any annotation form at the start of trimmed prose.
/// The match includes forms with mixed-case keywords and forms with missing marks.
static ANNOTATION_CANDIDATE_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(&format!(
        r"\A(?P<keyword>(?i:{CASE_INSENSITIVE_ANNOTATION_KEYWORDS})|{UPPERCASE_ANNOTATION_KEYWORDS})\b(?:\((?P<owner>[^)]*)\))?(?P<rest>.*)\z"
    ))
});

/// This struct is a parsed comment annotation candidate at the start of a line of reader prose.
pub(super) struct AnnotationCandidate<'a> {
    pub(super) keyword: &'a str,
    pub(super) has_uppercase_keyword: bool,
    /// This is the keyword and its optional `(owner)` suffix, without any trailing colon.
    pub(super) head: &'a str,
    /// This is the text inside `(...)` when an owner suffix follows the keyword.
    pub(super) owner: Option<&'a str>,
    pub(super) rest: &'a str,
}

/// Parses a comment annotation candidate from `trimmed`, which has no leading whitespace.
/// The result is `None` for ordinary prose that starts with a keyword word, such as `todo list` or `TODO-list`.
pub(super) fn annotation_candidate(trimmed: &str) -> Option<AnnotationCandidate<'_>> {
    let captures = ANNOTATION_CANDIDATE_RE.captures(trimmed)?;
    let keyword = captures.name("keyword")?.as_str();
    let owner = captures.name("owner").map(|matched| matched.as_str());
    let rest_match = captures.name("rest")?;
    let rest = rest_match.as_str();
    let head = &trimmed[..rest_match.start()];
    let has_uppercase_keyword = keyword.bytes().all(|byte| !byte.is_ascii_lowercase());
    if !has_uppercase_keyword {
        // A non-uppercase word such as `todo` opens prose too.
        // So only a colon or an owner after it marks the word as a keyword.
        if !rest.starts_with(':') && owner.is_none() {
            return None;
        }
    } else if !rest.starts_with(':') && !rest.trim().is_empty() && !rest.starts_with(char::is_whitespace) {
        // A mark right after the head, as in `TODO-list`, joins the head to other text.
        return None;
    }
    Some(AnnotationCandidate { keyword, has_uppercase_keyword, head, owner, rest })
}

/// This matches the marker of a note that `go/doc` reads, `MARKER(uid):`.
/// `noteMarker` in `go/doc/reader.go` of go1.27.4 defines that marker.
/// `MARKER` has two uppercase letters or more.
/// `uid` has one character or more.
/// The colon is optional.
/// The page "Go Doc Comments" (Notes) describes the same form.
/// `readNotes` accepts that form in each comment of the file, not only in a doc comment.
/// A plain comment of Go marks its notes in this form.
/// So the marker opens a paragraph as `TODO(uid):` does.
static GO_NOTE_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A[A-Z][A-Z]+\([^)]+\):?"));

/// Returns the kind of the tag that opens `text`, and the text after the tag, without the leading blanks of that text.
/// `reads_go_note` indicates that `go/doc` reads a note at this line, so the marker of a note is a tag too.
fn tag_of<'a>(text: &'a str, tags: &Tags, reads_go_note: bool) -> Option<TagMatch<'a>> {
    if let Some(matched) = tags.label_of(text) {
        return Some(matched);
    }
    let trimmed = text.trim_start();
    if let Some(matched) = COMMENT_ANNOTATION_RE.captures(trimmed).and_then(|captures| captures.get(1)) {
        return Some(TagMatch { kind: TagKind::Paragraph, rest: trimmed[matched.end()..].trim_start() });
    }
    // `noteCommentRx` accepts only blanks before the marker.
    // It requires no blank after the marker.
    let after_indent = text.trim_start_matches([' ', '\t']);
    if reads_go_note && let Some(matched) = GO_NOTE_RE.find(after_indent) {
        let rest = &after_indent[matched.end()..];
        return Some(TagMatch { kind: TagKind::Paragraph, rest: rest.trim_start() });
    }
    let captures = DOC_TAG_RE.captures(text)?;
    let name = captures.get(1)?;
    let end = captures.get(2).unwrap_or(name).end();
    Some(TagMatch { kind: *tags.kinds.get(name.as_str())?, rest: text[end..].trim_start() })
}

/// This enum is what opens the text of a comment line, for the comment layer and for the reader of plain comments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Opening {
    /// A directive of Tersely opens the line, and its text starts at the byte of the field.
    Directive(usize),
    /// The line contains no prose: it contains a license marker, or it contains only directives of other tools.
    NoProse,
    /// A line tag opens the line, and the line contains no prose.
    LineTag,
    /// A paragraph tag or a directive of another tool opens the line, and its prose starts at the byte of the field.
    ProseAfter(usize),
    /// Nothing opens the line.
    /// The line can contain prose, or only blanks and markup that the reader drops.
    Prose,
}

/// This struct pairs the classification of a line opening with the directive byte ranges that become spaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LineOpening {
    pub(crate) kind: Opening,
    pub(crate) blanked_ranges: Vec<Range<usize>>,
}

/// Returns what opens `text`, the text of a comment line, according to the tags of the project in `tags`.
/// `reads_go_note` indicates that `go/doc` reads a note at this line.
/// If `reads_go_note` is true, the marker of a note opens the line as a tag does.
/// The result also lists the byte ranges of the directives of other tools that become blanks.
pub(crate) fn opening(text: &str, tags: &Tags, reads_go_note: bool, tool_ranges: Vec<Range<usize>>) -> LineOpening {
    let content_start = text.len() - text.trim_start().len();
    // The reason of a directive of Tersely can contain a license marker.
    // So the test for such a directive is first.
    if DIRECTIVE_START_RE.is_match(&text[content_start..]) {
        return LineOpening { kind: Opening::Directive(content_start), blanked_ranges: Vec::new() };
    }
    if LICENSE_RE.is_match(text) {
        return LineOpening { kind: Opening::NoProse, blanked_ranges: Vec::new() };
    }
    let mut blanked_ranges = Vec::new();
    let mut prose_offset = content_start;
    for Range { start, end } in tool_ranges {
        if start == content_start {
            prose_offset = end + text[end..].len() - text[end..].trim_start_matches(DIRECTIVE_MARKS).len();
        } else {
            blanked_ranges.push(start..end);
        }
    }
    if prose_offset > content_start {
        // A line that contains only directives of other tools, such as `# type: ignore  # noqa: E501`, has no prose.
        let has_prose = text[prose_offset..].char_indices().any(|(byte_offset, ch)| {
            !DIRECTIVE_MARKS.contains(&ch)
                && !blanked_ranges.iter().any(|range| range.contains(&(prose_offset + byte_offset)))
        });
        let kind = if has_prose { Opening::ProseAfter(prose_offset) } else { Opening::NoProse };
        return LineOpening { kind, blanked_ranges };
    }
    let kind = match tag_of(text, tags, reads_go_note) {
        Some(TagMatch { kind: TagKind::Line, .. }) => Opening::LineTag,
        Some(TagMatch { kind: TagKind::Paragraph, rest }) => Opening::ProseAfter(text.len() - rest.len()),
        None => Opening::Prose,
    };
    LineOpening { kind, blanked_ranges }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_of_two_directives_of_other_tools_has_no_prose() {
        // This is the text of the comment `# type: ignore  # noqa: E501` after its `#`.
        let text = " type: ignore  # noqa: E501";
        let result = opening(text, &Tags::default(), false, vec![1..13, 15..27]);
        let noqa = 15..27;
        assert_eq!(result, LineOpening { kind: Opening::NoProse, blanked_ranges: vec![noqa] });
        let type_ignore = 1..13;
        let result = opening(text, &Tags::default(), false, vec![type_ignore]);
        assert_eq!(result, LineOpening { kind: Opening::ProseAfter(17), blanked_ranges: Vec::new() });
    }

    #[test]
    fn a_label_a_note_of_work_and_a_doc_tag_open_a_line() {
        let tags = Tags::new(&["see", "Guide:"], &["contract", "cause:"]);
        assert_eq!(
            tag_of("  Guide: docs/a.md", &tags, false),
            Some(TagMatch { kind: TagKind::Line, rest: "docs/a.md" })
        );
        assert_eq!(tag_of("  Cause: wrong case", &tags, false), None);
        assert_eq!(
            tag_of("  TODO(bob): fix it", &tags, false),
            Some(TagMatch { kind: TagKind::Paragraph, rest: "fix it" })
        );
        assert_eq!(tag_of("  @see foo", &tags, false), Some(TagMatch { kind: TagKind::Line, rest: "foo" }));
        assert_eq!(tag_of("  \\contract[in] x", &tags, false), Some(TagMatch { kind: TagKind::Paragraph, rest: "x" }));
        assert_eq!(tag_of("  @other x", &tags, false), None);
    }

    #[test]
    fn a_note_of_go_follows_only_spaces_and_tabs() {
        let tags = Tags::new(&["see"], &["contract"]);
        assert_eq!(tag_of(" \tMARK(uid): x", &tags, true), Some(TagMatch { kind: TagKind::Paragraph, rest: "x" }));
        assert_eq!(tag_of("\u{a0}MARK(uid): x", &tags, true), None);
    }

    #[test]
    fn the_labels_are_tried_in_the_order_of_their_names_and_a_line_tag_wins_a_tie() {
        let tags = Tags::new(&["a: b:", "dup:"], &["a:", "dup:"]);
        assert_eq!(tag_of("a: b: x", &tags, false), Some(TagMatch { kind: TagKind::Paragraph, rest: "b: x" }));
        assert_eq!(tag_of("dup: z", &tags, false), Some(TagMatch { kind: TagKind::Line, rest: "z" }));
    }
}
