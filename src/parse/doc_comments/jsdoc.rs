// SPDX-License-Identifier: MIT AND Apache-2.0
//! This module is the reader of the JSDoc comments of JavaScript, as JSDoc 4.0.5 reads them.
//!
//! Where the site of JSDoc describes a case, the grammar follows it.
//! For such a case, a comment names what JSDoc 4.0.5 does instead.
//! Where the site says nothing, a comment names the function of JSDoc 4.0.5 that the grammar follows.
//! The functions are in `lib/jsdoc/` of the package of JSDoc.
//! A run of the tool on a small input decides the rest.
//!
//! Each place of prose of a comment is a text of its own, as JSDoc assigns each tag its own text.
//! The reader replaces each inline tag inside a description with U+FFFC.
//! It replaces the backslash that escapes a `}` in the content of an inline tag too.
//! Then `comrak` reads the text as CommonMark with the tables of GFM.
//! Last, the reader places the runs of each replaced part where its U+FFFC occurs, by the place of its first byte.
//!
//! The text below, from `jsdoc/README.md`, states the places of prose that the reader extracts and how it reads them.
//!
//! This file ports code of JSDoc (Apache License 2.0), and Tersely changed it.
#![doc = include_str!("jsdoc/README.md")]

mod inline;
mod tags;
mod text;

use std::collections::BTreeMap;
use std::ops::Range;

use crate::parse::extract::Comment;
use crate::parse::ir::blocks::{Block, BlockLead, Kind, ReaderOutput, Run, Skip, push};
use crate::parse::ir::map::{Place, Scope};
use crate::parse::line_opening;
use crate::parse::markdown::placeholder::{fill_placeholders, push_placeholder};
use crate::parse::markdown::{Source, gfm, html};
use crate::parse::nesting::{self, NestingOverflow};
use crate::text::position::{ByteInLine, LineNumber};

use super::{MatchCase, ProjectTags, TagList};
use inline::Inline;
use tags::{Part, Reading};

/// Reports whether `name` is a block tag of JSDoc, Closure or the TypeScript handbook, or an inline tag of JSDoc.
/// An inline tag is such a name only if JSDoc resolves it, such as `link`.
/// JSDoc reads a tag name without case, so `memberOf` is such a name too.
/// A tag of the project with such a name is an error of the configuration.
pub(crate) fn reads(name: &str) -> bool {
    tags::reading(&name.to_lowercase()).is_some() || inline::reads(name)
}

/// This enum is what the content of a tag of the project becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Content {
    Prose,
    Code,
    Markup,
}

/// Returns how the project classifies the content of the tag `name`, which is in lowercase.
/// JSDoc reads a tag name without case (`normalise` in `lib/jsdoc/tag/dictionary.js`), so the lists match without case
/// too.
fn listed(tags: &ProjectTags, name: &str) -> Option<Content> {
    tags.list_of(name, MatchCase::Lowercase).map(|list| match list {
        TagList::Prose => Content::Prose,
        TagList::Code => Content::Code,
        TagList::Ignore => Content::Markup,
    })
}

/// This is the Markdown of a description: CommonMark with the tables of GFM.
/// A block of raw HTML passes as written in CommonMark.
/// So the shared HTML grammar decodes no character reference in it.
const MARKDOWN: gfm::Format = gfm::Format {
    extensions: gfm::ExtensionSet::Tables,
    reads_alerts: false,
    elements: html::HTML,
    decodes: gfm::decodes_nothing,
    names: None,
};

/// Returns the blocks of the doc comment `comment` of JavaScript, which opens with `/**`.
///
/// A `/**` comment after code on its line is a doc comment, because `getLeadingJsdocComment` in
/// `lib/jsdoc/src/visitor.js` attaches it to the declaration after it.
/// Two comments that touch are two comments, though `pretreat` in `lib/jsdoc/src/parser.js` joins them with `@also`.
/// If a comment repeats a tag, the reader reads each occurrence.
/// A doclet of JSDoc retains one value for most tags, as `onTagged` of `@summary` in
/// `lib/jsdoc/tag/dictionary/definitions.js` shows.
/// The reader follows the prose that the author wrote, not the doclet that the tool builds.
pub(crate) fn read(comment: &Comment, tags: &ProjectTags) -> ReaderOutput {
    let parts = text::texts_of(comment);
    let mut reader = Reader {
        tags,
        content_starts: BTreeMap::new(),
        output: ReaderOutput::default(),
        nesting_overflow: None,
        alts: Vec::new(),
    };
    for part in &parts {
        reader.part(part);
    }
    if let Some(overflow) = reader.nesting_overflow {
        return nesting::comment_output(&comment.lines, overflow, "block quotes or lists");
    }
    reader.output
}

