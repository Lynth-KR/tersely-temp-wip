// SPDX-License-Identifier: MIT
//! The rules of prose run on the units that the parse layer reads.

mod check;
pub(crate) mod rules;

pub(crate) use check::findings;
pub(crate) use rules::Rules;
