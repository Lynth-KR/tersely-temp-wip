// SPDX-License-Identifier: MIT

use super::super::rule::{Examples, Hit, Matcher, Meta, Reads, Rule};
use super::super::unit::UnitText;
use crate::diagnostic::Severity;

pub(super) static CODE_NAME: Rule = Rule {
    meta: Meta {
        name: "CodeName",
        reports_as: None,
        description: "A name of code outside backticks.",
        notes: &[
            "A name of code outside backticks, as clippy's `doc_markdown` finds it.",
            "A word with an underscore, a capital after a small letter, a `::` path or a call is a name of code.",
            "A name takes the `::` parts and the pairs of `<>`, `()` and `{}` after it.",
            "Then a pair of backticks around the match holds the whole name.",
            "The exceptions are the default `doc-valid-idents` of clippy (`clippy_config/src/conf.rs`), each one of them, and other",
            "product names that have a capital after a small letter.",
            "An exception exempts only itself, so `FreeType::load_glyph` reports `load_glyph`.",
            "A project adds its own names to `token-ignores`.",
            "A name is a run of ASCII letters, digits and `_`, so a particle after a name, such as `FreeType에서`, does not join the name.",
        ],
        message: "'%s' looks like a name of code: put it in backticks.",
        level: Severity::Suggestion,
        reads: Reads::Default,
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

/// The names that are no finding, which clippy and other products spell with a capital after a small letter.
const EXEMPT: &[&str] = &[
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

/// Scans the text for the runs of ASCII letters, digits and `_`, and reports a run that has the shape of a name.
struct CodeNameMatcher;

/// One run of a name and the brackets after it: `load_glyph` or `vector<T>`.
struct Part {
    /// The range of the run.
    run: (usize, usize),
    /// The end of the run and of the brackets after it.
    end: usize,
}

fn is_ident(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Returns the end of the run of identifier characters that starts at `start`.
fn run_end(bytes: &[u8], start: usize) -> usize {
    start + bytes[start..].iter().take_while(|&&byte| is_ident(byte)).count()
}

/// Returns the end of the pair of brackets that opens at `at`, or `None`.
///
/// A `<` pair holds one level of `<>` pairs, a `(` or `{` pair holds none.
fn pair_end(bytes: &[u8], at: usize) -> Option<usize> {
    let next = |from: usize, marks: [u8; 2]| {
        bytes.get(from..)?.iter().position(|byte| marks.contains(byte)).map(|offset| from + offset)
    };
    match bytes.get(at)? {
        b'(' => next(at + 1, *b"()").filter(|&close| bytes[close] == b')').map(|close| close + 1),
        b'{' => next(at + 1, *b"{}").filter(|&close| bytes[close] == b'}').map(|close| close + 1),
        b'<' => {
            let mut from = at + 1;
            loop {
                let mark = next(from, *b"<>")?;
                if bytes[mark] == b'>' {
                    return Some(mark + 1);
                }
                let inner = next(mark + 1, *b"<>").filter(|&close| bytes[close] == b'>')?;
                from = inner + 1;
            }
        }
        _ => None,
    }
}

/// Reports whether the run `run`, which `after` follows, has the shape of a name of code by itself.
///
/// The shapes are a `_` after the first letter, a leading `_`, and a call `run()`.
/// A capital after small letters is a shape, and so is a capital after a capital and small letters or digits.
fn has_shape(run: &[u8], after: &[u8]) -> bool {
    let (first, last) = (run[0], run[run.len() - 1]);
    let snake = first.is_ascii_alphabetic() && last.is_ascii_alphanumeric() && run[1..].contains(&b'_');
    let leading = first == b'_' && run.iter().any(|&byte| byte != b'_');
    let small = run.iter().take_while(|byte| byte.is_ascii_lowercase()).count();
    let camel = small > 0 && run.get(small).is_some_and(u8::is_ascii_uppercase);
    let digits = run[1..].iter().take_while(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()).count();
    let pascal = first.is_ascii_uppercase() && digits > 0 && run.get(1 + digits).is_some_and(u8::is_ascii_uppercase);
    let call = (first.is_ascii_alphabetic() || first == b'_') && after.starts_with(b"()");
    snake || leading || camel || pascal || call
}

impl Matcher for CodeNameMatcher {
    fn kind(&self) -> &'static str {
        "identifiers"
    }

    fn prepare(&self) {}

    fn find(&self, unit: &UnitText<'_>, out: &mut Vec<Hit>) {
        let text = unit.text;
        let bytes = text.as_bytes();
        let mut at = 0;
        while let Some(offset) = bytes.get(at..).and_then(|rest| rest.iter().position(|&byte| is_ident(byte))) {
            let start = at + offset;
            let end = run_end(bytes, start);
            at = end;
            let path = bytes[end..].starts_with(b"::") && bytes.get(end + 2).is_some_and(|&byte| is_ident(byte));
            if !path && !has_shape(&bytes[start..end], &bytes[end..]) {
                continue;
            }
            // The name is the run, then each `::` run and each pair of brackets after it.
            let mut parts = vec![Part { run: (start, end), end }];
            while let Some(part) = parts.last_mut() {
                if let Some(close) = pair_end(bytes, part.end) {
                    part.end = close;
                } else if bytes[part.end..].starts_with(b"::")
                    && bytes.get(part.end + 2).is_some_and(|&byte| is_ident(byte))
                {
                    let from = part.end + 2;
                    let to = run_end(bytes, from);
                    parts.push(Part { run: (from, to), end: to });
                } else {
                    break;
                }
            }
            at = parts.last().map_or(end, |part| part.end);
            report(text, &parts, out);
        }
    }
}

/// Adds the name `parts` to `out`.
///
/// A part that is an exception exempts itself and splits the name.
/// Each stretch of parts between two exceptions is a name, if it is a path or a part has a shape of its own.
fn report(text: &str, parts: &[Part], out: &mut Vec<Hit>) {
    let exempt = |part: &Part| EXEMPT.contains(&&text[part.run.0..part.run.1]);
    for stretch in parts.chunk_by(|a, b| exempt(a) == exempt(b)) {
        let (Some(first), Some(last)) = (stretch.first(), stretch.last()) else {
            continue;
        };
        if exempt(first) {
            continue;
        }
        let bytes = text.as_bytes();
        let own = stretch.iter().any(|part| has_shape(&bytes[part.run.0..part.run.1], &bytes[part.run.1..]));
        if stretch.len() > 1 || own {
            out.push(Hit::new(first.run.0, last.end));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::document::Scope;
    use crate::extract::prose::sentences::sentences;

    /// Returns the text of each hit of the rule in `text`.
    fn found(text: &str) -> Vec<&str> {
        let spans = sentences(text);
        let unit = UnitText::new(text, Scope::Paragraph, &spans);
        let mut hits = Vec::new();
        MATCHER.find(&unit, &mut hits);
        hits.iter().map(|hit| &text[hit.start..hit.end]).collect()
    }

    #[test]
    fn a_run_with_a_shape_of_a_name_is_a_finding_and_a_plain_word_is_none() {
        assert_eq!(
            found("Use foo_bar, _x, fooBar, FooBar, run(), a::b and Foo, NaN, foo, A_B, a_, _."),
            ["foo_bar", "_x", "fooBar", "FooBar", "run()", "a::b", "A_B"]
        );
        assert_eq!(found("Skip a_, _, __, foo bar, Foo, 1_a."), Vec::<&str>::new());
    }

    #[test]
    fn a_name_takes_its_paths_and_brackets() {
        assert_eq!(
            found("Call std::vector<vec<T>>::iterator(a, b) and a_b{c} now."),
            ["std::vector<vec<T>>::iterator(a, b)", "a_b{c}"]
        );
        assert_eq!(
            found("Call a_b(c)d_e and a_b(c and a_b<<<T>>> too and a_b<<T>>."),
            ["a_b(c)", "d_e", "a_b", "a_b", "a_b<<T>>"]
        );
    }

    #[test]
    fn an_exception_exempts_only_itself() {
        assert_eq!(found("Call FreeType::load_glyph here."), ["load_glyph"]);
        assert_eq!(found("Open FreeType::Face, GitHub::api and PyPI and macOS()."), Vec::<&str>::new());
        assert_eq!(found("Use a_b::GitHub::c_d and std::FreeType::load()."), ["a_b", "c_d", "load()"]);
        assert_eq!(found("Use load_glyph(GitHub) here."), ["load_glyph(GitHub)"]);
    }

    #[test]
    fn a_letter_outside_ascii_ends_the_run() {
        assert_eq!(found("Pass fontTools의 option, foo_bar한 and FreeType에서."), ["fontTools", "foo_bar"]);
    }
}
