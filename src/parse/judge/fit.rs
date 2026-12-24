// SPDX-License-Identifier: MIT
//! This test fits the weights of the judgment of code on the labeled lines of `tests/judge`.
//! It checks that `weights.rs` contains them.
//! With `UPDATE_GENERATED=1`, it writes `weights.rs` instead.
//!
//! The fit is a logistic regression with an L2 penalty of 1 on each weight but the bias, solved by Newton steps.
//! Cross-validation with 5 folds over source files scores each labeled line by weights that never saw its file.
//! The threshold is the one with the fewest wrong judgments in the corpus, on a grid of 0.05.
//! The weight of each line is the number of distinct corpus texts in its stratum per line drawn from that stratum.
//! A text that many files copy, such as a license header, counts once, so it does not outweigh the rest.
//! A line of prose judged code and a line of code judged prose count alike.
//! Each produces one wrong finding that the user sees: `code-like-comment` on prose, or a rule of prose on code.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::{env, fs};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

use super::code::{STAGE2_INPUTS, logistic, stage2_inputs};
use super::scan::{FEATURES, RowScan, read_row};
use super::table;

/// This struct contains one labeled line and the run that contains it.
struct LabeledItem {
    label: String,
    is_doc_comment: bool,
    /// This is the file of the source, which a fold of cross-validation preserves whole.
    file: String,
    rows: Vec<String>,
    target_row: usize,
}

fn judge_fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/judge")
}

fn load_labeled_items() -> TestResult<Vec<LabeledItem>> {
    let mut items = Vec::new();
    let mut paths = Vec::new();
    for entry in fs::read_dir(judge_fixture_dir().join("lines"))? {
        paths.push(entry?.path());
    }
    paths.sort();
    for path in paths {
        let text = fs::read_to_string(&path)?;
        for block in text.split("\n\n") {
            let mut lines = block.lines();
            let Some(head) = lines.next() else {
                continue;
            };
            let fields: Vec<&str> = head.trim_start_matches("# ").split('\t').collect();
            let source = fields[3];
            let file = source.split_once(':').map_or(source, |(_, path)| path).to_string();
            let mut rows = Vec::new();
            let mut target_row = 0;
            for line in lines {
                let (mark, row) = line.split_once('\t').ok_or("a row without a mark")?;
                if mark == ">" {
                    target_row = rows.len();
                }
                rows.push(row.to_string());
            }
            items.push(LabeledItem {
                label: fields[1].to_string(),
                is_doc_comment: fields[2] == "doc",
                file,
                rows,
                target_row,
            });
        }
    }
    Ok(items)
}

/// Returns, for each stratum, the count of the distinct texts of the corpus in it, from `strata.tsv`.
fn load_strata_counts() -> TestResult<BTreeMap<String, f64>> {
    let mut counts = BTreeMap::new();
    for line in
        fs::read_to_string(judge_fixture_dir().join("strata.tsv"))?.lines().filter(|line| !line.starts_with('#'))
    {
        let (stratum, count) = line.split_once('\t').ok_or("a stratum without a count")?;
        counts.insert(stratum.to_string(), count.parse::<f64>()?);
    }
    Ok(counts)
}

/// Solves `matrix * solution = right_hand_side` for a symmetric positive definite `matrix` by Cholesky decomposition.
fn solve_cholesky(matrix: &[Vec<f64>], right_hand_side: &[f64]) -> Vec<f64> {
    let size = right_hand_side.len();
    let mut lower = vec![vec![0.0; size]; size];
    for row in 0..size {
        for column in 0..=row {
            let sum: f64 = (0..column).map(|inner| lower[row][inner] * lower[column][inner]).sum();
            lower[row][column] = if row == column {
                // Rounding can reduce the diagonal to 0 or below, and the floor then ensures a finite root.
                // The fit of `tests/judge` never reaches the floor: its weights are the same without it.
                (matrix[row][row] - sum).max(1e-12).sqrt()
            } else {
                (matrix[row][column] - sum) / lower[column][column]
            };
        }
    }
    let mut forward = vec![0.0; size];
    for row in 0..size {
        forward[row] = (right_hand_side[row] - (0..row).map(|inner| lower[row][inner] * forward[inner]).sum::<f64>())
            / lower[row][row];
    }
    let mut solution = vec![0.0; size];
    for row in (0..size).rev() {
        let sum: f64 = (row + 1..size).map(|inner| lower[inner][row] * solution[inner]).sum();
        solution[row] = (forward[row] - sum) / lower[row][row];
    }
    solution
}

