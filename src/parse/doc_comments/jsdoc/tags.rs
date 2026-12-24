// SPDX-License-Identifier: MIT AND Apache-2.0
//! This module reads the block tags of a JSDoc text.
//! It finds where each tag starts and how its name interprets its content.
//! It also finds where the description in that content starts.
//! The functions follow JSDoc 4.0.5, whose source is in `lib/jsdoc/` of its package.
//!
//! This file ports code of JSDoc (Apache License 2.0), and Tersely changed it.

use std::ops::Range;

use super::text::{is_space, space_end, starts_line, trim};

/// This struct is a block tag of a text, as byte ranges of the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Part {
    /// This range runs from the byte after the `@` to the end of the name.
    pub(super) name: Range<usize>,
    /// This range runs from the first byte after the name and its blanks to the next tag.
    pub(super) body: Range<usize>,
}

pub(super) struct TagSplit {
    pub(super) description: Range<usize>,
    pub(super) tags: Vec<Part>,
}

/// Returns the main description of `text` and its block tags, as `toTags` in `lib/jsdoc/doclet.js` splits them.
///
/// The site separates block tags by line breaks ([Block and inline tags](https://jsdoc.app/about-block-inline-tags)).
/// `toTags` writes `\@` for each `@` that `/^(\s*)@(\S)/gm` finds, and then splits the text at each `\@`.
/// So it also splits at a backslash and an `@` that the text contains in a line.
/// The site describes no such split, and the reader follows the site.
/// A tag starts only at an `@` that follows the blanks at the start of a line and precedes a non-blank character.
/// It starts there also inside a fence or an HTML element.
/// The name is the run of characters other than blanks after the `@`, so `@param{T}` names the tag `param{T}`.
/// A tag with empty content still ends the tag before it.
/// The text before the first tag is the main description, which `fixDescription` assigns to `@description`.
pub(super) fn split(text: &str) -> TagSplit {
    let mut heads: Vec<usize> = Vec::new();
    let mut at = 0;
    while at < text.len() {
        if starts_line(text, 0, at) {
            let blanks = space_end(text, at, text.len());
            if text[blanks..].starts_with('@')
                && let Some(next) = text[blanks + 1..].chars().next()
                && !is_space(next)
            {
                heads.push(blanks);
                at = blanks + 1 + next.len_utf8();
                continue;
            }
        }
        at += text[at..].chars().next().map_or(1, char::len_utf8);
    }
    let description = 0..heads.first().copied().unwrap_or(text.len());
    let tags = heads
        .iter()
        .enumerate()
        .map(|(index, &head)| {
            let next = heads.get(index + 1).copied().unwrap_or(text.len());
            let name_end = text[head + 1..next].find(is_space).map_or(next, |offset| head + 1 + offset);
            Part { name: head + 1..name_end, body: space_end(text, name_end, next)..next }
        })
        .collect();
    TagSplit { description, tags }
}

/// This enum records whether a described block tag accepts a name besides its type expression.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TagNamePresence {
    WithName,
    WithoutName,
}

/// This enum records how the name of a block tag interprets its content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reading {
    /// The content is a description of prose.
    Prose,
    /// The content contains a type in braces, an optional name per `TagNamePresence`, and a description of prose.
    Described(TagNamePresence),
    /// The content is a caption and code.
    Example,
    /// The content is a namepath, or free text that contains a blank.
    NamepathOrText,
    /// The content is a name and then a description of prose.
    Named(Name),
    /// The content is a value and contains no prose.
    Nothing,
}

/// This enum is the form of the name that starts the content of a tag of `Reading::Named`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Name {
    /// The name is one word: a namepath, a module name or a tutorial identifier.
    Word,
    /// The name is a type in braces, or one word when no brace opens the content.
    Type,
    /// The name is `<that namepath> as <this namepath>`, or one word when no `as` follows the first namepath.
    Borrows,
    /// The name is the declaration of type parameters of `@template`: a type in braces, and then names and
    /// `[name=default]` parts that commas separate.
    Template,
    /// The name is the import declaration of `@import`: `{ A, B } from "a"`, `* as ns from "a"` or `a from "a"`, with
    /// its attributes.
    Import,
}

