// SPDX-License-Identifier: MIT
//! This module defines the `Rule` contract, context structs, built-in rule registry, and rule executor.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::LazyLock;

use crate::outcome::diagnostic::{Finding, FixKind, RuleDoc, RuleScope, Severity};
use crate::parse::{CommentForm, CommentKind, Language, Parsed, Place, ProseMap, Skip};
use crate::prose::rules::{RULES, Rule as ProseRule, TERMS, TERMS_DESCRIPTION};
use crate::text::position::{ByteInLine, CharColumn, CharCount, LineNumber, char_column};

mod aligned;
mod ambiguous_sentence_boundary;
mod ascii;
mod banner;
mod british;
mod capital_start;
mod code_like_comment;
mod comment_annotation;
mod cpp_line_comment;
pub(crate) mod empty_comment;
mod exception_reason;
mod fragment;
mod inline_html;
mod javadoc_markdown_in_html;
mod line_length;
mod malformed_doc_comment;
mod markdown_dialect;
mod marker_space;
mod modals;
mod nesting_depth;
mod one_sentence_per_line;
mod page;
mod report;
mod semicolon;
mod sentence;
mod sentence_length;
mod split_doc_comment;
mod suppression;
mod table;
mod unreadable;
mod unused_suppression;

pub(crate) use page::rule_page;
pub(crate) use suppression::Suppression;
pub(crate) use unreadable::Unreadable;
pub(crate) use unused_suppression::UnusedSuppression;

/// `RuleOptions` stores the settings of the rules, decoupled from the full `Config`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RuleOptions<'a> {
    pub(crate) line_length: usize,
    pub(crate) document_line_length: Option<usize>,
    pub(crate) fragment_words: usize,
    /// These are the words that can start a sentence in small letters, such as the name `npm`.
    pub(crate) lowercase_words: &'a [String],
}

#[cfg(test)]
impl Default for RuleOptions<'_> {
    fn default() -> Self {
        Self { line_length: 120, document_line_length: None, fragment_words: 3, lowercase_words: &[] }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CommentLine {
    pub(crate) comment_with_syntax: Range<ByteInLine>,
    pub(crate) uncommented_text: Range<ByteInLine>,
    /// This is the uncommented text of the line, without the blanks at its ends.
    pub(crate) trimmed_uncommented_text: String,
    /// This is true when a match of `block-ignores` replaced the first character of the uncommented text with a blank.
    pub(crate) starts_with_ignored_block: bool,
    /// This is the doc-specific marker, such as `///` or `/**`, when present beyond the lexical opener of `form`.
    pub(crate) doc_marker: Option<String>,
    pub(crate) form: CommentForm,
    /// This is true when the line contains code, such as a line of a fence, which no rule of prose reads.
    pub(crate) is_code: bool,
    /// This is true only for the first line of a comment, when code precedes the comment on that line.
    pub(crate) follows_code: bool,
    pub(crate) kind: CommentKind,
}

/// Returns the comment on each line of a source file.
/// The parse layer read the file as `parsed`, and `lines` are the lines of the file.
/// Two comments can share a line, and the map retains the first comment of that line.
pub(crate) fn comment_lines<S: AsRef<str>>(parsed: &Parsed, lines: &[S]) -> BTreeMap<LineNumber, CommentLine> {
    let mut comment_line_by_number = BTreeMap::new();
    for comment in &parsed.comments {
        for (index, line) in comment.lines.iter().enumerate() {
            let Some(source) = lines.get(line.number.index()).map(AsRef::as_ref) else {
                continue;
            };
            let uncommented_text =
                source.get(line.uncommented_text.start.get()..line.uncommented_text.end.get()).unwrap_or_default();
            comment_line_by_number.entry(line.number).or_insert_with(|| CommentLine {
                comment_with_syntax: line.comment_with_syntax.clone(),
                uncommented_text: line.uncommented_text.clone(),
                trimmed_uncommented_text: uncommented_text.trim().to_string(),
                starts_with_ignored_block: line.starts_with_ignored_block,
                doc_marker: comment.doc_marker.clone(),
                form: comment.form,
                is_code: parsed.skips.get(&line.number) == Some(&Skip::Code),
                follows_code: index == 0 && comment.follows_code,
                kind: comment.kind,
            });
        }
    }
    comment_line_by_number
}

/// `CommentContext` stores comment-specific state shared across rules for a code file.
pub(crate) struct CommentContext<'a> {
    pub(crate) comment_lines: &'a BTreeMap<LineNumber, CommentLine>,
    pub(crate) annotations: &'a [crate::parse::Annotation],
    /// This contains the lines of the directives of Tersely that `non_directive` and `non_directive_lines` skip.
    /// A directive after the prose of its line is not among them, because the line also contains prose.
    pub(crate) directive_lines: &'a BTreeSet<LineNumber>,
    /// This contains, for each line whose text is not all prose for a reason that a rule reads, that reason.
    pub(crate) skips: &'a BTreeMap<LineNumber, Skip>,
    /// These are the findings that the readers of the parse layer produced, such as `malformed-doc-comment`.
    pub(crate) reader_findings: &'a [Finding],
    pub(crate) language: Option<Language>,
    pub(crate) tool_directive_lines: &'a BTreeSet<LineNumber>,
    pub(crate) exceptions: &'a BTreeMap<LineNumber, crate::parse::ToolException>,
    pub(crate) unreasoned_lint_attributes: &'a [Place],
    pub(crate) comment_shapes: &'a [crate::parse::CommentShape],
}

