// SPDX-License-Identifier: MIT
//! This module is the reader of the `DocBlocks` of PHP.
//!
//! It splits a `DocBlock` as `ReflectionDocBlock` 5.6.7 does, and reads the values of each tag.
//! This module passes each description to `comrak`, which reads it as Markdown, with one placeholder per inline tag.
//!
//! The text below is from `phpdoc/README.md`.
//! That text describes the places of prose that this module extracts and how this module reads them.
#![doc = include_str!("phpdoc/README.md")]

mod docblock;
mod values;

use std::collections::BTreeMap;

use super::{MatchCase, ProjectTags, TagList};
use crate::parse::extract::Comment;
use crate::parse::ir::blocks::{Block, BlockLead, Kind, ReaderOutput, Run, mark_literal};
use crate::parse::ir::map::Scope;
use crate::parse::line_opening;
use crate::parse::markdown::placeholder::{fill_placeholders, push_placeholder};
use crate::parse::markdown::{Source, gfm, html};
use crate::parse::nesting::{self, NestingOverflow};
use docblock::{Piece, ReferenceSyntax, slice};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProjectTagRole {
    Prose,
    Code,
    Nothing,
}

fn project_tag_role(tags: &ProjectTags, name: &str) -> Option<ProjectTagRole> {
    tags.list_of(name, MatchCase::Exact).map(|list| match list {
        TagList::Prose => ProjectTagRole::Prose,
        TagList::Code => ProjectTagRole::Code,
        TagList::Ignore => ProjectTagRole::Nothing,
    })
}

/// These are the standard `PHPDoc` block tags that the format reads, including tags whose values `phpdoc-parser` also
/// reads (`value_kind_of`).
const BUILTIN_TAGS: [&str; 42] = [
    "api",
    "author",
    "category",
    "copyright",
    "covers",
    "deprecated",
    "example",
    "extends",
    "filesource",
    "final",
    "generated",
    "global",
    "ignore",
    "implements",
    "inheritDoc",
    "inheritdoc",
    "internal",
    "license",
    "link",
    "method",
    "mixin",
    "package",
    "param",
    "property",
    "property-read",
    "property-write",
    "return",
    "see",
    "since",
    "source",
    "subpackage",
    "template",
    "template-covariant",
    "template-extends",
    "template-implements",
    "throw",
    "throws",
    "todo",
    "used-by",
    "uses",
    "var",
    "version",
];

/// Reports whether the format reads the tag `name`.
/// A tag of the project with such a name is an error of the configuration.
pub(crate) fn reads(name: &str) -> bool {
    BUILTIN_TAGS.contains(&name) || values::value_kind_of(name).is_some()
}

/// Reports whether `name` has the form of the name of a tag without its `@` (`REGEX_TAGNAME` of
/// `StandardTagFactory.php`).
pub(crate) fn is_tag_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(docblock::is_name_char)
}

/// The Markdown of a description is CommonMark with the tables of GFM.
/// A block of raw HTML passes as written, so the shared HTML grammar decodes no reference in it.
const MARKDOWN: gfm::Format = gfm::Format {
    extensions: gfm::ExtensionSet::Tables,
    reads_alerts: false,
    elements: html::HTML,
    decodes: gfm::decodes_nothing,
    names: None,
};

enum TagBody {
    /// This variant represents a description, which is Markdown with inline tags.
    Description(Source),
    /// This variant represents a body that the ported code rejects, which is Prose as written.
    /// Such a body is an `InvalidTag` of `ReflectionDocBlock` 5.6.7, which has no parts.
    Invalid(Source),
    Code(Source),
    /// This variant represents a body that contains no prose.
    Nothing,
}

