// SPDX-License-Identifier: MIT
//! These are the tests of the reader of TypeDoc comments.
//! TypeDoc 0.28.20 produces the parts that each test expects for its input, in its `--json` output, unless a comment of
//! the test says otherwise.

use super::*;
use crate::parse::comments_of;
use crate::parse::extract::CommentKind;
use crate::parse::ir::blocks::Break;

/// Returns the blocks of each doc comment of the TypeScript source `text`.
fn read_with(text: &str, tags: &ProjectTags) -> Vec<ReaderOutput> {
    comments_of("a.ts", text)
        .unwrap_or_default()
        .iter()
        .filter(|comment| comment.kind == CommentKind::Doc)
        .map(|comment| read(comment, tags))
        .collect()
}

/// Returns the scope and the text of each block.
/// Masked text is in backticks, dropped text is absent, and a break is `|`.
fn render_outputs(outputs: &[ReaderOutput]) -> Vec<(Scope, String)> {
    let mut summaries = Vec::new();
    for output in outputs {
        for block in &output.blocks {
            let mut text = String::new();
            for run in &block.runs {
                match run.kind {
                    Kind::Prose => text.push_str(&run.text),
                    Kind::Masked => {
                        text.push('`');
                        text.push_str(&run.text);
                        text.push('`');
                    }
                    Kind::Dropped => {}
                    Kind::Break(_) => text.push('|'),
                }
            }
            summaries.push((block.scope, text.trim_matches([' ', '|']).to_string()));
        }
    }
    summaries
}

fn read_all(text: &str) -> Vec<(Scope, String)> {
    render_outputs(&read_with(text, &ProjectTags::default()))
}

fn texts(text: &str) -> Vec<String> {
    read_all(text).into_iter().map(|(_, text)| text).collect()
}

/// Returns the texts of a comment whose lines are `lines`, each after ` * `.
fn lines(lines: &[&str]) -> Vec<String> {
    let mut text = "/**\n".to_string();
    for line in lines {
        text.push_str(" * ");
        text.push_str(line);
        text.push('\n');
    }
    text.push_str(" */\nexport const a = 1;\n");
    texts(&text)
}

fn findings(text: &str) -> Vec<(usize, usize, String)> {
    read_with(text, &ProjectTags::default())
        .iter()
        .flat_map(|blocks| blocks.findings.iter())
        .map(|finding| (finding.line.get(), finding.column.get(), finding.rule_id.to_string()))
        .collect()
}

fn strings(names: &[&str]) -> Vec<String> {
    names.iter().map(ToString::to_string).collect()
}

#[test]
fn two_stars_or_more_open_a_doc_comment_in_each_typescript_file_and_the_other_openers_a_plain_one() {
    for path in ["a.ts", "a.tsx", "a.mts", "a.cts"] {
        for (text, kind) in [
            ("/** A. */\nexport const a = 1;\n", CommentKind::Doc),
            ("/*** A. */\nexport const a = 1;\n", CommentKind::Doc),
            ("/**/\nexport const a = 1;\n", CommentKind::Plain),
            ("/* A. */\nexport const a = 1;\n", CommentKind::Plain),
            ("/*! A. */\nexport const a = 1;\n", CommentKind::Plain),
            ("/// A.\nexport const a = 1;\n", CommentKind::Plain),
        ] {
            let comments = comments_of(path, text).unwrap_or_default();
            assert_eq!(comments[0].kind, kind, "{path} {text:?}");
        }
    }
}

#[test]
fn a_block_tag_of_license_or_import_drops_the_whole_comment() {
    // TypeDoc produces no comment for these declarations.
    assert_eq!(lines(&["Copyright text.", "@license MIT"]), Vec::<String>::new());
    // A tag within a line is not a block tag, as TSDoc says, so this comment contains a word.
    assert_eq!(texts("/** Has @license mid-line. */\nexport const a = 1;\n"), ["Has @license mid-line."]);
    assert_eq!(lines(&["Text.", "@import { a } from \"b\""]), Vec::<String>::new());
    // A tag in a code span is not a block tag.
    assert_eq!(lines(&["Text `@license` here."]), ["Text `@license` here."]);
}

#[test]
fn the_opener_strips_one_star_and_the_margin_strips_one_more() {
    // The third star of `/***` is the star of the margin.
    assert_eq!(read_all("/*** Extra star. */\nexport const a = 1;\n"), [(Scope::Paragraph, "Extra star.".into())]);
    assert_eq!(texts("/***\n * Three stars open it.\n */\nexport const a = 1;\n"), ["Three stars open it."]);
    assert_eq!(texts("/**\n * One.\n **/\n export const a = 1;\n"), ["One."]);
}

