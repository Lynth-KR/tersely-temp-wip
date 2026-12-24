// SPDX-License-Identifier: MIT

use super::*;
use crate::parse::comments_of;
use crate::parse::extract::CommentKind;
use crate::parse::ir::blocks::BlockList;

/// Returns the scope and the text of each block of the doc comments of the JavaScript source `text`.
/// Masked text is in backticks.
/// Dropped text is absent.
/// A break is `|`.
fn read_with(text: &str, tags: &ProjectTags) -> Vec<(Scope, String)> {
    let mut blocks = Vec::new();
    for comment in
        comments_of("a.js", text).unwrap_or_default().iter().filter(|comment| comment.kind == CommentKind::Doc)
    {
        for block in read(comment, tags).blocks {
            blocks.push((block.scope, render_runs(&block.runs)));
        }
    }
    blocks
}

fn render_runs(runs: &[Run]) -> String {
    let mut summary = String::new();
    for run in runs {
        match run.kind {
            Kind::Prose => summary.push_str(&run.text),
            Kind::Masked => {
                summary.push('`');
                summary.push_str(&run.text);
                summary.push('`');
            }
            Kind::Dropped => {}
            Kind::Break(_) => summary.push('|'),
        }
    }
    summary.trim_matches([' ', '|']).to_string()
}

static NO_TAGS: ProjectTags = ProjectTags::new(Vec::new(), Vec::new(), Vec::new());

/// Returns the text of each block of a comment whose lines after ` * ` are `lines`, with the project tags `tags`.
fn doc_with(lines: &[&str], tags: &ProjectTags) -> Vec<String> {
    let mut text = "/**\n".to_string();
    for line in lines {
        text.push_str(" * ");
        text.push_str(line);
        text.push('\n');
    }
    text.push_str(" */\nfunction f() {}\n");
    read_with(&text, tags).into_iter().map(|(_, summary)| summary).collect()
}

fn doc(lines: &[&str]) -> Vec<String> {
    doc_with(lines, &NO_TAGS)
}

fn texts(text: &str) -> Vec<String> {
    read_with(text, &NO_TAGS).into_iter().map(|(_, summary)| summary).collect()
}

fn scoped(lines: &[&str], tags: &ProjectTags) -> Vec<(Scope, String)> {
    let mut text = "/**\n".to_string();
    for line in lines {
        text.push_str(" * ");
        text.push_str(line);
        text.push('\n');
    }
    text.push_str(" */\nfunction f() {}\n");
    read_with(&text, tags)
}

fn paragraph(text: &str) -> (Scope, String) {
    (Scope::Paragraph, text.to_string())
}

/// Returns the blocks of the first comment of `text` with the project tags `tags`.
fn blocks_of(text: &str, tags: &ProjectTags) -> ReaderOutput {
    let comment = comments_of("a.js", text).unwrap_or_default().remove(0);
    read(&comment, tags)
}

// The expected values are from runs of JSDoc 4.0.5 on the inputs of the tests, with `jsdoc -X`.
// The default template rendered the links and the captions.

#[test]
fn the_openers_of_a_doc_comment_and_of_a_plain_comment() {
    // `/**` opens a doc comment, and each other comment opener opens a plain comment.
    let kinds = |text: &str| -> Vec<CommentKind> {
        comments_of("a.js", text).unwrap_or_default().iter().map(|comment| comment.kind).collect()
    };
    assert_eq!(kinds("/** A. */\n"), [CommentKind::Doc]);
    assert_eq!(kinds("/**/\n/*** A. */\n/* B. */\n/*! C. */\n// D.\n"), [CommentKind::Plain; 5]);
    // The site ignores a comment that begins with `/*`, and `pretreat` of JSDoc 4.0.5 converts `/*!*` into `/**`.
    // The reader follows the site.
    assert_eq!(kinds("/*!* A. */\n/*!** B. */\n"), [CommentKind::Plain; 2]);
    assert_eq!(texts("/*!* No doc comment. */\nfunction m25() {}\n"), Vec::<String>::new());
    // Two comments that touch are two comments, though JSDoc joins them with `@also`.
    assert_eq!(
        texts("/** One adjacent. *//** Another adjacent. */\nfunction f() {}\n"),
        ["One adjacent.", "Another adjacent."]
    );
}

#[test]
fn the_margin_is_one_star_and_one_space_and_a_line_without_a_star_retains_its_indent() {
    // JSDoc 4.0.5 shows the lines "no space after the star", " two spaces after the star" and "   a line with no star".
    let text = "/**   First line after the opener.\n *no space after the star\n *  two spaces after the star\n   a line with no star\n **/\nfunction m01() {}\n";
    assert_eq!(
        texts(text),
        ["First line after the opener. | no space after the star | two spaces after the star | a line with no star"
            .replace(" | ", "|")]
    );
    let output = blocks_of(text, &NO_TAGS);
    // The blanks after the comment opener are not a margin: the trim of the body removes them.
    let places: Vec<Option<Place>> = output.blocks[0].runs.iter().flat_map(|run| run.places.clone()).collect();
    assert_eq!(places[0], Some(Place::on(1, 6)));
    assert!(places.contains(&Some(Place::on(3, 4))));
    assert!(places.contains(&Some(Place::on(4, 3))));
}

#[test]
fn a_line_of_blanks_before_a_starred_line_merges_with_its_margin() {
    // JSDoc 4.0.5 joins the paragraph after a line with no star to the one before it in `jsdoc-markdown`.
    // The paragraph after a line with a star alone is a paragraph of its own.
    let text = "/**\n * First paragraph.\n\n * Second paragraph after a line with no star.\n *\n * Third paragraph after a star line.\n   \n * Fourth after a line of blanks.\n */\nfunction blank() {}\n";
    let summaries: Vec<String> = read_with(text, &NO_TAGS).into_iter().map(|(_, summary)| summary).collect();
    assert_eq!(
        summaries,
        [
            "First paragraph.|Second paragraph after a line with no star.",
            "Third paragraph after a star line.|Fourth after a line of blanks."
        ]
    );
}

