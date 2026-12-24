// SPDX-License-Identifier: MIT AND Vim
//! This module ports the filetype detection of Vim v9.2.1531 for C, C++, Objective-C, Objective-C++ and `.inc` files.
//!
//! The rules originate from `runtime/filetype.vim` and `runtime/autoload/dist/ft.vim`.
//! This module ports `CheckObjCOrCpp`, `FTheader`, `FTm`, `FTmm`, `FTinc`, `IsObjectScriptRoutine` and `FTasmsyntax`,
//! and omits branches that depend on global variables of Vim.
//! `buffer_lines` ports the line splitting of `readfile` in `src/fileio.c`, which supplies lines to these functions.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;

use crate::parse::FileKind;
use crate::project::{DetectedKind, Head, KindSource};

/// These extensions map to `cpp` in `runtime/filetype.vim` and `ft_from_ext` of `runtime/autoload/dist/ft.vim`.
/// Vim checks filesystem case sensitivity for `C` and `H`, and Tersely compares each extension as written.
const CPP_EXTENSIONS: &[&str] = &[
    "cc", "cpp", "C", "H", "cxx", "c++", "hh", "hxx", "hpp", "ipp", "moc", "tcc", "inl", "ixx", "mpp", "cppm", "ccm",
    "cxxm", "c++m", "tlh",
];

// These patterns port `CheckObjCOrCpp` in `runtime/autoload/dist/ft.vim`.
static OBJC_HEADER_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A[ \t]*@(?:class|interface|end)\b"));
static CPP_HEADER_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A[ \t]*(?:class|namespace|template|using)\b"));

// These patterns port `FTm` in `runtime/autoload/dist/ft.vim`.
static M_COMMENT_START_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A[ \t]*/\*"));
static M_OBJC_LINE_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A[ \t]*//"));
static M_OBJC_AT_IMPORT_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A[ \t]*@import\b"));
static M_OBJC_PREPROC_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(r"\A[ \t]*#[ \t]*(?:import|include|define|if|ifdef|ifndef|undef|line|error|pragma)\b")
});
static M_OCTAVE_HASH_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A[ \t]*(?:#|%!)"));
static M_OCTAVE_UNWIND_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A[ \t]*unwind_protect\b"));
static M_OCTAVE_END_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(r"(?:\A|;)[ \t]*\bend(?:_try_catch|classdef|enumeration|events|methods|parfor|properties)\b")
});
static M_MATLAB_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A[ \t]*%"));
static M_MMA_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A[ \t]*\(\*"));
static M_MURPHI_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"(?i)\A[ \t]*(?:(?:type|var)\b|--)"));

// This pattern ports `FTmm` in `runtime/autoload/dist/ft.vim`.
static MM_OBJCPP_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A[ \t]*(?://|#[ \t]*(?:include|import)\b|@import\b|/\*)"));

// These patterns port `IsObjectScriptRoutine` in `runtime/autoload/dist/ft.vim`.
static OBJECTSCRIPT_ROUTINE_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"(?i)\A[ \t]*routine\b"));
static OBJECTSCRIPT_IRIS_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"(?i)\biris\b"));

// These patterns port `FTinc` in `runtime/autoload/dist/ft.vim`.
static INC_PERLSCRIPT_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"(?i)perlscript"));
static INC_PASCAL_COMMENT_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A[ \t]*(?:\{|\(\*)"));
static INC_PASCAL_KEYWORD_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(r"(?i)\A[ \t]*(?:program|unit|library|uses|begin|procedure|function|const|type|var)\b")
});
static INC_BITBAKE_KW_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A[ \t]*\b(?:require|inherit)\b"));
static INC_BITBAKE_VAR_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(r"\A[ \t]*[A-Z][A-Za-z0-9_:${}/]*(?:\[[A-Za-z0-9_:/]+\])*[ \t]+(?:\?\?=|[?:+.]=|=[+.]?)[ \t]+")
});

