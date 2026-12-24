// SPDX-License-Identifier: MIT
//! This tool writes the word sets of the Harper dictionary that Tersely reads to `src/prose/`.
//!
//! Run `cargo run --release --manifest-path tools/participles/Cargo.toml -- src/prose` in the root of Tersely.
//! `participles.txt` contains the words that Harper marks as a past form (`PAST`) or a past participle
//! (`PAST_PARTICIPLE`).
//! It omits each word that starts with `un` and that Harper marks as an adjective, such as `undefined`.
//! After a be-verb such a word names a state, not an action.
//! `adverbs.txt` contains the words that Harper marks as adverbs.
//! `comparatives.txt` contains the adjectives that Harper marks as comparative, such as `faster`.
//! Each list contains only lowercase words of letters, one for each line, sorted, after the lines of its header.

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use harper_core::DictWordMetadata;
use harper_core::spell::{Dictionary, FstDictionary};

/// These lines start each list, and the reader of the list skips them.
/// `{what}` is the phrase that names the words of the list, and `{how}` says how Tersely chose them.
const HEADER: &str = "// SPDX-License-Identifier: MIT AND Apache-2.0
// {what} of the dictionary of Harper 3.2.0 (Apache-2.0, Automattic Inc.).
// Tersely changed the dictionary into this list: {how}.
// `tools/participles` writes this file.
";

/// Each list has a file, the words that it contains, and the test that selects them.
struct List {
    file: &'static str,
    what: &'static str,
    how: &'static str,
    keeps: fn(&str, &DictWordMetadata) -> bool,
}

const LISTS: &[List] = &[
    List {
        file: "participles.txt",
        what: "The past forms and the past participles",
        how: "it keeps the words that Harper marks as a past form or a past\n// participle, and drops the words that start with `un` and that Harper marks as an adjective",
        keeps: |word, metadata| {
            (metadata.is_verb_past_form() || metadata.is_verb_past_participle_form())
                && !(word.starts_with("un") && metadata.is_adjective())
        },
    },
    List {
        file: "adverbs.txt",
        what: "The adverbs",
        how: "it keeps the words that Harper marks as an adverb",
        keeps: |_, metadata| metadata.is_adverb(),
    },
    List {
        file: "comparatives.txt",
        what: "The comparative adjectives",
        how: "it keeps the adjectives that Harper marks as comparative",
        keeps: |_, metadata| metadata.is_comparative_adjective(),
    },
];

fn main() -> ExitCode {
    let Some(directory) = env::args().nth(1) else {
        eprintln!("usage: participles <output directory>");
        return ExitCode::FAILURE;
    };
    let dictionary = FstDictionary::curated();
    let mut sets: Vec<BTreeSet<String>> = LISTS.iter().map(|_| BTreeSet::new()).collect();
    for chars in dictionary.words_iter() {
        let word: String = chars.iter().collect();
        if !word.chars().all(char::is_lowercase) {
            continue;
        }
        let Some(metadata) = dictionary.get_word_metadata_str(&word) else {
            continue;
        };
        for (list, set) in LISTS.iter().zip(&mut sets) {
            if (list.keeps)(&word, &metadata) {
                set.insert(word.clone());
            }
        }
    }
    for (list, set) in LISTS.iter().zip(&sets) {
        let mut text = HEADER.replace("{what}", list.what).replace("{how}", list.how);
        for word in set {
            text.push_str(word);
            text.push('\n');
        }
        let path = Path::new(&directory).join(list.file);
        if let Err(err) = fs::write(&path, text) {
            eprintln!("participles: cannot write {}: {err}", path.display());
            return ExitCode::FAILURE;
        }
        eprintln!("participles: {} has {} words", list.file, set.len());
    }
    ExitCode::SUCCESS
}
