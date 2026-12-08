// SPDX-License-Identifier: MIT
//! Parses `tersely:` suppression directives and settles findings against them.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt;
use std::ops::RangeInclusive;
use std::sync::OnceLock;

use regex::Regex;

use crate::comments::extract::{Comment, DOCSTRING};
use crate::diagnostic::Finding;
use crate::rules::{is_suppressible, make_finding};
use crate::text::has_words;

/// The word after `tersely:`.
/// A `Directive` never holds `On`, which only closes an `Off`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DirectiveKind {
    Ignore,
    IgnoreNextLine,
    IgnoreFile,
    Off,
    On,
}

impl DirectiveKind {
    const ALL: [Self; 5] = [Self::Ignore, Self::IgnoreNextLine, Self::IgnoreFile, Self::Off, Self::On];

    fn name(self) -> &'static str {
        match self {
            Self::Ignore => "ignore",
            Self::IgnoreNextLine => "ignore-next-line",
            Self::IgnoreFile => "ignore-file",
            Self::Off => "off",
            Self::On => "on",
        }
    }

    fn parse(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == word)
    }
}

impl fmt::Display for DirectiveKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

fn directive_start_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"\A\s*tersely:"))
}

fn directive_form_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        crate::compile_regex(r"\A\s*tersely:\s*(?P<kind>[A-Za-z-]+)\s*(?:\[(?P<rules>[^\]]*)\])?\s*(?P<reason>.*)")
    })
}

/// Valid suppression directive with the line numbers it covers, or the whole file when `covers` is `None`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Directive {
    pub(crate) line: usize,
    pub(crate) kind: DirectiveKind,
    pub(crate) rules: BTreeSet<String>,
    pub(crate) covers: Option<RangeInclusive<usize>>,
}

/// Returns the sorted line numbers of comments that start with a `tersely:` directive.
pub(crate) fn directive_lines(comments: &BTreeMap<usize, Comment>) -> Vec<usize> {
    let re = directive_start_regex();
    comments
        .iter()
        .filter(|(_, comment)| !comment.code && comment.marker != DOCSTRING && re.is_match(&comment.text))
        .map(|(&number, _)| number)
        .collect()
}

/// Validates the directive in `text` and returns an error message if it is invalid.
pub(crate) fn directive_error(text: &str) -> Option<String> {
    let unknown = || {
        let names: Vec<&str> = DirectiveKind::ALL.iter().map(|kind| kind.name()).collect();
        format!("an unknown Tersely directive: use {}", names.join(", "))
    };
    let Some(form) = directive_form_regex().captures(text) else {
        return Some(unknown());
    };
    let Some(kind) = DirectiveKind::parse(form.name("kind").map_or("", |m| m.as_str())) else {
        return Some(unknown());
    };
    let rules = form.name("rules").map(|m| m.as_str());
    let reason = form.name("reason").map_or("", |m| m.as_str());
    if kind == DirectiveKind::On {
        if rules.is_some() || !reason.trim().is_empty() {
            return Some("tersely: on takes no rule list and no reason".to_string());
        }
        return None;
    }
    let Some(rules_str) = rules else {
        return Some(format!("tersely: {kind} needs a rule list in brackets, such as [Modals]"));
    };
    if rules_str.trim().is_empty() {
        return Some(format!("tersely: {kind} needs a rule list in brackets, such as [Modals]"));
    }
    for item in rules_str.split(',') {
        let name = item.trim();
        if name == "Suppression" {
            return Some("a Suppression finding cannot be suppressed".to_string());
        }
        if !is_suppressible(name) {
            return Some(format!("tersely: {kind} names \"{name}\", which is not a rule ID: see `tersely rules`"));
        }
    }
    if !has_words(reason) {
        return Some(format!("tersely: {kind} needs a reason of at least three words"));
    }
    None
}

/// Parses directives on `lines` into valid `Directive` entries and `Suppression` findings.
pub(crate) fn suppressions(comments: &BTreeMap<usize, Comment>, lines: &[usize]) -> (Vec<Directive>, Vec<Finding>) {
    let mut found = Vec::new();
    let mut problems = Vec::new();
    let mut open_offs: Vec<(usize, BTreeSet<String>)> = Vec::new();

    for &number in lines {
        let Some(comment) = comments.get(&number) else {
            continue;
        };
        let text = &comment.text;
        if let Some(error) = directive_error(text) {
            problems.push(make_finding(number, "Suppression", error, None, 1));
            continue;
        }
        let Some(form) = directive_form_regex().captures(text) else {
            continue;
        };
        let Some(kind) = DirectiveKind::parse(form.name("kind").map_or("", |m| m.as_str())) else {
            continue;
        };
        let rules_str = form.name("rules").map_or("", |m| m.as_str());
        let rules: BTreeSet<String> = rules_str.split(',').map(|item| item.trim().to_string()).collect();
        let (line, covers) = match kind {
            DirectiveKind::Ignore => (number, Some(number..=number)),
            DirectiveKind::IgnoreNextLine => (number, Some(number + 1..=number + 1)),
            DirectiveKind::IgnoreFile => (number, None),
            DirectiveKind::Off => {
                open_offs.push((number, rules));
                continue;
            }
            DirectiveKind::On => {
                if open_offs.is_empty() {
                    problems.push(make_finding(
                        number,
                        "Suppression",
                        "tersely: on has no tersely: off before it",
                        None,
                        1,
                    ));
                }
                for (start, off_rules) in open_offs.drain(..) {
                    found.push(Directive {
                        line: start,
                        kind: DirectiveKind::Off,
                        rules: off_rules,
                        covers: Some(start..=number),
                    });
                }
                continue;
            }
        };
        found.push(Directive { line, kind, rules, covers });
    }
    for (start, _) in open_offs {
        problems.push(make_finding(
            start,
            "Suppression",
            "tersely: off has no tersely: on before the end of the file",
            None,
            1,
        ));
    }
    (found, problems)
}

