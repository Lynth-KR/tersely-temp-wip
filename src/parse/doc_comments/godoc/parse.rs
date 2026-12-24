// SPDX-License-Identifier: MIT AND BSD-3-Clause
//! This module parses Go doc comments.
//!
//! It ports `go/doc/comment/parse.go` (Go 1.27.4).
//! In the port, `Words` is empty.
//! The replacement of quotation marks is off in the port too.
//! `Words` causes the printers to set a word in italic and link it.
//! The replacement of quotation marks rewrites the text of the author.
//! Both belong to rendering.
//! A reader performs no step of rendering (`doc_comments/README.md`, Rendering).
//! Every byte retains its source place.

use std::collections::HashMap;
use std::ops::Range;

use crate::parse::ir::map::Place;
use crate::text::position::LineNumber;

use super::ast::{GroupLine, PackageLookup};
use super::std_pkgs::STD_PKGS;
use super::unicode;

fn is_unicode_punct(ch: char) -> bool {
    unicode::is_punct(ch)
}

fn is_unicode_upper(ch: char) -> bool {
    unicode::is_upper(ch)
}

fn is_unicode_letter(ch: char) -> bool {
    unicode::is_letter(ch)
}

fn is_unicode_letter_or_digit(ch: char) -> bool {
    unicode::is_letter(ch) || unicode::is_digit(ch)
}

/// This struct stores text together with one optional source `Place` per byte.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct PlacedText {
    pub(super) text: String,
    pub(super) places: Vec<Option<Place>>,
}

impl PlacedText {
    pub(super) fn slice(&self, range: Range<usize>) -> Self {
        Self { text: self.text[range.clone()].to_string(), places: self.places[range].to_vec() }
    }

    fn from_line(line: &GroupLine) -> Self {
        let mut places = Vec::with_capacity(line.text.len());
        // `Run::places` requires every UTF-8 byte of a character to store the starting source place of that character.
        for (at, ch) in line.text.char_indices() {
            let place = Some(Place::new(line.number, line.source_offset_at(at)));
            places.extend(std::iter::repeat_n(place, ch.len_utf8()));
        }
        Self { text: line.text.clone(), places }
    }

    fn from_lines(lines: &[GroupLine]) -> Self {
        let mut text = String::new();
        let mut places = Vec::new();
        for (index, line) in lines.iter().enumerate() {
            if index > 0 {
                text.push('\n');
                places.push(None);
            }
            let placed_line = Self::from_line(line);
            text.push_str(&placed_line.text);
            places.extend(placed_line.places);
        }
        Self { text, places }
    }
}

/// This struct ports `Doc` in `go/doc/comment/parse.go:14-21`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Doc {
    pub(super) content: Vec<DocBlock>,
    pub(super) links: Vec<LinkDef>,
}

/// This struct ports `LinkDef` in `go/doc/comment/parse.go:23-28`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LinkDef {
    pub(super) text: String,
    pub(super) url: String,
    pub(super) used: bool,
}

/// This enum ports `Block` in `go/doc/comment/parse.go:30-132`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum DocBlock {
    Heading {
        prefix: PlacedText,
        text: Vec<TextNode>,
    },
    /// This variant represents a numbered or bullet list, which is always non-empty (`items.len() > 0`).
    /// Every item carries decimal digits in a numbered list or an empty string in a bullet list.
    List {
        /// This field records that a blank line preceded the list (`go/doc/comment/parse.go:51-58`).
        force_blank_before: bool,
        /// This field records a blank line between items or paragraphs inside the list (`parse.go:60-67`).
        force_blank_between: bool,
        items: Vec<ListItem>,
    },
    Paragraph(Vec<TextNode>),
    /// This variant represents a preformatted code block.
    /// The code block never starts or ends with a blank line (`parse.go:124-130`).
    Code {
        line_numbers: Vec<LineNumber>,
        #[cfg(test)]
        text: String,
    },
}

/// This struct represents a single item in a numbered or bullet list.
/// Restrictions in the parser require every element of `content` to be a paragraph (`parse.go:111-114`).
/// This struct ports `ListItem` in `go/doc/comment/parse.go:105-115`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ListItem {
    /// This field contains decimal digits in a numbered list, or an empty string in a bullet list.
    pub(super) number: String,
    pub(super) marker_prefix: Option<PlacedText>,
    pub(super) content: Vec<Vec<TextNode>>,
}

/// This enum ports `Text` in `go/doc/comment/parse.go:134-176` without `Italic`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum TextNode {
    Plain(PlacedText),
    Link {
        /// This field reports whether this link is an automatic link of a literal URL.
        auto: bool,
        open: PlacedText,
        text: Vec<TextNode>,
        close: PlacedText,
        url: String,
    },
    /// This variant represents a link to a Go package or symbol (`go/doc/comment/parse.go:159-174`).
    DocLink {
        open: PlacedText,
        text: PlacedText,
        close: PlacedText,
        import_path: String,
        /// For methods, this field contains the receiver type without any pointer star.
        recv: String,
        name: String,
    },
}

