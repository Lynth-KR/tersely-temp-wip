// SPDX-License-Identifier: MIT
//! Embedded AI template assets and the names of two rules that other modules read.

include!(concat!(env!("OUT_DIR"), "/embedded_ai.rs"));

/// Rule name for project terminology replacements.
pub(crate) const TERMS: &str = "Terms";

/// Rule name for a name of code outside backticks.
pub(crate) const CODE_NAME: &str = "CodeName";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ai_files_load_embedded_assets() {
        assert!(AI_FILES.iter().any(|(path, _)| *path == "shared/principles.md"));
        assert!(AI_FILES.iter().any(|(path, _)| *path == "skills/tersely-review/SKILL.md"));
        assert!(AI_FILES.iter().any(|(path, _)| *path == "agents/comment-editor.md"));
    }
}
