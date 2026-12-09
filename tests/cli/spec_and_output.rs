// SPDX-License-Identifier: MIT
//! Tests the unified prose specification, formats, options, and CLI surface.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;

use crate::common::{
    COMMENT_FILE, MARKDOWN_FILE, PASSIVE, PHRASAL, ParsedFinding, TestResult, git_init, parse_findings, parse_json,
    run_check, write_files,
};

fn check_repo(files: &[(&str, &str)], args: &[&str]) -> TestResult<crate::common::CliRun> {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_files(tmp.path(), files)?;
    let proc = run_check(tmp.path(), args)?;
    let out_file = tmp.path().join("out.txt");
    if out_file.is_file() {
        let mut combined = proc.stdout;
        combined.push_str(&fs::read_to_string(out_file)?);
        return Ok(crate::common::CliRun { code: proc.code, stdout: combined, stderr: proc.stderr });
    }
    Ok(proc)
}

fn check_both(args: &[&str]) -> TestResult<crate::common::CliRun> {
    check_repo(&[("a.py", COMMENT_FILE), ("a.md", MARKDOWN_FILE)], args)
}

fn by_path<'a>(items: &'a [ParsedFinding], path: &str) -> Vec<&'a ParsedFinding> {
    items.iter().filter(|f| f.path == path).collect()
}

fn code_name_matches(files: &[(&str, &str)]) -> TestResult<Vec<(String, String)>> {
    let proc = check_repo(files, &["--min-severity", "suggestion"])?;
    parse_findings(&proc.stdout)?
        .into_iter()
        .filter(|f| f.rule == "CodeName")
        .map(|f| {
            let quoted = f.message.split('\'').nth(1).ok_or_else(|| format!("missing quoted name: {}", f.message))?;
            Ok((f.path, quoted.to_string()))
        })
        .collect()
}

#[test]
fn same_rule_has_identical_output_and_column_offset_in_comment_and_markdown() -> TestResult {
    let proc = check_both(&[])?;
    assert_eq!(proc.code, 1, "{}", proc.stderr);
    let items = parse_findings(&proc.stdout)?;
    for path in ["a.py", "a.md"] {
        let found = by_path(&items, path);
        let pairs: Vec<_> = found.iter().map(|f| (f.severity.as_str(), f.rule.as_str(), f.message.as_str())).collect();
        assert_eq!(pairs, [("error", "PhrasalVerbs", PHRASAL), ("warning", "PassiveVoice", PASSIVE)]);
        let expected_lines = if path == "a.py" { [1, 2] } else { [1, 3] };
        assert_eq!(found.iter().map(|f| f.line).collect::<Vec<_>>(), expected_lines);
    }
    let comment = by_path(&items, "a.py")[0];
    let markdown = by_path(&items, "a.md")[0];
    assert_eq!(comment.column, markdown.column + 2);
    Ok(())
}

