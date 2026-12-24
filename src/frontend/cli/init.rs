// SPDX-License-Identifier: MIT
//! This module implements the `tersely init` subcommand, which installs Claude Code and Antigravity skills and agents.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

use crate::frontend::cli::{CommandResult, ExitStatus};
use crate::infra::paths::resolve_path;
use crate::outcome::error::{Error, Result};

include!(concat!(env!("OUT_DIR"), "/embedded_ai.rs"));

static INCLUDE_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"(?m)^\{\{include:((?:[\w-]+/)?[\w-]+)\}\}\n"));

fn lookup_ai_file(key: &str) -> Option<&'static str> {
    AI_FILES.iter().find(|&&(path, _)| path == key).map(|&(_, content)| content)
}

/// This limit causes a template that includes itself to fail with an error instead of a recursion without end.
const MAX_INCLUDE_DEPTH: usize = 9;

/// This enum selects which platform directories `init` installs into.
#[derive(clap::ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetSelection {
    Claude,
    Agy,
    All,
}

impl TargetSelection {
    fn platforms(self) -> &'static [TargetPlatform] {
        match self {
            Self::Claude => &[TargetPlatform::Claude],
            Self::Agy => &[TargetPlatform::Agy],
            Self::All => &[TargetPlatform::Claude, TargetPlatform::Agy],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TargetPlatform {
    Claude,
    Agy,
}

impl TargetPlatform {
    fn root_dir(self) -> &'static str {
        match self {
            Self::Claude => ".claude",
            Self::Agy => ".agents",
        }
    }

    fn template_folder(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Agy => "agy",
        }
    }
}

/// Replaces each include line of `template` with the text that `lookup` returns for `platform`.
///
/// `{{include:target/NAME}}` reads `targets/<platform>/NAME.md`.
/// `{{include:DIR/NAME}}` reads `DIR/NAME.md`, and `{{include:NAME}}` reads `shared/NAME.md`.
/// Includes can nest to at most `MAX_INCLUDE_DEPTH` levels.
/// `{{target_dir}}` expands to the root directory of `platform` (`.claude` or `.agents`).
fn expand_template<'a>(
    template: &str,
    platform: TargetPlatform,
    lookup: &impl Fn(&str) -> Option<&'a str>,
) -> Result<String> {
    let expanded_text = expand_includes(template, platform, lookup, 1)?;
    Ok(expanded_text.replace("{{target_dir}}", platform.root_dir()))
}

fn expand_includes<'a>(
    template: &str,
    platform: TargetPlatform,
    lookup: &impl Fn(&str) -> Option<&'a str>,
    depth: usize,
) -> Result<String> {
    let mut failure: Option<Error> = None;
    let expanded_text = INCLUDE_RE.replace_all(template, |captures: &regex::Captures<'_>| {
        if failure.is_some() {
            return String::new();
        }
        let name = &captures[1];
        let key = if let Some(target_name) = name.strip_prefix("target/") {
            format!("targets/{}/{target_name}.md", platform.template_folder())
        } else if name.contains('/') {
            format!("{name}.md")
        } else {
            format!("shared/{name}.md")
        };
        let result = match lookup(&key) {
            None => Err(Error::template(format!("missing included template: {key}"))),
            Some(_) if depth > MAX_INCLUDE_DEPTH => {
                Err(Error::template(format!("the includes of a template nest more than {MAX_INCLUDE_DEPTH} times")))
            }
            Some(content) => expand_includes(content, platform, lookup, depth + 1),
        };
        result.unwrap_or_else(|err| {
            failure = Some(err);
            String::new()
        })
    });
    match failure {
        Some(err) => Err(err),
        None => Ok(expanded_text.into_owned()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteMode {
    SkipExisting,
    Overwrite,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WriteStatus {
    Written,
    Skipped,
}

impl fmt::Display for WriteStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Written => "written",
            Self::Skipped => "skipped (exists)",
        })
    }
}

/// Removes the Claude-specific `tools:` line from an agent file's YAML frontmatter.
fn strip_frontmatter_tools(content: &str) -> String {
    let Some(rest) = content.strip_prefix("---\n") else {
        return content.to_owned();
    };
    let Some((frontmatter, body)) = rest.split_once("\n---\n") else {
        return content.to_owned();
    };
    let mut output = String::with_capacity(content.len());
    output.push_str("---\n");
    for line in frontmatter.lines() {
        if !line.starts_with("tools:") {
            output.push_str(line);
            output.push('\n');
        }
    }
    output.push_str("---\n");
    output.push_str(body);
    output
}

/// This struct pairs a relative installation path with its platform and embedded template text.
struct InstallEntry<'a> {
    relative_destination: PathBuf,
    platform: TargetPlatform,
    is_agent: bool,
    template: &'a str,
}

fn install_file(destination: &Path, content: &str, mode: WriteMode) -> Result<WriteStatus> {
    if destination.exists() && mode == WriteMode::SkipExisting {
        return Ok(WriteStatus::Skipped);
    }
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|err| Error::io(format!("failed to create {}", parent.display()), err))?;
    }
    fs::write(destination, content.as_bytes())
        .map_err(|err| Error::io(format!("failed to write {}", destination.display()), err))?;
    Ok(WriteStatus::Written)
}

