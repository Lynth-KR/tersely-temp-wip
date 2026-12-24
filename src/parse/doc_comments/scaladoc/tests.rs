// SPDX-License-Identifier: MIT
//! These are the tests of the reader of Scaladoc comments.
//! Each test checks the lines, the main description and the tags that `Cleaner.clean` and `Preparser.preparse` of
//! Scaladoc 3.10.1 produce for its input.
//! HTML is an exception, because the reader reads it as CommonMark.
//! A comment of the test states each other exception.

use super::*;
use crate::parse::comments_of;
use crate::parse::extract::CommentKind;
use crate::parse::ir::map::Scope;
use crate::text::position::LineNumber;

/// Returns the blocks of each doc comment of the Scala source `text`, with the tags `tags`.
fn read_with(text: &str, tags: &ProjectTags) -> Vec<ReaderOutput> {
    comments_of("a.scala", text)
        .unwrap_or_default()
        .iter()
        .filter(|comment| comment.kind == CommentKind::Doc)
        .map(|comment| read(comment, tags))
        .collect()
}

/// Returns the scope and the text of each block that contains text.
/// Masked text is in backticks.
/// Dropped text is absent.
/// A break is `|`.
fn scoped_texts(outputs: &[ReaderOutput]) -> Vec<(Scope, String)> {
    let mut blocks = Vec::new();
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
            let text = text.trim_matches([' ', '|']).to_string();
            if !text.is_empty() {
                blocks.push((block.scope, text));
            }
        }
    }
    blocks
}

fn texts(text: &str) -> Vec<String> {
    scoped_texts(&read_with(text, &ProjectTags::default())).into_iter().map(|(_, text)| text).collect()
}

/// Returns the texts of a comment whose lines are `lines`, each after `  * `.
fn comment_texts(lines: &[&str]) -> Vec<String> {
    texts(&comment(lines))
}

fn comment(lines: &[&str]) -> String {
    let mut text = "/**\n".to_string();
    for line in lines {
        text.push_str("  * ");
        text.push_str(line);
        text.push('\n');
    }
    text.push_str("  */\nclass A\n");
    text
}

fn strings(names: &[&str]) -> Vec<String> {
    names.iter().map(ToString::to_string).collect()
}

#[test]
fn a_comment_produces_markdown_with_the_extensions_of_the_spec_of_gfm() {
    assert_eq!(
        comment_texts(&["# Title", "", "Some *text* and `code` and ~~gone~~.", "", "- item", "", "> quote"]),
        ["Title", "Some text and `code` and gone.", "item", "quote"]
    );
    assert_eq!(comment_texts(&["| a | b |", "|---|---|", "| 1 | 2 |"]), Vec::<String>::new());
    // A footnote and an emoji code are not part of the spec of GFM, so they are text.
    assert_eq!(comment_texts(&["Text[^1] :smile:.", "", "[^1]: The note."]), ["Text[^1] :smile:.", "[^1]: The note."]);
}

#[test]
fn the_margin_of_a_line_is_its_blanks_one_star_and_at_most_two_blanks() {
    // Four blanks remain after the margin of the third line, so it is a code block.
    assert_eq!(comment_texts(&["Text.", "", "     code()", "", "After."]), ["Text.", "After."]);
    assert_eq!(comment_texts(&["Text.", "", "    Not code.", "", "After."]), ["Text.", "Not code.", "After."]);
    assert_eq!(texts("/** First.\n    Second without a star.\n  */\nclass A\n"), ["First.|Second without a star."]);
    assert_eq!(texts("/** One line. */\nclass A\n"), ["One line."]);
    assert_eq!(texts("/**/\nclass A\n"), Vec::<String>::new());
}

#[test]
fn a_tag_of_the_guide_produces_its_text_as_prose_and_a_tag_of_a_value_produces_nothing() {
    assert_eq!(
        comment_texts(&[
            "Body.",
            "@param x the x",
            "@tparam T the type",
            "@throws IllegalStateException when closed",
            "@return the result",
            "@groupname G The group",
            "@since 1.0",
            "@author Me",
            "@version 2",
            "@group G",
            "@groupprio G 3",
            "@syntax markdown",
        ]),
        ["Body.", "the x", "the type", "when closed", "the result", "The group"]
    );
}

