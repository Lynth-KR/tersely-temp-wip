// SPDX-License-Identifier: MIT AND (MIT OR Apache-2.0)
//! This module decides which text in brackets rustdoc treats as an intra-doc link.
//!
//! It ports from rustdoc 1.99.1 three functions of `src/librustdoc/passes/collect_intra_doc_links.rs`:
//! `preprocess_link`, `should_ignore_link` and `Disambiguator::from_str`.
//! It ports `strip_generics_from_path` of `compiler/rustc_resolve/src/rustdoc.rs` too.
//! The port preserves the order of the checks of `preprocess_link`.
//! It drops what only the resolution of a link reads.
//! That is the kind of the disambiguator, the fragment, the text of the link and the reason of each error.
//! A link that `preprocess_link` ignores or rejects is not a link here.
//! `should_ignore_link_with_disambiguators` has no port.
//! `preprocess_link` calls it only for a link that can be a URL, and a link with no definition cannot be one.
//!
//! The rustdoc book and the source of rustdoc 1.99.1 disagree in three places.
//! The book says what authors write, and the code of the tool adds workarounds, so the port follows the book:
//!
//! - The book ignores a link that contains `/` or `[]` characters.
//!   `preprocess_link` ignores a `/` only in a link that can be a URL.
//!   `should_ignore_link` rejects `/`, `[` and `]` only in a shortcut link with no backticks.
//!   `can_be_url` is false for every link with no definition.
//!   So the source treats `` [`a/b`] `` and `[text][a/b]` as candidates.
//!   The port ignores each path that contains `/`, `[` or `]`, whatever the kind of the link.
//! - The book lists no prefix `static`, and `Disambiguator::from_str` reads `static@` as a disambiguator.
//!   The port reads `static@` as an unknown prefix.
//! - The book strips the backticks around the link.
//!   `preprocess_link` removes every backtick of the link.
//!   The port strips one pair around the whole text.
//!   A backtick that remains is not part of a path, because no documentation describes it.

/// This enum is a namespace of Rust, which a disambiguator names.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Namespace {
    Type,
    Value,
    Macro,
}

/// This array contains the suffixes of a disambiguator and the namespace that each suffix names.
/// The suffixes are in the order of `Disambiguator::from_str`.
/// The kinds are `DefKind::Macro` for `!`, `!()`, `!{}` and `![]`, and `DefKind::Fn` for `()`.
const SUFFIXES: [(&str, Namespace); 5] = [
    ("!()", Namespace::Macro),
    ("!{}", Namespace::Macro),
    ("![]", Namespace::Macro),
    ("()", Namespace::Value),
    ("!", Namespace::Macro),
];

/// Returns the namespace of the prefix `prefix` of a disambiguator, which `Disambiguator::from_str` lists.
/// `DefKind::ns` in `compiler/rustc_hir/src/def.rs` returns the namespace of a kind, and `Disambiguator::ns` that of a
/// field, which is the value namespace.
/// The book lists no prefix `static`, and `Disambiguator::from_str` of rustdoc 1.99.1 reads `static@`.
/// The reader follows the book, so `static` names nothing here.
fn namespace(prefix: &str) -> Option<Namespace> {
    match prefix {
        "struct" | "enum" | "trait" | "union" | "module" | "mod" | "variant" | "type" | "prim" | "primitive"
        | "tyalias" | "typealias" => Some(Namespace::Type),
        "const" | "constant" | "function" | "fn" | "method" | "field" | "value" => Some(Namespace::Value),
        "derive" | "macro" => Some(Namespace::Macro),
        _ => None,
    }
}

/// Returns what `Disambiguator::from_str` produces as the path of `link`.
/// That is `Ok(Some(path))` with a disambiguator and `Ok(None)` with none.
/// It is `Err` for an unknown prefix, or for a suffix of another namespace than the prefix.
fn disambiguator(link: &str) -> Result<Option<&str>, ()> {
    if let Some(at) = link.find('@') {
        let (prefix, rest) = link.split_at(at);
        let namespace = namespace(prefix).ok_or(())?;
        for (suffix, kind) in SUFFIXES {
            if let Some(path) = rest.strip_suffix(suffix) {
                if namespace != kind {
                    return Err(());
                } else if path.len() > 1 {
                    // `path` starts with `@`, so `path.len() > 1` avoids stripping a bare suffix to an empty path.
                    return Ok(Some(&path[1..]));
                }
            }
        }
        Ok(Some(&rest[1..]))
    } else {
        for (suffix, _) in SUFFIXES {
            // `!` and `()` alone stay as they are.
            if let Some(path) = link.strip_suffix(suffix)
                && !path.is_empty()
            {
                return Ok(Some(path));
            }
        }
        Ok(None)
    }
}

