// SPDX-License-Identifier: MIT
//! This module serializes Vale batch inputs and reads Vale JSON output into `ValeDoc` values.

use serde::{Deserialize, Deserializer, Serialize};

use crate::diagnostic::Severity;
use crate::error::{Error, Result};

#[derive(Serialize)]
struct ValeInput<'a> {
    name: String,
    text: &'a str,
}

/// `ProseBlock` is a block of prose that Vale read, with the spans of its text.
#[derive(Debug, Default, Deserialize, PartialEq, Eq)]
pub(super) struct ProseBlock {
    pub(super) scope: String,
    pub(super) text: String,
    pub(super) map: Vec<MapRun>,
    pub(super) sentences: Vec<[usize; 2]>,
}

/// `MapRun` is a run of `len` bytes.
/// It starts at the byte `at` of the text of a block and at the byte `src` of its document.
#[derive(Debug, Deserialize, PartialEq, Eq)]
pub(super) struct MapRun {
    pub(super) at: usize,
    pub(super) src: usize,
    pub(super) len: usize,
}

/// `ValeList` holds the blocks of one list that Vale read, as indices into the blocks of its document.
#[derive(Debug, Default, Deserialize, PartialEq, Eq)]
pub(super) struct ValeList {
    #[serde(deserialize_with = "block_index")]
    pub(super) lead: Option<usize>,
    #[serde(deserialize_with = "block_indices")]
    pub(super) items: Vec<usize>,
}

// Vale writes -1 for a list without a lead and for an item that does not open with a paragraph.
fn block_index<'de, D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Option<usize>, D::Error> {
    Ok(usize::try_from(isize::deserialize(deserializer)?).ok())
}

fn block_indices<'de, D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Vec<usize>, D::Error> {
    Ok(Vec::<isize>::deserialize(deserializer)?.into_iter().filter_map(|index| usize::try_from(index).ok()).collect())
}

/// `RawValeAlert` is a JSON alert entry that `tersely-vale` returns.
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

/// `ValeDoc` is one document that Vale read, with its alerts, its blocks and lists of prose, and its HTML.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ValeDoc {
    pub(super) alerts: Vec<RawValeAlert>,
    pub(super) blocks: Vec<ProseBlock>,
    pub(super) lists: Vec<ValeList>,
    pub(super) html: Vec<[usize; 2]>,
    #[serde(default)]
    pub(super) inline_html: Vec<[usize; 2]>,
}

/// Encodes `texts` as the JSON batch payload accepted by `tersely-vale`.
pub(super) fn encode_inputs(texts: &[&str]) -> Result<Vec<u8>> {
    // `vale_config` applies `BasedOnStyles = Tersely` only to `[*.md]`, so each document gets the extension.
    let inputs: Vec<ValeInput<'_>> =
        texts.iter().enumerate().map(|(index, &text)| ValeInput { name: format!("{index}.md"), text }).collect();
    serde_json::to_vec(&inputs).map_err(|err| Error::vale(format!("failed to encode Vale input: {err}")))
}

/// Parses `tersely-vale` JSON output and checks that every input document has a result.
pub(super) fn parse_vale_docs(out_bytes: &[u8], expected: usize) -> Result<Vec<ValeDoc>> {
    let docs: Vec<ValeDoc> = serde_json::from_slice(out_bytes)
        .map_err(|err| Error::vale(format!("failed to parse tersely-vale JSON: {err}")))?;
    if docs.len() != expected {
        return Err(Error::vale(format!("tersely-vale read {} documents of {expected}", docs.len())));
    }
    Ok(docs)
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
        assert_eq!(docs[0].lists, [ValeList { lead: None, items: vec![3, 5] }]);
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
            map: vec![MapRun { at: 0, src: 0, len: 3 }],
            sentences: vec![[0, 3]],
        };
        assert_eq!(docs[0].blocks, [expected]);
        Ok(())
    }

    #[test]
    fn a_severity_that_vale_does_not_emit_is_an_error() {
        assert!(parse_vale_docs(doc("critical").as_bytes(), 1).is_err());
    }
}
