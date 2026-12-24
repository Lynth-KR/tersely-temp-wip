// SPDX-License-Identifier: MIT

use std::ops::Range;

use super::*;
use engine::{CompiledRegexRule, RegexMatcher, RegexOptions, RegexSpec, SeekMode, build_regex};

type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

struct ParsedExample {
    scope: Scope,
    text: String,
    sentences: Vec<Span>,
}

fn regex_rules() -> Vec<(&'static Rule, &'static RegexMatcher)> {
    RULES.iter().filter_map(|rule| rule.matcher.as_regex().map(|matcher| (*rule, matcher))).collect()
}

/// Returns the hits of `rule` in the text of an example, as byte ranges.
fn hits_of(rule: &Rule, example: &str) -> Vec<Range<usize>> {
    let parsed = read_example(example);
    let unit = UnitText::new(&parsed.text, parsed.scope, &parsed.sentences);
    let mut hits = Vec::new();
    rule.matcher.find(&unit, &mut hits);
    hits.into_iter().map(|hit| hit.range).collect()
}

fn compile(spec: &RegexSpec) -> Result<CompiledRegexRule> {
    CompiledRegexRule::compile(spec, SeekMode::Enabled)
}

fn default_rules() -> Result<Rules> {
    Rules::new(&BTreeMap::new())
}

fn whole_sentence(text: &str) -> Vec<Span> {
    vec![Span::from_bytes(0, text.len())]
}

/// This spec has no tokens, and the tests build their specs from it.
const EMPTY_SPEC: RegexSpec = RegexSpec { reads_ascii_only: false, ignore_case: false, tokens: &[], exceptions: &[] };

/// Returns the scope, the text and the sentences that a rule reads in the Markdown line `example`.
///
/// The examples are lines of Markdown, and a rule reads the text of a block, which the Markdown format and the reader
/// of sentences produce.
/// In that text each byte of inline code and of an autolink is a `*`.
fn read_example(example: &str) -> ParsedExample {
    let view = crate::parse::markdown_prose(example);
    match view.units.into_iter().next() {
        Some(unit) => ParsedExample { scope: unit.scope, text: unit.text, sentences: unit.sentences },
        None => ParsedExample { scope: Scope::Paragraph, text: example.to_string(), sentences: Vec::new() },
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
            texts.push(read_example(example).text);
            texts.push(format!("THEN {} Then {}.", example.to_uppercase(), example));
        }
    }
    assert!(texts.len() > 3000);
    let match_ranges = |regex: &fancy_regex::Regex, text: &str| -> Vec<Range<usize>> {
        regex
            .find_iter(text)
            .filter_map(std::result::Result::ok)
            .map(|matched| matched.start()..matched.end())
            .collect()
    };
    for (_, matcher) in
        regex_rules().into_iter().filter(|(_, matcher)| matcher.spec().ignore_case && matcher.spec().reads_ascii_only)
    {
        let spec = matcher.spec();
        let exceptions = (!spec.exceptions.is_empty()).then(|| format!(r"\b(?:{})\b", spec.exceptions.join("|")));
        for pattern in spec.tokens.iter().copied().chain(exceptions.as_deref()) {
            let folding = build_regex(
                pattern,
                RegexOptions { ignore_case: true, reads_ascii_only: true, seek: SeekMode::Enabled },
            )?;
            let lowercase = build_regex(
                &engine::lowercase_pattern(pattern),
                RegexOptions { ignore_case: false, reads_ascii_only: true, seek: SeekMode::Enabled },
            )?;
            for text in &texts {
                assert_eq!(
                    match_ranges(&folding, text),
                    match_ranges(&lowercase, &text.to_ascii_lowercase()),
                    "{pattern:?} in {text:?}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn lowercasing_an_expression_retains_escapes_group_names_and_flags() {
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
            texts.push(read_example(example).text);
            texts.push(format!("Then the {example} Then {example}."));
        }
    }
    assert!(texts.len() > 3000);
    for (rule, matcher) in regex_rules() {
        let unfiltered = CompiledRegexRule::compile(matcher.spec(), SeekMode::Disabled)?;
        for text in &texts {
            assert_eq!(matcher.compiled().find(text), unfiltered.find(text), "{}: {text:?}", rule.meta.name);
        }
    }
    Ok(())
}

#[test]
fn the_files_define_the_thirty_three_rules_and_two_report_as_passive_voice() -> TestResult {
    let all = RULES;
    assert_eq!(all.len(), 33);
    let names: Vec<&str> = all.iter().map(|rule| rule.meta.name).collect();
    assert!(names.windows(2).all(|pair| pair[0] < pair[1]), "the files are not in the order of their names");
    let passive: Vec<&str> =
        all.iter().filter(|rule| rule.reports_as() == "passive-voice").map(|rule| rule.meta.name).collect();
    assert_eq!(passive, ["passive-get", "passive-voice"]);
    // The compiler checks that `reports_as` is a `Rule`, and this checks that the list contains it and that it reports
    // under its own name.
    for rule in all {
        if let Some(other) = rule.meta.reports_as {
            assert!(
                all.iter().any(|known| known.meta.name == other.meta.name),
                "{} reports as no rule",
                rule.meta.name
            );
            assert!(other.meta.reports_as.is_none(), "{} reports as a rule that reports as another", rule.meta.name);
        }
    }
    assert!(all.iter().all(|rule| { !rule.meta.description.is_empty() && !rule.meta.explanation.coverage.is_empty() }));
    // Each module of `files/` has the name of its rule in snake case.
    let snake = |name: &str| name.replace('-', "_");
    let mut modules = Vec::new();
    for entry in std::fs::read_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/prose/rules/files"))? {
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
            assert_eq!(hits_of(rule, example), Vec::<Range<usize>>::new(), "{name} reads {example:?}");
        }
    }
}

