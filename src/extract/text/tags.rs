// SPDX-License-Identifier: MIT
//! This module reads the project tags, labels and doc tags that mark text that is not prose or starts a paragraph.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

/// This enum says how a project tag treats the text after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TagKind {
    /// The tag and the rest of its line are not prose.
    Line,
    /// The tag starts a paragraph of prose.
    Paragraph,
}

/// These are the project tags and labels that Tersely reads across all comment formats and Markdown.
#[derive(Clone, Debug, Default)]
pub(crate) struct Tags {
    kinds: HashMap<String, TagKind>,
    /// These are the tags that end with a colon, ordered by name.
    labels: Vec<(String, TagKind)>,
}

impl Tags {
    /// Builds the tags from the names of line tags and paragraph tags, and orders the labels once.
    /// A line tag wins over a paragraph tag of the same name.
    pub(crate) fn new<L, P, S>(line: L, paragraph: P) -> Self
    where
        L: IntoIterator<Item = S>,
        P: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut kinds: HashMap<String, TagKind> = HashMap::new();
        for tag in paragraph {
            kinds.insert(tag.into(), TagKind::Paragraph);
        }
        for tag in line {
            kinds.insert(tag.into(), TagKind::Line);
        }
        let mut labels: Vec<(String, TagKind)> =
            kinds.iter().filter(|(tag, _)| tag.ends_with(':')).map(|(tag, &kind)| (tag.clone(), kind)).collect();
        // The labels keep one order in each run, whatever the order of the `HashMap`.
        labels.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        Self { kinds, labels }
    }

    pub(crate) fn kind_of(&self, name: &str) -> Option<TagKind> {
        self.kinds.get(name).copied()
    }

    /// Reports whether `name` is a line tag or a paragraph tag.
    pub(crate) fn contains(&self, name: &str) -> bool {
        self.kinds.contains_key(name)
    }

    pub(crate) fn is_line(&self, name: &str) -> bool {
        self.kind_of(name) == Some(TagKind::Line)
    }
}

/// This struct describes a doc tag such as `@param` or `\brief` in a row, with the text that it borrows.
pub(crate) struct DocTag<'a> {
    pub(crate) sigil: char,
    pub(crate) name: &'a str,
    pub(crate) end: usize,
}

static TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::extract::compile_regex(r"\A\s*([@\\])([A-Za-z][\w-]*)(\[[^\]]*\])?(?:\s|\z)"));

static ANNOTATION_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::extract::compile_regex(r"\A((?:TODO|FIXME|XXX|HACK|OPTIMIZE|REVIEW|NOTE|BUG)(?:\([^)]*\))?:)(?:\s|\z)")
});

/// Matches a doc tag such as `@param` or `\brief` at the start of `text`.
pub(crate) fn match_tag(text: &str) -> Option<DocTag<'_>> {
    let caps = TAG_RE.captures(text)?;
    let sigil = caps.get(1)?.as_str().chars().next()?;
    let name = caps.get(2)?.as_str();
    let end = caps.get(3).or_else(|| caps.get(2))?.end();
    Some(DocTag { sigil, name, end })
}

/// Returns the kind of project label starting `text` and the text after it.
pub(crate) fn label_of<'a>(text: &'a str, tags: &Tags) -> Option<(TagKind, &'a str)> {
    let stripped = text.trim_start();
    for (label, kind) in &tags.labels {
        if let Some(after) = stripped.strip_prefix(label.as_str())
            && (after.is_empty() || after.starts_with(' ') || after.starts_with('\t'))
        {
            return Some((*kind, after.trim_start()));
        }
    }
    None
}

/// Returns the kind of tag starting `text` and the text after it.
pub(crate) fn tag_of<'a>(text: &'a str, tags: &Tags) -> Option<(TagKind, &'a str)> {
    if let Some(found) = label_of(text, tags) {
        return Some(found);
    }
    let stripped = text.trim_start();
    if let Some(caps) = ANNOTATION_RE.captures(stripped)
        && let Some(found) = caps.get(1)
    {
        return Some((TagKind::Paragraph, stripped[found.end()..].trim_start()));
    }
    let tag = match_tag(text)?;
    Some((tags.kind_of(tag.name)?, text[tag.end..].trim_start()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_and_labels_parse_configured_markers() {
        let tags = Tags::new(["see", "Guide:"], ["contract", "cause:"]);
        assert_eq!(label_of("  Guide: docs/a.md", &tags), Some((TagKind::Line, "docs/a.md")));
        assert_eq!(label_of("  Cause: wrong case", &tags), None);
        assert_eq!(tag_of("  TODO(bob): fix it", &tags), Some((TagKind::Paragraph, "fix it")));
        assert_eq!(tag_of("  @see foo", &tags), Some((TagKind::Line, "foo")));
        assert_eq!(tag_of("  \\contract x", &tags), Some((TagKind::Paragraph, "x")));
        let tag = match_tag("  @param[in] x").map(|tag| (tag.sigil, tag.name, tag.end));
        assert_eq!(tag, Some(('@', "param", 12)));
    }

    #[test]
    fn the_labels_are_tried_in_sorted_order_and_a_line_label_wins_a_tie() {
        let tags = Tags::new(["a: b:", "dup:"], ["a:", "dup:"]);
        assert_eq!(label_of("a: b: x", &tags), Some((TagKind::Paragraph, "b: x")));
        assert_eq!(label_of("a: y", &tags), Some((TagKind::Paragraph, "y")));
        assert_eq!(label_of("dup: z", &tags), Some((TagKind::Line, "z")));
    }
}
