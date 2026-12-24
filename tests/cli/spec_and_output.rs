// SPDX-License-Identifier: MIT
//! This file tests the unified prose spec, formats, options, and CLI surface.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;

use crate::harness::{
    COMMENT_FILE, CliRun, MARKDOWN_FILE, PHRASAL, PLEASE, ParsedFinding, TestResult, git_init, parse_findings,
    parse_json, run_check, write_files,
};

fn check_repo(files: &[(&str, &str)], args: &[&str]) -> TestResult<CliRun> {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_files(temp_dir.path(), files)?;
    let run = run_check(temp_dir.path(), args)?;
    let output_file = temp_dir.path().join("out.txt");
    if output_file.is_file() {
        let mut combined = run.stdout;
        combined.push_str(&fs::read_to_string(output_file)?);
        return Ok(CliRun { code: run.code, stdout: combined, stderr: run.stderr });
    }
    Ok(run)
}

fn check_both(args: &[&str]) -> TestResult<CliRun> {
    check_repo(&[("a.py", COMMENT_FILE), ("a.md", MARKDOWN_FILE)], args)
}

fn findings_for_path<'a>(items: &'a [ParsedFinding], path: &str) -> Vec<&'a ParsedFinding> {
    items.iter().filter(|finding| finding.path == path).collect()
}

fn code_name_matches(files: &[(&str, &str)]) -> TestResult<Vec<(String, String)>> {
    let run = check_repo(files, &["--min-severity", "suggestion"])?;
    parse_findings(&run.stdout)?
        .into_iter()
        .filter(|finding| finding.rule == "code-name")
        .map(|finding| {
            let quoted = finding
                .message
                .split('\'')
                .nth(1)
                .ok_or_else(|| format!("missing quoted name: {}", finding.message))?;
            Ok((finding.path, quoted.to_string()))
        })
        .collect()
}

#[test]
fn same_rule_has_identical_output_and_column_offset_in_comment_and_markdown() -> TestResult {
    let run = check_both(&[])?;
    assert_eq!(run.code, 1, "{}", run.stderr);
    let items = parse_findings(&run.stdout)?;
    for path in ["a.py", "a.md"] {
        let path_findings = findings_for_path(&items, path);
        let details: Vec<_> = path_findings
            .iter()
            .map(|finding| (finding.severity.as_str(), finding.rule.as_str(), finding.message.as_str()))
            .collect();
        assert_eq!(details, [("error", "phrasal-verbs", PHRASAL), ("warning", "please", PLEASE)]);
        let expected_line_numbers = if path == "a.py" { [1, 2] } else { [1, 3] };
        assert_eq!(path_findings.iter().map(|finding| finding.line_number).collect::<Vec<_>>(), expected_line_numbers);
    }
    let comment = findings_for_path(&items, "a.py")[0];
    let markdown = findings_for_path(&items, "a.md")[0];
    assert_eq!(comment.column, markdown.column + 2);
    Ok(())
}

#[test]
fn severity_ignore_per_file_ignores_and_exclude_match_between_comment_and_markdown() -> TestResult {
    struct ConfigFilterCase<'a> {
        config: &'a str,
        expected_py: &'a [&'a str],
        expected_md: &'a [&'a str],
    }

    let severity_config = "severity = {phrasal-verbs = \"warning\", please = \"error\"}\n";
    let run = check_repo(&[("a.py", COMMENT_FILE), ("a.md", MARKDOWN_FILE), (".tersely.toml", severity_config)], &[])?;
    assert_eq!(run.code, 1, "{}", run.stderr);
    let items = parse_findings(&run.stdout)?;
    for path in ["a.py", "a.md"] {
        let reported: Vec<_> = findings_for_path(&items, path)
            .iter()
            .map(|finding| (finding.severity.as_str(), finding.rule.as_str()))
            .collect();
        assert_eq!(reported, [("warning", "phrasal-verbs"), ("error", "please")]);
    }

    let warning_only_run = check_repo(
        &[
            ("a.py", COMMENT_FILE),
            ("a.md", MARKDOWN_FILE),
            (
                ".tersely.toml",
                "severity = {phrasal-verbs = \"warning\"}\n[per-file-severity]\n\"*\" = { please = \"suggestion\" }\n",
            ),
        ],
        &[],
    )?;
    assert_eq!(warning_only_run.code, 0, "{}", warning_only_run.stderr);
    assert_eq!(
        parse_findings(&warning_only_run.stdout)?.into_iter().map(|finding| finding.severity).collect::<BTreeSet<_>>(),
        BTreeSet::from(["warning".to_string()])
    );

    let cases = [
        ConfigFilterCase {
            config: "severity = {phrasal-verbs = \"suggestion\"}\n",
            expected_py: &["please"],
            expected_md: &["please"],
        },
        ConfigFilterCase {
            config: "[per-file-severity]\n\"*.md\" = { phrasal-verbs = \"suggestion\" }\n",
            expected_py: &["phrasal-verbs", "please"],
            expected_md: &["please"],
        },
        ConfigFilterCase {
            config: "[per-file-severity]\n\"a.*\" = { phrasal-verbs = \"suggestion\", please = \"suggestion\" }\n",
            expected_py: &[],
            expected_md: &[],
        },
        ConfigFilterCase {
            config: "exclude = [\"*.md\"]\n",
            expected_py: &["phrasal-verbs", "please"],
            expected_md: &[],
        },
    ];
    for case in cases {
        let case_run =
            check_repo(&[("a.py", COMMENT_FILE), ("a.md", MARKDOWN_FILE), (".tersely.toml", case.config)], &[])?;
        let findings = parse_findings(&case_run.stdout)?;
        let py_rules: Vec<_> =
            findings_for_path(&findings, "a.py").iter().map(|finding| finding.rule.as_str()).collect();
        let md_rules: Vec<_> =
            findings_for_path(&findings, "a.md").iter().map(|finding| finding.rule.as_str()).collect();
        assert_eq!(py_rules, case.expected_py, "{}", case.config);
        assert_eq!(md_rules, case.expected_md, "{}", case.config);
    }

    let cli_excluded_run = check_both(&["--exclude", "a.*"])?;
    assert_eq!((cli_excluded_run.code, cli_excluded_run.stdout.as_str()), (0, ""));
    Ok(())
}

