// SPDX-License-Identifier: MIT
//! The first tests port the tests of `lib/docs/wasm/markdown.zig` in Zig 0.17.1.
//! Each feeds its input to the parser line by line, as `testRender` does, and checks the blocks in place of the HTML.
//! A block appears as its scope and its text: code is in backticks, markup is absent, and a break is a line feed.
//! The tests of invalid UTF-8 have no port, because the reader accepts the text of a comment as a `str`.
//! The other tests read Zig source.

use std::fmt::Write as _;

use super::*;
use crate::parse::extract::CommentKind;
use crate::parse::ir::blocks::Kind;
use crate::parse::{Settings, debug_blocks_named};

fn format_block(block: &Block) -> String {
    let mut text = format!("{:?}: ", block.scope);
    for run in &block.runs {
        match run.kind {
            Kind::Prose => text.push_str(&run.text),
            Kind::Masked => {
                text.push('`');
                text.push_str(&run.text);
                text.push('`');
            }
            Kind::Dropped => {}
            Kind::Break(_) => text.push('\n'),
        }
    }
    text
}

/// Returns the blocks that the reader produces for the Markdown `input`, which the parser reads line by line.
fn render_blocks(input: &str) -> ReaderOutput {
    let lines: Vec<(&str, Vec<Option<Place>>)> = input
        .split('\n')
        .enumerate()
        .map(|(index, text)| (text, (0..text.len()).map(|at| Some(Place::on(index + 1, at))).collect()))
        .collect();
    let mut parser = Parser::default();
    for (index, (text, places)) in lines.iter().enumerate() {
        parser.feed_line(&Line { text, places, number: LineNumber::of_index(index) });
    }
    build_output(parser)
}

fn render(input: &str) -> Vec<String> {
    render_blocks(input).blocks.iter().map(format_block).collect()
}

fn repeat(scope: &str, texts: &[&str], times: usize) -> Vec<String> {
    (0..times).flat_map(|_| texts.iter().map(move |text| format!("{scope}: {text}"))).collect()
}

#[test]
fn empty_document() {
    for input in ["", "   ", "\n \n\t\n   \n"] {
        assert_eq!(render(input), Vec::<String>::new(), "{input:?}");
    }
}

#[test]
#[expect(clippy::let_underscore_must_use, reason = "a write to a String cannot fail")]
fn unordered_lists() {
    let mut input = String::new();
    for marker in ["-", "*", "+"] {
        for item in ["Spam", "Spam", "Spam", "Eggs", "Bacon", "Spam"] {
            let _ = writeln!(input, "{marker} {item}");
        }
        input.push('\n');
    }
    let output = render_blocks(&input);
    assert_eq!(
        output.blocks.iter().map(format_block).collect::<Vec<_>>(),
        repeat("ListItem", &["Spam", "Spam", "Spam", "Eggs", "Bacon", "Spam"], 3)
    );
    assert_eq!(output.lists.len(), 3);
}

#[test]
#[expect(clippy::let_underscore_must_use, reason = "a write to a String cannot fail")]
fn ordered_lists() {
    let items = ["Breakfast", "Second breakfast", "Lunch", "Afternoon snack", "Dinner", "Dessert", "Midnight snack"];
    let numbers = ["1", "2", "3", "2", "1", "6", "7"];
    let mut input = String::new();
    for (first, delimiter) in [("1", "."), ("1", ")"), ("1001", "."), ("1001", ")")] {
        for (index, item) in items.iter().enumerate() {
            let number = if index == 0 { first } else { numbers[index] };
            let _ = writeln!(input, "{number}{delimiter} {item}");
        }
        input.push('\n');
    }
    let output = render_blocks(&input);
    assert_eq!(output.blocks.iter().map(format_block).collect::<Vec<_>>(), repeat("ListItem", &items, 4));
    assert_eq!(output.lists.len(), 4);
}