#[test]
fn severity_ignore_per_file_ignores_and_exclude_match_between_comment_and_markdown() -> TestResult {
    let sev_cfg = "severity = {PhrasalVerbs = \"warning\", PassiveVoice = \"error\"}\n";
    let proc = check_repo(&[("a.py", COMMENT_FILE), ("a.md", MARKDOWN_FILE), (".tersely.toml", sev_cfg)], &[])?;
    assert_eq!(proc.code, 1, "{}", proc.stderr);
    let items = parse_findings(&proc.stdout)?;
    for path in ["a.py", "a.md"] {
        let got: Vec<_> = by_path(&items, path).iter().map(|f| (f.severity.as_str(), f.rule.as_str())).collect();
        assert_eq!(got, [("warning", "PhrasalVerbs"), ("error", "PassiveVoice")]);
    }

    let warn_only = check_repo(
        &[
            ("a.py", COMMENT_FILE),
            ("a.md", MARKDOWN_FILE),
            (
                ".tersely.toml",
                "severity = {PhrasalVerbs = \"warning\"}\n[per-file-severity]\n\"*\" = { PassiveVoice = \"suggestion\" }\n",
            ),
        ],
        &[],
    )?;
    assert_eq!(warn_only.code, 0, "{}", warn_only.stderr);
    assert_eq!(
        parse_findings(&warn_only.stdout)?.into_iter().map(|f| f.severity).collect::<BTreeSet<_>>(),
        BTreeSet::from(["warning".to_string()])
    );

    let cases = [
        ("severity = {PhrasalVerbs = \"suggestion\"}\n", vec!["PassiveVoice"], vec!["PassiveVoice"]),
        (
            "[per-file-severity]\n\"*.md\" = { PhrasalVerbs = \"suggestion\" }\n",
            vec!["PhrasalVerbs", "PassiveVoice"],
            vec!["PassiveVoice"],
        ),
        (
            "[per-file-severity]\n\"a.*\" = { PhrasalVerbs = \"suggestion\", PassiveVoice = \"suggestion\" }\n",
            vec![],
            vec![],
        ),
        ("exclude = [\"*.md\"]\n", vec!["PhrasalVerbs", "PassiveVoice"], vec![]),
    ];
    for (cfg, exp_py, exp_md) in cases {
        let out = check_repo(&[("a.py", COMMENT_FILE), ("a.md", MARKDOWN_FILE), (".tersely.toml", cfg)], &[])?;
        let found = parse_findings(&out.stdout)?;
        let got_py: Vec<_> = by_path(&found, "a.py").iter().map(|f| f.rule.as_str()).collect();
        let got_md: Vec<_> = by_path(&found, "a.md").iter().map(|f| f.rule.as_str()).collect();
        assert_eq!(got_py, exp_py, "{cfg}");
        assert_eq!(got_md, exp_md, "{cfg}");
    }

    let cli_excl = check_both(&["--exclude", "a.*"])?;
    assert_eq!((cli_excl.code, cli_excl.stdout.as_str()), (0, ""));
    Ok(())
}

#[test]
fn code_name_handles_backticks_links_paths_generics_go_opening_labels_and_token_ignores() -> TestResult {
    let basic = [
        ("a.py", "x = 1\n# Call ordered_neighbour first, not `ordered_row`.\n"),
        ("a.md", "Call ordered_neighbour first, not `ordered_row`.\n"),
    ];
    let basic_proc = check_repo(&basic, &["--min-severity", "suggestion"])?;
    let basic_names: Vec<_> = parse_findings(&basic_proc.stdout)?
        .into_iter()
        .filter(|f| f.rule == "CodeName")
        .map(|f| (f.path, f.line, f.severity))
        .collect();
    assert_eq!(
        basic_names,
        [("a.md".to_string(), 1, "suggestion".to_string()), ("a.py".to_string(), 2, "suggestion".to_string())]
    );

    let links = [
        ("a.go", "// Name calls [ServeMux.Handle] and [ErrAbortHandler].\nfunc Name() {}\n"),
        ("a.dart", "/// Calls [ServeMux.handle] and [ErrAbortHandler].\nvoid name() {}\n"),
        ("a.py", "x = 1\n# Calls [ServeMux.handle] and [ErrAbortHandler].\n"),
    ];
    assert_eq!(
        code_name_matches(&links)?,
        [("a.py".to_string(), "ServeMux".to_string()), ("a.py".to_string(), "ErrAbortHandler".to_string())]
    );

    let names = ["index_set::set_builder", "cPeriod{two}", "getValues(IloNumArray, IloNumVarArray)", "primaryKey()"];
    let mut md_text = String::new();
    let mut py_text = "x = 1\n".to_string();
    for n in names {
        writeln!(&mut md_text, "Use {n} here.")?;
        writeln!(&mut py_text, "# Use {n} here.")?;
    }
    let expected: Vec<_> = names
        .iter()
        .map(|n| ("a.md".to_string(), (*n).to_string()))
        .chain(names.iter().map(|n| ("a.py".to_string(), (*n).to_string())))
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

    let go_src = "package a\n\n// isMask tells whether a token is a mask.\nfunc isMask() bool { return true }\n\n// A TerselyDoc is a document.\ntype TerselyDoc struct{}\n\n// Call isMask first.\nvar x = 1\n";
    assert_eq!(code_name_matches(&[("a.go", go_src)])?, [("a.go".to_string(), "isMask".to_string())]);

    let labels = "namespace dreamor_case {\nint x = 1;\n}  // namespace dreamor_case\n#endif  // DREAMOR_CASE_x\n";
    assert_eq!(code_name_matches(&[("a.cpp", labels)])?, Vec::<(String, String)>::new());

    let ti_on = [("a.py", "x = 1\n# Call MyLib first.\n"), ("a.md", "Call MyLib first.\n")];
    assert_eq!(code_name_matches(&ti_on)?.len(), 2);
    let ti_off = [ti_on[0], ti_on[1], (".tersely.toml", "token-ignores = ['\\bMyLib\\b']\n")];
    assert_eq!(code_name_matches(&ti_off)?, Vec::<(String, String)>::new());
    Ok(())
}

