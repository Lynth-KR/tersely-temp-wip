// SPDX-License-Identifier: MIT
//! Recognizes the comments that start with the directive of a tool, such as `name: off`.

use std::collections::{BTreeMap, BTreeSet};

use super::extract::{Comment, DOCSTRING};

/// Reports whether `text` starts with one of `prefixes` and a colon, after white space.
fn starts_with_directive(text: &str, prefixes: &[&str]) -> bool {
    let text = text.trim_start();
    prefixes.iter().any(|prefix| text.strip_prefix(prefix).is_some_and(|rest| rest.starts_with(':')))
}

/// Returns the sorted line numbers of comments that start with a directive of one of `prefixes`.
/// A docstring and a comment that holds code hold no directive.
pub(crate) fn directive_lines(comments: &BTreeMap<usize, Comment>, prefixes: &[&str]) -> BTreeSet<usize> {
    comments
        .iter()
        .filter(|(_, comment)| {
            !comment.code && comment.marker != DOCSTRING && starts_with_directive(&comment.text, prefixes)
        })
        .map(|(&number, _)| number)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comment(text: &str, marker: &str) -> Comment {
        Comment { text: text.to_string(), marker: marker.to_string(), code: false, after_code: None }
    }

    #[test]
    fn directive_lines_skips_code_and_docstrings() {
        let mut comments = BTreeMap::new();
        comments.insert(1, comment("lint: ignore[Rule] quotes a guide", "#"));
        comments.insert(2, comment("lint: ignore[Rule] quotes a guide", DOCSTRING));
        let mut code = comment("lint: ignore[Rule] quotes a guide", "#");
        code.code = true;
        comments.insert(3, code);
        assert_eq!(directive_lines(&comments, &["lint"]), BTreeSet::from([1]));
    }

    #[test]
    fn a_directive_is_a_prefix_and_a_colon() {
        assert!(starts_with_directive("  lint: off", &["other", "lint"]));
        assert!(!starts_with_directive("linter: off", &["lint"]));
        assert!(!starts_with_directive("lint off", &["lint"]));
        assert!(!starts_with_directive("lint: off", &[]));
    }
}
