// SPDX-License-Identifier: MIT
//! This file tests `rules`, `init`, `check-msg`, and `ai/` template invariants.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::harness::{
    CliRun, TestResult, ceiling_dir, git_init, parse_findings, parse_json, path_as_str, repository_root, run_cli,
    run_cli_outside_git, tersely_binary, write_file, write_files,
};

const EXPECTED_BUILTIN_RULES: &[&str] = &[
    "aligned",
    "ambiguous-sentence-boundary",
    "ascii",
    "banner",
    "british",
    "code-like-comment",
    "cpp-line-comment",
    "exception-reason",
    "fragment",
    "line-length",
    "modals",
    "one-sentence-per-line",
    "semicolon",
    "sentence",
    "sentence-length",
    "suppression",
    "terms",
    "unused-suppression",
];

fn check_msg_run(text: &str, config: Option<&str>, args: &[&str]) -> TestResult<CliRun> {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_file(temp_dir.path(), "msg.txt", text)?;
    if let Some(config_text) = config {
        write_file(temp_dir.path(), ".tersely.toml", config_text)?;
    }
    let mut full_args = vec!["check-msg", "msg.txt"];
    full_args.extend_from_slice(args);
    run_cli(temp_dir.path(), &full_args)
}

#[test]
fn check_msg_reports_a_message_that_nests_more_than_100_levels() -> TestResult {
    let text = format!("fix: open the door\n\n{}The door opens.\n", "> ".repeat(101));
    let run = check_msg_run(&text, None, &[])?;
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(run.stdout.contains("msg.txt:3:201: ") && run.stdout.contains("nesting-depth"), "{}", run.stdout);
    Ok(())
}

#[test]
fn rules_lists_all_rules_severities_and_supports_details_and_errors() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    let ceiling = ceiling_dir(temp_dir.path())?;
    let run = run_cli_outside_git(temp_dir.path(), &ceiling, &["rules"])?;
    assert_eq!((run.code, run.stderr.as_str()), (0, ""));

    let mut listed_ids = Vec::new();
    for line in run.stdout.lines() {
        let (rule, rest) = line.split_once(": ").ok_or_else(|| format!("malformed rule line: {line}"))?;
        let (severity, description) = rest.split_once(": ").ok_or_else(|| format!("missing description: {line}"))?;
        assert!(["error", "warning", "suggestion"].contains(&severity), "{line}");
        assert!(!description.trim().is_empty(), "{line}");
        listed_ids.push(rule.to_string());
    }
    let mut sorted = listed_ids.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(listed_ids, sorted);
    for rule in EXPECTED_BUILTIN_RULES {
        assert!(listed_ids.contains(&(*rule).to_string()), "{rule}");
    }

    let custom_dir = tempfile::tempdir()?;
    git_init(custom_dir.path())?;
    write_file(custom_dir.path(), ".tersely.toml", "severity = {modals = \"warning\", overused = \"error\"}\n")?;
    let custom_run = run_cli(custom_dir.path(), &["rules"])?;
    let line_by_rule: BTreeMap<&str, &str> =
        custom_run.stdout.lines().filter_map(|line| Some((line.split(':').next()?, line))).collect();
    assert!(line_by_rule["modals"].starts_with("modals: warning (default error): "), "{}", line_by_rule["modals"]);
    assert!(
        line_by_rule["overused"].starts_with("overused: error (default suggestion): "),
        "{}",
        line_by_rule["overused"]
    );
    assert!(line_by_rule["semicolon"].starts_with("semicolon: error: "), "{}", line_by_rule["semicolon"]);

    let detail_run = run_cli(custom_dir.path(), &["rules", "modals"])?;
    assert_eq!(detail_run.code, 0, "{}", detail_run.stderr);
    assert!(
        detail_run.stdout.contains("\nThe severity is `warning`, and the default severity is `error`.\n"),
        "{}",
        detail_run.stdout
    );

    let unknown_run = run_cli(custom_dir.path(), &["rules", "NoSuchRule"])?;
    assert_eq!(unknown_run.code, 2);
    assert!(unknown_run.stderr.contains("NoSuchRule"), "{}", unknown_run.stderr);

    write_file(custom_dir.path(), ".tersely.toml", "severity = {modals = \"fatal\"}\n")?;
    let invalid_run = run_cli(custom_dir.path(), &["rules"])?;
    assert_eq!(invalid_run.code, 2);
    assert!(invalid_run.stderr.contains("severity"), "{}", invalid_run.stderr);
    Ok(())
}

