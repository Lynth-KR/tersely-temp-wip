// SPDX-License-Identifier: MIT AND Apache-2.0
//! This module is the reader of the Scaladoc comments of Scala, in the Markdown syntax of Scaladoc 3.10.1.
//!
//! `macros.rs` cooks the comment as the compiler does.
//! `cleaner.rs` cleans it and splits it into lines, and `preparser.rs` splits the lines into the main description and
//! the tags, as Scaladoc does.
//! `wiki.rs` then rewrites the links and the blocks of the wiki syntax, and `comrak` reads each part as Markdown.
//!
//! The text below, from `scaladoc/README.md`, states which places of prose the reader extracts and how it reads them.
//!
//! This file ports code of the Scala 3 compiler and of Scaladoc (Apache License 2.0), and Tersely changed it.
#![doc = include_str!("scaladoc/README.md")]

mod cleaner;
mod macros;
mod preparser;
mod wiki;

use std::collections::BTreeMap;
use std::ops::Range;

use crate::parse::extract::Comment;
use crate::parse::ir::blocks::{BlockLead, Kind, ReaderOutput, Run, Skip};
use crate::parse::ir::map::Place;
use crate::parse::markdown::{Source, gfm, html};
use crate::parse::nesting;

use super::{MatchCase, ProjectTags, TagList};
use wiki::Fill;

/// This enum specifies what the text of a comment part becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PartRole {
    Prose,
    Code,
    Nothing,
}

/// Returns how the project classifies the tag `name`, without its `@`.
fn project_tag_role(tags: &ProjectTags, name: &str) -> Option<PartRole> {
    tags.list_of(name, MatchCase::Exact).map(|list| match list {
        TagList::Prose => PartRole::Prose,
        TagList::Code => PartRole::Code,
        TagList::Ignore => PartRole::Nothing,
    })
}

/// These are the tags that the guide of Scala 3 names ("Tags", "Macros" and "Explicit").
const BUILTIN_TAGS: [&str; 19] = [
    "constructor",
    "return",
    "throws",
    "param",
    "tparam",
    "see",
    "note",
    "example",
    "group",
    "groupname",
    "groupdesc",
    "groupprio",
    "author",
    "version",
    "since",
    "deprecated",
    "syntax",
    "define",
    "inheritdoc",
];

/// These tags contain a value: a name, an author, a version or the name of a syntax.
/// The guide describes no text of prose for them.
const VALUE_TAGS: [&str; 5] = ["group", "author", "version", "since", "syntax"];

/// Reports whether the guide names the tag `name`, with or without its `@`.
/// A tag of the project with such a name is an error of the configuration.
pub(crate) fn reads(name: &str) -> bool {
    BUILTIN_TAGS.contains(&name.strip_prefix('@').unwrap_or(name))
}

/// Reports whether `name` has the form of the name of a tag without its `@`: the `\S+` of `SimpleTagRegex`.
pub(crate) fn is_tag_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(char::is_whitespace)
}

/// This is the Markdown of each part.
/// It has the extensions of the spec of GFM, as the README of the reader says.
/// Flexmark 0.64.8 reads footnotes, emoji and a front matter.
/// They are not part of GFM, so they remain prose as written.
/// A comment with `@syntax wiki` receives the same Markdown.
/// The reader reads only the links and the code blocks of the wiki syntax, and both are part of the Markdown of
/// Scaladoc.
/// Scaladoc names no element of a program in brackets, so a link label is not a name.
const MARKDOWN: gfm::Format = gfm::Format {
    extensions: gfm::ExtensionSet::Spec,
    reads_alerts: false,
    elements: html::HTML,
    decodes: gfm::decodes_nothing,
    names: None,
};

fn copy_source(source: &Source, range: Range<usize>, target: &mut Source) {
    target.text.push_str(&source.text[range.clone()]);
    target.places.extend_from_slice(&source.places[range]);
}

/// Returns the text of `lines`, with a line feed between two lines.
/// A line feed has no place.
fn join_lines(lines: &[Source]) -> Source {
    let mut joined = Source::default();
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            joined.text.push('\n');
            joined.places.push(None);
        }
        copy_source(line, 0..line.text.len(), &mut joined);
    }
    joined
}

/// This is one part of a comment that `comrak` reads as one text.
/// A part is the main description, the content of a tag or a definition.
struct CommentPart {
    source: Source,
    role: PartRole,
}