/// Returns the reading of the block tag whose name, in lowercase, is `name`, or `None` for a tag outside the
/// dictionaries.
///
/// The names and synonyms are those of `lib/jsdoc/tag/dictionary/definitions.js`, which `lookUp` and `normalise` in
/// `lib/jsdoc/tag/dictionary.js` read without case.
/// The reading of each derives from the table of `jsdoc/README.md`.
/// The reader reads every description as Markdown, because people write JSDoc comments in Markdown.
/// The plugin `markdown` of JSDoc reads only some tags ([Markdown plugin](https://jsdoc.app/plugins-markdown)).
/// `@author` is Markdown on the site, and its value is a name and an address, so it produces no block.
/// `@polymerBehavior` is in the dictionary of Closure, and `jsdoc/README.md` names it with the tags of Closure.
pub(super) fn reading(name: &str) -> Option<Reading> {
    Some(match name {
        // The first six name a description.
        // The documentation names no value for the others, or calls it text, so their content is prose.
        // Configuring JSDoc names the dictionary of Closure and specifies no syntax for its tags.
        // So their content is prose too.
        // `validate` in `lib/jsdoc/tag/validator.js` warns that JSDoc 4.0.5 ignores a value of a tag with
        // `mustNotHaveValue` in `definitions.js`.
        // That applies to the tags of the flags, such as `@abstract` and `@private`, but not to `@inner`, `@instance`
        // and `@static`.
        // The guide specifies no text for these tags, so content is prose here whatever the tool does with it.
        // The text after `@overload` is a description, and no name or type precedes it (`parseOverloadTag` in
        // TypeScript 7.0.2).
        "description" | "desc" | "classdesc" | "file" | "fileoverview" | "overview" | "summary" | "deprecated"
        | "todo" | "copyright" | "since" | "license" | "abstract" | "virtual" | "async" | "generator" | "global"
        | "hideconstructor" | "ignore" | "inheritdoc" | "inner" | "instance" | "override" | "package" | "private"
        | "protected" | "public" | "readonly" | "static" | "undocumented" | "define" | "dict" | "export"
        | "externs" | "final" | "implicitcast" | "modifies" | "noalias" | "nocollapse" | "nocompile"
        | "nosideeffects" | "polymer" | "polymerbehavior" | "preserve" | "record" | "struct" | "suppress"
        | "unrestricted" | "overload" => Reading::Prose,
        "param" | "arg" | "argument" | "property" | "prop" => Reading::Described(TagNamePresence::WithName),
        // The handbook writes the type of `@type`, `@enum` and `@satisfies` in braces, and the site writes
        // `@type {typeName}` with no text after it.
        // TypeScript 7.0.2 also accepts a type with no braces in `parseTypeTag` and `parseEnumTag`.
        // `parseSatisfiesTag` needs the braces.
        // JSDoc 4.0.5 accepts a type with no braces (`onTagText` of `type` in `definitions.js`), and it forbids a
        // description on `@type` (`mustNotHaveDescription`).
        // The guides do not write those forms and the reader follows the guides, so the content of such a tag is prose.
        // The page of `@enum` names no words after the type, so those words are prose.
        "returns" | "return" | "throws" | "exception" | "yields" | "yield" | "enum" | "type" | "satisfies" => {
            Reading::Described(TagNamePresence::WithoutName)
        }
        // The site specifies `@class [<type> <name>]`, and the others accept a type and a name in `definitions.js`.
        // `@module` and `@namespace` accept no name there, and JSDoc uses the rest of the text as the name.
        // The class handler of JSDoc 4.0.5 (`onTagged` of `class`) reads two words after `@class` as `@classdesc`.
        // The reader follows the site, so the second word starts the description for each of these tags.
        // The site names no words after the name, so they are prose.
        // `jsdoc/README.md` reads a name of one word and the words after it as prose for each.
        "class" | "constructor" | "constant" | "const" | "member" | "var" | "module" | "namespace" | "typedef" => {
            Reading::Described(TagNamePresence::WithName)
        }
        // The site specifies `@see <namepath>` and `@see <text>`, and JSDoc retains the content as one string.
        // A namepath contains no blank, so `jsdoc/README.md` reads content with a blank as the text.
        "see" => Reading::NamepathOrText,
        "example" => Reading::Example,
        // jsdoc.app specifies `@augments <namepath>` and `@this <namePath>`, and the handbook of TypeScript specifies
        // `@extends {Set<T>}`, `@implements {Print}` and `@this {HTMLElement}`.
        "implements" | "augments" | "extends" | "this" => Reading::Named(Name::Type),
        "borrows" => Reading::Named(Name::Borrows),
        "template" => Reading::Named(Name::Template),
        "import" => Reading::Named(Name::Import),
        "alias" | "constructs" | "event" | "exports" | "external" | "host" | "fires" | "emits" | "function"
        | "func" | "method" | "interface" | "lends" | "listens" | "memberof" | "memberof!" | "mixes" | "mixin"
        | "name" | "requires" | "tutorial" | "callback" => Reading::Named(Name::Word),
        "also" | "access" | "author" | "default" | "defaultvalue" | "kind" | "variation" | "version" => {
            Reading::Nothing
        }
        _ => return None,
    })
}