#[test]
fn get_passive_and_project_terms_act_the_same_in_comment_and_markdown() -> TestResult {
    let passive_files = [("a.py", "x = 1\n# The test gets run twice.\n"), ("a.md", "The test gets run twice.\n")];
    let passive_found: Vec<_> =
        parse_findings(&check_repo(&passive_files, &[])?.stdout)?.into_iter().map(|f| (f.path, f.rule)).collect();
    assert_eq!(
        passive_found,
        [("a.md".to_string(), "PassiveVoice".to_string()), ("a.py".to_string(), "PassiveVoice".to_string())]
    );
    assert_eq!(
        parse_findings(
            &check_repo(
                &[
                    passive_files[0],
                    passive_files[1],
                    (".tersely.toml", "severity = {PassiveVoice = \"suggestion\"}\n")
                ],
                &[]
            )?
            .stdout
        )?,
        Vec::new()
    );

    let terms_cfg = "[terms]\nrow = [\"record\", \"entry\"]\n";
    let terms_files = [
        (".tersely.toml", terms_cfg),
        ("a.py", "x = 1\n# Each record is a recording of an `entry`.\n"),
        ("a.md", "Each Record is a recording of an `entry`.\n"),
    ];
    let terms_found: Vec<_> = parse_findings(&check_repo(&terms_files, &[])?.stdout)?
        .into_iter()
        .map(|f| (f.path, f.severity, f.rule, f.message.starts_with("Use the term of the project, 'row', in place of")))
        .collect();
    assert_eq!(
        terms_found,
        [
            ("a.md".to_string(), "warning".to_string(), "Terms".to_string(), true),
            ("a.py".to_string(), "warning".to_string(), "Terms".to_string(), true)
        ]
    );
    let ignored = check_repo(
        &[
            (".tersely.toml", "severity = {Terms = \"suggestion\"}\n[terms]\nrow = [\"record\", \"entry\"]\n"),
            terms_files[1],
            terms_files[2],
        ],
        &[],
    )?;
    assert_eq!(parse_findings(&ignored.stdout)?, Vec::new());
    Ok(())
}