// These patterns port `FTasmsyntax` in `runtime/autoload/dist/ft.vim`.
static ASM_OVERRIDE_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"[ \t]asmsyntax=([a-zA-Z0-9]+)[ \t]"));
static ASM_MASM_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::compile_regex(r"(?i)(?:\A(?:CONST|_BSS|_DATA|_TEXT)[ \t]+SEGMENT\b|[ \t]*\.[2-6]86P?\b|[ \t]*\.XMM\b)")
});
static ASM_VMASM_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"(?i)\.(?:title|ident|macro|subtitle|library)\b"));

/// Returns the extension of `key` after the last dot in its filename, if any.
fn extension(key: &str) -> Option<&str> {
    let name = key.rsplit('/').next().unwrap_or(key);
    let (_, ext) = name.rsplit_once('.')?;
    Some(ext)
}

/// Maps a filetype name of Vim to the language identifier of VS Code that Tersely reads.
fn filetype_id(filetype: &str) -> Option<&'static str> {
    match filetype {
        "c" => Some("c"),
        "cpp" => Some("cpp"),
        "objc" => Some("objective-c"),
        "objcpp" => Some("objective-cpp"),
        "php" => Some("php"),
        _ => None,
    }
}

/// `readfile` reads 64 KiB at first, and only that part decides the format of the lines.
const FIRST_READ: usize = 0x10000;

/// Returns the first `max` lines of `text` as `readfile` in `src/fileio.c` of Vim v9.2.1531 puts them in a buffer.
/// It follows `fileformats=unix,dos`, the default of Vim on Unix.
/// The first line feed of the first read determines the format, `dos` after a carriage return and `unix` otherwise.
/// Without a line feed in the first read, `readfile` uses `unix`, the first format of `fileformats`.
/// In `dos`, each line drops the carriage return before its line feed.
/// If a line feed lacks a preceding carriage return, `readfile` rereads the whole file as `unix`.
/// A last line without a line feed retains its carriage return.
/// In `dos`, such a line drops a final `CTRL-Z`.
pub(super) fn buffer_lines(text: &str, max: usize) -> Vec<String> {
    let bytes = text.as_bytes();
    let first = &bytes[..bytes.len().min(FIRST_READ)];
    let follows_carriage_return = |at: usize| at > 0 && bytes[at - 1] == b'\r';
    let is_dos_format = first.iter().position(|&byte| byte == b'\n').is_some_and(follows_carriage_return)
        && bytes.iter().enumerate().all(|(at, &byte)| byte != b'\n' || follows_carriage_return(at));
    let mut lines = Vec::new();
    for piece in text.split_inclusive('\n').take(max) {
        if let Some(line) = piece.strip_suffix('\n') {
            lines.push(if is_dos_format { line.strip_suffix('\r').unwrap_or(line) } else { line }.to_string());
        } else {
            let line = if is_dos_format { piece.strip_suffix('\u{1a}').unwrap_or(piece) } else { piece };
            if !line.is_empty() {
                lines.push(line.to_string());
            }
        }
    }
    lines
}

