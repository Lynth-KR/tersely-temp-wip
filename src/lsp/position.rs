// SPDX-License-Identifier: MIT
//! This module maps byte offsets and finding spans to LSP positions and converts file URIs.

use std::path::PathBuf;

use lsp_types::{Position, PositionEncodingKind, Range, TextEdit, Uri};

use crate::diagnostic::Finding;
use crate::fix::Edit;

/// `PositionEncoding` is the position offset encoding negotiated during LSP initialization.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PositionEncoding {
    Utf8,
    Utf16,
    Utf32,
}

impl PositionEncoding {
    /// Picks UTF-8 first when offered, then UTF-32, otherwise defaults to UTF-16.
    pub(super) fn negotiate(client_encodings: Option<&[PositionEncodingKind]>) -> Self {
        if let Some(offered) = client_encodings {
            // UTF-8 and UTF-32 count a column without a UTF-16 count of the line prefix.
            if offered.contains(&PositionEncodingKind::UTF8) {
                return Self::Utf8;
            }
            if offered.contains(&PositionEncodingKind::UTF32) {
                return Self::Utf32;
            }
        }
        Self::Utf16
    }

    pub(super) fn as_lsp(self) -> PositionEncodingKind {
        match self {
            Self::Utf8 => PositionEncodingKind::UTF8,
            Self::Utf16 => PositionEncodingKind::UTF16,
            Self::Utf32 => PositionEncodingKind::UTF32,
        }
    }
}

/// `LineIndex` holds the byte offsets of the line starts within one UTF-8 document buffer.
pub(super) struct LineIndex {
    line_starts: Vec<usize>,
}

impl LineIndex {
    pub(super) fn new(text: &str) -> Self {
        let mut line_starts = vec![0];
        for (idx, byte) in text.bytes().enumerate() {
            if byte == b'\n' {
                line_starts.push(idx + 1);
            }
        }
        Self { line_starts }
    }

    pub(super) fn byte_offset_to_position(
        &self,
        text: &str,
        byte_offset: usize,
        encoding: PositionEncoding,
    ) -> Position {
        let clamped = snap_char_boundary(text, byte_offset);
        let line = match self.line_starts.binary_search(&clamped) {
            Ok(idx) => idx,
            Err(next_idx) => next_idx.saturating_sub(1),
        };
        let start = self.line_starts.get(line).copied().unwrap_or(0);
        let character = encode_column(&text[start..clamped], encoding);
        Position::new(u32::try_from(line).unwrap_or(u32::MAX), character)
    }

    /// Converts one-based line and character coordinates of `finding` to an LSP `Range`.
    pub(super) fn finding_range(&self, text: &str, finding: &Finding, encoding: PositionEncoding) -> Range {
        let line_idx = finding.line.saturating_sub(1).min(self.line_starts.len().saturating_sub(1));
        let line_start = self.line_starts.get(line_idx).copied().unwrap_or(0);
        let raw_end = self.line_starts.get(line_idx + 1).copied().unwrap_or(text.len());
        let line_text = text[line_start..raw_end].strip_suffix('\n').unwrap_or(&text[line_start..raw_end]);
        let line_text = line_text.strip_suffix('\r').unwrap_or(line_text);

        let start_char = finding.column.saturating_sub(1);
        let start_byte = char_idx_to_byte(line_text, start_char);
        let end_byte = if finding.length > 0 {
            char_idx_to_byte(line_text, start_char.saturating_add(finding.length))
        } else if start_byte < line_text.len() {
            // A finding of length 0 covers the rest of its line, so its LSP range is not empty.
            line_text.len()
        } else {
            start_byte
        };

        let lsp_line = u32::try_from(line_idx).unwrap_or(u32::MAX);
        let start_col = encode_column(&line_text[..start_byte], encoding);
        let end_col = encode_column(&line_text[..end_byte], encoding);
        Range::new(Position::new(lsp_line, start_col), Position::new(lsp_line, end_col))
    }

    /// Converts a byte-indexed internal `edit` on `text` to an LSP `TextEdit`.
    pub(super) fn edit_to_text_edit(&self, text: &str, edit: &Edit, encoding: PositionEncoding) -> TextEdit {
        let start = self.byte_offset_to_position(text, edit.start, encoding);
        let end = self.byte_offset_to_position(text, edit.end, encoding);
        TextEdit::new(Range::new(start, end), edit.text.clone())
    }