/// Reports whether `path` is unlikely to be an intra-doc link, as `should_ignore_link` does.
fn should_ignore_link(path: &str) -> bool {
    path.contains(|ch: char| !(ch.is_alphanumeric() || ":_<>, !*&;".contains(ch)))
}

/// Removes the generic arguments of one segment of a path, as `strip_generics_from_path_segment` does.
fn strip_generics_from_path_segment(segment: &[char]) -> Result<String, ()> {
    let mut stripped = String::new();
    let mut depth = 0i32;
    let mut latest = String::new();
    for &c in segment {
        if c == '<' {
            depth += 1;
            latest.clear();
        } else if c == '>' {
            depth -= 1;
            if latest.contains(" as ") {
                // The segment uses fully-qualified syntax, which rustdoc does not support.
                return Err(());
            }
        } else if depth == 0 {
            stripped.push(c);
        } else {
            latest.push(c);
        }
    }
    if depth == 0 { Ok(stripped) } else { Err(()) }
}

/// Removes the generic arguments of a path, as `strip_generics_from_path` does.
fn strip_generics_from_path(path: &str) -> Result<String, ()> {
    // Upstream `strip_generics_from_path` returns paths without `<` or `>` unchanged before segment parsing.
    if !path.contains(['<', '>']) {
        return Ok(path.to_string());
    }
    let mut stripped_segments = Vec::new();
    let mut chars = path.chars().peekable();
    let mut segment = Vec::new();
    while let Some(c) = chars.next() {
        match c {
            ':' => {
                if chars.next_if_eq(&':').is_some() {
                    let stripped = strip_generics_from_path_segment(&std::mem::take(&mut segment))?;
                    if !stripped.is_empty() {
                        stripped_segments.push(stripped);
                    }
                } else {
                    return Err(());
                }
            }
            '<' => {
                segment.push(c);
                match chars.next() {
                    Some('<' | '>') => return Err(()),
                    Some(c) => {
                        segment.push(c);
                        while let Some(c) = chars.next_if(|c| *c != '>') {
                            segment.push(c);
                        }
                    }
                    None => break,
                }
            }
            _ => segment.push(c),
        }
    }
    if !segment.is_empty() {
        let stripped = strip_generics_from_path_segment(&segment)?;
        if !stripped.is_empty() {
            stripped_segments.push(stripped);
        }
    }
    if stripped_segments.is_empty() { Err(()) } else { Ok(stripped_segments.join("::")) }
}

/// This enum distinguishes a shortcut link `[Path]` from a collapsed `[Path][]` or full `[text][Path]` reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LinkStyle {
    Shortcut,
    Reference,
}