#[test]
fn code_name_treats_a_link_of_dart_as_code() -> TestResult {
    let files = [
        ("a.dart", "/// Calls [ServeMux.handle] and [ErrAbortHandler].\nvoid name() {}\n"),
        (".tersely.toml", "[doc-formats]\ndart = \"dartdoc\"\n"),
    ];
    assert_eq!(code_name_matches(&files)?, []);
    Ok(())
}

#[test]
fn code_name_handles_backticks_links_paths_generics_go_opening_labels_and_token_ignores() -> TestResult {
    let basic = [
        ("a.py", "x = 1\n# Call ordered_neighbour first, not `ordered_row`.\n"),
        ("a.md", "Call ordered_neighbour first, not `ordered_row`.\n"),
    ];
    let basic_run = check_repo(&basic, &["--min-severity", "suggestion"])?;
    let basic_names: Vec<_> = parse_findings(&basic_run.stdout)?
        .into_iter()
        .filter(|finding| finding.rule == "code-name")
        .map(|finding| (finding.path, finding.line_number, finding.severity))
        .collect();
    assert_eq!(
        basic_names,
        [("a.md".to_string(), 1, "suggestion".to_string()), ("a.py".to_string(), 2, "suggestion".to_string())]
    );

    // `go/doc` links a name in brackets, so the configuration names the format of Go.
    let links = [
        ("a.go", "// Name calls [ServeMux.Handle] and [ErrAbortHandler].\nfunc Name() {}\n"),
        ("a.py", "x = 1\n# Calls [ServeMux.handle] and [ErrAbortHandler].\n"),
        (".tersely.toml", "[doc-formats]\ngo = \"godoc\"\n"),
    ];
    assert_eq!(
        code_name_matches(&links)?,
        [("a.py".to_string(), "ServeMux".to_string()), ("a.py".to_string(), "ErrAbortHandler".to_string())]
    );

    let names = ["index_set::set_builder", "cPeriod{two}", "getValues(IloNumArray, IloNumVarArray)", "primaryKey()"];
    let mut md_text = String::new();
    let mut py_text = "x = 1\n".to_string();
    for name in names {
        writeln!(&mut md_text, "Use {name} here.")?;
        writeln!(&mut py_text, "# Use {name} here.")?;
    }
    let expected: Vec<_> = names
        .iter()
        .map(|name| ("a.md".to_string(), (*name).to_string()))
        .chain(names.iter().map(|name| ("a.py".to_string(), (*name).to_string())))
        .collect();
    assert_eq!(code_name_matches(&[("a.py", &py_text), ("a.md", &md_text)])?, expected);

    let generics = "int x = 1;\n// Wrap std::optional<std::string> and sumExpr<C> here.\n// Map std::map<int, std::vector<int>> now.\n";
    assert_eq!(
        code_name_matches(&[("a.cpp", generics)])?,
        [
            ("a.cpp".to_string(), "std::optional".to_string()),
            ("a.cpp".to_string(), "sumExpr".to_string()),
            ("a.cpp".to_string(), "std::map<int, std::vector<int>>".to_string()),
        ]
    );

    let go_source = "package a\n\n// isMask tells whether a token is a mask.\nfunc isMask() bool { return true }\n\n// A TerselyDoc is a document.\ntype TerselyDoc struct{}\n\n// Call IsMask first.\nvar x = 1\n";
    let go_config = (".tersely.toml", "[doc-formats]\ngo = \"godoc\"\n");
    assert_eq!(code_name_matches(&[("a.go", go_source), go_config])?, [("a.go".to_string(), "IsMask".to_string())]);

    let labels = "namespace dreamor_case {\nint x = 1;\n}  // namespace dreamor_case\n#endif  // DREAMOR_CASE_x\n";
    assert_eq!(code_name_matches(&[("a.cpp", labels)])?, Vec::<(String, String)>::new());

    let without_ignore = [("a.py", "x = 1\n# Call MyLib first.\n"), ("a.md", "Call MyLib first.\n")];
    assert_eq!(code_name_matches(&without_ignore)?.len(), 2);
    let with_ignore = [without_ignore[0], without_ignore[1], (".tersely.toml", "token-ignores = ['\\bMyLib\\b']\n")];
    assert_eq!(code_name_matches(&with_ignore)?, Vec::<(String, String)>::new());
    Ok(())
}

