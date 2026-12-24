// SPDX-License-Identifier: MIT
//! This module ports the inline parser `Inliner` of `docutils/parsers/rst/states.py` (docutils 0.23.1).
//!
//! The inliner accepts the text of a block with its backslashes converted into nulls.
//! It finds the inline constructs one after the other: it searches `initial`, and the construct that starts at the
//! match decides what ends it.
//! docutils produces nodes, and the reader assigns the kind of each byte of the text instead.
//! The words that the node shows are `Prose`, a literal or a code role is `Masked`, and the rest of the syntax is
//! `Dropped`.
//! The text that no construct consumes is `Prose`, except for the URLs and email addresses in it.
//! docutils searches that text for them (`implicit_inline`), and the reader marks each one as `Masked`.
//! Sphinx 9.2.0 sets `pep_references` and `rfc_references` to `None`, so `implicit_inline` finds no PEP or RFC.

use std::sync::LazyLock;

use fancy_regex::{Captures, Regex};

use super::punctuation_chars::{CLOSERS, CLOSING_DELIMITERS, DELIMITERS, OPENERS, match_chars};
use super::roles::{self, DefaultRole, RoleKind};
use crate::parse::ir::blocks::{Kind, Run, push, push_literal};
use crate::parse::ir::units::bare_autolinks;
use crate::parse::pytext::{Cell, Line, Tab, rstrip};

/// This is the text of a block, with the cell of each of its bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Text {
    pub(super) s: String,
    pub(super) cells: Vec<Cell>,
}

impl Text {
    /// Returns the lines joined with a line feed, as `'\n'.join(lines)` does.
    /// The line feed has no place.
    pub(crate) fn join(lines: &[Line]) -> Self {
        let mut text = Self::default();
        for (index, line) in lines.iter().enumerate() {
            if index > 0 {
                text.s.push('\n');
                text.cells.push(Cell { place: None, tab: Tab::None });
            }
            text.s.push_str(&line.text);
            text.cells.extend_from_slice(&line.cells);
        }
        text
    }

    /// Returns the part of the text from byte `from` to byte `to`.
    pub(super) fn slice(&self, from: usize, to: usize) -> Self {
        let to = to.min(self.s.len());
        let from = from.min(to);
        Self { s: self.s[from..to].to_string(), cells: self.cells[from..to].to_vec() }
    }

    /// Returns the text without its whitespace at the end, as `rstrip()` does.
    pub(super) fn rstrip(&self) -> Self {
        self.slice(0, rstrip(&self.s).len())
    }

    /// Returns the text with each backslash replaced by a null, as `escape2null` of `docutils/utils/__init__.py` does.
    /// The null replaces the backslash, and the character after it stays.
    pub(super) fn escape2null(&self) -> Self {
        let mut s = String::with_capacity(self.s.len());
        let mut chars = self.s.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                s.push('\0');
                if let Some(next) = chars.next() {
                    s.push(next);
                }
            } else {
                s.push(ch);
            }
        }
        Self { s, cells: self.cells.clone() }
    }
}

/// This is what the inliner found in a range of the text: its kind, and the byte range.
#[derive(Clone, Copy, Debug)]
struct Item {
    kind: Kind,
    from: usize,
    to: usize,
    /// This flag indicates whether the backslashes of a `Masked` item mean nothing.
    /// The inline literal, the name of a substitution and the target of a reference are such items.
    /// The function of a role removes the escapes from its text with `unescape`.
    /// So the item of such a text is not verbatim.
    verbatim: bool,
    /// This flag indicates whether the item is text that no construct consumed.
    /// `Inliner.parse` passes such an item to `implicit_inline`.
    /// A construct that produces no node, such as a start-string in quotation marks, leaves its text to the text after
    /// it.
    implicit: bool,
    /// This flag is true for the text of an emphasis or a strong.
    /// If the text of the default role is prose, the flag is also true for an interpreted text without a role.
    is_replaceable: bool,
}

/// This struct contains the patterns of the inliner, which `Inliner.init_customizations` compiles.
struct Patterns {
    initial: Regex,
    emphasis: Regex,
    strong: Regex,
    interpreted_or_phrase_ref: Regex,
    embedded_link: Regex,
    literal: Regex,
    target: Regex,
    substitution_ref: Regex,
    uri: Regex,
}

/// This constant defines the whitespace that `\s` matches in Python, for use inside a class: the `White_Space` property
/// and `\x1c` to `\x1f`.
const SPACE: &str = r"\s\x1c-\x1f";

#[expect(clippy::expect_used, reason = "compiled once from a static pattern that the tests check")]
fn compile(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid static fancy-regex")
}

