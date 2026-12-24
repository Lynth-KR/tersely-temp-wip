// SPDX-License-Identifier: MIT

use std::ops::Range;

use super::super::rule::{Examples, Hit, Matcher, Meta, Rule, RuleScope};
use super::super::unit::UnitText;
use crate::outcome::diagnostic::{Explanation, Severity};

pub(super) static CODE_NAME: Rule = Rule {
    meta: Meta {
        name: "code-name",
        reports_as: None,
        description: "A name of code without the mark that its format has for code.",
        explanation: Explanation {
            coverage: &[
                "The rule reports a name of code without the mark that its format has for code.",
                "",
                "These forms are names of code:",
                "",
                "- A word that contains `_`, such as `load_glyph`",
                "- A word with a capital after a small letter, such as `setState`",
                "- A path with `::`, such as `std::vector`",
                "- A call, such as `run()`",
                "",
                "These texts are no findings:",
                "",
                "- A word without `_` that starts with two capitals, such as `XMLHttpRequest`",
                "- The names in the default `doc-valid-idents` of clippy, such as `GitHub`, `macOS` and `NaN`, and other names of products",
                "- A name in text where its format reads no mark, such as front matter, the help of PowerShell or the summary of a PHPDoc comment",
                "- In a Go doc comment, an unexported name, and the name of the declaration at the start of the comment",
                "",
                "An exception exempts only itself, so the rule reports `load_glyph` in `FreeType::load_glyph`.",
            ],
            reason: &[
                "With the mark, a reader distinguishes a name of code from a word, and the other rules read the name as code.",
            ],
            resolution: &[
                "Mark the name as its format does:",
                "",
                "- Backticks in Markdown and in a plain comment",
                "- `{@code ...}` in Javadoc",
                "- `<c>...</c>` in the XML documentation of C#",
                "- Double backticks in reStructuredText",
                "- `<code>...</code>` in an HTML block",
                "- A doc link, such as `[Reader]`, in a Go doc comment",
                "",
                "If the name is the name of a product, add it to `token-ignores`.",
            ],
        },
        message: "'%s' looks like a name of code: mark it as code",
        severity: Severity::Suggestion,
        applies_to: RuleScope::All,
        examples: Examples {
            positive: &[
                "Call ordered_neighbour first.",
                "Pass neighbourCount to the solver.",
                "Read std::vector and run() here.",
                "Skip _private in the list.",
                "Pass fontTools의 option.",
                "Call FreeType::load_glyph here.",
            ],
            negative: &[
                "Call `ordered_neighbour` first.",
                "Push the code to GitHub and PyPI.",
                "Read https://example.com/a_b first.",
                "Use Python 3.11 on macOS.",
                "A value of NaN marks a bound that is not set, and the run takes 2 GiB, 64 KiB or 4 MiB.",
                "Build it for x86_64 with MinGW, and read the CommonMark spec.",
                "Use FreeType에서 the glyph.",
                "Open FreeType::Face and GitHub::api here.",
            ],
        },
    },
    matcher: &MATCHER,
};

/// These names of products and standards have the shape of a name of code and are not findings.
const EXEMPT_NAMES: &[&str] = &[
    "GitHub",
    "GitLab",
    "JavaScript",
    "TypeScript",
    "CoffeeScript",
    "PowerShell",
    "WebAssembly",
    "WebGL",
    "WebGPU",
    "WebKit",
    "WebSocket",
    "WebSockets",
    "YouTube",
    "LinkedIn",
    "PostgreSQL",
    "MySQL",
    "MariaDB",
    "MongoDB",
    "SQLite",
    "NumPy",
    "SciPy",
    "PyPI",
    "PyTorch",
    "TensorFlow",
    "OpenAI",
    "OpenGL",
    "OpenMP",
    "OpenSSL",
    "OpenSSH",
    "OpenType",
    "TrueType",
    "FreeType",
    "HarfBuzz",
    "FreeBSD",
    "NetBSD",
    "OpenBSD",
    "DirectX",
    "CMake",
    "LaTeX",
    "BibTeX",
    "TeX",
    "IntelliJ",
    "JetBrains",
    "DevOps",
    "OAuth",
    "GraphQL",
    "IPv4",
    "IPv6",
    "macOS",
    "iOS",
    "iPadOS",
    "iPhone",
    "iPad",
    "tvOS",
    "watchOS",
    "visionOS",
    "eBay",
    "McDonald",
    "KiB",
    "MiB",
    "GiB",
    "TiB",
    "PiB",
    "EiB",
    "MHz",
    "GHz",
    "THz",
    "AccessKit",
    "CoAP",
    "CoreFoundation",
    "CoreGraphics",
    "CoreText",
    "Direct2D",
    "Direct3D",
    "DirectWrite",
    "ECMAScript",
    "GPLv2",
    "GPLv3",
    "InfiniBand",
    "RoCE",
    "ClojureScript",
    "PostScript",
    "PureScript",
    "PowerPC",
    "NaN",
    "NaNs",
    "OCaml",
    "OpenAL",
    "OpenDNS",
    "OpenStreetMap",
    "OpenTelemetry",
    "WebAuthn",
    "WebGL2",
    "WebRTC",
    "WebTransport",
    "WebP",
    "OpenExr",
    "YCbCr",
    "sRGB",
    "NixOS",
    "BibLaTeX",
    "MinGW",
    "CamelCase",
    "x86_64",
    "CommonMark",
];

