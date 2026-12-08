// SPDX-License-Identifier: MIT
//! Tests `rules`, `init`, `check-msg`, and `ai/` template invariants.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::common::{
    TestResult, ceiling_dir, git_init, parse_findings, parse_json, path_str, repo_root, run_cli, run_cli_outside_git,
    write_file, write_files,
};

const EXPECTED_BUILTIN_RULES: &[&str] = &[
    "Aligned",
    "Ascii",
    "Banner",
    "British",
    "CommentedOutCode",
    "CppLineComment",
    "ExceptionReason",
    "Fragment",
    "LineBreak",
    "LineLength",
    "Modals",
    "OneSentencePerLine",
    "Semicolon",
    "Sentence",
    "SentenceLength",
    "Suppression",
    "Terms",
    "UnusedSuppression",
];

fn vale_rule_stems(root: &Path) -> TestResult<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    for entry in fs::read_dir(root.join("vale/Tersely"))? {
        let path = entry?.path();
        if path.extension().and_then(|e| e.to_str()) == Some("yml")
            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
        {
            let name = if stem == "PassiveGet" { "PassiveVoice" } else { stem };
            out.insert(name.to_string());
        }
    }
    Ok(out)
}

fn check_msg_run(text: &str, config: Option<&str>, args: &[&str]) -> TestResult<crate::common::CliRun> {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_file(tmp.path(), "msg.txt", text)?;
    if let Some(cfg) = config {
        write_file(tmp.path(), ".tersely.toml", cfg)?;
    }
    let mut full = vec!["check-msg", "msg.txt"];
    full.extend_from_slice(args);
    run_cli(tmp.path(), &full)
}

#[test]
fn rules_lists_all_rules_severities_and_supports_details_and_errors() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let ceiling = ceiling_dir(tmp.path())?;
    let proc = run_cli_outside_git(tmp.path(), &ceiling, &["rules"])?;
    assert_eq!((proc.code, proc.stderr.as_str()), (0, ""));

    let mut expected_ids: BTreeSet<String> = EXPECTED_BUILTIN_RULES.iter().map(|s| (*s).to_string()).collect();
    expected_ids.extend(vale_rule_stems(&repo_root())?);
    let expected_sorted: Vec<String> = expected_ids.into_iter().collect();

    let mut listed_ids = Vec::new();
    for line in proc.stdout.lines() {
        let (rule, rest) = line.split_once(": ").ok_or_else(|| format!("malformed rule line: {line}"))?;
        let (severity, description) = rest.split_once(": ").ok_or_else(|| format!("missing description: {line}"))?;
        assert!(["error", "warning", "suggestion"].contains(&severity), "{line}");
        assert!(!description.trim().is_empty(), "{line}");
        listed_ids.push(rule.to_string());
    }
    assert_eq!(listed_ids, expected_sorted);

    let custom = tempfile::tempdir()?;
    git_init(custom.path())?;
    write_file(custom.path(), ".tersely.toml", "severity = {Modals = \"warning\", Overused = \"error\"}\n")?;
    let custom_out = run_cli(custom.path(), &["rules"])?;
    let by_rule: BTreeMap<&str, &str> =
        custom_out.stdout.lines().filter_map(|l| Some((l.split(':').next()?, l))).collect();
    assert!(by_rule["Modals"].starts_with("Modals: warning (default error): "), "{}", by_rule["Modals"]);
    assert!(by_rule["Overused"].starts_with("Overused: error (default suggestion): "), "{}", by_rule["Overused"]);
    assert!(by_rule["Semicolon"].starts_with("Semicolon: error: "), "{}", by_rule["Semicolon"]);

    let detail = run_cli(custom.path(), &["rules", "Modals"])?;
    assert_eq!(detail.code, 0, "{}", detail.stderr);
    assert!(detail.stdout.contains("Modals (structural, warning, default error)"), "{}", detail.stdout);

    let unknown = run_cli(custom.path(), &["rules", "NoSuchRule"])?;
    assert_eq!(unknown.code, 2);
    assert!(unknown.stderr.contains("NoSuchRule"), "{}", unknown.stderr);

    write_file(custom.path(), ".tersely.toml", "severity = {Modals = \"fatal\"}\n")?;
    let bad = run_cli(custom.path(), &["rules"])?;
    assert_eq!(bad.code, 2);
    assert!(bad.stderr.contains("severity"), "{}", bad.stderr);
    Ok(())
}