#[test]
fn a_tag_that_the_guide_does_not_name_is_prose_unless_the_project_names_it() {
    assert_eq!(comment_texts(&["@todo Fix it.", "@usecase def f: Int"]), ["Fix it.", "def f: Int"]);
    let tags = ProjectTags::new(strings(&["todo"]), strings(&["usecase"]), strings(&["internal"]));
    let outputs = read_with(&comment(&["@todo Fix it.", "@usecase def f: Int", "@internal Hidden."]), &tags);
    assert_eq!(scoped_texts(&outputs), [(Scope::Paragraph, "Fix it.".to_string())]);
    assert_eq!(outputs[0].skips.get(&LineNumber::new(3)), Some(&Skip::Code));
    assert_eq!(outputs[0].skips.get(&LineNumber::new(4)), None);
}

#[test]
fn the_name_of_a_tag_can_contain_an_at_sign() {
    // `SimpleTagRegex` reads `@foo@bar` as the tag `foo@bar`, so the configuration accepts that name.
    assert!(is_tag_name("foo@bar"));
    let tags = ProjectTags::new(Vec::new(), Vec::new(), strings(&["foo@bar"]));
    let outputs = read_with(&comment(&["Body.", "@foo@bar Hidden."]), &tags);
    assert_eq!(scoped_texts(&outputs), [(Scope::Paragraph, "Body.".to_string())]);
}

#[test]
fn a_link_produces_its_text_as_prose_and_a_link_without_text_produces_its_target_as_code() {
    assert_eq!(
        comment_texts(&["See [[scala.Option the option]] and [[scala.List]]."]),
        ["See the option and `scala.List`."]
    );
    // A link in a code span is code.
    // A link in a link of Markdown produces its text.
    assert_eq!(comment_texts(&["Use `[[a b]]` and [x [[b c]]](u)."]), ["Use `[[a b]]` and x c."]);
    // `![[x]]` is a `!` and a link.
    // Brackets between `[[` and `]]` stay in the target.
    assert_eq!(comment_texts(&["A ![[x]] b [[select(Seq[Source])]]."]), ["A !`x` b `select(Seq[Source])`."]);
}

#[test]
fn a_space_in_a_group_of_the_target_does_not_end_the_target() {
    assert_eq!(comment_texts(&["Use [[meth(Int, Float)]] and [[`a b` c]]."]), ["Use `meth(Int, Float)` and c."]);
    // A `(` without its `)` forms no group.
    assert_eq!(comment_texts(&["Use [[pin(c:* pin]]."]), ["Use pin."]);
    assert_eq!(comment_texts(&["Use [[a\\ b c]]."]), ["Use c."]);
}

#[test]
fn a_link_is_only_in_the_inline_text_of_a_paragraph_or_a_heading() {
    // The item opens a code span that the paragraph before it does not close, and the link is in the code span.
    assert_eq!(comment_texts(&["Text `a", "+ b` [[L]] c `d."]), ["Text `a", "b` [[L]] c `d."]);
    // `<blockquote>` and `<div>` start an HTML block, in which `[[` opens no link.
    assert_eq!(comment_texts(&["```", "[[L]]", "```", "", "<blockquote>", "[[M]]", "</blockquote>"]), ["[[M]]"]);
    assert_eq!(comment_texts(&["<div>", "[[M]]", "</div>"]), ["[[M]]"]);
}

#[test]
fn a_block_of_the_wiki_syntax_is_code() {
    let outputs = read_with(&comment(&["Text.", "{{{", "val x = [[L]]", "}}}", "After."]), &ProjectTags::default());
    assert_eq!(
        scoped_texts(&outputs),
        [(Scope::Paragraph, "Text.".to_string()), (Scope::Paragraph, "After.".to_string())]
    );
    assert_eq!(outputs[0].skips.get(&LineNumber::new(4)), Some(&Skip::Code));
    // A `{{{` in a code block or an HTML block opens no block, and the code block or the HTML block retains its end.
    assert_eq!(comment_texts(&["~~~~", "{{{", "~~~~", "", "After the fence."]), ["After the fence."]);
    assert_eq!(comment_texts(&["```", "{{{", "```", "Middle.", "}}}", "After."]), ["Middle.|}}}|After."]);
    assert_eq!(comment_texts(&["<blockquote>", "{{{", "</blockquote>", "", "After."]), ["{{{", "After."]);
    // The pre-parser starts a line at each `{{{` of a line.
    assert_eq!(comment_texts(&["Text {{{ code }}} after."]), ["Text", "after."]);
}

