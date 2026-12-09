// SPDX-License-Identifier: MIT
//! Parses `tersely:` suppression directives and settles findings against them.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::RangeInclusive;
use std::sync::LazyLock;

use regex::Regex;

use crate::diagnostic::Finding;
use crate::rules::{Rule, Suppression, UnusedSuppression, is_suppressible};
use crate::util::has_words;
use proseloot::{Comment, ProseMap};

/// Builds the comment of a directive in the markup of a document, such as an HTML comment of Markdown.
fn markup_comment(text: &str) -> Comment {
    Comment { text: text.to_string(), marker: "<!--".to_string(), code: false, after_code: None }
}

static DIRECTIVE_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A\s*(?:<!--\s*(tersely:.*?)\s*-->|\.\.\s+(tersely:.*?))\s*\z"));

static TRAILING_DIRECTIVE_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\s*<!--\s*tersely:.*?-->\s*\\?\s*\z"));

/// Extracts the `tersely:` directives of a document from its HTML blocks, its inline HTML and its comments of
/// reStructuredText.
#[must_use]
pub(crate) fn directive_comments(view: &ProseMap) -> BTreeMap<usize, Comment> {
    let mut found = BTreeMap::new();
    let re = &*DIRECTIVE_RE;
    for (&number, text) in &view.html {
        if let Some(caps) = re.captures(text.trim_end_matches('\n'))
            && let Some(directive) = caps.get(1).or_else(|| caps.get(2))
        {
            found.insert(number, markup_comment(directive.as_str()));
        }
    }
    for (&number, pieces) in &view.inline_html {
        for text in pieces {
            if let Some(caps) = re.captures(text)
                && let Some(directive) = caps.get(1).or_else(|| caps.get(2))
            {
                found.insert(number, markup_comment(directive.as_str()));
            }
        }
    }
    found
}

/// Returns line numbers carrying an inline `tersely:` directive after prose text.
#[must_use]
pub(crate) fn inline_directive_lines(view: &ProseMap) -> HashSet<usize> {
    let re = &*DIRECTIVE_RE;
    view.inline_html
        .iter()
        .filter(|(_, pieces)| pieces.iter().any(|text| re.is_match(text)))
        .map(|(&number, _)| number)
        .collect()
}

/// Removes inline `tersely:` directives from line ends so line width ignores trailing directives.
/// The lines stay borrowed when no line has one.
#[must_use]
pub(crate) fn strip_inline_directives<'a>(view: &ProseMap, lines: &'a [String]) -> Cow<'a, [String]> {
    let kept = inline_directive_lines(view);
    if kept.is_empty() {
        return Cow::Borrowed(lines);
    }
    let trailing_re = &*TRAILING_DIRECTIVE_RE;
    Cow::Owned(
        lines
            .iter()
            .enumerate()
            .map(
                |(idx, line)| {
                    if kept.contains(&(idx + 1)) { trailing_re.replace(line, "").into_owned() } else { line.clone() }
                },
            )
            .collect(),
    )
}

/// The word after `tersely:`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DirectiveKind {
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

static DIRECTIVE_FORM_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(r"\A\s*tersely:\s*(?P<kind>[A-Za-z-]+)\s*(?:\[(?P<rules>[^\]]*)\])?\s*(?P<reason>.*)")
});

/// The lines that a directive covers.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Cover {
    Line(usize),
    Range(RangeInclusive<usize>),
    File,
}

impl Cover {
    fn contains(&self, line: usize) -> bool {
        match self {
            Self::Line(covered) => *covered == line,
            Self::Range(range) => range.contains(&line),
            Self::File => true,
        }
    }
}

/// Valid suppression directive with the lines it covers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Directive {
    line: usize,
    /// The word of the directive, for the messages about it.
    name: &'static str,
    rules: BTreeSet<String>,
    cover: Cover,
}

impl Directive {
    /// Reports whether this directive suppresses the findings of `rule` on `line`.
    pub(crate) fn applies(&self, rule: &str, line: usize) -> bool {
        self.rules.contains(rule) && self.cover.contains(line)
    }
}

/// A directive that passed the checks of its form.
struct Parsed<'a> {
    kind: DirectiveKind,
    rules: Vec<&'a str>,
}

/// The message about what is wrong with a directive.
#[derive(Debug)]
struct Problem(String);

