// SPDX-License-Identifier: MIT
//! Output formatters (`text`, `grouped`, `json`, `github`, `sarif`) and statistics rendering.

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap};
use std::io;

use clap::ValueEnum;
use serde::Serialize;

use crate::diagnostic::{Finding, Severity};
use crate::rules::rule_description;

/// Output format of `check` and `check-msg`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    Text,
    Grouped,
    Json,
    Github,
    Sarif,
}

fn write_pretty_json<W: io::Write, T: Serialize>(writer: &mut W, value: &T) -> io::Result<()> {
    serde_json::to_writer_pretty(&mut *writer, value).map_err(io::Error::other)?;
    writer.write_all(b"\n")
}

fn github_level(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Suggestion => "notice",
    }
}

fn sarif_level(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Suggestion => "note",
    }
}

/// Escapes text for a GitHub Actions workflow command.
pub(crate) fn github_escape(text: &str, property_value: bool) -> String {
    let escaped = text.replace('%', "%25").replace('\r', "%0D").replace('\n', "%0A");
    if property_value { escaped.replace(':', "%3A").replace(',', "%2C") } else { escaped }
}

/// Formats one finding as a GitHub Actions workflow command.
pub(crate) fn format_github(path: &str, finding: &Finding) -> String {
    let title = github_escape(&format!("tersely {}", finding.rule), true);
    let properties =
        format!("file={},line={},col={},title={title}", github_escape(path, true), finding.line, finding.column);
    format!("::{} {properties}::{}", github_level(finding.severity), github_escape(&finding.message, false))
}

#[derive(Serialize)]
struct SarifText<'a> {
    text: &'a str,
}

#[derive(Serialize)]
struct SarifRule<'a> {
    id: &'a str,
    #[serde(rename = "shortDescription")]
    short_description: SarifText<'a>,
}

#[derive(Serialize)]
struct SarifDriver<'a> {
    name: &'static str,
    version: &'a str,
    #[serde(rename = "informationUri")]
    information_uri: &'static str,
    rules: Vec<SarifRule<'a>>,
}

#[derive(Serialize)]
struct SarifTool<'a> {
    driver: SarifDriver<'a>,
}

#[derive(Serialize)]
struct SarifArtifactLocation<'a> {
    uri: &'a str,
}

#[derive(Serialize)]
struct SarifRegion {
    #[serde(rename = "startLine")]
    start_line: usize,
    #[serde(rename = "startColumn")]
    start_column: usize,
}

#[derive(Serialize)]
struct SarifPhysicalLocation<'a> {
    #[serde(rename = "artifactLocation")]
    artifact_location: SarifArtifactLocation<'a>,
    region: SarifRegion,
}

#[derive(Serialize)]
struct SarifLocation<'a> {
    #[serde(rename = "physicalLocation")]
    physical_location: SarifPhysicalLocation<'a>,
}

#[derive(Serialize)]
struct SarifResult<'a> {
    #[serde(rename = "ruleId")]
    rule_id: &'a str,
    level: &'static str,
    message: SarifText<'a>,
    locations: Vec<SarifLocation<'a>>,
}

#[derive(Serialize)]
struct SarifRun<'a> {
    tool: SarifTool<'a>,
    results: Vec<SarifResult<'a>>,
}

#[derive(Serialize)]
struct SarifLog<'a> {
    #[serde(rename = "$schema")]
    schema: &'static str,
    version: &'static str,
    runs: Vec<SarifRun<'a>>,
}

/// Writes findings as a SARIF 2.1.0 JSON log.
fn write_sarif<W: io::Write>(writer: &mut W, found: &[&(String, Finding)], version: &str) -> io::Result<()> {
    let rules: BTreeSet<&str> = found.iter().map(|(_, f)| f.rule.as_str()).collect();
    let sarif_rules = rules
        .into_iter()
        .map(|rule| SarifRule { id: rule, short_description: SarifText { text: rule_description(rule) } })
        .collect();
    let results = found
        .iter()
        .map(|(path, f)| SarifResult {
            rule_id: &f.rule,
            level: sarif_level(f.severity),
            message: SarifText { text: &f.message },
            locations: vec![SarifLocation {
                physical_location: SarifPhysicalLocation {
                    artifact_location: SarifArtifactLocation { uri: path },
                    region: SarifRegion { start_line: f.line, start_column: f.column },
                },
            }],
        })
        .collect();
    let log = SarifLog {
        schema: "https://json.schemastore.org/sarif-2.1.0.json",
        version: "2.1.0",
        runs: vec![SarifRun {
            tool: SarifTool {
                driver: SarifDriver {
                    name: "tersely",
                    version,
                    information_uri: "https://github.com/Lynth-KR/tersely",
                    rules: sarif_rules,
                },
            },
            results,
        }],
    };
    write_pretty_json(writer, &log)
}

