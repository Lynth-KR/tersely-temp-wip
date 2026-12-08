// SPDX-License-Identifier: MIT
//! This module reads prose itself: its sentences, and the kinds of block it comes from.

#[expect(dead_code, reason = "no layer reads the scope until the engine replaces the Vale bridge")]
mod scope;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "no layer reads the sentences until the engine replaces the Vale bridge")
)]
mod sentences;