#[test]
fn a_variable_is_code_and_a_definition_is_prose() {
    assert_eq!(
        comment_texts(&["The $coll has ${coll}s, and \\$coll is text.", "@define coll the collection"]),
        ["The `$coll` has `${coll}`s, and $coll is text.", "the collection"]
    );
    // In backticks, a `$` opens no variable.
    assert_eq!(comment_texts(&["Use `$coll`."]), ["Use `$coll`."]);
}

#[test]
fn a_variable_in_a_link_is_code() {
    assert_eq!(comment_texts(&["See [[$a the $b label]] and {@link $a}."]), ["See the `$b` label and `$a`."]);
    // The cleaner writes `{@linkplain}` as a link whose first byte with a place is the `$`.
    assert_eq!(comment_texts(&["See {@linkplain $a} here."]), ["See `$a` here."]);
    assert_eq!(comment_texts(&["See {@linkplain $a$b} here."]), ["See `$a$b` here."]);
    assert_eq!(comment_texts(&["See {@linkplain $a the $b label} here."]), ["See the `$b` label here."]);
}

#[test]
fn a_line_feed_in_a_link_is_a_break() {
    assert_eq!(
        comment_texts(&["See [[Foo the first", "text]] and {@linkplain Foo the second", "text}."]),
        ["See the first|text and the second|text."]
    );
    assert_eq!(comment_texts(&["See <code>[[Foo the", "text]]</code>."]), ["See `[[Foo the`|`text]]`."]);
}

#[test]
fn other_id_characters_continue_a_define_tag_name() {
    for suffix in ["\u{00B7}", "\u{2118}"] {
        let source = comment(&["Body.", &format!("@define{suffix} coll the collection")]);
        let comments = comments_of("a.scala", &source).unwrap_or_default();
        let cooked = macros::cook(&raw_text(&comments[0]));
        assert!(cooked.definitions.is_empty(), "@define{suffix} must not match @define");
    }
}

#[test]
fn inherit_doc_is_no_prose() {
    assert_eq!(comment_texts(&["{@inheritDoc}", "", "More."]), ["More."]);
    assert_eq!(comment_texts(&["@inheritdoc", "", "More."]), ["More."]);
}

#[test]
fn an_html_tag_is_html_of_commonmark() {
    assert_eq!(comment_texts(&["A List<Int> and a < b and <b>bold</b>."]), ["A List and a < b and bold."]);
    assert_eq!(comment_texts(&["Pass `<x>` and then `Map<K, V>` here."]), ["Pass `<x>` and then `Map<K, V>` here."]);
    assert_eq!(comment_texts(&["<h1>Title</h1>", "", "Text."]), ["Title", "Text."]);
}

#[test]
fn a_comparison_is_text_and_hides_no_tag_after_it() {
    assert_eq!(
        comment_texts(&["Returns `n` if 0 <= n < k.", "", "@param n the index", "@return the value, or -1 if n >= k"]),
        ["Returns `n` if 0 <= n < k.", "the index", "the value, or -1 if n >= k"]
    );
}

#[test]
fn an_inline_tag_of_javadoc_becomes_code_with_its_angle_brackets() {
    assert_eq!(comment_texts(&["Use {@code List<T>} and {@link Foo}."]), ["Use `List<T>` and `Foo`."]);
    assert_eq!(comment_texts(&["Use {@code <script>} here."]), ["Use `<script>` here."]);
    assert_eq!(comment_texts(&[r"Use {@code \} here."]), [r"Use `\` here."]);
    // An HTML block contains no code span.
    assert_eq!(comment_texts(&["<p>Use {@code f} and {@link Foo}."]), ["Use `f` and `Foo`."]);
}