/// This enum selects whether `inline_text` marks escaped `}` backslashes as dropped markup.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BraceEscapes {
    Strip,
    Preserve,
}

/// This struct pairs the Markdown output of a prose place with the runs that replace its placeholders.
struct PlaceholderRead {
    output: ReaderOutput,
    replacements: BTreeMap<Place, Vec<Run>>,
}

/// This struct pairs one byte range in a prose place with the runs that replace it.
struct ReplacementSpan {
    range: Range<usize>,
    runs: Vec<Run>,
}

/// This struct is a place of prose: a range of a text with the parts in it that are markup.
struct PlaceOfProse {
    range: Range<usize>,
    /// These are the backslashes that escape a `}` in the content of an inline tag.
    markup: Vec<Range<usize>>,
    /// This is the scope of every block of the place of prose, or `None` for the scope of each block.
    /// A caption has `AltText`.
    outer_scope: Option<Scope>,
}

struct Reader<'a> {
    tags: &'a ProjectTags,
    /// This is the start of the content of each line of the part that the reader reads.
    content_starts: BTreeMap<LineNumber, ByteInLine>,
    output: ReaderOutput,
    /// This marks the opener of the first level past the limit of nesting.
    /// After it, the reader parses no Markdown, and the comment produces no block.
    nesting_overflow: Option<NestingOverflow>,
    /// These are the blocks of the alt text of the images inside an inline text.
    /// They follow the blocks of their place of prose.
    alts: Vec<Block>,
}