#[test]
fn nested_lists() {
    let input = "- - Item 1.\n  - Item 2.\nItem 2 continued.\n  * New list.\n";
    let output = render_blocks(input);
    assert_eq!(
        output.blocks.iter().map(format_block).collect::<Vec<_>>(),
        ["ListItem: Item 1.", "ListItem: Item 2.\nItem 2 continued.", "ListItem: New list."]
    );
    // The outer list contains one item, which starts with a list and so with no paragraph.
    assert_eq!(output.lists.len(), 3);
}

#[test]
fn lists_with_block_content() {
    let input = "1. Item 1.\n2. Item 2.\n\n   This one has another paragraph.\n3. Item 3.\n\n- > Blockquote.\n\
                 - - Sub-list.\n  - Sub-list continued.\n  * Different sub-list.\n- ## Heading.\n\n  Some contents \
                 below the heading.\n  1. Item 1.\n  2. Item 2.\n  3. Item 3.\n";
    assert_eq!(
        render(input),
        [
            "ListItem: Item 1.",
            "ListItem: Item 2.",
            "ListItem: This one has another paragraph.",
            "ListItem: Item 3.",
            "ListItem: Blockquote.",
            "ListItem: Sub-list.",
            "ListItem: Sub-list continued.",
            "ListItem: Different sub-list.",
            "Heading(2): Heading.",
            "ListItem: Some contents below the heading.",
            "ListItem: Item 1.",
            "ListItem: Item 2.",
            "ListItem: Item 3.",
        ]
    );
}

#[test]
fn indented_lists() {
    let input = "Test:\n * a1\n * a2\n      * b1\n      * b2\n\n---\n\n    Test:\n  - One\nTwo\n    - Three\nFour\n    \
                 Five\nSix\n\n---\n\nNone of these items are indented far enough from the previous one to\nstart a \
                 nested list:\n  - One\n   - Two\n    - Three\n     - Four\n      - Five\n     - Six\n    - Seven\n   \
                 - Eight\n  - Nine\n\n---\n\n   - One\n     - Two\n       - Three\n         - Four\n     - Five\n      \
                    - Six\n- Seven\n";
    let mut expected: Vec<String> = vec!["Paragraph: Test:".to_string()];
    expected.extend(
        ["ListItem: a1", "ListItem: a2", "ListItem: b1", "ListItem: b2", "Paragraph: Test:"]
            .into_iter()
            .map(String::from),
    );
    expected.extend(["ListItem: One\nTwo", "ListItem: Three\nFour\nFive\nSix"].into_iter().map(String::from));
    expected.push(
        "Paragraph: None of these items are indented far enough from the previous one to\nstart a nested list:"
            .to_string(),
    );
    for item in ["One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine"] {
        expected.push(format!("ListItem: {item}"));
    }
    for item in ["One", "Two", "Three", "Four", "Five", "Six", "Seven"] {
        expected.push(format!("ListItem: {item}"));
    }
    let output = render_blocks(input);
    assert_eq!(output.blocks.iter().map(format_block).collect::<Vec<_>>(), expected);
    // The paragraph `Test:` leads the list after it.
    assert!(output.lists.iter().any(|list| list.lead_block_index == Some(0)));
}

#[test]
fn tables() {
    let input = "| Operator | Meaning          |\n| :------: | ---------------- |\n| `+`      | Add              |\n| \
                 `-`      | Subtract         |\n| `*`      | Multiply         |\n| `/`      | Divide           |\n| \
                 `??`     | **Not sure yet** |\n\n| Item 1 | Value 1 |\n| Item 2 | Value 2 |\n| Item 3 | Value 3 \
                 |\n| Item 4 | Value 4 |\n\n| :--- | :----: | ----: |\n| Left | Center | Right |\n\n   | One | \
                 Two |\n | Three |     Four   |\n         | Five | Six |\n";
    assert_eq!(render(input), Vec::<String>::new());
    assert_eq!(render("| One |\n| :-- | :--: |\n| One | Two | Three |\n"), Vec::<String>::new());
    assert_eq!(render("| One \\| Two |\n| --- | --- |\n| One \\| Two |\n"), Vec::<String>::new());
}