    pub(super) fn full_document_range(&self, text: &str, encoding: PositionEncoding) -> Range {
        Range::new(Position::new(0, 0), self.byte_offset_to_position(text, text.len(), encoding))
    }
}

fn snap_char_boundary(text: &str, mut byte_offset: usize) -> usize {
    byte_offset = byte_offset.min(text.len());
    while byte_offset > 0 && !text.is_char_boundary(byte_offset) {
        byte_offset -= 1;
    }
    byte_offset
}

fn encode_column(prefix: &str, encoding: PositionEncoding) -> u32 {
    let units = match encoding {
        PositionEncoding::Utf8 => prefix.len(),
        PositionEncoding::Utf16 => prefix.encode_utf16().count(),
        PositionEncoding::Utf32 => prefix.chars().count(),
    };
    u32::try_from(units).unwrap_or(u32::MAX)
}

fn char_idx_to_byte(line_text: &str, char_idx: usize) -> usize {
    if char_idx == 0 {
        return 0;
    }
    line_text.char_indices().nth(char_idx).map_or(line_text.len(), |(idx, _)| idx)
}

/// Reports whether two inclusive LSP ranges overlap.
pub(super) fn ranges_overlap(a: Range, b: Range) -> bool {
    a.start <= b.end && b.start <= a.end
}

pub(super) fn range_contains(range: Range, pos: Position) -> bool {
    // The end is inclusive, so an empty range, such as a finding at the end of a line, still shows its hover.
    range.start <= pos && pos <= range.end
}

/// Converts a `file:` LSP `Uri` into a local filesystem `PathBuf`.
pub(super) fn uri_to_path(uri: &Uri) -> Option<PathBuf> {
    url::Url::parse(uri.as_str()).ok()?.to_file_path().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostic::Severity;

    #[test]
    fn maps_unicode_emoji_and_crlf_positions_across_encodings() {
        let text = "# 한글\r\n# 😀 audit.\r\n";
        let index = LineIndex::new(text);

        let mut modal = Finding::new(1, "Modals", "m", Severity::Error, 3);
        modal.length = 2;
        assert_eq!(
            index.finding_range(text, &modal, PositionEncoding::Utf16),
            Range::new(Position::new(0, 2), Position::new(0, 4))
        );
        assert_eq!(
            index.finding_range(text, &modal, PositionEncoding::Utf8),
            Range::new(Position::new(0, 2), Position::new(0, 8))
        );

        let mut emoji = Finding::new(2, "Terms", "t", Severity::Warning, 5);
        emoji.length = 5;
        assert_eq!(
            index.finding_range(text, &emoji, PositionEncoding::Utf16),
            Range::new(Position::new(1, 5), Position::new(1, 10))
        );
        assert_eq!(
            index.finding_range(text, &emoji, PositionEncoding::Utf32),
            Range::new(Position::new(1, 4), Position::new(1, 9))
        );

        let zero_len = Finding::new(1, "LineLength", "l", Severity::Error, 3);
        assert_eq!(
            index.finding_range(text, &zero_len, PositionEncoding::Utf16),
            Range::new(Position::new(0, 2), Position::new(0, 4))
        );
    }

    #[test]
    fn converts_byte_edits_and_full_document_range() {
        let text = "# 😀 audit.\nnext\n";
        let index = LineIndex::new(text);
        let start = text.find("audit").unwrap_or(0);
        let end = start + "audit".len();
        let edit = Edit { start, end, text: "check".to_string() };

        assert_eq!(
            index.edit_to_text_edit(text, &edit, PositionEncoding::Utf16),
            TextEdit::new(Range::new(Position::new(0, 5), Position::new(0, 10)), "check".to_string())
        );
        assert_eq!(
            index.edit_to_text_edit(text, &edit, PositionEncoding::Utf8),
            TextEdit::new(Range::new(Position::new(0, 7), Position::new(0, 12)), "check".to_string())
        );
        assert_eq!(
            index.full_document_range(text, PositionEncoding::Utf16),
            Range::new(Position::new(0, 0), Position::new(2, 0))
        );
    }
}