#[test]
fn each_line_loses_its_whitespace_its_star_and_one_space() {
    // A line with no star loses its whitespace too, so the indent of the first line does not affect this removal.
    assert_eq!(
        read_all("/**\n   No stars on this line.\n     More spaces go.\n */\nexport const a = 1;\n"),
        [(Scope::Paragraph, "No stars on this line.|More spaces go.".into())]
    );
    assert_eq!(
        texts("/**\n *\tA tab after the star stays.\n * One space goes.\n **/\nexport const a = 1;\n"),
        ["A tab after the star stays.|One space goes."]
    );
    // A line with no star in a margin of stars loses its whitespace as well.
    assert_eq!(texts("/**\n * One\n   two.\n */\nexport const a = 1;\n"), ["One|two."]);
    // A line with four spaces after the star and its space is code, because Markdown reads such an indent as code.
    assert_eq!(lines(&["Text.", "", "    code();"]), ["Text."]);
    // An indented line with no star has no indent left for Markdown to read as code, and it is prose.
    assert_eq!(texts("/**\n * Text.\n *\n     code();\n */\nexport const a = 1;\n"), ["Text.", "code();"]);
}

#[test]
fn the_edges_of_each_description_lose_their_whitespace_and_the_indent_within_stays() {
    // The first line of `@remarks` starts at its first character.
    // The indented line after the blank line is code.
    let blocks = lines(&["@remarks     First description.", "", "    const after = \"retained four spaces\";"]);
    assert_eq!(blocks, ["First description."]);
    assert_eq!(
        lines(&["", "    Indented summary starts here.", "", "    const code = 1;"]),
        ["Indented summary starts here."]
    );
}

#[test]
fn the_places_of_the_bytes_are_those_of_the_source() {
    let text = "  /**\n   * \u{e9}a *b*\n   * @returns c\n   */\nexport const a = 1;\n";
    let comment = comments_of("a.ts", text).unwrap_or_default().remove(0);
    let tags = ProjectTags::default();
    let output = read(&comment, &tags);
    let places: Vec<(usize, usize)> =
        output.blocks[0].runs[0].places.iter().flatten().map(|place| (place.line.get(), place.offset.get())).collect();
    assert_eq!(&places[..3], [(2, 5), (2, 5), (2, 7)]);
    let returns = output.blocks[1].runs.iter().flat_map(|run| run.places.iter().flatten()).next();
    assert_eq!(returns, Some(&Place::on(3, 14)));
}

#[test]
fn a_tag_name_is_a_letter_then_letters_digits_or_dashes_before_whitespace_a_brace_or_the_end() {
    // `@Returns` is an unknown tag, because a tag name is case sensitive.
    let blocks = lines(&[
        "Mail a@b.c, scope @scope/pkg, (@param x), @returns. and \\@param stay text.",
        "@Returns A tag with a capital.",
    ]);
    assert_eq!(
        blocks,
        ["Mail a@b.c, scope @scope/pkg, (@param x), @returns. and @param stay text.", "A tag with a capital."]
    );
    assert_eq!(lines(&["Text @x-1 more."]), ["Text @x-1 more."]);
}

#[test]
fn a_lowercase_inheritdoc_is_the_block_tag_inherit_doc() {
    // TypeDoc produces the block tag `@inheritDoc`, whose content produces no block.
    assert_eq!(lines(&["Summary.", "@inheritdoc Base"]), ["Summary."]);
    // The manual says that TypeDoc rewrites `@inheritdoc`, and the code does it for a block tag only.
    // So the reader reads the inline tag as `{@inheritDoc}`, whose reference is markup.
    assert_eq!(lines(&["Summary {@inheritdoc Base} here."]), ["Summary  here."]);
}

#[test]
fn a_block_tag_ends_the_part_before_it_when_it_is_first_on_its_line() {
    let blocks = lines(&["Summary.", "@unknown An undocumented paragraph.", "@remarks Last."]);
    assert_eq!(blocks, ["Summary.", "An undocumented paragraph.", "Last."]);
    // The text directly after the comment opener is first on its line, also when the comment has one line.
    assert_eq!(texts("/** @remarks Words. */\nexport const a = 1;\n"), ["Words."]);
    assert_eq!(lines(&["  @remarks Indented."]), ["Indented."]);
}

#[test]
fn a_tag_after_other_text_on_its_line_is_text_also_a_known_block_tag() {
    // TSDoc says that a block tag is the first element on a line.
    // TypeDoc 0.28.20 produces the summary `Mail me` and the tags `@home` and `@alice` for the first comment.
    // It produces the summary `Summary with` and the tag `@remarks` for the third.
    assert_eq!(
        texts("/** Mail me @home or ping @alice about it. */\nexport const a = 1;\n"),
        ["Mail me @home or ping @alice about it."]
    );
    assert_eq!(
        lines(&["Summary with @unknown More words.", "@remarks Last."]),
        ["Summary with @unknown More words.", "Last."]
    );
    assert_eq!(lines(&["Summary with @remarks words."]), ["Summary with @remarks words."]);
    assert_eq!(lines(&["{@link a} @returns words."]), ["`a` @returns words."]);
    // No type annotation follows such a tag, so its braces are text.
    assert_eq!(lines(&["Text @home {not a type} more."]), ["Text @home {not a type} more."]);
}

#[test]
fn a_modifier_consumes_only_its_name_and_its_line_leaves_a_blank_line() {
    // TypeDoc produces a summary of two paragraphs, with two spaces where `@internal` was.
    assert_eq!(
        lines(&["First paragraph @internal goes on.", "@beta", "Second line."]),
        ["First paragraph  goes on.", "Second line."]
    );
    // The default list of modifier tags contains `@sealed`, `@hideconstructor` and `@primaryExport` too.
    assert_eq!(
        lines(&["@param x The value", "@sealed @hideconstructor @primaryExport and more."]),
        ["The value|and more."]
    );
}