#[test]
fn table_with_pipes_in_code_spans() {
    let input = "| `|` | Bitwise _OR_ |\n| `||` | Combines error sets |\n| `` `||` `` | Escaped version |\n| ` \
                 ``||`` ` | Another escaped version |\n| `Oops unterminated code span |\n";
    assert_eq!(render(input), ["Paragraph: | `Oops unterminated code span |`"]);
}

#[test]
fn tables_require_leading_and_trailing_pipes() {
    let input = "Not | a | table\n\n| But | this | is |\n\nAlso not a table:\n|\n     |\n";
    assert_eq!(render(input), ["Paragraph: Not | a | table", "Paragraph: Also not a table:\n|\n|"]);
}

#[test]
fn a_row_contains_at_most_128_cells() {
    let row = |cells: usize| format!("|{}\n", " x |".repeat(cells));
    assert_eq!(render(&row(128)), Vec::<String>::new());
    assert_eq!(render(&row(129)).len(), 1);
}

#[test]
fn headings() {
    let input = "# Level one\n## Level two\n### Level three\n#### Level four\n##### Level five\n###### Level \
                 six\n####### Not a heading\n";
    assert_eq!(
        render(input),
        [
            "Heading(1): Level one",
            "Heading(2): Level two",
            "Heading(3): Level three",
            "Heading(4): Level four",
            "Heading(5): Level five",
            "Heading(6): Level six",
            "Paragraph: ####### Not a heading",
        ]
    );
}

#[test]
fn headings_with_inline_content() {
    let input = "# Outline of `std.zig`\n## **Important** notes\n### ***Nested* inline content**\n";
    assert_eq!(
        render(input),
        ["Heading(1): Outline of `std.zig`", "Heading(2): Important notes", "Heading(3): Nested inline content"]
    );
}

#[test]
fn code_blocks() {
    let input = "```\nHello, world!\nThis is some code.\n```\n``` zig test\nconst std = \
                 @import(\"std\");\n\ntest {\n    try std.testing.expect(2 + 2 == 4);\n}\n```\n   ```\n   \
                 Indentation up to the fence is removed.\n        Like this.\n Doesn't need to be fully indented.\n  \
                 ```\n```\nOverly indented closing fence is fine:\n    ```\n";
    let output = render_blocks(input);
    assert_eq!(output.blocks, Vec::new());
    assert_eq!(
        output.skips.keys().map(|line_number| line_number.get()).collect::<Vec<_>>(),
        (1..=19).collect::<Vec<_>>()
    );
}

#[test]
fn blockquotes() {
    let input = "> > You miss 100% of the shots you don't take.\n> >\n> > ~ Wayne Gretzky\n>\n> ~ Michael Scott\n";
    assert_eq!(
        render(input),
        [
            "BlockQuote: You miss 100% of the shots you don't take.",
            "BlockQuote: ~ Wayne Gretzky",
            "BlockQuote: ~ Michael Scott"
        ]
    );
}

#[test]
fn blockquote_lazy_continuation_lines() {
    let input = ">>>>Deeply nested blockquote\n>>which continues on another line\nand then yet another \
                 one.\n>>\n>> But now two of them have been closed.\n\nAnd then there were none.\n";
    assert_eq!(
        render(input),
        [
            "BlockQuote: Deeply nested blockquote\nwhich continues on another line\nand then yet another one.",
            "BlockQuote: But now two of them have been closed.",
            "Paragraph: And then there were none.",
        ]
    );
}

#[test]
fn paragraphs() {
    let input =
        "Paragraph one.\n\nParagraph two.\nStill in the paragraph.\n    So is this.\n\n\n\n\n Last paragraph.\n";
    assert_eq!(
        render(input),
        [
            "Paragraph: Paragraph one.",
            "Paragraph: Paragraph two.\nStill in the paragraph.\nSo is this.",
            "Paragraph: Last paragraph.",
        ]
    );
}

#[test]
fn thematic_breaks() {
    assert_eq!(render("---\n***\n___\n          ---\n - - - - - - - - - - -\n"), Vec::<String>::new());
}