#[test]
fn rules_does_not_panic_when_the_reader_closes_the_pipe() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    let mut child = std::process::Command::new(tersely_binary())
        .arg("rules")
        .current_dir(temp_dir.path())
        .env("GIT_CEILING_DIRECTORIES", ceiling_dir(temp_dir.path())?)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    drop(child.stdout.take());
    let mut stderr = String::new();
    std::io::Read::read_to_string(&mut child.stderr.take().ok_or("no stderr")?, &mut stderr)?;
    child.wait()?;
    assert!(!stderr.contains("panicked"), "{stderr}");
    Ok(())
}

#[test]
fn outside_git_rules_and_check_msg_follow_nearest_pyproject() -> TestResult {
    struct CommitMessageCase<'a> {
        config: &'a str,
        expected_code: i32,
        expected_severities: &'a [&'a str],
    }

    let temp_dir = tempfile::tempdir()?;
    let ceiling = ceiling_dir(temp_dir.path())?;
    write_files(
        temp_dir.path(),
        &[("pyproject.toml", "[tool.tersely.severity]\nmodals = \"warning\"\n"), ("sub/deeper/x.py", "")],
    )?;
    let run = run_cli_outside_git(&temp_dir.path().join("sub/deeper"), &ceiling, &["rules"])?;
    assert_eq!(run.code, 0, "{}", run.stderr);
    let modals_line = run.stdout.lines().find(|line| line.starts_with("modals:")).ok_or("missing modals")?;
    assert!(modals_line.starts_with("modals: warning (default error): "), "{modals_line}");

    let message_text = "feat: add x\n\nDo not leave out a step.\n";
    let cases = [
        CommitMessageCase {
            config: "[tool.tersely.severity]\nphrasal-verbs = \"warning\"\n",
            expected_code: 0,
            expected_severities: &["warning"],
        },
        CommitMessageCase {
            config: "[tool.tersely]\nseverity = {phrasal-verbs = \"suggestion\"}\n",
            expected_code: 0,
            expected_severities: &[],
        },
        CommitMessageCase { config: "", expected_code: 1, expected_severities: &["error"] },
    ];
    for case in cases {
        let case_dir = tempfile::tempdir()?;
        let case_ceiling = ceiling_dir(case_dir.path())?;
        write_files(case_dir.path(), &[("pyproject.toml", case.config), ("sub/msg.txt", message_text)])?;
        let case_run = run_cli_outside_git(&case_dir.path().join("sub"), &case_ceiling, &["check-msg", "msg.txt"])?;
        assert_eq!(case_run.code, case.expected_code, "{}", case_run.stderr);
        let severities: Vec<String> =
            parse_findings(&case_run.stdout)?.into_iter().map(|finding| finding.severity).collect();
        assert_eq!(severities, case.expected_severities);
    }
    Ok(())
}