/// Returns the classified content of `tag_source`, which starts with `@`.
fn read_tag(tag_source: &Source, tags: &ProjectTags) -> TagBody {
    let Some(split_tag) = docblock::tag_parts(tag_source) else {
        return TagBody::Invalid(tag_source.clone());
    };
    let name = &tag_source.text[split_tag.name_range];
    let body = split_tag.body;
    let text = body.text.as_str();
    let description_from = |offset: usize| {
        let description = slice(&body, offset.min(text.len())..text.len());
        if description.text.is_empty() { TagBody::Nothing } else { TagBody::Description(description) }
    };
    if let Some(role) = project_tag_role(tags, name) {
        return match role {
            ProjectTagRole::Prose => description_from(0),
            ProjectTagRole::Code if text.is_empty() => TagBody::Nothing,
            ProjectTagRole::Code => TagBody::Code(body),
            ProjectTagRole::Nothing => TagBody::Nothing,
        };
    }
    if let Some(kind) = values::value_kind_of(name) {
        return description_from(values::description_start(kind, text));
    }
    match name {
        "throws" | "throw" | "mixin" => {
            docblock::description_start_after_type(text).map_or(TagBody::Invalid(body.clone()), description_from)
        }
        "see" | "uses" | "covers" | "link" => {
            let reference = text.split(char::is_whitespace).next().unwrap_or_default();
            let syntax = if name == "see" { ReferenceSyntax::FqsenOrUrl } else { ReferenceSyntax::FqsenOnly };
            // `Link::create` in `ReflectionDocBlock` accepts any first token without FQSEN or URL validation.
            if name != "link" && !docblock::is_reference(reference, syntax) {
                return TagBody::Invalid(body);
            }
            docblock::description_start_after_reference(text).map_or(TagBody::Nothing, description_from)
        }
        // `Since::create` and `Version::create` treat an empty body as a valid tag with no description.
        "since" | "version" if !text.is_empty() => {
            docblock::description_start_after_version(text).map_or(TagBody::Invalid(body.clone()), description_from)
        }
        "deprecated" => {
            docblock::description_start_after_version(text).map_or_else(|| description_from(0), description_from)
        }
        "author" if !docblock::is_author(text) => match text.split_once('\n') {
            // The guide assigns `@author` only a name and an address, so the value ends at the address.
            // If a line follows the address, `Author::create` rejects the whole body, including the name.
            // The reader follows the guide.
            Some((first_line, _)) if docblock::is_author(first_line.trim_end()) => description_from(first_line.len()),
            _ => TagBody::Invalid(body),
        },
        "author" | "license" | "package" | "subpackage" | "since" | "version" => TagBody::Nothing,
        "source" => description_from(docblock::source_description_start(text)),
        "example" => docblock::example_description_start(text).map_or(TagBody::Invalid(body.clone()), description_from),
        _ => description_from(0),
    }
}

/// Returns the blocks of the doc comment `comment` of PHP, a `/** */` comment.
/// A text that nests more than 100 levels of lists or block quotes produces a finding and no block.
pub(crate) fn read(comment: &Comment, tags: &ProjectTags) -> ReaderOutput {
    read_text(comment, tags)
        .unwrap_or_else(|overflow| nesting::comment_output(&comment.lines, overflow, "block quotes or lists"))
}

/// Returns the blocks of `comment`, or the opener of the first level past the limit of nesting.
fn read_text(comment: &Comment, tags: &ProjectTags) -> Result<ReaderOutput, NestingOverflow> {
    let text = docblock::strip(&comment.lines);
    let sections = docblock::split(&text);
    let mut reader = Reader { tags, output: ReaderOutput::default() };
    let summary = docblock::trim(&sections.summary);
    // The page of `{@inheritDoc}` drops a summary that is only that tag, in any letter case.
    if !summary.text.eq_ignore_ascii_case("{@inheritDoc}") {
        // The guide says that Markdown and tags do not work in the summary.
        reader.push_plain_paragraph(&summary);
    }
    reader.read_markdown(&sections.description)?;
    for tag_source in docblock::tag_lines(&sections.tags) {
        match read_tag(&tag_source, tags) {
            TagBody::Description(description) => reader.read_markdown(&description)?,
            TagBody::Invalid(body) => reader.push_invalid_body(&body),
            TagBody::Code(body) => reader.output.blocks.push(paragraph_block(Kind::Masked, &body)),
            TagBody::Nothing => reader.output.add_value_lines(&tag_source.text, &tag_source.places),
        }
    }
    Ok(reader.output)
}

/// Returns a paragraph of the bytes of `source` with the kind `kind`, with a break at each line feed.
fn paragraph_block(kind: Kind, source: &Source) -> Block {
    Block::of_runs(Scope::Paragraph, source.runs_of_kind(kind))
}

struct Reader<'a> {
    tags: &'a ProjectTags,
    output: ReaderOutput,
}

