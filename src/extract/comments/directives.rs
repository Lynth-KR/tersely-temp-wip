// SPDX-License-Identifier: MIT
//! Recognizes the comments that start with a `tersely:` directive.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use regex::Regex;

use super::extract::{Comment, DOCSTRING};

static DIRECTIVE_START_REGEX: LazyLock<Regex> = LazyLock::new(|| crate::extract::compile_regex(r"\A\s*tersely:"));

/// Returns the sorted line numbers of comments that start with a `tersely:` directive.
pub(crate) fn directive_lines(comments: &BTreeMap<usize, Comment>) -> BTreeSet<usize> {
    let re = &*DIRECTIVE_START_REGEX;
    comments
        .iter()
        .filter(|(_, comment)| !comment.code && comment.marker != DOCSTRING && re.is_match(&comment.text))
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
        comments.insert(1, comment("tersely: ignore[Modals] quotes a guide", "#"));
        comments.insert(2, comment("tersely: ignore[Modals] quotes a guide", DOCSTRING));
        let mut code = comment("tersely: ignore[Modals] quotes a guide", "#");
        code.code = true;
        comments.insert(3, code);
        assert_eq!(directive_lines(&comments), BTreeSet::from([1]));
    }
}
