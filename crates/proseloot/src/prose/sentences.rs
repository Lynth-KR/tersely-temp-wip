// SPDX-License-Identifier: MIT
//! This module splits the text of a unit into English sentences.
//!
//! sentencex gives the first boundaries, and five corrections move them where proseloot reads a sentence end.

use std::sync::OnceLock;

use fancy_regex::Regex;

use crate::document::Span;

/// Characters that can close a sentence after its stop.
/// A boundary reads the text before them.
const CLOSERS: &[char] = &[')', ']', '}', '"', '\'', '\u{201d}', '\u{2019}', '\u{bb}', '*', '`'];

/// Returns the sentences of `text` as byte spans without their surrounding whitespace.
#[must_use]
pub fn sentences(text: &str) -> Vec<Span> {
    let spans = raw(text);
    let spans = merge(text, spans);
    let spans = split_after_variable(text, spans);
    split_after_closer(text, spans)
}

/// Returns the spans of sentencex, trimmed.
/// sentencex gives a span the whitespace after its sentence.
fn raw(text: &str) -> Vec<Span> {
    sentencex::get_sentence_boundaries("en", text)
        .iter()
        .filter_map(|boundary| {
            let piece = &text[boundary.start_byte..boundary.end_byte];
            let body = piece.trim();
            if body.is_empty() {
                return None;
            }
            let start = boundary.start_byte + (piece.len() - piece.trim_start().len());
            Some(Span::new(start, start + body.len()))
        })
        .collect()
}

/// Joins a span to the one before it in five cases.
/// No space follows the stop (`os.Exit`).
/// The span before ends in no stop (a list marker).
/// The span before ends in an ellipsis after a space, which omits words inside a sentence (`<pre> ... </pre>`).
/// The span before ends in a stop that quotes enclose, which names the character (`Use '.' (the dot)`).
/// The span begins with a closing bracket, `,` or `;`.
fn merge(text: &str, spans: Vec<Span>) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::with_capacity(spans.len());
    for span in spans {
        let Some(prev) = out.last_mut() else {
            out.push(span);
            continue;
        };
        let glued = prev.end == span.start;
        let before = text[prev.start..prev.end].trim_end_matches(CLOSERS);
        let ends_in_stop = matches!(before.chars().next_back(), Some('.' | '?' | '!' | '\u{2026}'));
        let continues = matches!(text[span.start..].chars().next(), Some(',' | ';' | ')' | ']' | '}'));
        let gap = before.strip_suffix("...").or_else(|| before.strip_suffix('\u{2026}'));
        let omits = gap.is_some_and(|rest| rest.ends_with(char::is_whitespace));
        let quoted = quotes_a_stop(&text[prev.start..prev.end]);
        if glued || !ends_in_stop || omits || quoted || continues {
            prev.end = span.end;
        } else {
            out.push(span);
        }
    }
    out
}

/// Returns whether `text` ends in stops that a pair of quotes encloses, such as `'.'` or `\u{201c}?\u{201d}`.
fn quotes_a_stop(text: &str) -> bool {
    const PAIRS: &[(char, char)] = &[('\'', '\''), ('"', '"'), ('\u{2018}', '\u{2019}'), ('\u{201c}', '\u{201d}')];
    let Some(close) = text.chars().next_back() else {
        return false;
    };
    let rest = &text[..text.len() - close.len_utf8()];
    let inner = rest.trim_end_matches(['.', '?', '!', '\u{2026}']);
    inner.len() < rest.len() && PAIRS.iter().any(|&(open, end)| end == close && inner.ends_with(open))
}

/// Splits after a stop that follows one lowercase letter (`... of s.` and a capital on the next line).
fn split_after_variable(text: &str, spans: Vec<Span>) -> Vec<Span> {
    static VARIABLE: OnceLock<Regex> = OnceLock::new();
    let variable = VARIABLE.get_or_init(|| compile(r"(?<![\w.])[a-z]\.(?=\s+[A-Z*(])"));
    split_at_matches(text, spans, variable, false)
}

