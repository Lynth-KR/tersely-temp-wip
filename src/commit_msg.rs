// SPDX-License-Identifier: MIT
//! Strips Git metadata from commit messages and checks remaining prose against commit rules.

use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use crate::config::Config;
use crate::diagnostic::{Finding, with_severity};
use crate::document::markdown_segment;
use crate::error::Result;
use crate::git::interpret_trailers;
use crate::rules::{CheckContext, Input, commit_msg_rules, run_rules, sorted_unique};
use crate::vale::{prepare_vale_styles, read_prose};

const SCISSORS_LINE: &str = "# ------------------------ >8 ------------------------";

const DEFAULT_TRAILER_KEYS: &[&str] =
    &["change-id", "fixes", "closes", "resolves", "refs", "see-also", "cc", "bug", "link", "issue", "ticket"];

static TYPE_PREFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A[A-Za-z][A-Za-z0-9_-]{1,15}(?:\([^)]+\))?!?:\s*"));

/// Reports whether `key` names a trailer that Git conventions or the lowercase keys of `extra` know.
fn is_known_trailer_key(key: &str, extra: &HashSet<String>) -> bool {
    let lowered = key.trim().to_lowercase();
    lowered.ends_with("-by") || DEFAULT_TRAILER_KEYS.contains(&lowered.as_str()) || extra.contains(&lowered)
}

fn strip_trailers(lines: Vec<String>, extra: &HashSet<String>) -> Vec<String> {
    let Some(last_empty) = lines.iter().rposition(String::is_empty) else {
        return lines;
    };
    let trailers = interpret_trailers(&lines);
    if trailers.is_empty() {
        return lines;
    }
    let start = last_empty + 1;
    let mut entries: Vec<&[String]> = Vec::new();
    let mut from = start;
    for (offset, line) in lines[start..].iter().enumerate() {
        let index = start + offset;
        if index > from && !(line.starts_with(' ') || line.starts_with('\t')) {
            entries.push(&lines[from..index]);
            from = index;
        }
    }
    if from < lines.len() {
        entries.push(&lines[from..]);
    }
    let mut rest = lines[..start].to_vec();
    for entry in entries {
        let unfolded = entry.iter().map(|part| part.trim()).collect::<Vec<_>>().join(" ");
        let key = entry[0].split_once(':').map_or(entry[0].as_str(), |(k, _)| k);
        let is_trailer = trailers.contains(&unfolded) && is_known_trailer_key(key, extra);
        if !is_trailer {
            rest.extend(entry.iter().cloned());
        }
    }
    while rest.last().is_some_and(|line| line.trim().is_empty()) {
        rest.pop();
    }
    rest
}

/// Extracts checkable commit message lines, subject index, and stripped prefix character length.
pub(crate) fn message_lines(raw: &str, extra_trailers: &HashSet<String>) -> (Vec<String>, usize, usize) {
    let mut lines: Vec<String> = Vec::new();
    for line in raw.lines() {
        if line.starts_with(SCISSORS_LINE) {
            break;
        }
        lines.push(if line.starts_with('#') { String::new() } else { line.to_string() });
    }
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    lines = strip_trailers(lines, extra_trailers);
    let subject = lines.iter().position(|line| !line.trim().is_empty()).unwrap_or(0);
    let prefix_chars = if !lines.is_empty()
        && let Some(matched) = TYPE_PREFIX_RE.find(&lines[subject])
    {
        let chars = matched.as_str().chars().count();
        lines[subject] = lines[subject][matched.end()..].to_string();
        chars
    } else {
        0
    };
    (lines, subject, prefix_chars)
}

/// Checks a raw commit message and returns `Ok(None)` when no checkable lines remain.
pub(crate) fn check_commit_message(
    file_key: &str,
    raw: &str,
    settings: &Config,
) -> Result<Option<Vec<(String, Finding)>>> {
    let extra_trailers: HashSet<String> = settings.trailers.iter().map(|key| key.trim().to_lowercase()).collect();
    let (lines, subject, prefix) = message_lines(raw, &extra_trailers);
    if !lines.iter().any(|line| !line.trim().is_empty()) {
        return Ok(None);
    }

    let styles = prepare_vale_styles()?;
    let mut segments = BTreeMap::new();
    segments.insert(file_key.to_string(), vec![markdown_segment(&lines)]);
    let sources = BTreeMap::from([(file_key.to_string(), lines.as_slice())]);
    let (views, alerts) = read_prose(&styles, &segments, &sources, &settings.terms)?;
    let view = views.get(file_key).cloned().unwrap_or_default();
    let empty_breaks = HashSet::new();
    let ctx = CheckContext {
        lines: &lines,
        view: &view,
        options: settings.rule_options(),
        input: Input::Markdown { hard_breaks: &empty_breaks },
    };
    let msg_rules = commit_msg_rules();
    let own = sorted_unique(run_rules(&ctx, &msg_rules));

    let file_alerts = alerts.into_values().next().unwrap_or_default();
    let mut found: Vec<(String, Finding)> = Vec::new();
    let filter = settings.rule_filter(file_key);
    for mut finding in file_alerts.into_iter().chain(own) {
        if !filter.enabled(&finding.rule) {
            continue;
        }
        if finding.line == subject + 1 {
            finding.column += prefix;
        }
        let adjusted = with_severity(finding, &settings.severity);
        found.push((file_key.to_string(), adjusted));
    }
    Ok(Some(found))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean_commit_message(raw: &str, extra_trailers: &HashSet<String>) -> String {
        let (lines, _, _) = message_lines(raw, extra_trailers);
        format!("{}\n", lines.join("\n").trim())
    }

    #[test]
    fn message_lines_strips_trailers_comments_scissors_and_prefix() {
        let raw = concat!(
            "\n",
            "feat(café): add widget\n",
            "# comment line\n",
            "\n",
            "Note: keep this line in body.\n",
            "\n",
            "Signed-off-by: Alice <a@example.com>\n",
            "Change-Id: I12345\n",
            "Jira: ABC-1\n",
            "# ------------------------ >8 ------------------------\n",
            "Diff output after scissors.\n",
        );
        let without_jira = clean_commit_message(raw, &HashSet::new());
        assert!(without_jira.contains("Jira: ABC-1"));
        assert!(!without_jira.contains("Signed-off-by"));
        assert!(!without_jira.contains("Change-Id"));
        assert!(!without_jira.contains("Diff output"));

        let with_jira = HashSet::from(["jira".to_string()]);
        let (lines, subject, prefix) = message_lines(raw, &with_jira);
        assert_eq!(subject, 1);
        assert_eq!(prefix, 12);
        assert_eq!(lines[1], "add widget");
        assert_eq!(clean_commit_message(raw, &with_jira), "add widget\n\n\nNote: keep this line in body.\n");
    }
}