/// This enum represents a span kind in `parseSpans`.
/// It ports `spanKind` in `go/doc/comment/parse.go`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpanKind {
    Code,
    Heading,
    List,
    OldHeading,
    Para,
}

/// This struct represents a span of comment lines `start..end` of kind `kind`.
/// It ports `span` in `go/doc/comment/parse.go`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Span {
    start: usize,
    end: usize,
    kind: SpanKind,
}

enum RawBlock {
    Heading {
        prefix: PlacedText,
        text: PlacedText,
    },
    List {
        force_blank_before: bool,
        force_blank_between: bool,
        items: Vec<RawListItem>,
    },
    Paragraph(PlacedText),
    Code {
        line_numbers: Vec<LineNumber>,
        #[cfg(test)]
        text: String,
    },
}

struct RawListItem {
    number: String,
    marker_prefix: Option<PlacedText>,
    content: Vec<PlacedText>,
}

/// This struct stores the number digits and byte offset after a parsed list marker.
struct ListMarker<'a> {
    num: &'a str,
    after_offset: usize,
}

/// This struct stores the resolved package, receiver, and symbol name of a parsed doc link.
struct DocLinkTarget {
    import_path: String,
    recv: String,
    name: String,
}

/// Reports whether `path` is a single-element standard library package name.
/// This function ports `isStdPkg` in `go/doc/comment/parse.go`.
fn is_std_pkg(path: &str) -> bool {
    STD_PKGS.binary_search(&path).is_ok()
}

/// Resolves single-element standard library package names such as `math`.
/// Single-element names lack a slash.
/// Without this fallback, they fail package lookup.
/// This function ports `DefaultLookupPackage` in `go/doc/comment/parse.go:267-280`.
fn default_lookup_package(name: &str) -> Option<&str> {
    is_std_pkg(name).then_some(name)
}

struct ParseDoc<'a> {
    package_lookup: Option<&'a PackageLookup>,
    links: HashMap<String, usize>,
    link_defs: Vec<LinkDef>,
}

