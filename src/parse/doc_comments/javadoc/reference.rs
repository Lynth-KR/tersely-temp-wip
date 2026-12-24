// SPDX-License-Identifier: MIT
//! This module reports whether the label of a Markdown link with no definition names a program element.
//! When such a label has the shape of a reference, the section "Links" of the spec reads the label as one.
//! The spec provides no grammar for that shape, so the reader uses the grammar of `javadoc/README.md`.

use std::sync::LazyLock;

use regex::Regex;

/// These words are not identifiers of a reference for javadoc 25.0.5.1.
/// They are the keywords of Java, the literals `true`, `false` and `null`, and `_`.
const KEYWORDS: &[&str] = &[
    "abstract",
    "assert",
    "boolean",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extends",
    "final",
    "finally",
    "float",
    "for",
    "goto",
    "if",
    "implements",
    "import",
    "instanceof",
    "int",
    "interface",
    "long",
    "native",
    "new",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "static",
    "strictfp",
    "super",
    "switch",
    "synchronized",
    "this",
    "throw",
    "throws",
    "transient",
    "try",
    "void",
    "volatile",
    "while",
    "true",
    "false",
    "null",
    "_",
];

/// These keywords name a primitive type, which a reference accepts as the first name of its class part.
const PRIMITIVE_TYPES: &[&str] = &["boolean", "byte", "char", "double", "float", "int", "long", "short"];

/// These words cannot name a single-identifier type, though they can name a member or a part of a longer name.
const RESTRICTED_TYPE_NAMES: &[&str] = &["var", "yield", "record", "sealed", "permits"];

/// Reports whether `ch` starts an identifier of Java, as `Character.isJavaIdentifierStart(int)` of Java 25 does.
/// A run of javadoc 25.0.5.1 over each code point of Unicode produces this class for the identifiers of a reference.
fn is_identifier_start(ch: char) -> bool {
    static START: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"^[\p{L}\p{Nl}\p{Sc}\p{Pc}]$"));
    // Handle ASCII directly to avoid UTF-8 encoding and regex matching for common input.
    if ch.is_ascii() {
        return ch.is_ascii_alphabetic() || ch == '_' || ch == '$';
    }
    START.is_match(ch.encode_utf8(&mut [0; 4]))
}

/// Reports whether `ch` continues an identifier of Java, as `Character.isJavaIdentifierPart(int)` of Java 25 does.
/// It adds the digits, the combining marks, the format characters and the control characters that an identifier
/// ignores.
fn is_identifier_part(ch: char) -> bool {
    static PART: LazyLock<Regex> = LazyLock::new(|| {
        crate::compile_regex(r"^[\p{L}\p{Nl}\p{Sc}\p{Pc}\p{Nd}\p{Mn}\p{Mc}\p{Cf}\x{0}-\x{8}\x{E}-\x{1B}\x{7F}-\x{9F}]$")
    });
    // Handle ASCII directly to avoid UTF-8 encoding and regex matching for common input.
    if ch.is_ascii() {
        return ch.is_ascii_alphanumeric()
            || ch == '_'
            || ch == '$'
            || matches!(ch, '\0'..='\x08' | '\x0e'..='\x1b' | '\x7f');
    }
    PART.is_match(ch.encode_utf8(&mut [0; 4]))
}

fn is_blank(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\n')
}

/// Reports whether `label`, as written in the source, has the shape of a reference: `module/package.Class#member` or
/// `##fragment`.
/// Each part before `##` can be omitted, and without `##` at least one part must remain.
/// The reader tests the label as written, so `\[` and `\]` mean the brackets of an array, as the spec writes them.
pub(super) fn is_reference(label: &str) -> bool {
    ReferenceParser { text: label, cursor: 0, allows_blanks: false }.parse()
}

/// This struct parses the label of a Markdown link with no definition and tracks the byte cursor.
struct ReferenceParser<'a> {
    text: &'a str,
    cursor: usize,
    /// This is true inside a parameter list, where blanks can appear between tokens.
    /// The section "References" of the spec allows them nowhere else.
    /// javadoc 25.0.5.1 also reads a blank between other tokens, as in `Foo <T>` and `Foo##x y`.
    /// The reader follows the spec.
    allows_blanks: bool,
}

