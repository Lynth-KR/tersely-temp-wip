// SPDX-License-Identifier: MIT
//! This module writes the page of a rule in Markdown.
//! `tersely rules RULE` prints the page, the language server shows it, and `docs/rules/` contains it.

use std::path::Path;

use crate::outcome::diagnostic::{Explanation, FixKind, RuleScope, SectionLines, Severity};
use crate::prose::rules::{Examples, Rule as ProseRule, TERMS, TERMS_EXPLANATION};

use super::{Rule, default_severity, files_of, find_rule, is_suppressible, rule_description};

const ALL_PROSE_SENTENCE: &str = "The rule checks comments, documents and commit messages.";

/// This struct contains what the page shows of a rule, for a built-in rule and for a rule of prose alike.
struct PageContent {
    explanations: Vec<Explanation>,
    /// This is the info string of the fences around the two examples.
    example_language: &'static str,
    /// The rule reports the example that these lines contain.
    reported_lines: Vec<String>,
    /// The rule does not report the example that these lines contain.
    unreported_lines: Vec<String>,
    /// This sentence names the texts that the rule checks, and it is `None` for a rule that checks no text.
    scope_sentence: Option<&'static str>,
    fix_kind: FixKind,
}

impl PageContent {
    fn of_builtin_rule(rule: &dyn Rule) -> Self {
        let doc = rule.doc();
        Self {
            explanations: vec![doc.explanation],
            example_language: fence_language(doc.file_name),
            reported_lines: doc.bad_example.lines().map(str::to_string).collect(),
            unreported_lines: doc.good_example.lines().map(str::to_string).collect(),
            scope_sentence: match rule.scope() {
                RuleScope::CommentsOnly => Some("The rule checks only comments."),
                RuleScope::Prose if rule.applies_to_commit_msg() => Some(ALL_PROSE_SENTENCE),
                RuleScope::Prose => Some("The rule checks comments and documents."),
                RuleScope::Meta => None,
            },
            fix_kind: rule.fix_kind(),
        }
    }

    /// Returns the content of a rule of prose, whose findings `rules` report under one name.
    fn of_prose_rules(rules: &[&ProseRule]) -> Self {
        let lines_of = |select_texts: fn(&Examples) -> &'static [&'static str]| -> Vec<String> {
            let texts = rules.iter().flat_map(|rule| select_texts(&rule.meta.examples));
            texts.flat_map(|text| text.lines()).map(str::to_string).collect()
        };
        Self {
            explanations: rules.iter().map(|rule| rule.meta.explanation).collect(),
            example_language: "text",
            reported_lines: lines_of(|examples| examples.positive),
            unreported_lines: lines_of(|examples| examples.negative),
            scope_sentence: Some(if rules.iter().all(|rule| rule.reads_only_headings()) {
                "The rule checks only headings."
            } else {
                ALL_PROSE_SENTENCE
            }),
            fix_kind: FixKind::None,
        }
    }

    /// Returns the content of the rule `terms`, whose explanation contains its example, because it needs `[terms]`.
    fn of_terms() -> Self {
        Self {
            explanations: vec![TERMS_EXPLANATION],
            example_language: "text",
            reported_lines: Vec::new(),
            unreported_lines: Vec::new(),
            scope_sentence: Some(ALL_PROSE_SENTENCE),
            fix_kind: FixKind::Unsafe,
        }
    }

    /// Returns the lines of the section that `select_section` selects from each explanation.
    fn section(&self, select_section: fn(&Explanation) -> SectionLines) -> Vec<String> {
        self.explanations.iter().flat_map(select_section).map(|line| (*line).to_string()).collect()
    }
}

/// Returns the info string of a fence with the text of the file `file_name`.
fn fence_language(file_name: &str) -> &'static str {
    match Path::new(file_name).extension().and_then(|extension| extension.to_str()) {
        Some("py") => "python",
        Some("rs") => "rust",
        Some("cpp") => "cpp",
        Some("java") => "java",
        Some("md") => "markdown",
        _ => "text",
    }
}

