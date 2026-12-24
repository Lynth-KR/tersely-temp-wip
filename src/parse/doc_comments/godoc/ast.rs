// SPDX-License-Identifier: MIT AND BSD-3-Clause
//! This module ports comment text extraction from `go/ast` and package lookup from `go/doc`.
//!
//! It ports code of `go/ast/ast.go`, `go/scanner/scanner.go`, `go/doc/reader.go`, `go/doc/doc.go` and `path/path.go`.
//! The version is Go 1.27.4.

use std::collections::HashMap;
use std::ops::Range;

use crate::parse::extract::{Comment, CommentLineOffset, GoContext};
use crate::parse::ir::map::Place;
use crate::text::position::{ByteInLine, LineNumber};

use super::unicode;

/// This struct represents one line of a comment group.
/// It stores the 1-based source line number and the byte offset in that line of each byte of `text`.
/// The offsets are not contiguous where the scanner of Go dropped a carriage return from the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct GroupLine {
    pub(super) number: LineNumber,
    pub(super) text: String,
    source_offsets: Vec<ByteInLine>,
}

impl GroupLine {
    /// Returns a line whose `text` starts at the byte `offset` of its source line and has no gap.
    #[cfg(test)]
    pub(super) fn new(number: LineNumber, offset: ByteInLine, text: String) -> Self {
        let source_offsets = (0..text.len()).map(|at| offset + at).collect();
        Self { number, text, source_offsets }
    }

    /// Returns the part of this line in `range`, which retains the source offsets of its bytes.
    pub(super) fn cut(&self, range: Range<usize>) -> Self {
        Self {
            number: self.number,
            text: self.text[range.clone()].to_string(),
            source_offsets: self.source_offsets[range].to_vec(),
        }
    }

    /// Returns the byte offset in the source line of the byte `at` of the text.
    pub(super) fn source_offset_at(&self, at: usize) -> ByteInLine {
        self.source_offsets[at]
    }
}

/// This struct is the output of `comment_group_text`.
pub(super) struct ExtractedGroup {
    pub(super) lines: Vec<GroupLine>,
    /// This field contains the marker `MARKER(uid):` of each note that starts a comment of the group.
    pub(super) note_markers: Vec<NoteMarker>,
}

/// This struct represents the bytes of one source line that a note marker covers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct NoteMarker {
    pub(super) line_number: LineNumber,
    pub(super) range: Range<ByteInLine>,
}

/// This struct represents one scanned comment of a group: a `//` line or a whole `/* */` comment.
/// `places` contains the source place of each byte of `text`.
#[derive(Default)]
struct ScannedComment {
    text: String,
    places: Vec<Place>,
}

/// Returns the byte range in `text` of the marker `MARKER(uid):` when the comment `text` starts a note.
/// The range contains the blanks that follow the marker on its line.
/// The page "Go Doc Comments" specifies the form `MARKER(uid): body`.
/// `MARKER` has 2 or more uppercase letters.
/// `uid` has at least 1 character.
/// The colon is optional.
/// This function ports `noteCommentRx` in `go/doc/reader.go` (go1.27.4).
/// `readNotes` runs `noteCommentRx` on the text of each comment.
/// `readNote` discards a note with an empty body.
/// However, the text of a comment ends in a line feed, so no note has an empty body.
fn note_marker_range(text: &str) -> Option<Range<usize>> {
    let bytes = text.as_bytes();
    if bytes.first() != Some(&b'/') || !matches!(bytes.get(1), Some(b'/' | b'*')) {
        return None;
    }
    let mut at = 2;
    while matches!(bytes.get(at), Some(b' ' | b'\t')) {
        at += 1;
    }
    let start = at;
    while bytes.get(at).is_some_and(u8::is_ascii_uppercase) {
        at += 1;
    }
    if at - start < 2 || bytes.get(at) != Some(&b'(') {
        return None;
    }
    // `[^)]+` matches every byte up to the first `)`, and it requires one.
    let close_paren = at + 1 + text[at + 1..].find(')')?;
    if close_paren == at + 1 {
        return None;
    }
    let mut end = close_paren + 1;
    if bytes.get(end) == Some(&b':') {
        end += 1;
    }
    while matches!(bytes.get(end), Some(b' ' | b'\t')) {
        end += 1;
    }
    Some(start..end)
}