#[test]
fn the_rules_report_each_positive_example_under_their_name_in_the_scope_that_they_read() -> TestResult {
    let rules = default_rules()?;
    for rule in RULES {
        for example in rule.meta.examples.positive {
            let parsed = read_example(example);
            assert!(
                rule.meta.applies_to.includes(parsed.scope),
                "{} does not read the scope {:?} of {example:?}",
                rule.meta.name,
                parsed.scope
            );
            let matches = rules.check(&parsed.text, parsed.scope, &parsed.sentences);
            assert!(
                matches.iter().any(|matched| matched.rule == rule.reports_as()),
                "{} misses {example:?}",
                rule.meta.name
            );
            assert!(matches.iter().all(|matched| matched.replacement.is_none()));
        }
    }
    Ok(())
}

#[test]
fn a_rule_reads_only_the_scope_that_it_names() -> TestResult {
    let rules = default_rules()?;
    let text = "Understanding the cache";
    let rule_names = |scope| -> Vec<&str> {
        rules.check(text, scope, &whole_sentence(text)).iter().map(|matched| matched.rule).collect()
    };
    assert_eq!(rule_names(Scope::Heading(2)), ["headers"]);
    for scope in [Scope::Paragraph, Scope::ListItem, Scope::BlockQuote, Scope::AltText] {
        assert_eq!(rule_names(scope), Vec::<&str>::new());
    }
    let text = "Note that it works.";
    for scope in [Scope::Paragraph, Scope::Heading(1), Scope::FrontMatter] {
        assert_eq!(rules.check(text, scope, &whole_sentence(text))[0].rule, "ceremony");
    }
    Ok(())
}

#[test]
fn a_finding_has_the_severity_the_message_and_the_span_of_its_match() -> TestResult {
    let text = "Pass a font and/or a recipe.";
    let matches = default_rules()?.check(text, Scope::Paragraph, &whole_sentence(text));
    assert_eq!(matches.len(), 1);
    assert_eq!((matches[0].rule, matches[0].severity), ("ambiguity", Severity::Error));
    let severities: Vec<(&str, Severity)> = RULES.iter().map(|rule| (rule.meta.name, rule.meta.severity)).collect();
    assert!(
        severities.contains(&("ambiguity", Severity::Error))
            && severities.contains(&("passive-get", Severity::Suggestion))
    );
    assert_eq!(&text[matches[0].span.byte_range()], "and/or");
    assert!(matches[0].message.starts_with("State in full what 'and/or' means"), "{}", matches[0].message);
    Ok(())
}

#[test]
fn the_findings_come_in_the_order_of_their_starts_and_the_names_of_the_two_passives_are_one() -> TestResult {
    let text = "Check the files, etc. The test gets run, and the glyph is drawn.";
    let matches = default_rules()?.check(text, Scope::Paragraph, &whole_sentence(text));
    let starts: Vec<_> = matches.iter().map(|matched| matched.span.start).collect();
    assert!(starts.windows(2).all(|pair| pair[0] < pair[1]), "{matches:?}");
    let rule_names: Vec<&str> = matches.iter().map(|matched| matched.rule).collect();
    assert_eq!(rule_names, ["ambiguity", "passive-voice", "passive-voice"]);
    Ok(())
}

