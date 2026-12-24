// SPDX-License-Identifier: MIT
//! This module parses the suppression directives of Tersely, such as `tersely-ignore[modals]: <reason>`.
//! It also applies the directives to findings.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::{Range, RangeInclusive};
use std::sync::LazyLock;

use regex::Regex;

use crate::outcome::diagnostic::Finding;
use crate::parse::{Directive as RawDirective, JUDGMENT_RULES};
use crate::rules::{Rule, Suppression, UnusedSuppression, is_rule_id, is_suppressible};
use crate::text::position::{ByteInLine, CharColumn, LineNumber};
use crate::text::words::has_three_alphabetic_words;

/// Removes trailing inline directives from `lines` using the byte ranges recorded by the parse layer.
/// Any block comment closer after the directive remains outside that range and stays on the line.
/// If no directive records a trailing range, the lines stay borrowed.
#[must_use]
pub(crate) fn strip_inline_directives<'a>(directives: &[RawDirective], lines: &'a [String]) -> Cow<'a, [String]> {
    let mut range_by_line: HashMap<LineNumber, Range<ByteInLine>> = HashMap::new();
    for directive in directives {
        if let Some(range) = directive.trailing_range() {
            range_by_line
                .entry(directive.number)
                .and_modify(|existing| {
                    existing.start = existing.start.min(range.start);
                    existing.end = existing.end.max(range.end);
                })
                .or_insert(range);
        }
    }
    if range_by_line.is_empty() {
        return Cow::Borrowed(lines);
    }
    Cow::Owned(
        lines
            .iter()
            .enumerate()
            .map(|(line_index, line)| {
                let Some(range) = range_by_line.get(&LineNumber::of_index(line_index)) else {
                    return line.clone();
                };
                let (start, end) = (range.start.get(), range.end.get());
                match (line.get(..start), line.get(end..)) {
                    (Some(before), Some(after)) => format!("{before}{after}"),
                    _ => line.clone(),
                }
            })
            .collect(),
    )
}

/// This is the kind of a directive, the word after `tersely-`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DirectiveKind {
    Ignore,
    IgnoreNextLine,
    IgnoreFile,
    Off,
    On,
    Not,
}

impl DirectiveKind {
    const ALL: [Self; 6] = [Self::Ignore, Self::IgnoreNextLine, Self::IgnoreFile, Self::Off, Self::On, Self::Not];

    fn name(self) -> &'static str {
        match self {
            Self::Ignore => "ignore",
            Self::IgnoreNextLine => "ignore-next-line",
            Self::IgnoreFile => "ignore-file",
            Self::Off => "off",
            Self::On => "on",
            Self::Not => "not",
        }
    }

    fn parse(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == word)
    }
}

/// This matches a directive in its form `tersely-KIND[RULES]: REASON`.
/// The rule list and the reason can be absent.
static DIRECTIVE_FORM_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(
        r"\Atersely-(?P<kind>[a-z]+(?:-[a-z]+)*)\s*(?:\[(?P<rules>[^\]]*)\])?\s*(?P<colon>:)?\s*(?P<reason>.*?)\s*\z",
    )
});

/// These are the lines that a directive covers.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Cover {
    Line(LineNumber),
    Range(RangeInclusive<LineNumber>),
    File,
}

impl Cover {
    fn contains(&self, number: LineNumber) -> bool {
        match self {
            Self::Line(covered) => *covered == number,
            Self::Range(range) => range.contains(&number),
            Self::File => true,
        }
    }
}

/// This is a valid suppression directive with the lines that it covers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Directive {
    number: LineNumber,
    /// The messages about the directive use its word.
    name: &'static str,
    rules: BTreeSet<String>,
    cover: Cover,
    /// This is true for `tersely-not`, which disables judgments and suppresses no finding.
    /// If the rule list of `tersely-not` is empty, the directive disables every judgment.
    is_judgment: bool,
}

impl Directive {
    /// Reports whether this directive suppresses the findings of `rule` on the line `number`.
    pub(crate) fn applies(&self, rule: &str, number: LineNumber) -> bool {
        !self.is_judgment && self.rules.contains(rule) && self.cover.contains(number)
    }
}

