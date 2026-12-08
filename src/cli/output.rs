// SPDX-License-Identifier: MIT
//! This module formats output as `text`, `grouped`, `json`, `github` or `sarif`, and renders statistics.

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap};
use std::io;

use clap::ValueEnum;
use serde::Serialize;

use crate::diagnostic::{Finding, PathFinding, Severity};
use crate::rules::rule_description;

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
fn github_escape(text: &str, property_value: bool) -> String {
    let escaped = text.replace('%', "%25").replace('\r', "%0D").replace('\n', "%0A");
    // A `:` or `,` ends a property early, as in the path `a:b,c.py`, and a message shows them as they are.
    if property_value { escaped.replace(':', "%3A").replace(',', "%2C") } else { escaped }
}

/// Formats one finding as a GitHub Actions workflow command.
fn format_github(path: &str, finding: &Finding) -> String {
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
fn write_sarif<W: io::Write>(writer: &mut W, found: &[&PathFinding], version: &str) -> io::Result<()> {
    let rules: BTreeSet<&str> = found.iter().map(|f| f.finding.rule).collect();
    let sarif_rules = rules
        .into_iter()
        .map(|rule| SarifRule { id: rule, short_description: SarifText { text: rule_description(rule) } })
        .collect();
    let results = found
        .iter()
        .map(|PathFinding { path, finding: f }| SarifResult {
            rule_id: f.rule,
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

/// This struct holds how often a rule reports one message at one severity in a file.
/// It holds the footnote that holds the message too.
struct Repeat {
    count: usize,
    footnote: Option<usize>,
}

fn repeat_key(f: &Finding) -> (&str, Severity, &str) {
    (f.rule, f.severity, &f.message)
}

/// Groups findings under their file paths and moves repeated messages to per-file footnotes.
///
/// The findings of one file are adjacent: the caller sorts them by path.
fn write_grouped<W: io::Write>(writer: &mut W, found: &[&PathFinding]) -> io::Result<()> {
    for (block_idx, block) in found.chunk_by(|a, b| a.path == b.path).enumerate() {
        if block_idx > 0 {
            writer.write_all(b"\n")?;
        }
        let path = &*block[0].path;
        let findings: Vec<&Finding> = block.iter().map(|f| &f.finding).collect();
        let mut repeats: HashMap<(&str, Severity, &str), Repeat> = HashMap::new();
        for &f in &findings {
            repeats.entry(repeat_key(f)).or_insert(Repeat { count: 0, footnote: None }).count += 1;
        }
        let mut notes: Vec<&Finding> = Vec::new();
        let footnotes: Vec<Option<usize>> = findings
            .iter()
            .map(|&f| {
                let repeat = repeats.get_mut(&repeat_key(f))?;
                if repeat.count > 1 && repeat.footnote.is_none() {
                    notes.push(f);
                    repeat.footnote = Some(notes.len());
                }
                repeat.footnote
            })
            .collect();

        let places: Vec<String> = findings.iter().map(|f| format!("{}:{}", f.line, f.column)).collect();
        let w0 = places.iter().map(String::len).max().unwrap_or(0);
        let w1 = findings.iter().map(|f| f.severity.as_str().len()).max().unwrap_or(0);
        let w2 = findings.iter().map(|f| f.rule.len()).max().unwrap_or(0);

        writeln!(writer, "{path}")?;
        for ((place, f), footnote) in places.iter().zip(&findings).zip(&footnotes) {
            let text = footnote.map_or_else(|| f.message.to_string(), |id| format!("[{id}]"));
            writeln!(writer, "  {place:<w0$}  {:<w1$}  {:<w2$}  {text}", f.severity.as_str(), f.rule)?;
        }
        if !notes.is_empty() {
            writer.write_all(b"\n")?;
            for (idx, f) in notes.iter().enumerate() {
                writeln!(writer, "  [{}] {}: {}", idx + 1, f.rule, f.message)?;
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

fn write_statistics<W: io::Write>(writer: &mut W, found: &[&PathFinding], form: OutputFormat) -> io::Result<()> {
    let mut counts: HashMap<(&str, Severity), usize> = HashMap::new();
    for PathFinding { finding: f, .. } in found {
        *counts.entry((f.rule, f.severity)).or_insert(0) += 1;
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
    found: &[&PathFinding],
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
                .map(|PathFinding { path, finding: f }| JsonFinding {
                    path,
                    line: f.line,
                    column: f.column,
                    severity: f.severity.as_str(),
                    rule: f.rule,
                    message: &f.message,
                })
                .collect();
            write_pretty_json(writer, &items)
        }
        OutputFormat::Sarif => write_sarif(writer, found, env!("CARGO_PKG_VERSION")),
        OutputFormat::Grouped => write_grouped(writer, found),
        OutputFormat::Github => {
            for PathFinding { path, finding } in found {
                writeln!(writer, "{}", format_github(path, finding))?;
            }
            Ok(())
        }
        OutputFormat::Text => {
            for PathFinding { path, finding } in found {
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
pub(crate) fn render_statistics(found: &[PathFinding], form: OutputFormat) -> String {
    let refs: Vec<&PathFinding> = found.iter().collect();
    let mut buf = Vec::new();
    let _ = write_rendered(&mut buf, &refs, form, true);
    String::from_utf8(buf).unwrap_or_default()
}

#[cfg(test)]
pub(crate) fn render(found: &[PathFinding], form: OutputFormat) -> String {
    let refs: Vec<&PathFinding> = found.iter().collect();
    let mut buf = Vec::new();
    let _ = write_rendered(&mut buf, &refs, form, false);
    String::from_utf8(buf).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::test_finding;

    #[test]
    fn json_output_handles_empty_and_non_ascii_without_escaping() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(render(&[], OutputFormat::Json), "[]\n");
        let found = vec![PathFinding::new("a.md".into(), Finding::new(1, "Ascii", "café", Severity::Error, 3))];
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
        let stop = test_finding(2, "Sentence", "no stop", 1);
        let mut third = stop.clone();
        third.line = 14;
        third.column = 9;
        let found = vec![
            PathFinding::new("a.py".into(), stop.clone()),
            PathFinding::new("a.py".into(), test_finding(2, "Modals", "would", 6)),
            PathFinding::new("a.py".into(), third),
            PathFinding::new("b.py".into(), stop),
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
            PathFinding::new("a.py".into(), Finding::new(1, "CodeName", "x", Severity::Suggestion, 1)),
            PathFinding::new("a.py".into(), Finding::new(2, "CodeName", "y", Severity::Suggestion, 1)),
            PathFinding::new("a.py".into(), Finding::new(3, "CodeName", "x", Severity::Warning, 1)),
        ];
        assert!(!render(&found, OutputFormat::Grouped).contains("[1]"));
    }

    #[test]
    fn github_and_sarif_and_statistics_match_contract() -> Result<(), Box<dyn std::error::Error>> {
        let found = vec![
            PathFinding::new("a:b,c.py".into(), test_finding(1, "Semicolon", "line1\n100%", 4)),
            PathFinding::new("a:b,c.py".into(), test_finding(2, "Semicolon", "line1\n100%", 4)),
            PathFinding::new("b.md".into(), Finding::new(3, "Fragment", "short", Severity::Suggestion, 2)),
        ];
        let gh = render(&found[2..3], OutputFormat::Github);
        assert_eq!(gh, "::notice file=b.md,line=3,col=2,title=tersely Fragment::short\n");
        let gh_escaped = format_github("a:b,c.py", &found[0].finding);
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
