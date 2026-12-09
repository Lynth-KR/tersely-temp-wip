// SPDX-License-Identifier: MIT
//! This module defines the `Rule` contract, context structs, built-in rule registry, and rule executor.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::LazyLock;

use crate::assets::TERMS;
use crate::diagnostic::{Finding, FixKind, ProseNeed, RuleDoc, RuleScope, Severity};
use crate::extract::comments::classify::Classified;
use crate::extract::comments::extract::Comment;
use crate::extract::comments::extract::Language;
use crate::extract::document::View;
use crate::extract::text::char_column;
use crate::prose::rules::{RULES, Rule as ProseRule, TERMS_DESCRIPTION, TERMS_KIND};

mod aligned;
mod ascii;
mod banner;
mod british;
mod commented_out_code;
mod cpp_line_comment;
mod exception_reason;
mod fragment;
pub(crate) mod helpers;
mod line_break;
mod line_length;
mod modals;
mod one_sentence_per_line;
mod semicolon;
mod sentence;
mod sentence_length;
mod suppression;
mod unused_suppression;

pub(crate) use one_sentence_per_line::ONE_SENTENCE_PER_LINE;
pub(crate) use suppression::Suppression;
pub(crate) use unused_suppression::UnusedSuppression;

/// `RuleOptions` holds per-rule numeric limits decoupled from full `Config`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RuleOptions {
    pub(crate) line_length: usize,
    pub(crate) markdown_line_length: Option<usize>,
    pub(crate) fragment_words: usize,
}

#[cfg(test)]
impl Default for RuleOptions {
    fn default() -> Self {
        Self { line_length: 120, markdown_line_length: None, fragment_words: 3 }
    }
}

/// `CommentContext` holds comment-specific state shared across rules for a code file.
pub(crate) struct CommentContext<'a> {
    pub(crate) comments: &'a BTreeMap<usize, Comment>,
    /// `directives` holds the lines of the comments that are directives, which `seen` and `seen_iter` skip.
    pub(crate) directives: &'a BTreeSet<usize>,
    pub(crate) classified: &'a Classified,
    pub(crate) language: Option<Language>,
}

impl<'a> CommentContext<'a> {
    /// Returns the comment on `number`, unless it is a directive.
    pub(crate) fn seen(&self, number: usize) -> Option<&'a Comment> {
        if self.directives.contains(&number) { None } else { self.comments.get(&number) }
    }

    /// Returns each comment that is not a directive, by its line.
    pub(crate) fn seen_iter(&self) -> impl Iterator<Item = (usize, &'a Comment)> + use<'_, 'a> {
        self.comments.iter().filter(|(number, _)| !self.directives.contains(number)).map(|(&number, c)| (number, c))
    }
}

/// An `Input` says what a file is, and holds the state that only its kind has.
pub(crate) enum Input<'a> {
    /// `Markdown` is a Markdown file, with the lines that end in a hard break.
    Markdown { hard_breaks: &'a HashSet<usize> },
    /// `Code` is a file of code, with its comments.
    Code(CommentContext<'a>),
}

/// A `CheckContext` is the immutable per-file input passed to each active `Rule`.
pub(crate) struct CheckContext<'a> {
    pub(crate) lines: &'a [String],
    pub(crate) view: &'a View,
    pub(crate) options: RuleOptions,
    pub(crate) input: Input<'a>,
}

impl CheckContext<'_> {
    pub(crate) fn is_markdown(&self) -> bool {
        matches!(self.input, Input::Markdown { .. })
    }

    /// Returns the comments of the file, or `None` for a Markdown file.
    pub(crate) fn code(&self) -> Option<&CommentContext<'_>> {
        match &self.input {
            Input::Code(code) => Some(code),
            Input::Markdown { .. } => None,
        }
    }

    /// Returns the 1-based character column of the byte `offset` in the line `number`.
    /// This is where a place, which counts bytes, becomes the column of a finding.
    pub(crate) fn column(&self, number: usize, offset: usize) -> usize {
        match number.checked_sub(1).and_then(|index| self.lines.get(index)) {
            Some(line) => char_column(line, offset),
            None => offset + 1,
        }
    }

    /// Reports whether `number` ends in a hard break of a Markdown file.
    pub(crate) fn has_hard_break(&self, number: usize) -> bool {
        matches!(&self.input, Input::Markdown { hard_breaks } if hard_breaks.contains(&number))
    }
}