#[test]
fn init_installs_expanded_templates_and_preserves_settings() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    let run = run_cli(temp_dir.path(), &["init", "--dir", path_as_str(temp_dir.path())?])?;
    assert_eq!(run.code, 0, "{}", run.stderr);
    for root_dir in [".claude", ".agents"] {
        for skill in
            ["tersely-review", "tersely-audit", "tersely-find-rationale", "tersely-doc-review", "tersely-doc-audit"]
        {
            let skill_path = temp_dir.path().join(format!("{root_dir}/skills/{skill}/SKILL.md"));
            assert!(skill_path.is_file(), "{}", skill_path.display());
            let text = fs::read_to_string(&skill_path)?;
            assert!(!text.contains("{{"), "{root_dir}/{skill}");
        }
        let review_text =
            fs::read_to_string(temp_dir.path().join(format!("{root_dir}/skills/tersely-review/SKILL.md")))?;
        assert!(review_text.contains("A rewrite retains the meaning of the old text."));
        assert!(review_text.contains("ORCA_CLI_COMMAND"));
        let audit_entry =
            fs::read_to_string(temp_dir.path().join(format!("{root_dir}/skills/tersely-audit/SKILL.md")))?;
        assert!(audit_entry.contains("ORCA_CLI_COMMAND"));
        for (skill, stages) in [
            ("tersely-audit", ["stage1.md", "stage3.md", "stage4.md"]),
            ("tersely-doc-audit", ["stage1.md", "stage2.md", "stage3.md"]),
        ] {
            for stage in stages {
                let stage_path = temp_dir.path().join(format!("{root_dir}/skills/{skill}/{stage}"));
                assert!(stage_path.is_file(), "{}", stage_path.display());
                let stage_text = fs::read_to_string(&stage_path)?;
                assert!(!stage_text.contains("{{"), "{root_dir}/{skill}/{stage}");
            }
        }
        let audit_stage4 =
            fs::read_to_string(temp_dir.path().join(format!("{root_dir}/skills/tersely-audit/stage4.md")))?;
        assert!(audit_stage4.contains("A rewrite retains the meaning of the old text."));
        assert!(temp_dir.path().join(format!("{root_dir}/agents/comment-editor.md")).is_file());
    }
    let claude_audit = fs::read_to_string(temp_dir.path().join(".claude/skills/tersely-audit/SKILL.md"))?;
    assert!(claude_audit.contains("run_in_background: false"));
    assert!(claude_audit.contains(".claude/skills/tersely-audit/stage1.md"));
    let agy_audit = fs::read_to_string(temp_dir.path().join(".agents/skills/tersely-audit/SKILL.md"))?;
    assert!(agy_audit.contains("invoke_subagent"));
    assert!(agy_audit.contains(".agents/skills/tersely-audit/stage1.md"));

    for (target, present_dir, absent_dir) in [("claude", ".claude", ".agents"), ("agy", ".agents", ".claude")] {
        let target_dir = tempfile::tempdir()?;
        let target_run =
            run_cli(target_dir.path(), &["init", "--dir", path_as_str(target_dir.path())?, "--target", target])?;
        assert_eq!(target_run.code, 0, "{}", target_run.stderr);
        assert!(target_dir.path().join(format!("{present_dir}/skills/tersely-audit/SKILL.md")).is_file());
        assert!(!target_dir.path().join(absent_dir).exists());
    }
    assert!(!temp_dir.path().join(".claude/settings.json").exists());

    for raw in ["{\"hooks\": {\"Stop\": []}}", "{ not json"] {
        let settings_dir = tempfile::tempdir()?;
        let settings_path = settings_dir.path().join(".claude/settings.json");
        fs::create_dir_all(settings_path.parent().ok_or("missing settings parent")?)?;
        fs::write(&settings_path, raw)?;
        assert_eq!(run_cli(settings_dir.path(), &["init", "--dir", path_as_str(settings_dir.path())?])?.code, 0);
        assert_eq!(fs::read_to_string(&settings_path)?, raw);
    }

    Ok(())
}