impl<'a> CommentContext<'a> {
    /// Returns the comment on the line `number`, unless that comment is a directive.
    pub(crate) fn non_directive(&self, number: LineNumber) -> Option<&'a CommentLine> {
        if self.directive_lines.contains(&number) { None } else { self.comment_lines.get(&number) }
    }

    pub(crate) fn non_directive_lines(&self) -> impl Iterator<Item = (LineNumber, &'a CommentLine)> + use<'_, 'a> {
        self.comment_lines
            .iter()
            .filter(|(number, _)| !self.directive_lines.contains(number))
            .map(|(&number, comment)| (number, comment))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InputKind {
    Code,
    Document,
}

/// An `Input` says what a file is, and contains the state that only its kind has.
pub(crate) enum Input<'a> {
    /// `Document` is a Markdown or reStructuredText file or a commit message.
    /// Its `reader_findings` are those that the reader of the file produced, such as `malformed-doc-comment`.
    /// Its `skips` contains, for each line whose text is not all prose for a reason that a rule reads, that reason.
    Document { reader_findings: &'a [Finding], skips: &'a BTreeMap<LineNumber, Skip> },
    /// `Code` is a file of code, with its comments.
    Code(CommentContext<'a>),
}

impl Input<'_> {
    pub(crate) fn kind(&self) -> InputKind {
        match self {
            Self::Code(_) => InputKind::Code,
            Self::Document { .. } => InputKind::Document,
        }
    }
}

/// A `CheckContext` is the immutable per-file input passed to each active `Rule`.
pub(crate) struct CheckContext<'a> {
    /// These are the lines that the rules measure and place findings on, and the index of a line is its number minus 1.
    /// In a file, a directive of Tersely after the prose of a line is absent, so the width of the line excludes it.
    /// In a commit message, the comments, the trailers and the type prefix of the subject are absent.
    pub(crate) measured_lines: &'a [String],
    pub(crate) prose: &'a ProseMap,
    pub(crate) options: RuleOptions<'a>,
    pub(crate) input: Input<'a>,
}

