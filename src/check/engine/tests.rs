// SPDX-License-Identifier: MIT

use std::collections::{BTreeMap, BTreeSet};

use crate::outcome::diagnostic::Finding;
use crate::project::{File, Project};
use crate::prose::rules::RULES;
use crate::rules::BUILTIN_RULES;
use crate::settings::config::Config;

use super::{Stdin, check_text, run, run_with_texts};
use crate::parse::{Place, parse_named};
use crate::text::position::ByteOffset;

struct CommentForm {
    file_name: &'static str,
    head: &'static str,
    prefix: &'static str,
    blank: &'static str,
    tail: &'static str,
}

#[test]
fn builtin_rule_docs_trigger_on_bad_and_pass_on_good() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let mut paths = Vec::new();
    let mut texts = BTreeMap::new();
    let mut pairs = Vec::new();
    for (index, rule) in BUILTIN_RULES.iter().enumerate() {
        let doc = rule.doc();
        // A rule without examples, such as `unreadable`, reports a fault that no text can show.
        if doc.bad_example.is_empty() {
            continue;
        }
        let bad_key = format!("bad_{index}_{}", doc.file_name);
        let good_key = format!("good_{index}_{}", doc.file_name);
        paths.push(bad_key.clone());
        paths.push(good_key.clone());
        texts.insert(bad_key.clone(), doc.bad_example);
        texts.insert(good_key.clone(), doc.good_example);
        pairs.push((rule.id(), bad_key, good_key));
    }
    // A doc format reads a doc comment only where the project names that format.
    // The rule `malformed-doc-comment` needs a doc format.
    let config = Config { doc_formats: crate::parse::DocFormatByLanguage::all(), ..Config::for_tests() };
    let mut project = Project::new(dir.path().to_path_buf(), Some(config));
    let findings = run_with_texts(dir.path(), &paths, &mut project, &texts)?.findings;
    for (id, bad_key, good_key) in pairs {
        assert!(
            findings.iter().any(|item| item.path.as_ref() == bad_key && item.finding.rule_id == id),
            "expected built-in rule {id} to fire on bad doc"
        );
        assert!(
            !findings.iter().any(|item| item.path.as_ref() == good_key && item.finding.rule_id == id),
            "expected built-in rule {id} not to fire on good doc"
        );
    }
    Ok(())
}

#[test]
fn a_file_that_the_check_cannot_read_receives_a_finding_and_the_other_files_are_checked()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let texts = BTreeMap::from([("b.md".to_string(), "You may stop.\n".to_string())]);
    let paths = vec!["a.md".to_string(), "b.md".to_string()];
    let mut project = Project::new(dir.path().to_path_buf(), Some(Config::for_tests()));
    let findings = run_with_texts(dir.path(), &paths, &mut project, &texts)?.findings;
    let rules: Vec<(&str, &str)> = findings.iter().map(|item| (&*item.path, item.finding.rule_id)).collect();
    assert_eq!(rules, [("a.md", "unreadable"), ("b.md", "modals")]);
    Ok(())
}

#[test]
fn a_comment_and_a_markdown_file_receive_the_same_finding() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let texts = BTreeMap::from([
        ("a.py".to_string(), "# Do not leave out a step.\n".to_string()),
        ("b.md".to_string(), "Do not leave out a step.\n".to_string()),
    ]);
    let paths: Vec<String> = texts.keys().cloned().collect();
    let mut project = Project::new(dir.path().to_path_buf(), Some(Config::for_tests()));
    let findings = run_with_texts(dir.path(), &paths, &mut project, &texts)?.findings;
    let phrasal_paths: Vec<&str> =
        findings.iter().filter(|item| item.finding.rule_id == "phrasal-verbs").map(|item| &*item.path).collect();
    assert_eq!(phrasal_paths, ["a.py", "b.md"]);
    Ok(())
}