/// Every built-in rule in `BUILTIN_RULES` implements this contract.
pub(crate) trait Rule: Sync {
    /// Returns the stable rule identifier used in settings, directives, and findings.
    fn id(&self) -> &'static str;

    /// Returns the short one-line description shown by `tersely rules`.
    fn description(&self) -> &'static str;

    /// Returns the default severity applied when the configuration sets no override.
    fn default_severity(&self) -> Severity {
        Severity::Error
    }

    /// Returns whether this rule applies to all prose, code comments only, or meta directives.
    fn scope(&self) -> RuleScope;

    /// Returns whether running this rule needs a `View` of the prose.
    fn prose_need(&self) -> ProseNeed;

    /// Reports whether suppression directives can silence findings of this rule.
    fn suppressible(&self) -> bool {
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

    /// Returns the bad/good examples and remedy displayed by `tersely rules <id>`.
    fn doc(&self) -> RuleDoc;

    fn check(&self, _ctx: &CheckContext<'_>, _out: &mut Vec<Finding>) {}

    /// Creates a finding of this rule at its default severity.
    fn finding(&self, line: usize, column: usize, message: impl Into<Cow<'static, str>>) -> Finding
    where
        Self: Sized,
    {
        Finding { fix: self.fix_kind(), ..Finding::new(line, self.id(), message, self.default_severity(), column) }
    }
}

/// `BUILTIN_RULES` is the single authoritative registry of all built-in rules in canonical display order.
pub(crate) static BUILTIN_RULES: &[&dyn Rule] = &[
    &modals::Modals,
    &semicolon::Semicolon,
    &british::British,
    &sentence_length::SentenceLength,
    &ascii::Ascii,
    &one_sentence_per_line::OneSentencePerLine,
    &line_break::LineBreak,
    &sentence::Sentence,
    &fragment::Fragment,
    &line_length::LineLength,
    &banner::Banner,
    &commented_out_code::CommentedOutCode,
    &aligned::Aligned,
    &cpp_line_comment::CppLineComment,
    &exception_reason::ExceptionReason,
    &Suppression,
    &UnusedSuppression,
];

/// Finds the built-in rule matching `id`, if any.
pub(crate) fn find_rule(id: &str) -> Option<&'static dyn Rule> {
    BUILTIN_RULES.iter().copied().find(|rule| rule.id() == id)
}

/// The rules of the files of prose and `Terms`, each with its description.
/// A rule that reports under the name of another rule, such as `PassiveGet`, is not in the map.
static PROSE_RULES: LazyLock<BTreeMap<&'static str, &'static str>> = LazyLock::new(|| {
    let mut map: BTreeMap<&'static str, &'static str> = RULES
        .iter()
        .filter(|rule| rule.meta.name == rule.reports_as())
        .map(|rule| (rule.meta.name, rule.meta.description))
        .collect();
    map.insert(TERMS, TERMS_DESCRIPTION);
    map
});

/// Reports whether `rule` names a rule of prose or `Terms`.
fn is_prose_rule(rule: &str) -> bool {
    PROSE_RULES.contains_key(rule)
}

/// Returns the files of the rule `rule`: its own, and those of the rules that report as it.
fn files_of(rule: &str) -> Vec<&'static ProseRule> {
    let mut found: Vec<&ProseRule> = RULES.iter().copied().filter(|r| r.meta.name == rule).collect();
    found.extend(RULES.iter().copied().filter(|r| r.meta.name != rule && r.reports_as() == rule));
    found
}

/// Reports whether configuration or directives can suppress `rule`.
pub(crate) fn is_suppressible(rule: &str) -> bool {
    find_rule(rule).map_or_else(|| is_prose_rule(rule), Rule::suppressible)
}

/// Reports whether `--fix` handles `rule` as a safe layout rule.
pub(crate) fn is_layout_rule(rule: &str) -> bool {
    find_rule(rule).is_some_and(|entry| entry.fix_kind() == FixKind::Layout)
}

/// Returns the default severity of any built-in rule or rule of prose.
pub(crate) fn default_severity(rule: &str) -> Option<Severity> {
    find_rule(rule).map(Rule::default_severity).or_else(|| {
        if rule == TERMS {
            return Some(Severity::Warning);
        }
        RULES.iter().find(|r| r.meta.name == rule).map(|r| r.meta.level)
    })
}

/// Creates a finding of `rule` at its default severity, for tests that name the rule by its ID.
#[cfg(test)]
pub(crate) fn test_finding(line: usize, rule: &'static str, message: &'static str, column: usize) -> Finding {
    let severity = default_severity(rule).unwrap_or(Severity::Error);
    let fix = find_rule(rule).map_or(FixKind::None, Rule::fix_kind);
    Finding { fix, ..Finding::new(line, rule, message, severity, column) }
}

/// Returns the short description of any built-in rule or rule of prose.
pub(crate) fn rule_description(rule: &str) -> &str {
    if let Some(entry) = find_rule(rule) {
        return entry.description();
    }
    PROSE_RULES.get(rule).copied().unwrap_or(rule)
}

/// Returns every built-in rule and rule of prose identifier mapped to its short description.
pub(crate) fn all_rules() -> BTreeMap<String, &'static str> {
    let mut known: BTreeMap<String, &'static str> = BTreeMap::new();
    for rule in BUILTIN_RULES {
        known.insert(rule.id().to_string(), rule.description());
    }
    for (id, desc) in &*PROSE_RULES {
        known.insert((*id).to_string(), *desc);
    }
    known
}

