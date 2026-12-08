// SPDX-License-Identifier: MIT
//! Serializes Vale batch inputs and converts Vale JSON output into `ProseDoc` and `RawValeAlert` values.

use serde::{Deserialize, Deserializer, Serialize};

use crate::diagnostic::Severity;
use crate::document::{ProseBlock, ProseDoc, ProseList};
use crate::error::{Error, Result};

#[derive(Serialize)]
struct ValeInput<'a> {
    name: String,
    text: &'a str,
}

#[derive(Deserialize)]
struct RawValeBlock {
    scope: String,
    text: String,
    map: Vec<[usize; 3]>,
    sentences: Vec<[usize; 2]>,
}

#[derive(Deserialize)]
struct RawValeList {
    #[serde(deserialize_with = "block_index")]
    lead: Option<usize>,
    #[serde(deserialize_with = "block_indices")]
    items: Vec<usize>,
}

// Vale writes -1 for a list without a lead and for an item that does not open with a paragraph.
fn block_index<'de, D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Option<usize>, D::Error> {
    Ok(usize::try_from(isize::deserialize(deserializer)?).ok())
}

fn block_indices<'de, D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Vec<usize>, D::Error> {
    Ok(Vec::<isize>::deserialize(deserializer)?.into_iter().filter_map(|index| usize::try_from(index).ok()).collect())
}

/// JSON alert entry returned by `tersely-vale`.
#[derive(Debug, Deserialize)]
pub(super) struct RawValeAlert {
    #[serde(rename = "Check")]
    pub(super) check: String,
    #[serde(rename = "Severity")]
    pub(super) severity: Severity,
    #[serde(rename = "Line")]
    pub(super) line: usize,
    #[serde(rename = "Span")]
    pub(super) span: [usize; 2],
    #[serde(rename = "Match", default)]
    pub(super) matched: String,
    #[serde(rename = "Message")]
    pub(super) message: String,
}

#[derive(Deserialize)]
struct RawValeDoc {
    alerts: Vec<RawValeAlert>,
    blocks: Vec<RawValeBlock>,
    lists: Vec<RawValeList>,
    html: Vec<[usize; 2]>,
    #[serde(default)]
    inline_html: Vec<[usize; 2]>,
}

/// Parsed Vale document pairing neutral `ProseDoc` spans with Vale-specific alerts.
#[derive(Debug)]
pub(crate) struct ValeDoc {
    pub(crate) prose: ProseDoc,
    pub(super) alerts: Vec<RawValeAlert>,
}

impl From<RawValeDoc> for ValeDoc {
    fn from(raw: RawValeDoc) -> Self {
        let blocks = raw
            .blocks
            .into_iter()
            .map(|b| ProseBlock { scope: b.scope, text: b.text, map: b.map, sentences: b.sentences })
            .collect();
        let lists = raw.lists.into_iter().map(|l| ProseList { lead: l.lead, items: l.items }).collect();
        Self { prose: ProseDoc { blocks, lists, html: raw.html, inline_html: raw.inline_html }, alerts: raw.alerts }
    }
}

/// Encodes `texts` as the JSON batch payload accepted by `tersely-vale`.
pub(super) fn encode_inputs(texts: &[&str]) -> Result<Vec<u8>> {
    let inputs: Vec<ValeInput<'_>> =
        texts.iter().enumerate().map(|(index, &text)| ValeInput { name: format!("{index}.md"), text }).collect();
    serde_json::to_vec(&inputs).map_err(|err| Error::vale(format!("failed to encode Vale input: {err}")))
}

/// Parses `tersely-vale` JSON output and checks that every input document has a result.
pub(super) fn parse_vale_docs(out_bytes: &[u8], expected: usize) -> Result<Vec<ValeDoc>> {
    let raw: Vec<RawValeDoc> = serde_json::from_slice(out_bytes)
        .map_err(|err| Error::vale(format!("failed to parse tersely-vale JSON: {err}")))?;
    if raw.len() != expected {
        return Err(Error::vale(format!("tersely-vale read {} documents of {expected}", raw.len())));
    }
    Ok(raw.into_iter().map(ValeDoc::from).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(severity: &str) -> String {
        format!(
            r#"[{{"name":"0.md","alerts":[{{"Check":"Tersely.Modals","Severity":"{severity}","Line":1,"Span":[1,2],"Message":"m"}}],
            "blocks":[],"lists":[{{"ordered":false,"tight":true,"depth":0,"lead":-1,"items":[3,-1,5]}}],"html":[]}}]"#
        )
    }

    #[test]
    fn a_doc_reads_its_severity_and_the_blocks_of_a_list() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let docs = parse_vale_docs(doc("warning").as_bytes(), 1)?;
        assert_eq!(docs[0].alerts[0].severity, Severity::Warning);
        assert_eq!(docs[0].prose.lists, [ProseList { lead: None, items: vec![3, 5] }]);
        Ok(())
    }

    #[test]
    fn a_doc_reads_the_blocks_of_vale_as_prose_blocks() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let json = r#"[{"alerts":[],"blocks":[{"scope":"text","text":"Hi.","map":[[0,0,3]],"sentences":[[0,3]]}],
            "lists":[],"html":[]}]"#;
        let docs = parse_vale_docs(json.as_bytes(), 1)?;
        let expected = ProseBlock {
            scope: "text".to_string(),
            text: "Hi.".to_string(),
            map: vec![[0, 0, 3]],
            sentences: vec![[0, 3]],
        };
        assert_eq!(docs[0].prose.blocks, [expected]);
        Ok(())
    }

    #[test]
    fn a_severity_that_vale_does_not_emit_is_an_error() {
        assert!(parse_vale_docs(doc("critical").as_bytes(), 1).is_err());
    }
}