#[test]
fn get_passive_and_project_terms_act_the_same_in_comment_and_markdown() -> TestResult {
    let passive_files = [("a.py", "x = 1\n# The test gets run twice.\n"), ("a.md", "The test gets run twice.\n")];
    let raised = [passive_files[0], passive_files[1], (".tersely.toml", "severity = {passive-voice = \"warning\"}\n")];
    let passive_findings: Vec<_> = parse_findings(&check_repo(&raised, &[])?.stdout)?
        .into_iter()
        .map(|finding| (finding.path, finding.rule))
        .collect();
    assert_eq!(
        passive_findings,
        [("a.md".to_string(), "passive-voice".to_string()), ("a.py".to_string(), "passive-voice".to_string())]
    );
    assert_eq!(parse_findings(&check_repo(&passive_files, &[])?.stdout)?, Vec::new());

    let terms_config = "[terms]\nrow = [\"record\", \"entry\"]\n";
    let terms_files = [
        (".tersely.toml", terms_config),
        ("a.py", "x = 1\n# Each record is a recording of an `entry`.\n"),
        ("a.md", "Each Record is a recording of an `entry`.\n"),
    ];
    let terms_findings: Vec<_> = parse_findings(&check_repo(&terms_files, &[])?.stdout)?
        .into_iter()
        .map(|finding| {
            (
                finding.path,
                finding.severity,
                finding.rule,
                finding.message.starts_with("Use the term of the project, 'row', in place of"),
            )
        })
        .collect();
    assert_eq!(
        terms_findings,
        [
            ("a.md".to_string(), "warning".to_string(), "terms".to_string(), true),
            ("a.py".to_string(), "warning".to_string(), "terms".to_string(), true)
        ]
    );
    let ignored_run = check_repo(
        &[
            (".tersely.toml", "severity = {terms = \"suggestion\"}\n[terms]\nrow = [\"record\", \"entry\"]\n"),
            terms_files[1],
            terms_files[2],
        ],
        &[],
    )?;
    assert_eq!(parse_findings(&ignored_run.stdout)?, Vec::new());
    Ok(())
}

