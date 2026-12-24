// SPDX-License-Identifier: MIT
//! A reader hides an inline tag, a link or a variable of its format from the parser of Markdown or HTML.
//! In the place of each, it writes one character, the placeholder.
//! After the parser reads the text, the bytes that the author wrote return to that place.
//!
//! A parser reads a text without the hidden part as another structure.
//! A line that is empty without the part splits a paragraph.
//! An element that is empty without the part, such as `<li>` in `<li>{@code x}</li>`, produces no block.
//! The blanks and the line feeds around the part merge or vanish.
//! So the placeholder preserves the structure that the author wrote.
//!
//! The reader of Javadoc once sent only the bytes between the tags to the parser.
//! It then found each tag again in the blocks.
//! That approach needed several hundred lines of code to rebuild what the placeholder preserves.
//! That approach still read the structure of some units of the JDK sources differently.

use super::Source;
use crate::parse::ir::blocks::{Kind, Run, push};
use crate::parse::ir::map::Place;

/// This character replaces a hidden part in the text that a parser reads.
/// JEP 467 uses it for the same purpose.
/// Neither Markdown nor HTML assigns it a meaning.
const PLACEHOLDER: char = '\u{fffc}';

/// Adds a placeholder to `source` for a part whose first byte has the place `place`.
pub(crate) fn push_placeholder(source: &mut Source, place: Option<Place>) {
    source.text.push(PLACEHOLDER);
    source.places.extend([place; PLACEHOLDER.len_utf8()]);
}

/// Returns `runs`, which a parser read, with the runs of the hidden part in place of each placeholder.
/// `hidden_runs` receives the place of a placeholder and the kind of the run that contains it.
/// `hidden_runs` returns `None` for a U+FFFC that the author wrote, which stays.
/// A placeholder with no place disappears.
///
/// The prose of a part inside code, such as a code span, `<code>` or the name of a link, is code.
/// The markup and the breaks of that part stay.
pub(crate) fn fill_placeholders(
    runs: Vec<Run>,
    mut hidden_runs: impl FnMut(Place, Kind) -> Option<Vec<Run>>,
) -> Vec<Run> {
    let mut filled_runs = Vec::new();
    for run in runs {
        // `push` adds text that is not literal, so a run without a placeholder passes whole to retain `is_literal`.
        if !run.text.contains(PLACEHOLDER) {
            append_run(&mut filled_runs, run);
            continue;
        }
        for (offset, ch) in run.text.char_indices() {
            let place = run.places[offset];
            if ch != PLACEHOLDER {
                push(&mut filled_runs, run.kind, ch, place);
                continue;
            }
            let Some(place) = place else { continue };
            let Some(part_runs) = hidden_runs(place, run.kind) else {
                push(&mut filled_runs, run.kind, ch, Some(place));
                continue;
            };
            for mut part_run in part_runs {
                if run.kind == Kind::Masked && part_run.kind == Kind::Prose {
                    part_run.kind = Kind::Masked;
                    // `is_literal` describes prose, and code that has it does not join the code around it.
                    part_run.is_literal = false;
                }
                append_run(&mut filled_runs, part_run);
            }
        }
    }
    filled_runs
}