#[test]
fn select_ignore_directives_and_tags_act_the_same_in_comment_and_markdown() -> TestResult {
    let reason = "the sample quotes a phrase";
    let a_py =
        format!("x = 1\n# tersely: ignore-file[PhrasalVerbs] {reason}\n# Do not leave out a step.\n# Go; now.\n");
    let a_md = format!("<!-- tersely: ignore-file[PhrasalVerbs] {reason} -->\n\nDo not leave out a step.\n");
    let b_py = format!("x = 1\n# tersely: ignore-next-line[Modals] {reason}\n# Do it now.\n");
    let b_md = format!("<!-- tersely: ignore-next-line[Modals] {reason} -->\nDo it now.\n");
    let files = [("a.py", a_py.as_str()), ("a.md", a_md.as_str()), ("b.py", b_py.as_str()), ("b.md", b_md.as_str())];

    let rules_of = |args: &[&str]| -> TestResult<Vec<(String, String)>> {
        Ok(parse_findings(&check_repo(&files, args)?.stdout)?.into_iter().map(|f| (f.path, f.rule)).collect())
    };
    assert_eq!(
        rules_of(&[])?,
        [
            ("a.py".to_string(), "Semicolon".to_string()),
            ("b.md".to_string(), "UnusedSuppression".to_string()),
            ("b.py".to_string(), "UnusedSuppression".to_string()),
        ]
    );
    assert_eq!(rules_of(&["--select", "PhrasalVerbs"])?, Vec::<(String, String)>::new());
    assert_eq!(rules_of(&["--select", "PhrasalVerbs,UnusedSuppression"])?, Vec::<(String, String)>::new());
    assert_eq!(
        rules_of(&["--select", "Modals,UnusedSuppression"])?,
        [("b.md".to_string(), "UnusedSuppression".to_string()), ("b.py".to_string(), "UnusedSuppression".to_string())]
    );
    let ignoring = rules_of(&["--ignore-directives"])?;
    assert!(ignoring.contains(&("a.md".to_string(), "PhrasalVerbs".to_string())));
    assert!(ignoring.contains(&("a.py".to_string(), "PhrasalVerbs".to_string())));
    assert!(!ignoring.contains(&("b.py".to_string(), "UnusedSuppression".to_string())));
    assert_eq!(check_repo(&files, &["--select", "NoSuchRule"])?.code, 2);

    let fenced = "Text.\n\n```markdown\n<!-- tersely: ignore-next-line[Modals] -->\nYou should restart.\n```\n";
    assert_eq!(
        parse_findings(&check_repo(&[("a.md", fenced)], &["--min-severity", "suggestion"])?.stdout)?,
        Vec::new()
    );

    let py_dir = format!(
        "# tersely: ignore-next-line[PhrasalVerbs] {reason}\n# Do not leave out a step.\n# tersely: off[PhrasalVerbs] {reason}\n# Do not leave out a step.\n# tersely: on\n# Do not leave out a step.\n"
    );
    let md_dir = format!(
        "<!-- tersely: ignore-next-line[PhrasalVerbs] {reason} -->\nDo not leave out a step.\n\n<!-- tersely: off[PhrasalVerbs] {reason} -->\n\nDo not leave out a step.\n\n<!-- tersely: on -->\n\nDo not leave out a step.\n"
    );
    let dir_out = check_repo(&[("a.py", &py_dir), ("a.md", &md_dir)], &[])?;
    assert_eq!(dir_out.code, 1, "{}", dir_out.stderr);
    assert_eq!(
        parse_findings(&dir_out.stdout)?.into_iter().map(|f| (f.path, f.line)).collect::<Vec<_>>(),
        [("a.md".to_string(), 10), ("a.py".to_string(), 6)]
    );
    Ok(())
}

