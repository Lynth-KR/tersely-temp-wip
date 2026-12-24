// SPDX-License-Identifier: MIT

use super::*;
use crate::parse::comments_of;
use crate::parse::extract::CommentKind;
use crate::parse::ir::blocks::{Kind, Skip};
use crate::parse::ir::map::Scope;
use crate::parse::{Settings, parse_named};

/// Returns the line, the rule and the message of each finding of the parse layer for the Rust source `text`.
/// The rule is `other` for each rule except `split-doc-comment`.
fn findings(text: &str) -> Vec<(usize, &'static str, String)> {
    let parsed = parse_named("a.rs", text, &Settings::defaults()).unwrap_or_default();
    parsed
        .findings
        .iter()
        .map(|finding| {
            (
                finding.line.get(),
                if finding.rule_id == "split-doc-comment" { "split-doc-comment" } else { "other" },
                finding.message.to_string(),
            )
        })
        .collect()
}

/// Returns the scope and the text of each block of the doc comments of the Rust source `source`.
/// Masked text is in backticks.
/// Dropped text is absent.
/// A break is `|`.
fn read_all(source: &str) -> Vec<(Scope, String)> {
    let mut blocks = Vec::new();
    let comments = comments_of("a.rs", source).unwrap_or_default();
    for comment in comments.iter().filter(|comment| comment.kind == CommentKind::Doc) {
        for block in read(comment).blocks {
            let mut text = String::new();
            let mut previous_kind = None;
            for run in &block.runs {
                // One pair of backticks contains the runs of one name in code, such as `Vec` and `<T>`.
                let joins = previous_kind == Some(Kind::Masked) && run.kind == Kind::Masked;
                previous_kind = Some(run.kind);
                match run.kind {
                    Kind::Prose => text.push_str(&run.text),
                    Kind::Masked => {
                        if joins {
                            text.pop();
                        } else {
                            text.push('`');
                        }
                        text.push_str(&run.text);
                        text.push('`');
                    }
                    Kind::Dropped => {}
                    Kind::Break(_) => text.push('|'),
                }
            }
            blocks.push((block.scope, text.trim_matches([' ', '|']).to_string()));
        }
    }
    blocks
}

fn texts(source: &str) -> Vec<String> {
    read_all(source).into_iter().map(|(_, text)| text).collect()
}

#[test]
fn inline_html_at_the_start_of_a_tight_list_item_and_a_break_read_as_in_the_gfm_layer() {
    // The tag that opens a tight list item opens its paragraph first, so the element stays open in it.
    let text = "/// - <code>x</code> one.\n/// - *<script>y</script>* two.\nfn f() {}\n";
    assert_eq!(read_all(text), [(Scope::ListItem, "`x` one.".to_string()), (Scope::ListItem, "two.".to_string())]);
    // A `<br>` after a hard break ends the same line, so the two produce one break.
    let text = "/// One\\\n/// <br> two.\nfn f() {}\n";
    assert_eq!(read_all(text), [(Scope::Paragraph, "One| two.".to_string())]);
}

#[test]
fn the_text_of_script_and_style_in_a_paragraph_produces_no_prose() {
    // The shared rules of HTML hide the text of `script` and `style`, in a paragraph as in an HTML block.
    let text = "/// Run <script>alert(1)</script> now and <code>x</code> <style>p{}</style>.\nfn f() {}\n";
    assert_eq!(read_all(text), [(Scope::Paragraph, "Run  now and `x` .".to_string())]);
}

#[test]
fn the_text_of_an_inline_code_element_is_code_up_to_its_end_tag_or_the_end_of_its_block() {
    let text = "/// A <code>x</code>, <kbd>K</kbd> and <samp>s</samp>.\nfn f() {}\n";
    assert_eq!(texts(text), ["A `x`, `K` and `s`."]);
    assert_eq!(texts("/// A <code>u\n/// v</code> w <tt>t\n///\n/// next\nfn f() {}\n"), ["A `u`|`v` w t", "next"]);
}