impl Reader<'_> {
    /// Reads one part of the comment that `@also` separates: its main description and its block tags.
    /// JSDoc strips the blanks at the start and end of the main description and of the content of each tag.
    /// The indent of the later lines stays in both, with no shared dedent.
    /// `toTags` in `lib/jsdoc/doclet.js` and `trim` in `lib/jsdoc/tag.js` implement this behavior.
    fn part(&mut self, part: &Source) {
        self.content_starts = BlockLead::of_text(part).content_starts;
        let split = tags::split(&part.text);
        self.prose(part, split.description);
        for tag in &split.tags {
            self.tag(part, tag);
        }
    }

    fn prose(&mut self, part: &Source, range: Range<usize>) {
        let range = text::trim(&part.text, range);
        if !range.is_empty() {
            self.add_place_of_prose(part, &PlaceOfProse { range, markup: Vec::new(), outer_scope: None });
        }
    }

    /// Reads the block tag `tag` of the text `part`.
    fn tag(&mut self, part: &Source, tag: &Part) {
        let name = part.text[tag.name.clone()].to_lowercase();
        let body = text::trim(&part.text, tag.body.clone());
        let is_below_tag = part.text[tag.name.end..body.start].contains('\n');
        match tags::reading(&name) {
            // Many tags, such as `@function`, work without a name, so a directive below the tag is not its name.
            Some(Reading::Described(_) | Reading::Named(_) | Reading::NamepathOrText)
                if is_below_tag && line_opening::opens_with_plain_or_html_directive(&part.text[body.clone()]) =>
            {
                self.prose(part, body);
            }
            Some(Reading::Prose) => self.prose(part, body),
            Some(Reading::Described(name_presence)) => {
                if let Some(start) = tags::description_start(&part.text, body.clone(), name_presence) {
                    self.prose(part, start..body.end);
                }
            }
            Some(Reading::Example) => self.example(part, tag.body.clone()),
            Some(Reading::NamepathOrText) => {
                let content = &part.text[body.clone()];
                if let Some(name_end) = content.find(char::is_whitespace) {
                    let after_name = content[name_end..].trim_start();
                    let has_directive_below = content[name_end..content.len() - after_name.len()].contains('\n')
                        && line_opening::opens_with_plain_or_html_directive(after_name);
                    // Content of one word is a namepath, and a directive on a later line does not change that.
                    let prose_start = if has_directive_below { body.start + name_end } else { body.start };
                    self.prose(part, prose_start..body.end);
                }
            }
            Some(Reading::Named(form)) => {
                if let Some(start) = tags::text_start_after_name(&part.text, body.clone(), form) {
                    self.prose(part, start..body.end);
                }
            }
            Some(Reading::Nothing) => self.read_value(part, body),
            None => match listed(self.tags, &name) {
                // The content of a tag that no list names is prose too.
                // Configuring JSDoc allows unknown tags by default, and no documentation describes their content.
                Some(Content::Prose) | None => self.prose(part, body),
                // A block without prose produces no unit.
                Some(Content::Code) => {
                    self.output.blocks.push(Block::of_runs(Scope::Paragraph, literal(part, body, Kind::Masked)));
                }
                Some(Content::Markup) => self.read_value(part, body),
            },
        }
    }

    /// Reads the content `range` of a tag that contains no prose.
    fn read_value(&mut self, part: &Source, range: Range<usize>) {
        self.output.add_value_lines(&part.text[range.clone()], &part.places[range]);
    }

    /// Reads the content of `@example`: a caption is prose, and the rest is code.
    /// The default template reads the caption (`templates/default/publish.js`) and inserts it as HTML.
    /// The reader reads it as Markdown, as it reads every description.
    fn example(&mut self, part: &Source, body: Range<usize>) {
        let end = tags::example_end(&part.text, body.clone());
        let body = body.start..end;
        let code = match tags::caption(&part.text, body.clone()) {
            Some(caption) => {
                let after = caption.end + "</caption>".len();
                let range = text::trim(&part.text, caption);
                if !range.is_empty() {
                    let place_of_prose = PlaceOfProse { range, markup: Vec::new(), outer_scope: Some(Scope::AltText) };
                    self.add_place_of_prose(part, &place_of_prose);
                }
                after..body.end
            }
            None => body,
        };
        for (offset, ch) in part.text[code.clone()].char_indices() {
            if !text::is_space(ch)
                && let Some(place) = part.places[code.start + offset]
            {
                self.output.skips.insert(place.line, Skip::Code);
            }
        }
    }

    /// Reads the place of prose `place_of_prose` of `part` as Markdown, and adds its blocks.
    fn add_place_of_prose(&mut self, part: &Source, place_of_prose: &PlaceOfProse) {
        let PlaceholderRead { mut output, replacements } = self.read(part, place_of_prose);
        for block in &mut output.blocks {
            if let Some(outer_scope) = place_of_prose.outer_scope {
                block.scope = outer_scope;
            }
            let runs = fill_placeholders(std::mem::take(&mut block.runs), |place, _| replacements.get(&place).cloned());
            block.restore_runs(runs, &self.content_starts);
        }
        self.output.append(output);
        self.output.blocks.append(&mut self.alts);
    }

    /// Returns the runs of `range` of `part` as one inline text, such as the label of a link.
    /// The blocks of the text join with a break.
    /// `brace_escapes` is `BraceEscapes::Strip` for the content of an inline tag, where a backslash before `}` is
    /// markup, as `escapes` in `inline.rs` states.
    fn inline_text(&mut self, part: &Source, range: Range<usize>, brace_escapes: BraceEscapes) -> Vec<Run> {
        let markup = match brace_escapes {
            BraceEscapes::Strip => {
                let nested = inline::inline_tags(&part.text, range.clone());
                inline::escapes(&part.text, range.clone(), &nested)
            }
            BraceEscapes::Preserve => Vec::new(),
        };
        let place_of_prose = PlaceOfProse { range, markup, outer_scope: None };
        let PlaceholderRead { mut output, replacements } = self.read(part, &place_of_prose);
        let blocks = std::mem::take(&mut output.blocks);
        output.lists.clear();
        self.output.append(output);
        let fill = |runs: Vec<Run>| fill_placeholders(runs, |place, _| replacements.get(&place).cloned());
        let mut runs: Vec<Run> = Vec::new();
        for mut block in blocks {
            // The alt text of an image is a block of its own, also inside the label of a link.
            if block.scope == Scope::AltText {
                let runs = fill(std::mem::take(&mut block.runs));
                block.restore_runs(runs, &self.content_starts);
                self.alts.push(block);
                continue;
            }
            if !runs.is_empty() {
                runs.push(Run::soft_break());
            }
            runs.extend(fill(block.runs));
        }
        runs
    }

    /// Reads `place_of_prose` of `part` with each replaced part as a placeholder.
    /// It returns the blocks and the runs of each replaced part by the place of its first byte.
    fn read(&mut self, part: &Source, place_of_prose: &PlaceOfProse) -> PlaceholderRead {
        let spans = self.spans(part, place_of_prose);
        let mut out = Source::default();
        let mut replacements = BTreeMap::new();
        let mut offset = place_of_prose.range.start;
        for span in spans {
            copy(part, offset..span.range.start, &mut out);
            let place = part.places[span.range.start];
            push_placeholder(&mut out, place);
            if let Some(place) = place {
                replacements.insert(place, span.runs);
            }
            offset = span.range.end;
        }
        copy(part, offset..place_of_prose.range.end, &mut out);
        if self.nesting_overflow.is_some() {
            return PlaceholderRead { output: ReaderOutput::default(), replacements };
        }
        // The site names `marked` as the parser of the Markdown plugin, and JSDoc 4.0.5 builds markdown-it by default
        // (`getParser` in `lib/jsdoc/util/markdown.js`, markdown-it 14.3.3).
        // The reader reads the Markdown with `comrak` for both, as CommonMark with the tables of GFM and with raw HTML.
        // It reads no task list, no strikethrough and no linkify.
        // markdown-it reads `~~text~~` as strikethrough, and the reader retains the tildes as text.
        // The parser links no bare `http` or `https` URL.
        // `escapeUrls` in `util/markdown.js` escapes them before the parser reads the text, and markdown-it runs with
        // its option `linkify` off.
        // So the reader marks no URL, and the unit step masks each one.
        // The plugin has options for rendering: `breaks` from `hardwrap`, `highlight`, and the ids of headings from
        // `idInHeadings`.
        // The reader reads none of them, because it follows only the parsing of the tool.
        // markdown-it decodes the character references of Markdown text and leaves raw HTML as written.
        // A numeric character reference, such as `&#x1;`, can name a code point that HTML forbids.
        // For such a character reference, markdown-it produces U+FFFD.
        // `comrak` produces the code point, as CommonMark does.
        // No rule reads the difference.
        let output = gfm::blocks_of(&out, MARKDOWN).unwrap_or_else(|overflow| {
            self.nesting_overflow = Some(overflow);
            ReaderOutput::default()
        });
        PlaceholderRead { output, replacements }
    }

    /// Returns the parts of `place_of_prose` that the reader replaces, in order, with their runs.
    /// These are the markup inside a description and the inline tags with the label before each link.
    fn spans(&mut self, part: &Source, place_of_prose: &PlaceOfProse) -> Vec<ReplacementSpan> {
        let text = &part.text;
        let mut spans: Vec<ReplacementSpan> = place_of_prose
            .markup
            .iter()
            .map(|range| ReplacementSpan { range: range.clone(), runs: literal(part, range.clone(), Kind::Dropped) })
            .collect();
        // The markup of a place of prose is in the order of its starts.
        // `reach[k]` is the last end of its first `k` ranges.
        // A comment can contain thousands of tags, so a tag finds the markup before it by a binary search.
        let reach: Vec<usize> = std::iter::once(place_of_prose.range.start)
            .chain(place_of_prose.markup.iter().scan(place_of_prose.range.start, |last, range| {
                *last = (*last).max(range.end);
                Some(*last)
            }))
            .collect();
        // `inline_tags` finds each tag after the end of the one before, so no tag overlaps the tags before it.
        let mut last_tag = place_of_prose.range.start;
        for tag in inline::inline_tags(text, place_of_prose.range.clone()) {
            let before = place_of_prose.markup.partition_point(|range| range.start < tag.whole.end);
            // A range of markup that starts before the end of the tag overlaps it unless it ends before the tag.
            if reach[before] > tag.whole.start {
                continue;
            }
            // The label of a link starts after the markup and the tags before it.
            let from = reach[before].max(last_tag);
            let span = self.inline_tag(part, &tag, from);
            last_tag = span.range.end;
            spans.push(span);
        }
        spans.sort_by_key(|span| span.range.start);
        spans
    }

    /// Returns the range and the runs of the inline tag `tag`, with the label right before it when it accepts one.
    /// `from` is where the search for that label starts.
    ///
    /// `resolveLinks` in `lib/jsdoc/util/templateHelper.js` reads `{@link}`, `{@linkcode}`, `{@linkplain}` and
    /// `{@tutorial}`.
    /// A link obtains its label from `[label]` right before it, else from its content (`processLink`).
    /// The site assigns a tutorial the same labels as a link.
    /// `processTutorial` in JSDoc 4.0.5 accepts only `[label]`, and it reads the whole content as the name.
    /// The reader follows the site ([Inline tutorials](https://jsdoc.app/tags-inline-tutorial)).
    /// A target or a name is code with no label, and markup with one, because JSDoc then shows only the label.
    /// A label that `[label]` overrides is markup.
    /// The label of `{@linkcode}` is code, as the site says, whatever the template does with a URL.
    /// The site does not describe another inline tag.
    /// `jsdoc/README.md` reads a part that no documentation describes as prose, so the content of such a tag is prose.
    /// `resolveLinks` leaves it in the text, so the reader reads the Markdown in it as in a label.
    /// A list of the project can classify that content as code or as not prose.
    fn inline_tag(&mut self, part: &Source, tag: &Inline, from: usize) -> ReplacementSpan {
        let name = part.text[tag.name.clone()].to_lowercase();
        let close = tag.whole.end - 1..tag.whole.end;
        let head = tag.whole.start..tag.body.start;
        if !inline::reads(&name) {
            let mut runs = literal(part, head, Kind::Dropped);
            match listed(self.tags, &name) {
                Some(Content::Prose) | None => {
                    runs.extend(self.inline_text(part, tag.body.clone(), BraceEscapes::Strip));
                }
                Some(Content::Code) => runs.extend(literal(part, tag.body.clone(), Kind::Masked)),
                Some(Content::Markup) => runs.extend(literal(part, tag.body.clone(), Kind::Dropped)),
            }
            runs.extend(literal(part, close, Kind::Dropped));
            return ReplacementSpan { range: tag.whole.clone(), runs };
        }
        let is_code_label = name == "linkcode";
        let mut runs = Vec::new();
        let leading = inline::leading_label(&part.text, from, tag.whole.start);
        if let Some(leading) = &leading {
            let inner = leading.start + 1..leading.end - 1;
            runs.extend(literal(part, leading.start..inner.start, Kind::Dropped));
            if is_code_label {
                runs.extend(literal(part, inner.clone(), Kind::Masked));
            } else {
                runs.extend(self.inline_text(part, inner.clone(), BraceEscapes::Preserve));
            }
            runs.extend(literal(part, inner.end..leading.end, Kind::Dropped));
        }
        runs.extend(literal(part, head, Kind::Dropped));
        let split = inline::split_link(&part.text, tag.body.clone());
        let has_label = leading.is_some() || split.label.is_some();
        runs.extend(literal(part, tag.body.start..split.target.start, Kind::Dropped));
        runs.extend(literal(part, split.target.clone(), if has_label { Kind::Dropped } else { Kind::Masked }));
        match split.label {
            Some(label) if leading.is_none() => {
                runs.extend(literal(part, split.target.end..label.start, Kind::Dropped));
                if is_code_label {
                    runs.extend(literal(part, label.clone(), Kind::Masked));
                } else {
                    runs.extend(self.inline_text(part, label.clone(), BraceEscapes::Strip));
                }
                runs.extend(literal(part, label.end..tag.body.end, Kind::Dropped));
            }
            _ => runs.extend(literal(part, split.target.end..tag.body.end, Kind::Dropped)),
        }
        runs.extend(literal(part, close, Kind::Dropped));
        let start = leading.map_or(tag.whole.start, |leading| leading.start);
        ReplacementSpan { range: start..tag.whole.end, runs }
    }
}

fn copy(part: &Source, range: Range<usize>, out: &mut Source) {
    out.text.push_str(&part.text[range.clone()]);
    out.places.extend_from_slice(&part.places[range]);
}

/// Returns the bytes of `range` of `part` as written, in runs of `kind`, with a break for each line feed.
/// The function drops leading blanks on each line, as the HTML grammar and the Markdown grammar drop code indents.
/// It drops the blanks at the end of code too, so they add no byte of code.
fn literal(part: &Source, range: Range<usize>, kind: Kind) -> Vec<Run> {
    let mut text = &part.text[range.clone()];
    if kind == Kind::Masked {
        text = text.trim_end();
    }
    let mut runs = Vec::new();
    let mut is_line_start = true;
    for (offset, ch) in text.char_indices() {
        if ch == '\n' {
            if !runs.is_empty() {
                runs.push(Run::soft_break());
            }
            is_line_start = true;
        } else if !(is_line_start && matches!(ch, ' ' | '\t')) {
            is_line_start = false;
            push(&mut runs, kind, ch, part.places[range.start + offset]);
        }
    }
    runs
}

#[cfg(test)]
mod tests;
