// SPDX-License-Identifier: MIT

use std::collections::{BTreeMap, BTreeSet};

use rayon::prelude::*;

use crate::parse::ir::blocks::{Block, BlockLead};
use crate::parse::ir::map::places_on_line;
use crate::parse::markdown::{Source, gfm};
use crate::text::position::{ByteInLine, LineNumber};

/// Returns the source of `lines`, where each line starts at the byte `line_offset` of its source line.
fn source_at(lines: &[&str], line_offset: usize) -> Source {
    let mut source = Source::default();
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            source.text.push('\n');
            source.places.push(None);
        }
        source.text.push_str(line);
        source.places.extend(places_on_line(LineNumber::of_index(index), line, ByteInLine::new(line_offset)));
    }
    source
}

/// Reads the source of `source_at` as GFM and returns the lead of each block.
fn leads_at(lines: &[&str], line_offset: usize) -> Vec<BlockLead> {
    let blocks = gfm::blocks(&source_at(lines, line_offset)).unwrap_or_default().blocks;
    blocks.into_iter().map(|block| BlockLead::clone(&block.lead)).collect()
}

/// Returns the content of each line of each block of `lines`.
fn contents_of<'a>(lines: &[&'a str]) -> Vec<Vec<&'a str>> {
    leads_at(lines, 0)
        .into_iter()
        .map(|lead| lead.content_starts.iter().map(|(number, start)| &lines[number.index()][start.get()..]).collect())
        .collect()
}

#[test]
fn the_text_of_a_line_starts_before_the_rest_of_an_inline_node_that_the_line_before_opens() {
    assert_eq!(
        contents_of(&["> See [the page", "> ](https://e.com) now."]),
        [["See [the page", "](https://e.com) now."]]
    );
    assert_eq!(contents_of(&["> See <a", "> href=\"u\">page</a> now."]), [["See <a", "href=\"u\">page</a> now."]]);
    assert_eq!(contents_of(&["> See `one", "> two` now."]), [["See `one", "two` now."]]);
}

#[test]
fn the_text_starts_after_the_marker_of_each_container() {
    for first_line in [
        "- One",
        "+ One",
        "12) One",
        "- [x] One",
        "- > One",
        "> 1. One",
        "> > One",
        ">One",
        "-\tOne",
        "[^1]: One",
        "## One",
        "   One",
    ] {
        assert_eq!(contents_of(&[first_line]), [["One"]], "{first_line}");
    }
}

#[test]
fn a_lazy_line_has_no_marker_and_a_marker_that_continues_no_container_is_text() {
    assert_eq!(contents_of(&["> > One", "> two", "three"]), [["One", "two", "three"]]);
    // The indent of four columns after the block quote prevents a second block quote.
    assert_eq!(contents_of(&["> One", ">     > two"]), [["One", "> two"]]);
    assert_eq!(contents_of(&["One", "    > two"]), [["One", "> two"]]);
    assert_eq!(contents_of(&["- > One", "  > two", "      > three"]), [["One", "two", "> three"]]);
}

#[test]
fn the_later_paragraphs_of_a_container_start_after_its_indent_or_its_marker() {
    assert_eq!(contents_of(&["1. One", "", "   > Two", "   > three"])[1], ["Two", "three"]);
    assert_eq!(contents_of(&["> [!NOTE]", "> One", "> two"]), [["One", "two"]]);
    assert_eq!(contents_of(&["[^1]: One", "", "    Two"])[1], ["Two"]);
}

#[test]
fn each_start_is_an_offset_in_the_source_line() {
    let leads = leads_at(&["- One", "  two"], 3);
    let starts: Vec<(usize, usize)> =
        leads[0].content_starts.iter().map(|(number, start)| (number.get(), start.get())).collect();
    assert_eq!((leads[0].start.get(), starts), (3, vec![(1, 5), (2, 5)]));
}

/// Returns the sequences of at most `max_len` items of `items`.
fn sequences_of<'a>(items: &[&'a str], max_len: usize) -> Vec<Vec<&'a str>> {
    let mut sequences = vec![Vec::new()];
    let mut previous_sequences = sequences.clone();
    for _ in 0..max_len {
        previous_sequences = previous_sequences
            .iter()
            .flat_map(|sequence| items.iter().map(move |item| [sequence.as_slice(), &[*item]].concat()))
            .collect();
        sequences.extend(previous_sequences.iter().cloned());
    }
    sequences
}

/// Returns the first byte of the text of each source line of `block`, as `comrak` reports it.
/// A line of plain words opens with text, so its first byte is the start of its content.
fn first_bytes_of_lines(block: &Block) -> BTreeMap<LineNumber, ByteInLine> {
    let mut first_bytes = BTreeMap::new();
    for place in block.runs.iter().flat_map(|run| run.places.iter().copied().flatten()) {
        let first_byte = first_bytes.entry(place.line).or_insert(place.offset);
        *first_byte = place.offset.min(*first_byte);
    }
    first_bytes
}

#[test]
fn each_combination_of_containers_starts_the_text_where_comrak_starts_it() {
    let first_markers = [">", "> ", ">\t", "- ", "-   ", "-\t", "-     ", "12. ", "[^1]:  ", " ", "\t"];
    let later_markers = [">", "> ", "  ", "    ", "\t"];
    let later_leads: BTreeSet<String> =
        sequences_of(&later_markers, 3).iter().map(|markers| markers.concat()).collect();
    sequences_of(&first_markers, 3).par_iter().for_each(|markers| {
        let first_line = format!("{}one", markers.concat());
        for later_lead in &later_leads {
            let lines = [first_line.as_str(), &format!("{later_lead}two")];
            for block in gfm::blocks(&source_at(&lines, 0)).unwrap_or_default().blocks {
                assert_eq!(block.lead.content_starts, first_bytes_of_lines(&block), "{lines:?}");
            }
        }
    });
}

#[test]
fn the_text_starts_after_a_byte_order_mark() {
    for first_line in ["\u{feff}- One", "\u{feff}> One", "\u{feff}One"] {
        assert_eq!(contents_of(&[first_line]), [["One"]], "{first_line}");
    }
    // Only the first character of a text can be a byte order mark.
    assert_eq!(contents_of(&["- One", "", "\u{feff}- Two"])[1], ["\u{feff}- Two"]);
}
