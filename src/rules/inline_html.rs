// SPDX-License-Identifier: MIT
//! This module implements the `inline-html` rule, which limits the HTML tags in a sentence to elements of phrasing.

use crate::outcome::diagnostic::{Explanation, Finding, RuleDoc, RuleScope};
use crate::parse::{CodeMark, HtmlTag, Syntax};
use crate::rules::{CheckContext, Rule};
use crate::text::position::CharCount;

/// A sentence can contain these elements, because each of them formats a part of its text and hides none of it.
const SENTENCE_ELEMENTS: &[&str] = &[
    "a", "abbr", "b", "bdi", "bdo", "br", "cite", "code", "del", "dfn", "em", "i", "img", "ins", "kbd", "mark", "q",
    "s", "samp", "small", "span", "strong", "sub", "sup", "time", "tt", "u", "var", "wbr",
];

/// These are the other elements of the HTML standard, with the obsolete ones that it lists.
const OTHER_ELEMENTS: &[&str] = &[
    "acronym",
    "address",
    "applet",
    "area",
    "article",
    "aside",
    "audio",
    "base",
    "basefont",
    "bgsound",
    "big",
    "blink",
    "blockquote",
    "body",
    "button",
    "canvas",
    "caption",
    "center",
    "col",
    "colgroup",
    "data",
    "datalist",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "embed",
    "fieldset",
    "figcaption",
    "figure",
    "font",
    "footer",
    "form",
    "frame",
    "frameset",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hgroup",
    "hr",
    "html",
    "iframe",
    "input",
    "isindex",
    "keygen",
    "label",
    "legend",
    "li",
    "link",
    "listing",
    "main",
    "map",
    "marquee",
    "math",
    "menu",
    "menuitem",
    "meta",
    "meter",
    "multicol",
    "nav",
    "nextid",
    "nobr",
    "noembed",
    "noframes",
    "noscript",
    "object",
    "ol",
    "optgroup",
    "option",
    "output",
    "p",
    "param",
    "picture",
    "plaintext",
    "pre",
    "progress",
    "rb",
    "rp",
    "rt",
    "rtc",
    "ruby",
    "script",
    "search",
    "section",
    "select",
    "selectedcontent",
    "slot",
    "source",
    "spacer",
    "strike",
    "style",
    "summary",
    "svg",
    "table",
    "tbody",
    "td",
    "template",
    "textarea",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "track",
    "ul",
    "video",
    "xmp",
];

/// This rule reports a tag in a sentence if `SENTENCE_ELEMENTS` does not contain its name.
/// A parser reads `<pid>` as a tag, so the name silently disappears from the text that the other rules read.
/// The text after a tag such as `<table>` or `<script>` disappears too.
/// In a traditional Javadoc comment, this rule also accepts the elements of `OTHER_ELEMENTS`.
pub(crate) struct InlineHtml;

impl InlineHtml {
    /// Returns the message for `tag`, or `None` if the tag can occur where it does.
    fn message(tag: &HtmlTag) -> Option<String> {
        let name = tag.name.to_ascii_lowercase();
        let is_element = OTHER_ELEMENTS.contains(&name.as_str());
        // A traditional Javadoc comment is HTML, so each element can occur in it.
        let is_javadoc = tag.syntax == Syntax::JavadocHtml;
        if SENTENCE_ELEMENTS.contains(&name.as_str()) || is_javadoc && is_element {
            return None;
        }
        let code_mark = if is_javadoc { CodeMark::JavadocTag } else { CodeMark::Backticks };
        let notation = code_mark.text_notation()?;
        let code_remedy = format!("mark it as code with {notation}");
        let source = format!("{}{}>", tag.opener(), tag.name);
        Some(if is_element {
            format!("the HTML tag `{source}` in a sentence: {code_remedy}, or move the element to a block of its own")
        } else {
            format!("`{source}` has the form of an HTML tag, so no rule reads it as text: {code_remedy}")
        })
    }
}

impl Rule for InlineHtml {
    fn id(&self) -> &'static str {
        "inline-html"
    }

    fn description(&self) -> &'static str {
        "An HTML tag in a sentence that does not format a part of the sentence, such as `<pid>` or `<table>`."
    }

    fn scope(&self) -> RuleScope {
        RuleScope::Prose
    }

    fn doc(&self) -> RuleDoc {
        RuleDoc {
            file_name: "a.md",
            bad_example: "Send the signal to <pid> first.\n".to_string(),
            good_example: "Send the signal to `<pid>` first.\n".to_string(),
            explanation: Explanation {
                coverage: &[
                    "The rule reports an HTML tag in a sentence of Markdown.",
                    "A tag that formats a part of the sentence, such as `kbd`, `sub` or `br`, is no finding.",
                    "It reads a Markdown file, a plain comment, and a doc comment of a Markdown format, such as rustdoc, PHPDoc or Doxygen.",
                    "An end tag is a finding only without its start tag in the same paragraph.",
                    "",
                    "In a `/** */` comment of Java with `java = \"javadoc\"` in `[doc-formats]`, each element of HTML is correct.",
                    "There, only a tag that is no element of HTML is a finding, such as `<pid>`.",
                    "",
                    "These texts are no findings:",
                    "",
                    "- An HTML block or an HTML comment",
                    "- A tag in a paragraph without text, such as a logo in a link",
                ],
                reason: &[
                    "A parser of Markdown reads `<pid>` as a tag, so the name is missing from the text that the other rules read.",
                    "The text inside `<table>` or `<script>` is missing too.",
                ],
                resolution: &["- Mark the text as code.", "- Move the HTML element to a block of its own."],
            },
        }
    }

    fn check(&self, ctx: &CheckContext<'_>, findings: &mut Vec<Finding>) {
        for tag in &ctx.prose.html_tags {
            if let Some(message) = Self::message(tag) {
                let mut finding = self.finding_at(ctx, tag.place, message);
                finding.length = CharCount::new(tag.opener().len() + tag.name.chars().count());
                findings.push(finding);
            }
        }
    }
}