#[test]
fn also_ends_a_part_also_within_a_line_and_within_a_word() {
    // JSDoc 4.0.5 produces these four descriptions for the input of this test.
    assert_eq!(
        doc(&["Before the marker. @also The second description.", "@name m02b"]),
        ["Before the marker.", "The second description."]
    );
    assert_eq!(doc(&["Mail me@also.org now."]), ["Mail me", ".org now."]);
    // `\b` matches only if no word character follows `@also`.
    assert_eq!(doc(&["See @alsoNot this."]), ["See @alsoNot this."]);
    // The part after `@also` starts a line for the margin and for the tags, so a tag can open it.
    assert_eq!(doc(&["Text. @also @param {T} x - The x."]), ["Text.", "The x."]);
}

#[test]
fn a_block_tag_opens_at_the_first_nonblank_position_of_a_line() {
    // An `@` and a nonblank character after the margin open a tag.
    assert_eq!(doc(&["Text.", "  @deprecated Old."]), ["Text.", "Old."]);
    assert_eq!(doc(&["Text", "@ not a tag", "and mail@param.org."]), ["Text|@ not a tag|and mail@param.org."]);
    // The name extends to the blank, so `@param{string}` is a tag outside the dictionaries, as JSDoc 4.0.5 reads it.
    assert_eq!(doc(&["@param{string} glued A glued type."]), ["glued A glued type."]);
    // A tag opens inside a fence and inside an HTML element too.
    assert_eq!(doc(&["Text:", "```", "@deprecated Old.", "```"]), ["Text:", "Old."]);
    assert_eq!(doc(&["<p>Text", "@summary A summary.</p>"]), ["Text", "A summary."]);
    assert_eq!(doc(&["@Returns {number} The sum.", "@DEPRECATED Old."]), ["The sum.", "Old."]);
}

#[test]
fn a_tag_with_an_empty_body_ends_the_tag_before_it() {
    assert_eq!(doc(&["@param x", "@returns {number} The sum."]), ["The sum."]);
    assert_eq!(doc(&["@summary", "@deprecated Old."]), ["Old."]);
}

#[test]
fn a_backslash_and_an_at_sign_in_a_line_open_no_tag() {
    // The site opens a block tag at the start of a line.
    // `toTags` in JSDoc 4.0.5 also splits at `\@`.
    // For this input, it produces the description "Mail user" and the tag `example.com`.
    // The reader follows the site.
    // Markdown reads `\@` as an escaped `@`, so the backslash is markup.
    assert_eq!(doc(&["Mail user\\@example.com now."]), ["Mail user@example.com now."]);
    assert_eq!(doc(&["Mail user\\@example.com now.", "@deprecated Old."]), ["Mail user@example.com now.", "Old."]);
    assert_eq!(doc(&["@desc Hello \\@ world", "\\@desc Not a tag."]), ["Hello @ world|@desc Not a tag."]);
}

#[test]
fn each_body_loses_its_first_indent_and_retains_its_later_indent() {
    // The first line loses its indent and the second retains it, as JSDoc 4.0.5 shows.
    // Four blanks on the first line produce no code.
    assert_eq!(doc(&["    Indented first line.", "      Second line."]), ["Indented first line.|Second line."]);
    // JSDoc 4.0.5 reads an indented paragraph after a blank line as code in Markdown.
    assert_eq!(doc(&["@description     First.", "", "    Another indented paragraph."]), ["First."]);
}

#[test]
fn the_type_is_the_braces_right_after_the_tag_or_after_its_name() {
    // The site puts the type first (`@param {string} somebody`).
    // `extractTypeExpression` of JSDoc 4.0.5 extracts the first `{Foo}` of the text.
    // The reader follows the site, and a `{Foo}` later in the text is prose.
    assert_eq!(doc(&["@returns The {Foo} value."]), ["The {Foo} value."]);
    assert_eq!(doc(&["@param x The value {a: 1} here."]), ["The value {a: 1} here."]);
    assert_eq!(doc(&["@param name the {placeholder} thing"]), ["the {placeholder} thing"]);
    assert_eq!(doc(&["@returns {number} The {Foo} value."]), ["The {Foo} value."]);
    // A tag with a name accepts the braces right after the name too, with or without the dash.
    assert_eq!(
        doc(&["@param name {string} The name.", "@param other - {string} The other."]),
        ["The name.", "The other."]
    );
    assert_eq!(doc(&["@param [name=1] {string} The name."]), ["The name."]);
    // A tag with no name accepts no type after its first word.
    assert_eq!(doc(&["@returns number {Foo} The value."]), ["number {Foo} The value."]);
    // An inline tag is not a type.
    // A backslash escapes a brace in a type.
    assert_eq!(doc(&["@throws {@link RangeError} if out of range."]), ["`RangeError` if out of range."]);
    assert_eq!(doc(&["@returns {a\\}b} The value."]), ["The value."]);
    // A first candidate with no closing brace produces no type, and JSDoc 4.0.5 retains `{number` in the description.
    assert_eq!(
        doc(&["@returns {number", "A description after an unclosed type."]),
        ["{number|A description after an unclosed type."]
    );
    assert_eq!(doc(&["@param {{", "  id: number", "}} user - The user."]), ["The user."]);
    // The site describes no inline tag `{@type T}`, so it is an unknown inline tag, and its text is prose.
    // `getTagInfo` of JSDoc 4.0.5 removes it from the description of a tag with a type.
    // The reader follows the site.
    assert_eq!(doc(&["@returns A result with {@type number}."]), ["A result with number."]);
    assert_eq!(doc(&["A {@type number} here."]), ["A number here."]);
}

#[test]
fn the_name_of_a_param_its_default_and_its_dash_are_markup() {
    // JSDoc 4.0.5 produces these descriptions for the input of this test.
    assert_eq!(
        doc(&[
            "@param {Array} [a=[\"]\", 'x y']] - A default with brackets.",
            "@param [b]x - A word after the bracket.",
            "@param [c=1 An unclosed name.",
            "@param name- The dash glued to the name.",
            "@param d -The dash glued to the description.",
            "@param [e='a\\' b'] An escaped quote.",
            "@arg options.name A dotted name.",
            "@prop {string} p - A property.",
        ]),
        [
            "A default with brackets.",
            "A word after the bracket.",
            "An unclosed name.",
            "The dash glued to the name.",
            "The dash glued to the description.",
            "An escaped quote.",
            "A dotted name.",
            "A property.",
        ]
    );
    // A dash on the next line belongs to the description, so it opens a list.
    assert_eq!(
        scoped(&["@param name", "- A dash on the next line."], &NO_TAGS),
        [(Scope::ListItem, "A dash on the next line.".to_string())]
    );
}

