// SPDX-License-Identifier: MIT
//! This module splits the text of a unit into English sentences.
//!
//! `sentencex` produces the first boundaries.
//! `merge`, `split_after_variable` and `split_after_closer` move those boundaries where Tersely reads a sentence end.

use std::sync::OnceLock;

use fancy_regex::Regex;

use super::map::Span;

/// These characters can close a sentence after its stop.
/// A boundary reads the text before them.
const CLOSERS: &[char] = &[')', ']', '}', '"', '\'', '\u{201d}', '\u{2019}', '\u{bb}', '*', '`'];

/// Returns the sentences of `text` as byte spans without their surrounding whitespace.
#[must_use]
pub(crate) fn sentences(text: &str) -> Vec<Span> {
    let spans = raw_sentences(text);
    let spans = merge(text, spans);
    let spans = split_after_variable(text, spans);
    split_after_closer(text, spans)
}

/// Returns the spans of `sentencex`, trimmed.
/// `sentencex` assigns a span the whitespace after its sentence.
fn raw_sentences(text: &str) -> Vec<Span> {
    sentencex::get_sentence_boundaries("en", text)
        .iter()
        .filter_map(|boundary| {
            let slice = &text[boundary.start_byte..boundary.end_byte];
            let trimmed = slice.trim();
            if trimmed.is_empty() {
                return None;
            }
            let start = boundary.start_byte + (slice.len() - slice.trim_start().len());
            Some(Span::from_bytes(start, start + trimmed.len()))
        })
        .collect()
}

/// Joins a span to the one before it in eight cases:
/// - No space follows the stop (`os.Exit`).
/// - The span before ends in no stop (a list marker).
/// - The span before ends in an ellipsis after a space, which omits words inside a sentence (`<pre> ... </pre>`).
/// - The span before ends in a stop that quotation marks enclose, which names the character (`Use '.' (the dot)`).
/// - The span before ends in the abbreviation `approx.`.
/// - The span before ends in the abbreviation of a numbered part, and the span begins with a number.
///   Examples are `Read ch. 3.`, `Solve Eq. (3).` and `Read Refs. [3, 4].`.
/// - The span begins with a closing bracket, `,` or `;`.
/// - The span ends its line and contains no letter, digit, `_` or `*` (the mask of code), such as `====` or `::`.
///   Such a span decorates the sentence before it, and it is not a sentence.
///   With text after it on its line, it is the label of the next sentence, such as `'!'` before a sentence on the flag.
fn merge(text: &str, spans: Vec<Span>) -> Vec<Span> {
    let mut merged: Vec<Span> = Vec::with_capacity(spans.len());
    for span in spans {
        let Some(previous) = merged.last_mut() else {
            merged.push(span);
            continue;
        };
        let is_adjacent = previous.end == span.start;
        let previous_text = &text[previous.byte_range()];
        let before_closers = previous_text.trim_end_matches(CLOSERS);
        let ends_in_stop = matches!(before_closers.chars().next_back(), Some('.' | '?' | '!' | '\u{2026}'));
        let starts_with_continuation =
            matches!(text[span.start.get()..].chars().next(), Some(',' | ';' | ')' | ']' | '}'));
        let before_ellipsis = before_closers.strip_suffix("...").or_else(|| before_closers.strip_suffix('\u{2026}'));
        let ends_with_spaced_ellipsis = before_ellipsis.is_some_and(|rest| rest.ends_with(char::is_whitespace));
        let ends_with_quoted_stop = quotes_a_stop(previous_text);
        // `approx.` modifies the quantity after it, also a date with a capital, such as `approx. March`.
        let ends_with_approx = ends_with_abbreviation(previous_text, "approx");
        let span_text = &text[span.byte_range()];
        // Code has names such as `ch`, so only a number after the stop shows that the word is an abbreviation.
        let names_numbered_part =
            span_text.strip_prefix(['(', '[']).unwrap_or(span_text).starts_with(|ch: char| ch.is_ascii_digit())
                && NUMBERED_PART_ABBREVIATIONS.iter().any(|word| ends_with_abbreviation(previous_text, word));
        let is_at_line_end = text[span.end.get()..].split('\n').next().is_none_or(|rest| rest.trim().is_empty());
        let is_wordless_tail =
            is_at_line_end && !span_text.chars().any(|ch| ch.is_alphanumeric() || ch == '_' || ch == '*');
        if is_adjacent
            || !ends_in_stop
            || ends_with_spaced_ellipsis
            || ends_with_quoted_stop
            || ends_with_approx
            || names_numbered_part
            || starts_with_continuation
            || is_wordless_tail
        {
            previous.end = span.end;
        } else {
            merged.push(span);
        }
    }
    merged
}