impl ReferenceParser<'_> {
    fn rest(&self) -> &str {
        &self.text[self.cursor..]
    }

    fn consume(&mut self, token: &str) -> bool {
        let starts_with_token = self.rest().starts_with(token);
        if starts_with_token {
            self.cursor += token.len();
        }
        starts_with_token
    }

    /// Skips the blanks between two tokens of a parameter list.
    fn skip_gap(&mut self) {
        if self.allows_blanks {
            self.cursor += self.rest().len() - self.rest().trim_start_matches(is_blank).len();
        }
    }

    /// Reads the word that starts an identifier at the cursor, whatever it is, and returns it.
    fn read_word(&mut self) -> Option<&str> {
        let rest = self.rest();
        if !rest.chars().next().is_some_and(is_identifier_start) {
            return None;
        }
        let end = rest.find(|ch: char| !is_identifier_part(ch)).unwrap_or(rest.len());
        self.cursor += end;
        Some(&self.text[self.cursor - end..self.cursor])
    }

    /// Reads an identifier, which is a word that is not a keyword.
    fn read_identifier(&mut self) -> Option<()> {
        let saved_cursor = self.cursor;
        let is_identifier = self.read_word().is_some_and(|word| !KEYWORDS.contains(&word));
        if !is_identifier {
            self.cursor = saved_cursor;
        }
        is_identifier.then_some(())
    }

    /// Reads identifiers that `.` joins, as the name of a module or of a package.
    fn read_qualified_name(&mut self) -> Option<()> {
        self.read_identifier()?;
        loop {
            let saved_cursor = self.cursor;
            if !(self.consume(".") && self.read_identifier().is_some()) {
                self.cursor = saved_cursor;
                return Some(());
            }
        }
    }

    /// Reads a type: one or more names joined by `.`, followed by optional array brackets.
    /// The first name can be a primitive type, and `void` appears alone.
    /// Each name other than a primitive type or `void` can have type arguments.
    /// A name of one identifier cannot be a word of `RESTRICTED_TYPE_NAMES`.
    fn read_type_name(&mut self) -> Option<()> {
        let saved_cursor = self.cursor;
        let first_word = self.read_word()?.to_string();
        if first_word == "void" {
            return Some(());
        }
        let is_primitive = PRIMITIVE_TYPES.contains(&first_word.as_str());
        if KEYWORDS.contains(&first_word.as_str()) && !is_primitive {
            self.cursor = saved_cursor;
            return None;
        }
        let mut is_qualified = false;
        if !is_primitive {
            self.read_type_arguments();
        }
        loop {
            let saved_cursor = self.cursor;
            self.skip_gap();
            if !(self.consume(".") && {
                self.skip_gap();
                self.read_identifier().is_some()
            }) {
                self.cursor = saved_cursor;
                break;
            }
            is_qualified = true;
            self.read_type_arguments();
        }
        if !is_qualified && !is_primitive && RESTRICTED_TYPE_NAMES.contains(&first_word.as_str()) {
            self.cursor = saved_cursor;
            return None;
        }
        self.read_dimensions();
        Some(())
    }

    /// Reads the type arguments at the cursor, when there are any: `<`, one or more arguments that `,` separates, and
    /// `>`.
    /// An argument is a type, `?`, or `?` with `extends` or `super` and a type, and the last form contains a blank.
    fn read_type_arguments(&mut self) {
        let saved_cursor = self.cursor;
        self.skip_gap();
        let has_type_arguments = self.consume("<")
            && {
                self.skip_gap();
                self.read_type_argument()
            }
            && loop {
                self.skip_gap();
                if !self.consume(",") {
                    break true;
                }
                self.skip_gap();
                if !self.read_type_argument() {
                    break false;
                }
            }
            && {
                self.skip_gap();
                self.consume(">")
            };
        if !has_type_arguments {
            self.cursor = saved_cursor;
        }
    }

    fn read_type_argument(&mut self) -> bool {
        if !self.consume("?") {
            return self.read_type_name().is_some();
        }
        let saved_cursor = self.cursor;
        self.skip_gap();
        if self.read_word().is_some_and(|word| word == "extends" || word == "super") {
            self.skip_gap();
            return self.read_type_name().is_some();
        }
        self.cursor = saved_cursor;
        true
    }

    /// Reads the brackets of an array type, which the source escapes.
    fn read_dimensions(&mut self) {
        loop {
            let saved_cursor = self.cursor;
            self.skip_gap();
            if !(self.consume("\\[") && {
                self.skip_gap();
                self.consume("\\]")
            }) {
                self.cursor = saved_cursor;
                return;
            }
        }
    }

    /// Reads a parameter list, which can contain blanks between its tokens.
    /// A parameter is a type, the dots of a varargs type, and the name of the parameter.
    fn read_parameters(&mut self) -> Option<()> {
        let saved_cursor = self.cursor;
        self.allows_blanks = true;
        let has_parameters = self.consume("(") && {
            self.skip_gap();
            self.consume(")") || self.read_parameter_list()
        };
        self.allows_blanks = false;
        if !has_parameters {
            self.cursor = saved_cursor;
        }
        has_parameters.then_some(())
    }

    fn read_parameter_list(&mut self) -> bool {
        loop {
            if self.read_type_name().is_none() {
                return false;
            }
            self.skip_gap();
            self.consume("...");
            self.skip_gap();
            let before_name = self.cursor;
            if self.read_identifier().is_some() {
                self.skip_gap();
            } else {
                self.cursor = before_name;
            }
            if self.consume(")") {
                return true;
            }
            if !self.consume(",") {
                return false;
            }
            self.skip_gap();
        }
    }

    /// Reports whether the fragment after `##` to the end of the label has a valid shape.
    /// It contains no blank and no `/`, and at most one trailing parenthesized group.
    /// A group is `(`, text with no `(` and `/`, and `)`.
    /// The spec provides no grammar for a fragment, so the runs of javadoc 25.0.5.1 on labels decide this shape.
    fn is_valid_fragment(&self) -> bool {
        let is_plain = |text: &str| !text.contains(|ch: char| is_blank(ch) || ch == '/' || ch == '(');
        match self.rest().split_once('(') {
            None => is_plain(self.rest()),
            Some((head, group)) => is_plain(head) && group.strip_suffix(')').is_some_and(is_plain),
        }
    }

    fn parse(&mut self) -> bool {
        let mut part_count = 0;
        let saved_cursor = self.cursor;
        if self.read_qualified_name().is_some() && self.consume("/") {
            part_count += 1;
        } else {
            self.cursor = saved_cursor;
        }
        if self.read_type_name().is_some() {
            part_count += 1;
        }
        if self.consume("##") {
            return self.is_valid_fragment();
        }
        if self.consume("#") {
            if self.read_identifier().is_none() {
                return false;
            }
            self.read_parameters();
            part_count += 1;
        }
        self.rest().is_empty() && part_count > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_forms_of_the_spec_are_references() {
        for label in [
            "Object#hashCode()",
            "java.base/",
            "java.util",
            "String",
            "String#CASE_INSENSITIVE_ORDER",
            "String#chars()",
            "String#copyValueOf(char\\[\\])",
            "#member",
            "#method(int, java.lang.String...)",
            "java.base/java.lang.String#chars()",
            "List<String>",
            "Map<K,V>#get(Object)",
            "java.base/java.lang##fragment-1",
            "sic",
            "Caf\u{e9}",
        ] {
            assert!(is_reference(label), "{label}");
        }
    }

    #[test]
    fn other_shapes_are_no_references() {
        for label in ["", "the docs", "a.", "#", "1x", "f(a[])", "f(a", "List<T>x", "#m<T>()", "a/b/c"] {
            assert!(!is_reference(label), "{label}");
        }
    }

    #[test]
    fn the_keywords_and_the_literals_are_no_identifier() {
        // javadoc 25.0.5.1 reads each of these as plain text.
        for label in [
            "null",
            "true",
            "false",
            "class",
            "this",
            "new",
            "default",
            "package",
            "Foo.class",
            "Foo.this",
            "java.int",
            "#int",
            "x#class",
            "#this",
            "_",
            "Foo#a(this)",
            "Foo#a(int, class)",
            "a.while",
            "while.a",
            "Foo#a(Foo this)",
        ] {
            assert!(!is_reference(label), "{label}");
        }
        for label in ["__", "$", "_a", "a_", "Foo#a_b", "\u{a5}x", "x\u{660}"] {
            assert!(is_reference(label), "{label}");
        }
    }

    #[test]
    fn a_primitive_type_is_a_type_and_void_appears_alone() {
        for label in ["int", "void", "int#a", "byte.a", "void#a", "Foo#a(int)", "Foo#a(void)", "List<int>"] {
            assert!(is_reference(label), "{label}");
        }
        for label in ["void.a", "Foo#int", "a.int", "int<T>"] {
            assert!(!is_reference(label), "{label}");
        }
    }

    #[test]
    fn a_type_of_one_identifier_is_no_restricted_word() {
        for label in ["var", "yield", "record", "sealed", "permits", "var#a", "Foo#a(record)", "List<var>"] {
            assert!(!is_reference(label), "{label}");
        }
        for label in ["var.a", "a.var", "Foo#var", "Foo#record", "Foo#a(a.var)", "java.var.Foo"] {
            assert!(is_reference(label), "{label}");
        }
    }

    #[test]
    fn a_parameter_list_accepts_types_dots_and_names() {
        for label in [
            "Foo#a()",
            "Foo#a( )",
            "Foo#a(int , int)",
            "Foo#a( int )",
            "Foo#a(int x)",
            "Foo#a(int x, int y)",
            "Foo#a(int...)",
            "Foo#a(int ...)",
            "Foo#a(int... x)",
            "Foo#a(String... args)",
            "Foo#a(int\\[\\])",
            "Foo#a(int \\[\\])",
            "Foo#a(int\\[\\] x)",
            "Foo#a(java. lang.String)",
            "Foo#a(List<String, Integer>)",
            "Foo#a(List<? extends Number>)",
            "Foo#a(List<?extends Number>)",
            "Foo#a(List<? super Number> x)",
            "Foo#a(Map<K, List<V>>)",
            "Foo#a(a.b.C<D>.E<F>)",
            "Foo#a(List<String\\[\\]>)",
        ] {
            assert!(is_reference(label), "{label}");
        }
        for label in [
            "Foo#a(?)",
            "Foo#a(int,)",
            "Foo#a(,int)",
            "Foo#a(int,,int)",
            "Foo#a(,)",
            "Foo#a(final int)",
            "Foo#a(@A int)",
            "Foo#a(int)x",
            "Foo#a(int",
            "Foo#a)",
            "Foo#a(int)(int)",
            "Foo#a(a.b..c)",
            "Foo#a(.a)",
            "Foo#a(a.)",
            "Foo#a(1)",
            "Foo#a(a-b)",
            "Foo#a(int&int)",
            "Foo#a(Foo#Bar)",
            "Foo#a(String,...)",
            "Foo#a(...)",
            "Foo#a(String x...)",
            "Foo#a(int x y)",
            "Foo#a(int int)",
            "Foo#a(List<? extends>)",
            "Foo#a(int x\\[\\])",
        ] {
            assert!(!is_reference(label), "{label}");
        }
    }

    #[test]
    fn type_arguments_accept_types_and_wildcards() {
        for label in ["List<?>", "List<?,?>", "List<List<T>>", "List<String>#a", "a.b.List<String>", "Foo.Bar<T>#baz"] {
            assert!(is_reference(label), "{label}");
        }
        for label in ["List<>", "List<String>>", "List<<String>", "List<String", "List<T extends X>", "List<A&B>"] {
            assert!(!is_reference(label), "{label}");
        }
        // A member has no type arguments.
        for label in ["Foo#a<T>", "Foo#<T>a", "Foo<T>#bar<T>"] {
            assert!(!is_reference(label), "{label}");
        }
    }

    #[test]
    fn a_fragment_contains_no_slash_and_no_open_parenthesis() {
        for label in ["x##", "##", "###", "x##a-b_c.d", "x##a%20b", "x##a#b", "x##a(b)", "x##a()", "x##(a)", "x##a)b"] {
            assert!(is_reference(label), "{label}");
        }
        for label in
            ["x##a/b", "x##a/", "x##/a", "x##a(b", "x##a(b)c", "x##a(b)(c)", "x##a(b/c)", "Foo#a##b", "Foo#a(int)##x"]
        {
            assert!(!is_reference(label), "{label}");
        }
    }

    #[test]
    fn the_spec_allows_a_blank_only_in_a_parameter_list() {
        // javadoc 25.0.5.1 reads each of these as a reference, and the reader follows the spec.
        for label in [
            "Foo <T>",
            "Foo##x y",
            "List <String>",
            "List< String>",
            "List<String >",
            "List<String, Integer>",
            "List<? extends Number>",
            "a .b",
            "a. b",
            "a##b c",
            "x##a(b c)",
        ] {
            assert!(!is_reference(label), "{label}");
        }
    }
}