#[test]
fn select_ignore_directives_and_tags_act_the_same_in_comment_and_markdown() -> TestResult {
    let reason = "the sample quotes a phrase";
    let a_py =
        format!("x = 1\n# tersely-ignore-file[phrasal-verbs]: {reason}.\n# Do not leave out a step.\n# Go; now.\n");
    let a_md = format!("<!-- tersely-ignore-file[phrasal-verbs]: {reason}. -->\n\nDo not leave out a step.\n");
    let b_py = format!("x = 1\n# tersely-ignore-next-line[modals]: {reason}.\n# Do it now.\n");
    let b_md = format!("<!-- tersely-ignore-next-line[modals]: {reason}. -->\nDo it now.\n");
    let files = [("a.py", a_py.as_str()), ("a.md", a_md.as_str()), ("b.py", b_py.as_str()), ("b.md", b_md.as_str())];

    let paths_and_rules = |args: &[&str]| -> TestResult<Vec<(String, String)>> {
        Ok(parse_findings(&check_repo(&files, args)?.stdout)?
            .into_iter()
            .map(|finding| (finding.path, finding.rule))
            .collect())
    };
    assert_eq!(
        paths_and_rules(&[])?,
        [
            ("a.py".to_string(), "semicolon".to_string()),
            ("b.md".to_string(), "unused-suppression".to_string()),
            ("b.py".to_string(), "unused-suppression".to_string()),
        ]
    );
    assert_eq!(paths_and_rules(&["--select", "phrasal-verbs"])?, Vec::<(String, String)>::new());
    assert_eq!(paths_and_rules(&["--select", "phrasal-verbs,unused-suppression"])?, Vec::<(String, String)>::new());
    assert_eq!(
        paths_and_rules(&["--select", "modals,unused-suppression"])?,
        [
            ("b.md".to_string(), "unused-suppression".to_string()),
            ("b.py".to_string(), "unused-suppression".to_string())
        ]
    );
    let ignoring = paths_and_rules(&["--ignore-directives"])?;
    assert!(ignoring.contains(&("a.md".to_string(), "phrasal-verbs".to_string())));
    assert!(ignoring.contains(&("a.py".to_string(), "phrasal-verbs".to_string())));
    assert!(!ignoring.contains(&("b.py".to_string(), "unused-suppression".to_string())));
    assert_eq!(check_repo(&files, &["--select", "NoSuchRule"])?.code, 2);

    let fenced = "Text.\n\n```markdown\n<!-- tersely-ignore-next-line[modals]: -->\nYou should restart.\n```\n";
    assert_eq!(
        parse_findings(&check_repo(&[("a.md", fenced)], &["--min-severity", "suggestion"])?.stdout)?,
        Vec::new()
    );

    let py_directive = format!(
        "# tersely-ignore-next-line[phrasal-verbs]: {reason}.\n# Do not leave out a step.\n# tersely-off[phrasal-verbs]: {reason}.\n# Do not leave out a step.\n# tersely-on\n# Do not leave out a step.\n"
    );
    let md_directive = format!(
        "<!-- tersely-ignore-next-line[phrasal-verbs]: {reason}. -->\nDo not leave out a step.\n\n<!-- tersely-off[phrasal-verbs]: {reason}. -->\n\nDo not leave out a step.\n\n<!-- tersely-on -->\n\nDo not leave out a step.\n"
    );
    let directive_run = check_repo(&[("a.py", &py_directive), ("a.md", &md_directive)], &[])?;
    assert_eq!(directive_run.code, 1, "{}", directive_run.stderr);
    assert_eq!(
        parse_findings(&directive_run.stdout)?
            .into_iter()
            .map(|finding| (finding.path, finding.line_number))
            .collect::<Vec<_>>(),
        [("a.md".to_string(), 10), ("a.py".to_string(), 6)]
    );
    Ok(())
}

#[test]
fn inline_invalid_directive_ignores_tags_structural_and_thresholds() -> TestResult {
    let reason = "the line quotes a style guide";
    let inline_md = format!(
        "The first line is plain.\nYou should restart the server. <!-- tersely-ignore[modals]: {reason}. -->\nYou should also clear the cache.\n\n- One item is plain.\n  You should check it. <!-- tersely-ignore[modals]: {reason}. -->\n- Use `<!-- tersely-ignore[modals]: in code. -->` with care, and you should not.\n"
    );
    let inline_run = check_repo(&[("a.md", &inline_md)], &[])?;
    assert_eq!(inline_run.code, 1, "{}", inline_run.stderr);
    assert_eq!(
        parse_findings(&inline_run.stdout)?
            .into_iter()
            .map(|finding| (finding.line_number, finding.rule))
            .collect::<Vec<_>>(),
        [(3, "modals".to_string()), (7, "modals".to_string())]
    );

    let invalid_run = check_repo(
        &[("a.py", "# tersely-ignore[phrasal-verbs]\n"), ("a.md", "<!-- tersely-ignore[phrasal-verbs]: -->\n")],
        &[],
    )?;
    assert_eq!(invalid_run.code, 1, "{}", invalid_run.stderr);
    let invalid_findings: Vec<_> = parse_findings(&invalid_run.stdout)?
        .into_iter()
        .map(|finding| (finding.path, finding.line_number, finding.severity, finding.rule))
        .collect();
    assert_eq!(
        invalid_findings,
        [
            ("a.md".to_string(), 1, "error".to_string(), "suppression".to_string()),
            ("a.py".to_string(), 1, "error".to_string(), "suppression".to_string()),
        ]
    );

    let block_ignore_run = check_repo(
        &[
            ("a.md", "Keep this.\n\nDo not leave out the license text.\n\nDo not leave out a step.\n"),
            (".tersely.toml", "block-ignores = ['Do not leave out the license text\\.']\n"),
        ],
        &[],
    )?;
    assert_eq!(
        parse_findings(&block_ignore_run.stdout)?.into_iter().map(|finding| finding.line_number).collect::<Vec<_>>(),
        [5]
    );
    let token_ignore_run = check_repo(
        &[
            ("a.md", "Keep this.\n\nDo not leave out the license text.\n\nDo not leave out a step.\n"),
            (".tersely.toml", "token-ignores = ['leave out']\n"),
        ],
        &[],
    )?;
    assert_eq!(token_ignore_run.stdout, "");

    let prose = ["cause: The set has no such column.", "Guide: guide/model.md", "", "Cause: not a label"];
    let tag_md = format!("{}\n", prose.join("\n"));
    let tag_py = format!(
        "{}x = 1\n",
        prose
            .iter()
            .map(|line| if line.is_empty() { "\n".to_string() } else { format!("# {line}\n") })
            .collect::<String>()
    );
    let tag_run = check_repo(
        &[
            ("a.md", &tag_md),
            ("a.py", &tag_py),
            (".tersely.toml", "paragraph-tags = [\"cause:\"]\nline-tags = [\"Guide:\"]\n"),
        ],
        &["--min-severity", "suggestion"],
    )?;
    let tag_items = parse_findings(&tag_run.stdout)?;
    for path in ["a.md", "a.py"] {
        let reported: Vec<_> = findings_for_path(&tag_items, path)
            .iter()
            .map(|finding| (finding.line_number, finding.rule.as_str()))
            .collect();
        assert_eq!(reported, [(4, "fragment"), (4, "sentence")]);
    }
    Ok(())
}

