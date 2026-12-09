// SPDX-License-Identifier: MIT
//! The rules of prose.
//!
//! A rule is a static of the type `Rule`, which its own module in `files/` holds.
//! It is a `Meta` and a `Matcher`.
//! The `Meta` holds the message, the level and the examples.
//! The `Matcher` finds the hits of the rule in the text of a unit.
//! The rule `Terms` comes from the `[terms]` of the configuration.
//! A matcher builds what it needs once for the process, at the first unit that it reads, and `Terms` once for each
//! table of terms.
//!
//! The expressions of the regex matcher run on `fancy-regex`.
//! The classes of Rust differ from RE2, on which the first versions of the rules ran.
//! By default `\w`, `\d`, `\s` and `\b` read Unicode, and `(?i)` folds the case of every script.
//! A rule with `ascii: true` reads ASCII as RE2 did.
//! It compiles in a tenth of the time, and it finds a phrase that a Korean particle follows, such as `leave out을`.
//! With `ignore_case`, such a rule reads the text and its expressions in lowercase ASCII.
//! That compiles in half the time of expressions that fold the case.
//! A rule that needs a Unicode class, a bare `.` or a negated class keeps Unicode.
//! A rule is right when its examples pass, and an example shows each difference that matters.

mod class;
mod engine;
mod files;
mod phrases;
mod rule;
mod terms;
mod unit;
mod verb_particle;

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use rayon::prelude::*;

use crate::diagnostic::Severity;
use crate::document::Span;
use crate::error::Result;
use crate::prose::Scope;

pub(crate) use files::ALL as RULES;
use rule::Hit;
pub(crate) use rule::Rule;
use terms::TermsRule;
pub(crate) use terms::alias_map;
use unit::UnitText;

/// The name of the rule that the `[terms]` of the configuration define.
pub(crate) use crate::assets::TERMS;

/// The description of the rule `Terms`, which has no file.
pub(crate) const TERMS_DESCRIPTION: &str = "A name that the project replaces with its own term.";

/// The kind that `tersely rules` shows for the rule `Terms`.
pub(crate) const TERMS_KIND: &str = "regex";

/// One finding of a rule in the text of a unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RuleMatch {
    /// The name that the findings of the rule show.
    pub(crate) rule: &'static str,
    pub(crate) severity: Severity,
    /// The bytes of the text that the finding covers.
    pub(crate) span: Span,
    pub(crate) message: String,
    /// The text that replaces the span: the term of a name that `[terms]` replaces.
    pub(crate) replacement: Option<String>,
}

/// Returns the rules of `files/` in the order of their names, and builds their matchers on all cores at the first call.
///
/// The build runs on all cores, because one process pays for it at the first unit.
/// Two threads that call it at once can both run the build, and a matcher builds once.
/// A lock around the build stops a worker of the pool that the build needs.
fn builtin() -> &'static [&'static Rule] {
    static PREPARED: AtomicBool = AtomicBool::new(false);
    if !PREPARED.load(Ordering::Acquire) {
        RULES.par_iter().for_each(|rule| rule.matcher.prepare());
        PREPARED.store(true, Ordering::Release);
    }
    RULES
}

/// The tables of `[terms]` that the process has compiled.
static TERMS_CACHE: LazyLock<Mutex<HashMap<TermsTable, Option<Arc<TermsRule>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// The `[terms]` table of the configuration: each term with the names that the project replaces by it.
type TermsTable = BTreeMap<String, Vec<String>>;

/// The rules that check a text: the rules of `files/`, and `Terms` for one `[terms]` table.
#[derive(Clone)]
pub(crate) struct Rules {
    terms: Option<Arc<TermsRule>>,
}

impl Rules {
    /// Returns the rules for `terms`, the `[terms]` table that maps each term to the names that the project replaces.
    ///
    /// Each rule of `files/` compiles once for the process, at the first unit that it reads.
    /// The rule `Terms` compiles once for each table.
    pub(crate) fn new(terms: &TermsTable) -> Result<Self> {
        let mut cache = TERMS_CACHE.lock().unwrap_or_else(PoisonError::into_inner);
        let terms = if let Some(rule) = cache.get(terms) {
            rule.clone()
        } else {
            let rule = TermsRule::new(terms)?.map(Arc::new);
            cache.insert(terms.clone(), rule.clone());
            rule
        };
        Ok(Self { terms })
    }

