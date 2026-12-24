// SPDX-License-Identifier: MIT
//! This module uses the shape of a line of a plain comment to judge whether the line is prose.
//!
//! The readers discard only what is not prose beyond doubt.
//! That is the syntax of a format, the marks of code, and the exact forms of the directives of Tersely and of tools.
//! Between the readers and the rules of prose, this module judges a line that only its shape identifies as not prose.
//! Such a line contains a table, a banner, a decoration, code, or a label of code, such as the name of an argument.
//! The reader of plain comments asks this module before it reads its runs as GFM, because a judged line ends a run.
//! `aligned`, `banner` and `code-like-comment` report the shapes that are anti-patterns.
//! A label and a decoration receive no finding.
//! No guess of this module applies to a doc comment of a supported format.
//!
//! `table` finds a table by its delimiter row of Markdown or by the vertical projection of the blanks of the rows.
//! `code` finds code by a logistic score of the features that `scan` counts in the text of a row.
//! Any other shape, such as a URL, stays prose.
//! A diagram or a hex dump can have the shape of a table or of code.
//! A directive can disable a rule on such lines.

mod code;
#[cfg(test)]
mod fit;
mod scan;
mod table;
mod weights;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use regex::Regex;

use crate::text::position::LineNumber;

use super::extract::Comment;
use super::language::Language;

// A run of three of one character is syntax, such as the doc marker `---` of Lua and the operator `===` of JavaScript.
// A banner without a title requires five, which maintains a margin above such syntax.
pub(super) const MIN_BANNER_RUN: usize = 5;

static CLOSING_CODE_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A\s*#\s*(?:endif|else)\b.*\z"));

// This regex matches the ordinary namespace comment form of ClangFormat 21.1.0 `FixNamespaceComments`.
static NAMESPACE_LABEL_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(
        r"(?i-u:\A/[/*] *(?:end (?:of )?)? *(?:anonymous|unnamed)? *namespace(?: +[a-z0-9:_ ]+)?\.? *(?:\*/)?\z)",
    )
});

// A label after a closing brace names the construct that the brace ends, such as `while` or `end class Widget`.
// It can name the item instead, such as `Widget::run()`.
// It is not a sentence, and it is not code either, so neither the rules of prose nor `code-like-comment` read it.
static CLOSING_LABEL_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(concat!(
        r"(?i)\A(?:(?:end(?:\s+of)?\s+)?",
        r"(?:if|else(?:\s+if)?|elif|for|foreach|while|do|switch|case|default|try|catch|finally|class|struct|enum|union|",
        r"interface|trait|impl|fn|func|function|method|namespace|module|block|loop|scope|region|lambda|match|select|",
        r#"extern|mod|extension|object|record|package)\b(?:\s+"C")?(?:\s*\([^()]*\))?(?:\s+[\w:~<>.*&\[\]]+)?"#,
        r"|end|[\w:~<>.]+(?:\(\))?)\s*\.?\z",
    ))
});

static PINNED_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\b[0-9a-f]{40}\s*\z"));

static VERSION_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\Av?\d+(?:\.\d+)*\S*\z"));

fn is_banner_byte(byte: u8) -> bool {
    matches!(byte, b'=' | b'-' | b'*' | b'#' | b'/' | b'~' | b'_' | b'+')
}

/// Reports whether `text` is a banner: a run of one character, or a title between two such runs.
/// The delimiter row of a table of Markdown with two columns or more, such as `--- | ---`, is not a banner.
pub(super) fn is_banner(text: &str) -> bool {
    let bytes = text.trim().as_bytes();
    if bytes.len() < MIN_BANNER_RUN {
        return false;
    }
    let first_byte = bytes[0];
    if is_banner_byte(first_byte) && bytes.iter().all(|&byte| byte == first_byte) {
        return true;
    }
    // The runs around a title can be shorter than `MIN_BANNER_RUN`, as in `--- Title ---`.
    // A run of 2 characters is too short, because the emphasis `**Note**` is not a banner.
    bytes.len() >= 6
        && !bytes.contains(&b'\n')
        && is_banner_byte(first_byte)
        && bytes[1] == first_byte
        && bytes[2] == first_byte
        && bytes[bytes.len() - 3..].iter().all(|&byte| byte == first_byte)
        && table::delimiter_row_column_count(text).is_none()
}

/// Reports whether `text` is decoration: a run of one character that is too short for a banner.
/// Without a doc format, the rest of a doc marker is such a run, such as the `*` of `/**` or the `!` of `//!`.
/// The score of `code` cannot judge such a run, because a text without a letter scores as code.
pub(super) fn is_decoration(text: &str) -> bool {
    let bytes = text.trim().as_bytes();
    bytes.len() < MIN_BANNER_RUN
        && bytes.first().is_some_and(|&first_byte| {
            (is_banner_byte(first_byte) || matches!(first_byte, b'!' | b'%'))
                && bytes.iter().all(|&byte| byte == first_byte)
        })
}