/// This struct pairs the valid directives of a file with any `suppression` findings for invalid directives.
pub(crate) struct ParsedSuppressions {
    pub(crate) directives: Vec<Directive>,
    pub(crate) problems: Vec<Finding>,
}

/// This struct records an unclosed `tersely-off` or `tersely-not` directive waiting for a matching `tersely-on`.
struct OpenDirective {
    start_number: LineNumber,
    rules: BTreeSet<String>,
}

/// This is a directive that passed the checks of its form.
struct ParsedDirective<'a> {
    kind: DirectiveKind,
    rules: Vec<&'a str>,
}

/// This is the message about what is wrong with a directive.
#[derive(Debug)]
struct DirectiveError(String);

impl DirectiveError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

/// Parses the directive in `text`, which starts at the word `tersely`, or returns what is wrong with the directive.
fn parse_directive(text: &str) -> Result<ParsedDirective<'_>, DirectiveError> {
    let names =
        || DirectiveKind::ALL.iter().map(|kind| format!("tersely-{}", kind.name())).collect::<Vec<_>>().join(", ");
    let unknown = || DirectiveError(format!("an unknown Tersely directive: use {}", names()));
    let form = DIRECTIVE_FORM_REGEX.captures(text).ok_or_else(unknown)?;
    let kind = DirectiveKind::parse(form.name("kind").map_or("", |matched| matched.as_str())).ok_or_else(unknown)?;
    let rules = form.name("rules").map(|matched| matched.as_str());
    let has_colon = form.name("colon").is_some();
    let reason = form.name("reason").map_or("", |matched| matched.as_str());
    let name = kind.name();
    if kind == DirectiveKind::On {
        if rules.is_some() || has_colon || !reason.is_empty() {
            return Err(DirectiveError::new("tersely-on accepts no rule list and no reason"));
        }
        return Ok(ParsedDirective { kind, rules: Vec::new() });
    }
    if kind == DirectiveKind::Not {
        let mut judgment_rules = Vec::new();
        for item in rules.into_iter().flat_map(|rules| rules.split(',')) {
            let item = item.trim();
            if !JUDGMENT_RULES.contains(&item) {
                let names = JUDGMENT_RULES.join(" or ");
                return Err(DirectiveError::new(format!(
                    "tersely-not names \"{item}\", which reports no judgment: name {names}, or no rule to disable every judgment"
                )));
            }
            judgment_rules.push(item);
        }
        if !has_colon || !has_three_alphabetic_words(reason) {
            return Err(DirectiveError::new("tersely-not needs a colon and a reason of at least three words after it"));
        }
        return Ok(ParsedDirective { kind, rules: judgment_rules });
    }
    let rules_text = rules.filter(|rules| !rules.trim().is_empty());
    let Some(rules_text) = rules_text else {
        return Err(DirectiveError::new(format!(
            "tersely-{name} needs a rule list in brackets, such as tersely-{name}[modals]"
        )));
    };
    let mut rules = Vec::new();
    for item in rules_text.split(',') {
        let item = item.trim();
        if !is_rule_id(item) {
            return Err(DirectiveError::new(format!(
                "tersely-{name} names \"{item}\", which is not a rule ID: see `tersely rules`"
            )));
        }
        if !is_suppressible(item) {
            return Err(DirectiveError::new(format!("a finding of \"{item}\" cannot be suppressed")));
        }
        rules.push(item);
    }
    if !has_colon && !reason.is_empty() {
        return Err(DirectiveError::new(format!(
            "tersely-{name} needs a colon before its reason, as in tersely-{name}[{rules_text}]: <reason>"
        )));
    }
    if !has_three_alphabetic_words(reason) {
        return Err(DirectiveError::new(format!(
            "tersely-{name} needs a reason of at least three words after a colon"
        )));
    }
    Ok(ParsedDirective { kind, rules })
}