#[test]
fn a_modifier_after_an_example_stays_in_its_part() {
    // TypeDoc puts `@internal` into the code of the example, and `@remarks` after `@internal` starts a part.
    assert_eq!(
        lines(&["@example", "heads(\"x\");", "@internal", "@remarks A following paragraph."]),
        ["A following paragraph."]
    );
    // In an example with a fence, the text after the modifier is prose of the example.
    assert_eq!(lines(&["@example Title", "Text @internal more.", "```ts", "f();", "```"]), ["Title", "Text  more."]);
}

#[test]
fn an_inline_tag_opens_with_a_brace_and_a_name_after_optional_whitespace_on_its_line() {
    // `{ @link tagForms}` is an inline tag.
    // A `{` before a line feed is text, so the `@link` on the next line starts a block tag.
    let blocks =
        lines(&["Before { @link tagForms} after.", "Brace {", "@link tagForms} split.", "Empty {@link} here."]);
    assert_eq!(blocks, ["Before `tagForms` after.|Brace {", "tagForms} split.|Empty  here."]);
}

#[test]
fn an_inline_tag_ends_at_the_first_closing_brace_and_its_line_feeds_stay_line_feeds() {
    // The body of `{@link tagForms {x}` is `tagForms {x`, with the label `{x`.
    assert_eq!(lines(&["Nested {@link tagForms {x} y} rest."]), ["Nested {x y} rest."]);
    // The body of `{@unknown Payload` includes the next line, and the line feed stays.
    assert_eq!(
        read_all("/** Before. {@unknown Payload\n * continued} after. */\nexport const a = 1;\n"),
        [(Scope::Paragraph, "Before. Payload|continued after.".into())]
    );
}

#[test]
fn an_inline_tag_with_no_closing_brace_consumes_the_rest_of_the_comment_and_reports_a_finding() {
    // TypeDoc warns at the `{` that the tag does not close, and the tag includes `@remarks` in its body.
    let text = "/** Before.\n * {@link heads|Unclosed\n * @remarks Swallowed?\n */\nexport const a = 1;\n";
    assert_eq!(texts(text), ["Before.|Unclosed|@remarks Swallowed?"]);
    assert_eq!(findings(text), [(2, 4, "malformed-doc-comment".to_string())]);
    let message = &read_with(text, &ProjectTags::default())[0].findings[0].message;
    assert_eq!(
        message,
        "the inline tag `{@link` has no closing brace, so TypeDoc reads the rest of the comment into it: close it"
    );
}

#[test]
fn an_unclosed_inline_tag_reports_no_finding_where_typedoc_emits_no_warning() {
    // A name with no token after it is text, and TypeDoc warns about nothing (`inlineTag`, `parser.ts` 747-758).
    let text = "/** Ends with {@link */\nexport const a = 1;\n";
    assert_eq!(texts(text), ["Ends with {@link"]);
    assert_eq!(findings(text), []);
    // `exampleBlock` (`parser.ts` 493-503) reads an example with its warnings off.
    // An example with no fence is code, so TypeDoc does not read it a second time and warns about nothing.
    let text = "/**\n * Text.\n * @example\n * f({@link x);\n * @remarks More.\n */\nexport const a = 1;\n";
    assert_eq!(texts(text), ["Text."]);
    assert_eq!(findings(text), []);
}

#[test]
fn an_escape_protects_a_character_from_the_tag_scan_and_from_markdown() {
    assert_eq!(
        lines(&["Escaped \\{@link tagForms} brace and \\@returns text."]),
        ["Escaped {@link tagForms} brace and @returns text."]
    );
    // The manual says that TypeDoc escapes `{}@/` and passes all other escapes to Markdown.
    // The Markdown parser reads an escaped backtick as a backtick that opens no code span.
    // `blockLexer.ts` of TypeDoc 0.28.20 adds the backtick to its list of escapes and drops the backslash.
    assert_eq!(lines(&["A \\`tick and `code` here."]), ["A `tick and `code` here."]);
    assert_eq!(lines(&["Escaped \\` and \\{ \\@x \\/ done."]), ["Escaped ` and { @x / done."]);
    assert_eq!(lines(&["Two \\`ticks\\` stay."]), ["Two `ticks` stay."]);
    // In code, the lexer drops the backslash of `\/`, so `*\/` is `*/` (the case of a backtick in `lexBlockComment2`).
    assert_eq!(lines(&["Code `*\\/` here."]), ["Code `*/` here."]);
}