#[test]
fn check_msg_options_order_severity_ignore_line_numbers_and_json() -> TestResult {
    let warning_message = "feat: add x\n\nPlease run the loader.\n";
    assert_eq!(check_msg_run(warning_message, None, &["--max-warnings", "0"])?.code, 1);
    assert_eq!(
        check_msg_run(warning_message, Some("severity = {please = \"suggestion\"}\n"), &["--max-warnings", "0"])?.code,
        0
    );
    assert_eq!(
        check_msg_run(warning_message, Some("severity = {please = \"suggestion\"}\n"), &["--isolated", "--exit-zero"])?
            .code,
        0
    );
    assert_eq!(check_msg_run(warning_message, None, &["--statistics"])?.stdout, "     1  warning     please\n");

    let order_message = "feat: add x\n\nKeep the old cache; don't use the new cache.\n";
    for format in ["text", "grouped"] {
        let stdout = check_msg_run(order_message, None, &["--format", format])?.stdout;
        let semicolon_offset = stdout.find("semicolon").ok_or("missing semicolon")?;
        let contractions_offset = stdout.find("contractions").ok_or("missing contractions")?;
        assert!(semicolon_offset < contractions_offset, "{stdout}");
    }
    let statistics = check_msg_run(order_message, None, &["--statistics"])?.stdout;
    assert_eq!(check_msg_run(order_message, None, &["--format", "grouped", "--statistics"])?.stdout, statistics);
    assert!(statistics.contains("semicolon"), "{statistics}");

    let terms_run =
        check_msg_run("feat: add x\n\nEach record holds one value.\n", Some("[terms]\nrow = [\"record\"]\n"), &[])?;
    assert_eq!(
        parse_findings(&terms_run.stdout)?
            .into_iter()
            .map(|finding| (finding.severity, finding.rule))
            .collect::<Vec<_>>(),
        [("warning".to_string(), "terms".to_string())]
    );

    let warning_run = check_msg_run(warning_message, None, &[])?;
    assert_eq!(warning_run.code, 0, "{}", warning_run.stderr);
    assert_eq!(
        parse_findings(&warning_run.stdout)?
            .into_iter()
            .map(|finding| (finding.severity, finding.rule))
            .collect::<Vec<_>>(),
        [("warning".to_string(), "please".to_string())]
    );

    let both_message = "feat: add x\n\nPlease run the loader. Do not leave out a step.\n";
    let both_run = check_msg_run(both_message, None, &[])?;
    assert_eq!(both_run.code, 1, "{}", both_run.stderr);
    assert_eq!(
        parse_findings(&both_run.stdout)?.into_iter().map(|finding| finding.severity).collect::<Vec<_>>(),
        ["warning", "error"]
    );
    let min_error_run = check_msg_run(both_message, None, &["--min-severity", "error"])?;
    assert_eq!(min_error_run.code, 1, "{}", min_error_run.stderr);
    assert_eq!(
        parse_findings(&min_error_run.stdout)?.into_iter().map(|finding| finding.severity).collect::<Vec<_>>(),
        ["error"]
    );

    let downgraded_run = check_msg_run(both_message, Some("severity = {phrasal-verbs = \"warning\"}\n"), &[])?;
    assert_eq!(downgraded_run.code, 0);
    assert_eq!(
        parse_findings(&downgraded_run.stdout)?.into_iter().map(|finding| finding.severity).collect::<Vec<_>>(),
        ["warning", "warning"]
    );
    let ignored_run = check_msg_run(
        both_message,
        Some("severity = {phrasal-verbs = \"suggestion\", please = \"suggestion\"}\n"),
        &[],
    )?;
    assert_eq!((ignored_run.code, ignored_run.stdout.as_str()), (0, ""));

    let numbered_run =
        check_msg_run("\nfeat: you should add x\n# a comment line of git\n\nYou should add y.\n", None, &[])?;
    assert_eq!(
        parse_findings(&numbered_run.stdout)?
            .into_iter()
            .map(|finding| (finding.line_number, finding.column, finding.rule))
            .collect::<Vec<_>>(),
        [(2, 11, "modals".to_string()), (5, 5, "modals".to_string())]
    );

    let json_run = check_msg_run(warning_message, None, &["--format", "json"])?;
    assert_eq!(parse_json(&json_run.stdout)?[0]["rule"], "please");
    Ok(())
}

#[test]
fn check_msg_handles_trailers_prose_headers_and_bad_trailers_config() -> TestResult {
    let raw = concat!(
        "chore(deps): update tree-sitter\n\n",
        "Update dependency.\n",
        "Note: keep this line in body.\n\n",
        "Reviewed-by: missing stop\n",
        "Signed-off-by: missing stop\n",
        "# ------------------------ >8 ------------------------\n",
        "This ignored scissor text would fail without scissor stripping.\n",
    );
    let clean_run = check_msg_run(raw, None, &[])?;
    assert_eq!((clean_run.code, clean_run.stdout.as_str()), (0, ""), "{}", clean_run.stderr);

    let breaking = "feat: add x\n\nBody line.\n\nBREAKING CHANGE: this should break.\n";
    let breaking_run = check_msg_run(breaking, None, &[])?;
    assert_eq!(
        parse_findings(&breaking_run.stdout)?.into_iter().map(|finding| finding.rule).collect::<Vec<_>>(),
        ["modals"]
    );

    let prose_reason = "feat: add x\n\nBody line.\n\nReason: this should never happen.\nSigned-off-by: missing stop\n";
    let prose_reason_run = check_msg_run(prose_reason, None, &[])?;
    assert_eq!(
        parse_findings(&prose_reason_run.stdout)?.into_iter().map(|finding| finding.rule).collect::<Vec<_>>(),
        ["modals"]
    );

    for trailer in [
        "Signed-off-by: missing stop",
        "Reviewed-BY: missing stop",
        "Change-Id: I123",
        "fixes: missing stop",
        "See-also: missing stop",
        "Cc: missing stop",
        "Change-Id: I123\nFixes: a long\n  title",
    ] {
        let message = format!("feat: add x\n\nBody.\n\n{trailer}\n");
        let run = check_msg_run(&message, None, &[])?;
        assert_eq!((run.code, run.stdout.as_str()), (0, ""), "{trailer}: {}", run.stderr);
    }

    let custom_trailer_message = "feat: add x\n\nBody.\n\nJira: should fail.\n";
    assert_eq!(check_msg_run(custom_trailer_message, None, &[])?.code, 1);
    let repo = tempfile::tempdir()?;
    git_init(repo.path())?;
    write_files(
        repo.path(),
        &[("pyproject.toml", "[tool.tersely]\ntrailers = [\"Jira\", \"Team\"]\n"), ("msg.txt", custom_trailer_message)],
    )?;
    assert_eq!(run_cli(repo.path(), &["check-msg", "msg.txt"])?.code, 0);

    write_file(repo.path(), "pyproject.toml", "[tool.tersely]\ntrailers = \"Jira\"\n")?;
    let invalid_run = run_cli(repo.path(), &["check-msg", "msg.txt"])?;
    assert_eq!(invalid_run.code, 2);
    assert!(invalid_run.stderr.contains("pyproject.toml"), "{}", invalid_run.stderr);
    assert!(invalid_run.stderr.contains("trailers = \"Jira\""), "{}", invalid_run.stderr);
    assert!(invalid_run.stderr.contains("expected a sequence"), "{}", invalid_run.stderr);
    Ok(())
}