impl CheckContext<'_> {
    pub(crate) fn is_document(&self) -> bool {
        matches!(self.input, Input::Document { .. })
    }

    /// Returns the comments of a code file, or `None` for a document.
    pub(crate) fn comment_context(&self) -> Option<&CommentContext<'_>> {
        match &self.input {
            Input::Code(code) => Some(code),
            Input::Document { .. } => None,
        }
    }

    /// Returns the column of the byte `offset` in the line `number`.
    /// This is where a place, which counts bytes, becomes the column of a finding.
    /// A line that the file lacks counts one column for each byte.
    pub(crate) fn column(&self, number: LineNumber, offset: ByteInLine) -> CharColumn {
        match self.measured_lines.get(number.index()) {
            Some(line) => char_column(line, offset.get()),
            None => CharColumn::after(CharCount::new(offset.get())),
        }
    }

    /// Returns the findings that the readers of the parse layer produced for the file.
    pub(crate) fn reader_findings(&self) -> &[Finding] {
        match &self.input {
            Input::Code(code) => code.reader_findings,
            Input::Document { reader_findings: findings, .. } => findings,
        }
    }

    /// Returns, for each line of the file whose text is not all prose for a reason that a rule reads, that reason.
    pub(crate) fn skips(&self) -> &BTreeMap<LineNumber, Skip> {
        match &self.input {
            Input::Code(code) => code.skips,
            Input::Document { skips, .. } => skips,
        }
    }

    /// Reports whether the line `number` ends in a hard break, a line end that the output of its format retains.
    pub(crate) fn has_hard_break(&self, number: LineNumber) -> bool {
        self.prose.hard_break_line_numbers.contains(&number)
    }
}

/// Every built-in rule in `BUILTIN_RULES` implements this contract.
pub(crate) trait Rule: Sync {
    /// Returns the stable rule ID used in settings, directives, and findings.
    fn id(&self) -> &'static str;

    /// Returns the short one-line description shown by `tersely rules`.
    fn description(&self) -> &'static str;

    /// Returns the default severity applied when the configuration sets no override.
    fn default_severity(&self) -> Severity {
        Severity::Error
    }

    /// Returns whether this rule applies to all prose, code comments only, or meta directives.
    fn scope(&self) -> RuleScope;

    /// Reports whether anything can suppress findings of this rule: a directive, `--suppress-rule` or a severity.
    fn is_suppressible(&self) -> bool {
        true
    }

    /// Returns what kind of `--fix` edit repairs findings of this rule.
    fn fix_kind(&self) -> FixKind {
        FixKind::None
    }

    /// Reports whether `tersely check-msg` runs this rule on commit messages.
    fn applies_to_commit_msg(&self) -> bool {
        false
    }

    /// Returns the explanation and the examples that the page of the rule shows.
    fn doc(&self) -> RuleDoc;