/// Fits a logistic regression on `inputs` and `labels`, with the bias as the last weight.
#[expect(clippy::needless_range_loop, reason = "the indices of a symmetric matrix read best as indices")]
fn fit_logistic_weights(inputs: &[Vec<f64>], labels: &[bool]) -> Vec<f64> {
    let size = inputs[0].len() + 1;
    let mut weights = vec![0.0; size];
    // Newton's method without a line search can fail to converge, so the loop has a limit.
    for _ in 0..100 {
        let mut gradient = vec![0.0; size];
        let mut hessian = vec![vec![0.0; size]; size];
        for (input, &is_positive) in inputs.iter().zip(labels) {
            let score = logistic(&weights, input);
            let curvature = score * (1.0 - score);
            let input_value = |index: usize| if index + 1 == size { 1.0 } else { input[index] };
            let residual = score - if is_positive { 1.0 } else { 0.0 };
            for row in 0..size {
                gradient[row] += residual * input_value(row);
                for column in 0..=row {
                    hessian[row][column] += curvature * input_value(row) * input_value(column);
                }
            }
        }
        for index in 0..size - 1 {
            gradient[index] += weights[index];
            hessian[index][index] += 1.0;
        }
        for row in 0..size {
            for column in 0..row {
                hessian[column][row] = hessian[row][column];
            }
        }
        let step = solve_cholesky(&hessian, &gradient);
        for (weight, change) in weights.iter_mut().zip(&step) {
            *weight -= change;
        }
        if step.iter().map(|change| change * change).sum::<f64>() < 1e-24 {
            break;
        }
    }
    weights
}

struct TargetFeatureRun {
    /// These are the features of the rows of the run.
    features: Vec<[f64; FEATURES.len()]>,
    target_row: usize,
}

struct FittedModel {
    stage1: Vec<f64>,
    stage2: Vec<f64>,
}

fn feature_run_of(item: &LabeledItem) -> TargetFeatureRun {
    let features = item.rows.iter().map(|row| read_row(row, item.is_doc_comment).features).collect();
    TargetFeatureRun { features, target_row: item.target_row }
}

fn stage2_inputs_of(run: &TargetFeatureRun, stage1_weights: &[f64]) -> [f64; STAGE2_INPUTS] {
    let stage1_scores: Vec<Option<f64>> =
        run.features.iter().map(|features| Some(logistic(stage1_weights, features))).collect();
    stage2_inputs(&run.features[run.target_row], &stage1_scores, run.target_row)
}

fn fit_two_stage(runs: &[TargetFeatureRun], is_code: &[bool], train_indices: &[usize]) -> FittedModel {
    let stage1_samples: Vec<Vec<f64>> =
        train_indices.iter().map(|&index| runs[index].features[runs[index].target_row].to_vec()).collect();
    let labels: Vec<bool> = train_indices.iter().map(|&index| is_code[index]).collect();
    let stage1 = fit_logistic_weights(&stage1_samples, &labels);
    let stage2_samples: Vec<Vec<f64>> =
        train_indices.iter().map(|&index| stage2_inputs_of(&runs[index], &stage1).to_vec()).collect();
    let stage2 = fit_logistic_weights(&stage2_samples, &labels);
    FittedModel { stage1, stage2 }
}

fn round_weights(weights: &[f64]) -> Vec<f64> {
    weights.iter().map(|value| (value * 1e4).round() / 1e4).collect()
}

#[expect(clippy::let_underscore_must_use, reason = "a write to a String cannot fail")]
fn format_weight_array(name: &str, doc: &str, weights: &[f64]) -> String {
    // The generator writes the layout, so rustfmt leaves the file as it is.
    let mut formatted = format!("{doc}\n#[rustfmt::skip]\npub(super) const {name}: [f64; {}] = [\n", weights.len());
    for row in weights.chunks(8) {
        let values: Vec<String> = row.iter().map(|value| format!("{value:.4},")).collect();
        let _ = writeln!(formatted, "    {}", values.join(" "));
    }
    formatted.push_str("];\n");
    formatted
}