#[test]
fn structural_checks_skip_markdown_and_min_severity_levels() -> TestResult {
    let md_struct = format!("# A heading\n\n{} Ok.\n\n=====\n\n    fn main() {{\n", ["ab"; 40].join(" "));
    let py_struct = format!("# {}\n", ["ab"; 70].join(" "));
    let structural_run = check_repo(&[("a.md", &md_struct), ("a.py", &py_struct)], &[])?;
    let pairs: BTreeSet<_> =
        parse_findings(&structural_run.stdout)?.into_iter().map(|finding| (finding.path, finding.rule)).collect();
    assert!(pairs.contains(&("a.py".to_string(), "line-length".to_string())));
    for structural in ["line-length", "banner", "code-like-comment", "ambiguous-sentence-boundary"] {
        assert!(!pairs.contains(&("a.md".to_string(), structural.to_string())), "{pairs:?}");
    }

    let error_run = check_both(&["--min-severity", "error"])?;
    assert_eq!(error_run.code, 1);
    assert_eq!(
        parse_findings(&error_run.stdout)?
            .into_iter()
            .map(|finding| (finding.severity, finding.rule))
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([("error".to_string(), "phrasal-verbs".to_string())])
    );
    let warning_run = check_both(&["--min-severity", "warning"])?;
    assert_eq!(
        parse_findings(&warning_run.stdout)?.into_iter().map(|finding| finding.severity).collect::<BTreeSet<_>>(),
        BTreeSet::from(["error".to_string(), "warning".to_string()])
    );
    let suggestion_run = check_both(&["--min-severity", "suggestion"])?;
    assert_eq!(
        parse_findings(&suggestion_run.stdout)?.into_iter().map(|finding| finding.severity).collect::<BTreeSet<_>>(),
        BTreeSet::from(["error".to_string(), "suggestion".to_string(), "warning".to_string()])
    );
    let config_min_run = check_repo(
        &[("a.py", COMMENT_FILE), ("a.md", MARKDOWN_FILE), (".tersely.toml", "min-severity = \"error\"\n")],
        &[],
    )?;
    assert_eq!(
        parse_findings(&config_min_run.stdout)?.into_iter().map(|finding| finding.severity).collect::<BTreeSet<_>>(),
        BTreeSet::from(["error".to_string()])
    );

    let warn_only = [("a.py", "# Please run the loader.\n"), ("a.md", "Please run the loader.\n")];
    for (args, expected_severities) in
        [(&[][..], BTreeSet::from(["warning".to_string()])), (&["--min-severity", "error"][..], BTreeSet::new())]
    {
        let run = check_repo(&warn_only, args)?;
        assert_eq!(run.code, 0, "{}", run.stderr);
        assert_eq!(
            parse_findings(&run.stdout)?.into_iter().map(|finding| finding.severity).collect::<BTreeSet<_>>(),
            expected_severities
        );
    }

    let suggestion_only = [("a.py", "# This is robust.\n"), ("a.md", "This is robust.\n")];
    assert_eq!(check_repo(&suggestion_only, &[])?.stdout, "");
    let shown_run = check_repo(&suggestion_only, &["--min-severity", "suggestion"])?;
    assert_eq!(shown_run.code, 0);
    assert_eq!(
        parse_findings(&shown_run.stdout)?
            .into_iter()
            .map(|finding| (finding.severity, finding.rule))
            .collect::<Vec<_>>(),
        vec![("suggestion".to_string(), "overused".to_string()); 2]
    );
    for (level, expected_code) in [("warning", 0), ("error", 1)] {
        let run = check_repo(
            &[
                suggestion_only[0],
                suggestion_only[1],
                (".tersely.toml", &format!("severity = {{overused = \"{level}\"}}\n")),
            ],
            &[],
        )?;
        assert_eq!(run.code, expected_code, "{}", run.stderr);
        assert_eq!(
            parse_findings(&run.stdout)?
                .into_iter()
                .map(|finding| (finding.severity, finding.rule))
                .collect::<Vec<_>>(),
            vec![(level.to_string(), "overused".to_string()); 2]
        );
    }
    Ok(())
}

