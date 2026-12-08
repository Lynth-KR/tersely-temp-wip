// SPDX-License-Identifier: MIT
//! Implements the `tersely init` subcommand installing Claude skills and agents.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

use crate::assets::AI_FILES;
use crate::cli::{CommandResult, ExitStatus};
use crate::error::{Error, Result};
use crate::paths::resolve_path;

const OLD_SKILL: &str = "tersely";
const OLD_AGENT: &str = "comment-reviewer";

static INCLUDE_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"(?m)^\{\{include:((?:[\w-]+/)?[\w-]+)\}\}\n"));

fn lookup_ai_file(key: &str) -> Option<&'static str> {
    AI_FILES.iter().find(|&&(path, _)| path == key).map(|&(_, content)| content)
}

/// The deepest nesting of includes that a template can have.
const MAX_INCLUDE_DEPTH: usize = 9;

/// Replaces each include line of `template` with the text that `lookup` returns for its `shared/` or folder key.
///
/// The included text can hold include lines itself, down to `MAX_INCLUDE_DEPTH` levels.
fn expand_includes<'a>(template: &str, lookup: &impl Fn(&str) -> Option<&'a str>) -> Result<String> {
    expand_level(template, lookup, 1)
}

fn expand_level<'a>(template: &str, lookup: &impl Fn(&str) -> Option<&'a str>, depth: usize) -> Result<String> {
    let mut failure: Option<Error> = None;
    let expanded = INCLUDE_RE.replace_all(template, |caps: &regex::Captures<'_>| {
        if failure.is_some() {
            return String::new();
        }
        let name = &caps[1];
        let key = if name.contains('/') { format!("{name}.md") } else { format!("shared/{name}.md") };
        let result = match lookup(&key) {
            None => Err(Error::template(format!("missing included template: {key}"))),
            Some(_) if depth > MAX_INCLUDE_DEPTH => {
                Err(Error::template("the includes of a template nest more than 10 times"))
            }
            Some(content) => expand_level(content, lookup, depth + 1),
        };
        result.unwrap_or_else(|err| {
            failure = Some(err);
            String::new()
        })
    });
    match failure {
        Some(err) => Err(err),
        None => Ok(expanded.into_owned()),
    }
}

/// How `write_if_missing` left a file.
enum Written {
    Written,
    Skipped,
}

impl fmt::Display for Written {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Written => "written",
            Self::Skipped => "skipped (exists)",
        })
    }
}

fn write_if_missing(dest: &Path, content: &str, force: bool) -> Result<Written> {
    if dest.exists() && !force {
        return Ok(Written::Skipped);
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|err| Error::io(format!("failed to create {}", parent.display()), err))?;
    }
    fs::write(dest, content.as_bytes()).map_err(|err| Error::io(format!("failed to write {}", dest.display()), err))?;
    Ok(Written::Written)
}

/// Installs embedded Claude skills and agents into `dir` under `.claude`.
pub fn cmd_init(dir: &Path, force: bool) -> CommandResult {
    install(dir, force).map_err(Into::into)
}