/// These are the compiled patterns.
/// Each one is `Inliner.init_customizations` with the default settings.
/// Those settings disable `character_level_inline_markup`.
/// Python writes `\w` for a letter or a digit, and the class `[\p{L}\p{N}_]` matches the characters that `str.isalnum`
/// accepts and the underscore.
static PATTERNS: LazyLock<Patterns> = LazyLock::new(|| {
    let non_whitespace_before = format!("(?<![{SPACE}])");
    let non_whitespace_escape_before = format!(r"(?<![{SPACE}\x00])");
    let non_unescaped_whitespace_escape_before = format!(r"(?<!(?<!\x00)[{SPACE}\x00])");
    let non_whitespace_after = format!("(?![{SPACE}])");
    let simplename = r"(?:(?!_)[\p{L}\p{N}_])+(?:[-._+:](?:(?!_)[\p{L}\p{N}_])+)*";
    let start_string_prefix = format!("(^|(?<=[{SPACE}]|[{OPENERS}{DELIMITERS}]))");
    let end_string_suffix = format!(r"($|(?=[{SPACE}]|[\x00{CLOSING_DELIMITERS}{DELIMITERS}{CLOSERS}]))");
    let start = format!(r"(?P<start>\*\*|\*(?!\*)|``|_`|\|(?!\|)){non_whitespace_after}");
    let whole = format!(
        r"(?P<whole>(?P<refname>{simplename})(?P<refend>__?)|\[(?P<footnotelabel>[0-9]+|\#({simplename})?|\*|(?P<citationlabel>{simplename}))(?P<fnend>\]_)){end_string_suffix}"
    );
    let backquote = format!(r"(?P<role>(:{simplename}:)?)(?P<backquote>`(?!`)){non_whitespace_after}");
    // These are the URI characters of RFC 2396 and RFC 2732, and the null allows a backslash escape in a URI.
    let uric = r"[-_.!~*'()\[\];/:@&=+$,%a-zA-Z0-9\x00]";
    // This pattern matches the last character of a URI: `uric` without punctuation, or any `uric` before a `>`.
    let uri_end = format!(r"(?:[_~*/=+a-zA-Z0-9]|{uric}(?=[>]))");
    let emailc = r"[-_!~*'{{|}}/#?^`&=+$%a-zA-Z0-9\x00]";
    let email = format!(r"{emailc}+(?:\.{emailc}+)*(?<!\x00)@{emailc}+(?:\.{emailc}*)*{uri_end}");
    let uri = format!(
        r"{start_string_prefix}(?P<whole>(?P<absolute>(?P<scheme>[a-zA-Z][a-zA-Z0-9.+-]*):((//?)?{uric}*{uri_end})(\?{uric}*{uri_end})?(\#{uric}*{uri_end})?)|(?P<email>{email})){end_string_suffix}"
    );
    Patterns {
        initial: compile(&format!("{start_string_prefix}(?P<initial_inline>{start}|{whole}|{backquote})")),
        emphasis: compile(&format!(r"{non_whitespace_escape_before}(\*){end_string_suffix}")),
        strong: compile(&format!(r"{non_whitespace_escape_before}(\*\*){end_string_suffix}")),
        interpreted_or_phrase_ref: compile(&format!(
            r"{non_unescaped_whitespace_escape_before}(`(?P<suffix>(?P<role>:{simplename}:)?(?P<refend>__?)?)){end_string_suffix}"
        )),
        embedded_link: compile(&format!(
            r"((?:[ \n]+|^)<{non_whitespace_after}(([^<>]|\x00[<>])+){non_whitespace_escape_before}>)$"
        )),
        literal: compile(&format!(r"{non_whitespace_before}(``){end_string_suffix}")),
        target: compile(&format!(r"{non_whitespace_escape_before}(`){end_string_suffix}")),
        substitution_ref: compile(&format!(r"{non_whitespace_escape_before}(\|_{{0,2}}){end_string_suffix}")),
        uri: compile(&uri),
    }
});

/// Returns the runs of the inline text `text`, which `Inliner.parse` reads from `states.py`.
/// `text` contains the backslashes of the source, and the result contains a run for each part with one kind.
/// `RSTState.inline_text` calls this for the text of a paragraph, a title, a term and the other places of text.
/// `default` says what text in one pair of backquotes with no role is.
pub(crate) fn parse(text: &Text, default: &DefaultRole) -> Vec<Run> {
    let base = text.escape2null();
    let items = Inliner { base: &base.s, default }.parse();
    emit(&base, &items)
}

/// Returns the runs of `text`, which docutils or Sphinx uses as written, such as the value of the option `alt`.
pub(super) fn literal_runs(text: &Text) -> Vec<Run> {
    emit(text, &mask_unlinked(&text.s, vec![node_text(0, text.s.len())]))
}

struct Inliner<'a> {
    base: &'a str,
    default: &'a DefaultRole,
}

/// This is the result of the method of a construct.
/// It contains the items that the construct produces, and the offset in `base` where the search continues.
struct Found {
    items: Vec<Item>,
    next: usize,
}