#[test]
fn a_config_file_in_a_folder_scopes_its_globs_to_that_folder_in_check_msg_as_in_check() -> TestResult {
    let repo = tempfile::tempdir()?;
    git_init(repo.path())?;
    write_files(
        repo.path(),
        &[
            ("sub/.tersely.toml", "[per-file-severity]\n\"msg.md\" = { modals = \"suggestion\" }\n"),
            ("sub/msg.md", "The parser should stop here.\n"),
        ],
    )?;
    for command in ["check", "check-msg"] {
        let run = run_cli(repo.path(), &[command, "sub/msg.md", "--config", "sub/.tersely.toml"])?;
        assert_eq!((run.code, run.stdout.as_str()), (0, ""), "{command}: {}", run.stderr);
    }
    Ok(())
}

fn collect_markdown_sources(dir: &Path) -> TestResult<Vec<PathBuf>> {
    let mut sources = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            sources.extend(collect_markdown_sources(&path)?);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("md") {
            sources.push(path);
        }
    }
    sources.sort();
    Ok(sources)
}

#[test]
fn each_skill_file_is_installed_and_referenced_by_its_entry() -> TestResult {
    let skills_root = repository_root().join("ai/skills");
    for dir_entry in fs::read_dir(&skills_root)? {
        let skill_dir = dir_entry?.path();
        if !skill_dir.is_dir() {
            continue;
        }
        let skill_name = skill_dir.file_name().and_then(|name| name.to_str()).ok_or("non-utf8 skill dir")?;
        let skill_entry_path = skill_dir.join("SKILL.md");
        assert!(skill_entry_path.is_file(), "skill folder without SKILL.md: {}", skill_dir.display());
        let skill_entry_text = fs::read_to_string(&skill_entry_path)?;
        let prefix = format!("{{{{target_dir}}}}/skills/{skill_name}/");
        for token in skill_entry_text.split('`') {
            if let Some(relative) = token.strip_prefix(&prefix)
                && relative.strip_suffix(".md").is_some()
            {
                assert!(skill_dir.join(relative).is_file(), "missing referenced skill file: {token}");
            }
        }
        for source in collect_markdown_sources(&skill_dir)? {
            if source != skill_entry_path {
                let relative = source.strip_prefix(&skill_dir)?.to_string_lossy().replace('\\', "/");
                let expected_reference = format!("{prefix}{relative}");
                assert!(
                    skill_entry_text.contains(&expected_reference),
                    "unreferenced auxiliary skill file: {}",
                    source.display()
                );
                let auxiliary_text = fs::read_to_string(&source)?;
                assert!(!auxiliary_text.starts_with("---\n"), "unexpected frontmatter in {}", source.display());
            }
        }
    }
    Ok(())
}