impl ParseDoc<'_> {
    /// Finds the package `pkg` in `[pkg]`, `[pkg.Name]`, or `[pkg.Recv.Name]`.
    /// A name with `/` counts as a full import path (`go/doc/comment/parse.go:247-252`).
    /// In the page "Go Doc Comments", a full import path must start with a domain name or be a standard package.
    /// So `[os/sys.File]` is not a doc link there.
    /// `lookupPkg` of go1.27.4 accepts any valid import path with a `/`, so it links `[os/sys.File]`.
    /// Here the reader follows the parser, as the project decided (the quirks in the README of the reader).
    /// `package_lookup` is checked first for a single-element name, so imports shadow `stdPkgs` (`parse.go:242-259`).
    /// This function ports `parseDoc.lookupPkg` in `go/doc/comment/parse.go:246-260`.
    fn lookup_pkg<'b>(&'b self, pkg: &'b str) -> Option<&'b str> {
        if pkg.contains('/') {
            return valid_import_path(pkg).then_some(pkg);
        }
        if let Some(lookup) = self.package_lookup
            && let Some(path) = lookup.lookup(pkg)
        {
            return Some(path);
        }
        default_lookup_package(pkg)
    }

    /// Builds a heading block for an old-style section heading line.
    /// This function ports `parseDoc.oldHeading` in `go/doc/comment/parse.go`.
    fn old_heading(line: &GroupLine) -> RawBlock {
        let text = line.text.as_str();
        let lead = text.len() - text.trim_start().len();
        let tail = text.trim_end().len();
        let placed_text = PlacedText::from_line(line);
        let prefix = placed_text.slice(0..lead);
        let body = placed_text.slice(lead..tail);
        RawBlock::Heading { prefix, text: body }
    }

    /// Builds a heading block for a `# ` heading line.
    /// This function ports `parseDoc.heading` in `go/doc/comment/parse.go`.
    fn heading(line: &GroupLine) -> RawBlock {
        let text = line.text.as_str();
        let rest = &text[1..];
        let lead = 1 + (rest.len() - rest.trim_start().len());
        let tail = 1 + rest.trim_end().len();
        let placed_text = PlacedText::from_line(line);
        RawBlock::Heading { prefix: placed_text.slice(0..lead), text: placed_text.slice(lead..tail) }
    }

    /// Records the non-blank lines of a code block.
    /// This function ports `parseDoc.code` in `go/doc/comment/parse.go`.
    fn code(lines: &[GroupLine]) -> RawBlock {
        let body = unindent(lines.to_vec());
        #[cfg(test)]
        let text = {
            let mut code_text = body.iter().map(|line| line.text.as_str()).collect::<Vec<_>>().join("\n");
            code_text.push('\n');
            code_text
        };
        let line_numbers = body.into_iter().filter(|line| !line.text.is_empty()).map(|line| line.number).collect();
        RawBlock::Code {
            line_numbers,
            #[cfg(test)]
            text,
        }
    }

    /// Builds a paragraph block, or registers link definitions and returns `None`.
    /// Every line of the span must satisfy `parse_link`, or the entire span stays a paragraph.
    /// This function ports `parseDoc.paragraph` in `go/doc/comment/parse.go:644-664`.
    fn paragraph(&mut self, lines: &[GroupLine]) -> Option<PlacedText> {
        if lines.is_empty() {
            return None;
        }
        let mut defs = Vec::with_capacity(lines.len());
        for line in lines {
            let Some(def) = parse_link(&line.text) else {
                return Some(PlacedText::from_lines(lines));
            };
            defs.push(def);
        }
        // When a link text repeats, retain the first definition (`go/doc/comment/parse.go:656-658`).
        for def in defs {
            let index = self.link_defs.len();
            let text = def.text.clone();
            self.link_defs.push(def);
            self.links.entry(text).or_insert(index);
        }
        None
    }

    /// Builds a list block from the indented lines.
    /// This function ports `parseDoc.list` in `go/doc/comment/parse.go`.
    fn list(&mut self, lines: &[GroupLine], force_blank_before: bool) -> RawBlock {
        // The first item's marker sets a numbered or bullet list (`parse.go:697, 713`).
        let num = list_marker(&lines[0].text).map_or("", |marker| marker.num);
        let mut items: Vec<RawListItem> = Vec::new();
        let mut force_blank_between = false;
        let mut current: Option<usize> = None;
        let mut chunk: Vec<GroupLine> = Vec::new();

        let flush =
            |this: &mut Self, current: Option<usize>, items: &mut Vec<RawListItem>, chunk: &mut Vec<GroupLine>| {
                if let Some(item_index) = current
                    && let Some(para) = this.paragraph(chunk)
                {
                    items[item_index].content.push(para);
                }
                chunk.clear();
            };

        // A list marker of the other kind stays text (`go/doc/comment/parse.go:713`).
        for line in lines {
            let mut work = line.clone();
            if let Some(marker) = list_marker(&work.text)
                && marker.num.is_empty() == num.is_empty()
            {
                flush(self, current, &mut items, &mut chunk);
                let placed_line = PlacedText::from_line(&work);
                let after_marker = &work.text[marker.after_offset..];
                let after_lead = after_marker.len() - after_marker.trim_start().len();
                let prefix_end = marker.after_offset + after_lead;
                let marker_prefix = placed_line.slice(0..prefix_end);
                items.push(RawListItem {
                    number: marker.num.to_string(),
                    marker_prefix: Some(marker_prefix),
                    content: Vec::new(),
                });
                current = Some(items.len() - 1);
                work = work.cut(marker.after_offset..work.text.len());
            }
            let lead = work.text.len() - work.text.trim_start().len();
            let trimmed = work.text.trim();
            if trimmed.is_empty() {
                // A blank line forces blank-line printing and starts a new paragraph here (`parse.go:722-725`).
                force_blank_between = true;
                flush(self, current, &mut items, &mut chunk);
                continue;
            }
            chunk.push(work.cut(lead..lead + trimmed.len()));
        }
        flush(self, current, &mut items, &mut chunk);

        RawBlock::List { force_blank_before, force_blank_between, items }
    }

    /// Parses explicit links `[Text]` and doc links `[Name]` in `placed_text`.
    /// This function ports `parseDoc.parseLinkedText` in `go/doc/comment/parse.go:784-831`.
    /// Unlike the Go function, it clears the key at a `[`.
    fn parse_linked_text(&mut self, placed_text: &PlacedText) -> Vec<TextNode> {
        let mut out = Vec::new();
        let mut wrote = 0usize;
        let text = placed_text.text.as_str();

        let mut start: Option<usize> = None;
        let mut buf: Vec<u8> = Vec::new();
        // The page "Go Doc Comments" says that a link starts at the right-most `[` before its `]`, so `[Link]` is the
        // link in `[Text [Link]`.
        // `parseDoc.parseLinkedText` of go1.27.4 (`parse.go:802-803`) moves `start` on `[` and retains `buf`, so its
        // key is `"Text Link"` there instead of `"Link"`.
        // The reader follows the page, so `[` clears `buf`.
        for (i, mut c) in text.bytes().enumerate() {
            // Link lookup folds newlines and tabs into spaces (`go/doc/comment/parse.go:798-800`).
            if c == b'\n' || c == b'\t' {
                c = b' ';
            }
            match c {
                b'[' => {
                    start = Some(i);
                    buf.clear();
                }
                b']' => {
                    if let Some(s) = start {
                        let key = String::from_utf8_lossy(&buf);
                        // Check defined links before doc links (`go/doc/comment/parse.go:806-819`).
                        if let Some(&def_index) = self.links.get(key.as_ref()) {
                            self.link_defs[def_index].used = true;
                            if wrote < s {
                                parse_text(&mut out, &placed_text.slice(wrote..s), true);
                            }
                            let mut inner = Vec::new();
                            parse_text(&mut inner, &placed_text.slice(s + 1..i), false);
                            out.push(TextNode::Link {
                                auto: false,
                                open: placed_text.slice(s..s + 1),
                                text: inner,
                                close: placed_text.slice(i..i + 1),
                                url: self.link_defs[def_index].url.clone(),
                            });
                            wrote = i + 1;
                        } else if let Some(target) = self.doc_link(&text[s + 1..i], &text[..s], &text[i + 1..]) {
                            if wrote < s {
                                parse_text(&mut out, &placed_text.slice(wrote..s), true);
                            }
                            out.push(TextNode::DocLink {
                                open: placed_text.slice(s..s + 1),
                                text: placed_text.slice(s + 1..i),
                                close: placed_text.slice(i..i + 1),
                                import_path: target.import_path,
                                recv: target.recv,
                                name: target.name,
                            });
                            wrote = i + 1;
                        }
                    }
                    start = None;
                    buf.clear();
                }
                _ => {}
            }
            if let Some(s) = start
                && i != s
            {
                buf.push(c);
            }
        }
        if wrote < text.len() {
            parse_text(&mut out, &placed_text.slice(wrote..text.len()), true);
        }
        out
    }

    /// Parses `text` inside `[` and `]` as a doc link when punctuation, space, or a line edge surrounds the brackets.
    /// Boundary checks prevent matching maps, generics, and array types like `map[ast.Expr]TypeAndValue`.
    /// Every `[Name]` and `[Recv.Name]` counts as declared (`LookupSym` always returns true).
    /// The reader has one file and not the package, so it cannot know the names that the package declares.
    /// A link that the tool cannot resolve has the same kind as one that it resolves (`doc_comments/README.md`,
    /// Rendering).
    /// This function ports `parseDoc.docLink` in `go/doc/comment/parse.go:839-873`.
    fn doc_link(&self, mut text: &str, before: &str, after: &str) -> Option<DocLinkTarget> {
        if let Some(r) = before.chars().next_back()
            && !is_unicode_punct(r)
            && !matches!(r, ' ' | '\t' | '\n')
        {
            return None;
        }
        if let Some(r) = after.chars().next()
            && !is_unicode_punct(r)
            && !matches!(r, ' ' | '\t' | '\n')
        {
            return None;
        }
        // Stripping `*` before `split_doc_name` (`go/doc/comment/parse.go:852`) allows `[*io]` to match `pkg = "io"`.
        // Rejecting empty `pkg` and `name` matches `lookupSym("", "") == false` (`go/doc/doc.go:316-321`).
        text = text.strip_prefix('*').unwrap_or(text);
        let (mut pkg, name, ok) = split_doc_name(text);
        let mut recv = "";
        if ok {
            (pkg, recv, _) = split_doc_name(pkg);
        }
        let import_path = if !pkg.is_empty() {
            self.lookup_pkg(pkg)?.to_string()
        } else if !name.is_empty() {
            String::new()
        } else {
            return None;
        };
        Some(DocLinkTarget { import_path, recv: recv.to_string(), name: name.to_string() })
    }
}