#[test]
fn inline_invalid_directive_ignores_tags_structural_and_thresholds() -> TestResult {
    let reason = "the line quotes a style guide";
    let inline_md = format!(
        "The first line is plain.\nYou should restart the server. <!-- tersely: ignore[Modals] {reason} -->\nYou should also clear the cache.\n\n- One item is plain.\n  You should check it. <!-- tersely: ignore[Modals] {reason} -->\n- Use `<!-- tersely: ignore[Modals] in code -->` with care, and you should not.\n"
    );
    let inline_out = check_repo(&[("a.md", &inline_md)], &[])?;
    assert_eq!(inline_out.code, 1, "{}", inline_out.stderr);
    assert_eq!(
        parse_findings(&inline_out.stdout)?.into_iter().map(|f| (f.line, f.rule)).collect::<Vec<_>>(),
        [(3, "Modals".to_string()), (7, "Modals".to_string())]
    );

    let invalid = check_repo(
        &[("a.py", "# tersely: ignore[PhrasalVerbs]\n"), ("a.md", "<!-- tersely: ignore[PhrasalVerbs] -->\n")],
        &[],
    )?;
    assert_eq!(invalid.code, 1, "{}", invalid.stderr);
    let inv_items: Vec<_> =
        parse_findings(&invalid.stdout)?.into_iter().map(|f| (f.path, f.line, f.severity, f.rule)).collect();
    assert_eq!(
        inv_items,
        [
            ("a.md".to_string(), 1, "error".to_string(), "Suppression".to_string()),
            ("a.py".to_string(), 1, "error".to_string(), "Suppression".to_string()),
        ]
    );

    let bi = check_repo(
        &[
            ("a.md", "Keep this.\n\nDo not leave out the license text.\n\nDo not leave out a step.\n"),
            (".tersely.toml", "block-ignores = ['Do not leave out the license text\\.']\n"),
        ],
        &[],
    )?;
    assert_eq!(parse_findings(&bi.stdout)?.into_iter().map(|f| f.line).collect::<Vec<_>>(), [5]);
    let ti = check_repo(
        &[
            ("a.md", "Keep this.\n\nDo not leave out the license text.\n\nDo not leave out a step.\n"),
            (".tersely.toml", "token-ignores = ['leave out']\n"),
        ],
        &[],
    )?;
    assert_eq!(ti.stdout, "");

    let prose = ["cause: The set has no such column.", "Guide: guide/model.md", "", "Cause: not a label"];
    let tag_md = format!("{}\n", prose.join("\n"));
    let tag_py = format!(
        "{}x = 1\n",
        prose.iter().map(|l| if l.is_empty() { "\n".to_string() } else { format!("# {l}\n") }).collect::<String>()
    );
    let tag_out = check_repo(
        &[
            ("a.md", &tag_md),
            ("a.py", &tag_py),
            (".tersely.toml", "paragraph-tags = [\"cause:\"]\nline-tags = [\"Guide:\"]\n"),
        ],
        &["--min-severity", "suggestion"],
    )?;
    let tag_items = parse_findings(&tag_out.stdout)?;
    for path in ["a.md", "a.py"] {
        let got: Vec<_> = by_path(&tag_items, path).iter().map(|f| (f.line, f.rule.as_str())).collect();
        assert_eq!(got, [(4, "Fragment"), (4, "Sentence")]);
    }
    Ok(())
}