#[test]
fn a_matcher_of_sentences_reads_one_sentence_and_a_regex_rule_reads_the_whole_text() -> TestResult {
    let rules = default_rules()?;
    let text = "The file is deleted later. Check it, etc. and so on";
    // The boundary falls in the middle of `is deleted`, as a wrong segmentation puts it.
    let split = [Span::from_bytes(0, 11), Span::from_bytes(12, text.len())];
    assert_eq!(
        rules
            .check(text, Scope::Paragraph, &whole_sentence(text))
            .iter()
            .filter(|matched| matched.rule == "passive-voice")
            .count(),
        1
    );
    assert!(rules.check(text, Scope::Paragraph, &split).iter().all(|matched| matched.rule != "passive-voice"));
    let ambiguity_count = |sentences: &[Span]| -> usize {
        rules.check(text, Scope::Paragraph, sentences).iter().filter(|matched| matched.rule == "ambiguity").count()
    };
    assert_eq!(ambiguity_count(&whole_sentence(text)), ambiguity_count(&split));
    Ok(())
}

#[test]
fn a_phrase_of_the_start_of_a_sentence_reads_the_sentences_and_not_the_capital() -> TestResult {
    let rules = default_rules()?;
    let text = "Fix the Moreover, option. moreover, it works.";
    let rule_names = |sentences: &[Span]| -> Vec<&str> {
        rules.check(text, Scope::Paragraph, sentences).iter().map(|matched| matched.rule).collect()
    };
    assert_eq!(rule_names(&whole_sentence(text)), Vec::<&str>::new());
    assert_eq!(rule_names(&[Span::from_bytes(0, 24), Span::from_bytes(25, text.len())]), ["transitions"]);
    Ok(())
}

#[test]
fn a_message_flattens_a_multiline_match_onto_one_line() -> TestResult {
    let text = "Use the appropriate\n  length now.";
    let matches = default_rules()?.check(text, Scope::Paragraph, &whole_sentence(text));
    assert_eq!(matches.len(), 1);
    assert_eq!(&text[matches[0].span.byte_range()], "the appropriate\n  length");
    assert!(matches[0].message.starts_with("'the appropriate length' "), "{}", matches[0].message);
    Ok(())
}

#[test]
fn a_sentence_that_ends_on_a_character_boundary_only_is_skipped() -> TestResult {
    let text = "자 is deleted";
    let matches = default_rules()?.check(text, Scope::Paragraph, &[Span::from_bytes(1, 5)]);
    assert_eq!(matches, []);
    Ok(())
}

#[test]
fn the_words_of_the_class_decide_the_passive() -> TestResult {
    let rules = default_rules()?;
    let passive_count = |text: &str| {
        rules
            .check(text, Scope::Paragraph, &whole_sentence(text))
            .iter()
            .filter(|matched| matched.rule == "passive-voice")
            .count()
    };
    assert_eq!(passive_count("The list is split in two."), 1);
    assert_eq!(passive_count("The list is not deleted."), 1);
    assert_eq!(passive_count("The list IS DELETED."), 1);
    assert_eq!(passive_count("The file is output to stdout."), 1);
    let text = "It is not deleted by the test.";
    let matches = rules.check(text, Scope::Paragraph, &whole_sentence(text));
    assert_eq!(matches.len(), 1);
    assert_eq!(&text[matches[0].span.byte_range()], "is not deleted");
    for text in [
        "The name is undefined here.",
        "The list is the deleted one.",
        "It is a deleted file.",
        "The files are supported.",
        "The test gets the deleted files.",
        "The file is the output.",
    ] {
        assert_eq!(passive_count(text), 0, "{text}");
    }
    Ok(())
}