/// Parses the lines of a Go comment group, which still have their shared indent, into a `Doc`.
/// This function ports `Parser.Parse` in `go/doc/comment/parse.go`.
pub(super) fn parse(raw_lines: Vec<GroupLine>, package_lookup: Option<&PackageLookup>) -> Doc {
    let lines = unindent(raw_lines);
    let mut d = ParseDoc { package_lookup, links: HashMap::new(), link_defs: Vec::new() };

    // The first pass breaks the lines into block structure and collects known link definitions (`parse.go:297-298`).
    let line_texts: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
    let spans = parse_spans(&line_texts);
    let mut raw_blocks = Vec::with_capacity(spans.len());
    let mut prev_end = 0usize;
    for s in spans {
        let block = match s.kind {
            SpanKind::List => Some(d.list(&lines[s.start..s.end], prev_end < s.start)),
            SpanKind::Code => Some(ParseDoc::code(&lines[s.start..s.end])),
            SpanKind::OldHeading => Some(ParseDoc::old_heading(&lines[s.start])),
            SpanKind::Heading => Some(ParseDoc::heading(&lines[s.start])),
            SpanKind::Para => d.paragraph(&lines[s.start..s.end]).map(RawBlock::Paragraph),
        };
        if let Some(b) = block {
            raw_blocks.push(b);
        }
        prev_end = s.end;
    }

    // Once the first pass collects all definitions, the second pass interprets links in text blocks (`parse.go:322`).
    let mut content = Vec::with_capacity(raw_blocks.len());
    for block in raw_blocks {
        match block {
            RawBlock::Heading { prefix, text } => {
                // The parser reads no link and no URL in a heading.
                content.push(DocBlock::Heading { prefix, text: vec![TextNode::Plain(text)] });
            }
            RawBlock::Paragraph(text) => {
                content.push(DocBlock::Paragraph(d.parse_linked_text(&text)));
            }
            RawBlock::List { force_blank_before, force_blank_between, items } => {
                let items = items
                    .into_iter()
                    .map(|item| ListItem {
                        number: item.number,
                        marker_prefix: item.marker_prefix,
                        content: item.content.iter().map(|para| d.parse_linked_text(para)).collect(),
                    })
                    .collect();
                content.push(DocBlock::List { force_blank_before, force_blank_between, items });
            }
            RawBlock::Code {
                line_numbers,
                #[cfg(test)]
                text,
            } => content.push(DocBlock::Code {
                line_numbers,
                #[cfg(test)]
                text,
            }),
        }
    }

    Doc { content, links: d.link_defs }
}

