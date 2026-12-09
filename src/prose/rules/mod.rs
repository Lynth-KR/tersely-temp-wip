// SPDX-License-Identifier: MIT
//! The rules of prose.
//!
//! A rule is a constant of the type `Definition`, which its own module in `files/` holds.
//! It has the message, the level, the examples and the regular expressions of the rule.
//! The rule `Terms` comes from the `[terms]` of the configuration.
//! The expressions run on `fancy-regex`.
//! A rule compiles once for the process, at the first unit that it reads, and `Terms` once for each table of terms.
//!
//! The classes of Rust differ from RE2, on which the first versions of the rules ran.
//! By default `\w`, `\d`, `\s` and `\b` read Unicode, and `(?i)` folds the case of every script.
//! A rule with `ascii: true` reads ASCII as RE2 did.
//! It compiles in a tenth of the time, and it finds a phrase that a Korean particle follows, such as `leave out을`.
//! With `ignore_case`, such a rule reads the text and its expressions in lowercase ASCII.
//! That compiles in half the time of expressions that fold the case.
//! A rule that needs a Unicode class, a bare `.` or a negated class keeps Unicode.
//! A rule is right when its examples pass, and an example shows each difference that matters.

mod class;
mod definition;
mod engine;
mod files;
mod terms;

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};

use rayon::prelude::*;

use crate::diagnostic::Severity;
use crate::document::Span;
use crate::error::Result;
use crate::prose::Scope;

pub(crate) use definition::Definition;
use definition::Kind;
use engine::Rule;
pub(crate) use files::ALL as DEFINITIONS;
use terms::TermsRule;
pub(crate) use terms::alias_map;

/// The name of the rule that the `[terms]` of the configuration define.
pub(crate) use crate::assets::TERMS;

/// The description of the rule `Terms`, which has no file.
pub(crate) const TERMS_DESCRIPTION: &str = "A name that the project replaces with its own term.";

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

/// A rule of `files/`, which compiles at the first unit that it reads.
///
/// A process that reads no prose pays for none of the rules.
struct Slot {
    definition: &'static Definition,
    rule: OnceLock<Rule>,
}

impl Slot {
    /// Returns the rule, which compiles on the first call.
    ///
    /// A regular expression of a rule that fails here is a defect of the binary, and a test compiles each rule.
    /// The run stops, because a rule that is silently off hides findings.
    #[expect(clippy::expect_used, reason = "a rule that does not compile is a defect that a test rules out")]
    fn rule(&self) -> &Rule {
        self.rule.get_or_init(|| Rule::compile(self.definition, true).expect("a rule compiles"))
    }
}

static SLOTS: LazyLock<Vec<Slot>> =
    LazyLock::new(|| DEFINITIONS.iter().map(|&definition| Slot { definition, rule: OnceLock::new() }).collect());