    fn check(&self, _ctx: &CheckContext<'_>, _findings: &mut Vec<Finding>) {}

    /// Creates a finding of this rule at its default severity.
    fn finding(&self, number: LineNumber, column: CharColumn, message: impl Into<Cow<'static, str>>) -> Finding
    where
        Self: Sized,
    {
        let finding = Finding::new(number, self.id(), message, self.default_severity(), column);
        Finding { fix: self.fix_kind(), ..finding }
    }

    /// Creates a finding of this rule at the source `place`, and uses `ctx` to compute the character column.
    fn finding_at(&self, ctx: &CheckContext<'_>, place: Place, message: impl Into<Cow<'static, str>>) -> Finding
    where
        Self: Sized,
    {
        self.finding(place.line, ctx.column(place.line, place.offset), message)
    }
}

/// `BUILTIN_RULES` is the registry of all built-in rules.
pub(crate) static BUILTIN_RULES: &[&dyn Rule] = &[
    &modals::Modals,
    &semicolon::Semicolon,
    &british::British,
    &sentence_length::SentenceLength,
    &ascii::Ascii,
    &one_sentence_per_line::OneSentencePerLine,
    &ambiguous_sentence_boundary::AmbiguousSentenceBoundary,
    &sentence::Sentence,
    &capital_start::CapitalStart,
    &fragment::Fragment,
    &line_length::LineLength,
    &banner::Banner,
    &code_like_comment::CodeLikeComment,
    &aligned::Aligned,
    &cpp_line_comment::CppLineComment,
    &marker_space::MarkerSpace,
    &comment_annotation::CommentAnnotation,
    &empty_comment::EmptyComment,
    &exception_reason::ExceptionReason,
    &inline_html::InlineHtml,
    &javadoc_markdown_in_html::JavadocMarkdownInHtml,
    &malformed_doc_comment::MalformedDocComment,
    &markdown_dialect::MarkdownDialect,
    &nesting_depth::NestingDepth,
    &split_doc_comment::SplitDocComment,
    &table::Table,
    &Suppression,
    &UnusedSuppression,
    &Unreadable,
];

/// Finds the built-in rule matching `id`, if any.
pub(crate) fn find_rule(id: &str) -> Option<&'static dyn Rule> {
    BUILTIN_RULES.iter().copied().find(|rule| rule.id() == id)
}

/// `PROSE_RULES` maps the rules of the files of prose, and `terms`, to their descriptions.
/// A rule that reports under the name of another rule, such as `passive-get`, is not in the map.
static PROSE_RULES: LazyLock<BTreeMap<&'static str, &'static str>> = LazyLock::new(|| {
    let mut description_by_rule: BTreeMap<&'static str, &'static str> = RULES
        .iter()
        .filter(|rule| rule.meta.name == rule.reports_as())
        .map(|rule| (rule.meta.name, rule.meta.description))
        .collect();
    description_by_rule.insert(TERMS, TERMS_DESCRIPTION);
    description_by_rule
});

/// Reports whether `rule` names a rule of prose or `terms`.
fn is_prose_rule(rule: &str) -> bool {
    PROSE_RULES.contains_key(rule)
}

/// Returns the files of the rule `rule` and the files of the rules that report as `rule`.
fn files_of(rule: &str) -> Vec<&'static ProseRule> {
    let mut rules: Vec<&ProseRule> = RULES.iter().copied().filter(|r| r.meta.name == rule).collect();
    rules.extend(RULES.iter().copied().filter(|r| r.meta.name != rule && r.reports_as() == rule));
    rules
}

/// Reports whether `rule` is the ID of a built-in rule, of a rule of prose, or `terms`.
pub(crate) fn is_rule_id(rule: &str) -> bool {
    find_rule(rule).is_some() || is_prose_rule(rule)
}

/// Reports whether configuration or directives can suppress `rule`.
/// The result is false for a name that is not a rule ID.
pub(crate) fn is_suppressible(rule: &str) -> bool {
    find_rule(rule).map_or_else(|| is_prose_rule(rule), Rule::is_suppressible)
}

/// Returns the default severity of any built-in rule or rule of prose.
pub(crate) fn default_severity(rule: &str) -> Option<Severity> {
    find_rule(rule).map(Rule::default_severity).or_else(|| {
        if rule == TERMS {
            return Some(Severity::Warning);
        }
        RULES.iter().find(|r| r.meta.name == rule).map(|r| r.meta.severity)
    })
}

/// Creates a finding of `rule` at its default severity, for tests that name the rule by its ID.
#[cfg(test)]
pub(crate) fn test_finding(line: usize, rule: &'static str, message: &'static str, column: usize) -> Finding {
    let severity = default_severity(rule).unwrap_or(Severity::Error);
    let fix = find_rule(rule).map_or(FixKind::None, Rule::fix_kind);
    Finding { fix, ..Finding::new(LineNumber::new(line), rule, message, severity, CharColumn::new(column)) }
}

/// Returns the short description of any built-in rule or rule of prose, and `rule` itself for an unknown name.
pub(crate) fn rule_description(rule: &str) -> &str {
    if let Some(entry) = find_rule(rule) {
        return entry.description();
    }
    PROSE_RULES.get(rule).copied().unwrap_or(rule)
}

