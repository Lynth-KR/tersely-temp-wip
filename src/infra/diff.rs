// SPDX-License-Identifier: MIT
//! This module diffs the lines and the tokens of two texts, by the algorithm that the user picks.

use std::hash::Hash;

use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use similar::{Algorithm, DiffTag, capture_diff_slices};

use crate::text::position::LineNumber;

/// This is the algorithm of the diffs of Tersely, with the names that git assigns to its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum DiffAlgorithm {
    /// Myers with the cost bound of git, which ensures that a diff of many changed lines is fast.
    #[default]
    Myers,
    /// Myers without the bound, which finds the smallest set of changes and runs slowly when many lines change.
    Minimal,
    /// Patience, which anchors the diff on lines that occur once.
    Patience,
    /// Histogram, which anchors the diff on the least frequent lines.
    Histogram,
}

impl DiffAlgorithm {
    /// Returns the algorithm of `similar` for this name, which is the one place that names them.
    /// The bound of Myers depends on the size of the input and never on the time, so the result is deterministic.
    pub(crate) fn similar_algorithm(self) -> Algorithm {
        match self {
            Self::Myers => Algorithm::Myers,
            Self::Minimal => Algorithm::RawMyers,
            Self::Patience => Algorithm::Patience,
            Self::Histogram => Algorithm::Histogram,
        }
    }
}

/// Returns, for each change from `old` to `new`, the number of its line in `new`.
/// `algorithm` finds the changes.
pub(crate) fn changed_line_numbers<T: Eq + Hash + Ord>(
    old: &[(LineNumber, T)],
    new: &[(LineNumber, T)],
    algorithm: DiffAlgorithm,
) -> Vec<LineNumber> {
    let old_tokens: Vec<&T> = old.iter().map(|(_, token)| token).collect();
    let new_tokens: Vec<&T> = new.iter().map(|(_, token)| token).collect();
    capture_diff_slices(algorithm.similar_algorithm(), &old_tokens, &new_tokens)
        .into_iter()
        .filter(|op| op.tag() != DiffTag::Equal)
        // A change after the last token of `new` deletes the end of the text, so it belongs to the last line.
        .map(|op| new.get(op.new_range().start).or(new.last()).map_or(LineNumber::FIRST, |&(number, _)| number))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line_numbers(numbers: &[usize]) -> Vec<LineNumber> {
        numbers.iter().map(|&number| LineNumber::new(number)).collect()
    }

    /// Numbers each character of `spec` as a line, so that the text of a line is its character.
    fn numbered(spec: &str) -> Vec<(LineNumber, char)> {
        spec.chars().enumerate().map(|(index, ch)| (LineNumber::of_index(index), ch)).collect()
    }

    #[test]
    fn changed_line_numbers_name_the_new_line_of_each_edit() {
        let old = [(LineNumber::new(1), "a"), (LineNumber::new(2), "b"), (LineNumber::new(3), "c")];
        let myers = DiffAlgorithm::Myers;
        assert_eq!(changed_line_numbers(&old, &old, myers), Vec::<LineNumber>::new());
        assert_eq!(
            changed_line_numbers(
                &old,
                &[(LineNumber::new(1), "a"), (LineNumber::new(2), "x"), (LineNumber::new(3), "c")],
                myers
            ),
            line_numbers(&[2])
        );
        assert_eq!(
            changed_line_numbers(
                &old,
                &[(LineNumber::new(1), "a"), (LineNumber::new(2), "c"), (LineNumber::new(5), "d")],
                myers
            ),
            line_numbers(&[2, 5])
        );
        assert_eq!(changed_line_numbers(&old, &[], myers), line_numbers(&[1]));
    }

    #[test]
    fn myers_patience_and_histogram_diff_the_same_input_differently() {
        let old = numbered("0210311");
        let new = numbered("320221");
        assert_eq!(changed_line_numbers(&old, &new, DiffAlgorithm::Myers), line_numbers(&[1, 3, 4]));
        assert_eq!(changed_line_numbers(&old, &new, DiffAlgorithm::Patience), line_numbers(&[1, 2]));
        assert_eq!(changed_line_numbers(&old, &new, DiffAlgorithm::Histogram), line_numbers(&[1, 5]));
    }

    #[test]
    fn minimal_and_myers_diff_a_large_input_differently() {
        let mut seed: u64 = 5;
        let mut next = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            usize::try_from(seed >> 33).unwrap_or(0)
        };
        let old: Vec<(LineNumber, usize)> = (1..=1200).map(|number| (LineNumber::new(number), next() % 300)).collect();
        let new: Vec<(LineNumber, usize)> = (1..=1200).map(|number| (LineNumber::new(number), next() % 300)).collect();
        assert_ne!(
            changed_line_numbers(&old, &new, DiffAlgorithm::Minimal),
            changed_line_numbers(&old, &new, DiffAlgorithm::Myers)
        );
    }

    #[test]
    fn the_default_algorithm_is_myers() {
        assert_eq!(DiffAlgorithm::default(), DiffAlgorithm::Myers);
    }
}