#[test]
#[expect(clippy::too_many_lines, reason = "one fit and its report, in the order of the generated file")]
#[expect(clippy::let_underscore_must_use, reason = "a write to a String cannot fail")]
fn the_weights_are_the_fit_of_the_labeled_lines() -> TestResult {
    let items = load_labeled_items()?;
    let population = load_strata_counts()?;
    let mut table_counts: BTreeMap<(&str, bool), usize> = BTreeMap::new();
    let mut strata_of = Vec::new();
    for item in &items {
        let scans: Vec<Option<RowScan>> =
            item.rows.iter().map(|row| Some(read_row(row, item.is_doc_comment))).collect();
        let texts: Vec<&str> = item.rows.iter().map(String::as_str).collect();
        let is_table = table::classify_rows_by_projection(&scans, &texts)[item.target_row];
        *table_counts.entry((item.label.as_str(), is_table)).or_default() += 1;
        strata_of.push(super::stratum(&item.rows[item.target_row], is_table));
    }
    let mut drawn_counts: BTreeMap<&str, f64> = BTreeMap::new();
    for stratum in &strata_of {
        *drawn_counts.entry(stratum.as_str()).or_default() += 1.0;
    }
    let mut item_weights = Vec::new();
    for stratum in &strata_of {
        let count = population.get(stratum).ok_or_else(|| format!("strata.tsv has no count for {stratum}"))?;
        item_weights.push(count / drawn_counts[stratum.as_str()]);
    }
    let binary_indices: Vec<usize> =
        (0..items.len()).filter(|&index| items[index].label == "code" || items[index].label == "prose").collect();
    let binary_items: Vec<&LabeledItem> = binary_indices.iter().map(|&index| &items[index]).collect();
    let binary_weights: Vec<f64> = binary_indices.iter().map(|&index| item_weights[index]).collect();
    let feature_runs: Vec<TargetFeatureRun> = binary_items.iter().map(|item| feature_run_of(item)).collect();
    let is_code_labels: Vec<bool> = binary_items.iter().map(|item| item.label == "code").collect();
    let mut files: Vec<&str> = binary_items.iter().map(|item| item.file.as_str()).collect();
    files.sort_unstable();
    files.dedup();
    let fold_by_file: BTreeMap<&str, usize> =
        files.iter().enumerate().map(|(index, file)| (*file, index % 5)).collect();
    let mut scores = vec![0.0; binary_items.len()];
    for fold in 0..5 {
        let train_indices: Vec<usize> =
            (0..binary_items.len()).filter(|&index| fold_by_file[binary_items[index].file.as_str()] != fold).collect();
        let fitted = fit_two_stage(&feature_runs, &is_code_labels, &train_indices);
        for index in (0..binary_items.len()).filter(|&index| fold_by_file[binary_items[index].file.as_str()] == fold) {
            scores[index] = logistic(&fitted.stage2, &stage2_inputs_of(&feature_runs[index], &fitted.stage1));
        }
    }
    let mut report = String::new();
    let mut best_wrong_weight = f64::INFINITY;
    let mut best_threshold = 0.5;
    for step in 1..20 {
        let threshold = f64::from(step) * 0.05;
        let (mut false_positives, mut false_negatives, mut true_positives) = (0usize, 0usize, 0usize);
        let (mut prose_wrong, mut code_wrong) = (0.0f64, 0.0f64);
        for (index, &score) in scores.iter().enumerate() {
            let predicted_code = score >= threshold;
            let is_code = is_code_labels[index];
            if predicted_code && !is_code {
                prose_wrong += binary_weights[index];
            }
            if !predicted_code && is_code {
                code_wrong += binary_weights[index];
            }
            match (predicted_code, is_code) {
                (true, true) => true_positives += 1,
                (true, false) => false_positives += 1,
                (false, true) => false_negatives += 1,
                (false, false) => {}
            }
        }
        let prose_count = is_code_labels.iter().filter(|is_code| !**is_code).count();
        let wrong_weight = prose_wrong + code_wrong;
        let _ = writeln!(
            report,
            "//! | {threshold:.2} | {wrong_weight:.0} | {prose_wrong:.0} | {code_wrong:.0} | {false_positives}/{prose_count} | {true_positives}/{} |",
            true_positives + false_negatives
        );
        if wrong_weight < best_wrong_weight {
            best_wrong_weight = wrong_weight;
            best_threshold = threshold;
        }
    }
    let all_indices: Vec<usize> = (0..binary_items.len()).collect();
    let full_fit = fit_two_stage(&feature_runs, &is_code_labels, &all_indices);
    let label_count = |label: &str| items.iter().filter(|item| item.label == label).count();
    let table_label_count = |label: &str| table_counts.get(&(label, true)).copied().unwrap_or(0);
    let mut generated = String::from(
        "// SPDX-License-Identifier: MIT\n\
         //! The test `judge::fit` fits these weights of the judgment of code on the labeled lines of `tests/judge`.\n\
         //! `UPDATE_GENERATED=1 cargo test --lib judge::fit` writes this file.\n\
         //! Do not edit it.\n//!\n",
    );
    let _ = writeln!(
        generated,
        "//! The labeled lines are {} lines of prose and {} of code.\n//! The rest are {} lines of art, {} of tables and {} of data.",
        label_count("prose"),
        label_count("code"),
        label_count("art"),
        label_count("table"),
        label_count("data")
    );
    generated.push_str(
        "//! Cross-validation over source files counts the wrong judgments in the corpus for each threshold.\n\
         //! Each line weighs its stratum, and the table counts both directions.\n\
         //! It also counts the labeled lines of prose judged code, and of code judged code.\n\
         //!\n\
         //! <!-- tersely-off[table]: each row contains the counts that the measurement produced for its threshold. -->\n\
         //! | Threshold | Wrong | Prose as code | Code as prose | Prose as code, labeled | Code as code, labeled |\n\
         //! |---|---|---|---|---|---|\n",
    );
    generated.push_str(&report);
    let _ = writeln!(
        generated,
        "//!\n//! <!-- tersely-on -->\n//!\n//! `THRESHOLD` is the threshold with the fewest wrong judgments in the corpus.\n\
         //! A line of prose judged code and a line of code judged prose count alike.\n\
         //! Each produces one wrong finding that the user sees.\n//!\n\
         //! The projection of tables puts {} of the {} labeled lines of prose in a table, and {} of the {} of code.\n\
         //! It puts {} of the {} lines of tables there, {} of the {} of data, and {} of the {} of art.",
        table_label_count("prose"),
        label_count("prose"),
        table_label_count("code"),
        label_count("code"),
        table_label_count("table"),
        label_count("table"),
        table_label_count("data"),
        label_count("data"),
        table_label_count("art"),
        label_count("art")
    );
    generated.push('\n');
    generated.push_str(&format_weight_array(
        "STAGE1",
        "/// The weights of the first stage: one for each name of `FEATURES`, in its order, and the bias last.",
        &round_weights(&full_fit.stage1),
    ));
    generated.push('\n');
    generated.push_str(&format_weight_array(
        "STAGE2",
        "/// The weights of the second stage: one for each name of `FEATURES`, then four, and the bias last.\n\
         /// The first three are the first scores of the row before and of the row after, and the mean of the run.\n\
         /// The fourth is the flag of a row without a neighbor.",
        &round_weights(&full_fit.stage2),
    ));
    let _ = writeln!(
        generated,
        "\n/// The score from which a row contains code.\npub(super) const THRESHOLD: f64 = {best_threshold:.2};",
    );
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/parse/judge/weights.rs");
    if env::var_os("UPDATE_GENERATED").is_some_and(|value| value == "1") {
        fs::write(&path, &generated)?;
    } else {
        let current = fs::read_to_string(&path)?;
        assert!(
            current == generated,
            "weights.rs is out of date: run `UPDATE_GENERATED=1 cargo test --lib judge::fit`"
        );
    }
    Ok(())
}