#[test]
fn a_code_span_and_a_fence_protect_their_tags_as_commonmark_reads_them() {
    assert_eq!(
        lines(&["Text before a code span `@returns protected`."]),
        ["Text before a code span `@returns protected`."]
    );
    assert_eq!(lines(&["Code ```a``` inline and ``b", "c`` across."]), ["Code `a` inline and `b`|`c` across."]);
    // A fence closes at a line of its own, so a run of backticks within a line closes nothing.
    // The text after that run, a tag included, stays in the fence, which contains no prose.
    let blocks = lines(&["Text.", "```ts", "fence() ``` closes midline", "@returns after it"]);
    assert_eq!(blocks, ["Text."]);
    let blocks = lines(&["Text.", "```ts", "fence() ``` closes midline", "```", "@returns after it"]);
    assert_eq!(blocks, ["Text.", "after it"]);
    assert_eq!(lines(&["Text.", "```ts", "@example protected", "```", "More."]), ["Text.", "More."]);
    // A backslash is not an escape in a code span, so the span `\` ends at its second backtick.
    // The reader reads the tag after that span.
    assert_eq!(lines(&["Use `\\` or `/`, see {@link Foo}."]), ["Use `\\` or `/`, see `Foo`."]);
    // A backslash before a backtick outside a code span escapes the backtick, so no code span opens.
    // So the reader reads the tag.
    assert_eq!(lines(&["Escaped \\`{@link Foo}\\` ticks."]), ["Escaped ``Foo`` ticks."]);
}

#[test]
fn a_blank_line_prevents_a_code_span_and_an_unclosed_fence_runs_to_the_end() {
    assert_eq!(lines(&["Blank ``d", "", "e`` span."]), ["Blank ``d", "e`` span."]);
    assert_eq!(lines(&["Text.", "```ts", "never(closed);", "@returns inside"]), ["Text."]);
    // A run of three backticks after text on its line opens no fence, and with no closing run it is text.
    assert_eq!(lines(&["Text ```x more.", "@returns The value."]), ["Text ```x more.", "The value."]);
}

#[test]
fn a_tilde_fence_protects_its_tags_and_an_indented_block_does_not() {
    // The Code Blocks page says that TypeDoc supports "fenced code blocks".
    // It also says that an indented block does not protect its tags.
    // TypeDoc 0.28.20 produces the tag `@remarks` for the line in the tilde fence.
    let blocks = lines(&[
        "Text.",
        "~~~ts",
        "@remarks Protected in a tilde fence.",
        "~~~",
        "",
        "    @throws Tag recognized in an indented block.",
    ]);
    assert_eq!(blocks, ["Text.", "Tag recognized in an indented block."]);
    // A closing run needs as many tildes as the opening run.
    // A fence that never closes runs to the end, and a run within a line is text.
    assert_eq!(lines(&["Text.", "~~~~", "@a in", "~~~", "@b still in", "~~~~~", "@returns Out."]), ["Text.", "Out."]);
    assert_eq!(lines(&["Text.", "~~~", "@returns never closed"]), ["Text."]);
    assert_eq!(lines(&["Text ~~~ here.", "@returns Out."]), ["Text ~~~ here.", "Out."]);
}

#[test]
fn the_head_of_a_named_tag_runs_up_to_whitespace_outside_brackets_with_its_spaces_and_dashes() {
    // These are the cases of `extractTagName` in `src/test/comments.test.ts` of TypeDoc.
    for (head, description) in [
        ("T - ", "abc"),
        ("Ta ", "abc"),
        ("[T] - ", "abc"),
        ("[  Ta ] - ", "abc"),
        ("[T = 1] - ", "abc"),
        ("[  Ta = 'x'] - ", "abc"),
        ("[T = []] - ", "abc"),
        ("[Ta = '['] - ", "abc"),
        ("T --- ", "abc"),
        ("{string} [T = [1, [\"st[r\"]]] ", "Param text"),
    ] {
        assert_eq!(lines(&[&format!("@param {head}{description}")]), [description], "{head}");
    }
    // An incomplete bracket consumes the rest of the line, and TypeDoc drops the part.
    assert_eq!(lines(&["@param [T - abc"]), Vec::<String>::new());
    assert_eq!(
        lines(&["@param {string} [x=\"some value\"] --- Description after the optional name."]),
        ["Description after the optional name."]
    );
}

#[test]
fn the_summary_and_the_descriptions_of_the_prose_tags_are_prose() {
    let blocks = lines(&[
        "Summary.",
        "@remarks Remarks.",
        "@privateRemarks Private.",
        "@deprecated Deprecated.",
        "@returns Returns.",
        "@return Return.",
        "@throws Throws.",
        "@yields Yields.",
        "@summary Summary tag.",
    ]);
    assert_eq!(
        blocks,
        [
            "Summary.",
            "Remarks.",
            "Private.",
            "Deprecated.",
            "Returns.",
            "Return.",
            "Throws.",
            "Yields.",
            "Summary tag."
        ]
    );
}

#[test]
fn the_first_line_of_a_category_or_group_description_is_its_name() {
    assert_eq!(lines(&["@categoryDescription Things", "The things of this module."]), ["The things of this module."]);
    assert_eq!(lines(&["@groupDescription Group name", "The group.", "", "More."]), ["The group.", "More."]);
    assert_eq!(lines(&["@groupDescription Only a name"]), Vec::<String>::new());
}