/// If `key` names a C-family or `.inc` file, this function returns the Vim filetype for `key` and `head`.
/// For any other extension, it returns `None`.
fn filetype_of(key: &str, head: Head<'_>) -> Option<Cow<'static, str>> {
    let ext = extension(key)?;
    if ext == "c" {
        return Some(Cow::Borrowed("c"));
    }
    if CPP_EXTENSIONS.contains(&ext) {
        return Some(Cow::Borrowed("cpp"));
    }
    match ext {
        "h" => Some(Cow::Borrowed(ft_header(&head.lines(99)))),
        "m" => Some(Cow::Borrowed(ft_m(&head.lines(99)))),
        "mm" => Some(Cow::Borrowed(ft_mm(&head.lines(19)))),
        "inc" => Some(ft_inc(&head.lines(50))),
        _ => None,
    }
}

/// Decides the kind of `key` with the C-family and `.inc` rules of Vim v9.2.1531.
/// If Vim does not handle the extension of `key`, this function returns `None`.
/// If Vim selects a filetype that Tersely skips, this function returns
/// `Some(DetectedKind { kind: None, kind_source: KindSource::Vim })`.
pub(super) fn detect(key: &str, head: Head<'_>) -> Option<DetectedKind> {
    let filetype = filetype_of(key, head)?;
    let kind = filetype_id(&filetype).and_then(FileKind::with_id);
    Some(DetectedKind { kind, kind_source: KindSource::Vim })
}

/// Searches lines 1 through 99 (`maxlines = 100`) for Objective-C or C++ syntax (`CheckObjCOrCpp` in `ft.vim`).
fn check_objc_or_cpp(lines: &[String]) -> Option<&'static str> {
    for line in lines.iter().take(99) {
        if OBJC_HEADER_RE.is_match(line) {
            return Some("objcpp");
        } else if CPP_HEADER_RE.is_match(line) {
            return Some("cpp");
        }
    }
    None
}

/// Determines the filetype of a `.h` file (`FTheader` in `ft.vim`).
fn ft_header(lines: &[String]) -> &'static str {
    check_objc_or_cpp(lines).unwrap_or("c")
}

/// Determines the filetype of a `.m` file (`FTm` in `ft.vim`).
fn ft_m(lines: &[String]) -> &'static str {
    let mut saw_comment = false;
    for line in lines.iter().take(99) {
        if M_COMMENT_START_RE.is_match(line) {
            saw_comment = true;
        }
        if M_OBJC_LINE_RE.is_match(line) || M_OBJC_AT_IMPORT_RE.is_match(line) || M_OBJC_PREPROC_RE.is_match(line) {
            return "objc";
        }
        if M_OCTAVE_HASH_RE.is_match(line) || M_OCTAVE_UNWIND_RE.is_match(line) || M_OCTAVE_END_RE.is_match(line) {
            return "octave";
        }
        if M_MATLAB_RE.is_match(line) {
            return "matlab";
        }
        if M_MMA_RE.is_match(line) {
            return "mma";
        }
        if M_MURPHI_RE.is_match(line) {
            return "murphi";
        }
    }
    if saw_comment { "objc" } else { "matlab" }
}

/// Determines the filetype of a `.mm` file (`FTmm` in `ft.vim`).
fn ft_mm(lines: &[String]) -> &'static str {
    for line in lines.iter().take(19) {
        if MM_OBJCPP_RE.is_match(line) {
            return "objcpp";
        }
    }
    "nroff"
}

/// Reports whether the leading lines look like an `ObjectScript` routine (`IsObjectScriptRoutine` in `ft.vim`).
fn is_object_script_routine(lines: &[String]) -> bool {
    let first = lines.first().map_or("", String::as_str);
    let first = first.strip_prefix('\u{feff}').unwrap_or(first);
    if OBJECTSCRIPT_ROUTINE_RE.is_match(first) || OBJECTSCRIPT_IRIS_RE.is_match(first) {
        return true;
    }
    let joined: String = lines.iter().take(3).map(String::as_str).collect();
    joined.contains("%RO")
}

/// Detects an assembly dialect or an explicit `asmsyntax=` override (`FTasmsyntax` in `ft.vim`).
fn ft_asm_syntax(lines: &[String]) -> Option<String> {
    let line_at = |idx: usize| lines.get(idx).map_or("", String::as_str);
    let head = format!(" {} {} {} {} {} ", line_at(0), line_at(1), line_at(2), line_at(3), line_at(4));
    if let Some(cap) = ASM_OVERRIDE_RE.captures(&head)
        && let Some(found) = cap.get(1)
    {
        return Some(found.as_str().to_string());
    }
    let mut saw_slash_star = false;
    for line in lines.iter().take(50) {
        if line.starts_with("/*") {
            saw_slash_star = true;
        }
        if line.starts_with("; Listing generated by Microsoft") || ASM_MASM_RE.is_match(line) {
            return Some("masm".to_string());
        } else if line.contains("Texas Instruments Incorporated") || (line.starts_with('*') && !saw_slash_star) {
            return Some("tiasm".to_string());
        } else if ASM_VMASM_RE.is_match(line) {
            return Some("vmasm".to_string());
        }
    }
    None
}

