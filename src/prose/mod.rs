// SPDX-License-Identifier: MIT
//! This module holds the rules of prose and runs them on the units that the extraction layer reads.

mod check;
pub(crate) mod rules;

pub(crate) use check::findings;
pub(crate) use rules::Rules;