#[test]
fn the_first_name_of_a_named_tag_and_a_type_annotation_are_markup_and_the_description_is_prose() {
    let blocks = lines(&[
        "@param a -- The value",
        "  on two lines.",
        "@param b",
        "  The description on the next line.",
        "@typeParam T - Type.",
        "@template U The template.",
        "@prop p Prop.",
        "@property q Property.",
        "@callback Handler Called back.",
        "@typedef Shape A shape.",
        "@returns {number} The sum.",
    ]);
    assert_eq!(
        blocks,
        [
            "The value|on two lines.",
            "The description on the next line.",
            "Type.",
            "The template.",
            "Prop.",
            "Property.",
            "Called back.",
            "A shape.",
            "The sum."
        ]
    );
    assert_eq!(lines(&["@param {{", "  a: string", "}} x The value."]), ["The value."]);
}

#[test]
fn a_tag_after_a_head_only_tag_line_starts_its_own_part() {
    assert_eq!(lines(&["@param a", "@returns After a head-only param."]), ["After a head-only param."]);
}

#[test]
fn the_title_of_a_fenced_example_is_a_heading_and_the_rest_outside_the_code_is_prose() {
    let blocks = read_all(
        "/** @example Named example\n * Another paragraph.\n * ```ts\n * @throws protected by ticks\n * ```\n */\nexport const a = 1;\n",
    );
    assert_eq!(blocks, [(Scope::Heading(1), "Named example".into()), (Scope::Paragraph, "Another paragraph.".into())]);
    // TypeDoc reads the tag line as written, and the reader reads a code span as code with its backticks as markup.
    assert_eq!(lines(&["@example Title with `code` in it", "```ts", "f(2);", "```"]), ["Title with `code` in it"]);
}

#[test]
fn a_code_span_across_lines_in_the_title_of_an_example_has_a_break() {
    // TypeDoc 0.28.20 retains the whole code span in the title.
    // A line feed in code is a `Break`, and no run of code contains it.
    let text = "/**\n * @example Title `a\n * b`\n * ```ts\n * f();\n * ```\n */\nexport const a = 1;\n";
    assert_eq!(read_all(text), [(Scope::Heading(1), "Title `a`|`b`".into())]);
    let blocks = read_with(text, &ProjectTags::default());
    let runs = &blocks[0].blocks[0].runs;
    assert!(runs.iter().all(|run| run.kind != Kind::Masked || !run.text.contains('\n')), "{runs:?}");
}

#[test]
fn the_caption_of_an_unfenced_example_is_a_heading_and_its_body_is_code() {
    let text = "/**\n * Text.\n * @example <caption>A caption</caption>\n * heads(\"x\");\n */\nexport const a = 1;\n";
    assert_eq!(read_all(text), [(Scope::Paragraph, "Text.".into()), (Scope::Heading(1), "A caption".into())]);
    let blocks = read_with(text, &ProjectTags::default());
    assert_eq!(blocks[0].skips.get(&LineNumber::new(4)), Some(&Skip::Code));
    assert_eq!(blocks[0].skips.get(&LineNumber::new(3)), None);
    // If text follows the caption on its line, the caption is code.
    assert_eq!(lines(&["@example <caption>A caption</caption> trailing", "f(1);"]), Vec::<String>::new());
    // A caption ends at the first `</caption>` that only whitespace follows on its line.
    assert_eq!(lines(&["@example <caption>a</caption>b</caption>", "f(1);"]), ["a</caption>b"]);
}

#[test]
fn the_body_of_a_default_value_is_code_unless_it_contains_code_or_an_inline_tag() {
    let text = "/**\n * @default 5\n * @defaultValue `true` when enabled.\n * @default {@link a} plus one.\n */\nexport const a = 1;\n";
    assert_eq!(texts(text), ["`true` when enabled.", "`a` plus one."]);
    let outputs = read_with(text, &ProjectTags::default());
    assert_eq!(outputs[0].skips.get(&LineNumber::new(2)), Some(&Skip::Code));
}

#[test]
fn the_values_of_the_value_tags_produce_no_block() {
    let mut tags = strings(&[
        "category",
        "document",
        "extends",
        "augments",
        "group",
        "inheritDoc",
        "jsx",
        "module",
        "mergeModuleWith",
        "satisfies",
        "sortStrategy",
        "type",
        "inlineType",
        "preventInline",
        "expandType",
        "preventExpand",
    ]);
    for tag in &mut tags {
        *tag = format!("@{tag} Some words here.");
    }
    let mut all = vec!["Summary.".to_string()];
    all.extend(tags);
    let borrowed: Vec<&str> = all.iter().map(String::as_str).collect();
    assert_eq!(lines(&borrowed), ["Summary."]);
}

#[test]
fn the_content_of_this_see_since_and_author_is_prose() {
    // TypeDoc uses the content of `@this` as the description of the `this` parameter, with a type annotation in front.
    assert_eq!(lines(&["@this {Request} parameter description for `this`"]), ["parameter description for `this`"]);
    // `@see` lists references, and the text outside a link is the text of the author.
    assert_eq!(
        lines(&["@see {@link Foo} for the returned data structure", "@see [Factorial](https://a.b/c) and your SDK"]),
        ["`Foo` for the returned data structure", "Factorial and your SDK"]
    );
    // The pages say that TypeDoc renders `@since` and `@author` as a paragraph.
    assert_eq!(lines(&["@since Introduced in v1.2.3", "@author John Smith"]), ["Introduced in v1.2.3", "John Smith"]);
}