/// Formats the explanation, examples, and remedy of `rule` at `shown` severity.
pub(crate) fn rule_text(rule: &str, shown: Severity, default: Severity) -> String {
    let builtin = find_rule(rule);
    let files = files_of(rule);
    let kind = if builtin.is_some() { "structural" } else { files.first().map_or(TERMS_KIND, |r| r.matcher.kind()) };
    let note = if shown == default { String::new() } else { format!(", default {}", default.as_str()) };
    let mut lines = vec![format!("{rule} ({kind}, {}{note})", shown.as_str()), rule_description(rule).to_string()];
    if is_layout_rule(rule) {
        lines.push("Fix: safe, with `tersely check --fix`.".to_string());
    } else if rule == TERMS {
        lines.push("Fix: unsafe, with `tersely check --fix --unsafe-fixes`.".to_string());
    }
    if let Some(doc) = builtin.map(Rule::doc) {
        push_examples(&mut lines, doc.bad.lines(), doc.good.lines());
        lines.push(String::new());
        lines.push(doc.remedy.to_string());
        return format!("{}\n", lines.join("\n"));
    }

    for file in &files {
        lines.extend(file.meta.notes.iter().map(|note| (*note).to_string()));
    }
    let examples = |positive: bool| -> Vec<&str> {
        files
            .iter()
            .flat_map(|file| {
                let examples = if positive { &file.meta.examples.positive } else { &file.meta.examples.negative };
                examples.iter().copied()
            })
            .collect()
    };
    push_examples(&mut lines, examples(true), examples(false));
    format!("{}\n", lines.join("\n"))
}

/// Appends the "Not this:" lines of `bad` and the "This:" lines of `good`, each part only when it has lines.
fn push_examples<'a>(
    lines: &mut Vec<String>,
    bad: impl IntoIterator<Item = &'a str>,
    good: impl IntoIterator<Item = &'a str>,
) {
    let mut bad = bad.into_iter().peekable();
    if bad.peek().is_some() {
        lines.push(String::new());
        lines.push("Not this:".to_string());
        lines.extend(bad.map(|text| format!("    {text}")));
    }
    let mut good = good.into_iter().peekable();
    if good.peek().is_some() {
        lines.push("This:".to_string());
        lines.extend(good.map(|text| format!("    {text}")));
    }
}

/// Returns active built-in check rules filtered by scope and `is_enabled`.
pub(crate) fn active_rules<F>(is_enabled: F, is_markdown: bool) -> Vec<&'static dyn Rule>
where
    F: Fn(&str) -> bool,
{
    BUILTIN_RULES
        .iter()
        .copied()
        .filter(|rule| {
            let in_scope = match rule.scope() {
                RuleScope::Prose => true,
                RuleScope::CommentsOnly => !is_markdown,
                RuleScope::Meta => false,
            };
            in_scope && is_enabled(rule.id())
        })
        .collect()
}

/// Returns the built-in rules checked on commit messages.
pub(crate) fn commit_msg_rules() -> Vec<&'static dyn Rule> {
    BUILTIN_RULES.iter().copied().filter(|rule| rule.applies_to_commit_msg()).collect()
}