/// Splits unindented `lines` into spans of code, lists, headings, and paragraphs.
/// This function ports `parseSpans` in `go/doc/comment/parse.go:360-494`.
fn parse_spans(lines: &[&str]) -> Vec<Span> {
    let mut spans = Vec::new();
    // A line can run at most twice: once unindented and once forced indented (`parse.go:363-370`).
    // If recovery logic loops without progress, the watchdog stops infinite loops.
    let mut watchdog = 2 * lines.len();
    let mut i = 0usize;
    let mut force_indent = 0usize;

    loop {
        while i < lines.len() && lines[i].is_empty() {
            i += 1;
        }
        if i >= lines.len() {
            break;
        }
        if watchdog == 0 {
            break;
        }
        watchdog -= 1;

        let start = i;
        let mut end;
        let kind = if i < force_indent || indented(lines[i]) {
            // For a heuristically unindented list, accept unindented list items only up to the first blank line.
            // Disabling at blank lines limits the heuristic to non-gofmt sections (`parse.go:393-396`).
            let mut unindented_list_ok = is_list(lines[i]) && i < force_indent;
            i += 1;
            while i < lines.len()
                && (lines[i].is_empty()
                    || i < force_indent
                    || indented(lines[i])
                    || (unindented_list_ok && is_list(lines[i])))
            {
                if lines[i].is_empty() {
                    unindented_list_ok = false;
                }
                i += 1;
            }

            end = i;
            while end > start && lines[end - 1].is_empty() {
                end -= 1;
            }

            // Absorb one unindented closing brace (`parse.go:412-427`) to catch pasted blocks whose `}` lost indent.
            // This never triggers on gofmt comments because a blank line or comment end follows the block.
            if end < lines.len() && lines[end].starts_with('}') {
                end += 1;
            }

            if is_list(lines[start]) { SpanKind::List } else { SpanKind::Code }
        } else {
            i += 1;
            while i < lines.len() && !lines[i].is_empty() && !indented(lines[i]) {
                i += 1;
            }
            end = i;

            // Recover misindented lists or code headers followed by an indented non-list line (`parse.go:442-450`).
            // This never triggers on gofmt comments because gofmt places a blank line before code blocks.
            if i < lines.len() && !lines[i].is_empty() && !is_list(lines[i]) {
                if is_list(lines[i - 1]) {
                    // Pull trailing unindented list items into the forced-indented list (`parse.go:454-457`).
                    force_indent = end;
                    end -= 1;
                    while end > start && is_list(lines[end - 1]) {
                        end -= 1;
                    }
                } else if lines[i - 1].ends_with('{') || lines[i - 1].ends_with('\\') {
                    // Force-indent one `{` or `\` line as the start of a code block (`parse.go:465-469`).
                    force_indent = end;
                    end -= 1;
                }

                if start == end && force_indent > start {
                    i = start;
                    continue;
                }
            }

            if end - start == 1 && is_heading(lines[start]) {
                SpanKind::Heading
            } else if end - start == 1 && is_old_heading(lines[start], lines, start) {
                SpanKind::OldHeading
            } else {
                SpanKind::Para
            }
        };

        spans.push(Span { start, end, kind });
        i = end;
    }

    spans
}

/// Reports whether `line` starts with a leading space or tab.
/// This function ports `indented` in `go/doc/comment/parse.go`.
fn indented(line: &str) -> bool {
    line.starts_with([' ', '\t'])
}