#[test]
fn the_body_of_an_unknown_block_or_inline_tag_is_prose_in_its_place() {
    assert_eq!(
        lines(&["Text {@custom inline words} here.", "@custom Block words."]),
        ["Text inline words here.", "Block words."]
    );
    assert_eq!(
        read_all("/**\n * - Item {@custom words}.\n */\nexport const a = 1;\n"),
        [(Scope::ListItem, "Item words.".into())]
    );
}

#[test]
fn a_link_with_no_label_is_code_and_a_label_hides_its_target() {
    let blocks = lines(&[
        "See {@link heads}, {@link heads|An explicit label}, {@linkplain heads Another label},",
        "{@link \"some module\"!Foo#bar:member | Quoted}, {@link https://example.test/x Site label},",
        "{@link Foo.bar:(1)} and {@link module!~local}.",
    ]);
    assert_eq!(
        blocks,
        [concat!(
            "See `heads`, An explicit label, Another label,|Quoted, Site label,|",
            "`Foo.bar:(1)` and `module!~local`."
        )]
    );
    // A line feed in the label stays a line feed, and no character that the author did not write appears.
    assert_eq!(lines(&["See {@link heads the", "label}."]), ["See the|label."]);
    // The label is Markdown of its part.
    assert_eq!(lines(&["See {@link heads the *bold* `x`}."]), ["See the bold `x`."]);
    // The target ends at the first whitespace, so `A2!` is the label.
    assert_eq!(
        lines(&["{@link AnotherName | A!} {@link AnotherName A2!} {@link AnotherName}"]),
        ["A! A2! `AnotherName`"]
    );
}

#[test]
fn a_pipe_after_an_escaped_quote_within_a_quoted_target_is_part_of_the_target() {
    // `parseString` skips `\"` in a quoted name, so the pipe inside it splits nothing.
    // TypeDoc 0.28.20 reads the target `"a\"|b"!Foo` and the label `label`.
    assert_eq!(lines(&["See {@link \"a\\\"|b\"!Foo | label} here."]), ["See label here."]);
    assert_eq!(lines(&["{@link \"a\\\"|b\"!Foo | label}"]), ["label"]);
    // The pipe after the quoted name separates the target from the label.
    assert_eq!(lines(&["See {@link \"a\\\"b\"!Foo|label} here."]), ["See label here."]);
}

#[test]
fn linkcode_and_linkplain_read_as_link_does() {
    // JSDoc names `{@linkcode}` and `{@linkplain}` as synonyms of `{@link}`.
    // TypeDoc resolves them with the same method.
    // So each target and each label has the kind that it has in `{@link}`.
    assert_eq!(
        lines(&["Use {@linkcode child} or {@linkcode child | the label} or {@linkplain child plain label}."]),
        ["Use `child` or the label or plain label."]
    );
}

#[test]
fn the_arguments_of_inherit_doc_label_and_include_are_markup() {
    assert_eq!(
        lines(&["A {@inheritDoc Base} b {@label LABEL} c {@include ./a.md#r} d {@includeCode ./a.ts:1-3} e."]),
        ["A  b  c  d  e."]
    );
}

#[test]
fn the_marker_of_an_alert_is_not_prose() {
    assert_eq!(lines(&["> [!NOTE]", "> The file is large."]), ["The file is large."]);
}

#[test]
fn each_markdown_block_has_its_scope() {
    let blocks = read_all(
        "/**\n * Para.\n *\n * # Head\n *\n * - item\n *\n * > quote\n *\n * ![alt text](i.png)\n */\nexport const a = 1;\n",
    );
    assert_eq!(
        blocks,
        [
            (Scope::Paragraph, "Para.".into()),
            (Scope::Heading(1), "Head".into()),
            (Scope::ListItem, "item".into()),
            (Scope::BlockQuote, "quote".into()),
            (Scope::Paragraph, String::new()),
            (Scope::AltText, "alt text".into()),
        ]
    );
}

#[test]
fn marks_destinations_and_definitions_are_markup_and_a_character_reference_is_prose() {
    // The reader reads no strikethrough, so its tildes stay text.
    assert_eq!(
        lines(&["A *b* **c** ~~d~~ [word](http://a.b) and [ref][r] &amp; done.", "", "[r]: http://c.d"]),
        ["A b c ~~d~~ word and ref & done."]
    );
}

#[test]
fn a_hard_break_and_br_are_breaks() {
    let outputs = read_with("/**\n * One\\\n * two<br>three.\n */\nexport const a = 1;\n", &ProjectTags::default());
    let kinds: Vec<Kind> = outputs[0].blocks[0].runs.iter().map(|run| run.kind).collect();
    // The `\` of the hard break and the `<br>` each produce one `Break`, and no `Dropped` run.
    let hard = Kind::Break(Break::Hard);
    assert_eq!(kinds, [Kind::Prose, hard, Kind::Prose, hard, Kind::Prose]);
    assert_eq!(lines(&["<p>One<br>two</p>"]), ["One|two"]);
}