/// These abbreviations name a part of a document before its number, and `sentencex` 0.1.37 does not know them.
/// It knows others, such as `sec.`, `fig.` and `no.`.
/// A word that can end a sentence of its own, such as `app` or `tab`, is not in the list.
const NUMBERED_PART_ABBREVIATIONS: &[&str] =
    &["alg", "ch", "chap", "eq", "eqn", "eqns", "eqs", "figs", "refs", "sect", "thm", "vol", "vols"];

/// Reports whether `text` ends with `word` as a standalone word, in any case, followed by a stop.
fn ends_with_abbreviation(text: &str, word: &str) -> bool {
    let Some(text_before_stop) = text.strip_suffix('.') else {
        return false;
    };
    let Some(word_start) = text_before_stop.len().checked_sub(word.len()) else {
        return false;
    };
    text_before_stop.is_char_boundary(word_start)
        && text_before_stop[word_start..].eq_ignore_ascii_case(word)
        && !text_before_stop[..word_start]
            .chars()
            .next_back()
            .is_some_and(|ch| ch.is_alphanumeric() || ch == '_' || ch == '.')
}

/// Returns whether `text` ends in stops that a pair of quotation marks encloses, such as `'.'` or `\u{201c}?\u{201d}`.
fn quotes_a_stop(text: &str) -> bool {
    const QUOTE_PAIRS: &[(char, char)] =
        &[('\'', '\''), ('"', '"'), ('\u{2018}', '\u{2019}'), ('\u{201c}', '\u{201d}')];
    let Some(closer) = text.chars().next_back() else {
        return false;
    };
    let before_closer = &text[..text.len() - closer.len_utf8()];
    let before_stops = before_closer.trim_end_matches(['.', '?', '!', '\u{2026}']);
    before_stops.len() < before_closer.len()
        && QUOTE_PAIRS.iter().any(|&(opener, pair_closer)| pair_closer == closer && before_stops.ends_with(opener))
}

/// These dotted English, Latin, and technical abbreviations end with a single letter and a stop.
/// The list combines the dotted entries of `sentencex` 0.1.37 `src/languages/abbrev/en.txt` with common dotted
/// abbreviations such as `a.m.`, `a.k.a.`, `q.v.`, and `s.t.`.
const DOTTED_ABBREVIATIONS: &[&str] = &[
    "a.d.", "a.k.a.", "a.m.", "b.a.", "b.c.", "b.s.", "c.f.", "d.c.", "e.d.", "e.g.", "f.f.", "i.a.", "i.e.", "i.i.d.",
    "l.h.s.", "ll.b.", "ll.d.", "ll.m.", "m.a.", "m.d.", "m.s.", "n.b.", "n.d.", "p.g.", "p.m.", "p.s.", "ph.d.",
    "q.e.d.", "q.v.", "qq.v.", "r.h.s.", "s.l.", "s.s.", "s.t.", "u.k.", "u.s.", "w.e.f.", "w.l.o.g.", "w.r.t.",
];

/// Reports whether `prefix` ends with a dotted abbreviation in `DOTTED_ABBREVIATIONS`, ignoring trailing closing marks.
fn ends_with_dotted_abbreviation(prefix: &str) -> bool {
    let trimmed = prefix.trim_end_matches(CLOSERS);
    let token = trimmed
        .rsplit(|ch: char| {
            ch.is_whitespace()
                || matches!(
                    ch,
                    '(' | '[' | '{' | '<' | '"' | '\'' | '\u{201c}' | '\u{2018}' | '\u{ab}' | '`' | '-' | '/'
                )
        })
        .next()
        .unwrap_or("");
    DOTTED_ABBREVIATIONS.iter().any(|abbrev| token.eq_ignore_ascii_case(abbrev))
}

/// Splits after a stop that follows one lowercase letter, such as in `... of s.` or `a.h.`.
/// A space and a capital, `*` or `(` must follow the stop.
/// Known dotted abbreviations such as `e.g.`, `i.e.` and `a.m.` stay unsplit.
fn split_after_variable(text: &str, spans: Vec<Span>) -> Vec<Span> {
    static VARIABLE: OnceLock<Regex> = OnceLock::new();
    let variable = VARIABLE.get_or_init(|| compile(r"(?<!\w)[a-z]\.(?=\s+[A-Z*(])"));
    split_at_matches(text, spans, variable)
}

