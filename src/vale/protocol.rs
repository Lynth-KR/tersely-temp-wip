// SPDX-License-Identifier: MIT
//! Serializes Vale batch inputs and converts Vale JSON output into `ProseDoc` and `RawValeAlert` values.

use serde::{Deserialize, Serialize};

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
    lead: isize,
    items: Vec<isize>,
}

/// JSON alert entry returned by `tersely-vale`.
#[derive(Debug, Deserialize)]
pub(super) struct RawValeAlert {
    #[serde(rename = "Check")]
    pub(super) check: String,
    #[serde(rename = "Severity")]
    pub(super) severity: String,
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
    #[expect(dead_code, reason = "JSON field deserialized from tersely-vale output")]
    name: String,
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
        let lists = raw
            .lists
            .into_iter()
            .map(|l| ProseList {
                lead: usize::try_from(l.lead).ok(),
                items: l.items.into_iter().filter_map(|idx| usize::try_from(idx).ok()).collect(),
            })
            .collect();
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