#[test]
fn a_code_span_an_autolink_and_the_code_elements_are_code_also_across_lines() {
    // TypeDoc passes a `<code>` element across two lines to its output unchanged.
    assert_eq!(lines(&["Text <code>one", "two</code> after."]), ["Text `one`|`two` after."]);
    assert_eq!(
        lines(&["A `x` <https://a.b> <tt>t</tt> <kbd>k</kbd> <samp>s</samp> z."]),
        ["A `x` `https://a.b` t `k` `s` z."]
    );
}

#[test]
fn an_html_tag_is_markup_and_an_html_block_contains_prose() {
    assert_eq!(lines(&["Text <b>bold</b> <span class=\"x\">span</span>."]), ["Text bold span."]);
    assert_eq!(
        read_all(
            "/**\n * Text.\n *\n * <div><p>A paragraph in HTML.</p><img alt=\"Alt\"></div>\n */\nexport const a = 1;\n"
        ),
        [
            (Scope::Paragraph, "Text.".into()),
            (Scope::Paragraph, "A paragraph in HTML.".into()),
            (Scope::AltText, "Alt".into()),
        ]
    );
}

#[test]
fn comments_raw_text_tables_and_code_blocks_produce_no_block_and_pre_contains_prose() {
    let blocks = lines(&[
        "Text.",
        "",
        "<!-- tersely-ignore: -->",
        "",
        "<script>var a;</script>",
        "",
        "<pre>",
        "raw",
        "</pre>",
        "",
        "| a | b |",
        "|---|---|",
        "| c | d |",
        "",
        "```",
        "code",
        "```",
    ]);
    assert_eq!(blocks, ["Text.", "raw"]);
    let outputs = read_with("/**\n * Text.\n *\n * <!-- note -->\n */\nexport const a = 1;\n", &ProjectTags::default());
    assert_eq!(outputs[0].markup.get(&LineNumber::new(4)), Some(&vec!["<!-- note -->".to_string()]));
}

#[test]
fn raw_html_retains_its_references_and_the_text_between_inline_tags_decodes_them() {
    // The parser of TypeDoc decodes no reference in an HTML block, so the reference stays as written.
    assert_eq!(
        read_all("/**\n * <div>don&apos;t &amp; &#65;</div>\n */\nexport const a = 1;\n"),
        [(Scope::Paragraph, "don&apos;t &amp; &#65;".into())]
    );
    // The text between two inline tags is text of an inline element, which the rule `entity` decodes.
    assert_eq!(lines(&["Text <span>don&apos;t &amp; &#65;</span>."]), ["Text don't & A."]);
}

#[test]
fn a_bare_url_stays_prose_in_the_reader_and_the_unit_step_masks_it() {
    // The shared unit step masks each bare URL as GFM does, so the reader does not set `links_bare_urls`.
    assert_eq!(
        lines(&["See example.org, README.md and https://a.b/c) or www.x.com."]),
        ["See example.org, README.md and https://a.b/c) or www.x.com."]
    );
    assert!(!read_with("/** A. */\nexport const a = 1;\n", &ProjectTags::default())[0].links_bare_urls);
}

#[test]
fn a_link_target_is_the_text_up_to_the_pipe_or_up_to_the_first_whitespace() {
    // A call, a path and a module have no grammar here.
    // The target is the text up to a pipe or whitespace.
    assert_eq!(
        lines(&["{@link process.hrtime.bigint()} and {@link ../../api/Project#Project.name | label}."]),
        ["`process.hrtime.bigint()` and label."]
    );
    assert_eq!(
        lines(&["{@link import('./a.js').Renderer Renderer} and {@link a.b() | the label}."]),
        ["Renderer and the label."]
    );
    assert_eq!(lines(&["{@link a-b label} and {@link Foo. label2}."]), ["label and label2."]);
    // A pipe ends the target after whitespace too, and the whitespace before it is not part of the target.
    assert_eq!(lines(&["{@link Foo bar | the label}"]), ["the label"]);
    // Whitespace and a pipe inside a quoted name end nothing, and a backslash escapes a quotation mark there.
    assert_eq!(
        lines(&["{@link \"my module\"!Foo} and {@link \"a b\"!Foo label}."]),
        ["`\"my module\"!Foo` and label."]
    );
    assert_eq!(lines(&["{@link \"a\\\"|b\"!Foo | label}"]), ["label"]);
    // A quoted name with no closing quotation mark runs to the end.
    assert_eq!(lines(&["See {@link \"a b} end."]), ["See `\"a b` end."]);
}

#[test]
fn the_prose_of_a_part_that_a_build_hides_stays() {
    // The default build omits `@privateRemarks`, and `@internal` hides a declaration with `--excludeInternal`.
    assert_eq!(
        lines(&["@internal", "Summary.", "@privateRemarks The default build hides these words."]),
        ["Summary.", "The default build hides these words."]
    );
}