/// Returns the marker of each note that starts a comment of `comments`, split at each source line.
fn note_markers(comments: &[ScannedComment]) -> Vec<NoteMarker> {
    let mut markers: Vec<NoteMarker> = Vec::new();
    for comment in comments {
        let Some(range) = note_marker_range(&comment.text) else {
            continue;
        };
        let mut current_marker: Option<NoteMarker> = None;
        for at in range {
            if comment.text.as_bytes()[at] == b'\n' {
                markers.extend(current_marker.take());
                continue;
            }
            let place = comment.places[at];
            match &mut current_marker {
                Some(marker) if marker.line_number == place.line => marker.range.end = place.offset + 1,
                _ => {
                    markers.extend(current_marker.take());
                    current_marker =
                        Some(NoteMarker { line_number: place.line, range: place.offset..place.offset + 1 });
                }
            }
        }
        markers.extend(current_marker);
    }
    markers
}

/// Reports whether `ch` is ASCII space, tab, newline, or carriage return.
/// This function ports `isWhitespace` in `go/ast/ast.go`.
fn is_whitespace(ch: u8) -> bool {
    matches!(ch, b' ' | b'\t' | b'\n' | b'\r')
}

/// Removes trailing ASCII whitespace bytes from `text`.
/// This function ports `stripTrailingWhitespace` in `go/ast/ast.go`.
fn strip_trailing_whitespace(text: &str) -> &str {
    let bytes = text.as_bytes();
    let mut end = bytes.len();
    while end > 0 && is_whitespace(bytes[end - 1]) {
        end -= 1;
    }
    &text[..end]
}

/// Reports whether `c` (a `//` comment with `//` removed) is a Go compiler or tool directive.
/// `CommentGroup.Text` runs this only when no space follows `//` (`go/ast/ast.go:122-130`).
/// This function ports `isDirective` in `go/ast/ast.go:166-191`.
pub(in crate::parse) fn is_directive(c: &str) -> bool {
    if c.starts_with("line ") || c.starts_with("extern ") || c.starts_with("export ") {
        return true;
    }
    let Some(colon) = c.find(':') else {
        return false;
    };
    if colon == 0 || colon + 1 >= c.len() {
        return false;
    }
    let bytes = c.as_bytes();
    for (index, &b) in bytes[..=colon + 1].iter().enumerate() {
        if index == colon {
            continue;
        }
        if !(b.is_ascii_lowercase() || b.is_ascii_digit()) {
            return false;
        }
    }
    true
}

#[derive(Clone, Copy)]
enum CommentLineKind {
    LineComment,
    /// The line belongs to a `/* */` comment.
    /// `is_first_line` is true on its opening line, where `/*` starts the slice.
    Block {
        is_first_line: bool,
    },
}

/// This struct stores a comment line after carriage-return removal and the offset of each remaining byte in the raw
/// line.
struct StrippedCrLine {
    text: String,
    source_offsets: Vec<CommentLineOffset>,
}

/// Removes each carriage return of one line of a comment as the scanner of Go does.
/// The function returns the remaining text and the byte offset in `raw` of each remaining byte.
/// A `/* */` comment retains the carriage return of `*\r/`, so that the `/` does not close the comment.
/// Thus a file with CRLF line ends produces the same comment text as one with LF ends, and byte places match.
/// This function ports `stripCR` in `go/scanner/scanner.go:682-696`.
/// `stripCR` runs on the whole comment, so it also removes the carriage return of a `//` comment that `scanComment`
/// leaves (`go/scanner/scanner.go:229-232`).
fn strip_cr(raw: &str, line_kind: CommentLineKind) -> StrippedCrLine {
    let bytes = raw.as_bytes();
    let mut output_bytes: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut source_offsets: Vec<CommentLineOffset> = Vec::with_capacity(bytes.len());
    for (at, &byte) in bytes.iter().enumerate() {
        // The scanner measures the output index `i` from the start of the whole comment.
        // So `i > len("/*")` is true on every line but the first, where `/*` itself counts.
        let is_after_block_opener = match line_kind {
            CommentLineKind::LineComment => false,
            CommentLineKind::Block { is_first_line } => !is_first_line || output_bytes.len() > 2,
        };
        let retains_star_slash =
            is_after_block_opener && output_bytes.last() == Some(&b'*') && bytes.get(at + 1) == Some(&b'/');
        if byte != b'\r' || retains_star_slash {
            output_bytes.push(byte);
            source_offsets.push(CommentLineOffset::new(at));
        }
    }
    // This loop removes only an ASCII byte, so the remaining bytes are valid UTF-8.
    StrippedCrLine { text: String::from_utf8(output_bytes).unwrap_or_default(), source_offsets }
}

