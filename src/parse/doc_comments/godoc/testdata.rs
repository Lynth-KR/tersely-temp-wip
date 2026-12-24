// SPDX-License-Identifier: MIT AND BSD-3-Clause
//! These unit tests run against all 53 inputs of `go/doc/comment/testdata` (Go 1.27.4).

use std::fmt::Write as _;

use crate::text::position::{ByteInLine, LineNumber};

use super::ast::GroupLine;
use super::parse::{DocBlock, TextNode, parse};

#[expect(clippy::let_underscore_must_use, reason = "a write to a String cannot fail")]
fn dump_str_lines(output: &mut String, indent: usize, text: &str) {
    for line in text.split_inclusive('\n') {
        if !line.is_empty() {
            output.push('\n');
            output.extend(std::iter::repeat_n('\t', indent));
            let _ = write!(output, "{line:?}");
        }
    }
}

#[expect(clippy::let_underscore_must_use, reason = "a write to a String cannot fail")]
fn dump_text(output: &mut String, indent: usize, nodes: &[TextNode]) {
    for node in nodes {
        output.push('\n');
        output.extend(std::iter::repeat_n('\t', indent));
        match node {
            TextNode::Plain(plain) => {
                if plain.text.contains('\n') {
                    output.push_str("Plain");
                    dump_str_lines(output, indent + 1, &plain.text);
                } else {
                    let _ = write!(output, "Plain {:?}", plain.text);
                }
            }
            TextNode::Link { auto, text, url, .. } => {
                let _ = write!(output, "Link Auto:{auto} {url:?}");
                dump_text(output, indent + 1, text);
            }
            TextNode::DocLink { text, import_path, recv, name, .. } => {
                let _ = write!(output, "DocLink pkg:{import_path:?}, recv:{recv:?}, name:{name:?}");
                output.push('\n');
                output.extend(std::iter::repeat_n('\t', indent + 1));
                let _ = write!(output, "Plain {:?}", text.text);
            }
        }
    }
}

#[expect(clippy::let_underscore_must_use, reason = "a write to a String cannot fail")]
fn parse_and_dump(input: &str) -> String {
    let lines: Vec<GroupLine> = input
        .split('\n')
        .enumerate()
        .map(|(index, line)| GroupLine::new(LineNumber::of_index(index), ByteInLine::ZERO, line.to_string()))
        .collect();
    let doc = parse(lines, None);
    let mut output = String::from("Doc");
    for block in &doc.content {
        output.push_str("\n\t");
        match block {
            DocBlock::Heading { text, .. } => {
                output.push_str("Heading");
                dump_text(&mut output, 2, text);
            }
            DocBlock::List { force_blank_before, force_blank_between, items } => {
                let _ = write!(
                    output,
                    "List ForceBlankBefore={force_blank_before} ForceBlankBetween={force_blank_between}"
                );
                for item in items {
                    output.push_str("\n\t\t");
                    let _ = write!(output, "Item Number={:?}", item.number);
                    for paragraph in &item.content {
                        output.push_str("\n\t\t\tParagraph");
                        dump_text(&mut output, 4, paragraph);
                    }
                }
            }
            DocBlock::Paragraph(text) => {
                output.push_str("Paragraph");
                dump_text(&mut output, 2, text);
            }
            DocBlock::Code { text, .. } => {
                output.push_str("Code");
                dump_str_lines(&mut output, 2, text);
            }
        }
    }
    if !doc.links.is_empty() {
        output.push_str("\n\tLinks");
        for link_def in &doc.links {
            let _ =
                write!(output, "\n\t\tLinkDef Used:{} Text:{:?} URL:{}", link_def.used, link_def.text, link_def.url);
        }
    }
    output.push('\n');
    output
}