/// Returns the blocks of the doc comment `comment` of Scala.
/// A comment that nests more than 100 levels of lists or block quotes produces no block and a finding.
pub(crate) fn read(comment: &Comment, tags: &ProjectTags) -> ReaderOutput {
    let raw = raw_text(comment);
    let content_starts = BlockLead::of_text(&join_lines(&cleaner::lines_without_margins(&raw))).content_starts;
    let cooked = macros::cook(&raw);
    let mut fills: BTreeMap<Place, Fill> =
        cooked.variables.into_iter().map(|(place, bytes)| (place, Fill::Variable(bytes))).collect();
    let preparsed = preparser::preparse(cleaner::clean(&cooked.text));
    let mut parts = vec![CommentPart { source: preparsed.body, role: PartRole::Prose }];
    for tag in preparsed.tags {
        let role = if tag.name == "groupprio" || VALUE_TAGS.contains(&tag.name.as_str()) {
            PartRole::Nothing
        } else if BUILTIN_TAGS.contains(&tag.name.as_str()) {
            PartRole::Prose
        } else {
            project_tag_role(tags, &tag.name).unwrap_or(PartRole::Prose)
        };
        // `filterEmpty` trims the content of each tag, and `single` does not trim the content of `@deprecated`.
        let source = if tag.name == "deprecated" { tag.text } else { trim_source(&tag.text) };
        parts.push(CommentPart { source, role });
    }
    for definition in &cooked.definitions {
        parts.push(CommentPart { source: join_lines(&cleaner::clean_text(definition)), role: PartRole::Prose });
    }
    // The blocks follow the order of the source, and a definition can precede a tag.
    parts.sort_by_key(|part| part.source.places.iter().flatten().next().copied());
    let mut output = ReaderOutput::default();
    for part in parts {
        match part.role {
            PartRole::Nothing => output.add_value_lines(&part.source.text, &part.source.places),
            PartRole::Code => {
                for (at, ch) in part.source.text.char_indices() {
                    if let Some(place) = part.source.places[at].filter(|_| !ch.is_whitespace()) {
                        output.skips.insert(place.line, Skip::Code);
                    }
                }
            }
            PartRole::Prose => {
                let text = wiki::rewrite(&part.source, &mut fills);
                let mut part_output = match gfm::blocks_of(&text, MARKDOWN) {
                    Ok(part_output) => part_output,
                    Err(overflow) => return nesting::comment_output(&comment.lines, overflow, "block quotes or lists"),
                };
                for block in &mut part_output.blocks {
                    let runs = retain_placed_runs(wiki::restore(std::mem::take(&mut block.runs), &fills));
                    block.restore_runs(runs, &content_starts);
                }
                output.append(part_output);
            }
        }
    }
    output
}

/// Returns `text` without the characters at or below U+0020 at each end, as `trim` of Java removes them.
fn trim_source(text: &Source) -> Source {
    let start = text.text.len() - text.text.trim_start_matches(|ch: char| ch <= ' ').len();
    let end = text.text.trim_end_matches(|ch: char| ch <= ' ').len().max(start);
    let mut trimmed_source = Source::default();
    copy_source(text, start..end, &mut trimmed_source);
    trimmed_source
}

/// Returns `runs` without the characters of prose and of code that have no place.
/// The cleaner of Scaladoc adds such characters, such as the brackets of the link that it writes for `{@link}`.
/// They are not text of the author.
fn retain_placed_runs(runs: Vec<Run>) -> Vec<Run> {
    let mut filtered = Vec::new();
    for run in runs {
        let is_text_run = matches!(run.kind, Kind::Prose | Kind::Masked);
        if !is_text_run || run.places.iter().all(Option::is_some) {
            filtered.push(run);
            continue;
        }
        let mut placed_run = Run { text: String::new(), places: Vec::new(), ..run };
        for (at, ch) in run.text.char_indices() {
            if let Some(place) = run.places[at] {
                placed_run.text.push(ch);
                placed_run.places.extend(std::iter::repeat_n(Some(place), ch.len_utf8()));
            }
        }
        if !placed_run.text.is_empty() {
            filtered.push(placed_run);
        }
    }
    filtered
}

/// Returns the text of `comment` from `/**` to `*/`, with a line feed between two lines.
/// A line feed has no place.
fn raw_text(comment: &Comment) -> Source {
    let mut raw = Source::default();
    for (index, line) in comment.lines.iter().enumerate() {
        if index > 0 {
            raw.text.push('\n');
            raw.places.push(None);
        }
        raw.places.extend(line.places());
        raw.text.push_str(&line.text_with_syntax);
    }
    raw
}

#[cfg(test)]
mod tests;