    /// Returns the findings in `text`, which is the text of a unit of the kind `scope`, in the order of their starts.
    ///
    /// A rule reads the text where its scope says.
    /// A matcher that reads sentences reads the `sentences`, or the whole text as one sentence where the caller gives
    /// none.
    /// Two findings of one rule at one start are one finding.
    pub(crate) fn check(&self, text: &str, scope: Scope, sentences: &[Span]) -> Vec<RuleMatch> {
        let unit = UnitText::new(text, scope, sentences);
        let mut found = Vec::new();
        let mut hits: Vec<Hit> = Vec::new();
        for rule in builtin().iter().filter(|rule| rule.meta.reads.reads(unit.scope)) {
            hits.clear();
            rule.matcher.find(&unit, &mut hits);
            for hit in &hits {
                let matched = hit.arg.as_deref().unwrap_or_else(|| text.get(hit.start..hit.end).unwrap_or_default());
                let mut message = rule.meta.message.replacen("%s", &one_line(matched), 1);
                if let Some(hint) = hit.hint {
                    message = message.replacen("%s", hint, 1);
                }
                found.push(RuleMatch {
                    rule: rule.reports_as(),
                    severity: rule.meta.level,
                    span: Span::new(hit.start, hit.end),
                    message,
                    replacement: None,
                });
            }
        }
        if let Some(terms) = &self.terms {
            for matched in terms.find(text) {
                found.push(RuleMatch {
                    rule: TERMS,
                    severity: Severity::Warning,
                    span: Span::new(matched.range.0, matched.range.1),
                    message: matched.message,
                    replacement: Some(matched.replacement),
                });
            }
        }
        found.sort_by(|a, b| (a.span.start, a.rule).cmp(&(b.span.start, b.rule)));
        found.dedup_by(|b, a| a.span.start == b.span.start && a.rule == b.rule);
        found
    }
}