#[test]
fn a_blank_line_in_the_text_of_a_tag_ends_a_paragraph() {
    assert_eq!(comment_texts(&["@return the result.", "", "Example:", ""]), ["the result.", "Example:"]);
}

#[test]
fn an_annotation_in_a_block_of_pre_is_no_tag() {
    assert_eq!(
        comment_texts(&["<pre>", "@tailrec", "def f = 1", "</pre>", "@return the result"]),
        ["@tailrec|def f = 1", "the result"]
    );
    assert_eq!(
        comment_texts(&["@example <pre>", "@tailrec", "</pre>", "@return the result"]),
        ["@tailrec", "the result"]
    );
    assert_eq!(comment_texts(&["<pre>f(1)</pre>", "@return the result"]), ["f(1)", "the result"]);
    assert_eq!(comment_texts(&["Write `<pre>` first.", "@return the result"]), ["Write `<pre>` first.", "the result"]);
}

#[test]
fn the_places_follow_the_source() {
    let outputs =
        read_with("class B\n  /**  Text here.\n   *   More [[L]].\n   */\nclass A\n", &ProjectTags::default());
    let runs = &outputs[0].blocks[0].runs;
    assert_eq!((runs[0].text.as_str(), runs[0].places[0]), ("Text here.", Some(Place::on(2, 7))));
}

#[test]
fn a_comment_past_the_nesting_limit_produces_a_finding() {
    let outputs = read_with(&comment(&[&format!("{}deep", "> ".repeat(101))]), &ProjectTags::default());
    assert_eq!(outputs[0].blocks.len(), 0);
    let finding = &outputs[0].findings[0];
    assert_eq!((finding.line.get(), finding.rule_id), (2, "nesting-depth"));
}

/// Writes the stages of each doc comment of the Scala files under the folder of `TERSELY_SCALADOC_CORPUS`.
/// It writes the comment from `/**` to `*/` to `N.txt` in the folder of `TERSELY_SCALADOC_OUT`.
/// `N.mine` contains the sections of `tagIndex`, the lines of the cleaner, and the main description and the tags of the
/// pre-parser.
/// The test writes them as one line of JSON.
/// A probe of Scaladoc 3.10.1 writes the same JSON for `N.txt`, and a script compares the two.
/// The two differ for a comment with an HTML tag, because the reader does not port `cleanHtml`.
/// They also differ for a blank line in the text of a tag, which the reader retains.
/// They differ for an inline tag of Javadoc too.
/// The reader writes the content of that tag in a `code` element.
/// It writes each punctuation mark in that content as a character reference.
#[test]
#[ignore = "it reads a corpus that the variable TERSELY_SCALADOC_CORPUS names"]
fn writes_the_stages_of_each_comment_of_a_corpus() -> Result<(), Box<dyn std::error::Error>> {
    use std::fmt::Write as _;
    let corpus = std::path::PathBuf::from(std::env::var_os("TERSELY_SCALADOC_CORPUS").ok_or("no corpus")?);
    let output_dir = std::path::PathBuf::from(std::env::var_os("TERSELY_SCALADOC_OUT").ok_or("no output folder")?);
    std::fs::create_dir_all(&output_dir)?;
    let mut files = Vec::new();
    let mut folders = vec![corpus];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder)? {
            let path = entry?.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "scala") {
                files.push(path);
            }
        }
    }
    files.sort();
    let mut count = 0;
    let mut index = String::new();
    for path in files {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for comment in comments_of("a.scala", &text).unwrap_or_default() {
            if comment.kind != CommentKind::Doc {
                continue;
            }
            let raw = raw_text(&comment);
            count += 1;
            std::fs::write(output_dir.join(format!("{count}.txt")), &raw.text)?;
            std::fs::write(output_dir.join(format!("{count}.mine")), stages(&raw))?;
            writeln!(index, "{count}\t{}\t{}", path.display(), comment.lines[0].number)?;
        }
    }
    std::fs::write(output_dir.join("index.tsv"), index)?;
    Ok(())
}