#[test]
fn an_inline_tag_follows_the_expression_of_jsdoc() {
    // `{@link}` and `{@inheritDoc}` stay text, and `{@link  }` ends at a later `}`.
    // Its target is then `}`, and its label is `here. See {@link X`.
    // JSDoc 4.0.5 shows "and here. See" for `{@link  }`.
    assert_eq!(
        doc(&["Uses {@link} and {@inheritDoc} and {@link  } here. See {@link X}."]),
        ["Uses {@link} and {@inheritDoc} and here. See {@link X."]
    );
    // A `}` after a backslash does not end a tag, as the site says.
    // `regExpFactory` of JSDoc 4.0.5 has no escape, and a run of it ends the tag at that `}` and shows "Escaped \".
    // The backslash is markup in a label and in the content of an unknown tag.
    // It is part of the code in a target without a label.
    assert_eq!(doc(&["{@link X|Escaped \\} brace}."]), ["Escaped } brace."]);
    assert_eq!(doc(&["{@link Foo\\}bar|the label}"]), ["the label"]);
    assert_eq!(doc(&["{@link Foo\\}bar} done."]), ["`Foo\\}bar` done."]);
    assert_eq!(doc(&["{@unknown a \\} b} c"]), ["a } b c"]);
    // If no `}` closes the tag after an escape, the tag opener stays text.
    // Markdown reads `\}` as an escaped brace, so its backslash is markup.
    assert_eq!(doc(&["{@link X\\} text"]), ["{@link X} text"]);
    assert_eq!(doc(&["See {@LINK X", "the label}. And {@link Y"]), ["See the label. And {@link Y"]);
}

#[test]
fn a_link_uses_a_label_from_a_pipe_a_blank_or_a_preceding_bracket() {
    // The default template of JSDoc 4.0.5 shows these labels for the input of this test.
    // It does not show the pipe and the blank of `{@tutorial}`, because `processTutorial` does not read them.
    // The site shows them, and the reader follows the site.
    assert_eq!(
        doc(&[
            "{@link https://example.org|Pipe label}. {@link X Space label}.",
            "[Prefix label]{@link X|Second label}. {@linkcode X|Code label}.",
            "{@linkplain X}. [Read this tutorial]{@tutorial first}.",
            "{@tutorial first|Pipe label}. {@tutorial first Space label}.",
        ]),
        ["Pipe label. Space label.|Prefix label. `Code label`.|`X`. Read this tutorial.|Pipe label. Space label."]
    );
    // The label before the tag is the first match of `\[(.+?)\]`, as the template shows.
    assert_eq!(doc(&["See [a [b]{@link Y}, [c]", "{@link Z} and [d]{@linkcode W}."]), ["See a [b, [c]|`Z` and `d`."]);
}

#[test]
fn an_unknown_inline_tag_has_a_body_of_prose() {
    assert_eq!(doc(&["Returns {@code true} when it works."]), ["Returns true when it works."]);
}

#[test]
fn the_tags_whose_body_is_prose() {
    assert_eq!(
        doc(&[
            "Main.",
            "@desc A desc.",
            "@classdesc A classdesc.",
            "@file A file.",
            "@fileoverview A fileoverview.",
            "@overview An overview.",
            "@deprecated Use another.",
            "@summary A summary.",
            "@todo Do it.",
            "@custom The body of a custom tag.",
        ]),
        [
            "Main.",
            "A desc.",
            "A classdesc.",
            "A file.",
            "A fileoverview.",
            "An overview.",
            "Use another.",
            "A summary.",
            "Do it.",
            "The body of a custom tag."
        ]
    );
}

#[test]
fn the_descriptions_of_the_tags_with_a_type_are_prose() {
    assert_eq!(
        doc(&[
            "@param {string} a - A param.",
            "@argument b An argument.",
            "@property {number} c A property.",
            "@returns {number} A returns.",
            "@return A return.",
            "@throws {Error} A throws.",
            "@exception An exception.",
            "@yields {number} A yields.",
            "@yield A yield.",
        ]),
        [
            "A param.",
            "An argument.",
            "A property.",
            "A returns.",
            "A return.",
            "A throws.",
            "An exception.",
            "A yields.",
            "A yield."
        ]
    );
}

#[test]
fn the_type_and_name_of_a_declaration_are_markup_and_the_words_after_them_are_prose() {
    assert_eq!(
        doc(&[
            "@constructor M04 Builds a thing.",
            "@class M04b A described class.",
            "@class OnlyAName",
            "@constant {number} C A constant.",
            "@const D",
            "@member {string} m A member.",
            "@var v A var.",
            "@module m16 Words after the module.",
            "@namespace NS A namespace.",
            "@typedef {Object} M15b Words after the typedef.",
            "@callback M15 Words after the name.",
            "@callback {string} M15c A typed callback.",
        ]),
        [
            "Builds a thing.",
            "A described class.",
            "A constant.",
            "A member.",
            "A var.",
            "Words after the module.",
            "A namespace.",
            "Words after the typedef.",
            "Words after the name.",
            // The site documents `@callback <namepath>`, so the braces are prose.
            // JSDoc 4.0.5 accepts a type there too, and the reader follows the site.
            "{string} M15c A typed callback.",
        ]
    );
}

#[test]
fn see_is_a_namepath_alone_and_text_with_a_blank() {
    // The site documents `@see <namepath>` and `@see <text>`, and a namepath contains no blank.
    assert_eq!(doc(&["Main.", "@see Foo#bar"]), ["Main."]);
    assert_eq!(doc(&["Main.", "@see the guide of the module"]), ["Main.", "the guide of the module"]);
}

#[test]
fn a_tag_that_the_documentation_does_not_define_is_prose() {
    // JSDoc 4.0.5 retains such a tag with `allowUnknownTags` on by default, and no page defines it.
    for name in ["sa", "date"] {
        let line = format!("@{name} Other words here.");
        assert_eq!(doc(&["Main.", &line]), ["Main.", "Other words here."], "{name}");
    }
}