/// Splits after a stop and closing brackets or quotes when a space and a capital or `*` follow.
/// A stop after `e.g.` or `i.e.` is no boundary.
fn split_after_closer(text: &str, spans: Vec<Span>) -> Vec<Span> {
    static CLOSER: OnceLock<Regex> = OnceLock::new();
    let closer = CLOSER.get_or_init(|| compile(r#"[.?!\u{2026}]["')\]\u{201d}\u{2019}]+(?=\s+[A-Z*])"#));
    split_at_matches(text, spans, closer, true)
}

/// Splits each span at the end of each match of `pattern`, except after a stop that quotes enclose.
/// A boundary reads no text outside its span.
fn split_at_matches(text: &str, spans: Vec<Span>, pattern: &Regex, skip_latin_abbreviation: bool) -> Vec<Span> {
    static LATIN: OnceLock<Regex> = OnceLock::new();
    let latin = LATIN.get_or_init(|| compile(r#"(?i)(?:e\.g|i\.e)\.[)\]"']*$"#));
    let mut out = Vec::with_capacity(spans.len());
    for span in spans {
        let piece = &text[span.start..span.end];
        let mut current = span.start;
        for found in pattern.find_iter(piece).flatten() {
            let end = span.start + found.end();
            let before = &text[span.start..end];
            if quotes_a_stop(before) || skip_latin_abbreviation && latin.is_match(before).unwrap_or(false) {
                continue;
            }
            out.push(Span::new(current, end));
            let rest = &text[end..span.end];
            current = end + (rest.len() - rest.trim_start().len());
        }
        out.push(Span::new(current, span.end));
    }
    out
}

#[expect(clippy::expect_used, reason = "compiled from a static literal pattern")]
fn compile(pattern: &str) -> Regex {
    Regex::new(pattern).expect("static pattern")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pieces(text: &str) -> Vec<&str> {
        sentences(text).iter().map(|span| &text[span.start..span.end]).collect()
    }

    #[test]
    fn splits_two_sentences() {
        assert_eq!(pieces("Read the book. Then write the code."), ["Read the book.", "Then write the code."]);
    }

    #[test]
    fn spans_are_trimmed_and_exact() {
        let text = "  One.  Two.\n";
        let spans = sentences(text);
        assert_eq!(spans, [Span::new(2, 6), Span::new(8, 12)]);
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
            assert!(text.is_char_boundary(span.start) && text.is_char_boundary(span.end));
        }
    }

    #[test]
    fn a_stop_with_no_space_after_it_ends_no_sentence() {
        assert_eq!(pieces("If fmt.Sscan thinks so, call os.Exit now."), ["If fmt.Sscan thinks so, call os.Exit now."]);
        assert_eq!(
            pieces("Deprecated: Use SourceFile.ProtoReflect.Descriptor instead."),
            ["Deprecated: Use SourceFile.ProtoReflect.Descriptor instead."]
        );
    }

    #[test]
    fn a_boundary_after_no_stop_goes() {
        assert_eq!(pieces("The value (1 - s) / s is small."), ["The value (1 - s) / s is small."]);
    }

    #[test]
    fn an_ellipsis_after_a_space_ends_no_sentence() {
        assert_eq!(pieces("******* ... ******** is code."), ["******* ... ******** is code."]);
        assert_eq!(pieces("Read a \u{2026} Then go."), ["Read a \u{2026} Then go."]);
        assert_eq!(pieces("It waits... Then it runs."), ["It waits...", "Then it runs."]);
    }

    #[test]
    fn a_stop_that_quotes_enclose_ends_no_sentence() {
        assert_eq!(pieces("Use '.' (the dot) to join."), ["Use '.' (the dot) to join."]);
        assert_eq!(pieces("It may hold '?' or '#'."), ["It may hold '?' or '#'."]);
        assert_eq!(pieces("Type \"!\" Then wait."), ["Type \"!\" Then wait."]);
        assert_eq!(pieces("Use \u{201c}...\u{201d} Then stop."), ["Use \u{201c}...\u{201d} Then stop."]);
        assert_eq!(pieces("The stop is '.'. Then it ends."), ["The stop is '.'.", "Then it ends."]);
        assert_eq!(pieces("He said 'go.' Then he left."), ["He said 'go.'", "Then he left."]);
    }

    #[test]
    fn a_boundary_before_a_continuation_goes() {
        assert_eq!(
            pieces("It reads \\\\wsl.localhost\\x. , the window opens."),
            ["It reads \\\\wsl.localhost\\x. , the window opens."]
        );
    }

    #[test]
    fn a_stop_after_one_lowercase_letter_ends_a_sentence_before_a_capital() {
        assert_eq!(
            pieces("It escapes the data s.\nThe rest follows."),
            ["It escapes the data s.", "The rest follows."]
        );
        assert_eq!(pieces("Weighted by w.\n*****"), ["Weighted by w.", "*****"]);
        assert_eq!(pieces("Weighted by w.\n(Then more.)"), ["Weighted by w.", "(Then more.)"]);
    }

    #[test]
    fn a_stop_after_a_letter_that_ends_a_longer_word_or_a_dotted_pair_is_no_variable() {
        for text in ["It has ab. Then more.", "It has a.b. Then more."] {
            let whole = vec![Span::new(0, text.len())];
            assert_eq!(split_after_variable(text, whole.clone()), whole, "{text}");
        }
    }

    #[test]
    fn a_stop_and_a_closing_bracket_end_a_sentence_before_a_capital() {
        assert_eq!(
            pieces("It strokes (clamping, normalizing, etc.)\nOnly one should be set."),
            ["It strokes (clamping, normalizing, etc.)", "Only one should be set."]
        );
        assert_eq!(pieces("He said \"stop.\" Then he left."), ["He said \"stop.\"", "Then he left."]);
        assert_eq!(
            pieces("See the notes (4.4.5). Never run plain *****."),
            ["See the notes (4.4.5).", "Never run plain *****."]
        );
    }

    #[test]
    fn e_g_and_i_e_in_brackets_end_no_sentence() {
        assert_eq!(pieces("Use a tool (e.g.) Some tools work."), ["Use a tool (e.g.) Some tools work."]);
        assert_eq!(pieces("Use a tool (i.e.) Some tools work."), ["Use a tool (i.e.) Some tools work."]);
    }

    #[test]
    fn the_abbreviations_of_proseloot_end_no_sentence() {
        for text in [
            "See Sgt. Pepper for the details of it.",
            "Ask Gov. Smith for the details of it.",
            "Read No. 5 for the details of it.",
            "Climb Mt. Everest for the details of it.",
            "Knuth et al. describe the method in this book.",
            "See Jain (1991, ch. 19) for this method.",
            "Compare this, cf. Smith for the details.",
            "Compare Smith vs. Jones for the details.",
        ] {
            assert_eq!(pieces(text), [text], "{text}");
        }
    }
}
