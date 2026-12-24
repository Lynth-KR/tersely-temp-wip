// SPDX-License-Identifier: MIT
//! This module produces the structure of a Markdown file without its prose.
//! `--same-structure` compares this structure.
//!
//! It reads the file with the options of the reader of Markdown files, so both see the same blocks.

use comrak::nodes::{ListType, Node, NodeValue, TableAlignment};

use crate::text::position::LineNumber;

use super::front_matter;
use super::gfm::{blank_prefix, options};

/// Returns the structure of the Markdown `text` without its prose, as the line and the key of each part, in order.
///
/// A key names a block with its depth and its kind, and the text of a code block or of an HTML block.
/// It also names the inline parts that a rewrite of the prose must preserve.
/// These are inline code, inline math, inline HTML, hard line breaks and the targets and titles of links and images.
/// The key of a block ends with its inline parts, sorted, because a rewrite can move them within the block.
/// Plain text, emphasis, the text of a link and soft line breaks are prose, so they are not in the structure.
pub(crate) fn shape(text: &str) -> Vec<(LineNumber, String)> {
    let arena = comrak::Arena::new();
    let front_matter = front_matter::find(text);
    let blanked_text =
        front_matter.as_ref().map_or_else(|| text.to_string(), |matter| blank_prefix(text, matter.end_offset));
    let root = comrak::parse_document(&arena, &blanked_text, &options());
    let mut entries: Vec<(LineNumber, String)> = Vec::new();
    if let Some(front_matter) = &front_matter {
        entries.push((
            LineNumber::FIRST,
            format!("0 FrontMatter {:?}", front_matter::front_matter_without_prose(text, front_matter)),
        ));
    }
    let mut inline_keys: Vec<String> = Vec::new();
    for child in root.children() {
        collect_block_keys(child, 0, &mut entries, &mut inline_keys);
    }
    append_inline_keys(&mut entries, &mut inline_keys);
    entries
}

fn append_inline_keys(entries: &mut [(LineNumber, String)], inline_keys: &mut Vec<String>) {
    if let Some(last) = entries.last_mut()
        && !inline_keys.is_empty()
    {
        inline_keys.sort();
        last.1.push_str(" | ");
        last.1.push_str(&inline_keys.join(" | "));
    }
    inline_keys.clear();
}

fn collect_block_keys(
    node: Node<'_>,
    depth: usize,
    entries: &mut Vec<(LineNumber, String)>,
    inline_keys: &mut Vec<String>,
) {
    let data = node.data.borrow();
    // The line of a fenced code block is the line of its first line of code, which a change of the code touches.
    let is_fenced_with_body =
        matches!(&data.value, NodeValue::CodeBlock(code) if code.fenced && !code.literal.is_empty());
    let number = LineNumber::new((data.sourcepos.start.line + usize::from(is_fenced_with_body)).max(1));
    let Some(name) = block_key(&data.value) else {
        drop(data);
        collect_inline_keys(node, inline_keys);
        return;
    };
    append_inline_keys(entries, inline_keys);
    entries.push((number, format!("{depth} {name}")));
    drop(data);
    for child in node.children() {
        collect_block_keys(child, depth + 1, entries, inline_keys);
    }
}