#[test]
fn the_four_markers_open_a_doc_comment_and_the_others_a_plain_one() {
    for text in ["/// A.\nfn f() {}\n", "//! A.\n", "/** A. */\nfn f() {}\n", "/*! A. */\n"] {
        assert_eq!(texts(text), ["A."], "{text:?}");
    }
    for (text, opener) in [("//// A.\n", "////"), ("/*** A. */\n", "/***"), ("/**/\n", "/**/")] {
        let comments = comments_of("a.rs", text).unwrap_or_default();
        assert_eq!(comments[0].kind, CommentKind::Plain, "{opener}");
    }
}

#[test]
fn a_line_comment_extracts_its_text_after_the_marker_without_shared_indent() {
    assert_eq!(texts("///    Item:\n///\n///    - one\nfn f() {}\n"), ["Item:", "one"]);
    // One line without the space decides the indent of the others, so a code line stays code.
    assert_eq!(texts("///a\n///\n///     code\nfn f() {}\n"), ["a"]);
    assert_eq!(texts("/// a\n///\n///     code\nfn f() {}\n"), ["a"]);
    assert_eq!(texts("/// a\n///\n///    four\nfn f() {}\n"), ["a", "four"]);
    assert_eq!(texts("///a\n///\n///    four\nfn f() {}\n"), ["a"]);
    // A line of blanks decides no indent.
    assert_eq!(texts("///   a\n///\n///    \n///   b\nfn f() {}\n"), ["a", "b"]);
}

#[test]
fn a_block_comment_loses_its_stars_its_edge_lines_and_its_shared_indent() {
    assert_eq!(texts("/**\n * a\n *\n *     code\n */\nfn f() {}\n"), ["a"]);
    assert_eq!(texts("/**\n * a\n **/\n"), ["a"]);
    assert_eq!(texts("/** a\n\nb\n*/\n"), ["a", "b"]);
    // A line without a star stops the removal of the stars.
    assert_eq!(texts("/**\n * a\n b\n */\n"), ["a|b"]);
    assert_eq!(texts("/**\n * a /* b */ c\n */\n"), ["a /* b */ c"]);
    // The text of a block comment on one line stays whole.
    assert_eq!(texts("/** a */\nfn f() {}\n"), ["a"]);
}

#[test]
fn the_places_of_the_bytes_are_those_of_the_source() {
    let text = "    /// \u{e9}a *b*\n    ///  c\n";
    let comment = comments_of("a.rs", text).unwrap_or_default().remove(0);
    let output = read(&comment);
    let run = &output.blocks[0].runs[0];
    let offsets: Vec<usize> = run.places.iter().flatten().map(|place| place.offset.get()).collect();
    assert_eq!(&offsets[..3], [8, 8, 10]);
    let second = output.blocks[0].runs.iter().flat_map(|run| run.places.iter().flatten()).find(|p| p.line.get() == 2);
    assert_eq!(second.map(|place| place.offset.get()), Some(9));
}

#[test]
fn the_extensions_of_rustdoc_apply_and_a_heading_has_no_attribute() {
    assert_eq!(texts("/// Some ~~gone~~ text.\nfn f() {}\n"), ["Some gone text."]);
    assert_eq!(
        read_all("/// - [x] done\n/// - [ ] open\nfn f() {}\n"),
        [(Scope::ListItem, "done".into()), (Scope::ListItem, "open".into())]
    );
    assert_eq!(texts("/// Text.[^n]\n///\n/// [^n]: The note.\nfn f() {}\n"), ["Text.", "The note."]);
    assert_eq!(read_all("/// # Title {#id}\nfn f() {}\n"), [(Scope::Heading(1), "Title {#id}".into())]);
}