/// Returns the start of the description in the content `body` of a tag that accepts a type and optionally a name.
/// The content before the description is the type, the name, its default and the dash, which are markup.
///
/// The type is the braces right after the tag, or, for a tag with a name, right after the name (`type_expression`).
/// This function follows `getTagInfo` in `lib/jsdoc/tag/type.js` from there on.
/// It removes the type from the text.
/// Then `splitName` in `lib/jsdoc/name.js` reads the name at the start of the rest.
/// `getTagInfo` also removes each `{@type}`, which overrides the type.
/// The site describes no inline tag `@type`, so the reader leaves it in the description as an unknown inline tag.
pub(super) fn description_start(text: &str, body: Range<usize>, name_presence: TagNamePresence) -> Option<usize> {
    let type_range = type_expression(text, body.clone(), name_presence);
    let mut view = String::new();
    let mut index = Vec::new();
    for (offset, ch) in text[body.clone()].char_indices() {
        let at = body.start + offset;
        if type_range.as_ref().is_some_and(|range| range.contains(&at)) {
            continue;
        }
        view.push(ch);
        index.extend(at..at + ch.len_utf8());
    }
    let trimmed_range = trim(&view, 0..view.len());
    let rest = &view[trimmed_range.clone()];
    let start = match name_presence {
        TagNamePresence::WithName => split_name(rest).map(|start| trimmed_range.start + start),
        TagNamePresence::WithoutName => Some(trimmed_range.start),
    };
    start.filter(|&start| start < trimmed_range.end).map(|start| index[start])
}

/// Returns the range of the type in braces of the content `body`, which `trim` has cut at both ends.
///
/// The site places the type right after the tag: `@param {string} somebody Somebody's name.` and `@type {typeName}`.
/// `extractTypeExpression` in `lib/jsdoc/tag/type.js` selects the first `{` that precedes a character other than `@`.
/// It searches the whole text, and it ends the type at the brace that balances the first one.
/// The reader follows the site, so a type is only the braces that open the content.
/// For a tag with a name, it is also the braces right after the name and its dash.
/// A `{x}` later in the text is prose.
/// A backslash skips the character after it.
/// A first `{` that no brace balances produces no type, and the reader searches for no other.
fn type_expression(text: &str, body: Range<usize>, name_presence: TagNamePresence) -> Option<Range<usize>> {
    let rest = &text[body.clone()];
    let candidate = if opens_type(rest) {
        body.start
    } else if name_presence == TagNamePresence::WithName {
        let after = body.start + split_name(rest)?;
        opens_type(&text[after..body.end]).then_some(after)?
    } else {
        return None;
    };
    balanced_braces_range(text, candidate, body.end)
}

/// Reports whether `text` starts with a `{` that precedes a character other than `@`.
fn opens_type(text: &str) -> bool {
    text.strip_prefix('{').and_then(|rest| rest.chars().next()).is_some_and(|next| next != '@')
}

/// Returns the range from the `{` at the byte `open` of `text` to the brace that balances it, before the byte `end`.
fn balanced_braces_range(text: &str, open: usize, end: usize) -> Option<Range<usize>> {
    let mut depth = 1;
    let mut chars = text[open + 1..end].char_indices();
    while let Some((offset, ch)) = chars.next() {
        match ch {
            '\\' => {
                chars.next();
            }
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return Some(open..open + 1 + offset + 1);
        }
    }
    None
}