/// Parses `raw_directives`, which the parse layer found in a file, into valid `Directive` entries and `suppression`
/// findings.
pub(crate) fn suppressions(raw_directives: &[RawDirective]) -> ParsedSuppressions {
    let mut directives = Vec::new();
    let mut problems = Vec::new();
    let mut open_offs: Vec<OpenDirective> = Vec::new();
    let mut open_nots: Vec<OpenDirective> = Vec::new();

    let mut ordered: Vec<&RawDirective> = raw_directives.iter().collect();
    // The parse layer appends the directives of each group of comments in several passes.
    // Examples are the pass over the prose and the pass over the markup of the doc format.
    // So the list is not in line order.
    // The pairs of `tersely-off` and `tersely-on` need the order of the lines.
    ordered.sort_by_key(|directive| directive.number);
    for raw_directive in ordered {
        let number = raw_directive.number;
        let parsed = match parse_directive(&raw_directive.text) {
            Ok(parsed) => parsed,
            Err(DirectiveError(message)) => {
                problems.push(Suppression.finding(number, CharColumn::FIRST, message));
                continue;
            }
        };
        let rules: BTreeSet<String> = parsed.rules.into_iter().map(str::to_string).collect();
        let name = parsed.kind.name();
        let cover = match parsed.kind {
            DirectiveKind::Ignore => Cover::Line(number),
            // The directive covers its own line too, on which its reason is prose.
            DirectiveKind::IgnoreNextLine => Cover::Range(number..=number.next()),
            DirectiveKind::IgnoreFile => Cover::File,
            DirectiveKind::Off => {
                open_offs.push(OpenDirective { start_number: number, rules });
                continue;
            }
            DirectiveKind::Not => {
                open_nots.push(OpenDirective { start_number: number, rules });
                continue;
            }
            DirectiveKind::On => {
                if open_offs.is_empty() && open_nots.is_empty() {
                    problems.push(Suppression.finding(
                        number,
                        CharColumn::FIRST,
                        "tersely-on has no tersely-off or tersely-not before it",
                    ));
                }
                let closed =
                    open_offs.drain(..).map(|open| (open, false)).chain(open_nots.drain(..).map(|open| (open, true)));
                for (open, is_judgment) in closed {
                    let name = if is_judgment { DirectiveKind::Not.name() } else { DirectiveKind::Off.name() };
                    directives.push(Directive {
                        number: open.start_number,
                        name,
                        rules: open.rules,
                        cover: Cover::Range(open.start_number..=number),
                        is_judgment,
                    });
                }
                continue;
            }
        };
        directives.push(Directive { number, name, rules, cover, is_judgment: false });
    }
    for open in open_offs {
        problems.push(Suppression.finding(
            open.start_number,
            CharColumn::FIRST,
            "tersely-off has no tersely-on before the end of the file",
        ));
    }
    for open in open_nots {
        problems.push(Suppression.finding(
            open.start_number,
            CharColumn::FIRST,
            "tersely-not has no tersely-on before the end of the file",
        ));
    }
    ParsedSuppressions { directives, problems }
}

/// Returns the message about the `tersely-not` directive `directive` if it disabled no judgment in its range.
/// `overridden_judgments` records the judgments that it disabled.
/// For a list of rules, the message names each rule of the list that disabled no judgment.
fn unused_not_message(
    directive: &Directive,
    overridden_judgments: &BTreeMap<LineNumber, BTreeSet<&str>>,
) -> Option<String> {
    let Cover::Range(range) = &directive.cover else {
        return None;
    };
    let overridden_rules: BTreeSet<&str> =
        overridden_judgments.range(range.clone()).flat_map(|(_, rules)| rules.iter().copied()).collect();
    if directive.rules.is_empty() {
        return overridden_rules.is_empty().then(|| "tersely-not disables no judgment here: remove it".to_string());
    }
    let unused_rules: Vec<&str> =
        directive.rules.iter().map(String::as_str).filter(|rule| !overridden_rules.contains(rule)).collect();
    (!unused_rules.is_empty())
        .then(|| format!("tersely-not names {}, which disables no judgment here: remove it", unused_rules.join(", ")))
}