#[test]
fn three_backticks_in_a_line_open_a_code_span() -> Result<(), Box<dyn std::error::Error>> {
    let text = "# The ```cpp block, then the ```text block.\n";
    let config = Config::for_tests();
    let prose = parse_named("a.py", text, &config.parse_settings()).ok_or("expected Python comments")?.prose;
    let units: Vec<(&str, Option<Place>)> =
        prose.units.iter().map(|unit| (unit.text.as_str(), unit.place(ByteOffset::ZERO))).collect();
    let masked = format!("The {}text block.", "*".repeat(20));
    assert_eq!(units, [(masked.as_str(), Some(Place::on(1, 2)))]);
    Ok(())
}

#[test]
fn check_text_matches_run_for_code_markdown_excluded_and_unsupported() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let config = Config { exclude: vec!["skip.py".to_string()], ..Config::for_tests() };

    let py_text = "# This should hold one item; and more.\n";
    let md_text = "Note that the parser works. Second sentence.\n";
    let py_direct = check_text(&File::of("a.py", py_text, &config), py_text)?;
    let md_direct = check_text(&File::of("b.md", md_text, &config), md_text)?;
    assert_ne!(py_direct, Vec::new());
    assert_ne!(md_direct, Vec::new());
    assert_eq!(check_text(&File::of("skip.py", py_text, &config), py_text)?, Vec::new());
    assert_eq!(check_text(&File::of("data.bin", "binary\n", &config), "binary\n")?, Vec::new());

    let mut project = Project::new(dir.path().to_path_buf(), Some(config));
    let stdin = Stdin { path: "a.py".to_string(), text: py_text.to_string() };
    let run_py: Vec<_> = run(dir.path(), &["a.py".to_string()], &mut project, Some(&stdin))?
        .findings
        .into_iter()
        .map(|item| item.finding)
        .collect();
    assert_eq!(py_direct, run_py);

    let md_stdin = Stdin { path: "b.md".to_string(), text: md_text.to_string() };
    let run_md: Vec<_> = run(dir.path(), &["b.md".to_string()], &mut project, Some(&md_stdin))?
        .findings
        .into_iter()
        .map(|item| item.finding)
        .collect();
    assert_eq!(md_direct, run_md);
    Ok(())
}

fn rules_of(text: &str, path: &str, config: &Config) -> Result<Vec<(usize, &'static str)>, Box<dyn std::error::Error>> {
    Ok(check_text(&File::of(path, text, config), text)?
        .iter()
        .map(|finding| (finding.line.get(), finding.rule_id))
        .collect())
}

#[test]
fn a_restructuredtext_file_receives_the_rules_of_prose_as_a_markdown_file_does()
-> Result<(), Box<dyn std::error::Error>> {
    let rst = "Title\n=====\n\nNote that ``code`` works.\n\n::\n\n   Note that literal text is code.\n";
    let reported_rules = rules_of(rst, "a.rst", &Config::for_tests())?;
    assert!(reported_rules.contains(&(4, "ceremony")), "{reported_rules:?}");
    assert!(!reported_rules.iter().any(|(number, _)| *number == 8), "{reported_rules:?}");
    Ok(())
}

#[test]
fn a_restructuredtext_comment_with_a_directive_works_as_an_html_comment_of_markdown()
-> Result<(), Box<dyn std::error::Error>> {
    let rst = "Intro.\n\n.. tersely-ignore-next-line[ceremony]: the next line quotes a guide.\nNote that it works.\n\nNote that it ends.\n";
    let reported_rules = rules_of(rst, "a.rst", &Config::for_tests())?;
    assert!(!reported_rules.contains(&(4, "ceremony")), "{reported_rules:?}");
    assert!(reported_rules.contains(&(6, "ceremony")), "{reported_rules:?}");
    assert!(!reported_rules.contains(&(3, "unused-suppression")), "{reported_rules:?}");
    Ok(())
}