impl Problem {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

/// Parses the directive in `text`, or returns what is wrong with it.
fn parse_directive(text: &str) -> Result<Parsed<'_>, Problem> {
    let unknown = || {
        let names: Vec<&str> = DirectiveKind::ALL.iter().map(|kind| kind.name()).collect();
        Problem(format!("an unknown Tersely directive: use {}", names.join(", ")))
    };
    let form = DIRECTIVE_FORM_REGEX.captures(text).ok_or_else(unknown)?;
    let kind = DirectiveKind::parse(form.name("kind").map_or("", |m| m.as_str())).ok_or_else(unknown)?;
    let rules = form.name("rules").map(|m| m.as_str());
    let reason = form.name("reason").map_or("", |m| m.as_str());
    let name = kind.name();
    if kind == DirectiveKind::On {
        if rules.is_some() || !reason.trim().is_empty() {
            return Err(Problem::new("tersely: on takes no rule list and no reason"));
        }
        return Ok(Parsed { kind, rules: Vec::new() });
    }
    let rules_str = rules.filter(|rules| !rules.trim().is_empty());
    let Some(rules_str) = rules_str else {
        return Err(Problem::new(format!("tersely: {name} needs a rule list in brackets, such as [Modals]")));
    };
    let mut rules = Vec::new();
    for item in rules_str.split(',') {
        let item = item.trim();
        if item == "Suppression" {
            return Err(Problem::new("a Suppression finding cannot be suppressed"));
        }
        if !is_suppressible(item) {
            return Err(Problem::new(format!(
                "tersely: {name} names \"{item}\", which is not a rule ID: see `tersely rules`"
            )));
        }
        rules.push(item);
    }
    if !has_words(reason) {
        return Err(Problem::new(format!("tersely: {name} needs a reason of at least three words")));
    }
    Ok(Parsed { kind, rules })
}