fn install(dir: &Path, force: bool) -> Result<ExitStatus> {
    let root = resolve_path(dir);
    let mut installs: Vec<(PathBuf, &str)> = Vec::new();
    for &(rel, raw) in AI_FILES {
        if let Some(rest) = rel.strip_prefix("skills/")
            && let Some(skill_name) = rest.strip_suffix("/SKILL.md")
            && !skill_name.contains('/')
        {
            installs.push((PathBuf::from(".claude").join("skills").join(skill_name).join("SKILL.md"), raw));
        }
    }
    for &(rel, raw) in AI_FILES {
        if let Some(rest) = rel.strip_prefix("agents/")
            && let Some(agent_name) = rest.strip_suffix(".md")
            && !agent_name.contains('/')
        {
            installs.push((PathBuf::from(".claude").join("agents").join(format!("{agent_name}.md")), raw));
        }
    }

    for (rel, raw) in installs {
        let content = expand_includes(raw, &lookup_ai_file)?;
        let status = write_if_missing(&root.join(&rel), &content, force)?;
        println!("{}: {status}", rel.display());
    }

    let old_skill_dir = PathBuf::from(".claude").join("skills").join(OLD_SKILL);
    if root.join(&old_skill_dir).is_dir() {
        println!("note: {} holds the skill of Tersely 0.0.3 or earlier: delete it", old_skill_dir.display());
    }
    let old_agent_file = PathBuf::from(".claude").join("agents").join(format!("{OLD_AGENT}.md"));
    if root.join(&old_agent_file).is_file() {
        println!("note: {} is the reviewer of Tersely 0.0.3 or earlier: delete it", old_agent_file.display());
    }
    Ok(ExitStatus::Clean)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_includes_resolves_all_skills_and_agents() -> std::result::Result<(), Box<dyn std::error::Error>> {
        for &(rel, raw) in AI_FILES {
            if rel.starts_with("skills/") || rel.starts_with("agents/") {
                let expanded = expand_includes(raw, &lookup_ai_file)?;
                assert!(!expanded.contains("{{"), "{rel} left an unexpanded include");
            }
        }
        let err = expand_includes("{{include:no_such_template}}\n", &lookup_ai_file)
            .err()
            .ok_or("expected missing template error")?;
        assert!(matches!(&err, Error::Template(msg) if msg.contains("no_such_template")), "{err}");
        Ok(())
    }

    #[test]
    fn cmd_init_installs_files_and_warns_about_old_layout() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let old_skill = tmp.path().join(".claude/skills/tersely");
        let old_agent = tmp.path().join(".claude/agents/comment-reviewer.md");
        fs::create_dir_all(&old_skill)?;
        fs::create_dir_all(old_agent.parent().ok_or("missing parent directory")?)?;
        fs::write(&old_agent, "old\n")?;

        assert!(matches!(cmd_init(tmp.path(), false), Ok(ExitStatus::Clean)));
        assert!(tmp.path().join(".claude/skills/tersely-review/SKILL.md").is_file());
        assert!(tmp.path().join(".claude/skills/tersely-audit/SKILL.md").is_file());
        assert!(tmp.path().join(".claude/agents/comment-editor.md").is_file());
        Ok(())
    }

    #[test]
    fn init_creates_skills_and_agents() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        assert!(matches!(cmd_init(tmp.path(), false), Ok(ExitStatus::Clean)));
        for skill in ["tersely-review", "tersely-audit"] {
            assert!(tmp.path().join(format!(".claude/skills/{skill}/SKILL.md")).is_file(), "{skill}");
        }
        assert!(tmp.path().join(".claude/agents/comment-editor.md").is_file());
        let mut names = Vec::new();
        for entry in fs::read_dir(tmp.path())? {
            names.push(entry?.file_name().to_string_lossy().into_owned());
        }
        names.sort();
        assert_eq!(names, [".claude"]);
        Ok(())
    }

    #[test]
    fn a_skill_takes_the_shared_text_of_each_include() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let mut skills = 0;
        for &(rel, raw) in AI_FILES {
            if rel.starts_with("skills/") && rel.ends_with("/SKILL.md") {
                skills += 1;
                let text = expand_includes(raw, &lookup_ai_file)?;
                assert!(!text.contains("{{"), "{rel}");
                assert!(text.contains("A rewrite keeps the meaning of the old text."), "{rel}");
                assert!(text.contains("ORCA_CLI_COMMAND"), "{rel}");
            }
        }
        assert_eq!(skills, 4);
        Ok(())
    }

    #[test]
    fn an_include_with_a_folder_reads_that_folder_next_to_shared() -> std::result::Result<(), Box<dyn std::error::Error>>
    {
        let files = [("documents/judge.md", "judge\n{{include:inner}}\n"), ("shared/inner.md", "inner")];
        let lookup = |key: &str| files.iter().find(|&&(path, _)| path == key).map(|&(_, content)| content);
        assert_eq!(expand_includes("{{include:documents/judge}}\n", &lookup)?, "judge\ninner");
        Ok(())
    }

    #[test]
    fn a_template_that_includes_itself_fails_and_a_nest_of_nine_levels_expands()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let looping = |key: &str| (key == "shared/loop.md").then_some("{{include:loop}}\n");
        let err = expand_includes("{{include:loop}}\n", &looping).err().ok_or("expected a nesting error")?;
        assert!(matches!(&err, Error::Template(msg) if msg.contains("nest more than 10")), "{err}");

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
        assert_eq!(expand_includes("{{include:l1}}\n", &chain)?, "end");
        Ok(())
    }
}