/// Applies `directives` and `enabled` to `found`, appending `UnusedSuppression` and `problems`.
pub(crate) fn settle<F: Fn(&str) -> bool>(
    found: Vec<Finding>,
    directives: &[Directive],
    problems: Vec<Finding>,
    enabled: F,
    use_directives: bool,
) -> Vec<Finding> {
    let found: Vec<Finding> = found.into_iter().filter(|f| enabled(&f.rule)).collect();
    if !use_directives {
        return found;
    }
    let mut used: HashSet<(usize, String)> = HashSet::new();
    let mut kept = Vec::new();
    for finding in found {
        let mut suppressed = false;
        for directive in directives {
            let covers_line = directive.covers.as_ref().is_none_or(|lines| lines.contains(&finding.line));
            if directive.rules.contains(&finding.rule) && covers_line {
                used.insert((directive.line, finding.rule.clone()));
                suppressed = true;
            }
        }
        if !suppressed {
            kept.push(finding);
        }
    }
    for directive in directives {
        for rule in &directive.rules {
            if used.contains(&(directive.line, rule.clone())) {
                continue;
            }
            let message = if enabled(rule) {
                format!("tersely: {} names {rule}, which has no finding here: remove it", directive.kind)
            } else {
                format!("tersely: {} names {rule}, which the configuration disables: remove it", directive.kind)
            };
            kept.push(make_finding(directive.line, "UnusedSuppression", message, None, 1));
        }
    }
    kept.retain(|f| enabled(&f.rule));
    kept.extend(problems);
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comment(text: &str, marker: &str) -> Comment {
        Comment { text: text.to_string(), marker: marker.to_string(), code: false, after_code: false, column: 0 }
    }

    #[test]
    fn directive_lines_skips_code_and_docstrings() {
        let mut comments = BTreeMap::new();
        comments.insert(1, comment("tersely: ignore[Modals] quotes a guide", "#"));
        comments.insert(2, comment("tersely: ignore[Modals] quotes a guide", DOCSTRING));
        let mut code = comment("tersely: ignore[Modals] quotes a guide", "#");
        code.code = true;
        comments.insert(3, code);
        assert_eq!(directive_lines(&comments), vec![1]);
    }

    #[test]
    fn suppressions_and_settle_handle_valid_and_invalid_directives() {
        let mut comments = BTreeMap::new();
        comments.insert(1, comment("tersely: ignore-next-line[Modals, Semicolon] quotes a style guide", "#"));
        comments.insert(3, comment("tersely: off[Modals] quotes a style guide", "#"));
        comments.insert(5, comment("tersely: on", "#"));
        comments.insert(6, comment("tersely: on", "#"));

        let lines = directive_lines(&comments);
        let (directives, problems) = suppressions(&comments, &lines);
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].line, 6);
        assert_eq!(problems[0].rule, "Suppression");

        let found = vec![
            make_finding(2, "Modals", "modal", None, 1),
            make_finding(4, "Modals", "modal", None, 1),
            make_finding(7, "Modals", "modal", None, 1),
        ];
        let settled = settle(found, &directives, problems, |_| true, true);
        assert!(settled.iter().any(|f| f.line == 7 && f.rule == "Modals"));
        assert!(settled.iter().any(|f| f.line == 1 && f.rule == "UnusedSuppression"));
        assert!(settled.iter().any(|f| f.line == 6 && f.rule == "Suppression"));
    }

    #[test]
    fn directive_error_rejects_all_invalid_forms() {
        let reason = "the sample quotes a style guide";
        for bad in [
            "tersely:".to_string(),
            "tersely: 123".to_string(),
            format!("tersely: ignore[] {reason}"),
            format!("tersely: ignore {reason}"),
            format!("tersely: ignore[Modals,] {reason}"),
            format!("tersely: ignore[NoSuchRule] {reason}"),
            "tersely: ignore[Modals]".to_string(),
            "tersely: ignore[Modals] two words".to_string(),
            format!("tersely: ignore[Suppression] {reason}"),
            format!("tersely: skip[Modals] {reason}"),
            "tersely: on[Modals] because of sample".to_string(),
            "tersely: on extra words here".to_string(),
        ] {
            assert!(directive_error(&bad).is_some(), "expected error for {bad}");
        }
        assert_eq!(directive_error("tersely: on"), None);
        assert_eq!(directive_error(&format!("tersely: ignore[Modals] {reason}")), None);
    }

    #[test]
    fn settle_respects_use_directives_and_disabled_rules() {
        let comments = BTreeMap::from([
            (1, comment("tersely: off[Modals] quotes an official guide", "#")),
            (2, comment("tersely: ignore[Semicolon] quotes an official guide", "#")),
        ]);
        let lines = directive_lines(&comments);
        let (directives, problems) = suppressions(&comments, &lines);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].message.contains("no tersely: on"));

        let found = vec![make_finding(2, "Modals", "modal", None, 1)];
        let disabled = settle(found.clone(), &directives, problems.clone(), |r| r != "Semicolon", true);
        assert!(disabled.iter().any(|f| f.rule == "UnusedSuppression" && f.message.contains("configuration disables")));
        assert!(disabled.iter().any(|f| f.rule == "Suppression"));

        let no_dir = settle(found, &directives, problems, |_| true, false);
        assert_eq!(no_dir.len(), 1);
        assert_eq!(no_dir[0].rule, "Modals");
    }
}
