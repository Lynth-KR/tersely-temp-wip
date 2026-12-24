// SPDX-License-Identifier: MIT
//! One rule chooses the list of a name that a project adds to a doc format.
//! The lists are private, so each reader asks `list_of` and no reader orders the lists in its own way.

use std::collections::BTreeMap;

use crate::parse::line_opening::{Tags, tags_of_labels};

/// This struct contains the names that a project adds to a doc format, under `[doc-comments.<format>]`.
/// Each reader documents what a name is in its format, and what text each list covers.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProjectTags {
    /// The text that each of these names covers is prose.
    #[serde(default, rename = "prose-tags")]
    prose: Vec<String>,
    /// The text that each of these names covers is code.
    #[serde(default, rename = "code-tags")]
    code: Vec<String>,
    /// The text that each of these names covers is not prose.
    #[serde(default, rename = "ignore-tags")]
    ignore: Vec<String>,
}

/// This enum names the list of the project that names a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TagList {
    Prose,
    Code,
    Ignore,
}

/// This enum says how a name of a list matches the name in a doc comment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MatchCase {
    /// The names match with their case.
    Exact,
    /// The name of the list matches in lowercase, and the caller passes the name of the comment in lowercase.
    Lowercase,
}

impl ProjectTags {
    #[must_use]
    pub(crate) const fn new(prose: Vec<String>, code: Vec<String>, ignore: Vec<String>) -> Self {
        Self { prose, code, ignore }
    }

    /// Returns the list that names `name`.
    /// A name in two lists belongs to the first of `prose-tags`, `code-tags` and `ignore-tags`.
    #[must_use]
    pub(crate) fn list_of(&self, name: &str, match_case: MatchCase) -> Option<TagList> {
        let contains_name = |names: &[String]| {
            names.iter().any(|tag| match match_case {
                MatchCase::Exact => tag == name,
                MatchCase::Lowercase => tag.to_lowercase() == name,
            })
        };
        if contains_name(&self.prose) {
            Some(TagList::Prose)
        } else if contains_name(&self.code) {
            Some(TagList::Code)
        } else if contains_name(&self.ignore) {
            Some(TagList::Ignore)
        } else {
            None
        }
    }

    /// Returns the names of `list`, such as for a reader that lists its names of code.
    /// The list of a name is the answer of `list_of`, because a name can be in two lists.
    #[must_use]
    pub(crate) fn names(&self, list: TagList) -> &[String] {
        match list {
            TagList::Prose => &self.prose,
            TagList::Code => &self.code,
            TagList::Ignore => &self.ignore,
        }
    }

    /// Returns the tags of the comment layer from the labels of the lists `prose` and `ignore`, such as `Takes:`.
    /// The reader of the format reads the other names itself.
    #[must_use]
    pub(crate) fn labels(&self) -> Tags {
        tags_of_labels(&self.prose, &self.ignore)
    }
}

/// This struct contains the names that a project adds to each doc format, by the key of the format.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub(crate) struct DocTags(BTreeMap<&'static str, ProjectTags>);

/// A format that the project names nothing for reads no names of its own.
static EMPTY_TAGS: ProjectTags = ProjectTags::new(Vec::new(), Vec::new(), Vec::new());

impl DocTags {
    #[must_use]
    pub(crate) fn project_tags_of(&self, key: &str) -> &ProjectTags {
        self.0.get(key).unwrap_or(&EMPTY_TAGS)
    }

    pub(crate) fn insert(&mut self, key: &'static str, tags: ProjectTags) {
        self.0.insert(key, tags);
    }
}