/// Groups findings under their file paths and moves repeated messages to per-file footnotes.
fn write_grouped<W: io::Write>(writer: &mut W, found: &[&(String, Finding)]) -> io::Result<()> {
    let mut file_indices: HashMap<&str, usize> = HashMap::new();
    let mut files: Vec<(&str, Vec<&Finding>)> = Vec::new();
    for &(path, finding) in found {
        if let Some(&idx) = file_indices.get(path.as_str()) {
            files[idx].1.push(finding);
        } else {
            file_indices.insert(path.as_str(), files.len());
            files.push((path.as_str(), vec![finding]));
        }
    }

    for (block_idx, (path, findings)) in files.into_iter().enumerate() {
        if block_idx > 0 {
            writer.write_all(b"\n")?;
        }
        let mut counts: HashMap<(&str, Severity, &str), usize> = HashMap::new();
        for f in &findings {
            *counts.entry((&f.rule, f.severity, &f.message)).or_insert(0) += 1;
        }
        let mut note_ids: HashMap<(&str, Severity, &str), usize> = HashMap::new();
        let mut notes: Vec<(&str, &str, usize)> = Vec::new();
        for f in &findings {
            let key = (f.rule.as_str(), f.severity, f.message.as_str());
            if counts[&key] > 1 && !note_ids.contains_key(&key) {
                let id = notes.len() + 1;
                note_ids.insert(key, id);
                notes.push((&f.rule, &f.message, id));
            }
        }

        let places: Vec<String> = findings.iter().map(|f| format!("{}:{}", f.line, f.column)).collect();
        let w0 = places.iter().map(String::len).max().unwrap_or(0);
        let w1 = findings.iter().map(|f| f.severity.as_str().len()).max().unwrap_or(0);
        let w2 = findings.iter().map(|f| f.rule.len()).max().unwrap_or(0);

        writeln!(writer, "{path}")?;
        for (place, f) in places.iter().zip(findings.iter()) {
            let key = (f.rule.as_str(), f.severity, f.message.as_str());
            let note_text;
            let text = if let Some(&id) = note_ids.get(&key) {
                note_text = format!("[{id}]");
                note_text.as_str()
            } else {
                f.message.as_str()
            };
            writeln!(writer, "  {place:<w0$}  {:<w1$}  {:<w2$}  {text}", f.severity.as_str(), f.rule)?;
        }
        if !notes.is_empty() {
            writer.write_all(b"\n")?;
            for (rule, message, id) in notes {
                writeln!(writer, "  [{id}] {rule}: {message}")?;
            }
        }
    }
    Ok(())
}

#[derive(Serialize)]
struct StatItem<'a> {
    rule: &'a str,
    severity: &'static str,
    count: usize,
}

fn write_statistics<W: io::Write>(writer: &mut W, found: &[&(String, Finding)], form: OutputFormat) -> io::Result<()> {
    let mut counts: HashMap<(&str, Severity), usize> = HashMap::new();
    for &(_, f) in found {
        *counts.entry((&f.rule, f.severity)).or_insert(0) += 1;
    }
    let mut rows: Vec<((&str, Severity), usize)> = counts.into_iter().collect();
    rows.sort_by_key(|&((rule, sev), count)| (Reverse(count), rule, sev));
    if form == OutputFormat::Json {
        let items: Vec<StatItem<'_>> =
            rows.into_iter().map(|((rule, sev), count)| StatItem { rule, severity: sev.as_str(), count }).collect();
        return write_pretty_json(writer, &items);
    }
    for ((rule, sev), count) in rows {
        writeln!(writer, "{count:>6}  {:<10}  {rule}", sev.as_str())?;
    }
    Ok(())
}

#[derive(Serialize)]
struct JsonFinding<'a> {
    path: &'a str,
    line: usize,
    column: usize,
    severity: &'static str,
    rule: &'a str,
    message: &'a str,
}

/// Streams rendered findings or statistics directly to `writer` without buffering the whole output.
pub(crate) fn write_rendered<W: io::Write>(
    writer: &mut W,
    found: &[&(String, Finding)],
    form: OutputFormat,
    statistics: bool,
) -> io::Result<()> {
    if statistics {
        return write_statistics(writer, found, form);
    }
    match form {
        OutputFormat::Json => {
            let items: Vec<JsonFinding<'_>> = found
                .iter()
                .map(|&(path, f)| JsonFinding {
                    path,
                    line: f.line,
                    column: f.column,
                    severity: f.severity.as_str(),
                    rule: &f.rule,
                    message: &f.message,
                })
                .collect();
            write_pretty_json(writer, &items)
        }
        OutputFormat::Sarif => write_sarif(writer, found, env!("CARGO_PKG_VERSION")),
        OutputFormat::Grouped => write_grouped(writer, found),
        OutputFormat::Github => {
            for &(path, finding) in found {
                writeln!(writer, "{}", format_github(path, finding))?;
            }
            Ok(())
        }
        OutputFormat::Text => {
            for &(path, finding) in found {
                writeln!(
                    writer,
                    "{path}:{}:{}: {}: [{}] {}",
                    finding.line,
                    finding.column,
                    finding.severity.as_str(),
                    finding.rule,
                    finding.message
                )?;
            }
            Ok(())
        }
    }
}