#[test]
fn links() {
    let input = "[Link](https://example.com)\n[Link *with inlines*](https://example.com)\n[Nested \
                 parens](https://example.com/nested(parens(inside)))\n[Escaped \
                 parens](https://example.com/\\)escaped\\()\n[Line break in target](test\\\ntarget)\n";
    // The line feed in the target of the last link is a break, because the line of the source ends there.
    assert_eq!(
        render(input),
        ["Paragraph: Link\nLink with inlines\nNested parens\nEscaped parens\nLine break in target\n"]
    );
}

#[test]
fn autolinks() {
    let input = "<https://example.com>\n**This is important: \
                 <https://example.com/strong>**\n<https://example.com?query=abc.123#page(parens)>\n<placeholder>\n<data:>\n1 \
                 < 2\n4 > 3\nUnclosed: <\n";
    assert_eq!(
        render(input),
        ["Paragraph: `https://example.com`\nThis is important: `https://example.com/strong`\n\
             `https://example.com?query=abc.123#page(parens)`\n<placeholder>\n`data:`\n1 < 2\n4 > 3\nUnclosed: <"]
    );
}

#[test]
fn text_autolinks() {
    let input = "Text autolinks must start with http:// or https://.\nThis doesn't count: \
                 ftp://example.com.\nExample: https://ziglang.org.\nHere is an important link: \
                 **http://example.com**\n(Links may be in parentheses: https://example.com/?q=(parens))\nEscaping a \
                 link so it's plain text: https\\://example.com\n";
    assert_eq!(
        render(input),
        ["Paragraph: Text autolinks must start with http:// or https://.\nThis doesn't count: \
             ftp://example.com.\nExample: `https://ziglang.org`.\nHere is an important link: \
             `http://example.com`\n(Links may be in parentheses: `https://example.com/?q=(parens)`)\nEscaping a link \
             so it's plain text: https://example.com"]
    );
}

#[test]
fn a_bare_url_in_the_text_of_a_link_or_an_image_is_code() {
    // `parse` finds a text autolink only after a blank, `*`, `_` or `(`, so none follows the `[`.
    // The reader masks the URL as GFM does, because a URL is not prose in the text of a link either.
    let input = "A [http://example.com/a](http://example.com/a) link and [www.example.com/c](y).\n";
    assert_eq!(render(input), ["Paragraph: A `http://example.com/a` link and `www.example.com/c`."]);
    // The parser links the URL after a blank, and the reader retains that code.
    // The URL ends at the next blank, so it includes the `](d)` that follows it, and no link completes.
    assert_eq!(render("[x https://a.b/c](d)\n"), ["Paragraph: [x `https://a.b/c](d)`"]);
    assert_eq!(render("[see http://a.b/c, now](d)\n"), ["Paragraph: see `http://a.b/c`, now"]);
    // A URL outside the text of a link stays as the grammar of Autodoc defines it: `www.` and `ftp://` are prose.
    assert_eq!(render("www.example.com and ftp://a.b/c\n"), ["Paragraph: www.example.com and ftp://a.b/c"]);
    // A URL in the alt text of an image is code too, and an escape that the reader discards is not part of it.
    assert_eq!(
        render("![http://a.b/c](d) ![http://a.b/e\\_f](g)\n"),
        ["Paragraph:  ", "AltText: `http://a.b/c`", "AltText: `http://a.b/e``_f`"]
    );
    // Code in the text of a link ends the URL.
    assert_eq!(render("[http://a.b/`c`](d)\n"), ["Paragraph: `http://a.b/``c`"]);
}

#[test]
fn images() {
    let input = "![Alt text](https://example.com/image.png)\n![Alt text *with \
                 inlines*](https://example.com/image.png)\n![Nested \
                 parens](https://example.com/nested(parens(inside)).png)\n![Escaped \
                 parens](https://example.com/\\)escaped\\(.png)\n![Line break in target](test\\\ntarget)\n";
    assert_eq!(
        render(input),
        [
            "Paragraph: \n\n\n\n\n",
            "AltText: Alt text",
            "AltText: Alt text with inlines",
            "AltText: Nested parens",
            "AltText: Escaped parens",
            "AltText: Line break in target",
        ]
    );
}