const CASES: &[(&str, &str, &str)] = &[
    (
        "blank.txt",
        "\t\n\tBlank line at start and end.\n\t\n",
        "Doc\n\tParagraph\n\t\tPlain \"Blank line at start and end.\"\n",
    ),
    (
        "code.txt",
        "Text.\n\tA tab-indented\n\t(no, not eight-space indented)\n\tcode block and haiku.\nMore text.\n One space\n  is\n   enough\n    to\n     start\n      a\n       block.\nMore text.\n\n      Blocks\n    can\n\n  have\n    blank\n      lines.\n",
        "Doc\n\tParagraph\n\t\tPlain \"Text.\"\n\tCode\n\t\t\"A tab-indented\\n\"\n\t\t\"(no, not eight-space indented)\\n\"\n\t\t\"code block and haiku.\\n\"\n\tParagraph\n\t\tPlain \"More text.\"\n\tCode\n\t\t\"One space\\n\"\n\t\t\" is\\n\"\n\t\t\"  enough\\n\"\n\t\t\"   to\\n\"\n\t\t\"    start\\n\"\n\t\t\"     a\\n\"\n\t\t\"      block.\\n\"\n\tParagraph\n\t\tPlain \"More text.\"\n\tCode\n\t\t\"    Blocks\\n\"\n\t\t\"  can\\n\"\n\t\t\"\\n\"\n\t\t\"have\\n\"\n\t\t\"  blank\\n\"\n\t\t\"    lines.\\n\"\n",
    ),
    (
        "code2.txt",
        "Text.\n\n\tA tab-indented\n\t(no, not eight-space indented)\n\tcode block and haiku.\n\nMore text.\n",
        "Doc\n\tParagraph\n\t\tPlain \"Text.\"\n\tCode\n\t\t\"A tab-indented\\n\"\n\t\t\"(no, not eight-space indented)\\n\"\n\t\t\"code block and haiku.\\n\"\n\tParagraph\n\t\tPlain \"More text.\"\n",
    ),
    (
        "code3.txt",
        "Text.\n\n\t\n\tA tab-indented\n\t(surrounded by more blank lines)\n\tcode block and haiku.\n\t\n\nMore text.\n",
        "Doc\n\tParagraph\n\t\tPlain \"Text.\"\n\tCode\n\t\t\"A tab-indented\\n\"\n\t\t\"(surrounded by more blank lines)\\n\"\n\t\t\"code block and haiku.\\n\"\n\tParagraph\n\t\tPlain \"More text.\"\n",
    ),
    (
        "code4.txt",
        "To test, run this command:\n  go test -more\n\nOr, to test specific things, run this command:\n\ngo test -more \\\n  -pkg first/package \\\n  -pkg second/package \\\n  -pkg third/package\n\nHappy testing!\n",
        "Doc\n\tParagraph\n\t\tPlain \"To test, run this command:\"\n\tCode\n\t\t\"go test -more\\n\"\n\tParagraph\n\t\tPlain \"Or, to test specific things, run this command:\"\n\tCode\n\t\t\"go test -more \\\\\\n\"\n\t\t\"  -pkg first/package \\\\\\n\"\n\t\t\"  -pkg second/package \\\\\\n\"\n\t\t\"  -pkg third/package\\n\"\n\tParagraph\n\t\tPlain \"Happy testing!\"\n",
    ),
    (
        "code5.txt",
        "L1\nL2\nL3\nL4\nL5\n- L6 {\n\tL7\n}\nL8\n",
        "Doc\n\tParagraph\n\t\tPlain\n\t\t\t\"L1\\n\"\n\t\t\t\"L2\\n\"\n\t\t\t\"L3\\n\"\n\t\t\t\"L4\\n\"\n\t\t\t\"L5\"\n\tList ForceBlankBefore=false ForceBlankBetween=false\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain\n\t\t\t\t\t\"L6 {\\n\"\n\t\t\t\t\t\"L7\\n\"\n\t\t\t\t\t\"}\"\n\tParagraph\n\t\tPlain \"L8\"\n",
    ),
    (
        "code6.txt",
        "Run this program:\n\nfunc main() {\n\tfmt.Println(\"hello, world\")\n}\n\nOr this:\n\ngo func() {\n\tfmt.Println(\"hello, world\")\n}()\n",
        "Doc\n\tParagraph\n\t\tPlain \"Run this program:\"\n\tCode\n\t\t\"func main() {\\n\"\n\t\t\"\\tfmt.Println(\\\"hello, world\\\")\\n\"\n\t\t\"}\\n\"\n\tParagraph\n\t\tPlain \"Or this:\"\n\tCode\n\t\t\"go func() {\\n\"\n\t\t\"\\tfmt.Println(\\\"hello, world\\\")\\n\"\n\t\t\"}()\\n\"\n",
    ),
    (
        "crash1.txt",
        "[]\n\n[]: http://\n",
        "Doc\n\tParagraph\n\t\tLink Auto:false \"http://\"\n\tLinks\n\t\tLinkDef Used:true Text:\"\" URL:http://\n",
    ),
    (
        "doclink.txt",
        "In this package, see [Doc] and [Parser.Parse].\nThere is no [Undef] or [Undef.Method].\nSee also the [comment] package,\nespecially [comment.Doc] and [comment.Parser.Parse].\n",
        "Doc\n\tParagraph\n\t\tPlain \"In this package, see \"\n\t\tDocLink pkg:\"\", recv:\"\", name:\"Doc\"\n\t\t\tPlain \"Doc\"\n\t\tPlain \" and \"\n\t\tDocLink pkg:\"\", recv:\"Parser\", name:\"Parse\"\n\t\t\tPlain \"Parser.Parse\"\n\t\tPlain\n\t\t\t\".\\n\"\n\t\t\t\"There is no \"\n\t\tDocLink pkg:\"\", recv:\"\", name:\"Undef\"\n\t\t\tPlain \"Undef\"\n\t\tPlain \" or \"\n\t\tDocLink pkg:\"\", recv:\"Undef\", name:\"Method\"\n\t\t\tPlain \"Undef.Method\"\n\t\tPlain\n\t\t\t\".\\n\"\n\t\t\t\"See also the [comment] package,\\n\"\n\t\t\t\"especially [comment.Doc] and [comment.Parser.Parse].\"\n",
    ),
    (
        "doclink2.txt",
        "We use [io.Reader] a lot, and also a few map[io.Reader]string.\n\nNever [io.Reader]int or Slice[io.Reader] though.\n",
        "Doc\n\tParagraph\n\t\tPlain \"We use \"\n\t\tDocLink pkg:\"io\", recv:\"\", name:\"Reader\"\n\t\t\tPlain \"io.Reader\"\n\t\tPlain \" a lot, and also a few map[io.Reader]string.\"\n\tParagraph\n\t\tPlain \"Never [io.Reader]int or Slice[io.Reader] though.\"\n",
    ),
    (
        "doclink3.txt",
        "[encoding/json.Marshal] is a doc link.\n\n[rot13.Marshal] is not.\n",
        "Doc\n\tParagraph\n\t\tDocLink pkg:\"encoding/json\", recv:\"\", name:\"Marshal\"\n\t\t\tPlain \"encoding/json.Marshal\"\n\t\tPlain \" is a doc link.\"\n\tParagraph\n\t\tPlain \"[rot13.Marshal] is not.\"\n",
    ),
    (
        "doclink4.txt",
        "[io] at start of comment.\n[io] at start of line.\nAt end of line: [io]\nAt end of comment: [io]\n",
        "Doc\n\tParagraph\n\t\tDocLink pkg:\"io\", recv:\"\", name:\"\"\n\t\t\tPlain \"io\"\n\t\tPlain\n\t\t\t\" at start of comment.\\n\"\n\t\tDocLink pkg:\"io\", recv:\"\", name:\"\"\n\t\t\tPlain \"io\"\n\t\tPlain\n\t\t\t\" at start of line.\\n\"\n\t\t\t\"At end of line: \"\n\t\tDocLink pkg:\"io\", recv:\"\", name:\"\"\n\t\t\tPlain \"io\"\n\t\tPlain\n\t\t\t\"\\n\"\n\t\t\t\"At end of comment: \"\n\t\tDocLink pkg:\"io\", recv:\"\", name:\"\"\n\t\t\tPlain \"io\"\n",
    ),
    (
        "doclink5.txt",
        "[encoding/json.Marshal] is a doc link.\n",
        "Doc\n\tParagraph\n\t\tDocLink pkg:\"encoding/json\", recv:\"\", name:\"Marshal\"\n\t\t\tPlain \"encoding/json.Marshal\"\n\t\tPlain \" is a doc link.\"\n",
    ),
    (
        "doclink6.txt",
        "[encoding/json.Marshal] is a doc link, and so is [rsc.io/quote.NonExist].\n",
        "Doc\n\tParagraph\n\t\tDocLink pkg:\"encoding/json\", recv:\"\", name:\"Marshal\"\n\t\t\tPlain \"encoding/json.Marshal\"\n\t\tPlain \" is a doc link, and so is \"\n\t\tDocLink pkg:\"rsc.io/quote\", recv:\"\", name:\"NonExist\"\n\t\t\tPlain \"rsc.io/quote.NonExist\"\n\t\tPlain \".\"\n",
    ),
    (
        "doclink7.txt",
        "You see more [*bytes.Buffer] than [bytes.Buffer].\n",
        "Doc\n\tParagraph\n\t\tPlain \"You see more \"\n\t\tDocLink pkg:\"bytes\", recv:\"\", name:\"Buffer\"\n\t\t\tPlain \"*bytes.Buffer\"\n\t\tPlain \" than \"\n\t\tDocLink pkg:\"bytes\", recv:\"\", name:\"Buffer\"\n\t\t\tPlain \"bytes.Buffer\"\n\t\tPlain \".\"\n",
    ),
    (
        "escape.txt",
        "What the ~!@#$%^&*()_+-=`{}|[]\\:\";',./<>?\n\n+ Line\n\n- Line\n\n* Line\n\n999. Line\n\n## Line\n",
        "Doc\n\tParagraph\n\t\tPlain \"What the ~!@#$%^&*()_+-=`{}|[]\\\\:\\\";',./<>?\"\n\tParagraph\n\t\tPlain \"+ Line\"\n\tParagraph\n\t\tPlain \"- Line\"\n\tParagraph\n\t\tPlain \"* Line\"\n\tParagraph\n\t\tPlain \"999. Line\"\n\tParagraph\n\t\tPlain \"## Line\"\n",
    ),
    (
        "head.txt",
        "Some text.\n\nAn Old Heading\n\nNot An Old Heading.\n\nAnd some text.\n\n# A New Heading.\n\nAnd some more text.\n\n# Not a heading,\nbecause text follows it.\n\nBecause text precedes it,\n# not a heading.\n\n## Not a heading either.\n\n",
        "Doc\n\tParagraph\n\t\tPlain \"Some text.\"\n\tHeading\n\t\tPlain \"An Old Heading\"\n\tParagraph\n\t\tPlain \"Not An Old Heading.\"\n\tParagraph\n\t\tPlain \"And some text.\"\n\tHeading\n\t\tPlain \"A New Heading.\"\n\tParagraph\n\t\tPlain \"And some more text.\"\n\tParagraph\n\t\tPlain\n\t\t\t\"# Not a heading,\\n\"\n\t\t\t\"because text follows it.\"\n\tParagraph\n\t\tPlain\n\t\t\t\"Because text precedes it,\\n\"\n\t\t\t\"# not a heading.\"\n\tParagraph\n\t\tPlain \"## Not a heading either.\"\n",
    ),
    (
        "head2.txt",
        "✦\n\nAlmost a+heading\n\n✦\n\nDon't be a heading\n\n✦\n\nA.b is a heading\n\n✦\n\nA. b is not a heading\n\n✦\n",
        "Doc\n\tParagraph\n\t\tPlain \"✦\"\n\tParagraph\n\t\tPlain \"Almost a+heading\"\n\tParagraph\n\t\tPlain \"✦\"\n\tParagraph\n\t\tPlain \"Don't be a heading\"\n\tParagraph\n\t\tPlain \"✦\"\n\tHeading\n\t\tPlain \"A.b is a heading\"\n\tParagraph\n\t\tPlain \"✦\"\n\tParagraph\n\t\tPlain \"A. b is not a heading\"\n\tParagraph\n\t\tPlain \"✦\"\n",
    ),
    ("head3.txt", "# Heading\n", "Doc\n\tHeading\n\t\tPlain \"Heading\"\n"),
    (
        "hello.txt",
        "\tHello,\n\tworld\n\n\tThis is\n\ta test.\n",
        "Doc\n\tParagraph\n\t\tPlain\n\t\t\t\"Hello,\\n\"\n\t\t\t\"world\"\n\tParagraph\n\t\tPlain\n\t\t\t\"This is\\n\"\n\t\t\t\"a test.\"\n",
    ),
    (
        "link.txt",
        "The Go home page is https://go.dev/.\nIt used to be https://golang.org.\n\n",
        "Doc\n\tParagraph\n\t\tPlain \"The Go home page is \"\n\t\tLink Auto:true \"https://go.dev/\"\n\t\t\tPlain \"https://go.dev/\"\n\t\tPlain\n\t\t\t\".\\n\"\n\t\t\t\"It used to be \"\n\t\tLink Auto:true \"https://golang.org\"\n\t\t\tPlain \"https://golang.org\"\n\t\tPlain \".\"\n",
    ),
    (
        "link2.txt",
        "The Go home page is https://go.dev/.\nIt used to be https://golang.org.\nhttps:// is not a link.\nNor is https://\nhttps://☺ is not a link.\nhttps://:80 is not a link.\n\n",
        "Doc\n\tParagraph\n\t\tPlain \"The Go home page is \"\n\t\tLink Auto:true \"https://go.dev/\"\n\t\t\tPlain \"https://go.dev/\"\n\t\tPlain\n\t\t\t\".\\n\"\n\t\t\t\"It used to be \"\n\t\tLink Auto:true \"https://golang.org\"\n\t\t\tPlain \"https://golang.org\"\n\t\tPlain\n\t\t\t\".\\n\"\n\t\t\t\"https:// is not a link.\\n\"\n\t\t\t\"Nor is https://\\n\"\n\t\t\t\"https://☺ is not a link.\\n\"\n\t\t\t\"https://:80 is not a link.\"\n",
    ),
    (
        "link3.txt",
        "Doc text.\n\n[Go home page]: https://go.dev\n",
        "Doc\n\tParagraph\n\t\tPlain \"Doc text.\"\n\tLinks\n\t\tLinkDef Used:false Text:\"Go home page\" URL:https://go.dev\n",
    ),
    (
        "link4.txt",
        "These are not links.\n\n[x\n\n[x]:\n\n[x]:https://go.dev\n\n[x]https://go.dev\n\n[x]: surprise://go.dev\n\n[x]: surprise!\n\nBut this is, with a tab (although it's unused).\n\n[z]:\thttps://go.dev\n",
        "Doc\n\tParagraph\n\t\tPlain \"These are not links.\"\n\tParagraph\n\t\tPlain \"[x\"\n\tParagraph\n\t\tPlain \"[x]:\"\n\tParagraph\n\t\tPlain \"[x]:\"\n\t\tLink Auto:true \"https://go.dev\"\n\t\t\tPlain \"https://go.dev\"\n\tParagraph\n\t\tPlain \"[x]\"\n\t\tLink Auto:true \"https://go.dev\"\n\t\t\tPlain \"https://go.dev\"\n\tParagraph\n\t\tPlain \"[x]: surprise://go.dev\"\n\tParagraph\n\t\tPlain \"[x]: surprise!\"\n\tParagraph\n\t\tPlain \"But this is, with a tab (although it's unused).\"\n\tLinks\n\t\tLinkDef Used:false Text:\"z\" URL:https://go.dev\n",
    ),
    (
        "link5.txt",
        "See the [Go home page] and the [pkg\nsite].\n\n[Go home page]: https://go.dev/\n[pkg site]: https://pkg.go.dev\n[Go home page]: https://duplicate.ignored\n\nThey're really great!\n\n",
        "Doc\n\tParagraph\n\t\tPlain \"See the \"\n\t\tLink Auto:false \"https://go.dev/\"\n\t\t\tPlain \"Go home page\"\n\t\tPlain \" and the \"\n\t\tLink Auto:false \"https://pkg.go.dev\"\n\t\t\tPlain\n\t\t\t\t\"pkg\\n\"\n\t\t\t\t\"site\"\n\t\tPlain \".\"\n\tParagraph\n\t\tPlain \"They're really great!\"\n\tLinks\n\t\tLinkDef Used:true Text:\"Go home page\" URL:https://go.dev/\n\t\tLinkDef Used:true Text:\"pkg site\" URL:https://pkg.go.dev\n\t\tLinkDef Used:false Text:\"Go home page\" URL:https://duplicate.ignored\n",
    ),
    (
        "link6.txt",
        "URLs with punctuation are hard.\nWe don't want to consume the end-of-sentence punctuation.\n\nFor example, https://en.wikipedia.org/wiki/John_Adams_(miniseries).\nAnd https://example.com/[foo]/bar{.\nAnd https://example.com/(foo)/bar!\nAnd https://example.com/{foo}/bar{.\nAnd https://example.com/)baz{foo}.\n\n[And https://example.com/].\n\n",
        "Doc\n\tParagraph\n\t\tPlain\n\t\t\t\"URLs with punctuation are hard.\\n\"\n\t\t\t\"We don't want to consume the end-of-sentence punctuation.\"\n\tParagraph\n\t\tPlain \"For example, \"\n\t\tLink Auto:true \"https://en.wikipedia.org/wiki/John_Adams_(miniseries)\"\n\t\t\tPlain \"https://en.wikipedia.org/wiki/John_Adams_(miniseries)\"\n\t\tPlain\n\t\t\t\".\\n\"\n\t\t\t\"And \"\n\t\tLink Auto:true \"https://example.com/[foo]/bar\"\n\t\t\tPlain \"https://example.com/[foo]/bar\"\n\t\tPlain\n\t\t\t\"{.\\n\"\n\t\t\t\"And \"\n\t\tLink Auto:true \"https://example.com/(foo)/bar\"\n\t\t\tPlain \"https://example.com/(foo)/bar\"\n\t\tPlain\n\t\t\t\"!\\n\"\n\t\t\t\"And \"\n\t\tLink Auto:true \"https://example.com/{foo}/bar\"\n\t\t\tPlain \"https://example.com/{foo}/bar\"\n\t\tPlain\n\t\t\t\"{.\\n\"\n\t\t\t\"And \"\n\t\tLink Auto:true \"https://example.com/\"\n\t\t\tPlain \"https://example.com/\"\n\t\tPlain \")baz{foo}.\"\n\tParagraph\n\t\tPlain \"[And \"\n\t\tLink Auto:true \"https://example.com/\"\n\t\t\tPlain \"https://example.com/\"\n\t\tPlain \"].\"\n",
    ),
    (
        "link7.txt",
        "[math] is a package but this is not a doc link.\n\n[io] is a doc link.\n\n[math]: https://example.com\n",
        "Doc\n\tParagraph\n\t\tLink Auto:false \"https://example.com\"\n\t\t\tPlain \"math\"\n\t\tPlain \" is a package but this is not a doc link.\"\n\tParagraph\n\t\tDocLink pkg:\"io\", recv:\"\", name:\"\"\n\t\t\tPlain \"io\"\n\t\tPlain \" is a doc link.\"\n\tLinks\n\t\tLinkDef Used:true Text:\"math\" URL:https://example.com\n",
    ),
    (
        "linklist.txt",
        "Did you know?\n\n  - [encoding/json.Marshal] is a doc link. So is [encoding/json.Unmarshal].\n",
        "Doc\n\tParagraph\n\t\tPlain \"Did you know?\"\n\tList ForceBlankBefore=true ForceBlankBetween=false\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tDocLink pkg:\"encoding/json\", recv:\"\", name:\"Marshal\"\n\t\t\t\t\tPlain \"encoding/json.Marshal\"\n\t\t\t\tPlain \" is a doc link. So is \"\n\t\t\t\tDocLink pkg:\"encoding/json\", recv:\"\", name:\"Unmarshal\"\n\t\t\t\t\tPlain \"encoding/json.Unmarshal\"\n\t\t\t\tPlain \".\"\n",
    ),
    (
        "linklist2.txt",
        "Did you know?\n\n  - [testing.T] is one doc link.\n  - So is [testing.M].\n  - So is [testing.B].\n    This is the same list paragraph.\n\n    There is [testing.PB] in this list item, too!\n",
        "Doc\n\tParagraph\n\t\tPlain \"Did you know?\"\n\tList ForceBlankBefore=true ForceBlankBetween=true\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tDocLink pkg:\"testing\", recv:\"\", name:\"T\"\n\t\t\t\t\tPlain \"testing.T\"\n\t\t\t\tPlain \" is one doc link.\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"So is \"\n\t\t\t\tDocLink pkg:\"testing\", recv:\"\", name:\"M\"\n\t\t\t\t\tPlain \"testing.M\"\n\t\t\t\tPlain \".\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"So is \"\n\t\t\t\tDocLink pkg:\"testing\", recv:\"\", name:\"B\"\n\t\t\t\t\tPlain \"testing.B\"\n\t\t\t\tPlain\n\t\t\t\t\t\".\\n\"\n\t\t\t\t\t\"This is the same list paragraph.\"\n\t\t\tParagraph\n\t\t\t\tPlain \"There is \"\n\t\t\t\tDocLink pkg:\"testing\", recv:\"\", name:\"PB\"\n\t\t\t\t\tPlain \"testing.PB\"\n\t\t\t\tPlain \" in this list item, too!\"\n",
    ),
    (
        "linklist3.txt",
        "Cool things:\n\n  - Foo\n  - [Go]\n  - Bar\n\n[Go]: https://go.dev/\n",
        "Doc\n\tParagraph\n\t\tPlain \"Cool things:\"\n\tList ForceBlankBefore=true ForceBlankBetween=false\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Foo\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tLink Auto:false \"https://go.dev/\"\n\t\t\t\t\tPlain \"Go\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Bar\"\n\tLinks\n\t\tLinkDef Used:true Text:\"Go\" URL:https://go.dev/\n",
    ),
    (
        "linklist4.txt",
        "Cool things:\n\n  - Foo\n  - [Go] is great\n    \n    [Go]: https://go.dev/\n  - Bar\n\n",
        "Doc\n\tParagraph\n\t\tPlain \"Cool things:\"\n\tList ForceBlankBefore=true ForceBlankBetween=true\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Foo\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tLink Auto:false \"https://go.dev/\"\n\t\t\t\t\tPlain \"Go\"\n\t\t\t\tPlain \" is great\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Bar\"\n\tLinks\n\t\tLinkDef Used:true Text:\"Go\" URL:https://go.dev/\n",
    ),
    (
        "list.txt",
        "Text.\n- Not a list.\n - Here is the list.\n     • Using multiple bullets.\n          * Indentation does not matter.\n     + Lots of bullets.\nMore text.\n\n",
        "Doc\n\tParagraph\n\t\tPlain\n\t\t\t\"Text.\\n\"\n\t\t\t\"- Not a list.\"\n\tList ForceBlankBefore=false ForceBlankBetween=false\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Here is the list.\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Using multiple bullets.\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Indentation does not matter.\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Lots of bullets.\"\n\tParagraph\n\t\tPlain \"More text.\"\n",
    ),
    (
        "list10.txt",
        "\n\t1. This list\n\t2. Starts the comment\n\t3. And also has a blank line before it.\n\nAll of which is a little weird.\n",
        "Doc\n\tList ForceBlankBefore=false ForceBlankBetween=false\n\t\tItem Number=\"1\"\n\t\t\tParagraph\n\t\t\t\tPlain \"This list\"\n\t\tItem Number=\"2\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Starts the comment\"\n\t\tItem Number=\"3\"\n\t\t\tParagraph\n\t\t\t\tPlain \"And also has a blank line before it.\"\n\tParagraph\n\t\tPlain \"All of which is a little weird.\"\n",
    ),
    (
        "list2.txt",
        "Text.\n 1. Uno\n   2) Dos\n 3. Tres\n   5. Cinco\n 7. Siete\n   11. Once\n 12. Doce\n 13. Trece.\n\n",
        "Doc\n\tParagraph\n\t\tPlain \"Text.\"\n\tList ForceBlankBefore=false ForceBlankBetween=false\n\t\tItem Number=\"1\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Uno\"\n\t\tItem Number=\"2\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Dos\"\n\t\tItem Number=\"3\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Tres\"\n\t\tItem Number=\"5\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Cinco\"\n\t\tItem Number=\"7\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Siete\"\n\t\tItem Number=\"11\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Once\"\n\t\tItem Number=\"12\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Doce\"\n\t\tItem Number=\"13\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Trece.\"\n",
    ),
    (
        "list3.txt",
        "Text.\n\n 1. Uno\n 1. Dos\n 1. Tres\n 1. Quatro\n\n",
        "Doc\n\tParagraph\n\t\tPlain \"Text.\"\n\tList ForceBlankBefore=true ForceBlankBetween=false\n\t\tItem Number=\"1\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Uno\"\n\t\tItem Number=\"1\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Dos\"\n\t\tItem Number=\"1\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Tres\"\n\t\tItem Number=\"1\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Quatro\"\n",
    ),
    (
        "list4.txt",
        "Text.\n  1. List\n2. Not indented, not a list.\n  3. Another list.\n\n",
        "Doc\n\tParagraph\n\t\tPlain \"Text.\"\n\tList ForceBlankBefore=false ForceBlankBetween=false\n\t\tItem Number=\"1\"\n\t\t\tParagraph\n\t\t\t\tPlain \"List\"\n\tParagraph\n\t\tPlain \"2. Not indented, not a list.\"\n\tList ForceBlankBefore=false ForceBlankBetween=false\n\t\tItem Number=\"3\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Another list.\"\n",
    ),
    (
        "list5.txt",
        "Text.\n\n  1. One\n  999999999999999999999. Big\n  1000000000000000000000. Bigger\n  1000000000000000000001. Biggest\n\n",
        "Doc\n\tParagraph\n\t\tPlain \"Text.\"\n\tList ForceBlankBefore=true ForceBlankBetween=false\n\t\tItem Number=\"1\"\n\t\t\tParagraph\n\t\t\t\tPlain \"One\"\n\t\tItem Number=\"999999999999999999999\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Big\"\n\t\tItem Number=\"1000000000000000000000\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Bigger\"\n\t\tItem Number=\"1000000000000000000001\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Biggest\"\n",
    ),
    (
        "list6.txt",
        "Text.\n - List immediately after.\n - Another.\n\nMore text.\n\n - List after blank line.\n - Another.\n\nEven more text.\n - List immediately after.\n\n - Blank line between items.\n\nYet more text.\n\n - Another list after blank line.\n\n - Blank line between items.\n\nStill more text.\n - One list item.\n\n   Multiple paragraphs.\n",
        "Doc\n\tParagraph\n\t\tPlain \"Text.\"\n\tList ForceBlankBefore=false ForceBlankBetween=false\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"List immediately after.\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Another.\"\n\tParagraph\n\t\tPlain \"More text.\"\n\tList ForceBlankBefore=true ForceBlankBetween=false\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"List after blank line.\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Another.\"\n\tParagraph\n\t\tPlain \"Even more text.\"\n\tList ForceBlankBefore=false ForceBlankBetween=true\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"List immediately after.\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Blank line between items.\"\n\tParagraph\n\t\tPlain \"Yet more text.\"\n\tList ForceBlankBefore=true ForceBlankBetween=true\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Another list after blank line.\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Blank line between items.\"\n\tParagraph\n\t\tPlain \"Still more text.\"\n\tList ForceBlankBefore=false ForceBlankBetween=true\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"One list item.\"\n\t\t\tParagraph\n\t\t\t\tPlain \"Multiple paragraphs.\"\n",
    ),
    (
        "list7.txt",
        "Almost list markers (but not quite):\n\n -\n\n❦\n\n - \n\n❦\n\n - \n\n❦\n\n  \n   \n\n❦\n\n 1! List.\n\n❦\n",
        "Doc\n\tParagraph\n\t\tPlain \"Almost list markers (but not quite):\"\n\tCode\n\t\t\"-\\n\"\n\tParagraph\n\t\tPlain \"❦\"\n\tCode\n\t\t\"- \\n\"\n\tParagraph\n\t\tPlain \"❦\"\n\tCode\n\t\t\"- \\n\"\n\tParagraph\n\t\tPlain \"❦\"\n\tParagraph\n\t\tPlain \"❦\"\n\tCode\n\t\t\"1! List.\\n\"\n\tParagraph\n\t\tPlain \"❦\"\n",
    ),
    (
        "list8.txt",
        "Loose lists.\n  - A\n\n    B\n  - C\n    D\n  - E\n  - F\n",
        "Doc\n\tParagraph\n\t\tPlain \"Loose lists.\"\n\tList ForceBlankBefore=false ForceBlankBetween=true\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"A\"\n\t\t\tParagraph\n\t\t\t\tPlain \"B\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain\n\t\t\t\t\t\"C\\n\"\n\t\t\t\t\t\"D\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"E\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"F\"\n",
    ),
    (
        "list9.txt",
        "Text.\n\n1. Not a list\n2. because it is\n3. unindented.\n\n4. This one\n  is a list\n  because of the indented text.\n5. More wrapped\n  items.\n6. And unwrapped.\n\n7. The blank line stops the heuristic.\n",
        "Doc\n\tParagraph\n\t\tPlain \"Text.\"\n\tParagraph\n\t\tPlain\n\t\t\t\"1. Not a list\\n\"\n\t\t\t\"2. because it is\\n\"\n\t\t\t\"3. unindented.\"\n\tList ForceBlankBefore=true ForceBlankBetween=false\n\t\tItem Number=\"4\"\n\t\t\tParagraph\n\t\t\t\tPlain\n\t\t\t\t\t\"This one\\n\"\n\t\t\t\t\t\"is a list\\n\"\n\t\t\t\t\t\"because of the indented text.\"\n\t\tItem Number=\"5\"\n\t\t\tParagraph\n\t\t\t\tPlain\n\t\t\t\t\t\"More wrapped\\n\"\n\t\t\t\t\t\"items.\"\n\t\tItem Number=\"6\"\n\t\t\tParagraph\n\t\t\t\tPlain \"And unwrapped.\"\n\tParagraph\n\t\tPlain \"7. The blank line stops the heuristic.\"\n",
    ),
    (
        "para.txt",
        "Hello, world.\nThis is a paragraph.\n\n",
        "Doc\n\tParagraph\n\t\tPlain\n\t\t\t\"Hello, world.\\n\"\n\t\t\t\"This is a paragraph.\"\n",
    ),
    (
        "quote.txt",
        "Doubled single quotes like `` and '' turn into Unicode double quotes,\nbut single quotes ` and ' do not.\nMisplaced markdown fences ``` do not either.\n",
        "Doc\n\tParagraph\n\t\tPlain\n\t\t\t\"Doubled single quotes like `` and '' turn into Unicode double quotes,\\n\"\n\t\t\t\"but single quotes ` and ' do not.\\n\"\n\t\t\t\"Misplaced markdown fences ``` do not either.\"\n",
    ),
    (
        "text.txt",
        "Hello, world\n Code block here.\nMore text.\nTight list\n - one\n - two\n - three\nLoose list\n - one\n\n - two\n\n - three\n\n# Heading\n\nMore text.\n",
        "Doc\n\tParagraph\n\t\tPlain \"Hello, world\"\n\tCode\n\t\t\"Code block here.\\n\"\n\tParagraph\n\t\tPlain\n\t\t\t\"More text.\\n\"\n\t\t\t\"Tight list\"\n\tList ForceBlankBefore=false ForceBlankBetween=false\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"one\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"two\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"three\"\n\tParagraph\n\t\tPlain \"Loose list\"\n\tList ForceBlankBefore=false ForceBlankBetween=true\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"one\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"two\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"three\"\n\tHeading\n\t\tPlain \"Heading\"\n\tParagraph\n\t\tPlain \"More text.\"\n",
    ),
    (
        "text2.txt",
        "Package gob manages streams of gobs - binary values exchanged between an\nEncoder (transmitter) and a Decoder (receiver). A typical use is\ntransporting arguments and results of remote procedure calls (RPCs) such as\nthose provided by package \"net/rpc\".\n\nThe implementation compiles a custom codec for each data type in the stream\nand is most efficient when a single Encoder is used to transmit a stream of\nvalues, amortizing the cost of compilation.\n",
        "Doc\n\tParagraph\n\t\tPlain\n\t\t\t\"Package gob manages streams of gobs - binary values exchanged between an\\n\"\n\t\t\t\"Encoder (transmitter) and a Decoder (receiver). A typical use is\\n\"\n\t\t\t\"transporting arguments and results of remote procedure calls (RPCs) such as\\n\"\n\t\t\t\"those provided by package \\\"net/rpc\\\".\"\n\tParagraph\n\t\tPlain\n\t\t\t\"The implementation compiles a custom codec for each data type in the stream\\n\"\n\t\t\t\"and is most efficient when a single Encoder is used to transmit a stream of\\n\"\n\t\t\t\"values, amortizing the cost of compilation.\"\n",
    ),
    (
        "text3.txt",
        "Package gob manages streams of gobs - binary values exchanged between an\nEncoder (transmitter) and a Decoder (receiver). A typical use is\ntransporting arguments and results of remote procedure calls (RPCs) such as\nthose provided by package \"net/rpc\".\n\nThe implementation compiles a custom codec for each data type in the stream\nand is most efficient when a single Encoder is used to transmit a stream of\nvalues, amortizing the cost of compilation.\n",
        "Doc\n\tParagraph\n\t\tPlain\n\t\t\t\"Package gob manages streams of gobs - binary values exchanged between an\\n\"\n\t\t\t\"Encoder (transmitter) and a Decoder (receiver). A typical use is\\n\"\n\t\t\t\"transporting arguments and results of remote procedure calls (RPCs) such as\\n\"\n\t\t\t\"those provided by package \\\"net/rpc\\\".\"\n\tParagraph\n\t\tPlain\n\t\t\t\"The implementation compiles a custom codec for each data type in the stream\\n\"\n\t\t\t\"and is most efficient when a single Encoder is used to transmit a stream of\\n\"\n\t\t\t\"values, amortizing the cost of compilation.\"\n",
    ),
    (
        "text4.txt",
        "Package gob manages streams of gobs - binary values exchanged between an\nEncoder (transmitter) and a Decoder (receiver). A typical use is\ntransporting arguments and results of remote procedure calls (RPCs) such as\nthose provided by package \"net/rpc\".\n\nThe implementation compiles a custom codec for each data type in the stream\nand is most efficient when a single Encoder is used to transmit a stream of\nvalues, amortizing the cost of compilation.\n",
        "Doc\n\tParagraph\n\t\tPlain\n\t\t\t\"Package gob manages streams of gobs - binary values exchanged between an\\n\"\n\t\t\t\"Encoder (transmitter) and a Decoder (receiver). A typical use is\\n\"\n\t\t\t\"transporting arguments and results of remote procedure calls (RPCs) such as\\n\"\n\t\t\t\"those provided by package \\\"net/rpc\\\".\"\n\tParagraph\n\t\tPlain\n\t\t\t\"The implementation compiles a custom codec for each data type in the stream\\n\"\n\t\t\t\"and is most efficient when a single Encoder is used to transmit a stream of\\n\"\n\t\t\t\"values, amortizing the cost of compilation.\"\n",
    ),
    (
        "text5.txt",
        "Package gob manages streams of gobs - binary values exchanged between an\nEncoder (transmitter) and a Decoder (receiver). A typical use is\ntransporting arguments and results of remote procedure calls (RPCs) such as\nthose provided by package \"net/rpc\".\n\nThe implementation compiles a custom codec for each data type in the stream\nand is most efficient when a single Encoder is used to transmit a stream of\nvalues, amortizing the cost of compilation.\n",
        "Doc\n\tParagraph\n\t\tPlain\n\t\t\t\"Package gob manages streams of gobs - binary values exchanged between an\\n\"\n\t\t\t\"Encoder (transmitter) and a Decoder (receiver). A typical use is\\n\"\n\t\t\t\"transporting arguments and results of remote procedure calls (RPCs) such as\\n\"\n\t\t\t\"those provided by package \\\"net/rpc\\\".\"\n\tParagraph\n\t\tPlain\n\t\t\t\"The implementation compiles a custom codec for each data type in the stream\\n\"\n\t\t\t\"and is most efficient when a single Encoder is used to transmit a stream of\\n\"\n\t\t\t\"values, amortizing the cost of compilation.\"\n",
    ),
    (
        "text6.txt",
        "Package gob manages streams of gobs - binary values exchanged between an\nEncoder (transmitter) and a Decoder (receiver). A typical use is\ntransporting arguments and results of remote procedure calls (RPCs) such as\nthose provided by package \"net/rpc\".\n\nThe implementation compiles a custom codec for each data type in the stream\nand is most efficient when a single Encoder is used to transmit a stream of\nvalues, amortizing the cost of compilation.\n",
        "Doc\n\tParagraph\n\t\tPlain\n\t\t\t\"Package gob manages streams of gobs - binary values exchanged between an\\n\"\n\t\t\t\"Encoder (transmitter) and a Decoder (receiver). A typical use is\\n\"\n\t\t\t\"transporting arguments and results of remote procedure calls (RPCs) such as\\n\"\n\t\t\t\"those provided by package \\\"net/rpc\\\".\"\n\tParagraph\n\t\tPlain\n\t\t\t\"The implementation compiles a custom codec for each data type in the stream\\n\"\n\t\t\t\"and is most efficient when a single Encoder is used to transmit a stream of\\n\"\n\t\t\t\"values, amortizing the cost of compilation.\"\n",
    ),
    (
        "text7.txt",
        "Package gob manages streams of gobs - binary values exchanged between an\nEncoder (transmitter) and a Decoder (receiver). A typical use is\ntransporting arguments and results of remote procedure calls (RPCs) such as\nthose provided by package \"net/rpc\".\n\nThe implementation compiles a custom codec for each data type in the stream\nand is most efficient when a single Encoder is used to transmit a stream of\nvalues, amortizing the cost of compilation.\n",
        "Doc\n\tParagraph\n\t\tPlain\n\t\t\t\"Package gob manages streams of gobs - binary values exchanged between an\\n\"\n\t\t\t\"Encoder (transmitter) and a Decoder (receiver). A typical use is\\n\"\n\t\t\t\"transporting arguments and results of remote procedure calls (RPCs) such as\\n\"\n\t\t\t\"those provided by package \\\"net/rpc\\\".\"\n\tParagraph\n\t\tPlain\n\t\t\t\"The implementation compiles a custom codec for each data type in the stream\\n\"\n\t\t\t\"and is most efficient when a single Encoder is used to transmit a stream of\\n\"\n\t\t\t\"values, amortizing the cost of compilation.\"\n",
    ),
    (
        "text8.txt",
        "If the arguments have version suffixes (like @latest or @v1.0.0), \"go install\"\nbuilds packages in module-aware mode, ignoring the go.mod file in the current\ndirectory or any parent directory, if there is one. This is useful for\ninstalling executables without affecting the dependencies of the main module.\nTo eliminate ambiguity about which module versions are used in the build, the\narguments must satisfy the following constraints:\n\n - Arguments must be package paths or package patterns (with \"...\" wildcards).\n They must not be standard packages (like fmt), meta-patterns (std, cmd,\n all), or relative or absolute file paths.\n\n - All arguments must have the same version suffix. Different queries are not\n allowed, even if they refer to the same version.\n\n - All arguments must refer to packages in the same module at the same version.\n\n - Package path arguments must refer to main packages. Pattern arguments\n will only match main packages.\n\n - No module is considered the \"main\" module. If the module containing\n packages named on the command line has a go.mod file, it must not contain\n directives (replace and exclude) that would cause it to be interpreted\n differently than if it were the main module. The module must not require\n a higher version of itself.\n\n - Vendor directories are not used in any module. (Vendor directories are not\n included in the module zip files downloaded by 'go install'.)\n\nIf the arguments don't have version suffixes, \"go install\" may run in\nmodule-aware mode or GOPATH mode, depending on the GO111MODULE environment\nvariable and the presence of a go.mod file. See 'go help modules' for details.\nIf module-aware mode is enabled, \"go install\" runs in the context of the main\nmodule.\n",
        "Doc\n\tParagraph\n\t\tPlain\n\t\t\t\"If the arguments have version suffixes (like @latest or @v1.0.0), \\\"go install\\\"\\n\"\n\t\t\t\"builds packages in module-aware mode, ignoring the go.mod file in the current\\n\"\n\t\t\t\"directory or any parent directory, if there is one. This is useful for\\n\"\n\t\t\t\"installing executables without affecting the dependencies of the main module.\\n\"\n\t\t\t\"To eliminate ambiguity about which module versions are used in the build, the\\n\"\n\t\t\t\"arguments must satisfy the following constraints:\"\n\tList ForceBlankBefore=true ForceBlankBetween=true\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain\n\t\t\t\t\t\"Arguments must be package paths or package patterns (with \\\"...\\\" wildcards).\\n\"\n\t\t\t\t\t\"They must not be standard packages (like fmt), meta-patterns (std, cmd,\\n\"\n\t\t\t\t\t\"all), or relative or absolute file paths.\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain\n\t\t\t\t\t\"All arguments must have the same version suffix. Different queries are not\\n\"\n\t\t\t\t\t\"allowed, even if they refer to the same version.\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain \"All arguments must refer to packages in the same module at the same version.\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain\n\t\t\t\t\t\"Package path arguments must refer to main packages. Pattern arguments\\n\"\n\t\t\t\t\t\"will only match main packages.\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain\n\t\t\t\t\t\"No module is considered the \\\"main\\\" module. If the module containing\\n\"\n\t\t\t\t\t\"packages named on the command line has a go.mod file, it must not contain\\n\"\n\t\t\t\t\t\"directives (replace and exclude) that would cause it to be interpreted\\n\"\n\t\t\t\t\t\"differently than if it were the main module. The module must not require\\n\"\n\t\t\t\t\t\"a higher version of itself.\"\n\t\tItem Number=\"\"\n\t\t\tParagraph\n\t\t\t\tPlain\n\t\t\t\t\t\"Vendor directories are not used in any module. (Vendor directories are not\\n\"\n\t\t\t\t\t\"included in the module zip files downloaded by 'go install'.)\"\n\tParagraph\n\t\tPlain\n\t\t\t\"If the arguments don't have version suffixes, \\\"go install\\\" may run in\\n\"\n\t\t\t\"module-aware mode or GOPATH mode, depending on the GO111MODULE environment\\n\"\n\t\t\t\"variable and the presence of a go.mod file. See 'go help modules' for details.\\n\"\n\t\t\t\"If module-aware mode is enabled, \\\"go install\\\" runs in the context of the main\\n\"\n\t\t\t\"module.\"\n",
    ),
    (
        "text9.txt",
        "Hello, world\n Code block here.\n",
        "Doc\n\tParagraph\n\t\tPlain \"Hello, world\"\n\tCode\n\t\t\"Code block here.\\n\"\n",
    ),
    (
        "words.txt",
        "This is an italicword and a linkedword and Unicöde.\n",
        "Doc\n\tParagraph\n\t\tPlain \"This is an italicword and a linkedword and Unicöde.\"\n",
    ),
];

#[test]
fn parser_matches_all_testdata_dumps() {
    for &(name, input, expected) in CASES {
        let dump = parse_and_dump(input);
        assert_eq!(dump, expected, "mismatch on {name}");
    }
}