#[test]
fn structural_checks_skip_markdown_and_min_severity_levels() -> TestResult {
    let md_struct = format!("# A heading\n\n{} Ok.\n\n=====\n\n    fn main() {{\n", ["ab"; 40].join(" "));
    let py_struct = format!("# {}\n", ["ab"; 70].join(" "));
    let struct_out = check_repo(&[("a.md", &md_struct), ("a.py", &py_struct)], &[])?;
    let pairs: BTreeSet<_> = parse_findings(&struct_out.stdout)?.into_iter().map(|f| (f.path, f.rule)).collect();
    assert!(pairs.contains(&("a.py".to_string(), "LineLength".to_string())));
    for structural in ["LineLength", "Banner", "CommentedOutCode", "LineBreak"] {
        assert!(!pairs.contains(&("a.md".to_string(), structural.to_string())), "{pairs:?}");
    }

    let err = check_both(&["--min-severity", "error"])?;
    assert_eq!(err.code, 1);
    assert_eq!(
        parse_findings(&err.stdout)?.into_iter().map(|f| (f.severity, f.rule)).collect::<BTreeSet<_>>(),
        BTreeSet::from([("error".to_string(), "PhrasalVerbs".to_string())])
    );
    let warn = check_both(&["--min-severity", "warning"])?;
    assert_eq!(
        parse_findings(&warn.stdout)?.into_iter().map(|f| f.severity).collect::<BTreeSet<_>>(),
        BTreeSet::from(["error".to_string(), "warning".to_string()])
    );
    let sug = check_both(&["--min-severity", "suggestion"])?;
    assert_eq!(
        parse_findings(&sug.stdout)?.into_iter().map(|f| f.severity).collect::<BTreeSet<_>>(),
        BTreeSet::from(["error".to_string(), "suggestion".to_string(), "warning".to_string()])
    );
    let cfg_min = check_repo(
        &[("a.py", COMMENT_FILE), ("a.md", MARKDOWN_FILE), (".tersely.toml", "min-severity = \"error\"\n")],
        &[],
    )?;
    assert_eq!(
        parse_findings(&cfg_min.stdout)?.into_iter().map(|f| f.severity).collect::<BTreeSet<_>>(),
        BTreeSet::from(["error".to_string()])
    );

    let warn_only = [("a.py", "# The file is read by the loader.\n"), ("a.md", "The file is read by the loader.\n")];
    for (args, shown) in
        [(&[][..], BTreeSet::from(["warning".to_string()])), (&["--min-severity", "error"][..], BTreeSet::new())]
    {
        let out = check_repo(&warn_only, args)?;
        assert_eq!(out.code, 0, "{}", out.stderr);
        assert_eq!(parse_findings(&out.stdout)?.into_iter().map(|f| f.severity).collect::<BTreeSet<_>>(), shown);
    }

    let sug_only = [("a.py", "# This is robust.\n"), ("a.md", "This is robust.\n")];
    assert_eq!(check_repo(&sug_only, &[])?.stdout, "");
    let shown = check_repo(&sug_only, &["--min-severity", "suggestion"])?;
    assert_eq!(shown.code, 0);
    assert_eq!(
        parse_findings(&shown.stdout)?.into_iter().map(|f| (f.severity, f.rule)).collect::<Vec<_>>(),
        vec![("suggestion".to_string(), "Overused".to_string()); 2]
    );
    for (level, status) in [("warning", 0), ("error", 1)] {
        let out = check_repo(
            &[sug_only[0], sug_only[1], (".tersely.toml", &format!("severity = {{Overused = \"{level}\"}}\n"))],
            &[],
        )?;
        assert_eq!(out.code, status, "{}", out.stderr);
        assert_eq!(
            parse_findings(&out.stdout)?.into_iter().map(|f| (f.severity, f.rule)).collect::<Vec<_>>(),
            vec![(level.to_string(), "Overused".to_string()); 2]
        );
    }
    Ok(())
}

#[test]
fn json_github_grouped_and_sarif_formats() -> TestResult {
    let files = [("a.py", "# Do not leave out a step.\n"), ("a.md", "Do not leave out a step.\n")];
    let json_proc = check_repo(&files, &["--format", "json"])?;
    assert_eq!(json_proc.code, 1, "{}", json_proc.stderr);
    assert_eq!(
        parse_json(&json_proc.stdout)?,
        serde_json::json!([
            {"path": "a.md", "line": 1, "column": 8, "severity": "error", "rule": "PhrasalVerbs", "message": PHRASAL},
            {"path": "a.py", "line": 1, "column": 10, "severity": "error", "rule": "PhrasalVerbs", "message": PHRASAL},
        ])
    );
    let clean_json = check_repo(&[("a.py", "x = 1\n"), ("a.md", "Fine.\n")], &["--format", "json"])?;
    assert_eq!((clean_json.code, parse_json(&clean_json.stdout)?), (0, serde_json::json!([])));

    let gh_files = [("a.py", "# Do not leave out a step.\n"), ("a.md", "The file is read by the loader.\n")];
    let gh = check_repo(&gh_files, &["--format", "github"])?;
    assert_eq!(gh.code, 1, "{}", gh.stderr);
    assert_eq!(
        gh.stdout.lines().collect::<Vec<_>>(),
        [
            format!("::warning file=a.md,line=1,col=10,title=tersely PassiveVoice::{PASSIVE}"),
            format!("::error file=a.py,line=1,col=10,title=tersely PhrasalVerbs::{PHRASAL}"),
        ]
    );
    let notice = check_repo(&[("a.md", "This is robust.\n")], &["--format", "github", "--min-severity", "suggestion"])?;
    assert!(notice.stdout.starts_with("::notice file=a.md,line=1,col=9,"), "{}", notice.stdout);

    let sarif_out = check_repo(&[("a.py", "x = 1\n# One; two.\n")], &["--format", "sarif"])?;
    let sarif = parse_json(&sarif_out.stdout)?;
    let run = &sarif["runs"][0];
    assert_eq!((sarif["version"].as_str(), run["tool"]["driver"]["name"].as_str()), (Some("2.1.0"), Some("tersely")));
    assert_eq!(run["tool"]["driver"]["rules"][0]["id"], "Semicolon");
    let result = &run["results"][0];
    assert_eq!((result["ruleId"].as_str(), result["level"].as_str()), (Some("Semicolon"), Some("error")));
    let loc = &result["locations"][0]["physicalLocation"];
    assert_eq!((loc["artifactLocation"]["uri"].as_str(), loc["region"]["startLine"].as_u64()), (Some("a.py"), Some(2)));
    Ok(())
}