/// Reports whether `text` has the form of the underline of a Setext heading, which CommonMark reads after a paragraph.
/// CommonMark accepts a run of any length, but a run of one or two characters can be the rest of a doc marker.
pub(super) fn is_heading_underline(text: &str) -> bool {
    let text = text.trim();
    text.len() >= 3 && ['-', '='].iter().any(|&marker| text.chars().all(|ch| ch == marker))
}

/// Reports whether code follows a one-line C-style block comment on the same line.
pub(super) fn has_code_after_close(comment: &Comment, source_lines: &[&str], following: &[Comment]) -> bool {
    let [comment_line] = comment.lines.as_slice() else {
        return false;
    };
    if !comment.form.is_c_block() || !comment_line.text_with_syntax.ends_with("*/") {
        return false;
    }
    let line = source_lines[comment_line.number.index()];
    let mut comment_end = comment_line.end().get();
    for next in following
        .iter()
        .map_while(|comment| comment.lines.first())
        .take_while(|next| next.number == comment_line.number)
    {
        if line.get(comment_end..next.start.get()).is_some_and(|gap| !gap.trim().is_empty()) {
            return true;
        }
        comment_end = next.end().get();
    }
    line.get(comment_end..).is_some_and(|suffix| !suffix.trim().is_empty())
}

/// Reports whether the first row of `comment`, which follows code on its line, is a label of a tool or of the code.
/// An example is `}  // namespace x`, `}  // while`, `#endif  // X` or the version after a commit that a tool pins.
pub(super) fn is_tool_or_code_label(
    comment: &Comment,
    source_lines: &[&str],
    text: &str,
    language: Option<Language>,
) -> bool {
    let Some(first_line) = comment.lines.first() else {
        return false;
    };
    let line = source_lines.get(first_line.number.index()).copied().unwrap_or_default();
    let code_before_comment = line.get(..first_line.start.get()).unwrap_or_default();
    CLOSING_CODE_RE.is_match(code_before_comment)
        || PINNED_RE.is_match(code_before_comment.trim_end()) && VERSION_RE.is_match(text.trim())
        || matches!(language, Some(Language::C | Language::Cpp | Language::ObjectiveC))
            && matches!(code_before_comment.trim(), "}" | "};")
            && comment.lines.len() == 1
            && NAMESPACE_LABEL_RE.is_match(&first_line.text_with_syntax)
        || matches!(code_before_comment.trim(), "}" | "};")
            && comment.lines.len() == 1
            && CLOSING_LABEL_RE.is_match(text.trim())
}

/// This enum is the shape of a row of a plain comment that contains no prose by its look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shape {
    /// The row is in a table that the projection finds, which `aligned` reports.
    AlignedTable,
    /// The row is in a table of Markdown, and the projection does not place the row in a table.
    /// `aligned` reports it too.
    MarkdownTable,
    /// The row contains code, which `code-like-comment` reports.
    Code,
}

/// Returns the shape of each row of a plain comment.
/// `texts` contains the text of each row that the judgment reads.
/// It contains `None` for a row that ends a run, such as a blank row, a directive or a line judged earlier.
/// `is_doc_comment` indicates that the comment is a doc comment, whose doc tool reads the text after a tag head as
/// prose.
/// A row that is in a table and is code has the shape of the table, because a table can contain code in its cells.
pub(super) fn classify_shapes(texts: &[Option<&str>], is_doc_comment: bool) -> Vec<Option<Shape>> {
    let scans: Vec<Option<scan::RowScan>> =
        texts.iter().map(|row| row.map(|text| scan::read_row(text, is_doc_comment))).collect();
    let rows: Vec<&str> = texts.iter().map(|text| text.unwrap_or_default()).collect();
    let mut shapes: Vec<Option<Shape>> =
        code::classify_rows(&scans).into_iter().map(|is_code| is_code.then_some(Shape::Code)).collect();
    for row_range in table::markdown_table_ranges(&scans, &rows) {
        shapes[row_range].fill(Some(Shape::MarkdownTable));
    }
    for (shape, is_aligned) in shapes.iter_mut().zip(table::classify_rows_by_projection(&scans, &rows)) {
        if is_aligned {
            *shape = Some(Shape::AlignedTable);
        }
    }
    shapes
}

