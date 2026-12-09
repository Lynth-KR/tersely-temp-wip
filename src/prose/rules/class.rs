// SPDX-License-Identifier: MIT
//! Word classes: the sets of words that a `pattern` rule can ask a named group to belong to.

use std::collections::HashSet;
use std::sync::LazyLock;

use crate::error::{Error, Result};

use super::engine::Class;

/// A set of words, which a named group of a `pattern` rule must belong to.
pub(super) trait WordClass: Sync {
    /// Reports whether `word` belongs to the class, in any case.
    fn contains(&self, word: &str) -> bool;
}

/// The past forms and the past participles of English.
///
/// `participles.txt` holds the words that the dictionary of Harper marks, and `participle-corrections.txt` holds the
/// corrections of Tersely to it.
pub(super) struct Participles {
    words: HashSet<String>,
}

impl Participles {
    /// Reads the words of `list`, one for each line, and then applies the lines `+word` and `-word` of `corrections`.
    ///
    /// A line that is empty or that starts with `//` is a comment.
    fn parse(list: &str, corrections: &str) -> Result<Self> {
        let mut words: HashSet<String> = content_lines(list).map(str::to_string).collect();
        for line in content_lines(corrections) {
            if let Some(word) = line.strip_prefix('+') {
                words.insert(word.to_string());
            } else if let Some(word) = line.strip_prefix('-') {
                words.remove(word);
            } else {
                return Err(Error::config(format!(
                    "a correction of the participles starts with neither + nor -: {line:?}"
                )));
            }
        }
        Ok(Self { words })
    }
}

impl WordClass for Participles {
    fn contains(&self, word: &str) -> bool {
        self.words.contains(&word.to_lowercase())
    }
}

/// Returns the lines of `text` that hold a word or a correction, without the comments and the empty lines.
fn content_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with("//"))
}

/// A sorted list of lowercase words, which a file of `src/prose/` holds.
pub(super) struct WordList {
    words: Vec<&'static str>,
}

impl WordList {
    /// Reads the words of `list`, one for each line, without the comments and the empty lines.
    fn parse(list: &'static str) -> Self {
        Self { words: content_lines(list).collect() }
    }
}

impl WordClass for WordList {
    fn contains(&self, word: &str) -> bool {
        let found = |word: &str| self.words.binary_search(&word).is_ok();
        if word.bytes().any(|byte| byte.is_ascii_uppercase()) { found(&word.to_lowercase()) } else { found(word) }
    }
}

/// The adverbs of the dictionary of Harper.
pub(super) static ADVERBS: LazyLock<WordList> = LazyLock::new(|| WordList::parse(include_str!("../adverbs.txt")));

/// The adjectives of the dictionary of Harper that are of the comparative degree.
pub(super) static COMPARATIVES: LazyLock<WordList> =
    LazyLock::new(|| WordList::parse(include_str!("../comparatives.txt")));

static PARTICIPLES: LazyLock<Result<Participles>> = LazyLock::new(|| {
    Participles::parse(include_str!("../participles.txt"), include_str!("../participle-corrections.txt"))
});

/// Returns the set of words of `class`.
pub(super) fn words_of(class: Class) -> Result<&'static dyn WordClass> {
    match class {
        Class::Participle => PARTICIPLES
            .as_ref()
            .map(|words| -> &'static dyn WordClass { words })
            .map_err(|err| Error::config(err.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn embedded() -> Result<&'static Participles> {
        PARTICIPLES.as_ref().map_err(|err| Error::config(err.to_string()))
    }

    #[test]
    fn a_correction_adds_or_removes_a_word_and_a_comment_does_nothing() -> Result<()> {
        let class = Participles::parse("// SPDX\nbroken\nwritten\n", "// note\n+split\n-written\n\n")?;
        assert!(class.contains("broken") && class.contains("split"));
        assert!(!class.contains("written") && !class.contains("make"));
        assert!(Participles::parse("broken\n", "split\n").is_err());
        Ok(())
    }

    #[test]
    fn a_word_belongs_to_the_class_in_any_case() -> Result<()> {
        let class = embedded()?;
        assert!(class.contains("Deleted") && class.contains("DELETED") && class.contains("deleted"));
        Ok(())
    }

    #[test]
    fn the_embedded_class_holds_the_words_of_harper_and_the_corrections() -> Result<()> {
        let class = embedded()?;
        for word in ["encoded", "initialized", "written", "set", "split", "frozen", "hidden", "matched", "woken"] {
            assert!(class.contains(word), "{word} is no participle");
        }
        // Harper marks `undefined` as an adjective that starts with `un`.
        for word in ["undefined", "unchanged", "the", "file", "recipe"] {
            assert!(!class.contains(word), "{word} is a participle");
        }
        Ok(())
    }

    #[test]
    fn the_list_is_sorted_lowercase_words_of_letters_and_each_correction_changes_it() {
        let list: Vec<&str> = content_lines(include_str!("../participles.txt")).collect();
        assert!(list.len() > 5000);
        assert!(list.windows(2).all(|pair| pair[0] < pair[1]), "the list is not sorted and unique");
        assert!(list.iter().all(|word| word.chars().all(char::is_lowercase)), "a word is not lowercase letters");
        let set: HashSet<&str> = list.iter().copied().collect();
        for line in content_lines(include_str!("../participle-corrections.txt")) {
            let (add, word) = (line.starts_with('+'), &line[1..]);
            assert_eq!(set.contains(word), !add, "the correction {line} changes nothing");
        }
    }

    #[test]
    fn the_word_lists_are_sorted_lowercase_words_that_hold_what_harper_marks() {
        for (list, text) in
            [(&*ADVERBS, include_str!("../adverbs.txt")), (&*COMPARATIVES, include_str!("../comparatives.txt"))]
        {
            let words: Vec<&str> = content_lines(text).collect();
            assert!(words.len() > 1000);
            assert!(words.windows(2).all(|pair| pair[0] < pair[1]), "a list is not sorted and unique");
            assert!(words.iter().all(|word| word.chars().all(|ch| ch.is_ascii_lowercase())));
            assert!(words.iter().all(|word| list.contains(word)) && !list.contains("buffer"));
        }
        assert!(ADVERBS.contains("Quickly") && ADVERBS.contains("reliably") && !ADVERBS.contains("family"));
        assert!(COMPARATIVES.contains("faster") && COMPARATIVES.contains("BIGGER") && !COMPARATIVES.contains("writer"));
    }
}