/// Determines the filetype of a `.inc` file (`FTinc` in `ft.vim`).
fn ft_inc(lines: &[String]) -> Cow<'static, str> {
    if is_object_script_routine(lines) {
        return Cow::Borrowed("objectscript_routine");
    }
    for line in lines.iter().take(20) {
        if INC_PERLSCRIPT_RE.is_match(line) {
            return Cow::Borrowed("aspperl");
        } else if line.contains("<%") {
            return Cow::Borrowed("aspvbs");
        } else if line.contains("<?") {
            return Cow::Borrowed("php");
        } else if INC_PASCAL_COMMENT_RE.is_match(line) || INC_PASCAL_KEYWORD_RE.is_match(line) {
            return Cow::Borrowed("pascal");
        } else if INC_BITBAKE_KW_RE.is_match(line) || INC_BITBAKE_VAR_RE.is_match(line) {
            return Cow::Borrowed("bitbake");
        }
    }
    if let Some(syntax) = ft_asm_syntax(lines) { Cow::Owned(syntax) } else { Cow::Borrowed("pov") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_lines_split_a_text_as_vim_reads_a_file() {
        let read = |text: &str| buffer_lines(text, 99);
        assert_eq!(read("a\r\nb\r\n"), ["a", "b"]);
        // If one line feed has no carriage return before it, the whole file is unix.
        assert_eq!(read("a\r\nb\n"), ["a\r", "b"]);
        assert_eq!(read("a\nb\r\n"), ["a", "b\r"]);
        // A text without a line feed is unix.
        assert_eq!(read("a\r"), ["a\r"]);
        assert_eq!(read("a\r\nb\r"), ["a", "b\r"]);
        assert_eq!(read("a\r\nb\u{1a}"), ["a", "b"]);
        assert_eq!(read("a\r\n\u{1a}"), ["a"]);
        assert_eq!(read("a\nb\u{1a}"), ["a", "b\u{1a}"]);
        assert_eq!(read("a\n"), ["a"]);
        assert!(read("").is_empty(), "an empty text has no line");
        assert_eq!(buffer_lines("a\nb\nc\n", 2), ["a", "b"]);
        // Only the first read decides, so if the first line is longer than that read, the file is unix.
        let long = format!("{}\r\nb\r\n", "x".repeat(FIRST_READ));
        assert_eq!(buffer_lines(&long, 99)[1], "b\r");
    }

    fn vim_ft(key: &str, lines: &[&str]) -> Option<String> {
        let text = lines.join("\n");
        filetype_of(key, Head::Text(&text)).map(Cow::into_owned)
    }

    #[test]
    fn c_and_cpp_extensions_match_vim_rules() {
        assert_eq!(vim_ft("a.c", &[]).as_deref(), Some("c"));
        for ext in CPP_EXTENSIONS {
            let name = format!("file.{ext}");
            assert_eq!(vim_ft(&name, &[]).as_deref(), Some("cpp"), "{name}");
        }
        assert_eq!(vim_ft("a.rs", &[]), None);
    }

    #[test]
    fn header_files_follow_ft_header_and_check_objc_or_cpp() {
        assert_eq!(vim_ft("a.h", &["int x;"]).as_deref(), Some("c"));
        assert_eq!(vim_ft("a.h", &["@interface Foo"]).as_deref(), Some("objcpp"));
        assert_eq!(vim_ft("a.h", &["  @class Bar;"]).as_deref(), Some("objcpp"));
        assert_eq!(vim_ft("a.h", &["@end"]).as_deref(), Some("objcpp"));
        assert_eq!(vim_ft("a.h", &["class Baz {};"]).as_deref(), Some("cpp"));
        assert_eq!(vim_ft("a.h", &["namespace n {}"]).as_deref(), Some("cpp"));
        assert_eq!(vim_ft("a.h", &["template <typename T>"]).as_deref(), Some("cpp"));
        assert_eq!(vim_ft("a.h", &["using x = int;"]).as_deref(), Some("cpp"));
        // `CheckObjCOrCpp` inspects line 99 and stops before line 100 (`n < 100`).
        let mut at_99 = vec![""; 98];
        at_99.push("@interface Foo");
        assert_eq!(vim_ft("a.h", &at_99).as_deref(), Some("objcpp"));
        let mut at_100 = vec![""; 99];
        at_100.push("@interface Foo");
        assert_eq!(vim_ft("a.h", &at_100).as_deref(), Some("c"));
    }

    #[test]
    fn m_files_follow_test_filetype_cases_of_ft_m() {
        // These cases are from `Test_m_file` in Vim `src/testdir/test_filetype.vim`.
        assert_eq!(vim_ft("Xfile.m", &["looks like Matlab"]).as_deref(), Some("matlab"));
        assert_eq!(vim_ft("Xfile.m", &["// Objective-C line comment"]).as_deref(), Some("objc"));
        assert_eq!(vim_ft("Xfile.m", &["/* Objective-C block comment */"]).as_deref(), Some("objc"));
        assert_eq!(vim_ft("Xfile.m", &["#import \"test.m\""]).as_deref(), Some("objc"));
        assert_eq!(vim_ft("Xfile.m", &["#include <header.h>"]).as_deref(), Some("objc"));
        assert_eq!(vim_ft("Xfile.m", &["#define FORTY_TWO"]).as_deref(), Some("objc"));
        assert_eq!(vim_ft("Xfile.m", &["# Octave line comment"]).as_deref(), Some("octave"));
        assert_eq!(vim_ft("Xfile.m", &["%!test \"Octave test\""]).as_deref(), Some("octave"));
        assert_eq!(vim_ft("Xfile.m", &["unwind_protect"]).as_deref(), Some("octave"));
        assert_eq!(vim_ft("Xfile.m", &["try; 42; end_try_catch"]).as_deref(), Some("octave"));
        assert_eq!(vim_ft("Xfile.m", &["(* Mathematica comment"]).as_deref(), Some("mma"));
        assert_eq!(vim_ft("Xfile.m", &["% MATLAB line comment"]).as_deref(), Some("matlab"));
        assert_eq!(vim_ft("Xfile.m", &["-- Murphi comment"]).as_deref(), Some("murphi"));
        assert_eq!(vim_ft("Xfile.m", &["/* Murphi block comment */", "Type"]).as_deref(), Some("murphi"));
        assert_eq!(vim_ft("Xfile.m", &["Type"]).as_deref(), Some("murphi"));
    }

    #[test]
    fn mm_files_follow_test_filetype_cases_of_ft_mm() {
        // These cases are from `Test_mm_file` in Vim `src/testdir/test_filetype.vim`.
        assert_eq!(vim_ft("Xfile.mm", &["#import \"test.h\""]).as_deref(), Some("objcpp"));
        assert_eq!(vim_ft("Xfile.mm", &["// Objective-C++ line comment"]).as_deref(), Some("objcpp"));
        assert_eq!(vim_ft("Xfile.mm", &[".TH VIM 1 \"YYYY Mth DD\""]).as_deref(), Some("nroff"));
        // `FTmm` inspects line 19 and stops before line 20 (`n < 20`).
        let mut at_19 = vec![""; 18];
        at_19.push("// Objective-C++ line comment");
        assert_eq!(vim_ft("Xfile.mm", &at_19).as_deref(), Some("objcpp"));
        let mut at_20 = vec![""; 19];
        at_20.push("// Objective-C++ line comment");
        assert_eq!(vim_ft("Xfile.mm", &at_20).as_deref(), Some("nroff"));
    }

    #[test]
    fn inc_files_follow_test_filetype_cases_of_ft_inc() {
        // These cases are from `Test_inc_file` in Vim `src/testdir/test_filetype.vim`.
        assert_eq!(vim_ft("Xfile.inc", &["this is the fallback"]).as_deref(), Some("pov"));
        assert_eq!(vim_ft("Xfile.inc", &["!Comment with formular a = b/c"]).as_deref(), Some("pov"));
        assert_eq!(vim_ft("Xfile.inc", &["ROUTINE Sample [Type=INC]"]).as_deref(), Some("objectscript_routine"));
        assert_eq!(vim_ft("Xfile.inc", &["\u{feff}Exported from IRIS"]).as_deref(), Some("objectscript_routine"));
        assert_eq!(vim_ft("Xfile.inc", &["", "line2", "%RO"]).as_deref(), Some("objectscript_routine"));
        assert_eq!(vim_ft("Xfile.inc", &["perlscript"]).as_deref(), Some("aspperl"));
        assert_eq!(vim_ft("Xfile.inc", &["<% something"]).as_deref(), Some("aspvbs"));
        assert_eq!(vim_ft("Xfile.inc", &["<?php"]).as_deref(), Some("php"));
        assert_eq!(vim_ft("Xfile.inc", &["program"]).as_deref(), Some("pascal"));
        assert_eq!(vim_ft("Xfile.inc", &["require foo"]).as_deref(), Some("bitbake"));
        assert_eq!(vim_ft("Xfile.inc", &["S = \"${WORKDIR}\""]).as_deref(), Some("bitbake"));
        assert_eq!(vim_ft("Xfile.inc", &["DEPENDS:append = \" somedep\""]).as_deref(), Some("bitbake"));
        assert_eq!(vim_ft("Xfile.inc", &["MACHINE ?= \"qemu\""]).as_deref(), Some("bitbake"));
        assert_eq!(vim_ft("Xfile.inc", &["MACHINE ??= \"qemu\""]).as_deref(), Some("bitbake"));
        assert_eq!(vim_ft("Xfile.inc", &["PROVIDES := \"test\""]).as_deref(), Some("bitbake"));
        assert_eq!(vim_ft("Xfile.inc", &["RDEPENDS_${PN} += \"bar\""]).as_deref(), Some("bitbake"));
        assert_eq!(
            vim_ft("Xfile.inc", &["PREFERRED_PROVIDER_virtual/kernel = \"linux-yocto\""]).as_deref(),
            Some("bitbake")
        );
        assert_eq!(vim_ft("Xfile.inc", &["FOO_BAR[baz] = \"foobar\""]).as_deref(), Some("bitbake"));
        assert_eq!(vim_ft("Xfile.inc", &["FOO_BAR_foo/bar[baz/bazzer] = \"foobar\""]).as_deref(), Some("bitbake"));
        assert_eq!(vim_ft("Xfile.inc", &["MACHINEOVERRIDES =. \"qemuall:\""]).as_deref(), Some("bitbake"));
        assert_eq!(vim_ft("Xfile.inc", &["BBPATH .= \":${LAYERDIR}\""]).as_deref(), Some("bitbake"));
        assert_eq!(vim_ft("Xfile.inc", &["asmsyntax=foo"]).as_deref(), Some("foo"));
        // An `ObjectScript` routine header wins over `<?php` on the next line.
        assert_eq!(vim_ft("Xfile.inc", &["ROUTINE Sample", "<?php"]).as_deref(), Some("objectscript_routine"));
    }
}