#[test]
fn an_image_in_the_text_of_an_image_adds_to_the_outer_alt_text() {
    assert_eq!(render("![a ![b](x) c](y)\n"), ["Paragraph: ", "AltText: a b c"]);
}

#[test]
fn emphasis() {
    let expected =
        ["Paragraph: Emphasis.\nStrong.\nStrong emphasis.\nMore...\nMORE...\nEven more...\nOK, this is enough."];
    let stars = "*Emphasis.*\n**Strong.**\n***Strong emphasis.***\n****More...****\n*****MORE...*****\n******Even \
                 more...******\n*******OK, this is enough.*******\n";
    assert_eq!(render(stars), expected);
    assert_eq!(render(&stars.replace('*', "_")), expected);
}

#[test]
fn nested_emphasis() {
    let input = "**Hello, *world!***\n*Hello, **world!***\n**Hello, _world!_**\n_Hello, **world!**_\n*Hello, \
                 **nested** *world!**\n***Hello,* world!**\n__**Hello, world!**__\n****Hello,** world!**\n__Hello,_ \
                 world!_\n*Test**123*\n__Test____123__\n";
    assert_eq!(
        render(input),
        ["Paragraph: Hello, world!\nHello, world!\nHello, world!\nHello, world!\nHello, nested world!\nHello, \
             world!\nHello, world!\nHello, world!\nHello, world!\nTest123\nTest____123"]
    );
}

#[test]
fn emphasis_precedence() {
    assert_eq!(
        render("*First one _wins*_.\n_*No other __rule matters.*_\n"),
        ["Paragraph: First one _wins_.\nNo other __rule matters."]
    );
}

#[test]
fn emphasis_open_and_close() {
    let input = "Cannot open: *\nCannot open: _\n*Cannot close: *\n_Cannot close: _\n\nfoo*bar*baz\nfoo_bar_baz\n\
                 foo**bar**baz\nfoo__bar__baz\n";
    assert_eq!(
        render(input),
        [
            "Paragraph: Cannot open: *\nCannot open: _\n*Cannot close: *\n_Cannot close: _",
            "Paragraph: foobarbaz\nfoo_bar_baz\nfoobarbaz\nfoo__bar__baz",
        ]
    );
}

#[test]
fn code_spans() {
    let input = "`Hello, world!`\n```Multiple `backticks` can be used.```\n`**This** does not produce emphasis.`\n`` \
                 `Backtick enclosed string.` ``\n`Delimiter lengths ```must``` match.`\n\nUnterminated \
                 ``code...\n\nWeird empty code span: `\n\n**Very important code: `hi`**\n";
    assert_eq!(
        render(input),
        [
            "Paragraph: `Hello, world!`\n`Multiple `backticks` can be used.`\n`**This** does not produce \
             emphasis.`\n``Backtick enclosed string.``\n`Delimiter lengths ```must``` match.`",
            "Paragraph: Unterminated `code...`",
            "Paragraph: Weird empty code span: ",
            "Paragraph: Very important code: `hi`",
        ]
    );
}

#[test]
fn backslash_escapes() {
    let input = "Not \\*emphasized\\*.\nLiteral \\\\backslashes\\\\.\nNot code: \\`hi\\`.\n\\# Not a title.\n#\\# Also \
                 not a title.\n\\> Not a blockquote.\n\\- Not a list item.\n\\| Not a table. |\n| Also not a table. \
                 \\|\nAny \\punctuation\\ characte\\r can be escaped:\n\
                 \\!\\\"\\#\\$\\%\\&\\'\\(\\)\\*\\+\\,\\-\\.\\/\\:\\;\\<\\=\\>\\?\\@\\[\\\\\\]\\^\\_\\`\\{\\|\\}\\~\n";
    assert_eq!(
        render(input),
        ["Paragraph: Not *emphasized*.\nLiteral \\backslashes\\.\nNot code: `hi`.\n# Not a title.\n## Also not a \
             title.\n> Not a blockquote.\n- Not a list item.\n| Not a table. |\n| Also not a table. |\nAny \
             \\punctuation\\ characte\\r can be escaped:\n!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~"]
    );
}