/// Returns the start of the words after the name of the content `body` of a tag that `Reading::Named` reads.
/// It returns `None` when no word follows.
/// `body` has no blank at either end.
/// The site specifies a name and no words after it for each such tag, so the words are prose.
/// JSDoc 4.0.5 uses the whole text as the name for some of these tags, such as `@alias` (`doclet.alias = value` in
/// `definitions.js`).
/// It uses the first word for others, such as `@exports`, `@mixes`, `@constructs` and `@requires` (`firstWordOf`).
/// The reader follows the site for each.
/// The braces of a type are in `@implements` (`@implements {typeExpression}`) on the site, and in `@extends`,
/// `@augments` and `@this` in the JSDoc Reference of TypeScript.
/// The pages of `@callback` and of the other tags specify a name and no braces.
/// So braces that open the content of such a tag are prose, and the whole content is prose.
/// `@callback {Type} name` is a form of JSDoc 4.0.5 and Closure, and the reader follows the site.
pub(super) fn text_start_after_name(text: &str, body: Range<usize>, form: Name) -> Option<usize> {
    let rest = &text[body.clone()];
    if matches!(form, Name::Word | Name::Borrows) && rest.starts_with('{') {
        return Some(body.start);
    }
    match form {
        Name::Template => return template_end(text, body.start, body.end),
        Name::Import => return import_end(text, body.start, body.end),
        Name::Word | Name::Type | Name::Borrows => {}
    }
    let word = |from: usize| text[from..body.end].find(is_space).map_or(body.end, |offset| from + offset);
    let mut end = match form {
        Name::Type if opens_type(rest) => {
            balanced_braces_range(text, body.start, body.end).map_or(word(body.start), |range| range.end)
        }
        Name::Word | Name::Type | Name::Borrows | Name::Template | Name::Import => word(body.start),
    };
    if form == Name::Borrows {
        // `parseBorrows` in `definitions.js` reads `@borrows <that namepath> as <this namepath>`.
        let blanks = space_end(text, end, body.end);
        if blanks > end && text[blanks..body.end].starts_with("as") {
            let after_as = blanks + "as".len();
            let names = space_end(text, after_as, body.end);
            if names > after_as && names < body.end {
                end = text[names..body.end].find(is_space).map_or(body.end, |offset| names + offset);
            }
        }
    }
    let start = space_end(text, end, body.end);
    (start < body.end).then_some(start)
}

/// Returns the start of the description of `@template` in the content that runs from `start` to `end`.
///
/// The handbook writes `@template T,U,V`, `@template {string} K - K must be a string` and `@template [T=object]`.
/// `parseTemplateTag` in TypeScript 7.0.2 reads a type in braces, and then type parameters that commas separate.
/// A type parameter is a name, with modifiers before it, or `[name=default]`, and the description follows the last one.
/// The handbook places a dash between the parameters and the text, as `@param` does, and `parseTemplateTag` retains the
/// dash in the description.
/// The reader follows the handbook, so the dash is a separator.
fn template_end(text: &str, start: usize, end: usize) -> Option<usize> {
    let mut at = start;
    if opens_type(&text[at..end]) {
        at = balanced_braces_range(text, at, end).map_or(at, |range| range.end);
    }
    loop {
        at = space_end(text, at, end);
        let rest = &text[at..end];
        if rest.starts_with('[') {
            at = bracket_end(text, at, end).unwrap_or_else(|| word_end(text, at + 1, end));
        } else {
            // `parseModifiers` reads `const`, `in` and `out` before a name.
            loop {
                let after = word_end(text, at, end);
                let next = space_end(text, after, end);
                if matches!(&text[at..after], "const" | "in" | "out")
                    && next > after
                    && word_end(text, next, end) > next
                {
                    at = next;
                } else {
                    at = after;
                    break;
                }
            }
        }
        let next = space_end(text, at, end);
        if text[next..end].starts_with(',') {
            at = next + 1;
        } else {
            break;
        }
    }
    let mut start = space_end(text, at, end);
    if text[start..end].starts_with('-') && text[start + 1..end].chars().next().is_none_or(is_space) {
        start = space_end(text, start + 1, end);
    }
    (start < end).then_some(start)
}

/// Returns the end of the run of identifier characters that starts at `at`, before `end`.
fn word_end(text: &str, at: usize, end: usize) -> usize {
    text[at..end]
        .char_indices()
        .find(|&(_, ch)| !(ch.is_alphanumeric() || ch == '_' || ch == '$'))
        .map_or(end, |(offset, _)| at + offset)
}

