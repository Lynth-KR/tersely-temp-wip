// SPDX-License-Identifier: MIT
//! The text of one unit as the rules read it.

use std::borrow::Cow;

use crate::document::Span;
use crate::prose::Scope;

/// The text of a unit of a document, built once and shared by every rule.
pub(crate) struct UnitText<'a> {
    /// The text with each byte of inline code and of an autolink masked as a `*`.
    pub(crate) text: &'a str,
    pub(crate) scope: Scope,
    sentences: &'a [Span],
}

impl<'a> UnitText<'a> {
    pub(crate) fn new(text: &'a str, scope: Scope, sentences: &'a [Span]) -> Self {
        Self { text, scope, sentences }
    }

    /// Returns the sentences of the unit, or the whole text as one sentence where the caller gives none.
    pub(crate) fn sentences(&self) -> Cow<'a, [Span]> {
        if self.sentences.is_empty() {
            Cow::Owned(vec![Span::new(0, self.text.len())])
        } else {
            Cow::Borrowed(self.sentences)
        }
    }
}
