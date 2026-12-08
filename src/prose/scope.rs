// SPDX-License-Identifier: MIT
//! This module names the kinds of block that a unit of prose comes from.

/// The kind of block that a unit of prose comes from, which decides the rules that read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Scope {
    Paragraph,
    /// A heading, with its level from 1 to 6.
    Heading(u8),
    ListItem,
    Quote,
    TableHeader,
    TableCell,
    Caption,
    AltText,
    FrontMatter,
}
