// SPDX-License-Identifier: MIT
//! The test `judge::fit` fits these weights of the judgment of code on the labeled lines of `tests/judge`.
//! `UPDATE_GENERATED=1 cargo test --lib judge::fit` writes this file.
//! Do not edit it.
//!
//! The labeled lines are 529 lines of prose and 347 of code.
//! The rest are 119 lines of art, 176 of tables and 64 of data.
//! Cross-validation over source files counts the wrong judgments in the corpus for each threshold.
//! Each line weighs its stratum, and the table counts both directions.
//! It also counts the labeled lines of prose judged code, and of code judged code.
//!
//! <!-- tersely-off[table]: each row contains the counts that the measurement produced for its threshold. -->
//! | Threshold | Wrong | Prose as code | Code as prose | Prose as code, labeled | Code as code, labeled |
//! |---|---|---|---|---|---|
//! | 0.05 | 71946 | 70559 | 1387 | 141/529 | 344/347 |
//! | 0.10 | 43073 | 41098 | 1975 | 91/529 | 342/347 |
//! | 0.15 | 34092 | 31547 | 2545 | 77/529 | 341/347 |
//! | 0.20 | 27609 | 25064 | 2545 | 66/529 | 341/347 |
//! | 0.25 | 24577 | 20897 | 3680 | 55/529 | 338/347 |
//! | 0.30 | 20470 | 16672 | 3798 | 46/529 | 336/347 |
//! | 0.35 | 22193 | 16127 | 6066 | 44/529 | 331/347 |
//! | 0.40 | 21716 | 15650 | 6066 | 42/529 | 331/347 |
//! | 0.45 | 24359 | 12590 | 11769 | 34/529 | 324/347 |
//! | 0.50 | 21904 | 9658 | 12246 | 26/529 | 322/347 |
//! | 0.55 | 19268 | 5757 | 13511 | 22/529 | 318/347 |
//! | 0.60 | 20335 | 5757 | 14578 | 22/529 | 310/347 |
//! | 0.65 | 21336 | 4618 | 16718 | 20/529 | 303/347 |
//! | 0.70 | 21352 | 3485 | 17867 | 16/529 | 295/347 |
//! | 0.75 | 23767 | 2115 | 21652 | 11/529 | 284/347 |
//! | 0.80 | 28629 | 1500 | 27129 | 8/529 | 274/347 |
//! | 0.85 | 31630 | 831 | 30799 | 6/529 | 265/347 |
//! | 0.90 | 40900 | 664 | 40236 | 5/529 | 233/347 |
//! | 0.95 | 54084 | 117 | 53967 | 2/529 | 185/347 |
//!
//! <!-- tersely-on -->
//!
//! `THRESHOLD` is the threshold with the fewest wrong judgments in the corpus.
//! A line of prose judged code and a line of code judged prose count alike.
//! Each produces one wrong finding that the user sees.
//!
//! The projection of tables puts 6 of the 529 labeled lines of prose in a table, and 116 of the 347 of code.
//! It puts 153 of the 176 lines of tables there, 2 of the 64 of data, and 81 of the 119 of art.

/// The weights of the first stage: one for each name of `FEATURES`, in its order, and the bias last.
#[rustfmt::skip]
pub(super) const STAGE1: [f64; 36] = [
    -1.1699, -2.7163, 0.1521, 0.5700, 0.4647, -0.0838, -1.8850, -0.6149,
    -2.4451, 0.9075, 1.6324, 0.6611, -2.5860, -0.1400, 0.1041, -1.1198,
    0.8418, 0.8569, 1.3683, 0.5371, 1.2978, 0.3478, 0.8596, 1.5046,
    -1.4508, 0.0000, -1.7056, 0.0000, 0.2055, 0.1044, 3.1718, -0.1439,
    0.9767, 0.2088, 0.0767, 2.2463,
];

/// The weights of the second stage: one for each name of `FEATURES`, then four, and the bias last.
/// The first three are the first scores of the row before and of the row after, and the mean of the run.
/// The fourth is the flag of a row without a neighbor.
#[rustfmt::skip]
pub(super) const STAGE2: [f64; 40] = [
    -0.4090, -1.8104, -0.1461, 0.0912, 0.7064, 0.0553, -1.3137, -0.2789,
    -1.5803, 0.6228, 0.4554, 0.4927, -1.3232, -0.5209, 0.2104, -0.5280,
    0.5674, 0.3434, 0.8003, -0.1854, 0.7633, 0.4002, 0.6458, 1.2156,
    -0.6493, 0.0000, -0.9976, 0.0000, 0.0783, 0.0872, 1.6874, -0.0146,
    -0.0005, -0.2010, 0.0529, 1.1256, 1.7844, 3.9591, -0.9764, -1.4080,
];

/// The score from which a row contains code.
pub(super) const THRESHOLD: f64 = 0.55;
