// SPDX-License-Identifier: MIT
//! Writes a `ProseMap` as one line of JSON, the format that `proseloot dump` prints.
//!
//! A line holds the path of one file and its units:
//! `{"path": ..., "units": [{"scope": ..., "level": ..., "text": ..., "sentences": ..., "places": ...}]}`.
//! `scope` is `paragraph`, `heading`, `list-item`, `quote`, `table-header`, `table-cell`, `alt-text` or `front-matter`.
//! Only a heading has `level`, from 1 to 6.
//! `text` is the prose of the unit, with each byte of inline code as `*`.
//! `sentences` holds the byte span `[start, end]` of each sentence in `text`.
//! `places` holds runs `[start, end, line, offset]`.
//! Let `c` be the first byte of the character that holds byte `i` of `text`.
//! A byte `i` in `start..end` comes from the 1-based `line`, at the byte `offset + max(c, start) - start` of that line.
//! A byte in no run has no source place, such as a space that joins two lines.

use std::num::NonZeroU32;

use serde_json::{Value, json};

use crate::document::{Place, ProseMap, Scope, Unit};

/// Returns the line of JSON that holds `map`, the prose of the file at `path`.
#[must_use]
pub fn prosemap_json(path: &str, map: &ProseMap) -> String {
    let units: Vec<Value> = map.units.iter().map(unit_json).collect();
    json!({ "path": path, "units": units }).to_string()
}

fn unit_json(unit: &Unit) -> Value {
    let (scope, level) = match unit.scope {
        Scope::Paragraph => ("paragraph", None),
        Scope::Heading(level) => ("heading", Some(level)),
        Scope::ListItem => ("list-item", None),
        Scope::Quote => ("quote", None),
        Scope::TableHeader => ("table-header", None),
        Scope::TableCell => ("table-cell", None),
        Scope::AltText => ("alt-text", None),
        Scope::FrontMatter => ("front-matter", None),
    };
    let sentences: Vec<[usize; 2]> = unit.sentences.iter().map(|span| [span.start, span.end]).collect();
    let mut value = json!({
        "scope": scope,
        "text": unit.text,
        "sentences": sentences,
        "places": place_runs(&unit.text, unit.places()),
    });
    if let (Some(level), Some(object)) = (level, value.as_object_mut()) {
        object.insert("level".to_string(), json!(level));
    }
    value
}

/// Returns the first byte of the character that holds each byte of `text`.
fn char_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0; text.len()];
    for (start, ch) in text.char_indices() {
        starts[start..start + ch.len_utf8()].fill(start);
    }
    starts
}

/// Returns the line and the byte offset in that line that `run` gives to a byte whose character starts at `char_start`.
fn place_in_run(run: &[usize; 4], char_start: usize) -> (usize, usize) {
    (run[2], run[3] + char_start.max(run[0]) - run[0])
}

/// Returns the runs `[start, end, line, offset]` that give each byte of `text` its place in `places`.
/// A run grows while it gives the next byte exactly its place, so `places_from_runs` returns `places` again.
#[must_use]
pub fn place_runs(text: &str, places: &[Option<Place>]) -> Vec<[usize; 4]> {
    let starts = char_starts(text);
    let mut runs: Vec<[usize; 4]> = Vec::new();
    let mut open = false;
    for (index, place) in places.iter().enumerate() {
        let Some(place) = place else {
            open = false;
            continue;
        };
        if open
            && let Some(run) = runs.last_mut()
            && place_in_run(run, starts[index]) == (place.line(), place.offset())
        {
            run[1] = index + 1;
            continue;
        }
        runs.push([index, index + 1, place.line(), place.offset()]);
        open = true;
    }
    runs
}