/// Adds `run` to the last run of `runs` when that run accepts it, and as a new run otherwise.
fn append_run(runs: &mut Vec<Run>, run: Run) {
    match runs.last_mut() {
        Some(last_run) if last_run.accepts(run.kind, run.is_literal) => {
            last_run.text.push_str(&run.text);
            last_run.places.extend(run.places);
        }
        _ => runs.push(run),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::ir::map::places_on_line;
    use crate::text::position::{ByteInLine, LineNumber};

    /// Returns a run of `kind` whose text starts at the byte `start` of the first line.
    fn run_at(start: usize, kind: Kind, text: &str) -> Run {
        Run::new(kind, text.to_string(), places_on_line(LineNumber::FIRST, text, ByteInLine::new(start)))
    }

    /// Returns the run of `kind` that a parser reads from `before`, a placeholder at the byte 10 of the line, and
    /// `after`.
    fn run_with_placeholder(kind: Kind, before: &str, after: &str) -> Run {
        let mut source = Source { text: before.to_string(), places: run_at(0, kind, before).places };
        push_placeholder(&mut source, Some(Place::new(LineNumber::FIRST, ByteInLine::new(10))));
        source.text.push_str(after);
        source.places.extend(run_at(20, kind, after).places);
        Run::new(kind, source.text, source.places)
    }

    #[test]
    fn the_runs_of_a_part_replace_its_placeholder_with_their_kinds_and_places() {
        let part_runs = vec![run_at(10, Kind::Dropped, "{@x "), run_at(14, Kind::Prose, "a")];
        assert_eq!(
            fill_placeholders(vec![run_with_placeholder(Kind::Prose, "b ", " c")], |place, outer_kind| {
                assert_eq!((place.offset, outer_kind), (ByteInLine::new(10), Kind::Prose));
                Some(part_runs.clone())
            }),
            [
                run_at(0, Kind::Prose, "b "),
                run_at(10, Kind::Dropped, "{@x "),
                Run::new(
                    Kind::Prose,
                    "a c".to_string(),
                    [run_at(14, Kind::Prose, "a").places, run_at(20, Kind::Prose, " c").places].concat()
                ),
            ]
        );
    }

    #[test]
    fn the_prose_of_a_part_in_code_is_code_and_its_markup_and_breaks_stay() {
        let part_runs =
            vec![run_at(10, Kind::Dropped, "{"), run_at(11, Kind::Prose, "a"), Run::soft_break(), Run::soft_break()];
        let kinds: Vec<(Kind, String)> =
            fill_placeholders(vec![run_with_placeholder(Kind::Masked, "b", "c")], |_, _| Some(part_runs.clone()))
                .into_iter()
                .map(|run| (run.kind, run.text))
                .collect();
        let soft_break = Run::soft_break();
        assert_eq!(
            kinds,
            [
                (Kind::Masked, "b".to_string()),
                (Kind::Dropped, "{".to_string()),
                (Kind::Masked, "a".to_string()),
                (soft_break.kind, soft_break.text.clone()),
                (soft_break.kind, soft_break.text),
                (Kind::Masked, "c".to_string()),
            ]
        );
    }

    #[test]
    fn a_literal_run_without_a_placeholder_remains_literal() {
        let literal_run = Run { is_literal: true, ..run_at(0, Kind::Prose, "a b") };
        assert_eq!(fill_placeholders(vec![literal_run.clone()], |_, _| None), [literal_run]);
    }

    #[test]
    fn literal_prose_of_a_part_in_code_joins_the_code_around_it() {
        let part_runs = vec![Run { is_literal: true, ..run_at(10, Kind::Prose, "a") }];
        let runs =
            fill_placeholders(vec![run_with_placeholder(Kind::Masked, "b", "c")], |_, _| Some(part_runs.clone()));
        let run_contents: Vec<_> = runs.iter().map(|run| (run.kind, run.text.as_str(), run.is_literal)).collect();
        assert_eq!(run_contents, [(Kind::Masked, "bac", false)]);
    }

    #[test]
    fn a_placeholder_with_no_place_disappears_and_a_character_of_the_author_stays() {
        let written_run = run_at(0, Kind::Prose, "a\u{fffc}b");
        assert_eq!(fill_placeholders(vec![written_run.clone()], |_, _| None), [written_run]);
        let mut source = Source::default();
        push_placeholder(&mut source, None);
        let placeless_run = Run::new(Kind::Prose, source.text, source.places);
        assert_eq!(fill_placeholders(vec![placeless_run], |_, _| Some(vec![Run::soft_break()])), []);
    }
}
