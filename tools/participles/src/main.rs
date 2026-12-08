// SPDX-License-Identifier: MIT
//! Writes the past forms and the past participles of the Harper dictionary to `src/prose/participles.txt`.
//!
//! Run `cargo run --release --manifest-path tools/participles/Cargo.toml -- src/prose/participles.txt` in the root of
//! Tersely.
//! A word is in the list when Harper marks it as a past form (`PAST`) or a past participle (`PAST_PARTICIPLE`).
//! The list omits each word that starts with `un` and that Harper marks as an adjective, such as `undefined`.
//! After a be-verb such a word names a state, not an action.
//! The list holds only lowercase words of letters, one for each line, sorted, after the lines of `HEADER`.

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::process::ExitCode;

use harper_core::spell::{Dictionary, FstDictionary};

/// The lines that `src/prose/participles.txt` starts with, which the reader of the list skips.
const HEADER: &str = "// SPDX-License-Identifier: MIT AND Apache-2.0
// The past forms and the past participles of the dictionary of Harper 3.2.0 (Apache-2.0, Automattic Inc.).
// Tersely changed the dictionary into this list: it keeps the words that Harper marks as a past form or a past
// participle, and drops the words that start with `un` and that Harper marks as an adjective.
// `tools/participles` writes this file.
";

fn main() -> ExitCode {
    let Some(path) = env::args().nth(1) else {
        eprintln!("usage: participles <output file>");
        return ExitCode::FAILURE;
    };
    let dictionary = FstDictionary::curated();
    let mut words = BTreeSet::new();
    for chars in dictionary.words_iter() {
        let word: String = chars.iter().collect();
        if !word.chars().all(char::is_lowercase) {
            continue;
        }
        let Some(metadata) = dictionary.get_word_metadata_str(&word) else {
            continue;
        };
        let past = metadata.is_verb_past_form() || metadata.is_verb_past_participle_form();
        if past && !(word.starts_with("un") && metadata.is_adjective()) {
            words.insert(word);
        }
    }
    let mut text = String::from(HEADER);
    for word in &words {
        text.push_str(word);
        text.push('\n');
    }
    if let Err(err) = fs::write(&path, text) {
        eprintln!("participles: cannot write {path}: {err}");
        return ExitCode::FAILURE;
    }
    eprintln!("participles: {} words", words.len());
    ExitCode::SUCCESS
}
