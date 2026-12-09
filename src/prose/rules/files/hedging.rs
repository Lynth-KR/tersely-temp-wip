// SPDX-License-Identifier: MIT

use super::super::definition::{Definition, Examples, Kind, Reads};
use crate::diagnostic::Severity;

pub(super) const HEDGING: Definition = Definition {
    name: "Hedging",
    reports_as: None,
    description: "A hedge, such as arguably.",
    notes: &["Hedges that let a sentence assert nothing while sounding careful."],
    message: "Hedge: '%s'. If the code shows when the claim holds, state that condition. If the claim always holds, cut the hedge. Otherwise keep it, because it says how often the claim holds.",
    kind: Kind::Existence,
    level: Severity::Suggestion,
    reads: Reads::Default,
    ascii: true,
    ignore_case: true,
    tokens: &[
        r"\bit\s+could\s+be\s+argued\b",
        r"\bsome\s+(?:might|would|may)\s+(?:say|argue)\b",
        r"\bgenerally\s+speaking\b",
        r"\bin\s+many\s+ways\b",
        r"\bto\s+some\s+extent\b",
        r"\bmore\s+often\s+than\s+not\b",
        r"\bcan\s+be\s+seen\s+as\b",
        r"\barguably\b",
        r"\bin\s+most\s+cases\b",
        r"\bfor\s+the\s+most\s+part\b",
        r"\bshould\s+probably\b",
        r"\bwe\s+(?:may|might)\s+want\s+to\b",
        r"\bit\s+might\s+make\s+sense\s+to\b",
        r"\bconsider\s+whether\b",
        r"\bin\s+theory\b",
        r"\bideally,",
    ],
    exceptions: &[],
    classes: &[],
    examples: Examples {
        positive: &["Generally speaking, this path is faster.", "Ideally, the buffer stays small."],
        negative: &["This path runs in constant time.", "Keep the buffer under 4 KB."],
    },
};