/// Returns a map from the ID of each built-in rule and each rule of prose to its short description.
/// A rule that reports under the name of another rule is not in the map.
pub(crate) fn all_rules() -> BTreeMap<String, &'static str> {
    let mut description_by_rule: BTreeMap<String, &'static str> = BTreeMap::new();
    for rule in BUILTIN_RULES {
        description_by_rule.insert(rule.id().to_string(), rule.description());
    }
    for (id, description) in &*PROSE_RULES {
        description_by_rule.insert((*id).to_string(), *description);
    }
    description_by_rule
}

/// Returns active built-in check rules filtered by scope and `is_enabled`.
pub(crate) fn active_rules<F>(is_enabled: F, input_kind: InputKind) -> Vec<&'static dyn Rule>
where
    F: Fn(&str) -> bool,
{
    BUILTIN_RULES
        .iter()
        .copied()
        .filter(|rule| {
            let is_in_scope = match rule.scope() {
                RuleScope::Prose => true,
                RuleScope::CommentsOnly => input_kind == InputKind::Code,
                RuleScope::Meta => false,
            };
            is_in_scope && is_enabled(rule.id())
        })
        .collect()
}

pub(crate) fn commit_msg_rules() -> Vec<&'static dyn Rule> {
    BUILTIN_RULES.iter().copied().filter(|rule| rule.applies_to_commit_msg()).collect()
}

