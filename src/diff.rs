// SPDX-License-Identifier: MIT
//! Diffs the lines and the tokens of two texts, by the algorithm that the user picks.

use std::hash::Hash;

use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use similar::{Algorithm, DiffTag, capture_diff_slices};

/// The algorithm of the diffs of Tersely, with the names that git gives its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum DiffAlgorithm {
    /// Myers with the cost bound of git, which keeps a diff of many changed lines fast.
    #[default]
    Myers,
    /// Myers without the bound, which finds the smallest set of changes and takes long when many lines change.
    Minimal,
    /// Patience, which anchors the diff on lines that occur once.
    Patience,
    /// Histogram, which anchors the diff on the least frequent lines.
    Histogram,
}

impl DiffAlgorithm {
    /// Returns the algorithm of `similar` for this name, which is the one place that names them.
    /// The bound of Myers depends on the size of the input and never on the time, so every run gives the same result.
    pub(crate) fn algorithm(self) -> Algorithm {
        match self {
            Self::Myers => Algorithm::Myers,
            Self::Minimal => Algorithm::RawMyers,
            Self::Patience => Algorithm::Patience,
            Self::Histogram => Algorithm::Histogram,
        }
    }
}

/// Returns the 1-based new line number of each non-equal opcode between `old` and `new`, diffed by `algorithm`.
pub(crate) fn differences<T: Eq + Hash + Ord>(
    old: &[(usize, T)],
    new: &[(usize, T)],
    algorithm: DiffAlgorithm,
) -> Vec<usize> {
    let old_vals: Vec<&T> = old.iter().map(|(_, token)| token).collect();
    let new_vals: Vec<&T> = new.iter().map(|(_, token)| token).collect();
    capture_diff_slices(algorithm.algorithm(), &old_vals, &new_vals)
        .into_iter()
        .filter(|op| op.tag() != DiffTag::Equal)
        .map(|op| if new.is_empty() { 1 } else { new[op.new_range().start.min(new.len() - 1)].0 })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers each character of `spec` as a line, so that the text of a line is its character.
    fn numbered(spec: &str) -> Vec<(usize, char)> {
        spec.chars().enumerate().map(|(index, ch)| (index + 1, ch)).collect()
    }

    #[test]
    fn differences_give_the_new_line_of_each_edit() {
        let old = [(1, "a"), (2, "b"), (3, "c")];
        let myers = DiffAlgorithm::Myers;
        assert_eq!(differences(&old, &old, myers), Vec::<usize>::new());
        assert_eq!(differences(&old, &[(1, "a"), (2, "x"), (3, "c")], myers), vec![2]);
        assert_eq!(differences(&old, &[(1, "a"), (2, "c"), (5, "d")], myers), vec![2, 5]);
        assert_eq!(differences(&old, &[], myers), vec![1]);
    }

    #[test]
    fn each_algorithm_name_diffs_the_same_input_in_its_own_way() {
        let old = numbered("0210311");
        let new = numbered("320221");
        assert_eq!(differences(&old, &new, DiffAlgorithm::Myers), [1, 3, 4]);
        assert_eq!(differences(&old, &new, DiffAlgorithm::Patience), [1, 2]);
        assert_eq!(differences(&old, &new, DiffAlgorithm::Histogram), [1, 5]);
    }

    #[test]
    fn minimal_and_myers_diff_a_large_input_differently() {
        let mut seed: u64 = 5;
        let mut next = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            usize::try_from(seed >> 33).unwrap_or(0)
        };
        let old: Vec<(usize, usize)> = (1..=1200).map(|line| (line, next() % 300)).collect();
        let new: Vec<(usize, usize)> = (1..=1200).map(|line| (line, next() % 300)).collect();
        assert_ne!(differences(&old, &new, DiffAlgorithm::Minimal), differences(&old, &new, DiffAlgorithm::Myers));
    }

    #[test]
    fn the_default_algorithm_is_myers() {
        assert_eq!(DiffAlgorithm::default(), DiffAlgorithm::Myers);
    }
}