impl Reader<'_> {
    /// When `source` contains non-whitespace text, this method adds a paragraph of `source` as Prose, as written.
    fn push_plain_paragraph(&mut self, source: &Source) {
        if !source.text.trim().is_empty() {
            self.output.blocks.push(paragraph_block(Kind::Prose, source));
        }
    }

    /// Adds `body`, which the ported code rejects, as written and with the kind `Prose`.
    /// An HTML comment on a line of its own that contains a directive of Tersely is not a part of the body.
    fn push_invalid_body(&mut self, body: &Source) {
        let mut prose_start = 0;
        let mut line_start = 0;
        for line in body.text.split_inclusive('\n') {
            let line_end = line_start + line.len();
            if line_opening::opens_with_html_directive(line.trim_start()) && line.trim_end().ends_with("-->") {
                self.push_plain_paragraph(&docblock::trim(&slice(body, prose_start..line_start)));
                self.output.add_value_lines(line, &body.places[line_start..line_end]);
                prose_start = line_end;
            }
            line_start = line_end;
        }
        self.push_plain_paragraph(&docblock::trim(&slice(body, prose_start..body.text.len())));
    }

    /// Adds the blocks of the description `source`, which is Markdown with inline tags.
    /// A description that nests more than 100 levels of lists or block quotes is an error, and it produces no block.
    fn read_markdown(&mut self, source: &Source) -> Result<(), NestingOverflow> {
        let mut text = Source::default();
        let mut inline_runs_by_place = BTreeMap::new();
        for piece in docblock::lex(source) {
            match piece {
                Piece::Text(part) => docblock::copy(&part, 0..part.text.len(), &mut text),
                Piece::Tag { whole, content_range } => {
                    let place = whole.places.first().copied().flatten();
                    push_placeholder(&mut text, place);
                    if let Some(place) = place {
                        let mut inline_runs = self.inline_tag_runs(&whole, content_range);
                        // The parser of Markdown reads a placeholder, so it reads no markup in the tag.
                        mark_literal(&mut inline_runs);
                        inline_runs_by_place.insert(place, inline_runs);
                    }
                }
            }
        }
        if text.text.trim().is_empty() {
            return Ok(());
        }
        let mut gfm_output = gfm::blocks_of(&text, MARKDOWN)?;
        let content_starts = BlockLead::of_text(source).content_starts;
        for block in &mut gfm_output.blocks {
            let runs = fill_placeholders(std::mem::take(&mut block.runs), |place, _| {
                inline_runs_by_place.get(&place).cloned()
            });
            block.restore_runs(runs, &content_starts);
        }
        self.output.append(gfm_output);
        Ok(())
    }

    /// Returns the runs of the inline tag `whole`, from `{` to `}`, whose content is `content_range`.
    /// For a valid tag, the braces, the `@` and the name produce no runs.
    /// An invalid tag stays prose as written.
    fn inline_tag_runs(&self, whole: &Source, content_range: std::ops::Range<usize>) -> Vec<Run> {
        let tag_source = slice(whole, content_range);
        let is_reference_tag = docblock::tag_parts(&tag_source)
            .is_some_and(|split_tag| matches!(&tag_source.text[split_tag.name_range], "link" | "see"));
        match read_tag(&tag_source, self.tags) {
            // `{@link}` and `{@see}` drop their target where a label follows it, and mask it where none does.
            TagBody::Nothing if is_reference_tag => {
                let target = docblock::tag_parts(&tag_source).map(|split_tag| split_tag.body).unwrap_or_default();
                target.runs_of_kind(Kind::Masked)
            }
            TagBody::Description(description) => self.inline_description_runs(&description),
            TagBody::Invalid(_) => whole.runs_of_kind(Kind::Prose),
            TagBody::Code(body) => body.runs_of_kind(Kind::Masked),
            TagBody::Nothing => Vec::new(),
        }
    }

    /// Returns the runs of the content of an inline tag, whose nested inline tags produce their own runs.
    fn inline_description_runs(&self, source: &Source) -> Vec<Run> {
        let mut runs = Vec::new();
        for piece in docblock::lex(source) {
            match piece {
                Piece::Text(part) => runs.extend(part.runs_of_kind(Kind::Prose)),
                Piece::Tag { whole, content_range } => runs.extend(self.inline_tag_runs(&whole, content_range)),
            }
        }
        runs
    }
}

#[cfg(test)]
mod tests;