/// Runs `enabled` rules on `ctx` and returns their findings in the order of the rules.
pub(crate) fn run_rules(ctx: &CheckContext<'_>, enabled: &[&'static dyn Rule]) -> Vec<Finding> {
    let mut findings = Vec::new();
    for rule in enabled {
        rule.check(ctx, &mut findings);
    }
    findings
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Arc;

    use super::*;
    use crate::parse::{RawLine, Scope, Span, Unit};

    #[test]
    fn registry_has_unique_ids_docs_and_no_collisions_with_the_rules_of_prose() {
        assert_eq!(BUILTIN_RULES.len(), 29);
        let mut seen_ids = HashSet::new();
        for rule in BUILTIN_RULES {
            assert!(seen_ids.insert(rule.id()), "duplicate rule id {}", rule.id());
            assert!(!is_prose_rule(rule.id()), "built-in rule collides with a rule of prose: {}", rule.id());
            assert_ne!(rule.description(), "");
            let doc = rule.doc();
            assert_ne!(doc.file_name, "", "{}", rule.id());
            // No text can show the fault of `unreadable`, so it alone has no examples.
            if rule.id() != Unreadable.id() {
                assert_ne!(doc.bad_example, "", "{}", rule.id());
                assert_ne!(doc.good_example, "", "{}", rule.id());
            }
        }
        assert!(!is_suppressible("suppression"));
        assert!(is_suppressible("unused-suppression"));
        assert!(is_suppressible("modals"));
        assert!(find_rule("UnknownRule").is_none());
    }

    #[test]
    fn disabled_rules_do_not_run() {
        let mut unit = Unit::new(
            Scope::Paragraph,
            "This should fail; yes.".to_string(),
            (0..22).map(|c| Some(Place::on(1, c + 2))).collect(),
            vec![Span::from_bytes(0, 22)],
        );
        Arc::make_mut(&mut unit.raw_lines).insert(
            LineNumber::FIRST,
            RawLine { text: "This should fail; yes.".to_string(), start: ByteInLine::new(2) },
        );
        let view = ProseMap { units: vec![unit], ..ProseMap::default() };
        let lines = vec!["# This should fail; yes.".to_string()];
        let comments = BTreeMap::new();
        let directives = BTreeSet::new();
        let skips = BTreeMap::new();
        let ctx = CheckContext {
            measured_lines: &lines,
            prose: &view,
            options: RuleOptions::default(),
            input: Input::Code(CommentContext {
                comment_lines: &comments,
                annotations: &[],
                directive_lines: &directives,
                skips: &skips,
                reader_findings: &[],
                language: None,
                tool_directive_lines: &BTreeSet::new(),
                exceptions: &BTreeMap::new(),
                unreasoned_lint_attributes: &[],
                comment_shapes: &[],
            }),
        };
        let enabled = active_rules(|id| id == "modals", InputKind::Code);
        assert_eq!(enabled.len(), 1);
        assert_eq!(enabled[0].id(), "modals");
        let findings = run_rules(&ctx, &enabled);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].rule_id, "modals");
    }

    #[test]
    fn a_unit_without_places_produces_no_finding() {
        let text = "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen \
                    sixteen seventeen eighteen nineteen twenty twenty-one twenty-two twenty-three twenty-four \
                    twenty-five twenty-six. And a second sentence follows here.";
        let first = text.find(". And").map_or(0, |at| at + 1);
        let unit = Unit::new(
            Scope::Paragraph,
            text.to_string(),
            vec![None; text.len()],
            vec![Span::from_bytes(0, first), Span::from_bytes(first + 1, text.len())],
        );
        let view = ProseMap { units: vec![unit], ..ProseMap::default() };
        let lines = vec![text.to_string()];
        let comments = BTreeMap::new();
        let directives = BTreeSet::new();
        let skips = BTreeMap::new();
        let ctx = CheckContext {
            measured_lines: &lines,
            prose: &view,
            options: RuleOptions::default(),
            input: Input::Code(CommentContext {
                comment_lines: &comments,
                annotations: &[],
                directive_lines: &directives,
                skips: &skips,
                reader_findings: &[],
                language: None,
                tool_directive_lines: &BTreeSet::new(),
                exceptions: &BTreeMap::new(),
                unreasoned_lint_attributes: &[],
                comment_shapes: &[],
            }),
        };
        let names = ["fragment", "sentence-length", "one-sentence-per-line", "ambiguous-sentence-boundary"];
        let enabled = active_rules(|id| names.contains(&id), InputKind::Code);
        assert_eq!(enabled.len(), names.len());
        // A unit without places has no line for a finding, so no rule reports one.
        assert_eq!(run_rules(&ctx, &enabled), []);
    }

    /// Returns the names of the rules of prose that the listing contains.
    /// These are `terms` and the rules of the files that report under their own name.
    fn prose_names() -> BTreeSet<&'static str> {
        let mut names: BTreeSet<&str> =
            RULES.iter().filter(|r| r.meta.name == r.reports_as()).map(|r| r.meta.name).collect();
        names.insert(TERMS);
        names
    }

    #[test]
    fn the_listing_contains_each_built_in_rule_and_each_rule_of_prose_less_the_aliases_once() {
        let builtin: BTreeSet<&str> = BUILTIN_RULES.iter().map(|rule| rule.id()).collect();
        let prose = prose_names();
        assert!(builtin.is_disjoint(&prose));
        assert!(!prose.contains("passive-get"));
        let listed = all_rules();
        let expected: BTreeSet<&str> = builtin.union(&prose).copied().collect();
        assert_eq!(listed.keys().map(String::as_str).collect::<BTreeSet<_>>(), expected);
        for (rule, description) in &listed {
            assert_ne!(*description, "", "{rule}");
        }
    }

    #[test]
    fn a_rule_of_prose_has_the_severity_of_its_meta_as_its_default_severity() {
        for rule in RULES.iter().filter(|r| r.meta.name == r.reports_as()) {
            assert_eq!(default_severity(rule.meta.name), Some(rule.meta.severity), "{}", rule.meta.name);
        }
        assert_eq!(default_severity(TERMS), Some(Severity::Warning));
        for rule in BUILTIN_RULES {
            assert_eq!(default_severity(rule.id()), Some(rule.default_severity()));
        }
    }

    #[test]
    fn directives_and_the_configuration_accept_each_listed_rule_but_suppression_and_unreadable() {
        for rule in all_rules().keys() {
            assert_eq!(is_suppressible(rule), !["suppression", "unreadable"].contains(&rule.as_str()), "{rule}");
        }
        assert!(!is_suppressible("NoSuchRule"));
    }
}