#[test]
fn the_values_of_the_tags_with_a_value_produce_no_block() {
    // The site documents a value for each of these tags, and no text.
    for name in ["access", "author", "default", "defaultvalue", "kind", "variation", "version"] {
        let line = format!("@{name} Some words here.");
        assert_eq!(doc(&["Main.", &line, "More words."]), ["Main."], "{name}");
    }
    assert_eq!(doc(&["@see Some text. {@link X|the label}"]), ["Some text. the label"]);
}

#[test]
fn the_words_after_the_name_of_a_tag_with_a_name_are_prose() {
    // The name is one word, and the words after it are prose.
    // The site documents a name for these tags and no words after it.
    let names = [
        "alias",
        "constructs",
        "event",
        "exports",
        "external",
        "host",
        "fires",
        "emits",
        "function",
        "func",
        "method",
        "interface",
        "lends",
        "listens",
        "memberof",
        "memberof!",
        "mixes",
        "mixin",
        "name",
        "requires",
        "tutorial",
    ];
    for name in names {
        let line = format!("@{name} Some.Name words here.");
        assert_eq!(doc(&["Main.", &line, "More words."]), ["Main.", "words here.|More words."], "{name}");
        let alone = format!("@{name} Some.Name");
        assert_eq!(doc(&["Main.", &alone, "@deprecated Old."]), ["Main.", "Old."], "{name}");
    }
    // `@implements` accepts a type in braces, and `@borrows` accepts `<that namepath> as <this namepath>`.
    assert_eq!(doc(&["@implements {Map<K, V>} Words here."]), ["Words here."]);
    assert_eq!(doc(&["@implements Color Words here."]), ["Words here."]);
    // The handbook of TypeScript writes braces for `@extends`, `@augments` and `@this`.
    // So the braces contain a type there.
    assert_eq!(doc(&["@extends {Map of K and V} Words here."]), ["Words here."]);
    assert_eq!(doc(&["@augments {Foo}"]), Vec::<String>::new());
    // The pages of `@callback` and of the other tags document a name and no braces, so braces there are prose.
    assert_eq!(doc(&["@callback {Foo} Words"]), ["{Foo} Words"]);
    assert_eq!(doc(&["@alias {Foo}"]), ["{Foo}"]);
    assert_eq!(doc(&["@borrows a.b as c.d Words here."]), ["Words here."]);
    assert_eq!(doc(&["@borrows a.b Words here."]), ["Words here."]);
    assert_eq!(doc(&["@borrows a.b as"]), ["as"]);
    assert_eq!(doc(&["@borrows a.b as ", "@deprecated Old."]), ["as", "Old."]);
    assert_eq!(doc(&["@borrows a.b assume c"]), ["assume c"]);
}

#[test]
fn the_body_of_a_tag_without_a_value_or_with_text_is_prose() {
    // No page documents a value for these tags, or the site calls it text, so the body is prose.
    // JSDoc 4.0.5 reports a value of a tag without one as a mistake, and the reader follows the site.
    let names = [
        "abstract",
        "virtual",
        "async",
        "generator",
        "global",
        "hideconstructor",
        "ignore",
        "inheritdoc",
        "inheritDoc",
        "inner",
        "instance",
        "override",
        "package",
        "private",
        "protected",
        "public",
        "readonly",
        "static",
        "undocumented",
        "define",
        "dict",
        "export",
        "externs",
        "final",
        "implicitcast",
        "modifies",
        "noalias",
        "nocollapse",
        "nocompile",
        "nosideeffects",
        "polymer",
        "polymerBehavior",
        "preserve",
        "record",
        "struct",
        "suppress",
        "unrestricted",
        "copyright",
        "since",
        "license",
    ];
    for name in names {
        let line = format!("@{name} Some words here.");
        assert_eq!(doc(&["Main.", &line, "More words."]), ["Main.", "Some words here.|More words."], "{name}");
    }
    assert_eq!(doc(&["@private", "@deprecated Old."]), ["Old."]);
}

#[test]
fn the_type_of_type_and_enum_is_markup_and_the_text_after_it_is_prose() {
    // The site's `@type {typeName}` accepts no text, so the text after the braces is prose.
    // JSDoc 4.0.5 forbids a description there (`mustNotHaveDescription` in `definitions.js`).
    // The reader follows the site.
    assert_eq!(
        doc(&["The base description.", "@type {number}", "This line is not part of the type."]),
        ["The base description.", "This line is not part of the type."]
    );
    assert_eq!(doc(&["@type {number} Words after the type."]), ["Words after the type."]);
    assert_eq!(doc(&["@type {number}"]), Vec::<String>::new());
    // The site documents `@type {typeName}` and shows no type without braces.
    // JSDoc 4.0.5 accepts one for backwards compatibility (`type` in `definitions.js`).
    // The reader follows the site.
    assert_eq!(doc(&["@type string with words"]), ["string with words"]);
    assert_eq!(doc(&["@enum {number} Words after the type."]), ["Words after the type."]);
}

#[test]
fn the_caption_of_an_example_is_alt_text_and_its_code_produces_no_block() {
    // The default template of JSDoc 4.0.5 shows these captions for the input of this test.
    assert_eq!(
        scoped(&["@example <caption>A caption", "over two lines.</caption>", "run();"], &NO_TAGS),
        [(Scope::AltText, "A caption|over two lines.".to_string())]
    );
    assert_eq!(doc(&["@example <caption>A caption on the line of the code.</caption> run();"]), Vec::<String>::new());
    assert_eq!(doc(&["@example <CAPTION>Upper.</CAPTION>", "run();"]), ["Upper."]);
    let text = "/**\n * @example\n * run();\n * @static\n * @public\n * @deprecated Old.\n */\nfunction m08() {}\n";
    assert_eq!(texts(text), ["Old."]);
    let output = blocks_of(text, &NO_TAGS);
    assert_eq!(output.skips, BTreeMap::from([(LineNumber::new(3), Skip::Code)]));
}