#[test]
fn rules_does_not_panic_when_the_reader_closes_the_pipe() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let mut child = std::process::Command::new(crate::common::rust_bin())
        .arg("rules")
        .current_dir(tmp.path())
        .env("GIT_CEILING_DIRECTORIES", ceiling_dir(tmp.path())?)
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
    let tmp = tempfile::tempdir()?;
    let ceiling = ceiling_dir(tmp.path())?;
    write_files(
        tmp.path(),
        &[("pyproject.toml", "[tool.tersely.severity]\nModals = \"warning\"\n"), ("sub/deeper/x.py", "")],
    )?;
    let proc = run_cli_outside_git(&tmp.path().join("sub/deeper"), &ceiling, &["rules"])?;
    assert_eq!(proc.code, 0, "{}", proc.stderr);
    let modals = proc.stdout.lines().find(|l| l.starts_with("Modals:")).ok_or("missing Modals")?;
    assert!(modals.starts_with("Modals: warning (default error): "), "{modals}");

    let msg_text = "feat: add x\n\nDo not leave out a step.\n";
    let msg_cases: &[(&str, i32, &[&str])] = &[
        ("[tool.tersely.severity]\nPhrasalVerbs = \"warning\"\n", 0, &["warning"]),
        ("[tool.tersely]\nignore = [\"PhrasalVerbs\"]\n", 0, &[]),
        ("", 1, &["error"]),
    ];
    for &(cfg, code, levels) in msg_cases {
        let dir = tempfile::tempdir()?;
        let dir_ceiling = ceiling_dir(dir.path())?;
        write_files(dir.path(), &[("pyproject.toml", cfg), ("sub/msg.txt", msg_text)])?;
        let out = run_cli_outside_git(&dir.path().join("sub"), &dir_ceiling, &["check-msg", "msg.txt"])?;
        assert_eq!(out.code, code, "{}", out.stderr);
        let got: Vec<String> = parse_findings(&out.stdout)?.into_iter().map(|f| f.severity).collect();
        assert_eq!(got, levels);
    }
    Ok(())
}

#[test]
fn init_installs_expanded_templates_preserves_settings_warns_legacy_and_rejects_old_flags() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let proc = run_cli(tmp.path(), &["init", "--dir", path_str(tmp.path())?])?;
    assert_eq!(proc.code, 0, "{}", proc.stderr);
    for skill in ["tersely-review", "tersely-audit"] {
        let p = tmp.path().join(format!(".claude/skills/{skill}/SKILL.md"));
        assert!(p.is_file(), "{}", p.display());
        let text = fs::read_to_string(&p)?;
        assert!(!text.contains("{{"), "{skill}");
        assert!(text.contains("A rewrite keeps the meaning of the old text."), "{skill}");
        assert!(text.contains("ORCA_CLI_COMMAND"), "{skill}");
    }
    assert!(tmp.path().join(".claude/agents/comment-editor.md").is_file());
    assert!(!tmp.path().join(".claude/settings.json").exists());

    for raw in ["{\"hooks\": {\"Stop\": []}}", "{ not json"] {
        let settings_dir = tempfile::tempdir()?;
        let settings_path = settings_dir.path().join(".claude/settings.json");
        fs::create_dir_all(settings_path.parent().ok_or("missing settings parent")?)?;
        fs::write(&settings_path, raw)?;
        assert_eq!(run_cli(settings_dir.path(), &["init", "--dir", path_str(settings_dir.path())?])?.code, 0);
        assert_eq!(fs::read_to_string(&settings_path)?, raw);
    }

    let legacy = tempfile::tempdir()?;
    fs::create_dir_all(legacy.path().join(".claude/skills/tersely"))?;
    write_file(legacy.path(), ".claude/agents/comment-reviewer.md", "old\n")?;
    let leg_out = run_cli(legacy.path(), &["init", "--force", "--dir", path_str(legacy.path())?])?;
    assert_eq!(leg_out.code, 0, "{}", leg_out.stderr);
    assert!(
        leg_out.stdout.contains("note: .claude/agents/comment-reviewer.md is the reviewer of Tersely 0.0.3"),
        "{}",
        leg_out.stdout
    );
    let skill_notes: Vec<_> =
        leg_out.stdout.lines().filter(|l| l.starts_with("note: .claude/skills/tersely ")).collect();
    assert_eq!(skill_notes.len(), 1, "{}", leg_out.stdout);

    for opt in ["--agent", "--editor-model"] {
        let rej = run_cli(tmp.path(), &["init", opt, "claude"])?;
        assert_eq!(rej.code, 2, "{opt}: {}", rej.stdout);
    }
    Ok(())
}