impl Inliner<'_> {
    /// Ports `Inliner.parse` (`parsers/rst/states.py`, line 725).
    /// The loop searches `initial` in what remains, and the method of the construct says what it consumes.
    /// `Inliner.parse` retains the text before a match that produced no node, and joins it to the text that follows.
    /// Here that text is `Prose` as the rest is.
    fn parse(&self) -> Vec<Item> {
        let patterns = &*PATTERNS;
        let mut items = Vec::new();
        let mut lo = 0;
        while lo < self.base.len() {
            let remaining = &self.base[lo..];
            let Ok(Some(caps)) = patterns.initial.captures(remaining) else {
                break;
            };
            let key = ["start", "backquote", "refend", "fnend"]
                .iter()
                .find_map(|name| caps.name(name).map(|found| found.as_str()).filter(|text| !text.is_empty()))
                .unwrap_or("");
            let found = match key {
                "*" => self.inline_obj(&caps, lo, &patterns.emphasis, Shape::Emphasis),
                "**" => self.inline_obj(&caps, lo, &patterns.strong, Shape::Emphasis),
                "`" => self.interpreted_or_phrase_ref(&caps, lo),
                "``" => self.inline_obj(&caps, lo, &patterns.literal, Shape::Literal),
                "_`" => self.inline_obj(&caps, lo, &patterns.target, Shape::Target),
                "]_" => self.footnote_reference(&caps, lo),
                "|" => self.inline_obj(&caps, lo, &patterns.substitution_ref, Shape::Substitution),
                "_" | "__" => self.reference(&caps, lo),
                // Every key that the pattern produces is above, so this arm ends the search.
                _ => break,
            };
            items.extend(found.items);
            lo = found.next;
        }
        if lo < self.base.len() {
            items.push(prose(lo, self.base.len()));
        }
        mask_unlinked(self.base, implicit_inline_items(self.base, items))
    }

    /// Ports `Inliner.quoted_start` (`parsers/rst/states.py`, line 803).
    /// A start-string between a pair of quotation marks or brackets, as in `"*"`, starts no inline markup.
    fn quoted_start(remaining: &str, caps: &Captures<'_, str>) -> bool {
        let Some(whole) = caps.get(0) else {
            return false;
        };
        if whole.start() == 0 {
            return false;
        }
        let Some(prestart) = remaining[..whole.start()].chars().next_back() else {
            return false;
        };
        let Some(poststart) = remaining[whole.end()..].chars().next() else {
            return true;
        };
        match_chars(prestart, poststart)
    }

    /// Ports `Inliner.inline_obj` (`parsers/rst/states.py`, line 821), with the code of `emphasis`, `strong`,
    /// `literal`, `inline_internal_target` and `substitution_reference` that creates the node.
    /// A start-string with no end-string is text, and so is one in quotation marks.
    /// `Inliner.inline_obj` produces a `problematic` node for the first and nothing for the second.
    /// `implicit_inline` reads the text before a `problematic` node and the text after it apart.
    fn inline_obj(&self, caps: &Captures<'_, str>, lo: usize, end_pattern: &Regex, shape: Shape) -> Found {
        let remaining = &self.base[lo..];
        let Some(start) = caps.name("start") else {
            return Found { items: Vec::new(), next: self.base.len() };
        };
        let (match_start, match_end) = (start.start(), start.end());
        if Self::quoted_start(remaining, caps) {
            return Found { items: vec![prose(lo, lo + match_end)], next: lo + match_end };
        }
        let problematic = Found {
            items: vec![prose(lo, lo + match_start), node_text(lo + match_start, lo + match_end)],
            next: lo + match_end,
        };
        let Ok(Some(end)) = end_pattern.captures(&remaining[match_end..]) else {
            return problematic;
        };
        let Some(group) = end.get(1).filter(|group| group.start() > 0) else {
            return problematic;
        };
        let text_start = lo + match_end;
        let text_end = text_start + group.start();
        let text_kind = match shape {
            Shape::Emphasis | Shape::Target => Kind::Prose,
            Shape::Literal | Shape::Substitution => Kind::Masked,
        };
        Found {
            items: vec![
                prose(lo, lo + match_start),
                markup(lo + match_start, text_start),
                Item {
                    kind: text_kind,
                    from: text_start,
                    to: text_end,
                    verbatim: text_kind == Kind::Masked,
                    implicit: false,
                    is_replaceable: matches!(shape, Shape::Emphasis),
                },
                markup(text_end, text_start + group.end()),
            ],
            next: text_start + group.end(),
        }
    }

    /// Ports `Inliner.interpreted_or_phrase_ref` (`parsers/rst/states.py`, line 862).
    /// A suffix role that ends with an underscore retains its last colon, because `endmatch.group('suffix')[1:-1]` cuts
    /// one character at each end (`states.py`, line 887).
    /// The original does that, and the reader does it too.
    fn interpreted_or_phrase_ref(&self, caps: &Captures<'_, str>, lo: usize) -> Found {
        let remaining = &self.base[lo..];
        let (Some(backquote), Some(role_group)) = (caps.name("backquote"), caps.name("role")) else {
            return Found { items: Vec::new(), next: self.base.len() };
        };
        let (match_start, match_end, role_start) = (backquote.start(), backquote.end(), role_group.start());
        let prefix_role = (!role_group.as_str().is_empty())
            .then(|| role_group.as_str().get(1..role_group.as_str().len() - 1).unwrap_or(""));
        // `Inliner.interpreted_or_phrase_ref` applies the test of quotation marks only when there is no role in front.
        if prefix_role.is_none() && Self::quoted_start(remaining, caps) {
            return Found { items: vec![prose(lo, lo + match_end)], next: lo + match_end };
        }
        // Without an end-string, the `problematic` node contains the backquote, and the role in front is text.
        let unended = Found {
            items: vec![prose(lo, lo + match_start), node_text(lo + match_start, lo + match_end)],
            next: lo + match_end,
        };
        let Ok(Some(end)) = PATTERNS.interpreted_or_phrase_ref.captures(&remaining[match_end..]) else {
            return unended;
        };
        let (Some(group), Some(whole_end)) = (end.get(1).filter(|group| group.start() > 0), end.get(0)) else {
            return unended;
        };
        let text_end = match_end + whole_end.end();
        let problematic = Found {
            items: vec![prose(lo, lo + role_start), node_text(lo + role_start, lo + text_end)],
            next: lo + text_end,
        };
        let mut role = prefix_role;
        if end.name("role").is_some_and(|found| !found.as_str().is_empty()) {
            if role.is_some() {
                return problematic;
            }
            // `Inliner.interpreted_or_phrase_ref` uses `endmatch.group('suffix')[1:-1]` as the role, so a suffix that
            // ends with an underscore retains its last colon.
            // The reader does the same, because the original does it.
            let suffix = end.name("suffix").map_or("", |found| found.as_str());
            role = Some(suffix.get(1..suffix.len().saturating_sub(1)).unwrap_or(""));
        }
        let escaped_start = match_end;
        let escaped_end = match_end + group.start();
        let raw_ends_with_underscore = remaining[match_start..text_end].ends_with('_');
        if raw_ends_with_underscore {
            if role.is_some() {
                return problematic;
            }
            return self.phrase_ref(lo, match_start, escaped_start, escaped_end, text_end);
        }
        let mut items = vec![prose(lo, lo + role_start)];
        if prefix_role.is_some() {
            items.push(markup(lo + role_start, lo + match_start));
        }
        items.push(markup(lo + match_start, lo + escaped_start));
        let escaped = &remaining[escaped_start..escaped_end];
        items.extend(Self::role_text(role, self.default, escaped, lo + escaped_start));
        items.push(markup(lo + escaped_end, lo + text_end));
        Found { items, next: lo + text_end }
    }

    /// Returns the items of the text of an interpreted role, from `escaped`, the text of the role that starts at `at`.
    /// It replaces the function that `Inliner.interpreted` obtains from the registry of roles.
    fn role_text(role: Option<&str>, default: &DefaultRole, escaped: &str, at: usize) -> Vec<Item> {
        let whole = |kind| {
            vec![Item {
                kind,
                from: at,
                to: at + escaped.len(),
                verbatim: false,
                implicit: false,
                is_replaceable: false,
            }]
        };
        let kind = roles::kind(role, default);
        match kind {
            RoleKind::Prose => {
                whole(Kind::Prose).into_iter().map(|item| Item { is_replaceable: role.is_none(), ..item }).collect()
            }
            RoleKind::Code => whole(Kind::Masked),
            RoleKind::Reference | RoleKind::Term => match roles::explicit_title(escaped) {
                Some(title) => vec![
                    Item {
                        kind: Kind::Prose,
                        from: at + title.start,
                        to: at + title.end,
                        verbatim: false,
                        implicit: false,
                        is_replaceable: false,
                    },
                    markup(at + title.end, at + escaped.len()),
                ],
                None if kind == RoleKind::Term => whole(Kind::Prose),
                None => whole(Kind::Masked),
            },
            RoleKind::Abbreviation => {
                let name = roles::abbreviation(escaped);
                vec![
                    markup(at, at + name.start),
                    Item {
                        kind: Kind::Prose,
                        from: at + name.start,
                        to: at + name.end,
                        verbatim: false,
                        implicit: false,
                        is_replaceable: false,
                    },
                    markup(at + name.end, at + escaped.len()),
                ]
            }
        }
    }

    /// Ports `Inliner.phrase_ref` (`parsers/rst/states.py`, line 914).
    /// That method handles a phrase reference, with or without an embedded target.
    fn phrase_ref(
        &self,
        lo: usize,
        match_start: usize,
        escaped_start: usize,
        escaped_end: usize,
        text_end: usize,
    ) -> Found {
        let remaining = &self.base[lo..];
        let escaped = &remaining[escaped_start..escaped_end];
        let mut items = vec![prose(lo, lo + match_start), markup(lo + match_start, lo + escaped_start)];
        if let Some(link) = PATTERNS.embedded_link.captures(escaped).ok().flatten() {
            let (Some(whole), Some(alias)) = (link.get(0), link.get(2)) else {
                return Found { items: Vec::new(), next: self.base.len() };
            };
            let base = lo + escaped_start;
            if whole.start() == 0 {
                // A reference with no text shows its target, so the reader marks the target as code.
                items.push(markup(base, base + alias.start()));
                items.push(Item {
                    kind: Kind::Masked,
                    from: base + alias.start(),
                    to: base + alias.end(),
                    verbatim: true,
                    implicit: false,
                    is_replaceable: false,
                });
                items.push(markup(base + alias.end(), lo + text_end));
            } else {
                items.push(Item {
                    kind: Kind::Prose,
                    from: base,
                    to: base + whole.start(),
                    verbatim: false,
                    implicit: false,
                    is_replaceable: false,
                });
                items.push(markup(base + whole.start(), lo + text_end));
            }
        } else {
            items.push(Item {
                kind: Kind::Prose,
                from: lo + escaped_start,
                to: lo + escaped_end,
                verbatim: false,
                implicit: false,
                is_replaceable: false,
            });
            items.push(markup(lo + escaped_end, lo + text_end));
        }
        Found { items, next: lo + text_end }
    }

    /// Ports `Inliner.footnote_reference` (`parsers/rst/states.py`, line 1047).
    /// `states.py` (line 1079) trims the whitespace only for a footnote, not for a citation.
    /// The reference is `Dropped`.
    /// `Inliner.footnote_reference` removes the whitespace before it from the text when `trim_footnote_reference_space`
    /// is true, which the HTML writers of docutils and Sphinx set.
    fn footnote_reference(&self, caps: &Captures<'_, str>, lo: usize) -> Found {
        let remaining = &self.base[lo..];
        let Some(whole) = caps.name("whole") else {
            return Found { items: Vec::new(), next: self.base.len() };
        };
        // Only the reference to a footnote consumes the whitespace before it: the branch of
        // `Inliner.footnote_reference` that creates a citation reference does not.
        let before = if caps.name("citationlabel").is_some() {
            whole.start()
        } else {
            rstrip(&remaining[..whole.start()]).len()
        };
        Found { items: vec![prose(lo, lo + before), markup(lo + before, lo + whole.end())], next: lo + whole.end() }
    }

    /// Ports `Inliner.reference` (`parsers/rst/states.py`, line 1082) and `Inliner.anonymous_reference`.
    fn reference(&self, caps: &Captures<'_, str>, lo: usize) -> Found {
        let (Some(name), Some(end), Some(whole)) = (caps.name("refname"), caps.name("refend"), caps.name("whole"))
        else {
            return Found { items: Vec::new(), next: self.base.len() };
        };
        Found {
            items: vec![
                prose(lo, lo + name.start()),
                Item {
                    kind: Kind::Prose,
                    from: lo + name.start(),
                    to: lo + name.end(),
                    verbatim: false,
                    implicit: false,
                    is_replaceable: false,
                },
                markup(lo + end.start(), lo + end.end()),
            ],
            next: lo + whole.end(),
        }
    }
}