#[test]
fn hard_line_breaks() {
    assert_eq!(
        render("The iguana sits\\\nPerched atop a short desk chair\\\nWriting code in Zig\n"),
        ["Paragraph: The iguana sits\nPerched atop a short desk chair\nWriting code in Zig"]
    );
}

#[test]
fn unicode_handling() {
    assert_eq!(render("\0\0\0"), ["Paragraph: \u{FFFD}\u{FFFD}\u{FFFD}"]);
}

#[test]
fn the_backslash_of_an_escape_and_the_marks_of_inlines_are_markup() {
    let output = render_blocks("\\*a\\* *b* [c](d) <e:f> `g`\n");
    let kinds: Vec<(Kind, &str)> = output.blocks[0].runs.iter().map(|run| (run.kind, run.text.as_str())).collect();
    assert_eq!(
        kinds,
        [
            (Kind::Dropped, "\\"),
            (Kind::Prose, "*a"),
            (Kind::Dropped, "\\"),
            (Kind::Prose, "* "),
            (Kind::Dropped, "*"),
            (Kind::Prose, "b"),
            (Kind::Dropped, "*"),
            (Kind::Prose, " "),
            (Kind::Dropped, "["),
            (Kind::Prose, "c"),
            (Kind::Dropped, "](d)"),
            (Kind::Prose, " "),
            (Kind::Dropped, "<"),
            (Kind::Masked, "e:f"),
            (Kind::Dropped, ">"),
            (Kind::Prose, " "),
            (Kind::Dropped, "`"),
            (Kind::Masked, "g"),
            (Kind::Dropped, "`"),
        ]
    );
}

/// Returns the lines that the parse layer produces for the Zig source `text`, as `tersely debug blocks` prints them.
fn debug_lines(text: &str) -> Vec<String> {
    debug_blocks_named("a.zig", text, &Settings::defaults())
}

const BLANK: &str = "split-doc-comment: a blank line splits the doc comment: delete the blank line, or write an empty doc \
                     comment line there";
const PLAIN: &str = "split-doc-comment: a plain comment splits the doc comment: move the plain comment out of the doc \
                     comment, or delete it";

#[test]
fn a_blank_line_or_a_plain_comment_splits_a_run_of_doc_tokens_into_texts_that_are_read_alone() {
    // Autodoc joins the run, and the reader reads each part alone.
    // The blank line is the first thing that splits the run.
    assert_eq!(
        debug_lines("/// One.\n\n// Plain.\n/// Two.\nfn f() void {}\n"),
        [
            "1: Paragraph: One.".to_string(),
            "3: Paragraph: Plain.".to_string(),
            "4: Paragraph: Two.".to_string(),
            format!("2:1: {BLANK}")
        ]
    );
    assert_eq!(
        debug_lines("/// One.\n// Plain.\n/// Two.\nfn f() void {}\n"),
        [
            "1: Paragraph: One.".to_string(),
            "2: Paragraph: Plain.".to_string(),
            "3: Paragraph: Two.".to_string(),
            format!("2:1: {PLAIN}")
        ]
    );
    assert_eq!(
        debug_lines("/// One.\n\n/// Two.\nfn f() void {}\n"),
        ["1: Paragraph: One.".to_string(), "3: Paragraph: Two.".to_string(), format!("2:1: {BLANK}")]
    );
    // The column is that of the first character of an indented plain comment.
    let output_lines = debug_lines("    /// One.\n    // Plain.\n    /// Two.\n    fn f() void {}\n");
    assert_eq!(output_lines.last().map(String::as_str), Some(format!("2:5: {PLAIN}").as_str()));
    // A run of `//!` tokens splits as a run of `///` tokens does.
    let output_lines = debug_lines("//! One.\n// Plain.\n//! Two.\n");
    assert_eq!(output_lines.last().map(String::as_str), Some(format!("2:1: {PLAIN}").as_str()));
}

