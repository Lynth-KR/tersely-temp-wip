// SPDX-License-Identifier: MIT
//! This module strips Git metadata from commit messages and checks the remaining prose against commit rules.

use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

use regex::Regex;

use crate::infra::git::trailer_lines;
use crate::outcome::diagnostic::{PathFinding, assign_severity};
use crate::outcome::error::Result;
use crate::prose::{Rules, findings};
use crate::rules::{CheckContext, Input, commit_msg_rules, run_rules};
use crate::settings::config::Config;
use crate::text::position::{CharCount, LineNumber};

const SCISSORS_LINE: &str = "# ------------------------ >8 ------------------------";

const DEFAULT_TRAILER_KEYS: &[&str] =
    &["change-id", "fixes", "closes", "resolves", "refs", "see-also", "cc", "bug", "link", "issue", "ticket"];

// The prefix follows the conventions of commit messages, such as `fix:` or `feat(cli)!:`, whose types are short words.
// The check does not distinguish such a type from another short word before a colon, such as `Note:`.
static TYPE_PREFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A[A-Za-z][A-Za-z0-9_-]{1,15}(?:\([^)]+\))?!?:\s*"));

/// Reports whether `key` names a trailer that Git conventions or the lowercase keys of `extra` know.
fn is_known_trailer_key(key: &str, extra: &HashSet<String>) -> bool {
    let lowered = key.trim().to_lowercase();
    lowered.ends_with("-by") || DEFAULT_TRAILER_KEYS.contains(&lowered.as_str()) || extra.contains(&lowered)
}

fn strip_trailers(mut lines: Vec<String>, extra: &HashSet<String>) -> Vec<String> {
    let Some(last_empty_index) = lines.iter().rposition(String::is_empty) else {
        return lines;
    };
    let trailers = trailer_lines(&lines);
    if trailers.is_empty() {
        return lines;
    }
    let paragraph_start = last_empty_index + 1;
    let mut trailer_entries: Vec<&[String]> = Vec::new();
    let mut entry_start = paragraph_start;
    for (offset, line) in lines[paragraph_start..].iter().enumerate() {
        let index = paragraph_start + offset;
        if index > entry_start && !(line.starts_with(' ') || line.starts_with('\t')) {
            trailer_entries.push(&lines[entry_start..index]);
            entry_start = index;
        }
    }
    if entry_start < lines.len() {
        trailer_entries.push(&lines[entry_start..]);
    }
    let mut is_removed = vec![false; lines.len()];
    let mut entry_index = paragraph_start;
    for entry in trailer_entries {
        let unfolded_entry = entry.iter().map(|part| part.trim()).collect::<Vec<_>>().join(" ");
        let key = entry[0].split_once(':').map_or(entry[0].as_str(), |(prefix, _)| prefix);
        // `git interpret-trailers` accepts each `key: value` line of the last paragraph, such as `Reason: ...`.
        // So only a known key marks a trailer.
        if trailers.contains(&unfolded_entry) && is_known_trailer_key(key, extra) {
            is_removed[entry_index..entry_index + entry.len()].fill(true);
        }
        entry_index += entry.len();
    }
    let mut index = 0;
    lines.retain(|_| {
        index += 1;
        !is_removed[index - 1]
    });
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    lines
}

/// This struct contains the lines of a commit message that Tersely checks.
struct PreparedMessage {
    lines: Vec<String>,
    subject_index: usize,
    /// This field is the count of the characters in the type prefix that `prepare_message` removed from the subject.
    prefix_chars: CharCount,
}

/// Extracts the checkable lines of a commit message, without the comments, the trailers and the type prefix.
fn prepare_message(raw: &str, extra_trailers: &HashSet<String>) -> PreparedMessage {
    let mut lines: Vec<String> = Vec::new();
    for line in raw.lines() {
        if line.starts_with(SCISSORS_LINE) {
            break;
        }
        // A comment line stays as an empty line, so the line of each finding is its line in the file.
        lines.push(if line.starts_with('#') { String::new() } else { line.to_string() });
    }
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    lines = strip_trailers(lines, extra_trailers);
    let subject_index = lines.iter().position(|line| !line.trim().is_empty()).unwrap_or(0);
    let prefix_chars = if !lines.is_empty()
        && let Some(prefix_match) = TYPE_PREFIX_RE.find(&lines[subject_index])
    {
        let char_count = CharCount::of(prefix_match.as_str());
        lines[subject_index] = lines[subject_index][prefix_match.end()..].to_string();
        char_count
    } else {
        CharCount::default()
    };
    PreparedMessage { lines, subject_index, prefix_chars }
}

/// Checks a raw commit message.
/// When no checkable lines remain, it returns `Ok(None)`.
pub(crate) fn check_commit_message(file_key: &str, raw: &str, config: &Config) -> Result<Option<Vec<PathFinding>>> {
    let extra_trailers: HashSet<String> = config.trailers.iter().map(|key| key.trim().to_lowercase()).collect();
    let PreparedMessage { lines, subject_index, prefix_chars } = prepare_message(raw, &extra_trailers);
    if !lines.iter().any(|line| !line.trim().is_empty()) {
        return Ok(None);
    }

    let parsed = crate::parse::parse_message(&lines.join("\n"));
    let prose_findings = findings(&parsed.prose, &lines, &Rules::new(&config.terms)?);
    let ctx = CheckContext {
        measured_lines: &lines,
        prose: &parsed.prose,
        options: config.rule_options(),
        input: Input::Document { reader_findings: &parsed.findings, skips: &parsed.skips },
    };
    let rules = commit_msg_rules();
    let mut commit_findings = run_rules(&ctx, &rules);
    commit_findings.sort_unstable();
    commit_findings.dedup();

    let mut all_findings: Vec<PathFinding> = Vec::new();
    let path: Arc<str> = Arc::from(file_key);
    let severities = config.severities(file_key);
    for mut finding in prose_findings.into_iter().chain(commit_findings) {
        if !config.runs(finding.rule_id) {
            continue;
        }
        if finding.line == LineNumber::of_index(subject_index) {
            finding.column += prefix_chars;
        }
        all_findings.push(PathFinding::new(Arc::clone(&path), assign_severity(finding, &severities)));
    }
    Ok(Some(all_findings))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean_commit_message(raw: &str, extra_trailers: &HashSet<String>) -> String {
        format!("{}\n", prepare_message(raw, extra_trailers).lines.join("\n").trim())
    }

    #[test]
    fn prepare_message_strips_trailers_comments_scissors_and_prefix() {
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
        let text_without_jira = clean_commit_message(raw, &HashSet::new());
        assert!(text_without_jira.contains("Jira: ABC-1"));
        assert!(!text_without_jira.contains("Signed-off-by"));
        assert!(!text_without_jira.contains("Change-Id"));
        assert!(!text_without_jira.contains("Diff output"));

        let jira_trailers = HashSet::from(["jira".to_string()]);
        let message = prepare_message(raw, &jira_trailers);
        assert_eq!(message.subject_index, 1);
        assert_eq!(message.prefix_chars, CharCount::new(12));
        assert_eq!(message.lines[1], "add widget");
        assert_eq!(clean_commit_message(raw, &jira_trailers), "add widget\n\n\nNote: keep this line in body.\n");
    }
}