/// Runs `enabled` rules on `ctx` and returns their findings in the order of the rules.
pub(crate) fn run_rules(ctx: &CheckContext<'_>, enabled: &[&'static dyn Rule]) -> Vec<Finding> {
    let mut found = Vec::new();
    for rule in enabled {
        rule.check(ctx, &mut found);
    }
    found
}

/// Reports whether checking a file needs its prose read.
pub(crate) fn needs_prose<F>(is_enabled: F, is_markdown: bool, use_directives: bool) -> bool
where
    F: Fn(&str) -> bool,
{
    let any_pattern = PROSE_RULES.keys().any(|rule| is_enabled(rule));
    let any_prose = active_rules(&is_enabled, is_markdown).into_iter().any(|rule| match rule.prose_need() {
        ProseNeed::Never => false,
        ProseNeed::Always => true,
        ProseNeed::MarkdownOnly => is_markdown,
    });
    // `directive_comments` reads the directives of a Markdown file from `view.html`, which only a read of the prose
    // fills.
    use_directives || any_pattern || any_prose
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::document::{Place, RawLine, Scope, Span, Unit};
    use std::sync::Arc;

    #[test]
    fn registry_has_unique_ids_docs_and_no_collisions_with_the_rules_of_prose() {
        assert_eq!(BUILTIN_RULES.len(), 17);
        let mut seen = HashSet::new();
        for rule in BUILTIN_RULES {
            assert!(seen.insert(rule.id()), "duplicate rule id {}", rule.id());
            assert!(!is_prose_rule(rule.id()), "built-in rule collides with a rule of prose: {}", rule.id());
            assert_ne!(rule.description(), "");
            let doc = rule.doc();
            assert_ne!(doc.name, "", "{}", rule.id());
            assert_ne!(doc.bad, "", "{}", rule.id());
            assert_ne!(doc.good, "", "{}", rule.id());
            assert_ne!(doc.remedy, "", "{}", rule.id());
        }
        assert!(!is_suppressible("Suppression"));
        assert!(is_suppressible("UnusedSuppression"));
        assert!(is_suppressible("Modals"));
        assert!(is_layout_rule("LineBreak"));
        assert!(is_layout_rule("OneSentencePerLine"));
        assert!(is_layout_rule("LineLength"));
        assert!(!is_layout_rule("Modals"));
        assert!(find_rule("UnknownRule").is_none());
    }

    #[test]
    fn needs_prose_skips_the_prose_when_only_line_length_or_banner_selected_on_code() {
        assert!(!needs_prose(|id| matches!(id, "LineLength" | "Banner"), false, false));
        assert!(needs_prose(|id| id == "LineLength", true, false));
        assert!(needs_prose(|id| id == "Modals", false, false));
        assert!(needs_prose(|_| false, false, true));
    }

    #[test]
    fn disabled_rules_do_not_run() {
        let mut unit = Unit::new(
            Scope::Paragraph,
            "This should fail; yes.".to_string(),
            (0..22).map(|c| Some(Place::on(1, c + 2))).collect(),
            vec![Span::new(0, 22)],
        );
        Arc::make_mut(&mut unit.raw).insert(1, RawLine { text: "This should fail; yes.".to_string(), first_offset: 2 });
        let view = View { units: vec![unit], ..View::default() };
        let lines = vec!["# This should fail; yes.".to_string()];
        let comments = BTreeMap::new();
        let directives = BTreeSet::new();
        let classified = Classified::default();
        let ctx = CheckContext {
            lines: &lines,
            view: &view,
            options: RuleOptions::default(),
            input: Input::Code(CommentContext {
                comments: &comments,
                directives: &directives,
                classified: &classified,
                language: None,
            }),
        };
        let enabled = active_rules(|id| id == "Modals", false);
        assert_eq!(enabled.len(), 1);
        assert_eq!(enabled[0].id(), "Modals");
        let found = run_rules(&ctx, &enabled);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].rule, "Modals");
    }

    #[test]
    fn a_unit_without_places_gives_no_finding_at_line_zero() {
        let text = "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen \
                    sixteen seventeen eighteen nineteen twenty twenty-one twenty-two twenty-three twenty-four \
                    twenty-five twenty-six. And a second sentence follows here.";
        let first = text.find(". And").map_or(0, |at| at + 1);
        let unit = Unit::new(
            Scope::Paragraph,
            text.to_string(),
            vec![None; text.len()],
            vec![Span::new(0, first), Span::new(first + 1, text.len())],
        );
        let view = View { units: vec![unit], ..View::default() };
        let lines = vec![text.to_string()];
        let comments = BTreeMap::new();
        let directives = BTreeSet::new();
        let classified = Classified::default();
        let ctx = CheckContext {
            lines: &lines,
            view: &view,
            options: RuleOptions::default(),
            input: Input::Code(CommentContext {
                comments: &comments,
                directives: &directives,
                classified: &classified,
                language: None,
            }),
        };
        let names = ["Fragment", "SentenceLength", "OneSentencePerLine", "LineBreak"];
        let enabled = active_rules(|id| names.contains(&id), false);
        assert_eq!(enabled.len(), names.len());
        for found in run_rules(&ctx, &enabled) {
            assert_ne!(found.line, 0, "{} reports a finding at line 0", found.rule);
        }
    }

    #[test]
    fn rule_text_covers_structural_layout_terms_and_pattern_rules() {
        let modals = rule_text("Modals", Severity::Warning, Severity::Error);
        assert!(modals.starts_with("Modals (structural, warning, default error)\n"));
        assert!(modals.contains("Not this:\n    # The index should never be negative here.\n"));

        let line_break = rule_text("LineBreak", Severity::Error, Severity::Error);
        assert!(line_break.contains("Fix: safe, with `tersely check --fix`."));

        let terms = rule_text("Terms", Severity::Warning, Severity::Warning);
        assert!(terms.contains("Fix: unsafe, with `tersely check --fix --unsafe-fixes`."));

        let passive = rule_text("PassiveVoice", Severity::Warning, Severity::Warning);
        assert!(passive.contains("The test gets run twice."));
        assert!(passive.contains("The glyph is drawn by FreeType."));
    }

    /// The names of the rules of prose that the listing holds: the rules of the files that report under their own name.
    fn prose_names() -> BTreeSet<&'static str> {
        let mut names: BTreeSet<&str> =
            RULES.iter().filter(|r| r.meta.name == r.reports_as()).map(|r| r.meta.name).collect();
        names.insert(TERMS);
        names
    }

    #[test]
    fn the_listing_holds_each_built_in_rule_and_each_rule_of_prose_less_the_aliases_once() {
        let builtin: BTreeSet<&str> = BUILTIN_RULES.iter().map(|rule| rule.id()).collect();
        let prose = prose_names();
        assert!(builtin.is_disjoint(&prose));
        assert!(!prose.contains("PassiveGet"));
        let listed = all_rules();
        let expected: BTreeSet<&str> = builtin.union(&prose).copied().collect();
        assert_eq!(listed.keys().map(String::as_str).collect::<BTreeSet<_>>(), expected);
        for (rule, description) in &listed {
            assert_ne!(*description, "", "{rule}");
        }
    }

    #[test]
    fn a_rule_of_prose_has_the_level_of_its_meta_as_its_default_severity_and_the_detail_says_so() {
        for rule in RULES.iter().filter(|r| r.meta.name == r.reports_as()) {
            let level = rule.meta.level;
            let name = rule.meta.name;
            assert_eq!(default_severity(name), Some(level), "{name}");
            let detail = rule_text(name, level, level);
            assert!(detail.starts_with(&format!("{name} ({}, {})\n", rule.matcher.kind(), level.as_str())), "{detail}");
        }
        assert_eq!(default_severity(TERMS), Some(Severity::Warning));
        assert!(rule_text(TERMS, Severity::Warning, Severity::Warning).starts_with("Terms (regex, warning)\n"));
        for rule in BUILTIN_RULES {
            let default = rule.default_severity();
            assert_eq!(default_severity(rule.id()), Some(default));
            let detail = rule_text(rule.id(), default, default);
            assert!(detail.starts_with(&format!("{} (structural, {})\n", rule.id(), default.as_str())), "{detail}");
        }
    }

    #[test]
    fn directives_and_the_configuration_take_each_listed_rule_but_suppression() {
        for rule in all_rules().keys() {
            assert_eq!(is_suppressible(rule), rule != "Suppression", "{rule}");
        }
        assert!(!is_suppressible("NoSuchRule"));
    }
}