#[test]
fn check_msg_options_order_severity_ignore_line_numbers_and_json() -> TestResult {
    let passive_msg = "feat: add x\n\nThe file is read by the loader.\n";
    assert_eq!(check_msg_run(passive_msg, None, &["--max-warnings", "0"])?.code, 1);
    assert_eq!(check_msg_run(passive_msg, Some("ignore = [\"PassiveVoice\"]\n"), &["--max-warnings", "0"])?.code, 0);
    assert_eq!(
        check_msg_run(passive_msg, Some("ignore = [\"PassiveVoice\"]\n"), &["--isolated", "--exit-zero"])?.code,
        0
    );
    assert_eq!(check_msg_run(passive_msg, None, &["--statistics"])?.stdout, "     1  warning     PassiveVoice\n");

    let order_msg = "feat: add x\n\nKeep the old cache; don't use the new cache.\n";
    for form in ["text", "grouped"] {
        let out = check_msg_run(order_msg, None, &["--format", form])?.stdout;
        let semi_pos = out.find("Semicolon").ok_or("missing Semicolon")?;
        let cont_pos = out.find("Contractions").ok_or("missing Contractions")?;
        assert!(semi_pos < cont_pos, "{out}");
    }
    let stats = check_msg_run(order_msg, None, &["--statistics"])?.stdout;
    assert_eq!(check_msg_run(order_msg, None, &["--format", "grouped", "--statistics"])?.stdout, stats);
    assert!(stats.contains("Semicolon"), "{stats}");

    let terms =
        check_msg_run("feat: add x\n\nEach record holds one value.\n", Some("[terms]\nrow = [\"record\"]\n"), &[])?;
    assert_eq!(
        parse_findings(&terms.stdout)?.into_iter().map(|f| (f.severity, f.rule)).collect::<Vec<_>>(),
        [("warning".to_string(), "Terms".to_string())]
    );

    let warn = check_msg_run(passive_msg, None, &[])?;
    assert_eq!(warn.code, 0, "{}", warn.stderr);
    assert_eq!(
        parse_findings(&warn.stdout)?.into_iter().map(|f| (f.severity, f.rule)).collect::<Vec<_>>(),
        [("warning".to_string(), "PassiveVoice".to_string())]
    );

    let both_msg = "feat: add x\n\nThe file is read by the loader. Do not leave out a step.\n";
    let both = check_msg_run(both_msg, None, &[])?;
    assert_eq!(both.code, 1, "{}", both.stderr);
    assert_eq!(parse_findings(&both.stdout)?.into_iter().map(|f| f.severity).collect::<Vec<_>>(), ["warning", "error"]);
    let min_err = check_msg_run(both_msg, None, &["--min-severity", "error"])?;
    assert_eq!(min_err.code, 1, "{}", min_err.stderr);
    assert_eq!(parse_findings(&min_err.stdout)?.into_iter().map(|f| f.severity).collect::<Vec<_>>(), ["error"]);

    let sev_downgrade = check_msg_run(both_msg, Some("severity = {PhrasalVerbs = \"warning\"}\n"), &[])?;
    assert_eq!(sev_downgrade.code, 0);
    assert_eq!(
        parse_findings(&sev_downgrade.stdout)?.into_iter().map(|f| f.severity).collect::<Vec<_>>(),
        ["warning", "warning"]
    );
    let ignored = check_msg_run(both_msg, Some("ignore = [\"PhrasalVerbs\", \"PassiveVoice\"]\n"), &[])?;
    assert_eq!((ignored.code, ignored.stdout.as_str()), (0, ""));

    let numbered =
        check_msg_run("\nfeat: you should add x\n# a comment line of git\n\nYou should add y.\n", None, &[])?;
    assert_eq!(
        parse_findings(&numbered.stdout)?.into_iter().map(|f| (f.line, f.column, f.rule)).collect::<Vec<_>>(),
        [(2, 11, "Modals".to_string()), (5, 5, "Modals".to_string())]
    );

    let json_proc = check_msg_run(passive_msg, None, &["--format", "json"])?;
    assert_eq!(parse_json(&json_proc.stdout)?[0]["rule"], "PassiveVoice");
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
    let clean = check_msg_run(raw, None, &[])?;
    assert_eq!((clean.code, clean.stdout.as_str()), (0, ""), "{}", clean.stderr);

    let breaking = "feat: add x\n\nBody line.\n\nBREAKING CHANGE: this should break.\n";
    let br_out = check_msg_run(breaking, None, &[])?;
    assert_eq!(parse_findings(&br_out.stdout)?.into_iter().map(|f| f.rule).collect::<Vec<_>>(), ["Modals"]);

    let prose_reason = "feat: add x\n\nBody line.\n\nReason: this should never happen.\nSigned-off-by: missing stop\n";
    let rs_out = check_msg_run(prose_reason, None, &[])?;
    assert_eq!(parse_findings(&rs_out.stdout)?.into_iter().map(|f| f.rule).collect::<Vec<_>>(), ["Modals"]);

    for trailer in [
        "Signed-off-by: missing stop",
        "Reviewed-BY: missing stop",
        "Change-Id: I123",
        "fixes: missing stop",
        "See-also: missing stop",
        "Cc: missing stop",
        "Change-Id: I123\nFixes: a long\n  title",
    ] {
        let msg = format!("feat: add x\n\nBody.\n\n{trailer}\n");
        let proc = check_msg_run(&msg, None, &[])?;
        assert_eq!((proc.code, proc.stdout.as_str()), (0, ""), "{trailer}: {}", proc.stderr);
    }

    let custom_trailer_msg = "feat: add x\n\nBody.\n\nJira: should fail.\n";
    assert_eq!(check_msg_run(custom_trailer_msg, None, &[])?.code, 1);
    let repo = tempfile::tempdir()?;
    git_init(repo.path())?;
    write_files(
        repo.path(),
        &[("pyproject.toml", "[tool.tersely]\ntrailers = [\"Jira\", \"Team\"]\n"), ("msg.txt", custom_trailer_msg)],
    )?;
    assert_eq!(run_cli(repo.path(), &["check-msg", "msg.txt"])?.code, 0);

    write_file(repo.path(), "pyproject.toml", "[tool.tersely]\ntrailers = \"Jira\"\n")?;
    let bad = run_cli(repo.path(), &["check-msg", "msg.txt"])?;
    assert_eq!(bad.code, 2);
    assert!(bad.stderr.contains("pyproject.toml"), "{}", bad.stderr);
    assert!(bad.stderr.contains("trailers = \"Jira\""), "{}", bad.stderr);
    assert!(bad.stderr.contains("expected a sequence"), "{}", bad.stderr);
    Ok(())
}