#[test]
fn grouped_format_preserves_findings_notes_and_exit_status() -> TestResult {
    let repeated = [
        ("a.py", "x = 1\ny = 2  # the count\n# It would grow.\nw = 4  # the count\n"),
        ("b.py", "x = 1\n# the count\n"),
    ];
    let grouped = check_repo(&repeated, &["--isolated", "--format", "grouped"])?;
    assert_eq!(grouped.code, 1);
    assert!(grouped.stdout.contains("  [1] Sentence:"), "{}", grouped.stdout);
    let b_section = grouped.stdout.split("\nb.py\n").nth(1).ok_or("missing b.py section")?;
    assert!(!b_section.contains("[1]"), "{b_section}");

    let single =
        check_repo(&[("a.py", "x = 1\n# the count\ny = 2  # the count\n# It would grow.\n")], &["--isolated"])?;
    let single_grp = check_repo(
        &[("a.py", "x = 1\n# the count\ny = 2  # the count\n# It would grow.\n")],
        &["--isolated", "--format", "grouped"],
    )?;
    assert_eq!((single_grp.code, single.code), (1, 1), "{}", single.stderr);
    let text_places: Vec<_> = parse_findings(&single.stdout)?.into_iter().map(|f| (f.line, f.column)).collect();
    let grp_places: Vec<_> = single_grp
        .stdout
        .lines()
        .filter_map(|line| {
            let trimmed = line.strip_prefix("  ")?;
            let (row, col) = trimmed.split_whitespace().next()?.split_once(':')?;
            Some((row.parse::<usize>().ok()?, col.parse::<usize>().ok()?))
        })
        .collect();
    assert_eq!(grp_places, text_places);

    let clean = check_repo(&[("a.py", "x = 1\n")], &["--format", "grouped"])?;
    assert_eq!((clean.code, clean.stdout.as_str()), (0, ""));
    Ok(())
}