/// Applies `directives` and `enabled` to `findings`, appending `unused-suppression` findings and `problems`.
/// `overridden_judgments` contains, for each line where a `tersely-not` disabled a judgment, the rule of that judgment,
/// so a `tersely-not` that disabled none is unused.
pub(crate) fn settle<F: Fn(&str) -> bool>(
    findings: Vec<Finding>,
    directives: &[Directive],
    problems: Vec<Finding>,
    enabled: F,
    use_directives: bool,
    overridden_judgments: &BTreeMap<LineNumber, BTreeSet<&str>>,
) -> Vec<Finding> {
    let findings: Vec<Finding> = findings.into_iter().filter(|finding| enabled(finding.rule_id)).collect();
    if !use_directives {
        return findings;
    }
    // An index by line lowers the cost below the count of findings times the count of directives.
    let mut directive_indices_by_line: HashMap<LineNumber, Vec<usize>> = HashMap::new();
    let mut wide_directive_indices: Vec<usize> = Vec::new();
    for (index, directive) in directives.iter().enumerate() {
        match directive.cover {
            Cover::Line(number) => directive_indices_by_line.entry(number).or_default().push(index),
            Cover::Range(_) | Cover::File => wide_directive_indices.push(index),
        }
    }
    let mut used_rules: HashSet<(usize, &str)> = HashSet::new();
    let mut remaining_findings = Vec::new();
    for finding in findings {
        let mut is_suppressed = false;
        for &index in directive_indices_by_line.get(&finding.line).into_iter().flatten().chain(&wide_directive_indices)
        {
            let directive = &directives[index];
            if directive.applies(finding.rule_id, finding.line) {
                used_rules.insert((index, directive.rules.get(finding.rule_id).map_or("", String::as_str)));
                is_suppressed = true;
            }
        }
        if !is_suppressed {
            remaining_findings.push(finding);
        }
    }
    if enabled(UnusedSuppression.id()) {
        for directive in directives.iter().filter(|directive| directive.is_judgment) {
            if let Some(message) = unused_not_message(directive, overridden_judgments) {
                remaining_findings.push(UnusedSuppression.finding(directive.number, CharColumn::FIRST, message));
            }
        }
        for (index, directive) in directives.iter().enumerate().filter(|(_, directive)| !directive.is_judgment) {
            for rule in &directive.rules {
                if used_rules.contains(&(index, rule.as_str())) {
                    continue;
                }
                // `--select` did not run this rule, so no result says that its directive is unused.
                if !enabled(rule) {
                    continue;
                }
                let name = directive.name;
                let message = format!("tersely-{name} names {rule}, which has no finding here: remove it");
                remaining_findings.push(UnusedSuppression.finding(directive.number, CharColumn::FIRST, message));
            }
        }
    }
    remaining_findings.extend(problems);
    remaining_findings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::test_finding;

    /// Returns the directive on the line `number` whose comment text is `text`, which starts with `tersely`.
    fn directive(number: usize, text: &str) -> RawDirective {
        RawDirective::standalone(LineNumber::new(number), text.trim().to_string())
    }

    fn parse_full(text: &str) -> Result<ParsedDirective<'_>, DirectiveError> {
        parse_directive(text)
    }

    #[test]
    fn suppressions_and_settle_handle_valid_and_invalid_directives() {
        let raw_directives = [
            directive(1, "tersely-ignore-next-line[modals, semicolon]: quotes a style guide."),
            directive(3, "tersely-off[modals]: quotes a style guide."),
            directive(5, "tersely-on"),
            directive(6, "tersely-on"),
        ];

        let ParsedSuppressions { directives, problems } = suppressions(&raw_directives);
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].line.get(), 6);
        assert_eq!(problems[0].rule_id, "suppression");

        let findings = vec![
            test_finding(2, "modals", "modal", 1),
            test_finding(4, "modals", "modal", 1),
            test_finding(7, "modals", "modal", 1),
        ];
        let settled = settle(findings, &directives, problems, |_| true, true, &BTreeMap::new());
        assert!(settled.iter().any(|finding| finding.line.get() == 7 && finding.rule_id == "modals"));
        assert!(settled.iter().any(|finding| finding.line.get() == 1 && finding.rule_id == "unused-suppression"));
        assert!(settled.iter().any(|finding| finding.line.get() == 6 && finding.rule_id == "suppression"));
    }

    #[test]
    fn applies_checks_the_rule_and_the_covered_lines() {
        let raw_directives = [
            directive(1, "tersely-ignore-next-line[modals]: quotes an official guide."),
            directive(5, "tersely-ignore-file[semicolon]: quotes an official guide."),
        ];
        let ParsedSuppressions { directives, problems } = suppressions(&raw_directives);
        assert_eq!(problems, Vec::new());
        // The directive covers its own line too, where its reason is prose.
        assert!(directives[0].applies("modals", LineNumber::new(1)));
        assert!(directives[0].applies("modals", LineNumber::new(2)));
        assert!(!directives[0].applies("modals", LineNumber::new(3)));
        assert!(!directives[0].applies("semicolon", LineNumber::new(2)));
        assert!(directives[1].applies("semicolon", LineNumber::new(1000)));
    }

    #[test]
    fn directive_error_rejects_all_invalid_forms() {
        let reason = "the sample quotes a style guide";
        for bad in [
            format!("tersely-ignore[]: {reason}."),
            format!("tersely-ignore: {reason}."),
            format!("tersely-ignore[modals,]: {reason}."),
            format!("tersely-ignore[NoSuchRule]: {reason}."),
            "tersely-ignore[modals]".to_string(),
            "tersely-ignore[modals]: two words.".to_string(),
            format!("tersely-ignore[suppression]: {reason}."),
            "tersely-on[modals] because of sample".to_string(),
            "tersely-on extra words here".to_string(),
            format!("tersely-ignore[modals] {reason}"),
            "tersely-on: no reason here".to_string(),
        ] {
            assert!(parse_full(&bad).is_err(), "expected error for {bad}");
        }
        assert!(parse_full("tersely-on").is_ok());
        assert!(parse_full(&format!("tersely-ignore[modals]: {reason}.")).is_ok());
    }

    #[test]
    fn a_not_directive_names_only_the_rules_of_the_judgment_and_ends_at_on() {
        let reason = "the indent continues a sentence";
        assert!(parse_full(&format!("tersely-not[aligned, banner]: {reason}.")).is_ok());
        assert!(parse_full(&format!("tersely-not: {reason}.")).is_ok());
        for bad in
            [format!("tersely-not[modals]: {reason}."), "tersely-not[aligned]".to_string(), "tersely-not".to_string()]
        {
            assert!(parse_full(&bad).is_err(), "expected error for {bad}");
        }
        let raw_directives = [directive(1, &format!("tersely-not[aligned]: {reason}.")), directive(4, "tersely-on")];
        let ParsedSuppressions { directives, problems } = suppressions(&raw_directives);
        assert_eq!(problems, Vec::new());
        assert!(!directives[0].applies("aligned", LineNumber::new(2)));
        let parsed = suppressions(&[directive(1, &format!("tersely-not: {reason}."))]);
        assert!(parsed.problems[0].message.contains("tersely-not has no tersely-on"));
    }

    #[test]
    fn a_not_directive_that_turns_off_no_judgment_is_unused() {
        let reason = "the indent continues a sentence";
        let raw_directives = [
            directive(1, &format!("tersely-not[aligned, banner]: {reason}.")),
            directive(3, "tersely-on"),
            directive(4, &format!("tersely-not: {reason}.")),
            directive(6, "tersely-on"),
        ];
        let ParsedSuppressions { directives, problems } = suppressions(&raw_directives);
        let overridden = BTreeMap::from([(LineNumber::new(2), BTreeSet::from(["aligned"]))]);
        let settled = settle(Vec::new(), &directives, problems, |_| true, true, &overridden);
        let messages: Vec<(usize, String)> =
            settled.iter().map(|finding| (finding.line.get(), finding.message.to_string())).collect();
        assert_eq!(
            messages,
            [
                (1, "tersely-not names banner, which disables no judgment here: remove it".to_string()),
                (4, "tersely-not disables no judgment here: remove it".to_string()),
            ]
        );
    }

    #[test]
    fn a_reason_after_a_rule_list_needs_a_colon() {
        let message = |text: &str| parse_full(text).err().map(|DirectiveError(message)| message).unwrap_or_default();
        assert!(message("tersely-ignore[modals] quotes a style guide").contains("needs a colon before its reason"));
    }

    #[test]
    fn strip_inline_directives_removes_recorded_ranges_and_retains_surrounding_text() {
        use crate::parse::DirectivePlacement;

        let lines = vec![
            " * Text. <!-- tersely-ignore[modals]: quotes a style guide. --> */".to_string(),
            " * Text. <!-- tersely-ignore[modals]: quotes a style guide. -->".to_string(),
            "Text. <!-- tersely-ignore[modals]: quotes a style guide. --> */".to_string(),
            "/// Text. <!-- tersely-ignore[modals]: quotes a style guide. --> \\".to_string(),
        ];
        let directives = [
            RawDirective {
                number: LineNumber::new(1),
                text: "tersely-ignore[modals]: quotes a style guide.".to_string(),
                placement: DirectivePlacement::Inline { trailing_range: Some(ByteInLine::new(8)..ByteInLine::new(63)) },
            },
            RawDirective {
                number: LineNumber::new(2),
                text: "tersely-ignore[modals]: quotes a style guide.".to_string(),
                placement: DirectivePlacement::Inline { trailing_range: Some(ByteInLine::new(8)..ByteInLine::new(63)) },
            },
            RawDirective {
                number: LineNumber::new(3),
                text: "tersely-ignore[modals]: quotes a style guide.".to_string(),
                placement: DirectivePlacement::Inline { trailing_range: None },
            },
            RawDirective {
                number: LineNumber::new(4),
                text: "tersely-ignore[modals]: quotes a style guide.".to_string(),
                placement: DirectivePlacement::Inline { trailing_range: Some(ByteInLine::new(9)..ByteInLine::new(66)) },
            },
        ];
        let stripped_lines = strip_inline_directives(&directives, &lines);
        assert_eq!(stripped_lines[0], " * Text. */");
        assert_eq!(stripped_lines[1], " * Text.");
        // A directive with no trailing range leaves its line intact.
        assert_eq!(stripped_lines[2], lines[2]);
        assert_eq!(stripped_lines[3], "/// Text.");
    }

    #[test]
    fn settle_respects_use_directives_and_the_rules_that_did_not_run() {
        let raw_directives = [
            directive(1, "tersely-off[modals]: quotes an official guide."),
            directive(2, "tersely-ignore[semicolon]: quotes an official guide."),
        ];
        let ParsedSuppressions { directives, problems } = suppressions(&raw_directives);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].message.contains("no tersely-on"));

        let findings = vec![test_finding(2, "modals", "modal", 1)];
        let judged = settle(findings.clone(), &directives, problems.clone(), |_| true, true, &BTreeMap::new());
        assert!(
            judged
                .iter()
                .any(|finding| finding.rule_id == "unused-suppression" && finding.message.contains("names semicolon"))
        );
        assert!(judged.iter().any(|finding| finding.rule_id == "suppression"));

        let selected =
            settle(findings.clone(), &directives, problems.clone(), |rule| rule != "semicolon", true, &BTreeMap::new());
        assert!(!selected.iter().any(|finding| finding.rule_id == "unused-suppression"));
        assert!(selected.iter().any(|finding| finding.rule_id == "suppression"));

        let without_directives = settle(findings, &directives, problems, |_| true, false, &BTreeMap::new());
        assert_eq!(without_directives.len(), 1);
        assert_eq!(without_directives[0].rule_id, "modals");
    }

    #[test]
    fn the_width_of_a_line_excludes_a_directive_after_its_prose() {
        use crate::parse::DirectivePlacement;

        let lines =
            vec!["Text. <!-- tersely-ignore[modals]: a quote. -->".to_string(), "<!-- tersely-on -->".to_string()];
        let raw_directives = [
            RawDirective {
                number: LineNumber::FIRST,
                text: "tersely-ignore[modals]: a quote.".to_string(),
                placement: DirectivePlacement::Inline { trailing_range: Some(ByteInLine::new(5)..ByteInLine::new(47)) },
            },
            directive(2, "tersely-on"),
        ];
        assert_eq!(strip_inline_directives(&raw_directives, &lines)[0], "Text.");
    }
}