#[test]
fn a_config_file_in_a_folder_scopes_its_globs_to_that_folder_in_check_msg_as_in_check() -> TestResult {
    let repo = tempfile::tempdir()?;
    git_init(repo.path())?;
    write_files(
        repo.path(),
        &[
            ("sub/.tersely.toml", "[per-file-ignores]\n\"msg.md\" = [\"Modals\"]\n"),
            ("sub/msg.md", "The parser should stop here.\n"),
        ],
    )?;
    for command in ["check", "check-msg"] {
        let proc = run_cli(repo.path(), &[command, "sub/msg.md", "--config", "sub/.tersely.toml"])?;
        assert_eq!((proc.code, proc.stdout.as_str()), (0, ""), "{command}: {}", proc.stderr);
    }
    Ok(())
}

fn collect_markdown_sources(dir: &Path) -> TestResult<Vec<PathBuf>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            out.extend(collect_markdown_sources(&path)?);
        } else if path.extension().and_then(|e| e.to_str()) == Some("md") {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

#[test]
fn ai_templates_follow_principles_order_docs_sync_and_no_model_frontmatter() -> TestResult {
    let root = repo_root();
    let skills = collect_markdown_sources(&root.join("ai/skills"))?;
    let agents = collect_markdown_sources(&root.join("ai/agents"))?;
    assert_ne!(skills, Vec::<PathBuf>::new());
    assert_ne!(agents, Vec::<PathBuf>::new());

    for source in skills.iter().chain(agents.iter()) {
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
            !before.lines().any(|l| l.starts_with("## ") || l.starts_with("{{include:")),
            "heading or include before principles in {}",
            source.display()
        );
    }

    let shared_principles = fs::read_to_string(root.join("ai/shared/principles.md"))?;
    let start = shared_principles.find("1. ").ok_or("missing numbered list")?;
    let docs_principles = fs::read_to_string(root.join("docs/principles.md"))?;
    assert!(docs_principles.contains(&shared_principles[start..]), "docs/principles.md is out of sync");

    for agent in &agents {
        let text = fs::read_to_string(agent)?;
        let front = text.split("---\n").nth(1).ok_or_else(|| format!("missing frontmatter in {}", agent.display()))?;
        assert!(!front.lines().any(|l| l.starts_with("model:")), "model frontmatter in {}", agent.display());
    }
    Ok(())
}