/// Installs embedded skills and agents for `selection` into `dir`.
pub fn run(dir: &Path, mode: WriteMode, selection: TargetSelection) -> CommandResult {
    let root = resolve_path(dir);
    let mut entries: Vec<InstallEntry<'_>> = Vec::new();
    for &platform in selection.platforms() {
        let platform_root = PathBuf::from(platform.root_dir());
        for &(relative_path, template) in AI_FILES {
            if let Some(rest) = relative_path.strip_prefix("skills/")
                && rest.contains('/')
            {
                let mut relative_destination = platform_root.join("skills");
                relative_destination.extend(rest.split('/'));
                entries.push(InstallEntry { relative_destination, platform, is_agent: false, template });
            }
        }
        for &(relative_path, template) in AI_FILES {
            if let Some(rest) = relative_path.strip_prefix("agents/")
                && let Some(agent_name) = rest.strip_suffix(".md")
                && !agent_name.contains('/')
            {
                entries.push(InstallEntry {
                    relative_destination: platform_root.join("agents").join(format!("{agent_name}.md")),
                    platform,
                    is_agent: true,
                    template,
                });
            }
        }
    }

    for entry in entries {
        let expanded_text = expand_template(entry.template, entry.platform, &lookup_ai_file)?;
        let content = if entry.platform == TargetPlatform::Agy && entry.is_agent {
            strip_frontmatter_tools(&expanded_text)
        } else {
            expanded_text
        };
        let status = install_file(&root.join(&entry.relative_destination), &content, mode)?;
        println!("{}: {status}", entry.relative_destination.display());
    }

    Ok(ExitStatus::Clean)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_template_resolves_all_skills_and_agents() -> std::result::Result<(), Box<dyn std::error::Error>> {
        for platform in [TargetPlatform::Claude, TargetPlatform::Agy] {
            for &(relative_path, template) in AI_FILES {
                if relative_path.starts_with("skills/") || relative_path.starts_with("agents/") {
                    let expanded_text = expand_template(template, platform, &lookup_ai_file)?;
                    assert!(!expanded_text.contains("{{"), "{platform:?}: {relative_path} left an unexpanded include");
                }
            }
        }
        let err = expand_template("{{include:no_such_template}}\n", TargetPlatform::Claude, &lookup_ai_file)
            .err()
            .ok_or("expected missing template error")?;
        assert!(matches!(&err, Error::Template(message) if message.contains("no_such_template")), "{err}");
        let target_err = expand_template("{{include:target/no_such_target}}\n", TargetPlatform::Agy, &lookup_ai_file)
            .err()
            .ok_or("expected missing target template error")?;
        assert!(
            matches!(&target_err, Error::Template(message) if message.contains("targets/agy/no_such_target.md")),
            "{target_err}"
        );
        Ok(())
    }

    #[test]
    fn init_creates_skills_and_agents() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        assert!(matches!(run(dir.path(), WriteMode::SkipExisting, TargetSelection::All), Ok(ExitStatus::Clean)));
        for root_dir in [".claude", ".agents"] {
            for skill in
                ["tersely-review", "tersely-audit", "tersely-find-rationale", "tersely-doc-review", "tersely-doc-audit"]
            {
                assert!(dir.path().join(format!("{root_dir}/skills/{skill}/SKILL.md")).is_file(), "{root_dir}/{skill}");
            }
            for (skill, stages) in [
                ("tersely-audit", ["stage1.md", "stage3.md", "stage4.md"]),
                ("tersely-doc-audit", ["stage1.md", "stage2.md", "stage3.md"]),
            ] {
                for stage in stages {
                    assert!(
                        dir.path().join(format!("{root_dir}/skills/{skill}/{stage}")).is_file(),
                        "{root_dir}/{skill}/{stage}"
                    );
                }
            }
            assert!(dir.path().join(format!("{root_dir}/agents/comment-editor.md")).is_file(), "{root_dir}");
        }
        let claude_deleter = fs::read_to_string(dir.path().join(".claude/agents/comment-deleter.md"))?;
        assert!(claude_deleter.contains("\ntools: "));
        let agy_deleter = fs::read_to_string(dir.path().join(".agents/agents/comment-deleter.md"))?;
        assert!(!agy_deleter.contains("\ntools: "));
        let mut names = Vec::new();
        for entry in fs::read_dir(dir.path())? {
            names.push(entry?.file_name().to_string_lossy().into_owned());
        }
        names.sort();
        assert_eq!(names, [".agents", ".claude"]);
        Ok(())
    }

    #[test]
    fn init_respects_single_target_selection() -> std::result::Result<(), Box<dyn std::error::Error>> {
        for (selection, present_dir, absent_dir) in
            [(TargetSelection::Claude, ".claude", ".agents"), (TargetSelection::Agy, ".agents", ".claude")]
        {
            let dir = tempfile::tempdir()?;
            assert!(matches!(run(dir.path(), WriteMode::SkipExisting, selection), Ok(ExitStatus::Clean)));
            assert!(dir.path().join(format!("{present_dir}/skills/tersely-audit/SKILL.md")).is_file());
            assert!(!dir.path().join(absent_dir).exists());
        }
        Ok(())
    }

    #[test]
    fn a_skill_expands_the_shared_text_of_each_include() -> std::result::Result<(), Box<dyn std::error::Error>> {
        for (platform, standalone_marker) in
            [(TargetPlatform::Claude, "run_in_background: false"), (TargetPlatform::Agy, "invoke_subagent")]
        {
            let mut entry_text_by_skill: std::collections::BTreeMap<&str, String> = std::collections::BTreeMap::new();
            let mut combined_text_by_skill: std::collections::BTreeMap<&str, String> =
                std::collections::BTreeMap::new();
            for &(relative_path, template) in AI_FILES {
                if let Some(rest) = relative_path.strip_prefix("skills/")
                    && let Some((skill_name, file_name)) = rest.split_once('/')
                {
                    let text = expand_template(template, platform, &lookup_ai_file)?;
                    assert!(!text.contains("{{"), "{platform:?}: {relative_path}");
                    combined_text_by_skill.entry(skill_name).or_default().push_str(&text);
                    if file_name == "SKILL.md" {
                        entry_text_by_skill.insert(skill_name, text);
                    }
                }
            }
            assert_eq!(entry_text_by_skill.len(), 5);
            for skill in ["tersely-review", "tersely-audit", "tersely-doc-review", "tersely-doc-audit"] {
                let entry_text = entry_text_by_skill.get(skill).ok_or_else(|| format!("missing entry for {skill}"))?;
                assert!(entry_text.contains("ORCA_CLI_COMMAND"), "{platform:?}: {skill}");
                assert!(entry_text.contains(standalone_marker), "{platform:?}: {skill}");
                assert!(entry_text.contains("The tersely defaults"), "{platform:?}: {skill}");
                let combined_text =
                    combined_text_by_skill.get(skill).ok_or_else(|| format!("missing skill {skill}"))?;
                assert!(
                    combined_text.contains("A rewrite retains the meaning of the old text."),
                    "{platform:?}: {skill}"
                );
            }
            let rationale_skill_text =
                entry_text_by_skill.get("tersely-find-rationale").ok_or("missing tersely-find-rationale")?;
            assert!(rationale_skill_text.contains("THE IMPLEMENTATION BELOW IS NON-OBVIOUS"), "{platform:?}");
            assert!(rationale_skill_text.contains("The tersely defaults:"), "{platform:?}");
        }
        Ok(())
    }

    #[test]
    fn an_include_with_a_folder_reads_that_folder_next_to_shared() -> std::result::Result<(), Box<dyn std::error::Error>>
    {
        let files = [
            ("documents/judge.md", "judge\n{{include:inner}}\n{{include:target/run}}\n"),
            ("shared/inner.md", "inner\n"),
            ("targets/agy/run.md", "agy at {{target_dir}}"),
        ];
        let lookup = |key: &str| files.iter().find(|&&(path, _)| path == key).map(|&(_, content)| content);
        assert_eq!(
            expand_template("{{include:documents/judge}}\n", TargetPlatform::Agy, &lookup)?,
            "judge\ninner\nagy at .agents"
        );
        Ok(())
    }

    #[test]
    fn a_template_that_includes_itself_fails_and_a_nest_of_nine_levels_expands()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let looping = |key: &str| (key == "shared/loop.md").then_some("{{include:loop}}\n");
        let err = expand_template("{{include:loop}}\n", TargetPlatform::Claude, &looping)
            .err()
            .ok_or("expected a nesting error")?;
        assert!(matches!(&err, Error::Template(message) if message.contains("nest more than 9")), "{err}");

        let chain = |key: &str| {
            let level: usize = key.strip_prefix("shared/l")?.strip_suffix(".md")?.parse().ok()?;
            Some(if level < 9 {
                [
                    "{{include:l1}}\n",
                    "{{include:l2}}\n",
                    "{{include:l3}}\n",
                    "{{include:l4}}\n",
                    "{{include:l5}}\n",
                    "{{include:l6}}\n",
                    "{{include:l7}}\n",
                    "{{include:l8}}\n",
                    "{{include:l9}}\n",
                ][level]
            } else {
                "end"
            })
        };
        assert_eq!(expand_template("{{include:l1}}\n", TargetPlatform::Claude, &chain)?, "end");
        Ok(())
    }

    #[test]
    fn ai_files_load_embedded_assets() {
        assert!(AI_FILES.iter().any(|(path, _)| *path == "shared/principles.md"));
        assert!(AI_FILES.iter().any(|(path, _)| *path == "skills/tersely-review/SKILL.md"));
        assert!(AI_FILES.iter().any(|(path, _)| *path == "agents/comment-editor.md"));
        assert!(AI_FILES.iter().any(|(path, _)| *path == "targets/claude/start-agents.md"));
        assert!(AI_FILES.iter().any(|(path, _)| *path == "targets/agy/start-agents.md"));
    }
}