static MATCHER: CodeNameMatcher = CodeNameMatcher;

/// This matcher scans the text for runs of ASCII letters, digits and `_`.
/// It reports a run with a code-name shape, and a path of runs that `::` joins.
struct CodeNameMatcher;

/// A `PathSegment` contains one identifier run of a code name and the brackets after it, such as `load_glyph` or
/// `vector<T>`.
struct PathSegment {
    identifier_range: Range<usize>,
    /// The field `end_byte` is the end of the identifier run and of the brackets after it.
    end_byte: usize,
}

fn is_identifier_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn identifier_run_end(bytes: &[u8], start_byte: usize) -> usize {
    start_byte + bytes[start_byte..].iter().take_while(|&&byte| is_identifier_byte(byte)).count()
}

/// Returns the end of the pair of brackets that opens at `open_byte`, or `None`.
///
/// A `<` pair contains one level of `<>` pairs, as `vector<vec<T>>` does, and a `(` or `{` pair contains none.
/// The rule accepts a missed part of a name rather than a false finding, which a depth counter can produce.
/// The author must mark a name with deeper generics as code.
fn bracket_pair_end(bytes: &[u8], open_byte: usize) -> Option<usize> {
    let next_bracket_byte = |search_start: usize, marks: [u8; 2]| {
        bytes.get(search_start..)?.iter().position(|byte| marks.contains(byte)).map(|offset| search_start + offset)
    };
    match bytes.get(open_byte)? {
        b'(' => next_bracket_byte(open_byte + 1, *b"()").filter(|&close| bytes[close] == b')').map(|close| close + 1),
        b'{' => next_bracket_byte(open_byte + 1, *b"{}").filter(|&close| bytes[close] == b'}').map(|close| close + 1),
        b'<' => {
            let mut search_start = open_byte + 1;
            loop {
                let bracket_byte = next_bracket_byte(search_start, *b"<>")?;
                if bytes[bracket_byte] == b'>' {
                    return Some(bracket_byte + 1);
                }
                let inner_close_byte =
                    next_bracket_byte(bracket_byte + 1, *b"<>").filter(|&close| bytes[close] == b'>')?;
                search_start = inner_close_byte + 1;
            }
        }
        _ => None,
    }
}

/// Reports whether the run `run`, which `after` follows, has the shape of a name of code by itself.
///
/// The shapes include a `_` after the first letter, a leading `_`, and a call `run()`.
/// A leading `_` counts only if the run contains another character.
/// A run with a `_` after the first letter has the shape only if it ends in a letter or a digit.
/// A capital after small letters is a shape, and so is a capital after a capital and small letters or digits.
fn has_code_name_shape(run: &[u8], after: &[u8]) -> bool {
    let (first, last) = (run[0], run[run.len() - 1]);
    // `a_` is not a name of code, because `doc_markdown` of clippy ignores a `_` at the end of a word.
    let is_snake_case = first.is_ascii_alphabetic() && last.is_ascii_alphanumeric() && run[1..].contains(&b'_');
    let has_leading_underscore = first == b'_' && run.iter().any(|&byte| byte != b'_');
    let leading_lowercase_count = run.iter().take_while(|byte| byte.is_ascii_lowercase()).count();
    let is_camel_case =
        leading_lowercase_count > 0 && run.get(leading_lowercase_count).is_some_and(u8::is_ascii_uppercase);
    let lowercase_or_digit_count =
        run[1..].iter().take_while(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()).count();
    let is_pascal_case = first.is_ascii_uppercase()
        && lowercase_or_digit_count > 0
        && run.get(1 + lowercase_or_digit_count).is_some_and(u8::is_ascii_uppercase);
    let is_function_call = (first.is_ascii_alphabetic() || first == b'_') && after.starts_with(b"()");
    is_snake_case || has_leading_underscore || is_camel_case || is_pascal_case || is_function_call
}

impl Matcher for CodeNameMatcher {
    fn prepare(&self) {}

