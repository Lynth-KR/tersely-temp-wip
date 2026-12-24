// SPDX-License-Identifier: MIT AND Apache-2.0 WITH Swift-exception
//! This module determines how the name of a callout classifies the bullet item that contains it.
//!
//! A callout is a bullet item in a list right under the document.
//! Its first paragraph opens with text that contains a colon.
//! DocC extracts the item from the list in two passes, and the tables below follow them.
//! `TaggedListItemExtractor.visitDocument` extracts the items whose whole name is an aside kind.
//! `visitListItem` extracts the items that have a known tag, by the first word of their name.
//! Both are in `Sources/SwiftDocC/Utility/MarkupExtensions/ListItemExtractor.swift` of swift-docc.
//!
//! This file ports code of Swift, swift-markdown and swift-docc (Apache License 2.0), and Tersely changed it.

use super::{Content, ProjectTags, listed};

/// This enum represents how the name of a callout classifies its item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// The description is prose in a block quote, as the description of an aside is.
    Aside,
    /// The item contains a value, such as a date or a name, and no prose, as `README.md` says.
    Value,
    /// The description is prose in a paragraph: `Returns`, `Throws`, or `Parameter` with a name.
    Description,
    /// The item is an outline of parameters, whose nested items are the parameters.
    Outline,
    /// The project names the callout in `[doc-comments.docc]`.
    Project(Content),
}

/// These are the lowercased raw values of the aside kinds of `Aside.Kind.allCases` in `Aside.swift` of swift-markdown
/// that a page describes.
/// Their bodies are explanations, as the Quick Help reference describes them.
/// `MutatingVariant` and `NonMutatingVariant` are in that table too, and no page describes them.
/// So the whole item of such a name, label included, is an ordinary item, which is prose.
const ASIDES: &[&str] = &[
    "note",
    "tip",
    "important",
    "experiment",
    "warning",
    "attention",
    "bug",
    "complexity",
    "invariant",
    "postcondition",
    "precondition",
    "remark",
    "requires",
    "todo",
];

/// These are the aside kinds whose bodies are values: a name, a date, a version or a reference.
/// The Quick Help reference describes their bodies as values (`Author.html`, `Since.html` and `SeeAlso.html`).
/// `README.md` does not treat a value as prose.
/// `SeeAlso` has no space in its name, because DocC derives the kind from the whole name.
const VALUES: &[&str] = &["author", "authors", "copyright", "date", "seealso", "since", "version"];

/// Reports whether the label `name` of a block quote is a value kind.
/// The guide says that the type of an aside is case insensitive.
/// A bullet item compares the name without its case, which `classify` does.
/// `Aside.init(BlockQuote)` of swift-markdown compares the raw value of `Aside.Kind` exactly.
/// So there `> author:` is a kind of its own and not a value.
/// The reader follows the guide.
pub(super) fn is_value_of_quote(name: &str) -> bool {
    VALUES.contains(&name.to_lowercase().as_str())
}

/// Reports whether the text `name` before the first colon of a block quote names an aside that a page describes.
/// The guide names `Note`, `Important`, `Warning`, `Tip` and `Experiment`, and the Quick Help reference names the other
/// kinds of `ASIDES` and of `VALUES`.
/// `Throws` is a kind too, because `TaggedListItemExtractor.visitDocument` converts `- Throws:` into an aside.
/// The match ignores the case, as that of a bullet item does.
/// Any other text before a colon is prose.
pub(super) fn is_label_of_quote(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower == "throws" || ASIDES.contains(&lower.as_str()) || VALUES.contains(&lower.as_str())
}

/// Returns how the callout named `name` classifies its item, with the settings `tags` of the project.
///
/// `name` is the text from the first byte that is not a space to the first colon.
/// Each callout matches the whole name, case insensitively, so `Note :` and `Returns the page` are not callouts.
/// A `Parameter` has one name after it, as the guide shows.
/// For the kinds of DocC that no documentation describes, such as `DictionaryKey` and `HTTPBody`, their item remains an
/// ordinary list item, which is prose.
pub(super) fn classify(name: &str, tags: &ProjectTags) -> Option<Kind> {
    let lower = name.to_lowercase();
    if VALUES.contains(&lower.as_str()) {
        return Some(Kind::Value);
    }
    if ASIDES.contains(&lower.as_str()) {
        return Some(Kind::Aside);
    }
    // The guide describes a `Throws` section like a `Returns` section, so its description is a paragraph.
    // `TaggedListItemExtractor.visitDocument` in swift-docc eef84f8 converts the item into an aside.
    // The reader follows the guide.
    if lower == "throws" {
        return Some(Kind::Description);
    }
    // The guide shows `Returns`, `Parameters` and `Parameter` with one name after it, so only these forms are callouts.
    // `KnownTag.init` of swift-docc extracts the first word of the name instead.
    // So there `Returns the page` is a `Returns` callout too, and `Parameter x y` is the parameter `x y`.
    // The guide does not describe such a name, so the text of its label is prose, as the words of an author.
    match lower.as_str() {
        "returns" => return Some(Kind::Description),
        "parameters" => return Some(Kind::Outline),
        _ => {}
    }
    if let Some((first, second)) = name.split_once(' ')
        && first.eq_ignore_ascii_case("parameter")
        && !second.is_empty()
        && !second.contains(char::is_whitespace)
    {
        return Some(Kind::Description);
    }
    listed(tags, &lower).map(Kind::Project)
}