#[test]
fn json_github_grouped_and_sarif_formats() -> TestResult {
    let files = [("a.py", "# Do not leave out a step.\n"), ("a.md", "Do not leave out a step.\n")];
    let json_run = check_repo(&files, &["--format", "json"])?;
    assert_eq!(json_run.code, 1, "{}", json_run.stderr);
    assert_eq!(
        parse_json(&json_run.stdout)?,
        serde_json::json!([
            {"path": "a.md", "line": 1, "column": 8, "severity": "error", "rule": "phrasal-verbs", "message": PHRASAL},
            {"path": "a.py", "line": 1, "column": 10, "severity": "error", "rule": "phrasal-verbs", "message": PHRASAL},
        ])
    );
    let clean_json = check_repo(&[("a.py", "x = 1\n"), ("a.md", "Fine.\n")], &["--format", "json"])?;
    assert_eq!((clean_json.code, parse_json(&clean_json.stdout)?), (0, serde_json::json!([])));

    let github_files = [("a.py", "# Do not leave out a step.\n"), ("a.md", "Please run the loader.\n")];
    let github_run = check_repo(&github_files, &["--format", "github"])?;
    assert_eq!(github_run.code, 1, "{}", github_run.stderr);
    assert_eq!(
        github_run.stdout.lines().collect::<Vec<_>>(),
        [
            format!("::warning file=a.md,line=1,col=1,title=tersely please::{PLEASE}"),
            format!("::error file=a.py,line=1,col=10,title=tersely phrasal-verbs::{PHRASAL}"),
        ]
    );
    let notice = check_repo(&[("a.md", "This is robust.\n")], &["--format", "github", "--min-severity", "suggestion"])?;
    assert!(notice.stdout.starts_with("::notice file=a.md,line=1,col=9,"), "{}", notice.stdout);

    let sarif_run = check_repo(&[("a.py", "x = 1\n# One; two.\n")], &["--format", "sarif"])?;
    let sarif = parse_json(&sarif_run.stdout)?;
    let sarif_entry = &sarif["runs"][0];
    assert_eq!(
        (sarif["version"].as_str(), sarif_entry["tool"]["driver"]["name"].as_str()),
        (Some("2.1.0"), Some("tersely"))
    );
    assert_eq!(sarif_entry["tool"]["driver"]["rules"][0]["id"], "semicolon");
    let result = &sarif_entry["results"][0];
    assert_eq!((result["ruleId"].as_str(), result["level"].as_str()), (Some("semicolon"), Some("error")));
    let location = &result["locations"][0]["physicalLocation"];
    assert_eq!(
        (location["artifactLocation"]["uri"].as_str(), location["region"]["startLine"].as_u64()),
        (Some("a.py"), Some(2))
    );
    Ok(())
}

#[test]
fn grouped_format_preserves_findings_notes_and_exit_status() -> TestResult {
    let repeated = [
        ("a.py", "x = 1\ny = 2  # The count\n# It would grow.\nw = 4  # The count\n"),
        ("b.py", "x = 1\n# The count\n"),
    ];
    let grouped_run = check_repo(&repeated, &["--isolated", "--format", "grouped"])?;
    assert_eq!(grouped_run.code, 1);
    assert!(grouped_run.stdout.contains("  [1] sentence:"), "{}", grouped_run.stdout);
    let b_section = grouped_run.stdout.split("\nb.py\n").nth(1).ok_or("missing b.py section")?;
    assert!(!b_section.contains("[1]"), "{b_section}");

    let single =
        check_repo(&[("a.py", "x = 1\n# The count\ny = 2  # The count\n# It would grow.\n")], &["--isolated"])?;
    let single_grouped = check_repo(
        &[("a.py", "x = 1\n# The count\ny = 2  # The count\n# It would grow.\n")],
        &["--isolated", "--format", "grouped"],
    )?;
    assert_eq!((single_grouped.code, single.code), (1, 1), "{}", single.stderr);
    let text_places: Vec<_> =
        parse_findings(&single.stdout)?.into_iter().map(|finding| (finding.line_number, finding.column)).collect();
    let grouped_places: Vec<_> = single_grouped
        .stdout
        .lines()
        .filter_map(|line| {
            let trimmed = line.strip_prefix("  ")?;
            let (line_number_text, column_text) = trimmed.split_whitespace().next()?.split_once(':')?;
            Some((line_number_text.parse::<usize>().ok()?, column_text.parse::<usize>().ok()?))
        })
        .collect();
    assert_eq!(grouped_places, text_places);

    let clean_run = check_repo(&[("a.py", "x = 1\n")], &["--format", "grouped"])?;
    assert_eq!((clean_run.code, clean_run.stdout.as_str()), (0, ""));
    Ok(())
}