/// Removes any common space and tab prefix from `lines` and converts whitespace-only lines into blank lines.
/// This function ports `unindent` in `go/doc/comment/parse.go:506-541`.
fn unindent(mut lines: Vec<GroupLine>) -> Vec<GroupLine> {
    // Trim leading and trailing blank lines before measuring shared indent (`parse.go:507-513`).
    let mut start = 0;
    while start < lines.len() && is_blank(&lines[start].text) {
        start += 1;
    }
    let mut end = lines.len();
    while end > start && is_blank(&lines[end - 1].text) {
        end -= 1;
    }
    lines.drain(end..);
    lines.drain(..start);
    if lines.is_empty() {
        return lines;
    }

    // Only blanks form a shared indent (`leadingSpace`, `go/doc/comment/parse.go:558-564`).
    // Unicode space lines still clear to empty (`strings.TrimSpace`, `go/doc/comment/parse.go:529`).
    let mut prefix = leading_space(&lines[0].text).to_string();
    for line in &lines[1..] {
        if !is_blank(&line.text) {
            let common = common_prefix(&prefix, leading_space(&line.text)).len();
            prefix.truncate(common);
        }
    }

    for line in &mut lines {
        if line.text.starts_with(&prefix) {
            *line = line.cut(prefix.len()..line.text.len());
        }
        if line.text.trim().is_empty() {
            *line = line.cut(0..0);
        }
    }

    // Whitespace-only lines pass `is_blank` above and become empty at `trim()`, so `parse.go:533-539` trims ends again.
    let mut out_start = 0;
    while out_start < lines.len() && lines[out_start].text.is_empty() {
        out_start += 1;
    }
    let mut out_end = lines.len();
    while out_end > out_start && lines[out_end - 1].text.is_empty() {
        out_end -= 1;
    }
    lines.drain(out_end..);
    lines.drain(..out_start);
    lines
}

/// Reports whether `s` is a blank line.
/// This function ports `isBlank` in `go/doc/comment/parse.go`.
fn is_blank(s: &str) -> bool {
    s.is_empty() || s == "\n"
}

/// Returns the longest common byte prefix of `a` and `b`.
/// This function ports `commonPrefix` in `go/doc/comment/parse.go`.
fn common_prefix<'a>(a: &'a str, b: &str) -> &'a str {
    let common = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
    &a[..common]
}

/// Returns the longest prefix of `s` consisting of ASCII blanks.
/// This function ports `leadingSpace` in `go/doc/comment/parse.go`.
fn leading_space(s: &str) -> &str {
    let count = s.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
    &s[..count]
}

/// Reports whether `line` (`all[off]`) is a pre-Go-1.19 implicit section heading.
/// This function ports `isOldHeading` in `go/doc/comment/parse.go:568-615`.
fn is_old_heading(line: &str, all: &[&str], off: usize) -> bool {
    if off == 0
        || !all[off - 1].is_empty()
        || off + 2 >= all.len()
        || !all[off + 1].is_empty()
        || !leading_space(all[off + 2]).is_empty()
    {
        return false;
    }

    let line = line.trim();
    let Some(first) = line.chars().next() else {
        return false;
    };
    if !is_unicode_letter(first) || !is_unicode_upper(first) {
        return false;
    }
    let Some(last) = line.chars().next_back() else {
        return false;
    };
    if !is_unicode_letter_or_digit(last) {
        return false;
    }
    // This check allows `(`, `)`, and `,` (`parse.go:587-590`).
    if line.contains([
        ';', ':', '!', '?', '+', '*', '/', '=', '[', ']', '{', '}', '_', '^', '°', '&', '§', '~', '%', '#', '@', '<',
        '"', '>', '\\',
    ]) {
        return false;
    }
    // Allow `'` for possessive `'s` only (`parse.go:592-601`).
    for (at, _) in line.match_indices('\'') {
        let rest = &line[at + 1..];
        if rest != "s" && !rest.starts_with("s ") {
            return false;
        }
    }
    for (at, _) in line.match_indices('.') {
        let rest = &line[at + 1..];
        if rest.is_empty() || rest.starts_with(' ') {
            return false;
        }
    }
    true
}

/// Reports whether `line` is a `# ` heading.
/// This function ports `isHeading` in `go/doc/comment/parse.go`.
fn is_heading(line: &str) -> bool {
    let bytes = line.as_bytes();
    bytes.len() >= 2 && bytes[0] == b'#' && matches!(bytes[1], b' ' | b'\t') && line.trim() != "#"
}

/// Parses a single link definition line `[text]: url`.
/// This function ports `parseLink` in `go/doc/comment/parse.go`.
fn parse_link(line: &str) -> Option<LinkDef> {
    if !line.starts_with('[') {
        return None;
    }
    let i = line.find("]:")?;
    let bytes = line.as_bytes();
    if i + 3 >= bytes.len() || !matches!(bytes[i + 2], b' ' | b'\t') {
        return None;
    }
    let text = &line[1..i];
    let url = line[i + 3..].trim();
    let j = url.find("://")?;
    if !is_scheme(&url[..j]) {
        return None;
    }
    // Definitions accept any characters after `scheme://`, unlike `auto_url` (`parse.go:687-691`).
    Some(LinkDef { text: text.to_string(), url: url.to_string(), used: false })
}