#[test]
fn the_tokens_of_a_rule_pick_the_match_that_one_expression_with_alternatives_picks() -> TestResult {
    // Each rule searches its tokens one by one and merges the matches.
    let rule = compile(&RegexSpec { tokens: &["ab", "abc", "b(?!x)", "[a-c]x"], ignore_case: true, ..EMPTY_SPEC })?;
    let joined = build_regex(
        "(?:ab|abc|b(?!x)|[a-c]x)",
        RegexOptions { ignore_case: true, reads_ascii_only: false, seek: SeekMode::Disabled },
    )?;
    for text in ["abc ab ABC bx cx b", "bbb", "", "xyz", "ab\nabx", "a b ab bx"] {
        let expected: Vec<Range<usize>> = joined
            .find_iter(text)
            .map(|matched| matched.map(|hit| hit.start()..hit.end()))
            .collect::<std::result::Result<_, _>>()?;
        assert_eq!(rule.find(text), expected, "{text:?}");
    }
    Ok(())
}

#[test]
fn the_rules_of_plain_tokens_find_what_one_expression_of_their_tokens_finds_in_the_examples() -> TestResult {
    for (rule, matcher) in regex_rules() {
        let spec = matcher.spec();
        if !spec.exceptions.is_empty() {
            continue;
        }
        let joined = build_regex(
            &format!("(?:{})", spec.tokens.join("|")),
            RegexOptions {
                ignore_case: spec.ignore_case,
                reads_ascii_only: spec.reads_ascii_only,
                seek: SeekMode::Disabled,
            },
        )?;
        for example in rule.meta.examples.positive.iter().chain(rule.meta.examples.negative) {
            let parsed = read_example(example);
            let expected: Vec<Range<usize>> = joined
                .find_iter(&parsed.text)
                .map(|matched| matched.map(|hit| hit.start()..hit.end()))
                .collect::<std::result::Result<_, _>>()?;
            assert_eq!(matcher.compiled().find(&parsed.text), expected, "{}: {example:?}", rule.meta.name);
        }
    }
    Ok(())
}

#[test]
fn an_exception_drops_a_match_that_contains_it_and_the_match_still_covers_its_text() -> TestResult {
    let rule = compile(&RegexSpec { tokens: &[r"\w+_\w+"], exceptions: &["GitHub", "x86_64"], ..EMPTY_SPEC })?;
    assert_eq!(rule.find("a_b x86_64 c_d"), [0..3, 11..14]);
    let rule = compile(&RegexSpec { tokens: &[r"\w+", "b c"], exceptions: &["a"], ..EMPTY_SPEC })?;
    assert_eq!(rule.find("a b c"), [2..3, 4..5]);
    let compile_with_case =
        |ignore_case| compile(&RegexSpec { tokens: &[r"\w+"], exceptions: &["a"], ignore_case, ..EMPTY_SPEC });
    assert_eq!(compile_with_case(false)?.find("A"), std::slice::from_ref(&(0..1)));
    assert_eq!(compile_with_case(true)?.find("A"), Vec::<Range<usize>>::new());
    Ok(())
}

#[test]
fn a_rule_with_a_wrong_token_is_an_error() {
    assert!(compile(&RegexSpec { tokens: &["("], ..EMPTY_SPEC }).is_err());
    assert!(compile(&EMPTY_SPEC).is_err());
}

#[test]
fn the_classes_of_rust_read_unicode_where_the_classes_of_re2_read_ascii() -> TestResult {
    let rules = default_rules()?;
    let text = "The naïven’t user and\u{a0}/\u{a0}or a café.";
    let matches = rules.check(text, Scope::Paragraph, &whole_sentence(text));
    let pairs: Vec<(&str, &str)> =
        matches.iter().map(|matched| (matched.rule, &text[matched.span.byte_range()])).collect();
    // `\w` includes `ï` in the word, so the finding covers the whole contraction, and `\s` matches the no-break space.
    assert_eq!(pairs, [("contractions", "naïven’t"), ("ambiguity", "and\u{a0}/\u{a0}or")]);
    Ok(())
}

#[test]
fn a_line_start_matches_after_each_newline_of_a_heading() -> TestResult {
    let text = "Intro\nUnderstanding the cache";
    let matches = default_rules()?.check(text, Scope::Heading(1), &whole_sentence(text));
    assert_eq!(matches.len(), 1);
    assert_eq!(&text[matches[0].span.byte_range()], "Understanding the cache");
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
    let matches: Vec<RuleMatch> = rules
        .check(text, Scope::Paragraph, &whole_sentence(text))
        .into_iter()
        .filter(|matched| matched.rule == TERMS)
        .collect();
    let matched_replacements: Vec<(&str, Option<&str>)> =
        matches.iter().map(|matched| (&text[matched.span.byte_range()], matched.replacement.as_deref())).collect();
    assert_eq!(
        matched_replacements,
        [("Audit", Some("Check")), ("review", Some("check")), ("AUDIT", Some("Check")), ("Look at", Some("Inspect"))]
    );
    assert_eq!(matches[1].message, "Use the term of the project, 'check', in place of 'review'.");
    assert_eq!(matches[1].severity, Severity::Warning);
    // The first term in the order of the table owns `REVIEW`, and `look at` wins over `look`.
    assert_eq!(matches[3].message, "Use the term of the project, 'inspect', in place of 'Look at'.");
    Ok(())
}