/// Returns `text` with each run of white space, a line break included, as one space.
/// So a message stays on one line.
pub(crate) fn one_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(ch);
            space = false;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::markdown_segment;
    use crate::prose::markdown::Markdown;
    use crate::prose::read_segments;
    use engine::{Class, Compiled, Kind, RegexMatcher, RegexSpec, build};

    type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

    /// Returns the matchers that are regular expressions, with the rules that hold them.
    fn regex_rules() -> Vec<(&'static Rule, &'static RegexMatcher)> {
        RULES.iter().filter_map(|rule| rule.matcher.as_regex().map(|matcher| (*rule, matcher))).collect()
    }

    /// Returns the hits of `rule` in the text of an example, as byte ranges.
    fn hits_of(rule: &Rule, example: &str) -> Vec<(usize, usize)> {
        let (scope, text, sentences) = read_example(example);
        let unit = UnitText::new(&text, scope, &sentences);
        let mut hits = Vec::new();
        rule.matcher.find(&unit, &mut hits);
        hits.iter().map(|hit| (hit.start, hit.end)).collect()
    }

    fn compile(spec: &RegexSpec) -> Result<Compiled> {
        Compiled::compile(spec, true)
    }

    fn plain() -> Result<Rules> {
        Rules::new(&BTreeMap::new())
    }

    fn whole(text: &str) -> Vec<Span> {
        vec![Span::new(0, text.len())]
    }

    /// A regex matcher of the existence kind without tokens, from which the tests make their matchers.
    const BLANK: RegexSpec = RegexSpec {
        kind: Kind::Existence,
        ascii: false,
        ignore_case: false,
        tokens: &[],
        exceptions: &[],
        classes: &[],
    };

    /// Returns the scope, the text and the sentences that a rule reads in the Markdown line `example`.
    ///
    /// The examples are lines of Markdown, and a rule reads the text of a block, which the Markdown format and the
    /// reader of sentences give.
    /// In that text each byte of inline code and of an autolink is a `*`.
    fn read_example(example: &str) -> (Scope, String, Vec<Span>) {
        let view = read_segments(&Markdown::file(), &[markdown_segment([example])]);
        match view.units.into_iter().next() {
            Some(unit) => (unit.scope, unit.text, unit.sentences),
            None => (Scope::Paragraph, example.to_string(), Vec::new()),
        }
    }

    /// Returns the lines of the Markdown files of the documentation of the repository.
    fn documentation_lines() -> std::io::Result<Vec<String>> {
        fn walk(path: &std::path::Path, lines: &mut Vec<String>) -> std::io::Result<()> {
            if path.is_dir() {
                for entry in std::fs::read_dir(path)? {
                    walk(&entry?.path(), lines)?;
                }
            } else if path.extension().is_some_and(|extension| extension == "md") {
                lines.extend(std::fs::read_to_string(path)?.lines().map(str::to_string));
            }
            Ok(())
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut lines = Vec::new();
        for name in ["docs", "ai", "README.md", "CONTRIBUTING.md", "AGENTS.md"] {
            walk(&root.join(name), &mut lines)?;
        }
        Ok(lines)
    }

    #[test]
    fn lowercase_text_and_expressions_find_what_the_folding_expressions_find() -> TestResult {
        let mut texts = documentation_lines()?;
        for rule in RULES {
            for example in rule.meta.examples.positive.iter().chain(rule.meta.examples.negative) {
                texts.push(read_example(example).1);
                texts.push(format!("THEN {} Then {}.", example.to_uppercase(), example));
            }
        }
        assert!(texts.len() > 3000);
        let ranges = |regex: &fancy_regex::Regex, text: &str| -> Vec<(usize, usize)> {
            regex
                .find_iter(text)
                .filter_map(std::result::Result::ok)
                .map(|found| (found.start(), found.end()))
                .collect()
        };
        for (_, matcher) in
            regex_rules().into_iter().filter(|(_, matcher)| matcher.spec().ignore_case && matcher.spec().ascii)
        {
            let spec = matcher.spec();
            let exceptions = (!spec.exceptions.is_empty()).then(|| format!(r"\b(?:{})\b", spec.exceptions.join("|")));
            for pattern in spec.tokens.iter().copied().chain(exceptions.as_deref()) {
                let folding = build(pattern, true, true, true)?;
                let lowercase = build(&engine::lowercase_pattern(pattern), false, true, true)?;
                for text in &texts {
                    assert_eq!(
                        ranges(&folding, text),
                        ranges(&lowercase, &text.to_ascii_lowercase()),
                        "{pattern:?} in {text:?}"
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn lowercasing_an_expression_keeps_escapes_group_names_and_flags() {
        let lowered = engine::lowercase_pattern;
        assert_eq!(lowered(r"\bThis\s+(?P<Participle>\w+)\S\W"), r"\bthis\s+(?P<Participle>\w+)\S\W");
        assert_eq!(lowered(r"(?<name>A)(?<!B)(?<=C)(?=D)(?!E)"), r"(?<name>a)(?<!b)(?<=c)(?=d)(?!e)");
        assert_eq!(lowered(r"(?U:A)(?-i:B)\p{Lu}\x{4A}[A-Z]"), r"(?U:a)(?-i:b)\p{Lu}\x{4A}[a-z]");
        assert_eq!(lowered("É\\"), "É\\");
    }

    #[test]
    fn the_seek_filter_finds_what_the_search_without_it_finds() -> TestResult {
        let mut texts = documentation_lines()?;
        for rule in RULES {
            for example in rule.meta.examples.positive.iter().chain(rule.meta.examples.negative) {
                texts.push(read_example(example).1);
                texts.push(format!("Then the {example} Then {example}."));
            }
        }
        assert!(texts.len() > 3000);
        for (rule, matcher) in regex_rules() {
            let unfiltered = Compiled::compile(matcher.spec(), false)?;
            for text in &texts {
                assert_eq!(matcher.compiled().find(text), unfiltered.find(text), "{}: {text:?}", rule.meta.name);
            }
        }
        Ok(())
    }

    #[test]
    fn the_files_define_the_thirty_two_rules_and_two_report_as_passive_voice() -> TestResult {
        let all = RULES;
        assert_eq!(all.len(), 32);
        let names: Vec<&str> = all.iter().map(|rule| rule.meta.name).collect();
        assert!(names.windows(2).all(|pair| pair[0] < pair[1]), "the files are not in the order of their names");
        let passive: Vec<&str> =
            all.iter().filter(|rule| rule.reports_as() == "PassiveVoice").map(|rule| rule.meta.name).collect();
        assert_eq!(passive, ["PassiveGet", "PassiveVoice"]);
        // The compiler checks that `reports_as` is a `Rule`, and this checks that the list holds it and that it reports
        // under its own name.
        for rule in all {
            if let Some(other) = rule.meta.reports_as {
                assert!(
                    all.iter().any(|known| known.meta.name == other.meta.name),
                    "{} reports as no rule",
                    rule.meta.name
                );
                assert!(
                    other.meta.reports_as.is_none(),
                    "{} reports as a rule that reports as another",
                    rule.meta.name
                );
            }
        }
        assert!(all.iter().all(|rule| !rule.meta.description.is_empty() && !rule.meta.notes.is_empty()));
        // Each module of `files/` has the name of its rule in snake case.
        let snake = |name: &str| {
            name.char_indices().fold(String::new(), |mut out, (index, ch)| {
                if ch.is_uppercase() && index > 0 {
                    out.push('_');
                }
                out.extend(ch.to_lowercase());
                out
            })
        };
        let mut modules = Vec::new();
        for entry in std::fs::read_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/prose/rules/files"))?
        {
            let path = entry?.path();
            let stem = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default().to_string();
            assert!(path.extension().is_some_and(|extension| extension == "rs"), "{path:?} is no module");
            if stem != "mod" {
                modules.push(stem);
            }
        }
        modules.sort();
        assert_eq!(modules, all.iter().map(|rule| snake(rule.meta.name)).collect::<Vec<_>>());
        Ok(())
    }

    #[test]
    fn each_rule_reports_the_positive_examples_of_its_module_and_none_of_the_negative() {
        for rule in RULES {
            let name = rule.meta.name;
            assert!(!rule.meta.examples.positive.is_empty(), "{name} has no positive example");
            assert!(!rule.meta.examples.negative.is_empty(), "{name} has no negative example");
            for example in rule.meta.examples.positive {
                assert!(!hits_of(rule, example).is_empty(), "{name} reads nothing in {example:?}");
            }
            for example in rule.meta.examples.negative {
                assert_eq!(hits_of(rule, example), [], "{name} reads {example:?}");
            }
        }
    }

    #[test]
    fn the_rules_report_each_positive_example_under_their_name_in_the_scope_that_they_read() -> TestResult {
        let rules = plain()?;
        for rule in RULES {
            for example in rule.meta.examples.positive {
                let (scope, text, sentences) = read_example(example);
                assert!(
                    rule.meta.reads.reads(scope),
                    "{} does not read the scope {scope:?} of {example:?}",
                    rule.meta.name
                );
                let found = rules.check(&text, scope, &sentences);
                assert!(found.iter().any(|m| m.rule == rule.reports_as()), "{} misses {example:?}", rule.meta.name);
                assert!(found.iter().all(|m| m.replacement.is_none()));
            }
        }
        Ok(())
    }

    #[test]
    fn a_rule_reads_only_the_scope_that_it_names() -> TestResult {
        let rules = plain()?;
        let text = "Understanding the cache";
        let rule_names =
            |scope| -> Vec<&str> { rules.check(text, scope, &whole(text)).iter().map(|m| m.rule).collect() };
        assert_eq!(rule_names(Scope::Heading(2)), ["Headers"]);
        for scope in [Scope::Paragraph, Scope::ListItem, Scope::Quote, Scope::TableCell, Scope::AltText] {
            assert_eq!(rule_names(scope), Vec::<&str>::new());
        }
        let text = "Note that it works.";
        for scope in [Scope::Paragraph, Scope::Heading(1), Scope::TableHeader, Scope::FrontMatter] {
            assert_eq!(rules.check(text, scope, &whole(text))[0].rule, "Ceremony");
        }
        Ok(())
    }

    #[test]
    fn a_finding_has_the_level_the_message_and_the_span_of_its_match() -> TestResult {
        let text = "Pass a font and/or a recipe.";
        let found = plain()?.check(text, Scope::Paragraph, &whole(text));
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].rule, found[0].severity), ("Ambiguity", Severity::Error));
        let levels: Vec<(&str, Severity)> = RULES.iter().map(|rule| (rule.meta.name, rule.meta.level)).collect();
        assert!(
            levels.contains(&("Ambiguity", Severity::Error)) && levels.contains(&("PassiveGet", Severity::Warning))
        );
        assert_eq!(&text[found[0].span.start..found[0].span.end], "and/or");
        assert!(found[0].message.starts_with("'and/or' is ambiguous."), "{}", found[0].message);
        Ok(())
    }

    #[test]
    fn the_findings_come_in_the_order_of_their_starts_and_the_names_of_the_two_passives_are_one() -> TestResult {
        let text = "Check the files, etc. The test gets run, and the glyph is drawn.";
        let found = plain()?.check(text, Scope::Paragraph, &whole(text));
        let starts: Vec<usize> = found.iter().map(|m| m.span.start).collect();
        assert!(starts.windows(2).all(|pair| pair[0] < pair[1]), "{found:?}");
        let rules: Vec<&str> = found.iter().map(|m| m.rule).collect();
        assert_eq!(rules, ["Ambiguity", "PassiveVoice", "PassiveVoice"]);
        Ok(())
    }

    #[test]
    fn a_pattern_rule_reads_one_sentence_and_an_existence_rule_reads_the_whole_text() -> TestResult {
        let rules = plain()?;
        let text = "The file is deleted later. Check it, etc. and so on";
        // The boundary falls in the middle of `is deleted`, as a wrong segmentation puts it.
        let split = [Span::new(0, 11), Span::new(12, text.len())];
        assert_eq!(
            rules.check(text, Scope::Paragraph, &whole(text)).iter().filter(|m| m.rule == "PassiveVoice").count(),
            1
        );
        assert!(rules.check(text, Scope::Paragraph, &split).iter().all(|m| m.rule != "PassiveVoice"));
        // `etc. and so on` and `and so on` are one match of one rule in either case.
        let ambiguity = |sentences: &[Span]| -> usize {
            rules.check(text, Scope::Paragraph, sentences).iter().filter(|m| m.rule == "Ambiguity").count()
        };
        assert_eq!(ambiguity(&whole(text)), ambiguity(&split));
        Ok(())
    }

    #[test]
    fn a_phrase_of_the_start_of_a_sentence_reads_the_sentences_and_not_the_capital() -> TestResult {
        let rules = plain()?;
        let text = "Fix the Moreover, option. moreover, it works.";
        let rule_names = |sentences: &[Span]| -> Vec<&str> {
            rules.check(text, Scope::Paragraph, sentences).iter().map(|m| m.rule).collect()
        };
        assert_eq!(rule_names(&whole(text)), Vec::<&str>::new());
        assert_eq!(rule_names(&[Span::new(0, 24), Span::new(25, text.len())]), ["Transitions"]);
        Ok(())
    }

    #[test]
    fn a_message_holds_a_match_over_two_lines_on_one_line() -> TestResult {
        let text = "Take the appropriate\n  length now.";
        let found = plain()?.check(text, Scope::Paragraph, &whole(text));
        assert_eq!(found.len(), 1);
        assert_eq!(&text[found[0].span.start..found[0].span.end], "the appropriate\n  length");
        assert!(found[0].message.starts_with("Vague qualifier: 'the appropriate length'"), "{}", found[0].message);
        Ok(())
    }

    #[test]
    fn a_sentence_that_ends_on_a_character_boundary_only_is_skipped() -> TestResult {
        let text = "자 is deleted";
        let found = plain()?.check(text, Scope::Paragraph, &[Span::new(1, 5)]);
        assert_eq!(found, []);
        Ok(())
    }

    #[test]
    fn the_words_of_the_class_decide_the_passive() -> TestResult {
        let rules = plain()?;
        let passive = |text: &str| rules.check(text, Scope::Paragraph, &whole(text)).len();
        assert_eq!(passive("The list is split in two."), 1);
        assert_eq!(passive("The list is not deleted."), 1);
        assert_eq!(passive("The list IS DELETED."), 1);
        assert_eq!(passive("The file is output to stdout."), 1);
        // The match starts at `is` and ends with the participle.
        let text = "It is not deleted by the test.";
        let found = rules.check(text, Scope::Paragraph, &whole(text));
        assert_eq!(found.len(), 1);
        assert_eq!(&text[found[0].span.start..found[0].span.end], "is not deleted");
        for text in [
            "The name is undefined here.",
            "The list is the deleted one.",
            "It is a deleted file.",
            "The files are supported.",
            "The test gets the deleted files.",
            "The file is the output.",
        ] {
            assert_eq!(passive(text), 0, "{text}");
        }
        Ok(())
    }

    #[test]
    fn the_tokens_of_a_rule_pick_the_match_that_one_expression_with_alternatives_picks() -> TestResult {
        // The third token has a look-ahead, so the rule searches the tokens one by one and merges the matches.
        let rule = compile(&RegexSpec { tokens: &["ab", "abc", "b(?!x)", "[a-c]x"], ignore_case: true, ..BLANK })?;
        let joined = build("(?:ab|abc|b(?!x)|[a-c]x)", true, false, false)?;
        for text in ["abc ab ABC bx cx b", "bbb", "", "xyz", "ab\nabx", "a b ab bx"] {
            let want: Vec<(usize, usize)> = joined
                .find_iter(text)
                .map(|found| found.map(|m| (m.start(), m.end())))
                .collect::<std::result::Result<_, _>>()?;
            assert_eq!(rule.find(text), want, "{text:?}");
        }
        Ok(())
    }

    #[test]
    fn the_rules_of_plain_tokens_find_what_one_expression_of_their_tokens_finds_in_the_examples() -> TestResult {
        for (rule, matcher) in regex_rules() {
            let spec = matcher.spec();
            if spec.kind != Kind::Existence || !spec.exceptions.is_empty() {
                continue;
            }
            let joined = build(&format!("(?:{})", spec.tokens.join("|")), spec.ignore_case, spec.ascii, false)?;
            for example in rule.meta.examples.positive.iter().chain(rule.meta.examples.negative) {
                let (_, text, _) = read_example(example);
                let want: Vec<(usize, usize)> = joined
                    .find_iter(&text)
                    .map(|found| found.map(|m| (m.start(), m.end())))
                    .collect::<std::result::Result<_, _>>()?;
                assert_eq!(matcher.compiled().find(&text), want, "{}: {example:?}", rule.meta.name);
            }
        }
        Ok(())
    }

    #[test]
    fn an_exception_drops_a_match_that_holds_it_and_the_match_still_covers_its_text() -> TestResult {
        let rule = compile(&RegexSpec { tokens: &[r"\w+_\w+"], exceptions: &["GitHub", "x86_64"], ..BLANK })?;
        assert_eq!(rule.find("a_b x86_64 c_d"), [(0, 3), (11, 14)]);
        let rule = compile(&RegexSpec { tokens: &[r"\w+", "b c"], exceptions: &["a"], ..BLANK })?;
        assert_eq!(rule.find("a b c"), [(2, 3), (4, 5)]);
        // The case matters unless the rule folds it.
        let case = |ignore_case| compile(&RegexSpec { tokens: &[r"\w+"], exceptions: &["a"], ignore_case, ..BLANK });
        assert_eq!(case(false)?.find("A"), [(0, 1)]);
        assert_eq!(case(true)?.find("A"), []);
        Ok(())
    }

    #[test]
    fn a_pattern_token_that_fails_its_class_searches_on_one_character_after_its_start() -> TestResult {
        let rule = compile(&RegexSpec {
            kind: Kind::Pattern,
            tokens: &[r"\b(?P<w>\w+)\s+\w+"],
            classes: &[("w", Class::Participle)],
            ..BLANK
        })?;
        assert_eq!(rule.find("go broken fixed"), [(3, 15)]);
        Ok(())
    }

    #[test]
    fn a_rule_with_a_wrong_token_or_group_is_an_error() {
        let pattern = |token: &'static [&'static str], classes| {
            compile(&RegexSpec { kind: Kind::Pattern, tokens: token, classes, ..BLANK })
        };
        assert!(compile(&RegexSpec { tokens: &["("], ..BLANK }).is_err());
        assert!(compile(&BLANK).is_err());
        assert!(pattern(&["(?P<w>a)"], &[("w", Class::Participle)]).is_ok());
        assert!(compile(&RegexSpec { tokens: &["(?P<w>a)"], classes: &[("w", Class::Participle)], ..BLANK }).is_err());
        assert!(pattern(&["a"], &[("w", Class::Participle)]).is_err());
    }

    #[test]
    fn the_classes_of_rust_read_unicode_where_the_classes_of_re2_read_ascii() -> TestResult {
        let rules = plain()?;
        let text = "The naïven’t user and\u{a0}/\u{a0}or a café.";
        let found = rules.check(text, Scope::Paragraph, &whole(text));
        let matched: Vec<(&str, &str)> = found.iter().map(|m| (m.rule, &text[m.span.start..m.span.end])).collect();
        // `\w` takes `ï` into the word, so the finding holds the whole contraction, and `\s` takes the no-break space.
        assert_eq!(matched, [("Contractions", "naïven’t"), ("Ambiguity", "and\u{a0}/\u{a0}or")]);
        Ok(())
    }

    #[test]
    fn a_line_start_matches_after_each_newline_of_a_heading() -> TestResult {
        let text = "Intro\nUnderstanding the cache";
        let found = plain()?.check(text, Scope::Heading(1), &whole(text));
        assert_eq!(found.len(), 1);
        assert_eq!(&text[found[0].span.start..found[0].span.end], "Understanding the cache");
        Ok(())
    }

    fn terms_table() -> BTreeMap<String, Vec<String>> {
        BTreeMap::from([
            ("check".to_string(), vec!["Audit".to_string(), "review".to_string()]),
            ("inspect".to_string(), vec!["REVIEW".to_string(), "look at".to_string(), "look".to_string()]),
        ])
    }

    #[test]
    fn terms_report_a_name_of_the_project_in_any_case_with_the_term_and_its_capital() -> TestResult {
        let rules = Rules::new(&terms_table())?;
        let text = "Audit it, then review it and AUDIT it. Look at it.";
        let found: Vec<RuleMatch> =
            rules.check(text, Scope::Paragraph, &whole(text)).into_iter().filter(|m| m.rule == TERMS).collect();
        let got: Vec<(&str, Option<&str>)> =
            found.iter().map(|m| (&text[m.span.start..m.span.end], m.replacement.as_deref())).collect();
        assert_eq!(
            got,
            [
                ("Audit", Some("Check")),
                ("review", Some("check")),
                ("AUDIT", Some("Check")),
                ("Look at", Some("Inspect"))
            ]
        );
        assert_eq!(found[1].message, "Use the term of the project, 'check', in place of 'review'.");
        assert_eq!(found[1].severity, Severity::Warning);
        // The first term in the order of the table owns `REVIEW`, and `look at` wins over `look`.
        assert_eq!(found[3].message, "Use the term of the project, 'inspect', in place of 'Look at'.");
        Ok(())
    }

    #[test]
    fn a_term_reads_whole_words_and_the_term_itself_is_no_finding() -> TestResult {
        let terms = BTreeMap::from([
            ("check".to_string(), vec!["audit".to_string(), "node.js".to_string(), String::new()]),
            ("audit".to_string(), vec!["inspection".to_string()]),
        ]);
        let rules = Rules::new(&terms)?;
        let count =
            |text: &str| rules.check(text, Scope::Paragraph, &whole(text)).iter().filter(|m| m.rule == TERMS).count();
        assert_eq!(count("An auditor and unaudited code."), 0);
        assert_eq!(count("The inspection."), 1);
        assert_eq!(count("An audit."), 1);
        // The rule escapes the names, and a name that is also a term still reads.
        assert_eq!(count("node.js and nodexjs."), 1);
        Ok(())
    }

    #[test]
    fn rules_share_the_compiled_terms_of_one_table_and_have_none_without_names() -> TestResult {
        let (one, two) = (Rules::new(&terms_table())?, Rules::new(&terms_table())?);
        assert!(matches!((&one.terms, &two.terms), (Some(a), Some(b)) if Arc::ptr_eq(a, b)));
        let none = Rules::new(&BTreeMap::from([("check".to_string(), Vec::new())]))?;
        assert!(none.terms.is_none());
        assert!(plain()?.terms.is_none());
        Ok(())
    }
}