/// Parses `line` as beginning with a list marker, returning its number digits and the offset after the marker.
/// `num` is `""` for a bullet list and decimal digits for a numbered list.
/// This function ports `listMarker` in `go/doc/comment/parse.go`.
fn list_marker(line: &str) -> Option<ListMarker<'_>> {
    let lead = line.len() - line.trim_start().len();
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let first = trimmed.chars().next()?;
    let (num, marker_len) = if matches!(first, '•' | '*' | '+' | '-') {
        ("", first.len_utf8())
    } else if first.is_ascii_digit() {
        let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
        if !matches!(trimmed.as_bytes().get(digits), Some(b'.' | b')')) {
            return None;
        }
        (&trimmed[..digits], digits + 1)
    } else {
        return None;
    };
    let rest = &trimmed[marker_len..];
    if !indented(rest) || rest.trim().is_empty() {
        return None;
    }
    Some(ListMarker { num, after_offset: lead + marker_len })
}

/// Reports whether `line` starts with a list marker after any indentation.
/// The caller checks indentation on `line` (`go/doc/comment/parse.go:766-768`).
/// This function ports `isList` in `go/doc/comment/parse.go:769-772`.
fn is_list(line: &str) -> bool {
    list_marker(line).is_some()
}

/// Splits `text` at its last `.` when the suffix is a capitalized Go identifier.
/// This function ports `splitDocName` in `go/doc/comment/parse.go`.
fn split_doc_name(text: &str) -> (&str, &str, bool) {
    let dot = text.rfind('.');
    let name = dot.map_or(text, |i| &text[i + 1..]);
    if !is_name(name) {
        return (text, "", false);
    }
    let before = dot.map_or("", |i| &text[..i]);
    (before, name, true)
}

/// Parses plain text without explicit `[...]` links, recognizing automatic URLs when `auto_link` is true.
/// The page "Go Doc Comments" reads a pair of backticks as a left quotation mark (Paragraphs).
/// It reads a pair of single quotation marks as a right quotation mark.
/// `parseText` of go1.27.4 replaces them.
/// The reader retains the bytes as written, because it rewrites no text of the author.
/// The italicizing that `Words` causes is off too.
/// This function ports `parseDoc.parseText` in `go/doc/comment/parse.go`.
fn parse_text(out: &mut Vec<TextNode>, placed_text: &PlacedText, auto_link: bool) {
    if !auto_link {
        if !placed_text.text.is_empty() {
            out.push(TextNode::Plain(placed_text.clone()));
        }
        return;
    }

    let s = placed_text.text.as_str();
    let mut wrote = 0usize;
    let mut i = 0usize;
    while i < s.len() {
        let t = &s[i..];
        if let Some(url) = auto_url(t) {
            if wrote < i {
                out.push(TextNode::Plain(placed_text.slice(wrote..i)));
            }
            let slice = placed_text.slice(i..i + url.len());
            out.push(TextNode::Link {
                auto: true,
                open: PlacedText::default(),
                text: vec![TextNode::Plain(slice)],
                close: PlacedText::default(),
                url: url.to_string(),
            });
            i += url.len();
            wrote = i;
            continue;
        }
        // Scan identifiers even when `Words` is empty (`go/doc/comment/parse.go:925-930`).
        // This allows the loop to advance past `foo_http` in `foo_http://b` instead of matching `http://b`.
        if let Some(id) = ident(t) {
            i += id.len();
            continue;
        }
        let step = t.chars().next().map_or(1, char::len_utf8);
        i += step;
    }
    if wrote < s.len() {
        out.push(TextNode::Plain(placed_text.slice(wrote..s.len())));
    }
}

/// Checks whether `s` begins with an auto-linked URL and returns the matched prefix.
/// The function assumes that the caller advances by the byte length of that prefix (`parse.go:969-973`).
/// This function ports `autoURL` in `go/doc/comment/parse.go:974-1054`.
fn auto_url(s: &str) -> Option<&str> {
    // Check `:` at offsets 3..=6 as a fast filter, since the shortest URL (`ftp://x`) is 7 bytes (`parse.go:975-992`).
    let bytes = s.as_bytes();
    if bytes.len() < 7 {
        return None;
    }
    let mut i = if bytes[3] == b':' {
        3
    } else if bytes[4] == b':' {
        4
    } else if bytes[5] == b':' {
        5
    } else if bytes[6] == b':' {
        6
    } else {
        return None;
    };
    if i + 3 > bytes.len() || &bytes[i..i + 3] != b"://" {
        return None;
    }
    if !is_scheme(&s[..i]) {
        return None;
    }

    i += 3;
    if i >= bytes.len() || !is_host(bytes[i]) || is_punct(bytes[i]) {
        return None;
    }
    i += 1;
    let mut end = i;
    while i < bytes.len() && is_host(bytes[i]) {
        if !is_punct(bytes[i]) {
            end = i + 1;
        }
        i += 1;
    }
    i = end;

    // Allow `.,:;?!` inside the path but not at the end to spare sentence punctuation (`parse.go:1023-1024`).
    let mut stk: Vec<u8> = Vec::new();
    while i < bytes.len() {
        if is_punct(bytes[i]) {
            i += 1;
            continue;
        }
        if !is_path(bytes[i]) {
            break;
        }
        match bytes[i] {
            b'(' => stk.push(b')'),
            b'{' => stk.push(b'}'),
            b'[' => stk.push(b']'),
            b')' | b'}' | b']' => {
                if stk.last().copied() != Some(bytes[i]) {
                    break;
                }
                stk.pop();
            }
            _ => {}
        }
        if stk.is_empty() {
            end = i + 1;
        }
        i += 1;
    }

    Some(&s[..end])
}