/// Extracts the lines of a Go comment group while preserving source line numbers and byte offsets.
/// The function removes each carriage return and the openers and the closers of the comments.
/// It also removes the first space of a line comment, directives, leading blank lines, and trailing ASCII space.
/// It collapses interior runs of blank lines to a single blank line.
/// This function ports `CommentGroup.Text` in `go/ast/ast.go:101-162`.
pub(super) fn comment_group_text(comments: &[&Comment]) -> ExtractedGroup {
    let mut raw_lines: Vec<GroupLine> = Vec::new();
    let mut scanned_comments: Vec<ScannedComment> = Vec::new();

    for comment in comments {
        let is_block = comment.form.is_c_block();
        let last_index = comment.lines.len().saturating_sub(1);
        if is_block {
            scanned_comments.push(ScannedComment::default());
        }
        for (index, line) in comment.lines.iter().enumerate() {
            let line_kind = if is_block {
                CommentLineKind::Block { is_first_line: index == 0 }
            } else {
                CommentLineKind::LineComment
            };
            let stripped_line = strip_cr(&line.text_with_syntax, line_kind);
            if !is_block {
                scanned_comments.push(ScannedComment::default());
            }
            let line_number = line.number;
            if let Some(scanned_comment) = scanned_comments.last_mut() {
                if is_block && index > 0 {
                    scanned_comment.text.push('\n');
                    scanned_comment.places.push(line.place_at(CommentLineOffset::ZERO));
                }
                scanned_comment.text.push_str(&stripped_line.text);
                scanned_comment.places.extend(stripped_line.source_offsets.iter().map(|&at| line.place_at(at)));
            }
            let line_of = |start: usize, text: &str| GroupLine {
                number: line_number,
                text: text.to_string(),
                source_offsets: stripped_line.source_offsets[start..start + text.len()]
                    .iter()
                    .map(|&at| line.source_offset_of(at))
                    .collect(),
            };
            if is_block {
                // Strip only `/*` and `*/` (`go/ast/ast.go:132-134`).
                // So line 1 retains its space and lines retain stars.
                let start = if index == 0 { 2.min(stripped_line.text.len()) } else { 0 };
                let end = if index == last_index {
                    stripped_line.text[start..]
                        .strip_suffix("*/")
                        .map_or(stripped_line.text.len(), |prefix| start + prefix.len())
                } else {
                    stripped_line.text.len()
                };
                raw_lines.push(line_of(start, strip_trailing_whitespace(&stripped_line.text[start..end])));
                continue;
            }
            let after_slashes = stripped_line.text.get(2..).unwrap_or("");
            if after_slashes.is_empty() {
                raw_lines.push(GroupLine { number: line_number, text: String::new(), source_offsets: Vec::new() });
            } else if let Some(after_space) = after_slashes.strip_prefix(' ') {
                // Strip only the first ASCII space (`go/ast/ast.go:122-125`), as `Example` tests require.
                // This runs before `isDirective`, so `//\tcode` stays code and `// go:x` stays text.
                raw_lines.push(line_of(3, strip_trailing_whitespace(after_space)));
            } else if is_directive(after_slashes) {
                // `go/ast/ast.go:127-130` drops directive lines completely so surrounding lines stay in one span.
                // A directive of Tersely is never one of Go, because a `-` precedes any colon in it.
                // So `//tersely-off` reaches the comment layer.
            } else {
                raw_lines.push(line_of(2, strip_trailing_whitespace(after_slashes)));
            }
        }
    }

    // `go/ast/ast.go:147-154` removes leading blank lines and collapses runs of interior blank lines to one.
    let mut lines: Vec<GroupLine> = Vec::with_capacity(raw_lines.len());
    for line in raw_lines {
        if !line.text.is_empty() || lines.last().is_some_and(|prev| !prev.text.is_empty()) {
            lines.push(line);
        }
    }
    ExtractedGroup { lines, note_markers: note_markers(&scanned_comments) }
}

/// This struct resolves Go package names for a single source file.
/// Its methods port `readFile` and `readPackage` in `go/doc/reader.go` and `lookupPackage` in `go/doc/doc.go`.
#[derive(Clone, Debug, Default)]
pub(super) struct PackageLookup {
    package_name: Option<String>,
    import_by_name: HashMap<String, String>,
}