/// Parses directives on `lines` into valid `Directive` entries and `Suppression` findings.
pub(crate) fn suppressions(
    comments: &BTreeMap<usize, Comment>,
    lines: impl IntoIterator<Item = usize>,
) -> (Vec<Directive>, Vec<Finding>) {
    let mut found = Vec::new();
    let mut problems = Vec::new();
    let mut open_offs: Vec<(usize, BTreeSet<String>)> = Vec::new();

    for number in lines {
        let Some(comment) = comments.get(&number) else {
            continue;
        };
        let parsed = match parse_directive(&comment.text) {
            Ok(parsed) => parsed,
            Err(Problem(error)) => {
                problems.push(Suppression.finding(number, 1, error));
                continue;
            }
        };
        let rules: BTreeSet<String> = parsed.rules.into_iter().map(str::to_string).collect();
        let name = parsed.kind.name();
        let cover = match parsed.kind {
            DirectiveKind::Ignore => Cover::Line(number),
            DirectiveKind::IgnoreNextLine => Cover::Line(number + 1),
            DirectiveKind::IgnoreFile => Cover::File,
            DirectiveKind::Off => {
                open_offs.push((number, rules));
                continue;
            }
            DirectiveKind::On => {
                if open_offs.is_empty() {
                    problems.push(Suppression.finding(number, 1, "tersely: on has no tersely: off before it"));
                }
                for (start, off_rules) in open_offs.drain(..) {
                    found.push(Directive {
                        line: start,
                        name: DirectiveKind::Off.name(),
                        rules: off_rules,
                        cover: Cover::Range(start..=number),
                    });
                }
                continue;
            }
        };
        found.push(Directive { line: number, name, rules, cover });
    }
    for (start, _) in open_offs {
        problems.push(Suppression.finding(start, 1, "tersely: off has no tersely: on before the end of the file"));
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
    let found: Vec<Finding> = found.into_iter().filter(|f| enabled(f.rule)).collect();
    if !use_directives {
        return found;
    }
    // A map by line holds the directives that cover one line.
    // A scan finds the others, which are the ranges and the file.
    let mut by_line: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut wide: Vec<usize> = Vec::new();
    for (index, directive) in directives.iter().enumerate() {
        match directive.cover {
            Cover::Line(line) => by_line.entry(line).or_default().push(index),
            _ => wide.push(index),
        }
    }
    let mut used: HashSet<(usize, &str)> = HashSet::new();
    let mut kept = Vec::new();
    for finding in found {
        let mut suppressed = false;
        for &index in by_line.get(&finding.line).into_iter().flatten().chain(&wide) {
            let directive = &directives[index];
            if directive.applies(finding.rule, finding.line) {
                used.insert((index, directive.rules.get(finding.rule).map_or("", String::as_str)));
                suppressed = true;
            }
        }
        if !suppressed {
            kept.push(finding);
        }
    }
    if enabled(UnusedSuppression.id()) {
        for (index, directive) in directives.iter().enumerate() {
            for rule in &directive.rules {
                if used.contains(&(index, rule.as_str())) {
                    continue;
                }
                // `--select` did not run this rule, so no result says that its directive is unused.
                if !enabled(rule) {
                    continue;
                }
                let name = directive.name;
                let message = format!("tersely: {name} names {rule}, which has no finding here: remove it");
                kept.push(UnusedSuppression.finding(directive.line, 1, message));
            }
        }
    }
    kept.extend(problems);
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::test_finding;

    fn comment(text: &str, marker: &str) -> Comment {
        Comment { text: text.to_string(), marker: marker.to_string(), code: false, after_code: None }
    }

    #[test]
    fn suppressions_and_settle_handle_valid_and_invalid_directives() {
        let mut comments = BTreeMap::new();
        comments.insert(1, comment("tersely: ignore-next-line[Modals, Semicolon] quotes a style guide", "#"));
        comments.insert(3, comment("tersely: off[Modals] quotes a style guide", "#"));
        comments.insert(5, comment("tersely: on", "#"));
        comments.insert(6, comment("tersely: on", "#"));

        let (directives, problems) = suppressions(&comments, comments.keys().copied());
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].line, 6);
        assert_eq!(problems[0].rule, "Suppression");

        let found = vec![
            test_finding(2, "Modals", "modal", 1),
            test_finding(4, "Modals", "modal", 1),
            test_finding(7, "Modals", "modal", 1),
        ];
        let settled = settle(found, &directives, problems, |_| true, true);
        assert!(settled.iter().any(|f| f.line == 7 && f.rule == "Modals"));
        assert!(settled.iter().any(|f| f.line == 1 && f.rule == "UnusedSuppression"));
        assert!(settled.iter().any(|f| f.line == 6 && f.rule == "Suppression"));
    }

    #[test]
    fn applies_checks_the_rule_and_the_covered_lines() {
        let comments = BTreeMap::from([
            (1, comment("tersely: ignore-next-line[Modals] quotes an official guide", "#")),
            (5, comment("tersely: ignore-file[Semicolon] quotes an official guide", "#")),
        ]);
        let (directives, problems) = suppressions(&comments, comments.keys().copied());
        assert_eq!(problems, Vec::new());
        assert!(directives[0].applies("Modals", 2));
        assert!(!directives[0].applies("Modals", 1));
        assert!(!directives[0].applies("Semicolon", 2));
        assert!(directives[1].applies("Semicolon", 1000));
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
            assert!(parse_directive(&bad).is_err(), "expected error for {bad}");
        }
        assert!(parse_directive("tersely: on").is_ok());
        assert!(parse_directive(&format!("tersely: ignore[Modals] {reason}")).is_ok());
    }

    #[test]
    fn settle_respects_use_directives_and_the_rules_that_did_not_run() {
        let comments = BTreeMap::from([
            (1, comment("tersely: off[Modals] quotes an official guide", "#")),
            (2, comment("tersely: ignore[Semicolon] quotes an official guide", "#")),
        ]);
        let (directives, problems) = suppressions(&comments, comments.keys().copied());
        assert_eq!(problems.len(), 1);
        assert!(problems[0].message.contains("no tersely: on"));

        let found = vec![test_finding(2, "Modals", "modal", 1)];
        let judged = settle(found.clone(), &directives, problems.clone(), |_| true, true);
        assert!(judged.iter().any(|f| f.rule == "UnusedSuppression" && f.message.contains("names Semicolon")));
        assert!(judged.iter().any(|f| f.rule == "Suppression"));

        let selected = settle(found.clone(), &directives, problems.clone(), |r| r != "Semicolon", true);
        assert!(!selected.iter().any(|f| f.rule == "UnusedSuppression"));
        assert!(selected.iter().any(|f| f.rule == "Suppression"));

        let no_dir = settle(found, &directives, problems, |_| true, false);
        assert_eq!(no_dir.len(), 1);
        assert_eq!(no_dir[0].rule, "Modals");
    }

    #[test]
    fn a_directive_comment_of_reststructuredtext_is_a_directive() {
        let mut view = ProseMap::default();
        view.html.insert(3, ".. tersely: off[Modals] quotes a guide".to_string());
        view.html.insert(5, ".. other: off".to_string());
        let found = directive_comments(&view);
        assert_eq!(found.keys().copied().collect::<Vec<_>>(), [3]);
    }
}
