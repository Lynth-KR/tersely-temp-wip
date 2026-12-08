// SPDX-License-Identifier: MIT
//! Diffs the lines and the tokens of two texts with one algorithm.

use std::hash::Hash;

use similar::{Algorithm, DiffTag, capture_diff_slices};

/// The algorithm of every diff of Tersely.
/// It is Myers with the cost bound of git.
/// The bound depends on the size of the input, never on the time, so every run gives the same result.
pub(crate) const DIFF_ALGORITHM: Algorithm = Algorithm::Myers;

/// Returns the 1-based new line number of each non-equal opcode between `old` and `new`.
pub(crate) fn differences<T: Eq + Hash + Ord>(old: &[(usize, T)], new: &[(usize, T)]) -> Vec<usize> {
    let old_vals: Vec<&T> = old.iter().map(|(_, token)| token).collect();
    let new_vals: Vec<&T> = new.iter().map(|(_, token)| token).collect();
    capture_diff_slices(DIFF_ALGORITHM, &old_vals, &new_vals)
        .into_iter()
        .filter(|op| op.tag() != DiffTag::Equal)
        .map(|op| if new.is_empty() { 1 } else { new[op.new_range().start.min(new.len() - 1)].0 })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn differences_give_the_new_line_of_each_edit() {
        let old = [(1, "a"), (2, "b"), (3, "c")];
        assert_eq!(differences(&old, &old), Vec::<usize>::new());
        assert_eq!(differences(&old, &[(1, "a"), (2, "x"), (3, "c")]), vec![2]);
        assert_eq!(differences(&old, &[(1, "a"), (2, "c"), (5, "d")]), vec![2, 5]);
        assert_eq!(differences(&old, &[]), vec![1]);
    }
}