/// Splits after a stop and closing brackets or quotation marks when a space and a capital or `*` follow.
/// A stop after a dotted abbreviation in `DOTTED_ABBREVIATIONS` is not a boundary.
fn split_after_closer(text: &str, spans: Vec<Span>) -> Vec<Span> {
    static CLOSER: OnceLock<Regex> = OnceLock::new();
    let closer = CLOSER.get_or_init(|| compile(r#"[.?!\u{2026}]["')\]\u{201d}\u{2019}]+(?=\s+[A-Z*])"#));
    split_at_matches(text, spans, closer)
}

/// Splits each span at the end of each match of `pattern`, except after a quoted stop or a dotted abbreviation.
/// A boundary reads no text outside its span.
fn split_at_matches(text: &str, spans: Vec<Span>, pattern: &Regex) -> Vec<Span> {
    let mut split_spans = Vec::with_capacity(spans.len());
    for span in spans {
        let span_start = span.start.get();
        let span_end = span.end.get();
        let slice = &text[span_start..span_end];
        let mut segment_start = span_start;
        for hit in pattern.find_iter(slice).flatten() {
            let match_end = span_start + hit.end();
            let prefix = &text[span_start..match_end];
            if quotes_a_stop(prefix) || ends_with_dotted_abbreviation(prefix) {
                continue;
            }
            split_spans.push(Span::from_bytes(segment_start, match_end));
            let remaining = &text[match_end..span_end];
            segment_start = match_end + (remaining.len() - remaining.trim_start().len());
        }
        split_spans.push(Span::from_bytes(segment_start, span_end));
    }
    split_spans
}

#[expect(clippy::expect_used, reason = "compiled from a static literal pattern")]
fn compile(pattern: &str) -> Regex {
    Regex::new(pattern).expect("static pattern")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sentence_texts(text: &str) -> Vec<&str> {
        sentences(text).iter().map(|span| &text[span.byte_range()]).collect()
    }

    #[test]
    fn a_piece_without_a_word_decorates_the_sentence_before_it() {
        assert_eq!(sentence_texts("Read the book. ::"), ["Read the book. ::"]);
        assert_eq!(sentence_texts("Open the app at that URL. \u{2728}"), ["Open the app at that URL. \u{2728}"]);
        assert_eq!(sentence_texts("This is a hard limit. ===="), ["This is a hard limit. ===="]);
        // The mask of code counts as a word, so a sentence of code alone stays a sentence.
        assert_eq!(sentence_texts("Call it so. *****."), ["Call it so.", "*****."]);
        // If a span without a word has text after it on its line, that span is a label of the next sentence.
        assert_eq!(sentence_texts("It ends.\n'!'  When used, it stays."), ["It ends.", "'!'  When used, it stays."]);
    }

    #[test]
    fn splits_two_sentences() {
        assert_eq!(sentence_texts("Read the book. Then write the code."), ["Read the book.", "Then write the code."]);
    }

    #[test]
    fn spans_are_trimmed_and_exact() {
        let text = "  One.  Two.\n";
        let spans = sentences(text);
        assert_eq!(spans, [Span::from_bytes(2, 6), Span::from_bytes(8, 12)]);
    }

    #[test]
    fn empty_text_has_no_sentence() {
        assert_eq!(sentences("").len(), 0);
        assert_eq!(sentences(" \n ").len(), 0);
    }

    #[test]
    fn spans_end_on_character_boundaries() {
        let text = "Größe ist wichtig. Ünï ends here.\n한글 문장입니다. 다음 문장.";
        for span in sentences(text) {
            assert!(text.is_char_boundary(span.start.get()) && text.is_char_boundary(span.end.get()));
        }
    }

    #[test]
    fn a_stop_with_no_space_after_it_ends_no_sentence() {
        assert_eq!(
            sentence_texts("If fmt.Sscan thinks so, call os.Exit now."),
            ["If fmt.Sscan thinks so, call os.Exit now."]
        );
        assert_eq!(
            sentence_texts("Deprecated: Use SourceFile.ProtoReflect.Descriptor instead."),
            ["Deprecated: Use SourceFile.ProtoReflect.Descriptor instead."]
        );
    }

    #[test]
    fn a_boundary_after_no_stop_merges() {
        assert_eq!(sentence_texts("The value (1 - s) / s is small."), ["The value (1 - s) / s is small."]);
    }

    #[test]
    fn an_ellipsis_after_a_space_ends_no_sentence() {
        assert_eq!(sentence_texts("******* ... ******** is code."), ["******* ... ******** is code."]);
        assert_eq!(sentence_texts("Read a \u{2026} Then go."), ["Read a \u{2026} Then go."]);
        assert_eq!(sentence_texts("It waits... Then it runs."), ["It waits...", "Then it runs."]);
    }

    #[test]
    fn a_stop_that_quotes_enclose_ends_no_sentence() {
        assert_eq!(sentence_texts("Use '.' (the dot) to join."), ["Use '.' (the dot) to join."]);
        assert_eq!(sentence_texts("It may hold '?' or '#'."), ["It may hold '?' or '#'."]);
        assert_eq!(sentence_texts("Type \"!\" Then wait."), ["Type \"!\" Then wait."]);
        assert_eq!(sentence_texts("Use \u{201c}...\u{201d} Then stop."), ["Use \u{201c}...\u{201d} Then stop."]);
        assert_eq!(sentence_texts("The stop is '.'. Then it ends."), ["The stop is '.'.", "Then it ends."]);
        assert_eq!(sentence_texts("He said 'go.' Then he left."), ["He said 'go.'", "Then he left."]);
    }

    #[test]
    fn a_boundary_before_a_continuation_merges() {
        assert_eq!(
            sentence_texts("It reads \\\\wsl.localhost\\x. , the window opens."),
            ["It reads \\\\wsl.localhost\\x. , the window opens."]
        );
    }

    #[test]
    fn a_stop_after_one_lowercase_letter_ends_a_sentence_before_a_capital() {
        assert_eq!(
            sentence_texts("It escapes the data s.\nThe rest follows."),
            ["It escapes the data s.", "The rest follows."]
        );
        assert_eq!(sentence_texts("Weighted by w.\n*****"), ["Weighted by w.", "*****"]);
        assert_eq!(sentence_texts("Weighted by w.\n(Then more.)"), ["Weighted by w.", "(Then more.)"]);
    }

    #[test]
    fn a_stop_after_a_letter_that_ends_a_longer_word_or_a_dotted_abbreviation_stays_unsplit() {
        for text in [
            "It has ab. Then more.",
            "Use e.g. Rust for this.",
            "E.g. Rust works here.",
            "Use i.e. Rust for this.",
            "Starts at 9 a.m. Today.",
            "ISO/IEC 8859-1 a.k.a. ISO 8859-1.",
            "Shift s.t. ***** fits.",
            "See ph.d. Thesis notes.",
            "Compare q.v. Smith and n.d. Notes.",
        ] {
            let whole = vec![Span::from_bytes(0, text.len())];
            assert_eq!(split_after_variable(text, whole.clone()), whole, "{text}");
        }
    }

    #[test]
    fn a_stop_after_a_dotted_one_letter_word_ends_a_sentence_before_a_capital() {
        assert_eq!(
            sentence_texts("It is defined in a.h. The next sentence."),
            ["It is defined in a.h.", "The next sentence."]
        );
        assert_eq!(
            sentence_texts("Defined in sys/elf_common.h. The hardware keys follow."),
            ["Defined in sys/elf_common.h.", "The hardware keys follow."]
        );
        assert_eq!(sentence_texts("It has a.b. Then more."), ["It has a.b.", "Then more."]);
    }

    #[test]
    fn a_stop_and_a_closing_bracket_end_a_sentence_before_a_capital() {
        assert_eq!(
            sentence_texts("It strokes (clamping, normalizing, etc.)\nOnly one should be set."),
            ["It strokes (clamping, normalizing, etc.)", "Only one should be set."]
        );
        assert_eq!(sentence_texts("He said \"stop.\" Then he left."), ["He said \"stop.\"", "Then he left."]);
        assert_eq!(
            sentence_texts("See the notes (4.4.5). Never run plain *****."),
            ["See the notes (4.4.5).", "Never run plain *****."]
        );
    }

    #[test]
    fn dotted_abbreviations_in_brackets_end_no_sentence() {
        assert_eq!(sentence_texts("Use a tool (e.g.) Some tools work."), ["Use a tool (e.g.) Some tools work."]);
        assert_eq!(sentence_texts("Use a tool (i.e.) Some tools work."), ["Use a tool (i.e.) Some tools work."]);
        assert_eq!(sentence_texts("Runs at 9 (a.m.) Then stops."), ["Runs at 9 (a.m.) Then stops."]);
    }

    #[test]
    fn an_abbreviation_ends_no_sentence() {
        for text in [
            "See Sgt. Pepper for the details of it.",
            "Ask Gov. Smith for the details of it.",
            "Read No. 5 for the details of it.",
            "Climb Mt. Everest for the details of it.",
            "Knuth et al. describe the method in this book.",
            "See Jain (1991, ch. 19) for this method.",
            "Read ch. 3 first.",
            "Read Chap. 3 first.",
            "Solve Eq. 3 first.",
            "Solve Eq. (3) first.",
            "Read Refs. [3, 4] first.",
            "Solve eqn. 3 first.",
            "Compare this, cf. Smith for the details.",
            "Compare Smith vs. Jones for the details.",
            "It takes approx. two seconds.",
            "It takes approx. 5 seconds.",
            "It takes Approx. two seconds.",
        ] {
            assert_eq!(sentence_texts(text), [text], "{text}");
        }
        assert_eq!(
            sentence_texts("It takes 5 seconds (approx.). Next it exits."),
            ["It takes 5 seconds (approx.).", "Next it exits."]
        );
        assert_eq!(
            sentence_texts("The next character is ch. The loop reads it."),
            ["The next character is ch.", "The loop reads it."]
        );
    }
}