#[cfg(test)]
pub(crate) fn render_statistics(found: &[(String, Finding)], form: OutputFormat) -> String {
    let refs: Vec<&(String, Finding)> = found.iter().collect();
    let mut buf = Vec::new();
    let _ = write_rendered(&mut buf, &refs, form, true);
    String::from_utf8(buf).unwrap_or_default()
}

#[cfg(test)]
pub(crate) fn render(found: &[(String, Finding)], form: OutputFormat) -> String {
    let refs: Vec<&(String, Finding)> = found.iter().collect();
    let mut buf = Vec::new();
    let _ = write_rendered(&mut buf, &refs, form, false);
    String::from_utf8(buf).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::make_finding;

    #[test]
    fn json_output_handles_empty_and_non_ascii_without_escaping() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(render(&[], OutputFormat::Json), "[]\n");
        let found = vec![("a.md".to_string(), make_finding(1, "Ascii", "café", Some(Severity::Error), 3))];
        let rendered = render(&found, OutputFormat::Json);
        assert!(rendered.ends_with('\n'));
        assert!(rendered.contains("café"));
        assert!(!rendered.contains("\\u00e9"));
        let parsed: serde_json::Value = serde_json::from_str(&rendered)?;
        assert_eq!(parsed[0]["path"], "a.md");
        assert_eq!(parsed[0]["line"], 1);
        assert_eq!(parsed[0]["column"], 3);
        assert_eq!(parsed[0]["severity"], "error");
        assert_eq!(parsed[0]["rule"], "Ascii");
        Ok(())
    }

    #[test]
    fn grouped_output_deduplicates_identical_file_messages_into_notes() {
        let stop = make_finding(2, "Sentence", "no stop", None, 1);
        let mut third = stop.clone();
        third.line = 14;
        third.column = 9;
        let found = vec![
            ("a.py".to_string(), stop.clone()),
            ("a.py".to_string(), make_finding(2, "Modals", "would", None, 6)),
            ("a.py".to_string(), third),
            ("b.py".to_string(), stop),
        ];
        assert_eq!(
            render(&found, OutputFormat::Grouped),
            "a.py\n  2:1   error  Sentence  [1]\n  2:6   error  Modals    would\n  14:9  error  Sentence  [1]\n\n  [1] Sentence: no stop\n\nb.py\n  2:1  error  Sentence  no stop\n"
        );
        assert_eq!(render(&[], OutputFormat::Grouped), "");
    }

    #[test]
    fn grouped_notes_keep_rule_severity_and_message_distinct() {
        let found = vec![
            ("a.py".to_string(), make_finding(1, "CodeName", "x", Some(Severity::Suggestion), 1)),
            ("a.py".to_string(), make_finding(2, "CodeName", "y", Some(Severity::Suggestion), 1)),
            ("a.py".to_string(), make_finding(3, "CodeName", "x", Some(Severity::Warning), 1)),
        ];
        assert!(!render(&found, OutputFormat::Grouped).contains("[1]"));
    }

    #[test]
    fn github_and_sarif_and_statistics_match_contract() -> Result<(), Box<dyn std::error::Error>> {
        let found = vec![
            ("a:b,c.py".to_string(), make_finding(1, "Semicolon", "line1\n100%", None, 4)),
            ("a:b,c.py".to_string(), make_finding(2, "Semicolon", "line1\n100%", None, 4)),
            ("b.md".to_string(), make_finding(3, "Fragment", "short", Some(Severity::Suggestion), 2)),
        ];
        let gh = render(&found[2..3], OutputFormat::Github);
        assert_eq!(gh, "::notice file=b.md,line=3,col=2,title=tersely Fragment::short\n");
        let gh_escaped = format_github("a:b,c.py", &found[0].1);
        assert_eq!(gh_escaped, "::error file=a%3Ab%2Cc.py,line=1,col=4,title=tersely Semicolon::line1%0A100%25");

        let stats = render_statistics(&found, OutputFormat::Text);
        assert_eq!(stats, "     2  error       Semicolon\n     1  suggestion  Fragment\n");
        let stats_json: serde_json::Value = serde_json::from_str(&render_statistics(&found, OutputFormat::Json))?;
        assert_eq!(stats_json[0]["rule"], "Semicolon");
        assert_eq!(stats_json[0]["count"], 2);

        let sarif: serde_json::Value = serde_json::from_str(&render(&found[0..1], OutputFormat::Sarif))?;
        assert_eq!(sarif["version"], "2.1.0");
        assert_eq!(sarif["runs"][0]["tool"]["driver"]["name"], "tersely");
        assert_eq!(sarif["runs"][0]["tool"]["driver"]["rules"][0]["id"], "Semicolon");
        assert_eq!(sarif["runs"][0]["results"][0]["level"], "error");
        Ok(())
    }
}
