// SPDX-License-Identifier: MIT
//! This module defines what the parse layer produces for one file.
//! The rules and the fixes read that result.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use super::comment_layer::{Annotation, Directive};
use super::extract::{CommentForm, CommentKind};
use super::ir::blocks::Skip;
use super::ir::map::{Place, ProseMap};
use crate::outcome::diagnostic::Finding;
use crate::text::position::{ByteInLine, LineNumber};

/// This struct is what the parse layer produces for one file.
/// It contains the prose that the rules read.
/// It contains the structured facts that comment rules and fixes need besides that prose.
#[derive(Debug, Default)]
pub(crate) struct Parsed {
    /// This map contains the prose units of the file in the order of their first line.
    pub(crate) prose: ProseMap,
    /// These are the directives of Tersely found in comment lines or document markup, with their line and text.
    pub(crate) directives: Vec<Directive>,
    /// These are the comment annotations that the comment layer found in reader prose.
    pub(crate) annotations: Vec<Annotation>,
    /// These are the findings that readers emit on the source, such as `malformed-doc-comment`.
    pub(crate) findings: Vec<Finding>,
    /// This map records, for each line of code, of a table or of a judged shape, the skip reason that rules inspect.
    /// A line of a table can also contain prose.
    pub(crate) skips: BTreeMap<LineNumber, Skip>,
    /// These are the comments of a source file in source order, for layout rules and fixes.
    /// The list is empty for documents.
    pub(crate) comments: Vec<CommentShape>,
    /// These are the line numbers of recognized directives of other tools, excluding lines marked `Skip::Code`.
    pub(crate) tool_directive_lines: BTreeSet<LineNumber>,
    /// This map stores each non-`Skip::Code` line that contains a third-party linter exception that requires a reason.
    pub(crate) exceptions: BTreeMap<LineNumber, ToolException>,
    /// These are the places of Rust `allow` and `expect` attributes that omit a `reason = ...` argument.
    pub(crate) unreasoned_lint_attributes: Vec<Place>,
    /// This is `Extraction::has_unparsed_syntax` of the file.
    pub(crate) has_unparsed_syntax: bool,
    /// This map contains the lines where a `tersely-not` disabled a judgment that applies.
    /// Each line has the rule of that judgment, or an empty name for a judgment that no rule reports.
    /// A `tersely-not` that disables no judgment is unused.
    pub(crate) overridden_judgments: OverriddenJudgments,
}

/// An exception's source place and the rest of its comment, which can explain it.
#[derive(Debug)]
pub(crate) struct ToolException {
    pub(crate) offset: ByteInLine,
    pub(crate) text: String,
    pub(crate) rest_of_comment: String,
}

/// This map contains, for each line where a `tersely-not` disabled a judgment, the rule of that judgment.
pub(crate) type OverriddenJudgments = BTreeMap<LineNumber, BTreeSet<&'static str>>;

/// This struct is a comment of a source file as the rules and the fixes read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CommentShape {
    pub(crate) kind: CommentKind,
    pub(crate) form: CommentForm,
    /// This is the doc-specific marker, such as `///` or `/**`, when present beyond the lexical opener of `form`.
    pub(crate) doc_marker: Option<String>,
    /// This is true when code precedes the comment on its first line.
    pub(crate) follows_code: bool,
    pub(crate) lines: Vec<ShapeLine>,
}

/// This struct is one line of a comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ShapeLine {
    pub(crate) number: LineNumber,
    pub(crate) comment_with_syntax: Range<ByteInLine>,
    /// This is the byte range of the uncommented text in the source line.
    /// The uncommented text is the text of the comment without its syntax.
    pub(crate) uncommented_text: Range<ByteInLine>,
    /// This is true when a match of `block-ignores` replaced the first character of the uncommented text with a blank.
    pub(crate) starts_with_ignored_block: bool,
}