impl PackageLookup {
    /// Builds a lookup table from the package clause and import declarations of `ctx`.
    /// This function ports `readFile` (`go/doc/reader.go:578-602`) and `readPackage` (`go/doc/reader.go:678-682`).
    pub(super) fn from_context(ctx: &GoContext) -> Self {
        let mut import_by_name: HashMap<String, String> = HashMap::new();
        for import in &ctx.imports {
            let mut name = import.name.as_deref().unwrap_or("");
            // Dot imports introduce names into file scope without a package qualifier (`go/doc/reader.go:585-589`).
            if name == "." {
                continue;
            }
            let assumed_name;
            if name.is_empty() {
                assumed_name = assumed_package_name(&import.path);
                name = &assumed_name;
            }
            match import_by_name.get(name) {
                None => {
                    import_by_name.insert(name.to_string(), import.path.clone());
                }
                // Ambiguous imports clear to `""` (`go/doc/reader.go:596-598`).
                // The `retain` call below removes them from the map.
                Some(old) if old != &import.path && !old.is_empty() => {
                    import_by_name.insert(name.to_string(), String::new());
                }
                Some(_) => {}
            }
        }
        // Removing empty entries matches `readPackage` (`go/doc/reader.go:678-682`) so `stdPkgs` can still match.
        import_by_name.retain(|_, path| !path.is_empty());
        Self { package_name: ctx.package.clone(), import_by_name }
    }

    /// Resolves `name` to an import path for a single file.
    /// The function returns `Some("")` when `name` matches the file's own `package` clause (`go/doc/doc.go:327-328`).
    /// This function ports `lookupPackage` in `go/doc/doc.go:330-341`.
    pub(super) fn lookup(&self, name: &str) -> Option<&str> {
        if let Some(path) = self.import_by_name.get(name) {
            if path.is_empty() {
                return None;
            }
            return Some(path.as_str());
        }
        if self.package_name.as_deref() == Some(name) {
            return Some("");
        }
        None
    }
}

/// Returns the shortest path that names the same place as `path`, as `path.Clean` of Go does.
/// It removes each `.` element, each empty element, each `..` element with the element before it, and the trailing
/// slash.
/// This function ports `Clean` in `path/path.go:72-138`.
fn path_clean(path: &str) -> String {
    if path.is_empty() {
        return ".".to_string();
    }
    let bytes = path.as_bytes();
    let n = bytes.len();
    let rooted = bytes[0] == b'/';
    // `out.len()` is `out.w` of the upstream `lazybuf`, and `dotdot` is where a `..` must stop.
    let mut out: Vec<u8> = Vec::with_capacity(n);
    let (mut r, mut dotdot) = (0, 0);
    if rooted {
        out.push(b'/');
        (r, dotdot) = (1, 1);
    }
    while r < n {
        if bytes[r] == b'/' {
            // This branch skips an empty element.
            r += 1;
        } else if bytes[r] == b'.' && (r + 1 == n || bytes[r + 1] == b'/') {
            // This branch skips a `.` element.
            r += 1;
        } else if bytes[r] == b'.' && bytes.get(r + 1) == Some(&b'.') && (r + 2 == n || bytes[r + 2] == b'/') {
            r += 2;
            if out.len() > dotdot {
                let mut w = out.len() - 1;
                while w > dotdot && out[w] != b'/' {
                    w -= 1;
                }
                out.truncate(w);
            } else if !rooted {
                if !out.is_empty() {
                    out.push(b'/');
                }
                out.extend_from_slice(b"..");
                dotdot = out.len();
            }
        } else {
            if (rooted && out.len() != 1) || (!rooted && !out.is_empty()) {
                out.push(b'/');
            }
            while r < n && bytes[r] != b'/' {
                out.push(bytes[r]);
                r += 1;
            }
        }
    }
    if out.is_empty() {
        return ".".to_string();
    }
    // The bytes of `out` are whole elements of `path` joined by slashes.
    String::from_utf8(out).unwrap_or_default()
}

/// Returns the last element of `path` after the removal of the trailing slashes, as `path.Base` of Go does.
/// This function ports `Base` in `path/path.go:192-209`.
fn path_base(path: &str) -> &str {
    if path.is_empty() {
        return ".";
    }
    let path = path.trim_end_matches('/');
    let base = path.rfind('/').map_or(path, |slash| &path[slash + 1..]);
    if base.is_empty() { "/" } else { base }
}