#[test]
fn a_restructuredtext_file_strips_the_project_labels_as_a_markdown_file_does() -> Result<(), Box<dyn std::error::Error>>
{
    let config = || Config { paragraph_tags: vec!["Cause:".to_string()], ..Config::for_tests() };
    let tagged = rules_of("Cause: Note that it works.\n", "a.rst", &config())?;
    let plain = rules_of("Note that it works.\n", "a.rst", &Config::for_tests())?;
    assert_eq!(
        tagged.iter().map(|(_, rule_id)| *rule_id).collect::<Vec<_>>(),
        plain.iter().map(|(_, rule_id)| *rule_id).collect::<Vec<_>>()
    );
    let text = "Cause: Note that it works.\n";
    let findings = check_text(&File::of("a.rst", text, &config()), text)?;
    let ceremony = findings.iter().find(|finding| finding.rule_id == "ceremony").ok_or("no ceremony finding")?;
    assert_eq!(ceremony.column.get(), 8);
    Ok(())
}

/// Checks `text` as the file `path` with the configuration `Config::for_tests()`, under which every rule is active.
fn check_default(path: &str, text: &str) -> Result<Vec<Finding>, Box<dyn std::error::Error>> {
    Ok(check_text(&File::of(path, text, &Config::for_tests()), text)?)
}

#[test]
fn a_judged_run_on_the_first_line_of_a_file_receives_its_finding() -> Result<(), Box<dyn std::error::Error>> {
    let findings = check_default("a.rs", "// name   value\n// key    thing\nfn f() {}\n")?;
    assert_eq!(
        findings
            .iter()
            .filter(|finding| finding.rule_id == "aligned")
            .map(|finding| finding.line.get())
            .collect::<Vec<_>>(),
        [1]
    );
    let findings = check_default("a.rs", "// let mut x = 1;\n// x += compute(y);\n// return x;\nfn f() {}\n")?;
    assert_eq!(
        findings
            .iter()
            .filter(|finding| finding.rule_id == "code-like-comment")
            .map(|finding| finding.line.get())
            .collect::<Vec<_>>(),
        [1]
    );
    Ok(())
}

#[test]
fn a_positive_example_of_each_rule_receives_a_finding_of_the_rule_and_a_negative_one_receives_none()
-> Result<(), Box<dyn std::error::Error>> {
    for rule in RULES {
        let name = rule.reports_as();
        for example in rule.meta.examples.positive {
            let findings = check_default("a.md", &format!("{example}\n"))?;
            assert!(
                findings.iter().any(|finding| finding.rule_id == name),
                "{} misses {example:?}: {findings:?}",
                rule.meta.name
            );
        }
        for example in rule.meta.examples.negative {
            let findings = check_default("a.md", &format!("{example}\n"))?;
            assert!(
                !findings.iter().any(|finding| finding.rule_id == name),
                "{} reports {example:?}: {findings:?}",
                rule.meta.name
            );
        }
    }
    Ok(())
}

/// These rules have findings that differ between a Markdown file and a comment.
/// The comparison omits these rules.
const COMMENT_ONLY_RULES: &[&str] = &[
    "line-length",
    "ambiguous-sentence-boundary",
    "banner",
    "code-like-comment",
    "aligned",
    "cpp-line-comment",
    "exception-reason",
    "suppression",
];