#[test]
fn the_three_lists_of_the_project_read_tags_that_typedoc_does_not_know() {
    let tags =
        ProjectTags::new(strings(&["note", "category"]), strings(&["true", "note"]), strings(&["library", "true"]));
    let text = concat!(
        "/**\n * Returns @true or {@true} here.\n * @note A note.\n * @library wxcore\n * more of it.\n",
        " * @category A reference.\n * {@library x} and {@note inline words}.\n */\nexport const a = 1;\n"
    );
    let summaries: Vec<String> = render_outputs(&read_with(text, &tags)).into_iter().map(|(_, text)| text).collect();
    assert_eq!(summaries, ["Returns `@true` or `@true` here.", "A note."]);
    // A default tag retains its reading: `@category` produces no block.
    let text = "/**\n * Text.\n * @category A reference.\n * @remarks {@library x} and {@note inline words}.\n */\nexport const a = 1;\n";
    let summaries: Vec<String> = render_outputs(&read_with(text, &tags)).into_iter().map(|(_, text)| text).collect();
    assert_eq!(summaries, ["Text.", "and inline words."]);
}

#[test]
fn a_tag_that_the_documentation_does_not_define_is_prose_unless_a_list_names_it() {
    // TypeDoc 0.28.20 warns on such a tag and reads its body as the body of any block tag, and no page defines it.
    for name in ["sa", "version", "date", "copyright"] {
        let text = format!("/**\n * @{name} First release.\n */\nexport const a = 1;\n");
        assert_eq!(read_all(&text), [(Scope::Paragraph, "First release.".into())], "{name}");
        let ignore = ProjectTags::new(Vec::new(), Vec::new(), strings(&[name]));
        assert_eq!(render_outputs(&read_with(&text, &ignore)), [], "{name}");
    }
    // Whatever the lists say, a tag of TypeDoc retains its reading.
    let text = "/**\n * @category First release.\n */\nexport const a = 1;\n";
    let prose = ProjectTags::new(strings(&["category"]), Vec::new(), Vec::new());
    assert_eq!(render_outputs(&read_with(text, &prose)), []);
}

#[derive(Debug, PartialEq, Eq)]
struct NestingSummary {
    block_count: usize,
    finding_locations: Vec<(usize, usize)>,
}

/// Returns the number of blocks and the line and column of each finding of the first doc comment of `text`.
fn nesting(text: &str) -> NestingSummary {
    let output = &read_with(text, &ProjectTags::default())[0];
    NestingSummary {
        block_count: output.blocks.len(),
        finding_locations: output.findings.iter().map(|finding| (finding.line.get(), finding.column.get())).collect(),
    }
}

/// These are the openers and the closers of the kinds of levels that the reader counts.
const LEVELS: [(&str, &str); 7] = [
    ("> ", ""),
    ("- ", ""),
    ("1. ", ""),
    ("<blockquote>", "</blockquote>"),
    ("<ul>", "</ul>"),
    ("<ol>", "</ol>"),
    ("<dl>", "</dl>"),
];

fn nested(open: &str, close: &str, levels: usize) -> String {
    format!("/** {}x{} */\nexport const a = 1;\n", open.repeat(levels), close.repeat(levels))
}

#[test]
fn each_kind_of_level_nests_100_levels_and_the_level_past_the_limit_is_a_finding_at_its_opener() {
    for (open, close) in LEVELS {
        assert_eq!(
            nesting(&nested(open, close, 100)),
            NestingSummary { block_count: 1, finding_locations: vec![] },
            "{open}"
        );
        // Level 101 opens after `/** ` and 100 openers.
        let column = 4 + open.chars().count() * 100 + 1;
        assert_eq!(
            nesting(&nested(open, close, 101)),
            NestingSummary { block_count: 0, finding_locations: vec![(1, column)] },
            "{open}"
        );
    }
}

#[test]
fn a_comment_of_10000_levels_of_each_kind_returns_with_the_finding() {
    for (open, close) in LEVELS {
        let column = 4 + open.chars().count() * 100 + 1;
        assert_eq!(
            nesting(&nested(open, close, 10_000)),
            NestingSummary { block_count: 0, finding_locations: vec![(1, column)] },
            "{open}"
        );
    }
}

#[test]
fn quotes_lists_and_elements_count_together_and_the_parts_of_a_comment_count_apart() {
    // 60 block quotes and 41 `ul` elements are 101 levels in all.
    let text = format!("/** {}{}x{} */\nexport const a = 1;\n", "> ".repeat(60), "<ul>".repeat(41), "</ul>".repeat(41));
    assert_eq!(
        nesting(&text),
        NestingSummary { block_count: 0, finding_locations: vec![(1, 4 + 2 * 60 + 4 * 40 + 1)] }
    );
    // The summary and the content of a block tag are separate texts for the Markdown, so their levels count separately.
    let part = "> ".repeat(60);
    let text = format!("/**\n * {part}x\n * @remarks {part}y\n */\nexport const a = 1;\n");
    assert_eq!(nesting(&text), NestingSummary { block_count: 2, finding_locations: vec![] });
    // A block tag contains the overflowing text, and the whole comment produces no block.
    let overflow_quotes = "> ".repeat(101);
    let text = format!("/**\n * Text.\n * @remarks {overflow_quotes}y\n */\nexport const a = 1;\n");
    assert_eq!(nesting(&text), NestingSummary { block_count: 0, finding_locations: vec![(3, 12 + 2 * 100 + 1)] });
}