/// This enum specifies which node a construct that `inline_obj` finds creates, which decides the kind of its text.
#[derive(Clone, Copy)]
enum Shape {
    /// For `emphasis` and `strong`, the text is words.
    Emphasis,
    /// For `literal`, the text is code.
    Literal,
    /// For `inline_internal_target`, the text is words.
    Target,
    /// For `substitution_reference`, the text is the name of a substitution, which the reader marks as code.
    Substitution,
}

/// Returns the text of a node that the inliner creates, which `implicit_inline` does not read.
fn node_text(from: usize, to: usize) -> Item {
    Item { kind: Kind::Prose, from, to, verbatim: false, implicit: false, is_replaceable: false }
}

/// Returns text that no construct consumed, which `implicit_inline` reads.
fn prose(from: usize, to: usize) -> Item {
    Item { kind: Kind::Prose, from, to, verbatim: false, implicit: true, is_replaceable: false }
}

fn markup(from: usize, to: usize) -> Item {
    Item { kind: Kind::Dropped, from, to, verbatim: false, implicit: false, is_replaceable: false }
}

/// This array lists the keys of `schemes` in `docutils/utils/urischemes.py` (docutils 0.23.1, public domain), in order.
/// `standalone_uri` links a URL only when its scheme is one of these.
const URI_SCHEMES: [&str; 108] = [
    "about",
    "acap",
    "addbook",
    "afp",
    "afs",
    "aim",
    "callto",
    "castanet",
    "chttp",
    "cid",
    "crid",
    "data",
    "dav",
    "dict",
    "dns",
    "eid",
    "fax",
    "feed",
    "file",
    "finger",
    "freenet",
    "ftp",
    "go",
    "gopher",
    "gsm-sms",
    "h323",
    "h324",
    "hdl",
    "hnews",
    "http",
    "https",
    "hydra",
    "iioploc",
    "ilu",
    "im",
    "imap",
    "info",
    "ior",
    "ipp",
    "irc",
    "iris.beep",
    "iseek",
    "jar",
    "javascript",
    "jdbc",
    "ldap",
    "lifn",
    "livescript",
    "lrq",
    "mailbox",
    "mailserver",
    "mailto",
    "md5",
    "mid",
    "mocha",
    "modem",
    "mtqp",
    "mupdate",
    "news",
    "nfs",
    "nntp",
    "opaquelocktoken",
    "phone",
    "pop",
    "pop3",
    "pres",
    "printer",
    "prospero",
    "rdar",
    "res",
    "rtsp",
    "rvp",
    "rwhois",
    "rx",
    "sdp",
    "service",
    "shttp",
    "sip",
    "sips",
    "smb",
    "snews",
    "snmp",
    "soap.beep",
    "soap.beeps",
    "ssh",
    "t120",
    "tag",
    "tcp",
    "tel",
    "telephone",
    "telnet",
    "tftp",
    "tip",
    "tn3270",
    "tv",
    "urn",
    "uuid",
    "vemmi",
    "videotex",
    "view-source",
    "wais",
    "whodp",
    "whois++",
    "x-man-page",
    "xmlrpc.beep",
    "xmlrpc.beeps",
    "z39.50r",
    "z39.50s",
];

