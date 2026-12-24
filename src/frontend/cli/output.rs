// SPDX-License-Identifier: MIT
//! This module formats output as `text`, `grouped`, `json`, `github` or `sarif`, and renders statistics.

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap};
use std::io;

use clap::ValueEnum;
use serde::Serialize;

use crate::outcome::diagnostic::{Finding, PathFinding, Severity};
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

/// This enum chooses whether `write_rendered` prints individual findings or per-rule counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RenderMode {
    Findings,
    Statistics,
}

/// This enum chooses whether GitHub workflow command escaping encodes property delimiters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GithubEscapeContext {
    Message,
    PropertyValue,
}

/// Escapes text for a GitHub Actions workflow command.
fn github_escape(text: &str, context: GithubEscapeContext) -> String {
    let escaped = text.replace('%', "%25").replace('\r', "%0D").replace('\n', "%0A");
    // A `:` or `,` ends a property early, as in the path `a:b,c.py`.
    // A message shows these two characters as they are.
    match context {
        GithubEscapeContext::PropertyValue => escaped.replace(':', "%3A").replace(',', "%2C"),
        GithubEscapeContext::Message => escaped,
    }
}

/// Formats one finding as a GitHub Actions workflow command.
fn format_github(path: &str, finding: &Finding) -> String {
    let title = github_escape(&format!("tersely {}", finding.rule_id), GithubEscapeContext::PropertyValue);
    let properties = format!(
        "file={},line={},col={},title={title}",
        github_escape(path, GithubEscapeContext::PropertyValue),
        finding.line,
        finding.column
    );
    format!(
        "::{} {properties}::{}",
        github_level(finding.severity),
        github_escape(&finding.message, GithubEscapeContext::Message)
    )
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
fn write_sarif<W: io::Write>(writer: &mut W, findings: &[&PathFinding], version: &str) -> io::Result<()> {
    let rules: BTreeSet<&str> = findings.iter().map(|item| item.finding.rule_id).collect();
    let sarif_rules = rules
        .into_iter()
        .map(|rule| SarifRule { id: rule, short_description: SarifText { text: rule_description(rule) } })
        .collect();
    let results = findings
        .iter()
        .map(|PathFinding { path, finding }| SarifResult {
            rule_id: finding.rule_id,
            level: sarif_level(finding.severity),
            message: SarifText { text: &finding.message },
            locations: vec![SarifLocation {
                physical_location: SarifPhysicalLocation {
                    artifact_location: SarifArtifactLocation { uri: path },
                    region: SarifRegion { start_line: finding.line.get(), start_column: finding.column.get() },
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

/// This struct records how often a rule reports one message at one severity in a file.
/// It records the footnote that contains the message too.
struct Repeat {
    count: usize,
    footnote: Option<usize>,
}

fn repeat_key(finding: &Finding) -> (&str, Severity, &str) {
    (finding.rule_id, finding.severity, &finding.message)
}

/// Groups findings under their file paths and moves repeated messages to per-file footnotes.
///
/// The findings of one file are adjacent: the caller sorts them by path.
fn write_grouped<W: io::Write>(writer: &mut W, findings: &[&PathFinding]) -> io::Result<()> {
    for (block_index, block) in findings.chunk_by(|a, b| a.path == b.path).enumerate() {
        if block_index > 0 {
            writer.write_all(b"\n")?;
        }
        let path = &*block[0].path;
        let file_findings: Vec<&Finding> = block.iter().map(|item| &item.finding).collect();
        let mut repeats: HashMap<(&str, Severity, &str), Repeat> = HashMap::new();
        for &finding in &file_findings {
            repeats.entry(repeat_key(finding)).or_insert(Repeat { count: 0, footnote: None }).count += 1;
        }
        let mut notes: Vec<&Finding> = Vec::new();
        let footnotes: Vec<Option<usize>> = file_findings
            .iter()
            .map(|&finding| {
                let repeat = repeats.get_mut(&repeat_key(finding))?;
                if repeat.count > 1 && repeat.footnote.is_none() {
                    notes.push(finding);
                    repeat.footnote = Some(notes.len());
                }
                repeat.footnote
            })
            .collect();

        let places: Vec<String> =
            file_findings.iter().map(|finding| format!("{}:{}", finding.line, finding.column)).collect();
        let place_width = places.iter().map(String::len).max().unwrap_or(0);
        let severity_width = file_findings.iter().map(|finding| finding.severity.as_str().len()).max().unwrap_or(0);
        let rule_width = file_findings.iter().map(|finding| finding.rule_id.len()).max().unwrap_or(0);

        writeln!(writer, "{path}")?;
        for ((place, finding), footnote) in places.iter().zip(&file_findings).zip(&footnotes) {
            let text = footnote.map_or_else(|| finding.message.to_string(), |id| format!("[{id}]"));
            writeln!(
                writer,
                "  {place:<place_width$}  {:<severity_width$}  {:<rule_width$}  {text}",
                finding.severity.as_str(),
                finding.rule_id
            )?;
        }
        if !notes.is_empty() {
            writer.write_all(b"\n")?;
            for (index, finding) in notes.iter().enumerate() {
                writeln!(writer, "  [{}] {}: {}", index + 1, finding.rule_id, finding.message)?;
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

fn write_statistics<W: io::Write>(writer: &mut W, findings: &[&PathFinding], format: OutputFormat) -> io::Result<()> {
    let mut counts: HashMap<(&str, Severity), usize> = HashMap::new();
    for PathFinding { finding, .. } in findings {
        *counts.entry((finding.rule_id, finding.severity)).or_insert(0) += 1;
    }
    let mut rows: Vec<((&str, Severity), usize)> = counts.into_iter().collect();
    rows.sort_by_key(|&((rule, severity), count)| (Reverse(count), rule, severity));
    if format == OutputFormat::Json {
        let items: Vec<StatItem<'_>> = rows
            .into_iter()
            .map(|((rule, severity), count)| StatItem { rule, severity: severity.as_str(), count })
            .collect();
        return write_pretty_json(writer, &items);
    }
    for ((rule, severity), count) in rows {
        writeln!(writer, "{count:>6}  {:<10}  {rule}", severity.as_str())?;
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
    findings: &[&PathFinding],
    format: OutputFormat,
    mode: RenderMode,
) -> io::Result<()> {
    if mode == RenderMode::Statistics {
        return write_statistics(writer, findings, format);
    }
    match format {
        OutputFormat::Json => {
            let items: Vec<JsonFinding<'_>> = findings
                .iter()
                .map(|PathFinding { path, finding }| JsonFinding {
                    path,
                    line: finding.line.get(),
                    column: finding.column.get(),
                    severity: finding.severity.as_str(),
                    rule: finding.rule_id,
                    message: &finding.message,
                })
                .collect();
            write_pretty_json(writer, &items)
        }
        OutputFormat::Sarif => write_sarif(writer, findings, env!("CARGO_PKG_VERSION")),
        OutputFormat::Grouped => write_grouped(writer, findings),
        OutputFormat::Github => {
            for PathFinding { path, finding } in findings {
                writeln!(writer, "{}", format_github(path, finding))?;
            }
            Ok(())
        }
        OutputFormat::Text => {
            for PathFinding { path, finding } in findings {
                writeln!(
                    writer,
                    "{path}:{}:{}: {}: [{}] {}",
                    finding.line,
                    finding.column,
                    finding.severity.as_str(),
                    finding.rule_id,
                    finding.message
                )?;
            }
            Ok(())
        }
    }
}

#[cfg(test)]
#[expect(clippy::let_underscore_must_use, reason = "a write to a Vec cannot fail")]
pub(crate) fn render_statistics(findings: &[PathFinding], format: OutputFormat) -> String {
    let finding_refs: Vec<&PathFinding> = findings.iter().collect();
    let mut bytes = Vec::new();
    let _ = write_rendered(&mut bytes, &finding_refs, format, RenderMode::Statistics);
    String::from_utf8(bytes).unwrap_or_default()
}

#[cfg(test)]
#[expect(clippy::let_underscore_must_use, reason = "a write to a Vec cannot fail")]
pub(crate) fn render(findings: &[PathFinding], format: OutputFormat) -> String {
    let finding_refs: Vec<&PathFinding> = findings.iter().collect();
    let mut bytes = Vec::new();
    let _ = write_rendered(&mut bytes, &finding_refs, format, RenderMode::Findings);
    String::from_utf8(bytes).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::test_finding;
    use crate::text::position::{CharColumn, LineNumber};

    #[test]
    fn json_output_handles_empty_and_non_ascii_without_escaping() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(render(&[], OutputFormat::Json), "[]\n");
        let findings = vec![PathFinding::new(
            "a.md".into(),
            Finding::new(LineNumber::new(1), "ascii", "café", Severity::Error, CharColumn::new(3)),
        )];
        let rendered = render(&findings, OutputFormat::Json);
        assert!(rendered.ends_with('\n'));
        assert!(rendered.contains("café"));
        assert!(!rendered.contains("\\u00e9"));
        let json_value: serde_json::Value = serde_json::from_str(&rendered)?;
        assert_eq!(json_value[0]["path"], "a.md");
        assert_eq!(json_value[0]["line"], 1);
        assert_eq!(json_value[0]["column"], 3);
        assert_eq!(json_value[0]["severity"], "error");
        assert_eq!(json_value[0]["rule"], "ascii");
        Ok(())
    }

    #[test]
    fn grouped_output_deduplicates_identical_file_messages_into_notes() {
        let stop = test_finding(2, "sentence", "no stop", 1);
        let mut third = stop.clone();
        third.line = LineNumber::new(14);
        third.column = CharColumn::new(9);
        let findings = vec![
            PathFinding::new("a.py".into(), stop.clone()),
            PathFinding::new("a.py".into(), test_finding(2, "modals", "would", 6)),
            PathFinding::new("a.py".into(), third),
            PathFinding::new("b.py".into(), stop),
        ];
        assert_eq!(
            render(&findings, OutputFormat::Grouped),
            "a.py\n  2:1   error  sentence  [1]\n  2:6   error  modals    would\n  14:9  error  sentence  [1]\n\n  [1] sentence: no stop\n\nb.py\n  2:1  error  sentence  no stop\n"
        );
        assert_eq!(render(&[], OutputFormat::Grouped), "");
    }

    #[test]
    fn grouped_notes_distinguish_rule_severity_and_message() {
        let findings = vec![
            PathFinding::new(
                "a.py".into(),
                Finding::new(LineNumber::new(1), "code-name", "x", Severity::Suggestion, CharColumn::new(1)),
            ),
            PathFinding::new(
                "a.py".into(),
                Finding::new(LineNumber::new(2), "code-name", "y", Severity::Suggestion, CharColumn::new(1)),
            ),
            PathFinding::new(
                "a.py".into(),
                Finding::new(LineNumber::new(3), "code-name", "x", Severity::Warning, CharColumn::new(1)),
            ),
        ];
        assert!(!render(&findings, OutputFormat::Grouped).contains("[1]"));
    }

    #[test]
    fn github_and_sarif_and_statistics_match_contract() -> Result<(), Box<dyn std::error::Error>> {
        let findings = vec![
            PathFinding::new("a:b,c.py".into(), test_finding(1, "semicolon", "line1\n100%", 4)),
            PathFinding::new("a:b,c.py".into(), test_finding(2, "semicolon", "line1\n100%", 4)),
            PathFinding::new(
                "b.md".into(),
                Finding::new(LineNumber::new(3), "fragment", "short", Severity::Suggestion, CharColumn::new(2)),
            ),
        ];
        let github_line = render(&findings[2..3], OutputFormat::Github);
        assert_eq!(github_line, "::notice file=b.md,line=3,col=2,title=tersely fragment::short\n");
        let escaped_github_line = format_github("a:b,c.py", &findings[0].finding);
        assert_eq!(
            escaped_github_line,
            "::error file=a%3Ab%2Cc.py,line=1,col=4,title=tersely semicolon::line1%0A100%25"
        );

        let statistics_text = render_statistics(&findings, OutputFormat::Text);
        assert_eq!(statistics_text, "     2  error       semicolon\n     1  suggestion  fragment\n");
        let statistics_json: serde_json::Value =
            serde_json::from_str(&render_statistics(&findings, OutputFormat::Json))?;
        assert_eq!(statistics_json[0]["rule"], "semicolon");
        assert_eq!(statistics_json[0]["count"], 2);

        let sarif: serde_json::Value = serde_json::from_str(&render(&findings[0..1], OutputFormat::Sarif))?;
        assert_eq!(sarif["version"], "2.1.0");
        assert_eq!(sarif["runs"][0]["tool"]["driver"]["name"], "tersely");
        assert_eq!(sarif["runs"][0]["tool"]["driver"]["rules"][0]["id"], "semicolon");
        assert_eq!(sarif["runs"][0]["results"][0]["level"], "error");
        Ok(())
    }
}