/// Returns the one-line cases of `tests/word_cases.json`, the examples of the rules of prose and a few more sentences.
fn invariant_sentences() -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/word_cases.json");
    let cases_json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    let mut texts = Vec::new();
    for group in cases_json.as_object().ok_or("expected JSON object")?.values() {
        for kind in ["positive", "negative"] {
            for item in group[kind].as_array().ok_or("expected case array")? {
                texts.push(item.as_str().ok_or("expected string")?.to_string());
            }
        }
    }
    for rule in RULES {
        texts.extend(
            rule.meta.examples.positive.iter().chain(rule.meta.examples.negative).map(|example| (*example).to_string()),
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
fn a_name_that_has_the_mark_of_its_message_receives_no_code_name_finding() -> Result<(), Box<dyn std::error::Error>> {
    let doc_formats = crate::parse::DocFormatByLanguage::all();
    for (path, head, tail, notation, marked_name) in [
        ("a.md", "", "\n", "backticks", "`ParseTag`"),
        ("b.md", "<p>", "</p>\n", "<code>...</code>", "<code>ParseTag</code>"),
        ("a.rst", "", "\n", "double backticks", "``ParseTag``"),
        ("b.rst", "Read *the guide* first. ", "\n", "double backticks", "``ParseTag``"),
        ("b.scala", "/** Read [[Foo the guide]] first. ", " */\nclass A\n", "backticks", "`ParseTag`"),
        ("C.java", "/** Read {@link Foo the guide}. ", " */\nclass C {}\n", "{@code ...}", "{@code ParseTag}"),
        ("a.py", "def f():\n    \"\"\"Do it.\n\n    ", "\n    \"\"\"\n", "double backticks", "``ParseTag``"),
        ("a.js", "/** ", " */\nfunction f() {}\n", "backticks", "`ParseTag`"),
        ("a.ts", "/** ", " */\nfunction f() {}\n", "backticks", "`ParseTag`"),
        ("a.dart", "/// ", "\nvoid f() {}\n", "backticks", "`ParseTag`"),
        ("a.lua", "--- ", "\nlocal function f() end\n", "backticks", "`ParseTag`"),
        ("a.c", "// ", "\nint x;\n", "backticks", "`ParseTag`"),
        ("a.cpp", "/// ", "\nint f();\n", "backticks", "`ParseTag`"),
        ("a.rs", "/// ", "\nfn f() {}\n", "backticks", "`ParseTag`"),
        ("A.java", "/** ", " */\nclass A {}\n", "{@code ...}", "{@code ParseTag}"),
        ("B.java", "/// ", "\nclass B {}\n", "backticks", "`ParseTag`"),
        ("a.cs", "/// <summary>", "</summary>\nclass A {}\n", "<c>...</c>", "<c>ParseTag</c>"),
        ("b.cs", "/// <remarks><![CDATA[", "]]></remarks>\nclass B {}\n", "backticks", "`ParseTag`"),
        ("a.go", "package a\n\n// F calls it. ", "\nfunc F() {}\n", "a doc link, [ParseTag]", "[ParseTag]"),
        ("a.zig", "/// ", "\nfn f() void {}\n", "backticks", "`ParseTag`"),
        ("a.kt", "/** ", " */\nfun f() {}\n", "backticks", "`ParseTag`"),
        ("a.scala", "/** ", " */\nclass A\n", "backticks", "`ParseTag`"),
        ("a.swift", "/// ", "\nfunc f() {}\n", "backticks", "`ParseTag`"),
        ("a.rb", "# ", "\ndef f; end\n", "backticks", "`ParseTag`"),
        ("a.php", "<?php\n/**\n * The summary.\n *\n * ", "\n */\nfunction f() {}\n", "backticks", "`ParseTag`"),
    ] {
        let config = Config { doc_formats: doc_formats.clone(), ..Config::for_tests() };
        let messages_of = |name: &str| -> Result<Vec<String>, Box<dyn std::error::Error>> {
            let text = format!("{head}Call {name} here.{tail}");
            let findings = check_text(&File::of(path, &text, &config), &text)?;
            Ok(findings
                .into_iter()
                .filter(|finding| finding.rule_id == "code-name")
                .map(|finding| finding.message.to_string())
                .collect())
        };
        let message = format!("'ParseTag' looks like a name of code: mark it as code with {notation}");
        assert_eq!(messages_of("ParseTag")?, [message], "{path}");
        assert_eq!(messages_of(marked_name)?, Vec::<String>::new(), "{path}");
    }
    Ok(())
}

#[test]
fn a_directive_after_the_text_of_a_line_of_html_covers_that_line() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config { doc_formats: crate::parse::DocFormatByLanguage::all(), ..Config::for_tests() };
    let html = [
        "<div>",
        "<p>You should run it.</p> <!-- tersely-ignore[modals]: the line quotes a guide. -->",
        "<p>You should stop it.</p> <!-- a note -->",
        "</div>",
    ];
    for (path, prefix, tail) in
        [("a.md", "", ""), ("a.rs", "/// ", "fn f() {}\n"), ("a.swift", "/// ", "func f() {}\n")]
    {
        let text = html.map(|line| [prefix, line, "\n"].concat()).concat() + tail;
        let findings = check_text(&File::of(path, &text, &config), &text)?;
        let modal_lines: Vec<usize> =
            findings.iter().filter(|finding| finding.rule_id == "modals").map(|finding| finding.line.get()).collect();
        assert_eq!(modal_lines, [3], "{path}");
        assert!(findings.iter().all(|finding| !finding.rule_id.contains("suppression")), "{path}");
    }
    Ok(())
}

#[test]
fn a_name_that_its_format_cannot_mark_receives_no_code_name_finding() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config { doc_formats: crate::parse::DocFormatByLanguage::all(), ..Config::for_tests() };
    for (path, text) in [
        ("a.php", "<?php\n/**\n * Call ParseTag here.\n */\nfunction f() {}\n"),
        ("a.ps1", "<#\n.SYNOPSIS\nCall ParseTag here.\n#>\nfunction f {}\n"),
        (
            "a.go",
            "package a\n\n// F calls parseTag and New(ParseTag(x)) here.\n//\n// # The ParseTag name\nfunc F() {}\n",
        ),
        ("b.php", "<?php\n/**\n * It runs.\n *\n * Read {@see Foo the ParseTag label} here.\n */\nfunction f() {}\n"),
        ("a.scala", "/** Read [[Foo the ParseTag label]] here. */\nclass A\n"),
        ("A.java", "/** Read {@index \"ParseTag here\"} and {@literal the ParseTag one} now. */\nclass A {}\n"),
        ("a.swift", "/// The logo.\n///\n/// @Image(source: \"a.png\", alt: \"The ParseTag logo.\")\nfunc f() {}\n"),
        ("a.cs", "/// <summary><![CDATA[Call ParseTag here.]]></summary>\nclass A {}\n"),
        (
            "b.rst",
            "Read ParseTag_ first.\n\nRead `ParseTag`_ first.\n\n.. image:: a.png\n   :alt: The ParseTag logo\n\n.. toctree::\n   :caption: The ParseTag guide\n\n.. _ParseTag: https://a.example\n",
        ),
        (
            "a.ts",
            "/**\n * Do it.\n * @example <caption>Call the ParseTag function here</caption>\n * f()\n */\nfunction f() {}\n",
        ),
        (
            "a.rst",
            "Read *the ParseTag one*, `the ParseTag guide <https://a.example>`_ and :ref:`the ParseTag label <x>`.\n",
        ),
        ("a.md", "---\ndescription: Call ParseTag here.\n---\n\n<img src=\"a.png\" alt=\"Call ParseTag here.\">\n"),
    ] {
        let findings = check_text(&File::of(path, text, &config), text)?;
        assert!(findings.iter().all(|finding| finding.rule_id != "code-name"), "{path}");
    }
    // An author can mark each name here, because the name fills its construct or is in text that accepts markup.
    // The CDATA section ends with blanks, which are not part of the text of its line.
    for (path, text) in [
        ("a.rst", "Call `ParseTag` first.\n"),
        ("a.rst", "Call *ParseTag* first.\n"),
        ("a.rst", ".. code-block:: c\n   :caption: The ParseTag function\n\n   f();\n"),
        ("A.java", "/** Read {@literal ParseTag} now. */\nclass A {}\n"),
        ("a.cs", "/// <summary>Read <![CDATA[the note  ]]>\n/// ParseTag runs here.</summary>\nclass A {}\n"),
    ] {
        let findings = check_text(&File::of(path, text, &config), text)?;
        assert!(findings.iter().any(|finding| finding.rule_id == "code-name"), "{path} {text}");
    }
    let plain_go_comment = "package a\n\nfunc F() {\n\t// Call parseTag here.\n\tg()\n}\n";
    let findings = check_text(&File::of("a.go", plain_go_comment, &config), plain_go_comment)?;
    assert!(findings.iter().any(|finding| finding.rule_id == "code-name"));
    Ok(())
}

