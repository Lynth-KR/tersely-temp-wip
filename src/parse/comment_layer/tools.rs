// SPDX-License-Identifier: MIT
//! This module projects tool directive ranges onto the text that a comment reader produced.

use super::LineText;
use crate::parse::tool_directives::{LineToolDirectives, ToolDirectiveMatches, Treatment};
use crate::text::position::LineNumber;

/// Projects tool directive byte ranges on `line_number` onto the byte indices of `line`.
pub(super) fn project_tool_directives(
    matches: &ToolDirectiveMatches,
    line_number: LineNumber,
    line: &LineText,
) -> LineToolDirectives {
    let mut ranges = Vec::new();
    for matched in matches.get(&line_number).into_iter().flatten() {
        let start = line.offsets.partition_point(|&offset| offset < matched.range.start);
        let end = line.offsets.partition_point(|&offset| offset < matched.range.end);
        // The directive can belong to another comment on the line, such as `/** Text. */ // clang-format on`.
        // Such a directive covers no text of `line`, so the prose of `line` stays.
        if start == end || line.text[start..end].contains(super::CODE) {
            continue;
        }
        if matched.treatment == Treatment::Skip {
            return LineToolDirectives::SkipLine;
        }
        ranges.push(start..end);
    }
    LineToolDirectives::MaskRanges(ranges)
}