#[test]
fn an_html_block_retains_its_references_and_its_elements_assign_scopes() {
    // markdown-it of JSDoc 4.0.5 leaves the text of a raw HTML block as written.
    let lines = [
        "<h2>A heading</h2>",
        "<ul><li>An item</li></ul>",
        "<blockquote>A quote</blockquote>",
        "<img src=\"a.png\" alt=\"An image\"> A line<br>break.",
        "<pre>preformatted</pre>",
        "<table><tr><td>a cell</td></tr></table>",
        "<script>no prose</script><style>p {}</style>",
        "&amp; &copy; <!-- tersely-off: -->",
    ];
    assert_eq!(
        scoped(&lines, &NO_TAGS),
        [
            (Scope::Heading(2), "A heading".to_string()),
            (Scope::ListItem, "An item".to_string()),
            (Scope::BlockQuote, "A quote".to_string()),
            paragraph("A line|break."),
            (Scope::AltText, "An image".to_string()),
            paragraph("preformatted"),
            paragraph("&amp; &copy;"),
        ]
    );
    let mut text = "/**\n".to_string();
    for line in lines {
        text = format!("{text} * {line}\n");
    }
    let output = blocks_of(&format!("{text} */\nfunction m19() {{}}\n"), &NO_TAGS);
    assert_eq!(output.markup.get(&LineNumber::new(9)), Some(&vec!["<!-- tersely-off: -->".to_string()]));
}

#[test]
fn code_is_code_also_over_lines() {
    // HTML names `tt` only as obsolete, so its text is prose.
    let lines = ["Text with <code>code", "over lines</code>, <kbd>k</kbd>, <samp>s</samp> and <tt>t</tt>."];
    assert_eq!(doc(&lines), ["Text with `code`|`over lines`, `k`, `s` and t."]);
    assert_eq!(doc(&["Use <code>{@link Y}</code>."]), ["Use `Y`."]);
}

#[test]
fn a_code_span_is_code_and_a_backtick_run_that_nothing_closes_is_text() {
    let text = "/**\n * Call `run()` and ``a ` b`` and `unclosed.\n */\nfunction f() {}\n";
    let code = |tags: &ProjectTags| -> Vec<String> {
        let output = blocks_of(text, tags);
        output
            .blocks
            .iter()
            .flat_map(|block| &block.runs)
            .filter(|run| run.kind == Kind::Masked)
            .map(|run| run.text.clone())
            .collect()
    };
    assert_eq!(code(&NO_TAGS), ["run()", "a ` b"]);
    assert_eq!(doc(&["Call `run()` here."]), ["Call `run()` here."]);
}

#[test]
fn a_paragraph_indented_four_blanks_after_a_blank_line_is_code() {
    // CommonMark reads the paragraph as a code block, so it contains no prose.
    let lines = ["# A heading", "", "- An item", "", "> A *quote*", "", "    indented();"];
    assert_eq!(doc(&lines), ["A heading", "An item", "A quote"]);
}