#[test]
fn the_same_prose_receives_the_same_findings_in_each_kind_of_comment_and_in_markdown()
-> Result<(), Box<dyn std::error::Error>> {
    let texts = invariant_sentences()?;
    let forms = [
        CommentForm { file_name: "a.md", head: "", prefix: "", blank: "", tail: "\n" },
        CommentForm { file_name: "a.py", head: "x = 1\n", prefix: "# ", blank: "#", tail: "" },
        CommentForm { file_name: "a.sh", head: "x=1\n", prefix: "# ", blank: "#", tail: "" },
        CommentForm { file_name: "a.cpp", head: "int x = 1;\n", prefix: "// ", blank: "//", tail: "" },
        CommentForm { file_name: "a.go", head: "package a\n", prefix: "// ", blank: "//", tail: "" },
        CommentForm { file_name: "a.rs", head: "fn f() {}\n", prefix: "/// ", blank: "///", tail: "fn g() {}\n" },
        // Javadoc reads a `/** */` comment as HTML, where a blank line ends no paragraph and `##` produces no heading.
        // In its Markdown comments of `///`, Javadoc reads the prose as the other forms do.
        CommentForm { file_name: "A.java", head: "class A {}\n", prefix: "/// ", blank: "///", tail: "class B {}\n" },
        CommentForm { file_name: "a.hpp", head: "int x = 1;\n", prefix: "/// ", blank: "///", tail: "int y = 2;\n" },
        CommentForm { file_name: "a.kt", head: "class A\n/**\n", prefix: " * ", blank: " *", tail: " */\nclass B\n" },
        CommentForm { file_name: "a.jl", head: "x = 1\n", prefix: "#: ", blank: "#:", tail: "y = 2\n" },
    ];
    let shape_of = |form: &CommentForm| {
        let mut body = vec![format!("{}The cases follow.", form.prefix), form.blank.trim_end().to_string()];
        for text in &texts {
            body.push(format!("{}{text}", form.prefix));
            body.push(form.blank.trim_end().to_string());
        }
        let content = format!("{}{}\n{}", form.head, body.join("\n"), form.tail);
        let first_line = form.head.matches('\n').count() + 3;
        let prefix_chars = form.prefix.chars().count();
        // The format of each form of a doc comment reads the prose of that form.
        // So each language names its format here.
        let doc_formats = crate::parse::DocFormatByLanguage::all().with_custom_format("julia", &["#:"], &[], &[]);
        let config = Config { doc_formats, ..Config::for_tests() };
        let findings = check_text(&File::of(form.file_name, &content, &config), &content)?;
        Ok::<_, Box<dyn std::error::Error>>(
            findings
                .iter()
                .filter(|finding| !COMMENT_ONLY_RULES.contains(&finding.rule_id) && finding.line.get() >= first_line)
                .map(|finding| {
                    (
                        (finding.line.get() - first_line) / 2,
                        finding.rule_id,
                        finding.column.get().saturating_sub(prefix_chars),
                    )
                })
                .collect::<BTreeSet<_>>(),
        )
    };
    let reference = shape_of(&forms[0])?;
    for form in &forms[1..] {
        let actual_shape = shape_of(form)?;
        let missing: Vec<_> =
            reference.difference(&actual_shape).map(|(i, rule_id, _)| (&texts[*i], rule_id)).collect();
        let extra: Vec<_> = actual_shape.difference(&reference).map(|(i, rule_id, _)| (&texts[*i], rule_id)).collect();
        assert!(missing.is_empty() && extra.is_empty(), "{}: missing={missing:?} extra={extra:?}", form.file_name);
    }
    Ok(())
}