/// Returns the byte range of the first standalone URI or email address of `text`, where `standalone_uri`
/// (`parsers/rst/states.py`, line 1102) links it.
/// It links a URI only when its scheme is in `URI_SCHEMES`, and an email address with no scheme always.
/// `implicit_inline` inspects the first match of `patterns.uri` only: when its scheme is none, it reads no later match.
fn standalone_uri(text: &str) -> Option<std::ops::Range<usize>> {
    let caps = PATTERNS.uri.captures(text).ok().flatten()?;
    let whole = caps.name("whole")?;
    let scheme_known = caps
        .name("scheme")
        .is_none_or(|scheme| URI_SCHEMES.binary_search(&scheme.as_str().to_ascii_lowercase().as_str()).is_ok());
    scheme_known.then(|| whole.range())
}

/// Ports `Inliner.implicit_inline` (`parsers/rst/states.py`, line 1140) for the text `base[from..to]`.
/// It reads the text before the URI and the text after it as texts of their own, as the original does.
/// The loop processes the text after the URI, which the original reads by recursion.
fn implicit_inline(base: &str, mut from: usize, to: usize, items: &mut Vec<Item>) {
    while from < to {
        let Some(found) = standalone_uri(&base[from..to]) else {
            // The text that `implicit_inline` read is plain text, and `mask_unlinked` leaves it as it is.
            items.push(prose(from, to));
            return;
        };
        implicit_inline(base, from, from + found.start, items);
        items.push(Item {
            kind: Kind::Masked,
            from: from + found.start,
            to: from + found.end,
            verbatim: true,
            implicit: false,
            is_replaceable: false,
        });
        from += found.end;
    }
}

