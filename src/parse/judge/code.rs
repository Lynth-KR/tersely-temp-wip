// SPDX-License-Identifier: MIT
//! This module finds the rows of a plain comment that contain code.
//! It finds those rows by a logistic score of their features.
//!
//! The first stage scores a row by its own features.
//! The second stage also reads the first scores of the rows around it, because code occurs in runs.
//! A line such as `}` is code only between lines of code.
//! `weights.rs` contains the weights, which the test `judge::fit` fits on the labeled lines of `tests/judge`.

use super::scan::{FEATURES, Features, RowScan, count_as_f64};
use super::weights::{STAGE1, STAGE2, THRESHOLD};

/// `MAX_RUN_MEAN_ROWS` is the number of rows from the start of a run whose first scores the mean of the run includes.
/// Without the cap, the cross-validation of `judge::fit` reports the same fewest wrong judgments.
/// In 85 open-source projects, 24 reports in runs longer than 40 rows then move, mostly by one row.
pub(super) const MAX_RUN_MEAN_ROWS: usize = 40;

/// `STAGE2_INPUTS` is the number of inputs of the second stage.
/// They are the features, the first scores of the row before and of the row after, the mean of the run, and a flag.
/// The flag marks a row without a neighbor.
pub(super) const STAGE2_INPUTS: usize = FEATURES.len() + 4;

/// Returns the logistic function of `weights` on `inputs`, with the bias last in `weights`.
pub(super) fn logistic(weights: &[f64], inputs: &[f64]) -> f64 {
    let logit =
        weights[weights.len() - 1] + weights.iter().zip(inputs).map(|(weight, value)| weight * value).sum::<f64>();
    1.0 / (1.0 + (-logit).exp())
}

/// Returns the inputs of the second stage for row `row_index` from `stage1_scores`.
/// A `None` in `stage1_scores` marks a row that ends a run.
pub(super) fn stage2_inputs(
    features: &Features,
    stage1_scores: &[Option<f64>],
    row_index: usize,
) -> [f64; STAGE2_INPUTS] {
    let mut inputs = [0.0; STAGE2_INPUTS];
    inputs[..FEATURES.len()].copy_from_slice(features);
    let previous_score = row_index.checked_sub(1).and_then(|index| stage1_scores[index]);
    let next_score = stage1_scores.get(row_index + 1).copied().flatten();
    let mut run_start = row_index;
    while run_start > 0 && stage1_scores[run_start - 1].is_some() {
        run_start -= 1;
    }
    let run_scores: Vec<f64> =
        stage1_scores[run_start..].iter().take(MAX_RUN_MEAN_ROWS).map_while(|score| *score).collect();
    let feature_count = FEATURES.len();
    inputs[feature_count] = previous_score.unwrap_or(0.5);
    inputs[feature_count + 1] = next_score.unwrap_or(0.5);
    inputs[feature_count + 2] =
        if run_scores.is_empty() { 0.5 } else { run_scores.iter().sum::<f64>() / count_as_f64(run_scores.len()) };
    inputs[feature_count + 3] = if previous_score.is_none() && next_score.is_none() { 1.0 } else { 0.0 };
    inputs
}

/// Returns, for each row, whether it contains code.
/// `scans` contains the scan of each row that the judgment reads, and `None` for a row that ends a run.
pub(super) fn classify_rows(scans: &[Option<RowScan>]) -> Vec<bool> {
    let stage1_scores: Vec<Option<f64>> =
        scans.iter().map(|row_scan| row_scan.as_ref().map(|scan| logistic(&STAGE1, &scan.features))).collect();
    scans
        .iter()
        .enumerate()
        .map(|(row_index, row_scan)| {
            row_scan.as_ref().is_some_and(|scan| {
                logistic(&STAGE2, &stage2_inputs(&scan.features, &stage1_scores, row_index)) >= THRESHOLD
            })
        })
        .collect()
}