#[test]
fn config_isolated_show_settings_show_files_and_associations() -> TestResult {
    let files = [
        (".tersely.toml", "severity = {semicolon = \"suggestion\"}\n"),
        ("other.toml", "severity = {modals = \"suggestion\"}\n"),
        ("a.py", "x = 1\n# This may be one; two.\n"),
    ];
    let rules_for = |args: &[&str]| -> TestResult<Vec<String>> {
        Ok(parse_findings(&check_repo(&files, args)?.stdout)?.into_iter().map(|finding| finding.rule).collect())
    };
    assert_eq!(rules_for(&[])?, ["modals"]);
    assert_eq!(rules_for(&["--config", "other.toml"])?, ["semicolon"]);
    let mut isolated_rules = rules_for(&["--isolated"])?;
    isolated_rules.sort();
    assert_eq!(isolated_rules, ["modals", "semicolon"]);
    assert_eq!(check_repo(&files, &["--config", "none.toml"])?.code, 2);

    let show_files = [
        (".tersely.toml", "severity = {semicolon = \"suggestion\"}\n"),
        ("a.py", "x = 1\n# This may be one; two.\n"),
        ("b.md", "Text.\n"),
    ];
    let shown = parse_json(&check_repo(&show_files, &["--show-settings"])?.stdout)?;
    assert!(shown["file"].as_str().is_some_and(|path| path.ends_with(".tersely.toml")), "{shown}");
    assert_eq!(shown["severity"], serde_json::json!({"semicolon": "suggestion"}));
    assert!(shown.get("select").is_none() && shown.get("ignore").is_none() && shown.get("per-file-ignores").is_none());
    let listed_run = check_repo(&show_files, &["--show-files"])?;
    assert_eq!((listed_run.code, listed_run.stdout.as_str()), (0, ".tersely.toml\na.py\nb.md\n"));

    let association_files = [
        (
            ".tersely.toml",
            "[associations]\n\"*.inc\" = \"cpp\"\n\"*.md.ko\" = \"markdown\"\n\"*.py.ko\" = \"python\"\n",
        ),
        ("a.inc", "/* A block. */\nint x;\n"),
        ("b.md.ko", "You should go.\n"),
        ("c.py.ko", "x = 1  # You should go.\n"),
    ];
    let association_findings: Vec<_> = parse_findings(&check_repo(&association_files, &[])?.stdout)?
        .into_iter()
        .map(|finding| (finding.path, finding.rule))
        .collect();
    assert_eq!(
        association_findings,
        [
            ("a.inc".to_string(), "cpp-line-comment".to_string()),
            ("b.md.ko".to_string(), "modals".to_string()),
            ("c.py.ko".to_string(), "modals".to_string()),
        ]
    );
    let bad = [(".tersely.toml", "[associations]\n\"*.inc\" = \"c++\"\n"), association_files[1], association_files[2]];
    let bad_run = check_repo(&bad, &[])?;
    assert_eq!(bad_run.code, 2);
    assert!(bad_run.stderr.contains(".tersely.toml") && bad_run.stderr.contains("*.inc"), "{}", bad_run.stderr);
    assert_eq!(
        check_repo(&[(".tersely.toml", "[associations]\n\"*.md.ko\" = \"md\"\n"), association_files[2]], &[])?.code,
        2
    );
    assert_eq!(
        check_repo(&[(".tersely.toml", "extensions = { inc = \"cpp\" }\n"), association_files[1]], &[])?.code,
        2
    );
    // A glob of a configuration in a folder matches the path from that folder.
    // So it matches no file outside that folder.
    let nested = [
        ("docs/.tersely.toml", "[associations]\n\"*.ko\" = \"markdown\"\n"),
        ("docs/a.ko", "You should go.\n"),
        ("b.ko", "You should go.\n"),
    ];
    let nested_paths: Vec<_> =
        parse_findings(&check_repo(&nested, &[])?.stdout)?.into_iter().map(|finding| finding.path).collect();
    assert_eq!(nested_paths, ["docs/a.ko"]);

    // `.vscode/settings.json` sets language associations, and Tersely `associations` override them.
    // With `--isolated`, Tersely ignores `.vscode/settings.json`.
    let vscode_files = [
        (
            ".vscode/settings.json",
            "{\n  // Treat headers as C++.\n  \"files.associations\": { \"*.h\": \"cpp\", }\n}\n",
        ),
        ("other.toml", "[associations]\n\"*.h\" = \"c\"\n"),
        ("a.h", "/* Header note. */\nint x;\n"),
    ];
    let vscode_rules: Vec<_> =
        parse_findings(&check_repo(&vscode_files, &[])?.stdout)?.into_iter().map(|finding| finding.rule).collect();
    assert_eq!(vscode_rules, ["cpp-line-comment"]);
    let config_override_run = check_repo(&vscode_files, &["--config", "other.toml"])?;
    assert_eq!(
        (config_override_run.code, config_override_run.stdout.as_str()),
        (0, ""),
        "{}",
        config_override_run.stderr
    );
    let isolated_vscode_run = check_repo(&vscode_files, &["--isolated"])?;
    assert_eq!(
        (isolated_vscode_run.code, isolated_vscode_run.stdout.as_str()),
        (0, ""),
        "{}",
        isolated_vscode_run.stderr
    );

    // A broken `.vscode/settings.json` produces one warning on stderr and does not stop the check.
    let broken_vscode = [
        (".vscode/settings.json", "{ broken"),
        ("a.py", "x = 1\n# You should go.\n"),
        ("b.py", "y = 2\n# You should go.\n"),
    ];
    let broken_run = check_repo(&broken_vscode, &[])?;
    assert_eq!(broken_run.code, 1);
    assert_eq!(broken_run.stderr.matches("warning:").count(), 1, "{}", broken_run.stderr);
    Ok(())
}