/// Returns the lines of a sentence and of a fence around `example_lines` below it.
fn introduced_fence(sentence: &str, language: &str, example_lines: &[String]) -> Vec<String> {
    let mut lines = vec![sentence.to_string(), String::new(), format!("```{language}")];
    lines.extend_from_slice(example_lines);
    lines.push("```".to_string());
    lines
}

/// Returns the sentences about the severity, the scope and the fix of `rule`, whose severity is `severity`.
fn fact_lines(rule: &str, severity: Severity, content: &PageContent) -> Vec<String> {
    let default = default_severity(rule).unwrap_or(severity);
    let mut lines = vec![if severity == default {
        format!("The default severity is `{}`.", default.as_str())
    } else {
        format!("The severity is `{}`, and the default severity is `{}`.", severity.as_str(), default.as_str())
    }];
    lines.extend(content.scope_sentence.map(str::to_string));
    lines.push(
        match content.fix_kind {
            FixKind::None => "The rule has no fix.",
            FixKind::Safe => "`tersely check --fix` applies its safe fix.",
            FixKind::Unsafe => "`tersely check --fix --unsafe-fixes` applies its unsafe fix.",
        }
        .to_string(),
    );
    if content.fix_kind != FixKind::None {
        lines.push("The fix changes no file of a language whose doc format `[doc-formats]` does not name.".to_string());
    }
    if !is_suppressible(rule) {
        lines.push("Nothing can suppress the rule.".to_string());
    }
    lines
}