/// Returns `items` with each bare URL in the text of a construct masked as the extended autolinks of GFM find it.
/// docutils links no URL in the text of an emphasis, a strong, an interpreted text, a phrase reference or an inline
/// target.
/// `Inliner.parse` reads that text no more.
/// `implicit_inline` reads only the text that no construct consumed, so the URLs there are already items.
/// In a place where the parser links none, a bare URL is code by the rule of every reader (`Masked`).
fn mask_unlinked(base: &str, items: Vec<Item>) -> Vec<Item> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if item.kind != Kind::Prose || item.implicit {
            out.push(item);
            continue;
        }
        let mut from = item.from;
        for range in bare_autolinks(&base[item.from..item.to]) {
            let (start, end) = (item.from + range.start, item.from + range.end);
            if from < start {
                out.push(Item { from, to: start, ..item });
            }
            out.push(Item { kind: Kind::Masked, from: start, to: end, verbatim: true, ..item });
            from = end;
        }
        if from < item.to {
            out.push(Item { from, to: item.to, ..item });
        }
    }
    out
}

/// Returns `items` with each text that no construct consumed split into text and URIs by `implicit_inline`.
/// `Inliner.parse` joins the texts that no node separates, and reads the joined text.
fn implicit_inline_items(base: &str, items: Vec<Item>) -> Vec<Item> {
    let mut out = Vec::with_capacity(items.len());
    let mut group: Option<(usize, usize)> = None;
    for item in items {
        if item.implicit {
            group = Some((group.map_or(item.from, |(from, _)| from), item.to));
            continue;
        }
        if let Some((from, to)) = group.take() {
            implicit_inline(base, from, to, &mut out);
        }
        out.push(item);
    }
    if let Some((from, to)) = group {
        implicit_inline(base, from, to, &mut out);
    }
    out
}

