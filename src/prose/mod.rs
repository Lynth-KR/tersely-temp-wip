// SPDX-License-Identifier: MIT
//! This module reads prose: the kinds of block that prose comes from, and the rules that check the text of a block.

#[cfg_attr(not(test), expect(dead_code, reason = "the checks read the rules once the engine replaces Vale"))]
pub(crate) mod rules;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the formats set the scope of each unit once the engine replaces Vale")
)]
mod scope;

pub(crate) use scope::Scope;
