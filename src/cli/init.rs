// SPDX-License-Identifier: MIT
//! Implements the `tersely init` subcommand installing Claude skills and agents.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;

use crate::assets::AI_FILES;
use crate::error::{Error, Result};
use crate::paths::resolve_path;

const OLD_SKILL: &str = "tersely";
const OLD_AGENT: &str = "comment-reviewer";

fn include_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| crate::compile_regex(r"(?m)^\{\{include:((?:[\w-]+/)?[\w-]+)\}\}\n"))
}

fn lookup_ai_file(key: &str) -> Option<&'static str> {
    AI_FILES.iter().find(|&&(path, _)| path == key).map(|&(_, content)| content)
}

/// Replaces each `{{include:NAME}}` line in `template` using embedded `AI_FILES` up to 10 rounds.
pub(crate) fn expand_includes(template: &str) -> Result<String> {
    expand_includes_from(template, lookup_ai_file)
}

/// Replaces each include line of `template` with the text that `lookup` returns for its `shared/` or folder key.
fn expand_includes_from<'a>(template: &str, lookup: impl Fn(&str) -> Option<&'a str>) -> Result<String> {
    let re = include_re();
    let mut current = template.to_string();
    for _ in 0..10 {
        let mut missing: Option<String> = None;
        let expanded = re
            .replace_all(&current, |caps: &regex::Captures<'_>| {
                let name = &caps[1];
                let key = if name.contains('/') { format!("{name}.md") } else { format!("shared/{name}.md") };
                if let Some(content) = lookup(&key) {
                    content.to_string()
                } else {
                    if missing.is_none() {
                        missing = Some(key);
                    }
                    caps[0].to_string()
                }
            })
            .into_owned();
        if let Some(key) = missing {
            return Err(Error::template(format!("missing included template: {key}")));
        }
        if expanded == current {
            return Ok(expanded);
        }
        current = expanded;
    }
    Err(Error::template("the includes of a template nest more than 10 times"))
}

fn write_if_missing(dest: &Path, content: &str, force: bool) -> Result<&'static str> {
    if dest.exists() && !force {
        return Ok("skipped (exists)");
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|err| Error::io(format!("failed to create {}", parent.display()), err))?;
    }
    fs::write(dest, content.as_bytes()).map_err(|err| Error::io(format!("failed to write {}", dest.display()), err))?;
    Ok("written")
}

/// Installs embedded Claude skills and agents into `dir` under `.claude`.
#[must_use]
pub fn cmd_init(dir: &Path, force: bool) -> i32 {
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
        let content = match expand_includes(raw) {
            Ok(text) => text,
            Err(err) => {
                eprintln!("error: {err}");
                return 2;
            }
        };
        match write_if_missing(&root.join(&rel), &content, force) {
            Ok(status) => println!("{}: {status}", rel.display()),
            Err(err) => {
                eprintln!("error: {err}");
                return 2;
            }
        }
    }

    let old_skill_dir = PathBuf::from(".claude").join("skills").join(OLD_SKILL);
    if root.join(&old_skill_dir).is_dir() {
        println!("note: {} holds the skill of Tersely 0.0.3 or earlier: delete it", old_skill_dir.display());
    }
    let old_agent_file = PathBuf::from(".claude").join("agents").join(format!("{OLD_AGENT}.md"));
    if root.join(&old_agent_file).is_file() {
        println!("note: {} is the reviewer of Tersely 0.0.3 or earlier: delete it", old_agent_file.display());
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_includes_resolves_all_skills_and_agents() -> std::result::Result<(), Box<dyn std::error::Error>> {
        for &(rel, raw) in AI_FILES {
            if rel.starts_with("skills/") || rel.starts_with("agents/") {
                let expanded = expand_includes(raw)?;
                assert!(!expanded.contains("{{"), "{rel} left an unexpanded include");
            }
        }
        let err = expand_includes("{{include:no_such_template}}\n").err().ok_or("expected missing template error")?;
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

        assert_eq!(cmd_init(tmp.path(), false), 0);
        assert!(tmp.path().join(".claude/skills/tersely-review/SKILL.md").is_file());
        assert!(tmp.path().join(".claude/skills/tersely-audit/SKILL.md").is_file());
        assert!(tmp.path().join(".claude/agents/comment-editor.md").is_file());
        Ok(())
    }

    #[test]
    fn init_creates_skills_and_agents() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        assert_eq!(cmd_init(tmp.path(), false), 0);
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
                let text = expand_includes(raw)?;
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
        assert_eq!(expand_includes_from("{{include:documents/judge}}\n", lookup)?, "judge\ninner");
        Ok(())
    }
}