#[test]
fn each_place_of_prose_has_its_scope() {
    let text =
        "/// Para.\n///\n/// # Head\n///\n/// - item\n///\n/// > quote\n///\n/// ![alt text](i.png)\nfn f() {}\n";
    assert_eq!(
        read_all(text),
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
fn the_reader_reads_the_doc_comments_before_the_first_value_of_a_doc_attribute_and_none_after_it() {
    for (text, expected) in [
        ("/// A.\n#[doc = concat!(\"x\")]\n/// B.\nfn f() {}\n", &["A."][..]),
        ("#[doc = \"x\"]\n/// A.\nfn f() {}\n", &[]),
        ("#[doc = \"x\"]\n/// A.\n#[doc = \"y\"]\nfn f() {}\n", &[]),
        ("/// A.\n#[doc = include_str!(\"x.md\")]\nfn f() {}\n", &["A."]),
        ("/// A.\n#[cfg_attr(feature = \"x\", doc = \"y\")]\n/// B.\nfn f() {}\n", &["A."]),
        ("/// A.\n#[cfg_attr(not(a), inline, doc = \"y\")]\n/// B.\nfn f() {}\n", &["A."]),
        ("//! A.\n#![doc = \"x\"]\n//! B.\n", &["A."]),
        // The comments of the next item are another list.
        // An attribute without a value adds no text.
        ("/// A.\n#[doc = \"x\"]\nfn f() {}\n/// b\nfn g() {}\n", &["A.", "b"]),
        ("/// a\n#[derive(Debug)]\n// plain\n#[doc(hidden)]\n/// b\n#[cfg_attr(x, inline)]\nstruct S;\n", &["a", "b"]),
        // The value of an inner attribute is not a part of the text of the outer doc comments.
        ("//! A.\n#![doc = \"x\"]\n/// b\nfn f() {}\n", &["A.", "b"]),
        // The list of the doc comments in the body is another one than the list before the item.
        ("/// a\nmod m {\n    #![doc = \"x\"]\n    //! b\n}\n", &["a"]),
    ] {
        assert_eq!(texts(text), expected, "{text}");
    }
    // The reader reads both sides of the first split, and only one side of the second.
    let split_line_numbers: Vec<usize> =
        findings("/// A.\n\n/// B.\n#[doc = \"x\"]\n\n/// C.\nfn f() {}\n").iter().map(|finding| finding.0).collect();
    assert_eq!(split_line_numbers, [2]);
}

#[test]
fn a_value_can_continue_only_a_paragraph_that_no_blank_line_closes() {
    // Each text precedes a value.
    // A block without a stop at the end is readable only when nothing continues it.
    for (text, expected) in [
        ("/// first\n///\n/// last\n", &["first"][..]),
        ("/// first\n///\n/// last\n///\n", &["first", "last"]),
        ("/// First. Then\n/// more\n", &[]),
        ("/// First. Then\n/// more.\n", &["First. Then|more."]),
        // A sentence can continue after a colon.
        // The stop inside code ends no sentence.
        ("/// The flags:\n", &[]),
        ("/// Calls `a.`\n", &[]),
        ("/// **Done.**\n", &["Done."]),
        ("/// # Title\n", &["Title"]),
        ("/// lead\n/// - a\n/// - b\n", &["lead", "a"]),
        ("/// - a\n///\n///   b\n", &["a"]),
        ("/// > quote\n/// >\n", &["quote"]),
        ("/// > quote\n", &[]),
        ("/// text\n/// ```\n/// code\n/// ```\n", &["text"]),
        // The delimiter row of a table can be the first line of the value.
        ("/// text\n///\n/// | a | b |\n", &["text"]),
        // The alt text of an image belongs to the paragraph that contains the image.
        ("/// See ![the alt](i.png)\n", &[]),
        ("/// <p>one</p>\n/// <p>two\n", &["one"]),
        ("/// <p>one</p>\n/// <p>two\n///\n", &["one", "two"]),
        // A blank line ends no block of `<pre>`, so the value continues it until a `</pre>` appears.
        ("/// <PRE>\n/// one\n///\n", &[]),
        ("/// <pre>\n/// one</pre>\n///\n", &["one"]),
        ("/// <pre>\n/// one</pre>\n", &["one"]),
        ("/// <prefix>\n/// one\n///\n", &["one"]),
        // The end of the block quote ends the `<pre>` inside it.
        ("/// > <pre>\n/// > one\n///\n/// # Title\n", &["one", "Title"]),
        // rustc retains the space before the `*/` as a blank line, and it removes a last line that is empty.
        ("/** a\n */\n", &["a"]),
        ("/** a\n*/\n", &[]),
        ("/** A.\n*/\n", &["A."]),
    ] {
        let source = format!("{text}#[doc = \"x\"]\nfn f() {{}}\n");
        let block_texts: Vec<String> =
            texts(&source).into_iter().filter(|text| !text.replace('|', "").is_empty()).collect();
        assert_eq!(block_texts, expected, "{text}");
    }
}

#[test]
fn a_plain_comment_a_blank_line_or_an_attribute_splits_the_doc_comments_into_blocks_that_are_read_alone() {
    // rustdoc joins the lines around the plain comment into one paragraph, and the reader produces two paragraphs.
    assert_eq!(
        texts("/// First line of a paragraph\n// plain\n/// continues here.\nfn a() {}\n"),
        ["First line of a paragraph", "continues here."]
    );
    // The first part of the table has no row, and the second has no header, so the row of the second part is prose.
    let table =
        "///\n/// | a | b |\n/// |---|---|\n// Sorted alphabetically\n/// | c | d |\n///\n/// After.\nfn f() {}\n";
    assert_eq!(texts(table), ["c | d", "After."]);
    assert_eq!(texts("/// a\n#[derive(Debug)]\n\n/// b\nstruct S;\n"), ["a", "b"]);
    assert_eq!(texts("/// a\n\n/// b\nstruct S;\n"), ["a", "b"]);
    // A doc comment of another item is another text.
    assert_eq!(texts("/// a\nfn f() {}\n/// b\nfn g() {}\n"), ["a", "b"]);
    assert_eq!(texts("/// a\nfn f() {} /// b\n/// c\nfn g() {}\n"), ["a", "b|c"]);
    // The comments in a body are another list than the comments before the item.
    assert_eq!(texts("/// a\nmod m {\n    //! b\n    /// c\n    fn f() {}\n}\n"), ["a", "b", "c"]);
    assert_eq!(texts("fn f() {\n    //! inner\n}\n/// next\nfn g() {}\n"), ["inner", "next"]);
    // A macro body is a token tree: `#` and its brackets are an attribute there.
    assert_eq!(
        texts(
            "macro_rules! m {\n    () => {\n        /// a\n        #[inline]\n        /// b\n        fn g() {}\n    };\n}\n"
        ),
        ["a", "b"]
    );
}

#[test]
fn each_split_is_one_finding_at_the_first_line_of_what_splits() {
    let finding_pairs = |text: &str| findings(text).into_iter().map(|(line, rule, _)| (line, rule)).collect::<Vec<_>>();
    assert_eq!(finding_pairs("/// a\n// plain\n/// b\nfn f() {}\n"), [(2, "split-doc-comment")]);
    assert_eq!(finding_pairs("/// a\n\n/// b\nfn f() {}\n"), [(2, "split-doc-comment")]);
    assert_eq!(finding_pairs("/// a\n#[inline]\n/// b\nfn f() {}\n"), [(2, "split-doc-comment")]);
    assert_eq!(
        finding_pairs("/// a\n// plain\n/// b\n\n/// c\nfn f() {}\n"),
        [(2, "split-doc-comment"), (4, "split-doc-comment")]
    );
    assert_eq!(finding_pairs("//! a\n\n//! b\n"), [(2, "split-doc-comment")]);
    // Doc comments that touch, doc comments of two lists, and a plain comment above or below split nothing.
    for text in [
        "/// a\n/** b */\nfn f() {}\n",
        "// plain\n/// a\n/// b\n// plain\nfn f() {}\n",
        "/// a\nmod m {\n\n    //! b\n}\n",
        "/// a\nfn f() {}\n\n/// b\nfn g() {}\n",
    ] {
        assert_eq!(finding_pairs(text), [], "{text}");
    }
    let message = &findings("/// a\n// plain\n/// b\nfn f() {}\n")[0].2;
    assert!(message.starts_with("a plain comment splits the doc comment"), "{message}");
}

#[test]
fn the_column_of_a_split_counts_characters() {
    let column = |text: &str| {
        let parsed = parse_named("a.rs", text, &Settings::defaults()).unwrap_or_default();
        parsed.findings.iter().map(|finding| finding.column.get()).collect::<Vec<_>>()
    };
    assert_eq!(column("    /// a\n    // plain\n    /// b\nfn f() {}\n"), [5]);
    assert_eq!(column("/// a\n  #[x]\n/// b\nfn f() {}\n"), [3]);
    assert_eq!(column("/// a\n\n/// b\nfn f() {}\n"), [1]);
    // The two bytes of the character count once.
    assert_eq!(column("/// a\n/** \u{e9} */ // plain\n/// b\nfn f() {}\n"), [10]);
}

#[test]
fn the_edge_lines_of_a_block_comment_produce_no_empty_line_in_its_text() {
    // `get_vertical_trim` removes the empty first line of the block.
    // It also removes the last line that contains only the comment closer.
    assert_eq!(texts("/**\n * one\n */\nfn a() {}\n"), ["one"]);
    // A doc comment that touches another of a different comment opener is a block of its own.
    // Nothing splits the two comments.
    assert_eq!(texts("/// Short\n/**\n        deep five\n*/\nfn a() {}\n"), ["Short", "deep five"]);
    assert_eq!(texts("/**\n * one\n */\n/// two\nfn a() {}\n"), ["one", "two"]);
    assert_eq!(findings("/// Short\n/**\n        deep five\n*/\nfn a() {}\n"), []);
    // A blank line of the comment itself stays a blank line.
    assert_eq!(texts("/// Short\n///\n/// more\nfn a() {}\n"), ["Short", "more"]);
}

#[test]
fn the_removed_indent_is_the_least_of_the_lines_of_one_comment() {
    // Each comment has its own indent: the block loses its 5 spaces, and its text is a paragraph.
    assert_eq!(
        texts("/// Intro.\n/**\n\n     five spaces in block\n*/\nfn a() {}\n"),
        ["Intro.", "five spaces in block"]
    );
    assert_eq!(texts("/**\n     five alone in block\n*/\nfn a() {}\n"), ["five alone in block"]);
    // The lines of one comment share the least indent, so the more indented line stays code.
    assert_eq!(texts("/// a\n///\n///     code\nfn a() {}\n"), ["a"]);
}

#[test]
fn a_code_span_is_code() {
    assert_eq!(texts("/// Call `f(x)` now.\nfn f() {}\n"), ["Call `f(x)` now."]);
}

#[test]
fn a_fence_with_any_language_and_an_indented_block_are_code_and_no_prose() {
    let text = "/// Before.\n///\n/// ```text,no_run\n/// not prose\n/// ```\n///\n/// ```\n/// # hidden\n/// ```\n///\n///     indented\n///\n/// After.\nfn f() {}\n";
    assert_eq!(texts(text), ["Before.", "After."]);
    let comment = comments_of("a.rs", text).unwrap_or_default().remove(0);
    let skips = read(&comment).skips;
    assert_eq!(skips.keys().map(|line| line.get()).collect::<Vec<_>>(), [3, 4, 5, 7, 8, 9, 11]);
    assert!(skips.values().all(|skip| *skip == Skip::Code));
}

#[test]
fn a_table_a_reference_definition_and_an_html_comment_are_no_prose() {
    let text = "/// Text.\n///\n/// | a | b |\n/// |---|---|\n/// | c | d |\n///\n/// [Client]: crate::Client\n///\n/// <!-- note -->\n///\n/// <pre>\n/// raw\n/// </pre>\nfn f() {}\n";
    assert_eq!(texts(text), ["Text.", "raw"]);
}

#[test]
fn a_tag_a_destination_a_footnote_reference_and_a_character_reference_are_not_words() {
    assert_eq!(
        texts("/// A <b>bold</b> [word](http://a.b) and an &amp; entity.\nfn f() {}\n"),
        ["A bold word and an & entity."]
    );
    assert_eq!(texts("/// Text.[^1]\n///\n/// [^1]: Note.\nfn f() {}\n"), ["Text.", "Note."]);
}

#[test]
fn a_path_in_brackets_is_a_link_whose_name_is_code() {
    let text = concat!(
        "/// Uses [Vec], [`std::vec::Vec`], [Self::new], [fn@parse()], [vec!], [sic] and [the type][Vec],\n",
        "/// [std::fmt#formatting-parameters], but not [the docs].\nfn f() {}\n"
    );
    assert_eq!(
        texts(text),
        [
            "Uses `Vec`, `std::vec::Vec`, `Self::new`, `fn@parse()`, `vec!`, `sic` and the type,|`std::fmt#formatting-parameters`, but not [the docs]."
        ]
    );
}

#[test]
fn the_text_of_a_link_with_a_label_or_a_destination_is_prose() {
    assert_eq!(texts("/// See [the type][Vec] and [that](Vec).\nfn f() {}\n"), ["See the type and that."]);
}

#[test]
fn the_reader_parses_with_pulldown_cmark_0_11_3() {
    // 0.11.3 reads the inline HTML across the lines of a list item as one tag, and 0.13.6 reads `<c` as text.
    assert_eq!(texts("/// * <c\n///   >\nfn f() {}\n"), [""]);
    // 0.11.3 opens a nested list at `* some text` after a task mark, and 0.13.6 reads `* some text` as text.
    assert_eq!(texts("/// - [x] * some text\nfn f() {}\n"), ["some text"]);
}

#[test]
fn the_label_of_a_reference_with_a_path_is_markup() {
    // Rustdoc shows the text of the link and not the label, which only names the item.
    let comment =
        comments_of("a.rs", "/// See [the type][Vec] and [that][`Vec<T>`].\nfn f() {}\n").unwrap_or_default().remove(0);
    let kinds: Vec<(Kind, String)> =
        read(&comment).blocks[0].runs.iter().map(|run| (run.kind, run.text.clone())).collect();
    let markup = |text: &str| (Kind::Dropped, text.to_string());
    let prose = |text: &str| (Kind::Prose, text.to_string());
    assert_eq!(
        kinds,
        [
            prose("See "),
            markup("["),
            prose("the type"),
            markup("][Vec]"),
            prose(" and "),
            markup("["),
            prose("that"),
            markup("][`Vec<T>`]"),
            prose("."),
        ]
    );
}

#[test]
fn a_path_with_generic_arguments_is_a_link_with_or_without_backticks() {
    let text = "/// [Vec<T>], [`Vec<T>`], [text][Vec<T>] and [Receiver<T>].\nfn f() {}\n";
    assert_eq!(texts(text), ["`Vec<T>`, `Vec<T>`, text and `Receiver<T>`."]);
}

#[test]
fn a_text_that_rustdoc_ignores_or_rejects_is_prose_with_its_brackets() {
    // `foo@bar` has an unknown prefix.
    // The rustdoc book lists no prefix `static`.
    // `a#b#c` has two anchors.
    // `a/b` contains a slash.
    // A URL has no path.
    for text in
        ["[foo@bar]", "[static@X]", "[a#b#c]", "[a/b]", "[`a/b`]", "[text][a/b]", "[https://example.org]", "[a.b]"]
    {
        assert_eq!(texts(&format!("/// {text}\nfn f() {{}}\n")), [text], "{text}");
    }
    // The characters that the source of rustdoc accepts are letters of any script, digits, and some marks.
    assert_eq!(texts("/// [caf\u{e9}] [a,b] [1] [x::]\nfn f() {}\n"), ["`caf\u{e9}` `a,b` `1` `x::`"]);
}

#[test]
fn a_character_reference_in_an_html_block_stays_as_written_and_one_in_markdown_text_is_decoded() {
    assert_eq!(texts("/// <div>M &amp; N &copy O &lt;b&gt; P</div>\nfn f() {}\n"), ["M &amp; N &copy O &lt;b&gt; P"]);
    assert_eq!(texts("/// M &amp; N &copy; O &copy P\nfn f() {}\n"), ["M & N \u{a9} O &copy P"]);
}

#[test]
fn the_alt_text_of_an_img_tag_is_prose() {
    let (scope, text) = read_all("/// <img src=\"a.png\" alt=\"a red dot\">\nfn f() {}\n").remove(0);
    assert_eq!((scope, text.as_str()), (Scope::AltText, "a red dot"));
}

#[test]
fn a_tag_in_the_alt_text_of_an_image_changes_no_text_outside_the_image() {
    let read_line = |line: &str| texts(&format!("/// {line}\nfn f() {{}}\n"));
    assert_eq!(read_line("![a <code> b](i.png) The text."), ["The text.", "a ` b`"]);
    assert_eq!(read_line("![a ![b <code> c](j.png) d](i.png) The text."), ["The text.", "a b ` c`` d`"]);
    // An end tag in the alt text closes no element outside the image, so the text after the image is still code.
    assert_eq!(
        read_line("One <code>two ![a </code> b](i.png) three</code> four."),
        ["One `two `` three` four.", "`a `` b`"]
    );
}

#[test]
fn a_bare_url_is_prose_and_the_unit_step_masks_it() {
    let comment = comments_of("a.rs", "/// See https://example.org/a;b and www.example.org.\nfn f() {}\n")
        .unwrap_or_default()
        .remove(0);
    let output = read(&comment);
    // `pulldown-cmark` links no bare URL, so the reader sets no `links_bare_urls`.
    assert!(!output.links_bare_urls);
    assert_eq!(texts("/// See https://example.org/a;b.\nfn f() {}\n"), ["See https://example.org/a;b."]);
}

#[derive(Debug, PartialEq, Eq)]
struct NestingReport {
    block_count: usize,
    finding_locations: Vec<(usize, usize)>,
}

/// Returns the block count of the first doc comment of the Rust source `text`, and the line and column of each finding.
fn nesting_report(text: &str) -> NestingReport {
    let comment = comments_of("a.rs", text).unwrap_or_default().remove(0);
    let output = read(&comment);
    NestingReport {
        block_count: output.blocks.len(),
        finding_locations: output.findings.iter().map(|finding| (finding.line.get(), finding.column.get())).collect(),
    }
}

/// This array contains the openers and the closers of the kinds of levels that the reader counts.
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
    format!("/// {}x{}\nfn f() {{}}\n", open.repeat(levels), close.repeat(levels))
}

#[test]
fn each_kind_of_level_nests_100_levels_and_the_level_past_the_limit_is_a_finding_at_its_opener() {
    for (open, close) in LEVELS {
        assert_eq!(
            nesting_report(&nested(open, close, 100)),
            NestingReport { block_count: 1, finding_locations: vec![] },
            "{open}"
        );
        // The level 101 opens after `/// ` and the openers of 100 levels.
        let column = 4 + open.chars().count() * 100 + 1;
        assert_eq!(
            nesting_report(&nested(open, close, 101)),
            NestingReport { block_count: 0, finding_locations: vec![(1, column)] },
            "{open}"
        );
    }
}

#[test]
fn a_comment_of_10000_levels_of_each_kind_returns_with_the_finding() {
    for (open, close) in LEVELS {
        let column = 4 + open.chars().count() * 100 + 1;
        assert_eq!(
            nesting_report(&nested(open, close, 10_000)),
            NestingReport { block_count: 0, finding_locations: vec![(1, column)] },
            "{open}"
        );
    }
}

#[test]
fn the_levels_of_quotes_lists_and_html_add_up() {
    let mixed = |quotes: usize, elements: usize| {
        format!("/// {}{}x\nfn f() {{}}\n", "> ".repeat(quotes), "<ul>".repeat(elements))
    };
    assert_eq!(nesting_report(&mixed(50, 50)), NestingReport { block_count: 1, finding_locations: vec![] });
    // The level 101 is the 51st `<ul>`, after `/// `, 50 block quotes and 50 elements.
    assert_eq!(
        nesting_report(&mixed(50, 51)),
        NestingReport { block_count: 0, finding_locations: vec![(1, 4 + 50 * 2 + 50 * 4 + 1)] }
    );
    let lists = format!("/// {}- x\nfn f() {{}}\n", "> ".repeat(100));
    assert_eq!(nesting_report(&lists), NestingReport { block_count: 0, finding_locations: vec![(1, 4 + 100 * 2 + 1)] });
}

#[test]
fn a_level_that_closes_counts_no_more_and_an_unclosed_paragraph_is_no_level() {
    let closed = format!(
        "/// {}x{}\n/// {}y{}\nfn f() {{}}\n",
        "<ul>".repeat(100),
        "</ul>".repeat(100),
        "<ol>".repeat(100),
        "</ol>".repeat(100)
    );
    assert_eq!(nesting_report(&closed).finding_locations, vec![]);
    let quotes = format!("/// {}x\n///\n/// {}y\nfn f() {{}}\n", "> ".repeat(100), "> ".repeat(100));
    assert_eq!(nesting_report(&quotes), NestingReport { block_count: 2, finding_locations: vec![] });
    let paragraphs = format!("/// {}x\nfn f() {{}}\n", "<p>".repeat(10_000));
    assert_eq!(nesting_report(&paragraphs).finding_locations, vec![]);
    // A stray end tag closes nothing that is open.
    // A self-closing `<ul/>` opens no level.
    assert_eq!(nesting_report(&format!("/// </ul>{}x\nfn f() {{}}\n", "<ul/>".repeat(200))).finding_locations, vec![]);
}

#[test]
fn a_tag_in_a_processing_instruction_or_in_cdata_opens_no_level() {
    let tags = "<ul>".repeat(101);
    for text in [format!("<?x > {tags}?> Text."), format!("A text <![CDATA[ > {tags} ]]> ends.")] {
        let source = format!("/// {text}\nfn f() {{}}\n");
        assert_eq!(nesting_report(&source), NestingReport { block_count: 1, finding_locations: vec![] }, "{text}");
    }
}

#[test]
fn a_level_of_a_code_block_or_a_code_span_is_no_level() {
    let code = format!("/// ```\n/// {}\n/// ```\n///\n/// `{}`\nfn f() {{}}\n", "> ".repeat(200), "<ul>".repeat(200));
    assert_eq!(nesting_report(&code).finding_locations, vec![]);
}

#[test]
fn the_count_nests_a_list_after_a_task_mark_as_the_reader_does() {
    // `pulldown-cmark` 0.11.3 opens a second list at the `*`, and 0.13.6 reads it as text.
    let nested_lists = |quotes: usize| format!("/// {}- [x] * x\nfn f() {{}}\n", "> ".repeat(quotes));
    assert_eq!(nesting_report(&nested_lists(98)), NestingReport { block_count: 1, finding_locations: vec![] });
    assert_eq!(
        nesting_report(&nested_lists(99)),
        NestingReport { block_count: 0, finding_locations: vec![(1, 4 + 99 * 2 + 6 + 1)] }
    );
}

#[test]
fn a_tag_in_an_html_comment_of_several_lines_is_no_level() {
    // The list item consumes a part of the tab, so the parser splits the lines of the HTML block with a text event.
    let comment = format!("/// - <!-- a\n/// \t{}\n///   -->\nfn f() {{}}\n", "<ul>".repeat(101));
    assert_eq!(nesting_report(&comment).finding_locations, vec![]);
}

#[test]
fn the_finding_has_the_line_of_the_opener_and_a_column_in_characters() {
    let quotes = format!("/// a\n///\n///   {}x\nfn f() {{}}\n", "> ".repeat(101));
    assert_eq!(nesting_report(&quotes).finding_locations, vec![(3, 4 + 2 + 100 * 2 + 1)]);
    // The word before the first tag is one character of two bytes, and the column counts characters.
    let inline = format!("    /// \u{e9} {}x\nfn f() {{}}\n", "<ul>".repeat(101));
    assert_eq!(nesting_report(&inline).finding_locations, vec![(1, 4 + 4 + 2 + 100 * 4 + 1)]);
}