#[test]
fn required_version_statistics_output_file_and_exit_flags() -> TestResult {
    let version = env!("CARGO_PKG_VERSION");
    let matching_version_run =
        check_repo(&[("a.py", "x = 1\n"), (".tersely.toml", &format!("required-version = \"=={version}\"\n"))], &[])?;
    assert_eq!(matching_version_run.code, 0, "{}", matching_version_run.stderr);
    let too_high_version_run =
        check_repo(&[("a.py", "x = 1\n"), (".tersely.toml", "required-version = \">=99\"\n")], &[])?;
    assert_eq!(too_high_version_run.code, 2);
    assert!(too_high_version_run.stderr.contains("asks for Tersely >=99"), "{}", too_high_version_run.stderr);
    let tilde_version_run = check_repo(&[("a.py", "x = 1\n"), (".tersely.toml", "required-version = \"~=1\"\n")], &[])?;
    assert_eq!(tilde_version_run.code, 2);

    let statistics_files = [("a.py", "x = 1\n# One; two.\n# Three; four.\n# This may be.\n")];
    assert_eq!(
        check_repo(&statistics_files, &["--statistics"])?.stdout,
        "     2  error       semicolon\n     1  error       modals\n"
    );
    let statistics_json = parse_json(&check_repo(&statistics_files, &["--statistics", "--format", "json"])?.stdout)?;
    assert_eq!(statistics_json[0], serde_json::json!({"rule": "semicolon", "severity": "error", "count": 2}));

    let output_file_run = check_repo(&[("a.py", "x = 1\n# One; two.\n")], &["--output-file", "out.txt"])?;
    assert_eq!(output_file_run.code, 1);
    assert!(output_file_run.stdout.contains("[semicolon]"), "{}", output_file_run.stdout);

    let warn_only = [("a.py", "x = 1\n# Please run the loader.\n")];
    assert_eq!(check_repo(&warn_only, &[])?.code, 0);
    assert_eq!(check_repo(&warn_only, &["--max-warnings", "0"])?.code, 1);
    assert_eq!(check_repo(&warn_only, &["--max-warnings", "1"])?.code, 0);
    let hidden_warning_run = check_repo(&warn_only, &["--min-severity", "error", "--max-warnings", "0"])?;
    assert_eq!((hidden_warning_run.code, hidden_warning_run.stdout.as_str()), (1, ""));
    assert_eq!(check_repo(&[("a.py", "x = 1\n# One; two.\n")], &["--exit-zero"])?.code, 0);
    Ok(())
}
