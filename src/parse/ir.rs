// SPDX-License-Identifier: MIT
//! This module contains the model that a reader produces and that the rules read.
//! A reader produces `ReaderOutput`, and `units` converts it into the units of a `ProseMap`.

pub(crate) mod blocks;
pub(crate) mod map;
pub(crate) mod sentences;
pub(crate) mod units;