#[test]
fn a_description_is_markdown() {
    // markdown-it of JSDoc 4.0.5 produces these parts for this input.
    let lines = [
        "# A heading",
        "",
        "- An item",
        "- [x] A task",
        "",
        "> A quote",
        "",
        "![An image](a.png) and a hard  ",
        "break with ~single~ and ~~double~~ and <https://a.b> and https://c.d.",
        "",
        "| a | b |",
        "|---|---|",
        "| c | d |",
        "",
        "---",
        "",
        "```",
        "no prose",
        "```",
    ];
    assert_eq!(
        scoped(&lines, &NO_TAGS),
        [
            (Scope::Heading(1), "A heading".to_string()),
            (Scope::ListItem, "An item".to_string()),
            (Scope::ListItem, "[x] A task".to_string()),
            (Scope::BlockQuote, "A quote".to_string()),
            paragraph("and a hard|break with ~single~ and ~~double~~ and `https://a.b` and https://c.d."),
            (Scope::AltText, "An image".to_string()),
        ]
    );
    // The reader reads every description as Markdown, also those that the `markdown` plugin of JSDoc does not read.
    let tags = [
        "@description *a*",
        "@classdesc *b*",
        "@file *c*",
        "@param x *d*",
        "@property y *e*",
        "@returns *f*",
        "@throws *g*",
        "@summary *h*",
        "@deprecated *i*",
        "@todo *j*",
        "@yields *k*",
        "@enum {T} *l*",
        "@class C *m*",
        "@custom *n*",
    ];
    // The site lists `@author`, `@classdesc`, `@description`, `@param`, `@property`, `@returns`, `@see` and `@throws`.
    // JSDoc 4.0.5 adds `@summary`, and people write JSDoc comments in Markdown, so the reader reads them all.
    assert_eq!(doc(&tags), ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n"]);
    assert_eq!(doc(&["@see *o* and `p`"]), ["o and `p`"]);
    assert_eq!(doc(&["@example <caption>*A*</caption>", "run();"]), ["A"]);
    let output = blocks_of("/**\n * Lead:\n *\n * - one\n * - two\n */\nfunction f() {}\n", &NO_TAGS);
    assert_eq!(output.lists, [BlockList { lead_block_index: Some(0), item_block_indices: vec![1, 2] }]);
}

#[test]
fn a_tag_of_the_project_reads_its_body_as_its_list_says() {
    let tags = ProjectTags::new(
        vec!["remarks".to_string(), "both".to_string()],
        vec!["Code".to_string(), "both".to_string(), "two".to_string()],
        vec!["category".to_string(), "two".to_string(), "version".to_string()],
    );
    let summaries: Vec<String> = scoped(
        &[
            "Returns {@code true}, {@category x} and {@remarks y}.",
            "@remarks Prose of remarks.",
            "@code Code of a tag.",
            "@category Utilities",
            "@both Prose of both.",
            "@two Code of two.",
            "@version 1.0",
            "@deprecated Old.",
        ],
        &tags,
    )
    .into_iter()
    .map(|(_, summary)| summary)
    .collect();
    assert_eq!(
        summaries,
        [
            "Returns `true`,  and y.",
            "Prose of remarks.",
            "`Code of a tag.`",
            "Prose of both.",
            "`Code of two.`",
            "Old."
        ]
    );
}

#[test]
fn a_name_in_brackets_is_followed_by_a_character_of_any_width() {
    // JSDoc 4.0.5 (`new Doclet`) produces the name `b`, optional, with the description "y" for `[b]é - y`.
    // It produces no description for `[b]é`.
    assert_eq!(doc(&["@param [b]é - y"]), ["y"]);
    assert_eq!(doc(&["@param [b]é"]), Vec::<String>::new());
    assert_eq!(doc(&["@property [b]é - y"]), ["y"]);
    assert_eq!(doc(&["@param [b]日本 - y"]), ["y"]);
}

#[test]
fn a_type_tag_is_an_unknown_inline_tag() {
    // The type is the braces right after the tag, and `{@type` opens no type.
    // The tag `{@type {a}` ends at the first `}`, and its text and the last `}` are prose.
    assert_eq!(doc(&["@returns {@type {a}}"]), ["{a}"]);
    assert_eq!(doc(&["@returns The {@type {a: 1}} value."]), ["The {a: 1} value."]);
    assert_eq!(doc(&["@returns {T} Text {@type x {a} y} end."]), ["Text x {a y} end."]);
    assert_eq!(doc(&["@param {T} n The {@type {a}} value {@type b}."]), ["The {a} value b."]);
}

#[test]
fn an_html_comment_or_an_attribute_with_a_code_tag_opens_no_code_in_markdown() {
    // markdown-it of JSDoc 4.0.5 (`html: true`) reads the text after `<!-- <code> -->` and after `<a title="<code>">`
    // as prose.
    // The destination `<code>` of a link is not an element.
    assert_eq!(doc(&["<a title=\"<code>\">hello"]), ["hello"]);
    assert_eq!(doc(&["See <a title=\"<code>\">hello"]), ["See hello"]);
    assert_eq!(doc(&["See <!-- <code> --> hello"]), ["See  hello"]);
    assert_eq!(doc(&["See [a](<code>) b"]), ["See a b"]);
    // An element of code still opens code, also behind another tag, and its end tag closes it.
    assert_eq!(doc(&["See <b><code>x</code></b> y"]), ["See `x` y"]);
    assert_eq!(doc(&["See <kbd>x\ny</kbd> z <KBD>w</KBD>"]), ["See `x`|`y` z `w`"]);
}

#[test]
fn an_unknown_inline_tag_reads_its_body_as_its_area_reads_text() {
    // JSDoc 4.0.5 (`resolveLinks`) leaves `{@unknown a *b* c}` as it is, so markdown-it has read the Markdown in it.
    // The body of a link with a label is read in this way too.
    assert_eq!(doc(&["{@unknown a *b* &amp; c `d`}"]), ["a b & c `d`"]);
    assert_eq!(doc(&["{@link X|a *b* &amp; c `d`}"]), ["a b & c `d`"]);
    // The lists of the project still decide the kind of the body.
    let tags = ProjectTags::new(Vec::new(), vec!["code".to_string()], vec!["gone".to_string()]);
    let summaries: Vec<String> =
        scoped(&["Use {@code a <b>} and {@gone x}."], &tags).into_iter().map(|(_, summary)| summary).collect();
    assert_eq!(summaries, ["Use `a <b>` and ."]);
}

#[test]
fn the_links_and_the_html_blocks_retain_their_kinds() {
    // markdown-it of JSDoc 4.0.5 reads the links and the HTML blocks in this way.
    let output = blocks_of(
        "/**\n * See [the label](http://a.b \"A title\") and [ref][r] and [shortcut] and ![alt text](i.png).\n *\n * [r]: http://c.d \"T\"\n * [shortcut]: http://e.f\n */\nfunction f() {}\n",
        &NO_TAGS,
    );
    let kinds: Vec<(Kind, String)> =
        output.blocks.iter().flat_map(|block| block.runs.iter().map(|run| (run.kind, run.text.clone()))).collect();
    let prose: String = kinds.iter().filter(|(kind, _)| *kind == Kind::Prose).map(|(_, text)| text.as_str()).collect();
    // The alt text is a block of its own, after the paragraph.
    assert_eq!(prose, "See the label and ref and shortcut and .alt text");
    for part in ["http", "A title", "i.png", "[r]"] {
        assert!(!prose.contains(part), "{part:?} is prose in {prose:?}");
    }
    // A link reference definition contains no prose, so it produces no block.
    assert_eq!(output.blocks.len(), 2);
    // The reader reads a raw HTML block as HTML.
    // Its text is prose, also that of `<pre>`, and its table, `<script>`, `<style>` and comments produce no block.
    assert_eq!(
        doc(&[
            "<div>",
            "Text of <b>a div</b>.",
            "</div>",
            "",
            "<pre>",
            "preformatted",
            "</pre>",
            "",
            "<script>",
            "not prose",
            "</script>",
            "",
            "<style>",
            "not prose",
            "</style>",
            "",
            "<table><tr><td>not prose</td></tr></table>",
            "",
            "<!-- not prose -->",
        ]),
        ["Text of a div.", "preformatted"]
    );
}

#[test]
fn the_end_marker_is_stripped_from_each_also_part() {
    // `unwrap` in JSDoc 4.0.5 runs on each part that `@also` leaves.
    // So each part loses a `\Z` at its end with the blanks before it, as a run of JSDoc 4.0.5 shows.
    // The last part ends in the end marker that the comment closer produces, so a `\Z` before it stays.
    assert_eq!(
        texts("/** Trailing literal also\\Z@also Second part.\\Z@also Third\\Z */\nfunction y() {}\n"),
        ["Trailing literal also", "Second part.", "Third\\Z"]
    );
    assert_eq!(texts("/** One\\Z@also Two\\Z@also Three. */\nfunction y() {}\n"), ["One", "Two", "Three."]);
    // If a blank or a line end follows the `\Z`, the `\Z` stays, as `$` needs the end of the text.
    assert_eq!(texts("/** One\\Z @also Two\\Z\n * @also Three. */\nfunction y() {}\n"), ["One\\Z", "Two\\Z", "Three."]);
    // `/^\/\*\*+/` removes `/**` at the start of each part.
    assert_eq!(texts("/** One. @also/** Two. */\nfunction y() {}\n"), ["One.", "Two."]);
    assert_eq!(texts("/** One. @also /** Two. */\nfunction y() {}\n"), ["One.", "/** Two."]);
}

#[test]
fn an_inline_tag_search_scans_one_name_at_a_time() {
    // `resolveLinks` in JSDoc 4.0.5 searches for `link`, `linkcode`, `linkplain` and `tutorial` in turn.
    // Each search sees the tags of the earlier ones as replaced.
    // A run of JSDoc 4.0.5 links `Foo` and `Baz` here, and it reads no `{@code}` or `{@foo}`.
    assert_eq!(doc(&["Compare {@code {@link Foo}} with the plain one."]), ["Compare `Foo` with the plain one."]);
    assert_eq!(doc(&["Another {@foo bar {@link Baz qux} text."]), ["Another {@foo bar qux text."]);
    // A tag of a later name that contains one of an earlier name contains its label too.
    assert_eq!(doc(&["See {@linkplain a {@link b} c} now."]), ["See `b` c now."]);
    // A tag of a later name that starts inside one of an earlier name is not a tag.
    // `{@link` ends at the first `}`.
    // The search for `linkcode` in JSDoc 4.0.5 then runs on the HTML that replaced the link.
    // That is rendering, and the reader follows none of it.
    assert_eq!(doc(&["See {@link a {@linkcode b} c} now."]), ["See {@linkcode b c} now."]);
    // The name of a tag is case-insensitive for ASCII letters.
    assert_eq!(doc(&["See {@LinkPlain X|the label} now."]), ["See the label now."]);
}

#[test]
fn a_bare_url_is_left_to_the_unit_step() {
    // JSDoc 4.0.5 links no bare URL: `escapeUrls` in `lib/jsdoc/util/markdown.js` runs before the Markdown parser.
    // So the reader marks none, and the unit step masks it as the autolinks of GFM do.
    let output = blocks_of("/**\n * See https://example.com/a_b_c now.\n */\nfunction f() {}\n", &NO_TAGS);
    assert!(!output.links_bare_urls);
    let text: String = output.blocks.iter().flat_map(|block| &block.runs).map(|run| run.text.as_str()).collect();
    assert!(text.contains("https://example.com/a_b_c"));
    assert!(output.blocks.iter().flat_map(|block| &block.runs).all(|run| run.kind == Kind::Prose));
}

#[test]
fn the_references_of_markdown_text_are_decoded_and_raw_html_retains_its_references() {
    // markdown-it of JSDoc 4.0.5 decodes a reference in the text that it reads as Markdown.
    // It leaves the text of a raw HTML block as written.
    assert_eq!(doc(&["A &lt;b&gt; &copy; &bogus; here."]), ["A <b> © &bogus; here."]);
    assert_eq!(doc(&["<div>", "A &lt;b&gt; here.", "</div>"]), ["A &lt;b&gt; here."]);
}

#[test]
fn a_tag_of_the_project_cannot_use_the_name_of_an_inline_tag_that_jsdoc_reads() {
    // The name of a block tag, of a tag of Closure and of an inline tag that JSDoc resolves is an error of the
    // configuration.
    for name in ["param", "link", "linkcode", "linkplain", "tutorial", "LinkCode", "memberOf", "type"] {
        assert!(reads(name), "{name}");
    }
    assert!(!reads("code") && !reads("category") && !reads("unknown"));
}

#[derive(Debug, PartialEq, Eq)]
struct ReportSummary {
    findings: Vec<(usize, usize, String)>,
    block_count: usize,
}

/// Returns the findings of `text` as line, column and rule ID, with its extracted block count.
fn report_summary(text: &str, tags: &ProjectTags) -> ReportSummary {
    let output = blocks_of(text, tags);
    let findings = output
        .findings
        .iter()
        .map(|finding| (finding.line.get(), finding.column.get(), finding.rule_id.to_string()))
        .collect();
    ReportSummary { findings, block_count: output.blocks.len() }
}

/// Returns a comment whose third line is ` * {line}` between a first and a last line of prose.
fn nested_comment(line: &str) -> String {
    format!("/**\n * Before.\n * {line}\n * @returns After.\n */\nfunction f() {{}}\n")
}

#[test]
fn a_comment_nests_at_most_100_levels_of_quotes_and_lists() {
    // The reader reads level 100, which `nesting::MAX_LEVELS` allows.
    // Level 101 produces a finding at the opener of that level, and no block.
    // The column counts the characters of the line, which starts with ` * `.
    for (tag, width) in [("<blockquote>", 12), ("<ul>", 4), ("<ol>", 4), ("<dl>", 4)] {
        let limit_comment = nested_comment(&format!("{}x", tag.repeat(100)));
        let summary = report_summary(&limit_comment, &NO_TAGS);
        assert_eq!((summary.findings.len(), summary.block_count > 0), (0, true), "{tag} 100");
        let overflow_comment = nested_comment(&format!("{}x", tag.repeat(101)));
        let summary = report_summary(&overflow_comment, &NO_TAGS);
        assert_eq!(summary.findings, [(3, 4 + 100 * width, "nesting-depth".to_string())], "{tag} 101");
        assert_eq!(summary.block_count, 0, "{tag} 101 gives no block");
    }
    // A list and a block quote of Markdown count as levels, alone and with the HTML elements together.
    for (marker, width) in [("> ", 2), ("- ", 2), ("1. ", 3)] {
        let limit_comment = nested_comment(&format!("{}x", marker.repeat(100)));
        assert_eq!(report_summary(&limit_comment, &NO_TAGS).findings.len(), 0, "{marker} 100");
        let overflow_comment = nested_comment(&format!("{}x", marker.repeat(101)));
        let summary = report_summary(&overflow_comment, &NO_TAGS);
        assert_eq!(summary.findings, [(3, 4 + 100 * width, "nesting-depth".to_string())], "{marker} 101");
        assert_eq!(summary.block_count, 0);
    }
    // The reader sums the levels of Markdown and of inline HTML.
    let mixed = |html: usize| nested_comment(&format!("{}a {}x", "> ".repeat(60), "<ul>".repeat(html)));
    assert_eq!(report_summary(&mixed(40), &NO_TAGS).findings.len(), 0);
    assert_eq!(
        report_summary(&mixed(41), &NO_TAGS),
        ReportSummary { findings: vec![(3, 4 + 120 + 2 + 40 * 4, "nesting-depth".to_string())], block_count: 0 }
    );
}

#[test]
fn a_comment_that_nests_10000_levels_returns() {
    // Each kind of nesting that the reader knows returns the finding and no block.
    let kinds = [
        "<blockquote>".repeat(10_000),
        "<ul>".repeat(10_000),
        "<ol>".repeat(10_000),
        "<dl>".repeat(10_000),
        "a <blockquote>".repeat(10_000),
        "> ".repeat(10_000),
        "- ".repeat(10_000),
        "1. ".repeat(10_000),
        "> - ".repeat(5_000),
    ];
    for line in kinds {
        let text = nested_comment(&format!("{line}x"));
        let summary = report_summary(&text, &NO_TAGS);
        assert_eq!(summary.findings.len(), 1, "{}", &line[..line.len().min(12)]);
        assert_eq!(summary.findings[0].2, "nesting-depth");
        assert_eq!(summary.block_count, 0);
    }
    // Inline tags and code spans nest nothing, so a long run of each produces no finding.
    for line in ["{@link ".repeat(10_000), "{@a ".repeat(10_000), "`{@a ".repeat(10_000), "`a ".repeat(10_001)] {
        let summary = report_summary(&nested_comment(&line), &NO_TAGS);
        assert_eq!(summary.findings.len(), 0);
    }
    // A tag or a code span finds the parts before it in a time that does not grow with their number.
    for line in ["[a]{@link b} ".repeat(10_000), "`a` ".repeat(10_000), "`a` {@link b} ``c".repeat(5_000)] {
        assert_eq!(
            report_summary(&nested_comment(&line), &NO_TAGS),
            ReportSummary { findings: Vec::new(), block_count: 2 }
        );
    }
}

// The inputs of the tests below are the examples of the JSDoc Reference of TypeScript.
// The expected values are from runs of the reader, and each matches `parser.ts` of TypeScript 7.0.2.

#[test]
fn an_import_declaration_is_markup_and_the_text_after_it_is_prose() {
    // The handbook writes `@import {Pet} from "./types"`, and `parseImportTag` reads the declaration.
    assert_eq!(doc(&["@import {Pet} from \"./types\""]), Vec::<String>::new());
    assert_eq!(doc(&["@import { Dog } from \"./dog.js\" The dogs."]), ["The dogs."]);
    // The list of names can cross lines, and a name can be a string.
    assert_eq!(doc(&["@import { A,", "  B as C } from 'a'", "Words after the import."]), ["Words after the import."]);
    assert_eq!(doc(&["@import { \"a-b\" as c } from \"a\""]), Vec::<String>::new());
    assert_eq!(doc(&["@import * as ns from \"a\" Words."]), ["Words."]);
    assert_eq!(doc(&["@import Def, { A } from \"a\" with { type: \"json\" } Words."]), ["Words."]);
    assert_eq!(doc(&["@import \"a\" Words."]), ["Words."]);
    // A body that is not a declaration contains no prose.
    assert_eq!(doc(&["@import { A } nothing"]), Vec::<String>::new());
    // A semicolon ends the declaration, though the handbook writes none and `parseImportTag` retains it in the text.
    assert_eq!(doc(&["@import { Language, SourceCode } from \"@eslint/core\";"]), Vec::<String>::new());
    assert_eq!(doc(&["@import { A } from \"a\"; The words."]), ["The words."]);
    assert_eq!(doc(&["Main.", "@import {Pet} from \"./types\"", "@deprecated Old."]), ["Main.", "Old."]);
}

#[test]
fn the_type_parameters_of_a_template_are_markup_and_the_text_after_them_is_prose() {
    // The handbook writes `@template T`, `@template T,U,V`, `@template {string} K - K must be a string` and
    // `@template [T=object]`.
    assert_eq!(doc(&["@template T"]), Vec::<String>::new());
    assert_eq!(doc(&["@template T,U,V", "@template W,X"]), Vec::<String>::new());
    // `parseTemplateTag` retains the dash in the description, and the handbook uses it as a separator.
    assert_eq!(
        doc(&["@template {string} K - K must be a string or string literal"]),
        ["K must be a string or string literal"]
    );
    assert_eq!(
        doc(&["@template {{ serious(): string }} Seriousalizable - must have a serious method"]),
        ["must have a serious method"]
    );
    assert_eq!(doc(&["@template [T=object]"]), Vec::<String>::new());
    assert_eq!(doc(&["@template [T=Record<never, never>] The words."]), ["The words."]);
    // Only the first parameter of a list receives the constraint, and the list can have more names.
    assert_eq!(doc(&["@template {Constraint} T, U The words."]), ["The words."]);
    assert_eq!(doc(&["@template const T The words."]), ["The words."]);
    assert_eq!(doc(&["@template {Array<unknown>} T"]), Vec::<String>::new());
    assert_eq!(doc(&["@template T The type of the items."]), ["The type of the items."]);
}

#[test]
fn the_class_of_extends_and_the_type_of_this_and_satisfies_are_markup() {
    // The handbook writes `@extends {Set<T>}`, `@implements {Print}`, `@this {HTMLElement}` and
    // `@satisfies {WelcomeMessage}`.
    assert_eq!(doc(&["@extends {Set<T>}"]), Vec::<String>::new());
    assert_eq!(doc(&["@augments {Foo} Words."]), ["Words."]);
    assert_eq!(doc(&["@implements {Print}"]), Vec::<String>::new());
    assert_eq!(doc(&["@this {HTMLElement}", "@param {*} e"]), Vec::<String>::new());
    assert_eq!(doc(&["@satisfies {WelcomeMessage}"]), Vec::<String>::new());
    assert_eq!(doc(&["@satisfies {T} Words after."]), ["Words after."]);
    // jsdoc.app documents `@augments <namepath>` and `@this <namePath>`, so a body with no brace starts with a name.
    assert_eq!(doc(&["@extends Base Words here."]), ["Words here."]);
    assert_eq!(doc(&["@this name The words."]), ["The words."]);
    // The handbook writes the type of `@satisfies` in braces, so the text of a tag with none is prose.
    assert_eq!(doc(&["@satisfies T words"]), ["T words"]);
}

#[test]
fn the_text_after_an_overload_is_a_description() {
    // `parseOverloadTag` reads no type or name before the description, and its `@param` tags follow.
    assert_eq!(
        doc(&["@overload Does a thing with a *string*.", "@param {string} a The a."]),
        ["Does a thing with a string.", "The a."]
    );
}

#[test]
fn the_alt_text_of_an_image_in_the_label_of_a_link_is_a_block_of_its_own() {
    assert_eq!(
        scoped(&["See {@link Foo ![the alt](x.png) label} and ![outer](y.png) here."], &NO_TAGS),
        [
            paragraph("See  label and  here."),
            (Scope::AltText, "outer".to_string()),
            (Scope::AltText, "the alt".to_string()),
        ]
    );
}