    fn find(&self, unit: &UnitText<'_>, hits: &mut Vec<Hit>) {
        let text = unit.text;
        let bytes = text.as_bytes();
        let mut cursor = 0;
        while let Some(offset) =
            bytes.get(cursor..).and_then(|rest| rest.iter().position(|&byte| is_identifier_byte(byte)))
        {
            let identifier_start_byte = cursor + offset;
            let identifier_end_byte = identifier_run_end(bytes, identifier_start_byte);
            cursor = identifier_end_byte;
            let starts_path = bytes[identifier_end_byte..].starts_with(b"::")
                && bytes.get(identifier_end_byte + 2).is_some_and(|&byte| is_identifier_byte(byte));
            if !starts_path
                && !has_code_name_shape(
                    &bytes[identifier_start_byte..identifier_end_byte],
                    &bytes[identifier_end_byte..],
                )
            {
                continue;
            }
            let mut segments = vec![PathSegment {
                identifier_range: identifier_start_byte..identifier_end_byte,
                end_byte: identifier_end_byte,
            }];
            while let Some(segment) = segments.last_mut() {
                if let Some(bracket_end) = bracket_pair_end(bytes, segment.end_byte) {
                    segment.end_byte = bracket_end;
                } else if bytes[segment.end_byte..].starts_with(b"::")
                    && bytes.get(segment.end_byte + 2).is_some_and(|&byte| is_identifier_byte(byte))
                {
                    let next_identifier_start_byte = segment.end_byte + 2;
                    let next_identifier_end_byte = identifier_run_end(bytes, next_identifier_start_byte);
                    segments.push(PathSegment {
                        identifier_range: next_identifier_start_byte..next_identifier_end_byte,
                        end_byte: next_identifier_end_byte,
                    });
                } else {
                    break;
                }
            }
            cursor = segments.last().map_or(identifier_end_byte, |segment| segment.end_byte);
            report_segments(text, &segments, hits);
        }
    }
}

/// Adds each stretch of `segments` that is a name to `hits`.
///
/// A segment that is an exception exempts itself and splits the name.
/// Each stretch of segments between two exceptions is a name, if it is a path or a segment has a shape of its own.
fn report_segments(text: &str, segments: &[PathSegment], hits: &mut Vec<Hit>) {
    let is_exempt = |segment: &PathSegment| EXEMPT_NAMES.contains(&&text[segment.identifier_range.clone()]);
    for stretch in segments.chunk_by(|a, b| is_exempt(a) == is_exempt(b)) {
        let (Some(first), Some(last)) = (stretch.first(), stretch.last()) else {
            continue;
        };
        if is_exempt(first) {
            continue;
        }
        let bytes = text.as_bytes();
        let has_own_shape = stretch.iter().any(|segment| {
            has_code_name_shape(&bytes[segment.identifier_range.clone()], &bytes[segment.identifier_range.end..])
        });
        if stretch.len() > 1 || has_own_shape {
            hits.push(Hit::new(first.identifier_range.start..last.end_byte));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::{Scope, sentences};

    fn matched_texts(text: &str) -> Vec<&str> {
        let spans = sentences(text);
        let unit = UnitText::new(text, Scope::Paragraph, &spans);
        let mut hits = Vec::new();
        MATCHER.find(&unit, &mut hits);
        hits.iter().map(|hit| &text[hit.range.clone()]).collect()
    }

    #[test]
    fn a_run_with_a_shape_of_a_name_is_a_finding_and_a_plain_word_is_none() {
        assert_eq!(
            matched_texts("Use foo_bar, _x, fooBar, FooBar, run(), a::b and Foo, NaN, foo, A_B, a_, _."),
            ["foo_bar", "_x", "fooBar", "FooBar", "run()", "a::b", "A_B"]
        );
        assert_eq!(matched_texts("Skip a_, _, __, foo bar, Foo, 1_a."), Vec::<&str>::new());
    }

    #[test]
    fn a_name_includes_its_paths_and_brackets() {
        assert_eq!(
            matched_texts("Call std::vector<vec<T>>::iterator(a, b) and a_b{c} now."),
            ["std::vector<vec<T>>::iterator(a, b)", "a_b{c}"]
        );
        assert_eq!(
            matched_texts("Call a_b(c)d_e and a_b(c and a_b<<<T>>> too and a_b<<T>>."),
            ["a_b(c)", "d_e", "a_b", "a_b", "a_b<<T>>"]
        );
    }

    #[test]
    fn an_exception_exempts_only_itself() {
        assert_eq!(matched_texts("Call FreeType::load_glyph here."), ["load_glyph"]);
        assert_eq!(matched_texts("Open FreeType::Face, GitHub::api and PyPI and macOS()."), Vec::<&str>::new());
        assert_eq!(matched_texts("Use a_b::GitHub::c_d and std::FreeType::load()."), ["a_b", "c_d", "load()"]);
        assert_eq!(matched_texts("Use load_glyph(GitHub) here."), ["load_glyph(GitHub)"]);
    }

    #[test]
    fn a_letter_outside_ascii_ends_the_run() {
        assert_eq!(matched_texts("Pass fontTools의 option, foo_bar한 and FreeType에서."), ["fontTools", "foo_bar"]);
    }
}