#[test]
fn a_term_reads_whole_words_and_the_term_itself_is_no_finding() -> TestResult {
    let terms = BTreeMap::from([
        ("check".to_string(), vec!["audit".to_string(), "node.js".to_string(), String::new()]),
        ("audit".to_string(), vec!["inspection".to_string()]),
    ]);
    let rules = Rules::new(&terms)?;
    let term_count = |text: &str| {
        rules
            .check(text, Scope::Paragraph, &whole_sentence(text))
            .iter()
            .filter(|matched| matched.rule == TERMS)
            .count()
    };
    assert_eq!(term_count("An auditor and unaudited code."), 0);
    assert_eq!(term_count("The inspection."), 1);
    assert_eq!(term_count("An audit."), 1);
    // The rule escapes the names, and it still reports a name that is also a term.
    assert_eq!(term_count("node.js and nodexjs."), 1);
    Ok(())
}

#[test]
fn a_name_that_overlaps_its_term_in_the_text_is_no_finding() -> TestResult {
    let terms = BTreeMap::from([
        (
            "block quote".to_string(),
            vec!["quote".to_string(), "quote or list".to_string(), "quotes or lists".to_string()],
        ),
        ("fix".to_string(), vec!["auto-fix".to_string()]),
    ]);
    let rules = Rules::new(&terms)?;
    let matched_aliases = |text: &str| -> Vec<String> {
        let matches = rules.check(text, Scope::Paragraph, &whole_sentence(text));
        matches
            .iter()
            .filter(|matched| matched.rule == TERMS)
            .map(|matched| text[matched.span.byte_range()].to_string())
            .collect()
    };
    // The text writes the term, and each name that overlaps it is a part of the term.
    assert_eq!(matched_aliases("A block quote."), Vec::<String>::new());
    assert_eq!(matched_aliases("A Block Quote or list."), Vec::<String>::new());
    assert_eq!(matched_aliases("Levels of block quotes or lists."), Vec::<String>::new());
    // A name apart from the term is still a finding.
    assert_eq!(matched_aliases("A quote or list."), ["quote or list"]);
    assert_eq!(matched_aliases("A block quote and a quote."), ["quote"]);
    // A name that contains the whole term does not write the term.
    assert_eq!(matched_aliases("An auto-fix."), ["auto-fix"]);
    Ok(())
}

#[test]
fn a_line_break_inside_a_sentence_can_split_a_name_or_a_term() -> TestResult {
    let terms = BTreeMap::from([
        ("check".to_string(), vec!["code audit".to_string()]),
        ("block quote".to_string(), vec!["quote".to_string()]),
    ]);
    let rules = Rules::new(&terms)?;
    let messages = |text: &str| -> Vec<String> {
        let matches = rules.check(text, Scope::Paragraph, &whole_sentence(text));
        matches.into_iter().filter(|matched| matched.rule == TERMS).map(|matched| matched.message).collect()
    };
    assert_eq!(messages("Run a code\naudit."), ["Use the term of the project, 'check', in place of 'code audit'."]);
    assert_eq!(messages("Read the code.\nAudit reports follow."), Vec::<String>::new());
    // The text writes the term over two lines, so its second word alone is not a finding.
    assert_eq!(messages("Read the block\nquote."), Vec::<String>::new());
    Ok(())
}

#[test]
fn rules_share_the_compiled_terms_of_one_table_and_have_none_without_names() -> TestResult {
    let (one, two) = (Rules::new(&terms_table())?, Rules::new(&terms_table())?);
    assert!(matches!((&one.terms, &two.terms), (Some(a), Some(b)) if Arc::ptr_eq(a, b)));
    let empty = Rules::new(&BTreeMap::from([("check".to_string(), Vec::new())]))?;
    assert!(empty.terms.is_none());
    assert!(default_rules()?.terms.is_none());
    Ok(())
}