/// Returns the end of the `[...]` that starts at the byte `open`, or `None` when no `]` closes it.
/// Brackets nest inside it, as in `[T=string[]]`, and a part in quotation marks can contain a bracket.
fn bracket_end(text: &str, open: usize, end: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote = None;
    let mut chars = text[open..end].char_indices();
    while let Some((offset, ch)) = chars.next() {
        if let Some(mark) = quote {
            if ch == '\\' {
                chars.next();
            } else if ch == mark {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' | '`' => quote = Some(ch),
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + offset + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// Returns the start of the description of `@import` in the content that runs from `start` to `end`.
/// It returns `None` when no description follows, and when the content contains no import declaration.
///
/// The handbook writes `@import {Pet} from "./types"`.
/// `parseImportTag` in TypeScript 7.0.2 reads an import declaration.
/// It has a default name, then `* as name` or a list of names in braces, then `from` and the module in quotation marks.
/// Attributes after `with` or `assert` end it, and so does a semicolon.
/// The description follows the declaration.
/// `parseImportTag` continues after a missing part, and the reader cannot, so content with no declaration has no prose.
fn import_end(text: &str, start: usize, end: usize) -> Option<usize> {
    let mut at = start;
    let word = |at: usize| word_end(text, at, end);
    let mut has_clause = false;
    if word(at) > at {
        at = word(at);
        has_clause = true;
        let next = space_end(text, at, end);
        if text[next..end].starts_with(',') {
            at = space_end(text, next + 1, end);
        } else {
            at = next;
        }
    }
    let rest = &text[at..end];
    if rest.starts_with('*') {
        at = space_end(text, at + 1, end);
        if !text[at..end].starts_with("as") || word(at) != at + 2 {
            return None;
        }
        at = space_end(text, at + 2, end);
        if word(at) == at {
            return None;
        }
        at = word(at);
        has_clause = true;
    } else if rest.starts_with('{') {
        at = quoted_braces_end(text, at, end)?;
        has_clause = true;
    }
    at = space_end(text, at, end);
    if has_clause {
        if !text[at..end].starts_with("from") || word(at) != at + 4 {
            return None;
        }
        at = space_end(text, at + 4, end);
    }
    at = string_end(text, at, end)?;
    // `tryParseImportAttributes` accepts `assert` only on the line of the module.
    let next = space_end(text, at, end);
    let keyword =
        ["with", "assert"].into_iter().find(|key| text[next..end].starts_with(key) && word(next) == next + key.len());
    if let Some(key) = keyword
        && (key == "with" || !text[at..next].contains(['\n', '\r']))
    {
        let open = space_end(text, next + key.len(), end);
        if text[open..end].starts_with('{') {
            at = quoted_braces_end(text, open, end)?;
        }
    }
    // The handbook writes no semicolon, and a declaration can end in one.
    // `parseImportTag` leaves the semicolon in the description, and the reader treats it as part of the declaration.
    let next = space_end(text, at, end);
    if text[next..end].starts_with(';') {
        at = next + 1;
    }
    let after = space_end(text, at, end);
    (after < end).then_some(after)
}

/// Returns the end of the string in quotation marks that starts at the byte `at`, or `None` when none starts there.
fn string_end(text: &str, at: usize, end: usize) -> Option<usize> {
    let quote = text[at..end].chars().next().filter(|ch| matches!(ch, '"' | '\''))?;
    let mut chars = text[at + 1..end].char_indices();
    while let Some((offset, ch)) = chars.next() {
        if ch == '\\' {
            chars.next();
        } else if ch == quote {
            return Some(at + 1 + offset + 1);
        }
    }
    None
}

/// Returns the end of the braces that start at the byte `open`, where a string in quotation marks can contain a brace.
fn quoted_braces_end(text: &str, open: usize, end: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut at = open;
    while at < end {
        let ch = text[at..end].chars().next()?;
        match ch {
            '"' | '\'' => {
                at = string_end(text, at, end)?;
                continue;
            }
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(at + 1);
                }
            }
            _ => {}
        }
        at += ch.len_utf8();
    }
    None
}

/// Returns the start of the description in `rest`, the trimmed text of a tag after its type, or `None` when it has
/// none.
/// This follows `splitName` in `lib/jsdoc/name.js`.
/// A name in brackets can contain brackets, and quotation marks in which a backslash escapes, as
/// `splitNameMatchingBrackets` reads them.
/// When they do not close, the name is `\[[^\]]+\]` or `\S+` of `REGEXP_NAME_DESCRIPTION`.
fn split_name(rest: &str) -> Option<usize> {
    if rest.starts_with('[')
        && let Some(close) = matching_bracket(rest)
    {
        // `splitNameMatchingBrackets` matches `REGEXP_DESCRIPTION`, which has no anchor at its start, from the `]`.
        // So text right after the `]`, such as `x` in `[a]x - y`, is neither the name nor the description.
        // The expression matches at the characters of the text, so the search steps over each character.
        let after = rest[close..].char_indices().map(|(offset, _)| close + offset).chain([rest.len()]);
        return after.map(|at| description_at(rest, at)).find(|match_result| *match_result != Match::None)?.start();
    }
    if rest.starts_with('[')
        && let Some(close) = rest[1..].find(']').filter(|&offset| offset > 0).map(|offset| offset + 1)
        && let match_result = description_at(rest, close + 1)
        && match_result != Match::None
    {
        return match_result.start();
    }
    // The text has no blanks at its end, so the first run without blanks is the name, and the group after it matches.
    let name_end = rest.find(is_space).unwrap_or(rest.len());
    description_at(rest, name_end).start()
}

/// Returns the `]` that closes the `[` at the start of `rest`, as `splitNameMatchingBrackets` finds it, or `None`.
fn matching_bracket(rest: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote = None;
    let mut chars = rest.char_indices();
    while let Some((at, ch)) = chars.next() {
        if let Some(open) = quote {
            if ch == '\\' {
                chars.next();
            } else if ch == open {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => {}
        }
    }
    None
}

/// This enum is what `(?:(?:[ \t]*\-\s*|\s+)(\S[\s\S]*))?$` of `lib/jsdoc/name.js` matches at a byte of a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Match {
    /// The description starts at this byte.
    Description(usize),
    /// The expression matches the end of the text, with no description.
    End,
    /// The expression does not match there.
    None,
}

impl Match {
    fn start(self) -> Option<usize> {
        match self {
            Self::Description(start) => Some(start),
            Self::End | Self::None => None,
        }
    }
}

/// Returns what the expression of `Match` matches at the byte `at` of `rest`.
/// A dash on the line of the name is the separator, and a dash on a later line starts the description.
/// The comment of `splitName` says so.
fn description_at(rest: &str, at: usize) -> Match {
    let dash = at + rest[at..].len() - rest[at..].trim_start_matches([' ', '\t']).len();
    if rest[dash..].starts_with('-') {
        let start = space_end(rest, dash + 1, rest.len());
        if start < rest.len() {
            return Match::Description(start);
        }
    }
    if rest[at..].starts_with(is_space) {
        let start = space_end(rest, at, rest.len());
        if start < rest.len() {
            return Match::Description(start);
        }
    }
    if at == rest.len() { Match::End } else { Match::None }
}

/// Returns the range of the caption of the example `body`, between `<caption>` and `</caption>`, or `None`.
/// This follows `/^\s*<caption>([\s\S]+?)<\/caption>(\s*[\n\r])([\s\S]+)$/i` in `templates/default/publish.js`.
/// A caption needs a line break and code after it, so a caption on the line of its code is code.
/// The caption ends at the first `</caption>` after which the expression can match.
pub(super) fn caption(text: &str, body: Range<usize>) -> Option<Range<usize>> {
    let example = &text[body.clone()];
    let lower = example.to_ascii_lowercase();
    let open = "<caption>".len();
    if !lower.starts_with("<caption>") {
        return None;
    }
    let mut from = open + example[open..].chars().next()?.len_utf8();
    while let Some(offset) = lower[from..].find("</caption>") {
        let close = from + offset;
        let after = &example[close + "</caption>".len()..];
        let blanks = space_end(after, 0, after.len());
        if after[..blanks].char_indices().any(|(at, ch)| matches!(ch, '\n' | '\r') && at + 1 < after.len()) {
            return Some(body.start + open..body.start + close);
        }
        from = close + 1;
    }
    None
}

/// Returns the end of the content of `@example` that starts at `body.start`.
/// `@example` retains its blanks (`keepsWhitespace` in `definitions.js`), so `trim` in `lib/jsdoc/tag.js` removes only
/// trailing `\n`, `\r` and `\u{c}`.
pub(super) fn example_end(text: &str, body: Range<usize>) -> usize {
    body.start + text[body].trim_end_matches(['\n', '\r', '\u{c}']).len()
}