/// Reports whether `s` is one of the seven URL schemes recognized by `go/doc/comment`.
/// Schemes outside length 3..=6 also require updating the fast check in `auto_url` (`parse.go:1056-1058`).
/// This function ports `isScheme` in `go/doc/comment/parse.go:1059-1071`.
fn is_scheme(s: &str) -> bool {
    matches!(s, "file" | "ftp" | "gopher" | "http" | "https" | "mailto" | "nntp")
}

/// Reports whether `c` is a byte allowed in a URL host.
/// This function ports `isHost` in `go/doc/comment/parse.go`.
fn is_host(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'@' | b'-' | b'.' | b'[' | b']' | b':')
}

/// Reports whether `c` is punctuation that can appear inside a URL path but not at its end.
/// This function ports `isPunct` in `go/doc/comment/parse.go`.
fn is_punct(c: u8) -> bool {
    matches!(c, b'.' | b',' | b':' | b';' | b'?' | b'!')
}

/// Reports whether `c` is a non-punctuation URL path byte.
/// This function ports `isPath` in `go/doc/comment/parse.go`.
fn is_path(c: u8) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(
            c,
            b'$' | b'\''
                | b'('
                | b')'
                | b'*'
                | b'+'
                | b'&'
                | b'#'
                | b'='
                | b'@'
                | b'~'
                | b'_'
                | b'/'
                | b'-'
                | b'['
                | b']'
                | b'{'
                | b'}'
                | b'%'
        )
}

/// Reports whether `s` is a capitalized Go identifier.
/// This function ports `isName` in `go/doc/comment/parse.go`.
fn is_name(s: &str) -> bool {
    let Some(t) = ident(s) else {
        return false;
    };
    if t != s {
        return false;
    }
    s.chars().next().is_some_and(is_unicode_upper)
}

/// Returns the Go identifier prefix of `s` when one starts `s`.
/// Non-ASCII letters match, but non-ASCII digits do not match (`go/doc/comment/parse.go:1164-1183`).
/// This function ports `ident` in `go/doc/comment/parse.go`.
fn ident(s: &str) -> Option<&str> {
    let bytes = s.as_bytes();
    let mut n = 0usize;
    while n < bytes.len() {
        let b = bytes[n];
        if b < 0x80 {
            if is_ident_ascii(b) && (n > 0 || !b.is_ascii_digit()) {
                n += 1;
                continue;
            }
            break;
        }
        let Some(ch) = s[n..].chars().next() else {
            break;
        };
        if is_unicode_letter(ch) {
            n += ch.len_utf8();
            continue;
        }
        break;
    }
    (n > 0).then(|| &s[..n])
}

/// Reports whether `c` is an ASCII identifier byte.
/// This function ports `isIdentASCII` in `go/doc/comment/parse.go`.
fn is_ident_ascii(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// Reports whether `path` is a valid Go import path.
/// This function ports `validImportPath` in `go/doc/comment/parse.go:1203-1229`.
/// The Go function is a light adaptation of `golang.org/x/mod/module.CheckImportPath` (`parse.go:1201-1202`).
fn valid_import_path(path: &str) -> bool {
    if path.is_empty() || path.starts_with('-') || path.contains("//") || path.ends_with('/') {
        return false;
    }
    let mut elem_start = 0usize;
    for (i, ch) in path.char_indices() {
        if ch == '/' {
            if !valid_import_path_elem(&path[elem_start..i]) {
                return false;
            }
            elem_start = i + 1;
        }
    }
    valid_import_path_elem(&path[elem_start..])
}

/// Reports whether `elem` is a valid element of a Go import path.
/// This function ports `validImportPathElem` in `go/doc/comment/parse.go`.
fn valid_import_path_elem(elem: &str) -> bool {
    if elem.is_empty() || elem.starts_with('.') || elem.ends_with('.') {
        return false;
    }
    elem.bytes().all(import_path_ok)
}

/// Reports whether `c` is an allowed byte in a Go import path element.
/// This function ports `importPathOK` in `go/doc/comment/parse.go`.
fn import_path_ok(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.' | b'~' | b'_' | b'+')
}