#[test]
fn a_change_of_marker_and_a_plain_comment_around_a_run_split_nothing() {
    let split = |text: &str| debug_lines(text).iter().filter(|line| line.contains("split-doc-comment")).count();
    assert_eq!(split("//! One.\n\n/// Two.\nfn f() void {}\n"), 0);
    assert_eq!(split("//! One.\n// Plain.\n/// Two.\nfn f() void {}\n"), 0);
    assert_eq!(split("// Plain.\n/// One.\n/// Two.\n// Plain.\nfn f() void {}\n"), 0);
    // A token of code between two doc comments produces two runs.
    assert_eq!(split("/// One.\nconst a = 1;\n\n/// Two.\nfn f() void {}\n"), 0);
    // The `///` after a `//!` starts a run, and a plain comment in that run splits it.
    assert_eq!(split("//! One.\n/// Two.\n// Plain.\n/// Three.\nfn f() void {}\n"), 1);
}

#[test]
fn a_container_doc_comment_and_the_doc_comment_after_it_are_two_texts() {
    let text = "//! Module.\n/// Item.\nfn f() void {}\n";
    assert_eq!(debug_lines(text), ["1: Paragraph: Module.", "2: Paragraph: Item."]);
}

#[test]
fn a_token_of_code_ends_the_run() {
    let text = "/// One.\nconst a = 1; /// Two.\n/// Three.\nfn f() void {}\n";
    // The compiler rejects a doc comment after code, and the reader reads it as prose.
    // The comment after the code and the `///` line under it are two comments, so they are two blocks.
    assert_eq!(debug_lines(text), ["1: Paragraph: One.", "2: Paragraph: Two.", "3: Paragraph: Three."]);
}

#[test]
fn four_slashes_open_a_plain_comment() {
    let text = "//// Plain.\n/// Doc.\nfn f() void {}\n";
    let comments = crate::parse::comments_of("a.zig", text).unwrap_or_default();
    let kinds: Vec<CommentKind> = comments.iter().map(|comment| comment.kind).collect();
    assert_eq!(kinds, [CommentKind::Plain, CommentKind::Doc]);
}

#[test]
fn a_control_character_in_a_doc_comment_produces_no_block_and_a_finding() {
    let lines = debug_lines("/// A\ttab.\n/// More.\nfn f() void {}\n");
    assert_eq!(lines.len(), 1);
    assert!(lines[0].starts_with("1:6: malformed-doc-comment: the doc comment contains the control character U+0009"));
    // A carriage return that no line feed follows is a control character too.
    assert_eq!(debug_lines("/// A\rreturn.\nfn f() void {}\n").len(), 1);
}

#[test]
fn a_comment_that_nests_more_than_100_levels_produces_no_block() {
    let nested_quotes = |levels: usize| format!("/// {}text\nfn f() void {{}}\n", ">".repeat(levels));
    assert_eq!(debug_lines(&nested_quotes(100)), ["1: BlockQuote: text"]);
    let lines = debug_lines(&nested_quotes(101));
    assert_eq!(lines.len(), 1);
    // The block quote marker of level 101 is byte 104 of the line, after `/// ` and 100 block quote markers.
    assert!(lines[0].starts_with("1:105: nesting-depth: the text nests more than 100 levels"), "{lines:?}");
}

#[test]
fn a_byte_order_mark_before_the_first_token_is_no_text() {
    // `Tokenizer.init` skips the byte order mark, and the extraction starts the comment after it.
    assert_eq!(debug_lines("\u{feff}//! Module.\nconst a = 1;\n"), ["1: Paragraph: Module."]);
}

#[test]
fn an_ordered_list_marker_accepts_leading_zeros_up_to_the_numeric_limit() {
    assert_eq!(render("0000000000000000001. Item.\n"), ["ListItem: Item."]);
    assert_eq!(render("1000000000. Too large.\n"), ["Paragraph: 1000000000. Too large."]);
}