/// Returns the stages of the comment `raw` as one line of JSON, in the form of the probe of Scaladoc.
fn stages(raw: &Source) -> String {
    const LISTS: [&str; 14] = [
        "author",
        "see",
        "return",
        "version",
        "since",
        "todo",
        "deprecated",
        "note",
        "example",
        "constructor",
        "group",
        "hideImplicitConversion",
        "shortDescription",
        "syntax",
    ];
    const MAPS: [&str; 5] = ["throws", "param", "tparam", "groupdesc", "groupname"];
    let sections: Vec<String> = macros::tag_index(raw.text.as_bytes())
        .into_iter()
        .map(|section| raw.text[section].chars().take(40).collect())
        .collect();
    let cleaned_lines = cleaner::clean(raw);
    let clean: Vec<&str> = cleaned_lines.iter().map(|line| line.text.as_str()).collect();
    let preparsed = preparser::preparse(cleaned_lines.clone());
    let mut lists: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut maps: BTreeMap<&str, BTreeMap<String, String>> = BTreeMap::new();
    for tag in &preparsed.tags {
        if let Some(name) = LISTS.iter().find(|name| **name == tag.name) {
            lists.entry(name).or_default().push(tag.text.text.clone());
        } else if let (Some(name), Some(symbol)) = (MAPS.iter().find(|name| **name == tag.name), &tag.symbol) {
            maps.entry(name).or_default().insert(symbol.clone(), tag.text.text.clone());
        }
    }
    // Scaladoc reads the texts of its fields as Markdown.
    // These texts are each text of a list and the last text of each symbol.
    // Scaladoc trims each text but that of `@deprecated`.
    let mut texts = vec![preparsed.body.clone()];
    let mut last: BTreeMap<(&str, &str), &Source> = BTreeMap::new();
    for tag in &preparsed.tags {
        if LISTS.contains(&tag.name.as_str()) {
            texts.push(if tag.name == "deprecated" { tag.text.clone() } else { trim_source(&tag.text) });
        } else if let (true, Some(symbol)) = (MAPS.contains(&tag.name.as_str()), &tag.symbol) {
            last.insert((tag.name.as_str(), symbol.as_str()), &tag.text);
        }
    }
    texts.extend(last.values().map(|text| trim_source(text)));
    let mut links = Vec::new();
    let mut blocks = Vec::new();
    for text in &texts {
        let extracted = wiki_parts(text);
        links.extend(extracted.links);
        blocks.extend(extracted.code_blocks);
    }
    links.sort();
    blocks.sort();
    serde_json::json!({
        "index": sections,
        "clean": clean,
        "body": preparsed.body.text,
        "lists": lists,
        "maps": maps,
        "links": links,
        "blocks": blocks,
    })
    .to_string()
}

struct WikiParts {
    links: Vec<(String, String)>,
    code_blocks: Vec<String>,
}

/// Returns each link of `text`, with its bytes and its target, and the content of each block `{{{ }}}`.
/// A link of a text that `comrak` reads as code is in the list too, as flexmark lists it.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the enum belongs to the pinned comrak, so a new variant arrives only with a deliberate update"
)]
fn wiki_parts(text: &Source) -> WikiParts {
    let text_of = |runs: &[Run]| runs.iter().map(|run| run.text.as_str()).collect::<String>();
    let mut fills = BTreeMap::new();
    let rewritten_source = wiki::rewrite(text, &mut fills);
    let links = fills
        .values()
        .filter_map(|fill| match fill {
            Fill::Link { whole, target, .. } => Some((text_of(whole), text_of(target))),
            Fill::Variable(_) => None,
        })
        .collect();
    let longest = text.text.split(|ch| ch != '~').map(str::len).max().unwrap_or(0);
    let arena = comrak::Arena::new();
    let root = comrak::parse_document(&arena, &rewritten_source.text, &gfm::options_of(&MARKDOWN));
    let code_blocks = root
        .descendants()
        .filter_map(|node| match &node.data.borrow().value {
            comrak::nodes::NodeValue::CodeBlock(code)
                if code.fenced && code.fence_char == b'~' && code.fence_length == longest.max(2) + 1 =>
            {
                Some(code.literal.clone())
            }
            _ => None,
        })
        .collect();
    WikiParts { links, code_blocks }
}