/// Returns the runs of `items`, which cover `base`.
/// A null is the backslash of an escape.
/// `unescape` of `docutils/nodes.py` removes it from `Text` together with a space or a line feed that follows it.
/// So the reader marks the null and that whitespace as `Dropped`.
/// The character that the null escapes stays `Prose`.
/// A line feed is a `Break`, and the spaces that a tab of the source became are one tab of the text.
fn emit(base: &Text, items: &[Item]) -> Vec<Run> {
    let bytes = base.s.as_bytes();
    let mut runs: Vec<Run> = Vec::new();
    // This flag records whether the escape consumed the first space of the tab of the preceding cells.
    let mut tab_head_escaped = false;
    for item in items {
        let verbatim = item.kind == Kind::Masked && item.verbatim;
        let is_literal = is_literal_item(base, item);
        for (offset, ch) in base.s[item.from..item.to].char_indices() {
            let at = item.from + offset;
            let cell = base.cells[at];
            if cell.tab == Tab::Tail && ch == ' ' && !tab_head_escaped {
                continue;
            }
            let escape = bytes[at] == 0 || (at > 0 && bytes[at - 1] == 0 && (ch == ' ' || ch == '\n'));
            // `unescape` removes only the escaped space, so the other spaces that the tab became stay, as spaces.
            tab_head_escaped =
                (tab_head_escaped && cell.tab == Tab::Tail) || (escape && !verbatim && cell.tab == Tab::Head);
            let (kind, ch) = match (ch, item.kind) {
                _ if escape && !verbatim => (Kind::Dropped, if bytes[at] == 0 { '\\' } else { ch }),
                ('\0', _) => (item.kind, '\\'),
                ('\n', Kind::Prose | Kind::Masked) => {
                    push_break(&mut runs);
                    continue;
                }
                (' ', _) if cell.tab == Tab::Head => (item.kind, '\t'),
                _ => (item.kind, ch),
            };
            if is_literal && kind == Kind::Prose {
                push_literal(&mut runs, ch, cell.place);
            } else {
                push(&mut runs, kind, ch, cell.place);
            }
        }
    }
    runs
}

/// Reports whether no inline markup can occur in `item`, because docutils reads none in the text of a construct.
/// An author can replace a whole emphasis, strong or interpreted text, such as `*x*`, with an inline literal.
/// So such a text of one word is not literal.
fn is_literal_item(base: &Text, item: &Item) -> bool {
    let is_replaceable = item.is_replaceable && !base.s[item.from..item.to].contains(char::is_whitespace);
    !item.implicit && !is_replaceable
}