/// Returns the rules of `files/` in the order of their names, and compiles the ones that are not yet, on all cores.
///
/// The compile runs on all cores, because one process pays for it at the first unit.
fn builtin() -> impl Iterator<Item = &'static Rule> {
    let slots = SLOTS.as_slice();
    if slots.iter().any(|slot| slot.rule.get().is_none()) {
        slots.par_iter().for_each(|slot| {
            slot.rule();
        });
    }
    slots.iter().map(Slot::rule)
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
    /// A rule of the kind `pattern` reads one sentence of `sentences` at a time.
    /// So no match crosses the boundary of two sentences.
    /// Where the caller gives no sentence, the whole text is one sentence.
    /// Two findings of one rule at one start are one finding.
    pub(crate) fn check(&self, text: &str, scope: Scope, sentences: &[Span]) -> Vec<RuleMatch> {
        let mut found = Vec::new();
        for rule in builtin().filter(|rule| rule.reads.reads(scope)) {
            let severity = rule.severity;
            let message = |matched: &str| rule.message.replacen("%s", &one_line(matched), 1);
            let mut push = |start: usize, end: usize| {
                let matched = text.get(start..end).unwrap_or_default();
                found.push(RuleMatch {
                    rule: rule.reports_as,
                    severity,
                    span: Span::new(start, end),
                    message: message(matched),
                    replacement: None,
                });
            };
            match rule.kind {
                Kind::Existence => rule.find(text).into_iter().for_each(|(start, end)| push(start, end)),
                Kind::Pattern => {
                    for window in sentence_windows(text, sentences) {
                        let Some(sentence) = text.get(window.start..window.end) else {
                            continue;
                        };
                        for (start, end) in rule.find(sentence) {
                            push(window.start + start, window.start + end);
                        }
                    }
                }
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

/// Returns the sentences that a rule of the kind `pattern` reads.
/// They are `sentences`, or the whole text where the caller gives none.
fn sentence_windows(text: &str, sentences: &[Span]) -> Vec<Span> {
    if sentences.is_empty() { vec![Span::new(0, text.len())] } else { sentences.to_vec() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::markdown_segment;
    use crate::prose::markdown::Markdown;
    use crate::prose::read_segments;
    use definition::{Class, Examples, Reads};
    use engine::build;

    type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

    struct Compiled {
        definitions: &'static [&'static Definition],
        rules: Vec<&'static Rule>,
    }

    fn compiled() -> Compiled {
        Compiled { definitions: DEFINITIONS, rules: builtin().collect() }
    }

    fn compile(definition: &Definition) -> Result<Rule> {
        Rule::compile(definition, true)
    }

    fn plain() -> Result<Rules> {
        Rules::new(&BTreeMap::new())
    }

    fn whole(text: &str) -> Vec<Span> {
        vec![Span::new(0, text.len())]
    }

    /// A rule of the existence kind without tokens, from which the tests make their rules.
    const BLANK: Definition = Definition {
        name: "Test",
        reports_as: None,
        description: "d",
        notes: &[],
        message: "m",
        kind: Kind::Existence,
        level: Severity::Error,
        reads: Reads::Default,
        ascii: false,
        ignore_case: false,
        tokens: &[],
        exceptions: &[],
        classes: &[],
        examples: Examples { positive: &[], negative: &[] },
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
        let definitions = DEFINITIONS;
        let mut texts = documentation_lines()?;
        for definition in definitions {
            for example in definition.examples.positive.iter().chain(definition.examples.negative) {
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
        for definition in definitions.iter().filter(|definition| definition.ignore_case && definition.ascii) {
            let exceptions =
                (!definition.exceptions.is_empty()).then(|| format!(r"\b(?:{})\b", definition.exceptions.join("|")));
            for pattern in definition.tokens.iter().copied().chain(exceptions.as_deref()) {
                let folding = build(pattern, true, true, true)?;
                let lowercase = build(&engine::lowercase_pattern(pattern), false, true, true)?;
                for text in &texts {
                    assert_eq!(
                        ranges(&folding, text),
                        ranges(&lowercase, &text.to_ascii_lowercase()),
                        "{}: {pattern:?} in {text:?}",
                        definition.name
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
        let compiled = compiled();
        let unfiltered: Vec<Rule> =
            compiled.definitions.iter().map(|definition| Rule::compile(definition, false)).collect::<Result<_>>()?;
        let mut texts = documentation_lines()?;
        for definition in compiled.definitions {
            for example in definition.examples.positive.iter().chain(definition.examples.negative) {
                texts.push(read_example(example).1);
                texts.push(format!("Then the {example} Then {example}."));
            }
        }
        assert!(texts.len() > 3000);
        for text in &texts {
            for ((definition, seek), plain) in compiled.definitions.iter().zip(&compiled.rules).zip(&unfiltered) {
                assert_eq!(seek.find(text), plain.find(text), "{}: {text:?}", definition.name);
            }
        }
        Ok(())
    }

    #[test]
    fn the_files_define_the_twenty_three_rules_and_two_report_as_passive_voice() -> TestResult {
        let all = DEFINITIONS;
        assert_eq!(all.len(), 23);
        let names: Vec<&str> = all.iter().map(|definition| definition.name).collect();
        assert!(names.windows(2).all(|pair| pair[0] < pair[1]), "the files are not in the order of their names");
        let passive: Vec<&str> =
            all.iter().filter(|definition| definition.reports_as() == "PassiveVoice").map(|d| d.name).collect();
        assert_eq!(passive, ["PassiveGet", "PassiveVoice"]);
        // The compiler checks that `reports_as` is a `Definition`, and this checks that the list holds it and that it
        // reports under its own name.
        for definition in all {
            if let Some(other) = definition.reports_as {
                assert!(all.iter().any(|known| known.name == other.name), "{} reports as no rule", definition.name);
                assert!(other.reports_as.is_none(), "{} reports as a rule that reports as another", definition.name);
            }
        }
        assert!(all.iter().all(|definition| !definition.description.is_empty() && !definition.notes.is_empty()));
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
        assert_eq!(modules, all.iter().map(|definition| snake(definition.name)).collect::<Vec<_>>());
        Ok(())
    }

    #[test]
    fn each_rule_reports_the_positive_examples_of_its_module_and_none_of_the_negative() {
        let compiled = compiled();
        for (definition, rule) in compiled.definitions.iter().zip(&compiled.rules) {
            assert!(!definition.examples.positive.is_empty(), "{} has no positive example", definition.name);
            assert!(!definition.examples.negative.is_empty(), "{} has no negative example", definition.name);
            for example in definition.examples.positive {
                let (_, text, _) = read_example(example);
                assert!(!rule.find(&text).is_empty(), "{} reads nothing in {example:?}", definition.name);
            }
            for example in definition.examples.negative {
                let (_, text, _) = read_example(example);
                assert_eq!(rule.find(&text), [], "{} reads {example:?}", definition.name);
            }
        }
    }

    #[test]
    fn the_rules_report_each_positive_example_under_their_name_in_the_scope_that_they_read() -> TestResult {
        let rules = plain()?;
        let compiled = compiled();
        for (definition, rule) in compiled.definitions.iter().zip(&compiled.rules) {
            for example in definition.examples.positive {
                let (scope, text, sentences) = read_example(example);
                assert!(
                    rule.reads.reads(scope),
                    "{} does not read the scope {scope:?} of {example:?}",
                    definition.name
                );
                let found = rules.check(&text, scope, &sentences);
                assert!(
                    found.iter().any(|m| m.rule == definition.reports_as()),
                    "{} misses {example:?}",
                    definition.name
                );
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
        let levels: Vec<(&str, Severity)> = DEFINITIONS.iter().map(|d| (d.name, d.level)).collect();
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
        let rule = compile(&Definition { tokens: &["ab", "abc", "b(?!x)", "[a-c]x"], ignore_case: true, ..BLANK })?;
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
        let compiled = compiled();
        for (definition, rule) in compiled.definitions.iter().zip(&compiled.rules) {
            if rule.kind != Kind::Existence || !definition.exceptions.is_empty() {
                continue;
            }
            let joined = build(
                &format!("(?:{})", definition.tokens.join("|")),
                definition.ignore_case,
                definition.ascii,
                false,
            )?;
            for example in definition.examples.positive.iter().chain(definition.examples.negative) {
                let (_, text, _) = read_example(example);
                let want: Vec<(usize, usize)> = joined
                    .find_iter(&text)
                    .map(|found| found.map(|m| (m.start(), m.end())))
                    .collect::<std::result::Result<_, _>>()?;
                assert_eq!(rule.find(&text), want, "{}: {example:?}", definition.name);
            }
        }
        Ok(())
    }

    #[test]
    fn an_exception_drops_a_match_that_holds_it_and_the_match_still_covers_its_text() -> TestResult {
        let rule = compile(&Definition { tokens: &[r"\w+_\w+"], exceptions: &["GitHub", "x86_64"], ..BLANK })?;
        assert_eq!(rule.find("a_b x86_64 c_d"), [(0, 3), (11, 14)]);
        let rule = compile(&Definition { tokens: &[r"\w+", "b c"], exceptions: &["a"], ..BLANK })?;
        assert_eq!(rule.find("a b c"), [(2, 3), (4, 5)]);
        // The case matters unless the rule folds it.
        let case = |ignore_case| compile(&Definition { tokens: &[r"\w+"], exceptions: &["a"], ignore_case, ..BLANK });
        assert_eq!(case(false)?.find("A"), [(0, 1)]);
        assert_eq!(case(true)?.find("A"), []);
        Ok(())
    }

    #[test]
    fn a_pattern_token_that_fails_its_class_searches_on_one_character_after_its_start() -> TestResult {
        let rule = compile(&Definition {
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
            compile(&Definition { kind: Kind::Pattern, tokens: token, classes, ..BLANK })
        };
        assert!(compile(&Definition { tokens: &["("], ..BLANK }).is_err());
        assert!(compile(&BLANK).is_err());
        assert!(pattern(&["(?P<w>a)"], &[("w", Class::Participle)]).is_ok());
        assert!(compile(&Definition { tokens: &["(?P<w>a)"], classes: &[("w", Class::Participle)], ..BLANK }).is_err());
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