/// Returns the place of each byte of `text` that `runs` give, as `place_runs` wrote them.
/// A run outside `text`, or with a line of 0 or a place past `u32::MAX`, gives no places.
#[must_use]
pub fn places_from_runs(text: &str, runs: &[[usize; 4]]) -> Vec<Option<Place>> {
    let starts = char_starts(text);
    let mut places = vec![None; text.len()];
    for run in runs {
        let Some(line) = u32::try_from(run[2]).ok().and_then(NonZeroU32::new) else {
            continue;
        };
        for index in run[0]..run[1].min(text.len()) {
            let (_, offset) = place_in_run(run, starts[index]);
            if let Ok(offset) = u32::try_from(offset) {
                places[index] = Some(Place::new(line, offset));
            }
        }
    }
    places
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Span;

    /// Returns the place at `line` and `offset`, or `None` for line 0.
    fn at(line: u32, offset: u32) -> Option<Place> {
        NonZeroU32::new(line).map(|line| Place::new(line, offset))
    }

    #[test]
    fn a_line_of_text_is_one_run() {
        let places: Vec<_> = (0..5).map(|i| at(3, 4 + i)).collect();
        assert_eq!(place_runs("Alpha", &places), [[0, 5, 3, 4]]);
    }

    #[test]
    fn each_byte_of_a_character_keeps_the_place_of_the_character() {
        // `é` takes two bytes, and both hold the place of the character.
        let text = "café.";
        let places = vec![at(1, 2), at(1, 3), at(1, 4), at(1, 5), at(1, 5), at(1, 7)];
        let runs = place_runs(text, &places);
        assert_eq!(runs, [[0, 6, 1, 2]]);
        assert_eq!(places_from_runs(text, &runs), places);
    }

    #[test]
    fn a_byte_without_a_place_and_a_jump_end_a_run() {
        let text = "ab cd";
        let places = vec![at(1, 4), at(1, 5), None, at(2, 8), at(2, 9)];
        let runs = place_runs(text, &places);
        assert_eq!(runs, [[0, 2, 1, 4], [3, 5, 2, 8]]);
        assert_eq!(places_from_runs(text, &runs), places);
    }

    #[test]
    fn a_place_that_breaks_inside_a_character_still_round_trips() {
        let text = "é";
        let places = vec![at(1, 0), at(4, 9)];
        assert_eq!(places_from_runs(text, &place_runs(text, &places)), places);
    }

    #[test]
    fn the_places_of_each_unit_of_the_files_of_this_crate_round_trip() -> Result<(), Box<dyn std::error::Error>> {
        let options = crate::ReadOptions {
            doc_style: crate::DocStyle::default(),
            block_patterns: &[],
            token_patterns: &[],
            tags: &crate::Tags::default(),
            directive_prefixes: &[],
        };
        let mut pending = vec![std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")];
        let mut units = 0;
        while let Some(dir) = pending.pop() {
            for entry in std::fs::read_dir(dir)? {
                let path = entry?.path();
                if path.is_dir() {
                    pending.push(path);
                    continue;
                }
                let kind = path.to_string_lossy().into_owned();
                let text = std::fs::read_to_string(&path)?;
                let Some(read) = crate::read_code(&kind, &text, &options) else {
                    continue;
                };
                let map = crate::read_segments(crate::comment_format(), &read.classified.segments);
                for unit in &map.units {
                    let runs = place_runs(&unit.text, unit.places());
                    assert_eq!(places_from_runs(&unit.text, &runs), unit.places(), "{kind}: {}", unit.text);
                    units += 1;
                }
            }
        }
        assert!(units > 1000, "only {units} units");
        Ok(())
    }

    #[test]
    fn a_heading_has_its_level_and_a_paragraph_has_none() -> Result<(), Box<dyn std::error::Error>> {
        let map = ProseMap {
            units: vec![
                Unit::new(Scope::Heading(2), "Use".to_string(), vec![at(1, 3); 3], vec![Span::new(0, 3)]),
                Unit::new(Scope::Paragraph, "Go.".to_string(), vec![at(3, 0); 3], vec![Span::new(0, 3)]),
            ],
            ..ProseMap::default()
        };
        let value: Value = serde_json::from_str(&prosemap_json("a.md", &map))?;
        assert_eq!(value["path"], "a.md");
        assert_eq!(value["units"][0]["scope"], "heading");
        assert_eq!(value["units"][0]["level"], 2);
        assert_eq!(value["units"][1]["scope"], "paragraph");
        assert!(value["units"][1].get("level").is_none());
        assert_eq!(value["units"][1]["sentences"], json!([[0, 3]]));
        Ok(())
    }
}