#[test]
fn config_isolated_show_settings_show_files_and_extensions() -> TestResult {
    let files = [
        (".tersely.toml", "severity = {Semicolon = \"suggestion\"}\n"),
        ("other.toml", "severity = {Modals = \"suggestion\"}\n"),
        ("a.py", "x = 1\n# This may be one; two.\n"),
    ];
    let rules_of = |args: &[&str]| -> TestResult<Vec<String>> {
        Ok(parse_findings(&check_repo(&files, args)?.stdout)?.into_iter().map(|f| f.rule).collect())
    };
    assert_eq!(rules_of(&[])?, ["Modals"]);
    assert_eq!(rules_of(&["--config", "other.toml"])?, ["Semicolon"]);
    let mut iso = rules_of(&["--isolated"])?;
    iso.sort();
    assert_eq!(iso, ["Modals", "Semicolon"]);
    assert_eq!(check_repo(&files, &["--config", "none.toml"])?.code, 2);

    let show_files = [
        (".tersely.toml", "severity = {Semicolon = \"suggestion\"}\n"),
        ("a.py", "x = 1\n# This may be one; two.\n"),
        ("b.md", "Text.\n"),
    ];
    let shown = parse_json(&check_repo(&show_files, &["--show-settings"])?.stdout)?;
    assert!(shown["file"].as_str().is_some_and(|p| p.ends_with(".tersely.toml")), "{shown}");
    assert_eq!(shown["severity"], serde_json::json!({"Semicolon": "suggestion"}));
    assert!(shown.get("select").is_none() && shown.get("ignore").is_none() && shown.get("per-file-ignores").is_none());
    let listed = check_repo(&show_files, &["--show-files"])?;
    assert_eq!((listed.code, listed.stdout.as_str()), (0, ".tersely.toml\na.py\nb.md\n"));

    let ext_files = [
        (".tersely.toml", "extensions = { inc = \"cpp\", mdx = \"md\" }\n"),
        ("a.inc", "/* A block. */\nint x;\n"),
        ("b.mdx", "You should go.\n"),
    ];
    let ext_found: Vec<_> =
        parse_findings(&check_repo(&ext_files, &[])?.stdout)?.into_iter().map(|f| (f.path, f.rule)).collect();
    assert_eq!(
        ext_found,
        [("a.inc".to_string(), "CppLineComment".to_string()), ("b.mdx".to_string(), "Modals".to_string())]
    );
    assert_eq!(
        check_repo(&[(".tersely.toml", "extensions = { inc = \"c++\" }\n"), ext_files[1], ext_files[2]], &[])?.code,
        2
    );
    Ok(())
}

#[test]
fn required_version_statistics_output_file_and_exit_flags() -> TestResult {
    let version = env!("CARGO_PKG_VERSION");
    let ok_ver =
        check_repo(&[("a.py", "x = 1\n"), (".tersely.toml", &format!("required-version = \"=={version}\"\n"))], &[])?;
    assert_eq!(ok_ver.code, 0, "{}", ok_ver.stderr);
    let gt99 = check_repo(&[("a.py", "x = 1\n"), (".tersely.toml", "required-version = \">=99\"\n")], &[])?;
    assert_eq!(gt99.code, 2);
    assert!(gt99.stderr.contains("asks for Tersely >=99"), "{}", gt99.stderr);
    let tilde1 = check_repo(&[("a.py", "x = 1\n"), (".tersely.toml", "required-version = \"~=1\"\n")], &[])?;
    assert_eq!(tilde1.code, 2);

    let stat_files = [("a.py", "x = 1\n# One; two.\n# Three; four.\n# This may be.\n")];
    assert_eq!(
        check_repo(&stat_files, &["--statistics"])?.stdout,
        "     2  error       Semicolon\n     1  error       Modals\n"
    );
    let stat_json = parse_json(&check_repo(&stat_files, &["--statistics", "--format", "json"])?.stdout)?;
    assert_eq!(stat_json[0], serde_json::json!({"rule": "Semicolon", "severity": "error", "count": 2}));

    let out_file = check_repo(&[("a.py", "x = 1\n# One; two.\n")], &["--output-file", "out.txt"])?;
    assert_eq!(out_file.code, 1);
    assert!(out_file.stdout.contains("[Semicolon]"), "{}", out_file.stdout);

    let warn_only = [("a.py", "x = 1\n# The file is read by the loader.\n")];
    assert_eq!(check_repo(&warn_only, &[])?.code, 0);
    assert_eq!(check_repo(&warn_only, &["--max-warnings", "0"])?.code, 1);
    assert_eq!(check_repo(&warn_only, &["--max-warnings", "1"])?.code, 0);
    assert_eq!(check_repo(&[("a.py", "x = 1\n# One; two.\n")], &["--exit-zero"])?.code, 0);
    Ok(())
}
