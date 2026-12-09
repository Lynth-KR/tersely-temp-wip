// SPDX-License-Identifier: MIT
//! This module orchestrates single-file classification, rule evaluation, and streaming prose checks.

mod file;
mod pipeline;

pub(crate) use file::classify_source;
#[cfg(test)]
pub(crate) use file::document_format;
#[cfg(test)]
pub(crate) use file::{markdown_findings, source_findings};
#[cfg(test)]
pub(crate) use pipeline::run_with_texts;
pub(crate) use pipeline::{Reuse, Stdin, check_text, check_text_for_fix, run, run_for_fix};

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use crate::config::{Config, Resolver};
    use crate::diagnostic::Finding;
    use crate::prose::rules::DEFINITIONS;
    use crate::rules::BUILTIN_RULES;

    use super::{Stdin, check_text, classify_source, run, run_with_texts};
    use crate::comments::extract::comments_of;
    use crate::document::Place;
    use crate::prose::{comment_format, read_segments};

    #[test]
    fn builtin_rule_docs_trigger_on_bad_and_pass_on_good() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let mut paths = Vec::new();
        let mut texts = BTreeMap::new();
        let mut pairs = Vec::new();
        for (idx, rule) in BUILTIN_RULES.iter().enumerate() {
            let doc = rule.doc();
            let bad_key = format!("bad_{idx}_{}", doc.name);
            let good_key = format!("good_{idx}_{}", doc.name);
            paths.push(bad_key.clone());
            paths.push(good_key.clone());
            texts.insert(bad_key.clone(), doc.bad);
            texts.insert(good_key.clone(), doc.good);
            pairs.push((rule.id(), bad_key, good_key));
        }
        let mut resolver = Resolver::new(dir.path().to_path_buf(), Some(Config::default()));
        let found = run_with_texts(dir.path(), &paths, &mut resolver, &texts)?;
        for (id, bad_key, good_key) in pairs {
            assert!(
                found.iter().any(|f| f.path.as_ref() == bad_key && f.finding.rule == id),
                "expected built-in rule {id} to fire on bad doc"
            );
            assert!(
                !found.iter().any(|f| f.path.as_ref() == good_key && f.finding.rule == id),
                "expected built-in rule {id} not to fire on good doc"
            );
        }
        Ok(())
    }

    #[test]
    fn a_comment_and_a_markdown_file_get_the_same_finding() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let texts = BTreeMap::from([
            ("a.py".to_string(), "# Do not leave out a step.\n".to_string()),
            ("b.md".to_string(), "Do not leave out a step.\n".to_string()),
        ]);
        let paths: Vec<String> = texts.keys().cloned().collect();
        let mut resolver = Resolver::new(dir.path().to_path_buf(), Some(Config::default()));
        let found = run_with_texts(dir.path(), &paths, &mut resolver, &texts)?;
        let phrasal: Vec<&str> = found.iter().filter(|f| f.finding.rule == "PhrasalVerbs").map(|f| &*f.path).collect();
        assert_eq!(phrasal, ["a.py", "b.md"]);
        Ok(())
    }

    #[test]
    fn three_backticks_in_a_line_open_a_code_span() -> Result<(), Box<dyn std::error::Error>> {
        let text = "# The ```cpp block, then the ```text block.\n";
        let config = Config::default();
        let comments = comments_of("a.py", text).ok_or("expected Python comments")?;
        let source = classify_source("a.py", text, &config, comments);
        let view = read_segments(comment_format(), &source.classified.segments);
        let units: Vec<(&str, Option<Place>)> =
            view.units.iter().map(|unit| (unit.text.as_str(), unit.place(0))).collect();
        let masked = format!("The {}text block.", "*".repeat(20));
        assert_eq!(units, [(masked.as_str(), Some(Place::on(1, 2)))]);
        Ok(())
    }

    #[test]
    fn check_text_matches_run_for_code_markdown_excluded_and_unsupported() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let cfg = Config { exclude: vec!["skip.py".to_string()], ..Config::default() };

        let py_text = "# This should hold one item; and more.\n";
        let md_text = "Note that the parser works. Second sentence.\n";
        let py_direct = check_text("a.py", py_text, &cfg)?;
        let md_direct = check_text("b.md", md_text, &cfg)?;
        assert_ne!(py_direct, Vec::new());
        assert_ne!(md_direct, Vec::new());
        assert_eq!(check_text("skip.py", py_text, &cfg)?, Vec::new());
        assert_eq!(check_text("data.bin", "binary\n", &cfg)?, Vec::new());

        let mut resolver = Resolver::new(dir.path().to_path_buf(), Some(cfg));
        let stdin = Stdin { path: "a.py".to_string(), text: py_text.to_string() };
        let run_py: Vec<_> = run(dir.path(), &["a.py".to_string()], &mut resolver, Some(&stdin))?
            .into_iter()
            .map(|f| f.finding)
            .collect();
        assert_eq!(py_direct, run_py);

        let md_stdin = Stdin { path: "b.md".to_string(), text: md_text.to_string() };
        let run_md: Vec<_> = run(dir.path(), &["b.md".to_string()], &mut resolver, Some(&md_stdin))?
            .into_iter()
            .map(|f| f.finding)
            .collect();
        assert_eq!(md_direct, run_md);
        Ok(())
    }

    fn rules_of(
        text: &str,
        path: &str,
        config: &Config,
    ) -> Result<Vec<(usize, &'static str)>, Box<dyn std::error::Error>> {
        Ok(check_text(path, text, config)?.iter().map(|f| (f.line, f.rule)).collect())
    }

    #[test]
    fn a_restructuredtext_file_gets_the_rules_of_prose_as_a_markdown_file_does()
    -> Result<(), Box<dyn std::error::Error>> {
        let rst = "Title\n=====\n\nNote that ``code`` works.\n\n::\n\n   Note that literal text is code.\n";
        let got = rules_of(rst, "a.rst", &Config::default())?;
        assert!(got.contains(&(4, "Ceremony")), "{got:?}");
        assert!(!got.iter().any(|(line, _)| *line == 8), "{got:?}");
        Ok(())
    }

    #[test]
    fn a_restructuredtext_comment_with_a_directive_works_as_an_html_comment_of_markdown()
    -> Result<(), Box<dyn std::error::Error>> {
        let rst = "Intro.\n\n.. tersely: ignore-next-line[Ceremony] the next line quotes a guide\nNote that it works.\n\nNote that it ends.\n";
        let found = rules_of(rst, "a.rst", &Config::default())?;
        assert!(!found.contains(&(4, "Ceremony")), "{found:?}");
        assert!(found.contains(&(6, "Ceremony")), "{found:?}");
        assert!(!found.contains(&(3, "UnusedSuppression")), "{found:?}");
        Ok(())
    }

    #[test]
    fn a_restructuredtext_file_strips_the_project_labels_as_a_markdown_file_does()
    -> Result<(), Box<dyn std::error::Error>> {
        let config = || Config { paragraph_tags: vec!["Cause:".to_string()], ..Config::default() };
        let tagged = rules_of("Cause: Note that it works.\n", "a.rst", &config())?;
        let plain = rules_of("Note that it works.\n", "a.rst", &Config::default())?;
        assert_eq!(tagged.iter().map(|f| f.1).collect::<Vec<_>>(), plain.iter().map(|f| f.1).collect::<Vec<_>>());
        let found = check_text("a.rst", "Cause: Note that it works.\n", &config())?;
        let ceremony = found.iter().find(|f| f.rule == "Ceremony").ok_or("no Ceremony finding")?;
        assert_eq!(ceremony.column, 8);
        Ok(())
    }

    /// Checks `text` as the file `path` under the default configuration, with every rule active.
    fn found_in(path: &str, text: &str) -> Result<Vec<Finding>, Box<dyn std::error::Error>> {
        Ok(check_text(path, text, &Config::default())?)
    }

    #[test]
    fn a_positive_example_of_each_rule_gets_a_finding_of_the_rule_and_a_negative_one_gets_none()
    -> Result<(), Box<dyn std::error::Error>> {
        for definition in DEFINITIONS {
            let name = definition.reports_as();
            for example in definition.examples.positive {
                let found = found_in("a.md", &format!("{example}\n"))?;
                assert!(found.iter().any(|f| f.rule == name), "{} misses {example:?}: {found:?}", definition.name);
            }
            for example in definition.examples.negative {
                let found = found_in("a.md", &format!("{example}\n"))?;
                assert!(!found.iter().any(|f| f.rule == name), "{} reports {example:?}: {found:?}", definition.name);
            }
        }
        Ok(())
    }

    /// The rules about comments in code, which a Markdown file does not get.
    const COMMENT_ONLY_RULES: &[&str] = &[
        "LineLength",
        "LineBreak",
        "Banner",
        "CommentedOutCode",
        "Aligned",
        "CppLineComment",
        "ExceptionReason",
        "Suppression",
    ];

    /// Returns the one-line cases of `tests/word_cases.json`, the examples of the rules of prose and a few more.
    fn invariant_sentences() -> Result<Vec<String>, Box<dyn std::error::Error>> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/word_cases.json");
        let val: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path)?)?;
        let mut texts = Vec::new();
        for group in val.as_object().ok_or("expected JSON object")?.values() {
            for kind in ["positive", "negative"] {
                for item in group[kind].as_array().ok_or("expected case array")? {
                    texts.push(item.as_str().ok_or("expected string")?.to_string());
                }
            }
        }
        for definition in DEFINITIONS {
            texts.extend(
                definition.examples.positive.iter().chain(definition.examples.negative).map(|e| (*e).to_string()),
            );
        }
        texts.retain(|text| !text.contains('\n'));
        for extra in [
            "the count",
            "No message: the runner reports it.",
            "One is here. Two is here.",
            "The café is open.",
            "The name `café` has an accent.",
        ] {
            texts.push(extra.to_string());
        }
        Ok(texts)
    }

    #[test]
    fn the_same_prose_gets_the_same_findings_in_each_kind_of_comment_and_in_markdown()
    -> Result<(), Box<dyn std::error::Error>> {
        let texts = invariant_sentences()?;
        let forms: &[(&str, &str, &str, &str, &str)] = &[
            ("a.md", "", "", "", "\n"),
            ("a.py", "x = 1\n", "# ", "#", ""),
            ("a.sh", "x=1\n", "# ", "#", ""),
            ("a.cpp", "int x = 1;\n", "// ", "//", ""),
            ("a.go", "package a\n", "// ", "//", ""),
            ("a.rs", "fn f() {}\n", "/// ", "///", "fn g() {}\n"),
            ("A.java", "class A {}\n/**\n", " * ", " *", " */\nclass B {}\n"),
            ("a.hpp", "int x = 1;\n", "/// ", "///", "int y = 2;\n"),
            ("a.kt", "class A\n/**\n", " * ", " *", " */\nclass B\n"),
        ];
        let shape_of = |&(name, head, prefix, blank, tail): &(&str, &str, &str, &str, &str)| {
            let mut body = vec![format!("{prefix}The cases follow."), blank.trim_end().to_string()];
            for text in &texts {
                body.push(format!("{prefix}{text}"));
                body.push(blank.trim_end().to_string());
            }
            let content = format!("{head}{}\n{tail}", body.join("\n"));
            let first_line = head.matches('\n').count() + 3;
            let prefix_len = prefix.chars().count();
            let found = found_in(name, &content)?;
            Ok::<_, Box<dyn std::error::Error>>(
                found
                    .iter()
                    .filter(|f| !COMMENT_ONLY_RULES.contains(&f.rule) && f.line >= first_line)
                    .map(|f| ((f.line - first_line) / 2, f.rule, f.column.saturating_sub(prefix_len)))
                    .collect::<BTreeSet<_>>(),
            )
        };
        let reference = shape_of(&forms[0])?;
        for form in &forms[1..] {
            let got = shape_of(form)?;
            let missing: Vec<_> = reference.difference(&got).map(|(i, r, _)| (&texts[*i], r)).collect();
            let extra: Vec<_> = got.difference(&reference).map(|(i, r, _)| (&texts[*i], r)).collect();
            assert!(missing.is_empty() && extra.is_empty(), "{}: missing={missing:?} extra={extra:?}", form.0);
        }
        Ok(())
    }
}