/// Names a block by its kind and by what a rewrite of the prose must preserve in it.
/// It returns none for an inline node.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the enum belongs to the pinned comrak, so a new variant arrives only with a deliberate update"
)]
fn block_key(value: &NodeValue) -> Option<String> {
    Some(match value {
        NodeValue::BlockQuote => "BlockQuote".to_string(),
        NodeValue::List(list) => {
            format!("List ordered={} tight={}", list.list_type == ListType::Ordered, list.tight)
        }
        NodeValue::Item(_) => "ListItem".to_string(),
        NodeValue::TaskItem(task) => format!("TaskItem checked={}", task.symbol.is_some()),
        NodeValue::CodeBlock(code) if code.fenced => format!("FencedCodeBlock {:?} {:?}", code.info, code.literal),
        NodeValue::CodeBlock(code) => format!("CodeBlock {:?}", code.literal),
        NodeValue::HtmlBlock(html) => format!("HTMLBlock {:?}", html.literal),
        NodeValue::Paragraph => "Paragraph".to_string(),
        NodeValue::Heading(heading) => format!("Heading {}", heading.level),
        NodeValue::ThematicBreak(_) => "ThematicBreak".to_string(),
        NodeValue::Table(table) => {
            let alignments: Vec<&str> = table
                .alignments
                .iter()
                .map(|alignment| match alignment {
                    TableAlignment::None => "none",
                    TableAlignment::Left => "left",
                    TableAlignment::Center => "center",
                    TableAlignment::Right => "right",
                })
                .collect();
            format!("Table {}", alignments.join(","))
        }
        NodeValue::TableRow(row) => format!("TableRow header={}", row.header),
        NodeValue::TableCell => "TableCell".to_string(),
        _ => return None,
    })
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the enum belongs to the pinned comrak, so a new variant arrives only with a deliberate update"
)]
fn collect_inline_keys(node: Node<'_>, inline_keys: &mut Vec<String>) {
    let value = node.data.borrow().value.clone();
    match value {
        NodeValue::LineBreak => inline_keys.push("hard break".to_string()),
        NodeValue::Code(code) => inline_keys.push(format!("CodeSpan {:?}", code.literal)),
        NodeValue::Math(math) => inline_keys.push(format!("InlineMath {:?}", math.literal)),
        NodeValue::Link(link) => inline_keys.push(format!("Link {:?} {:?}", link.url, link.title)),
        NodeValue::Image(link) => inline_keys.push(format!("Image {:?} {:?}", link.url, link.title)),
        NodeValue::HtmlInline(html) => inline_keys.push(format!("RawHTML {html:?}")),
        _ => {}
    }
    for child in node.children() {
        collect_inline_keys(child, inline_keys);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has_same_shape(left: &str, right: &str) -> bool {
        shape(left) == shape(right)
    }

    #[test]
    fn the_structure_ignores_prose_and_retains_the_parts_that_a_rewrite_must_retain() {
        let base = "# Title\n\nA **bold** claim with `code` and a [link](http://a.b).\n";
        assert!(has_same_shape(base, "# Title\n\nSee [the page](http://a.b) for `code`, a plain claim.\n"));
        assert!(!has_same_shape(base, "## Title\n\nA **bold** claim with `code` and a [link](http://a.b).\n"));
        assert!(!has_same_shape(base, "# Title\n\nA **bold** claim with `cod` and a [link](http://a.b).\n"));
        assert!(!has_same_shape(base, "# Title\n\nA **bold** claim with `code` and a [link](http://c.d).\n"));
        assert!(!has_same_shape("one\ntwo\n", "one  \ntwo\n"));
        assert!(!has_same_shape("- a\n- b\n", "1. a\n2. b\n"));
        assert!(!has_same_shape("- a\n- b\n", "- a\n\n- b\n"));
        assert!(!has_same_shape("```rs\nx\n```\n", "```rs\ny\n```\n"));
        assert!(!has_same_shape("| a |\n|---|\n| b |\n", "| a |\n|:--|\n| b |\n"));
    }

    #[test]
    fn the_structure_names_the_line_of_each_block() {
        let entries = shape("# T\n\ntext\n\n- a\n");
        let numbers: Vec<usize> = entries.iter().map(|(number, _)| number.get()).collect();
        assert_eq!(numbers, [1, 3, 5, 5, 5]);
    }

    #[test]
    fn a_front_matter_value_is_prose_and_its_key_is_structure() {
        assert!(has_same_shape("---\ntitle: One\n---\ntext\n", "---\ntitle: Two\n---\ntext\n"));
        assert!(!has_same_shape("---\ntitle: One\n---\ntext\n", "---\nname: One\n---\ntext\n"));
    }
}