/// Reports whether the text `reference` of a link with no definition is a candidate of an intra-doc link.
/// This is `preprocess_link` with the kinds `ShortcutUnknown`, `CollapsedUnknown` and `ReferenceUnknown`, so
/// `can_be_url` is false.
/// Rustdoc resolves a path against the crate, and the reader reads one file, so a candidate needs no item.
pub(super) fn is_link(reference: &str, style: LinkStyle) -> bool {
    if reference.is_empty() {
        return false;
    }
    // The book strips the backticks around the link, and `preprocess_link` removes every backtick of the link.
    // The reader follows the book, so a text that retains a backtick names no path.
    let has_outer_backticks = reference.len() > 1 && reference.starts_with('`') && reference.ends_with('`');
    let stripped = if has_outer_backticks { &reference[1..reference.len() - 1] } else { reference };
    if stripped.contains('`') {
        return false;
    }
    let mut parts = stripped.split('#');
    let link = parts.next().unwrap_or_default().trim();
    if link.is_empty() {
        return false;
    }
    let _fragment = parts.next();
    if parts.next().is_some() {
        return false;
    }
    let path = match disambiguator(link) {
        Ok(Some(path)) => path.trim(),
        Ok(None) => link,
        Err(()) => return false,
    };
    // Only the syntax of a shortcut link with no backticks is simple enough to appear by accident.
    if style == LinkStyle::Shortcut && !has_outer_backticks && should_ignore_link(path) {
        return false;
    }
    // The book ignores a link with `/` or `[]`.
    // `preprocess_link` does so only for a link that can be a URL.
    // For a shortcut link with no backticks, the test above has already rejected it.
    // The reader follows the book for each kind of link.
    if path.contains(['/', '[', ']']) {
        return false;
    }
    match strip_generics_from_path(path) {
        Ok(path) => !path.contains(' '),
        Err(()) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shortcut(text: &str) -> bool {
        is_link(text, LinkStyle::Shortcut)
    }

    fn reference(text: &str) -> bool {
        is_link(text, LinkStyle::Reference)
    }

    #[test]
    fn a_path_with_generic_arguments_is_a_link() {
        for text in ["Vec<T>", "`Vec<T>`", "Receiver<T>", "std::collections::HashMap<K, V>", "Vec<Vec<T>>"] {
            assert!(shortcut(text), "{text}");
            assert!(reference(text), "{text}");
        }
        assert!(reference("Box<dyn Fn()>"));
    }

    #[test]
    fn the_generics_that_rustdoc_rejects_are_no_link() {
        for text in
            ["Vec<T", "Vec<T>>", "<T>", "Vec<>", "Vec<<T>>", "<Vec as IntoIterator>::into_iter", "Vec:<T>:new()"]
        {
            assert!(!reference(text), "{text}");
        }
    }

    #[test]
    fn a_disambiguator_is_a_word_of_the_book_and_its_suffix_has_the_namespace_of_its_prefix() {
        for text in
            ["struct@Foo", "fn@foo()", "macro@foo!", "macro@foo![]", "derive@Clone", "prim@u8", "type@Foo", "mod@a::b"]
        {
            assert!(shortcut(text), "{text}");
        }
        // These cases include an unknown prefix, and the prefix `static`, which the source has and the book has not.
        for text in ["foo@bar", "static@X", "struct@Foo()", "fn@foo!", "macro@foo()"] {
            assert!(!shortcut(text), "{text}");
            assert!(!reference(text), "{text}");
        }
        // Suffixes alone are disambiguators too.
        for text in ["foo()", "foo!", "foo!()", "foo!{}", "foo![]"] {
            assert!(shortcut(text), "{text}");
        }
    }

    #[test]
    fn more_than_one_anchor_is_no_link_and_one_anchor_is() {
        assert!(shortcut("std::fmt#formatting-parameters"));
        assert!(shortcut("Vec#method.push"));
        assert!(!shortcut("a#b#c"));
        assert!(!shortcut("#anchor"));
    }

    #[test]
    fn the_characters_of_the_source_form_the_path_and_a_shortcut_without_backticks_is_strict() {
        // `is_alphanumeric` and the marks of `should_ignore_link` apply to a shortcut link with no backticks.
        for text in ["caf\u{e9}", "a,b", "1", "x::", "sic", "a b c"] {
            assert_eq!(shortcut(text), !text.contains(' '), "{text}");
        }
        for text in ["a.b", "a-b", "a?", "https://example.org", "a(b)"] {
            assert!(!shortcut(text), "{text}");
        }
        // A reference or a link with backticks is lenient.
        assert!(reference("a.b"));
        assert!(shortcut("`a.b`"));
        // A path with a space is not a path.
        assert!(!reference("the docs"));
        assert!(!shortcut("`the docs`"));
    }

    #[test]
    fn the_book_ignores_slashes_and_square_brackets_where_the_source_does_not() {
        for text in ["a/b", "std::a/b", "Box<[u8]>", "a[]", "a[0]", "[a]"] {
            assert!(!reference(text), "{text}");
            assert!(!shortcut(&format!("`{text}`")), "{text}");
        }
        // The suffix `![]` of a macro is a disambiguator, and is not part of the path.
        assert!(shortcut("vec![]"));
    }

    #[test]
    fn only_the_backticks_around_the_whole_text_are_stripped() {
        assert!(shortcut("`Vec`"));
        assert!(!shortcut("`a`::`b`"));
        assert!(!shortcut("a`b"));
        assert!(!shortcut("`"));
        assert!(!shortcut("``"));
    }

    #[test]
    fn the_marker_of_a_gfm_alert_is_a_candidate() {
        // The options of rustdoc 1.99.1 do not enable the alerts of GFM, so `[!NOTE]` is a shortcut link.
        assert!(shortcut("!NOTE"));
        assert!(shortcut("!"));
        assert!(reference("!NOTE"));
    }
}