/// Returns the stratum of a row that reached the judgment.
/// The evaluation set of `tests/judge` samples by that stratum.
/// `text` is the row as the judgment reads it, and `is_table` indicates that the projection places it in a table.
/// The stratum reads no learned weight, so a refit of the weights changes neither the strata nor their counts.
/// Four facts determine it:
/// - whether the row is in a table
/// - whether the row has an indent of 2 columns or more
/// - whether the row contains one of `(){}[];=<>`
/// - whether the row contains a word that English prose uses often or a word past ASCII
pub(crate) fn stratum(text: &str, is_table: bool) -> String {
    // `tests/judge/strata.tsv` contains the counts for a minimum of 2 columns, so another minimum requires a new count.
    let has_indent = scan::indent_columns(text) >= 2;
    let has_code_punctuation = text.contains(['(', ')', '{', '}', '[', ']', ';', '=', '<', '>']);
    let has_common_word = scan::has_common_word(text);
    format!(
        "table{}-indent{}-code{}-prose{}",
        u8::from(is_table),
        u8::from(has_indent),
        u8::from(has_code_punctuation),
        u8::from(has_common_word)
    )
}

/// This struct is one comment input for `time_shapes`.
pub(crate) struct ShapeRun<'a> {
    pub(crate) texts: Vec<Option<&'a str>>,
    pub(crate) is_doc_comment: bool,
}

pub(crate) struct ShapeTiming {
    pub(crate) row_count: usize,
    pub(crate) elapsed: std::time::Duration,
}

/// Returns the number of rows in `runs`, and the time that the judgment of the shape spends on them.
/// `tersely debug judge --time` prints the time for each row.
pub(crate) fn time_shapes(runs: &[ShapeRun<'_>]) -> ShapeTiming {
    let start = std::time::Instant::now();
    let mut row_count = 0;
    for run in runs {
        row_count += std::hint::black_box(classify_shapes(&run.texts, run.is_doc_comment)).len();
    }
    ShapeTiming { row_count, elapsed: start.elapsed() }
}

/// This enum names a judgment of this module, which `tersely-not` can disable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Judgment {
    /// The judgment finds a label of code, such as `/*verbose=*/` or the condition after `#endif`.
    /// No rule reports a label.
    Label,
    /// The judgment finds a banner, which `banner` reports.
    Banner,
    /// The judgment finds code, which `code-like-comment` reports.
    Code,
    /// The judgment finds aligned text, which `aligned` reports.
    Aligned,
}

impl Judgment {
    /// Returns the rule that reports this judgment, which `tersely-not` names, or `None` for a judgment that no rule
    /// reports.
    pub(crate) fn rule(self) -> Option<&'static str> {
        match self {
            Self::Banner => Some("banner"),
            Self::Aligned => Some("aligned"),
            Self::Code => Some("code-like-comment"),
            Self::Label => None,
        }
    }
}

/// These are the rules that report a judgment, the only rules that `tersely-not` names.
pub(crate) const JUDGMENT_RULES: [&str; 3] = ["aligned", "banner", "code-like-comment"];

/// This matches a `tersely-not` or a `tersely-on` directive, and captures the rule list of `tersely-not`.
static NOT_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\Atersely-(?P<kind>not|on)\s*(?:\[(?P<rules>[^\]]*)\])?\s*(?::|\z)"));

/// This struct records which judgments the open `tersely-not` directives disable.
/// `tersely-not[aligned]: <reason>` disables the named judgments up to `tersely-on`.
/// `tersely-not: <reason>` disables every judgment there, so the lines there read as prose.
/// `suppression` checks the form of the directive, and this struct only follows its range.
#[derive(Default)]
pub(super) struct JudgmentOverrideState {
    disables_all: bool,
    disabled_rules: BTreeSet<String>,
    /// This stores the lines where an open directive disabled a judgment that applies.
    /// Each line has the rule of that judgment, or an empty name for a judgment that no rule reports.
    pub(super) overridden_judgments: BTreeMap<LineNumber, BTreeSet<&'static str>>,
}

impl JudgmentOverrideState {
    /// Follows the directive whose text from `tersely` is `text`.
    /// A `tersely-not` opens a range, and a `tersely-on` closes each open range.
    pub(super) fn apply_directive(&mut self, text: &str) {
        let Some(captures) = NOT_RE.captures(text) else {
            return;
        };
        if &captures["kind"] == "on" {
            self.disables_all = false;
            self.disabled_rules.clear();
        } else if let Some(rules) = captures.name("rules") {
            self.disabled_rules.extend(rules.as_str().split(',').map(|rule| rule.trim().to_string()));
        } else {
            self.disables_all = true;
        }
    }

    pub(super) fn is_disabled(&self, judgment: Judgment) -> bool {
        self.disables_all || judgment.rule().is_some_and(|rule| self.disabled_rules.contains(rule))
    }

    /// Records that a `tersely-not` disabled `judgment`, which applies to line `number`.
    pub(super) fn record_override(&mut self, judgment: Judgment, number: LineNumber) {
        self.overridden_judgments.entry(number).or_default().insert(judgment.rule().unwrap_or_default());
    }
}