fn push_break(runs: &mut Vec<Run>) {
    runs.push(Run::soft_break());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns the text of `text` with code in backticks, markup removed, and a break as `|`.
    fn shown(text: &str) -> String {
        let lines: Vec<Line> = text
            .split('\n')
            .enumerate()
            .map(|(index, line)| {
                Line::source(line, u32::try_from(index + 1).unwrap_or(1), crate::text::position::ByteInLine::ZERO)
            })
            .collect();
        let mut out = String::new();
        for run in parse(&Text::join(&lines), &DefaultRole::Words) {
            match run.kind {
                Kind::Prose => out.push_str(&run.text),
                Kind::Masked => {
                    out.push('`');
                    out.push_str(&run.text);
                    out.push('`');
                }
                Kind::Dropped => {}
                Kind::Break(_) => out.push('|'),
            }
        }
        out
    }

    #[test]
    fn the_patterns_compile() {
        let patterns = &*PATTERNS;
        assert!(patterns.initial.is_match("*a*").unwrap_or(false));
    }

    #[test]
    fn emphasis_and_strong_give_their_text_as_prose() {
        assert_eq!(shown("a *b* and **c** d"), "a b and c d");
    }

    #[test]
    fn an_inline_literal_is_code() {
        assert_eq!(shown("call ``f(x)`` now"), "call `f(x)` now");
    }

    #[test]
    fn a_construct_that_the_rules_do_not_recognize_is_text() {
        // `*args` has no end-string, and `2 * x` has whitespace after the start-string.
        // `a**b` has no whitespace before the start-string.
        assert_eq!(shown("*args and 2 * x and a**b"), "*args and 2 * x and a**b");
        assert_eq!(shown("a snake_case_name here"), "a snake_case_name here");
    }

    #[test]
    fn a_start_string_in_quotes_is_text() {
        assert_eq!(shown("the \"*\" mark and *real*"), "the \"*\" mark and real");
    }

    #[test]
    fn a_backslash_is_markup_and_the_character_after_it_is_prose() {
        assert_eq!(shown(r"a \*b\* c"), "a *b* c");
        // A backslash before whitespace also removes the whitespace.
        assert_eq!(shown("re\\ Structured"), "reStructured");
        assert_eq!(shown("re\\\nStructured"), "reStructured");
    }

    // Runs of docutils 0.23.1 on the same text produced the expected links (`reference` nodes).
    #[test]
    fn a_standalone_uri_or_email_address_is_code_where_docutils_links_it() {
        assert_eq!(
            shown("see https://example.org/a-b and ssh://git@host.org/p."),
            "see `https://example.org/a-b` and `ssh://git@host.org/p`."
        );
        assert_eq!(shown("mail a@example.org, or x@example.org."), "mail `a@example.org`, or `x@example.org`.");
        assert_eq!(shown("file:/tmp/p"), "`file:/tmp/p`");
        assert_eq!(shown("mailto:a@example.org?subject=x"), "`mailto:a@example.org?subject=x`");
        assert_eq!(shown("urn:isbn:x"), "`urn:isbn:x`");
        assert_eq!(shown("HTTP://EXAMPLE.ORG/X"), "`HTTP://EXAMPLE.ORG/X`");
        assert_eq!(shown("(https://example.org/d)"), "(`https://example.org/d`)");
        assert_eq!(shown("https://example.org/p?q=1#frag."), "`https://example.org/p?q=1#frag`.");
        // A URI ends at a character that `urilast` does not allow, so `'` and `’` end it early.
        // The `t_` after it is a reference, which consumes its underscore.
        assert_eq!(shown("https://example.org/don't_ end"), "`https://example.org/don`'t end");
        assert_eq!(shown("x@example.org,don't"), "`x@example.org`,don't");
    }

    #[test]
    fn a_form_that_docutils_does_not_link_is_prose() {
        // `www.` is not a scheme, and a scheme that `urischemes` lacks produces no link.
        assert_eq!(shown("www.example.org/p"), "www.example.org/p");
        assert_eq!(shown("git+ssh://host.org/p and doi:10.1000/x"), "git+ssh://host.org/p and doi:10.1000/x");
        assert_eq!(shown("Foo:bar"), "Foo:bar");
    }

    // `implicit_inline` tries the first match only.
    // So if the scheme of that match is not in the table, the whole text stays plain.
    #[test]
    fn a_match_with_an_unknown_scheme_hides_the_uris_after_it() {
        assert_eq!(shown("foo:bar https://example.org/x"), "foo:bar https://example.org/x");
    }

    #[test]
    fn a_bare_url_in_a_place_where_docutils_links_none_is_masked_as_the_autolinks_of_gfm_find_it() {
        assert_eq!(
            shown("see *https://example.org/a* and **https://example.org/b** and https://example.org/c"),
            "see `https://example.org/a` and `https://example.org/b` and `https://example.org/c`"
        );
        assert_eq!(
            shown(":emphasis:`see https://example.org/a.` and `https://example.org/b`_ and _`https://example.org/c`"),
            "see `https://example.org/a`. and `https://example.org/b` and `https://example.org/c`"
        );
        assert_eq!(
            shown(":term:`a www.example.org/x` and `t <https://example.org/y>`_"),
            "a `www.example.org/x` and t"
        );
        // An inline literal is code already, and a form that docutils does not link stays prose in the plain text.
        assert_eq!(
            shown("a ``https://example.org/a`` b www.example.org/c"),
            "a `https://example.org/a` b www.example.org/c"
        );
    }

    // `Inliner.parse` reads the text before a node separately from the text after it.
    // So a start-string without an end-string splits the text, and a start-string in quotation marks does not.
    #[test]
    fn a_problematic_start_string_splits_the_text_that_implicit_inline_reads() {
        assert_eq!(shown("x:y *z https://example.org/w"), "x:y *z `https://example.org/w`");
        assert_eq!(shown("x:y `z https://example.org/w"), "x:y `z `https://example.org/w`");
        assert_eq!(shown("x:y \"*\" https://example.org/w"), "x:y \"*\" https://example.org/w");
    }

    #[test]
    fn a_backslash_escape_stays_inside_a_uri() {
        assert_eq!(shown(r"a  https://exa\*mple.org/x"), r"a  `https://exa\*mple.org/x`");
    }

    #[test]
    fn the_table_of_uri_schemes_is_in_order_for_the_search() {
        assert!(URI_SCHEMES.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn a_line_end_inside_a_block_is_a_break() {
        assert_eq!(shown("a *b\nc* d"), "a b|c d");
    }
}