/// Returns the page of `rule`, whose severity in the configuration is `severity`.
pub(crate) fn rule_page(rule: &str, severity: Severity) -> String {
    let content = match find_rule(rule) {
        Some(builtin_rule) => PageContent::of_builtin_rule(builtin_rule),
        None if rule == TERMS => PageContent::of_terms(),
        None => PageContent::of_prose_rules(&files_of(rule)),
    };
    let mut examples = Vec::new();
    if !content.reported_lines.is_empty() {
        let language = content.example_language;
        examples = introduced_fence("The rule reports this text:", language, &content.reported_lines);
        examples.push(String::new());
        examples.extend(introduced_fence("The rule does not report this text:", language, &content.unreported_lines));
    }
    let sections = [
        ("What it reports", content.section(|explanation| explanation.coverage)),
        ("Why", content.section(|explanation| explanation.reason)),
        ("Examples", examples),
        ("Resolve a finding", content.section(|explanation| explanation.resolution)),
    ];
    let mut lines = vec![format!("# `{rule}`"), String::new(), rule_description(rule).to_string(), String::new()];
    lines.extend(fact_lines(rule, severity, &content));
    for (heading, section_lines) in sections.into_iter().filter(|(_, section_lines)| !section_lines.is_empty()) {
        lines.extend([String::new(), format!("## {heading}"), String::new()]);
        lines.extend(section_lines);
    }
    format!("{}\n", lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::error::Error;
    use std::path::PathBuf;
    use std::{env, fs};

    use super::super::all_rules;
    use super::*;

    type TestResult<T = ()> = Result<T, Box<dyn Error>>;

    const PAGE_NOTICE: &str = "<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes this page from the code of the rule. Do not edit it. -->";

    /// The hand-written introduction of the index ends with this line, and the lists of the rules follow it.
    const LIST_NOTICE: &str =
        "<!-- `UPDATE_GENERATED=1 cargo test --lib rules::page` writes the lists below. Do not edit them. -->";

    fn default_page(rule: &str) -> String {
        rule_page(rule, default_severity(rule).unwrap_or(Severity::Error))
    }

    /// Returns the lists of `docs/rules/index.md`, one for each kind of text that the rules check.
    fn rule_lists() -> String {
        let mut prose_items = Vec::new();
        let mut comment_items = Vec::new();
        let mut meta_items = Vec::new();
        for (rule, description) in all_rules() {
            let list = match find_rule(&rule).map(Rule::scope) {
                Some(RuleScope::CommentsOnly) => &mut comment_items,
                Some(RuleScope::Prose) | None => &mut prose_items,
                Some(RuleScope::Meta) => &mut meta_items,
            };
            let severity = default_severity(&rule).unwrap_or(Severity::Error).as_str();
            list.push(format!("- [`{rule}`]({rule}.md) (`{severity}`): {description}"));
        }
        [
            ("Rules for prose", "These rules check the prose of comments and of documents.", prose_items),
            ("Rules for comments", "These rules check only comments.", comment_items),
            (
                "Rules for directives and files",
                "These rules check the directives of Tersely and the files that the check found.",
                meta_items,
            ),
        ]
        .map(|(heading, sentence, items)| format!("## {heading}\n\n{sentence}\n\n{}\n", items.join("\n")))
        .join("\n")
    }

    /// Returns the text of each file of `docs/rules/` by its path, with the introduction that the index contains now.
    fn expected_text_by_path(rule_pages_dir: &Path) -> TestResult<BTreeMap<PathBuf, String>> {
        let mut text_by_path: BTreeMap<PathBuf, String> = all_rules()
            .into_keys()
            .map(|rule| {
                (rule_pages_dir.join(format!("{rule}.md")), format!("{PAGE_NOTICE}\n\n{}", default_page(&rule)))
            })
            .collect();
        let index_path = rule_pages_dir.join("index.md");
        let index_text = fs::read_to_string(&index_path)?;
        let (introduction, _) = index_text.split_once(LIST_NOTICE).ok_or("the index has no notice of its lists")?;
        text_by_path.insert(index_path, format!("{introduction}{LIST_NOTICE}\n\n{}", rule_lists()));
        Ok(text_by_path)
    }

    #[test]
    fn the_documents_contain_the_page_of_each_rule_and_no_other_page() -> TestResult {
        let rule_pages_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs/rules");
        let expected_text_by_path = expected_text_by_path(&rule_pages_dir)?;
        if env::var_os("UPDATE_GENERATED").is_some_and(|value| value == "1") {
            for (path, text) in &expected_text_by_path {
                fs::write(path, text)?;
            }
        }
        for (path, text) in &expected_text_by_path {
            let current_text = fs::read_to_string(path).unwrap_or_default();
            assert!(
                current_text == *text,
                "{} is out of date: run `UPDATE_GENERATED=1 cargo test --lib rules::page`",
                path.display()
            );
        }
        for entry in fs::read_dir(&rule_pages_dir)? {
            let path = entry?.path();
            assert!(expected_text_by_path.contains_key(&path), "{} is the page of no rule", path.display());
        }
        Ok(())
    }

    #[test]
    fn the_page_of_each_rule_explains_what_it_reports_and_why_and_how_to_resolve_a_finding() {
        for rule in all_rules().keys() {
            let page = default_page(rule);
            for heading in ["## What it reports", "## Why", "## Resolve a finding"] {
                assert!(page.contains(&format!("\n{heading}\n\n")), "{rule} lacks {heading}");
            }
            // No text shows the fault of `unreadable`, and the example of `terms` needs a configuration.
            let has_examples = !["unreadable", TERMS].contains(&rule.as_str());
            assert_eq!(page.contains("\n## Examples\n\n"), has_examples, "{rule}");
            // A fence inside an example ends the fence around it, so no example contains one.
            assert!(page.matches("\n```").count() <= 4, "{rule}");
        }
    }

    #[test]
    fn the_page_states_the_severity_the_scope_and_the_fix() {
        let modals_page = rule_page("modals", Severity::Warning);
        assert!(modals_page.contains(
            "\nThe severity is `warning`, and the default severity is `error`.\n\
             The rule checks comments, documents and commit messages.\nThe rule has no fix.\n"
        ));
        let marker_space_page = default_page("marker-space");
        assert!(marker_space_page.contains(
            "\nThe default severity is `error`.\nThe rule checks only comments.\n\
             `tersely check --fix` applies its safe fix.\n"
        ));
        assert!(default_page("headers").contains("\nThe rule checks only headings.\n"));
        assert!(default_page(TERMS).contains("\n`tersely check --fix --unsafe-fixes` applies its unsafe fix.\n"));
        assert!(default_page("suppression").contains("\nNothing can suppress the rule.\n"));
    }

    #[test]
    fn the_page_of_a_rule_contains_the_examples_of_each_rule_that_reports_under_its_name() {
        let page = default_page("passive-voice");
        assert!(page.contains("The glyph is drawn by FreeType.\n"));
        assert!(page.contains("The test gets run twice.\n"));
    }
}