#[test]
fn target_templates_stay_symmetric_and_isolated() -> TestResult {
    let root = repository_root();
    let claude_targets: Vec<String> = collect_markdown_sources(&root.join("ai/targets/claude"))?
        .into_iter()
        .map(|path| path.strip_prefix(root.join("ai/targets/claude")).map(|rel| rel.to_string_lossy().into_owned()))
        .collect::<Result<_, _>>()?;
    let agy_targets: Vec<String> = collect_markdown_sources(&root.join("ai/targets/agy"))?
        .into_iter()
        .map(|path| path.strip_prefix(root.join("ai/targets/agy")).map(|rel| rel.to_string_lossy().into_owned()))
        .collect::<Result<_, _>>()?;
    assert_eq!(claude_targets, agy_targets);

    for source in collect_markdown_sources(&root.join("ai"))? {
        if source.starts_with(root.join("ai/targets")) {
            continue;
        }
        let text = fs::read_to_string(&source)?;
        assert!(!text.contains(".claude/"), "hardcoded .claude/ in {}", source.display());
        assert!(!text.contains(".agents/"), "hardcoded .agents/ in {}", source.display());
    }

    for source in collect_markdown_sources(&root.join(".claude/skills"))?
        .into_iter()
        .chain(collect_markdown_sources(&root.join(".claude/agents"))?)
    {
        let text = fs::read_to_string(&source)?;
        assert!(!text.contains(".agents/"), "cross-target .agents/ in {}", source.display());
        assert!(!text.contains("Antigravity"), "cross-target Antigravity in {}", source.display());
    }
    for source in collect_markdown_sources(&root.join(".agents/skills"))?
        .into_iter()
        .chain(collect_markdown_sources(&root.join(".agents/agents"))?)
    {
        let text = fs::read_to_string(&source)?;
        assert!(!text.contains(".claude/"), "cross-target .claude/ in {}", source.display());
        assert!(!text.contains("Claude Code"), "cross-target Claude Code in {}", source.display());
    }
    for source in collect_markdown_sources(&root.join(".agents/agents"))? {
        let text = fs::read_to_string(&source)?;
        assert!(!text.contains("\ntools:"), "Claude-specific tools frontmatter in {}", source.display());
    }
    Ok(())
}

#[test]
fn ai_templates_follow_principles_order_docs_sync_and_no_model_frontmatter() -> TestResult {
    let root = repository_root();
    let skills = collect_markdown_sources(&root.join("ai/skills"))?;
    let agents = collect_markdown_sources(&root.join("ai/agents"))?;
    let skill_entries: Vec<&PathBuf> =
        skills.iter().filter(|path| path.file_name().and_then(|name| name.to_str()) == Some("SKILL.md")).collect();
    assert_ne!(skill_entries, Vec::<&PathBuf>::new());
    assert_ne!(agents, Vec::<PathBuf>::new());

    for source in skill_entries.into_iter().chain(agents.iter()) {
        let text = fs::read_to_string(source)?;
        let include = if text.contains("{{include:principles}}") {
            "{{include:principles}}"
        } else if text.contains("{{include:documents/principles}}") {
            "{{include:documents/principles}}"
        } else {
            return Err(format!("missing principles include in {}", source.display()).into());
        };
        let mut parts = text.splitn(3, "---\n");
        let _ = parts.next();
        let _ = parts.next();
        let body = parts.next().ok_or_else(|| format!("missing frontmatter in {}", source.display()))?;
        let before = body.split(include).next().ok_or("missing split")?;
        assert!(
            !before.lines().any(|line| line.starts_with("## ") || line.starts_with("{{include:")),
            "heading or include before principles in {}",
            source.display()
        );
    }

    let shared_principles = fs::read_to_string(root.join("ai/shared/principles.md"))?;
    let start = shared_principles.find("1. ").ok_or("missing numbered list")?;
    let docs_principles = fs::read_to_string(root.join("docs/concepts/principles.md"))?;
    assert!(docs_principles.contains(&shared_principles[start..]), "docs/concepts/principles.md is out of sync");

    for agent in &agents {
        let text = fs::read_to_string(agent)?;
        let frontmatter =
            text.split("---\n").nth(1).ok_or_else(|| format!("missing frontmatter in {}", agent.display()))?;
        assert!(
            !frontmatter.lines().any(|line| line.starts_with("model:")),
            "model frontmatter in {}",
            agent.display()
        );
    }
    Ok(())
}

// Windows does not remove the current directory of a process.
#[cfg(unix)]
#[test]
fn a_current_directory_that_tersely_cannot_read_stops_the_command() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    let removed_dir = temp_dir.path().join("removed");
    fs::create_dir(&removed_dir)?;
    // The shell enters the folder and removes it, so `tersely` starts in a current directory that no longer exists.
    let output = std::process::Command::new("sh")
        .args(["-c", r#"cd "$1" && rmdir "$1" && exec "$2" check"#, "sh"])
        .arg(&removed_dir)
        .arg(tersely_binary())
        .output()?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(stderr.starts_with("error: cannot read the current directory: "), "{stderr}");
    Ok(())
}