/// Returns all but the last element of `path`, cleaned, as `path.Dir` of Go does.
/// This function ports `Dir` in `path/path.go:223-226` and `Split` in `path/path.go:145-148`.
fn path_dir(path: &str) -> String {
    let dir = path.rfind('/').map_or("", |slash| &path[..=slash]);
    path_clean(dir)
}

/// Reports whether `s` parses as a base-10 integer under Go's `strconv.Atoi`.
fn is_go_atoi(s: &str) -> bool {
    let rest = s.strip_prefix(['+', '-']).unwrap_or(s);
    !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()) && s.parse::<i64>().is_ok()
}

/// Returns the assumed Go package name for `import_path`.
/// If a directory precedes a `/vN` major version suffix, the function removes the suffix.
/// It also removes a leading `go-`.
/// It ends the name at the first non-identifier character.
/// This function ports `assumedPackageName` in `go/doc/reader.go:986-1011`.
fn assumed_package_name(import_path: &str) -> String {
    let not_identifier = |ch: char| -> bool {
        !(ch.is_ascii_alphabetic()
            || ch.is_ascii_digit()
            || ch == '_'
            || (!ch.is_ascii() && (unicode::is_letter(ch) || unicode::is_digit(ch))))
    };

    let mut base = path_base(import_path).to_string();
    if let Some(rest) = base.strip_prefix('v')
        && is_go_atoi(rest)
    {
        let dir = path_dir(import_path);
        if dir != "." {
            base = path_base(&dir).to_string();
        }
    }
    if let Some(rest) = base.strip_prefix("go-") {
        base = rest.to_string();
    }
    if let Some(at) = base.find(not_identifier) {
        base.truncate(at);
    }
    base
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_follow_package_path_and_assumed_package_name() {
        // Each row records a run of `path.Clean`, `path.Base`, `path.Dir` and `assumedPackageName` in go1.27.4.
        let rows: [(&str, &str, &str, &str, &str); 32] = [
            ("", ".", ".", ".", ""),
            ("/", "/", "/", "/", ""),
            ("//", "/", "/", "/", ""),
            ("a", "a", "a", ".", "a"),
            ("a/", "a", "a", "a", "a"),
            ("a//b", "a/b", "b", "a", "b"),
            ("a/./b", "a/b", "b", "a", "b"),
            ("a/../b", "b", "b", ".", "b"),
            ("../a", "../a", "a", "..", "a"),
            ("a/b/..", "a", "..", "a/b", ""),
            ("/a/..", "/", "..", "/a", ""),
            ("/../a", "/a", "a", "/", "a"),
            ("a_b/v-1/", "a_b/v-1", "v-1", "a_b/v-1", "v"),
            ("a/b/v2", "a/b/v2", "v2", "a/b", "b"),
            ("a/b/v2/", "a/b/v2", "v2", "a/b/v2", "v2"),
            ("a/v2/..", "a", "..", "a/v2", ""),
            ("a/./v3", "a/v3", "v3", "a", "a"),
            ("github.com/x/go-foo/v2", "github.com/x/go-foo/v2", "v2", "github.com/x/go-foo", "foo"),
            ("x/v+5", "x/v+5", "v+5", "x", "x"),
            ("x/v-5/y", "x/v-5/y", "y", "x/v-5", "y"),
            ("v1", "v1", "v1", ".", "v1"),
            ("v1/", "v1", "v1", "v1", "v1"),
            ("./v1", "v1", "v1", ".", "v1"),
            ("../v1", "../v1", "v1", "..", ""),
            ("a/b/../v2", "a/v2", "v2", "a", "a"),
            ("a/../v2", "v2", "v2", ".", "v2"),
            ("/v2", "/v2", "v2", "/", ""),
            ("x//v2", "x/v2", "v2", "x", "x"),
            ("go-", "go-", "go-", ".", ""),
            ("go-x/", "go-x", "go-x", "go-x", "x"),
            ("é/v2/", "é/v2", "v2", "é/v2", "v2"),
            ("a/.../b/v1", "a/.../b/v1", "v1", "a/.../b", "b"),
        ];
        for (path, clean, base, dir, name) in rows {
            assert_eq!(path_clean(path), clean, "Clean {path:?}");
            assert_eq!(path_base(path), base, "Base {path:?}");
            assert_eq!(path_dir(path), dir, "Dir {path:?}");
            assert_eq!(assumed_package_name(path), name, "assumedPackageName {path:?}");
        }
    }
}
