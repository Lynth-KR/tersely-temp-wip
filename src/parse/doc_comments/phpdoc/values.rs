// SPDX-License-Identifier: MIT
//! This module finds where the values of a tag end and its description starts, for the tags that `phpdoc-parser` 2.3.2
//! reads in `phpDocumentor` 3.10.0.
//!
//! It follows the rules of `TypeParser.php` that end a type: a blank outside brackets and quotation marks ends it,
//! unless an operator continues it.
//! It follows `PhpDocParser.php` for the order of the values of each tag.
//! It reads no inner structure of a type.
//!
//! The rules derive from `phpdoc-parser` 2.3.2 (MIT License).

use std::sync::LazyLock;

use regex::Regex;

/// This enum is the order of the values of a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TagValueKind {
    /// This variant represents a type and a variable right after it.
    /// `@param`, `@var`, `@property` and its variants, and `@global` have this order.
    /// `parseParamTagValue` and `parseVarTagValue` accept the variable only right after the type.
    Named,
    /// This variant represents a type alone.
    /// `@return`, `@extends`, `@implements`, `@template-extends` and `@template-implements` have this order.
    Type,
    /// This variant represents a name, a bound after `of`, `as` or `super`, and a default after `=`.
    /// `parseTemplateTagValue` reads this order.
    Template,
    /// This variant represents the signature of a method (`parseMethodTagValue`).
    Method,
    /// This variant represents a variable alone.
    /// `parseParamImmediatelyInvokedCallableTagValue` and `parsePureUnlessCallableIsImpureTagValue` read this order.
    Variable,
    /// This variant represents the name of an alias, an optional `=` and a type, with no description.
    /// `parseTypeAliasTagValue` reads this order.
    Alias,
    /// This variant represents an alias, `from` and a class, and an optional `as` and a name, with no description
    /// (`parseTypeAliasImportTagValue`).
    Import,
    /// This variant represents an optional `!` and `=`, a type, and a variable with an optional property or method.
    /// `parseAssertTagValue` reads this order.
    Assert,
}

/// Returns the order of the values of the tag `name`.
/// The tags are those that `parseTagValue` of `phpdoc-parser` 2.3.2 reads, and `@global`, which the guide writes as
/// `@var`.
/// `@throws`, `@mixin` and `@deprecated` are not here, because `ReflectionDocBlock` 5.6.7 reads them with its own
/// classes.
/// `TemplateCovariant` of `ReflectionDocBlock` reads `@template-covariant` too, but it treats the first word as the
/// type and the bound as a description.
/// `phpdoc-parser`, which `PHPStan` and Psalm run, reads the tag as a template, so the reader does too.
pub(super) fn value_kind_of(name: &str) -> Option<TagValueKind> {
    let kind = match name {
        "param"
        | "phpstan-param"
        | "psalm-param"
        | "phan-param"
        | "param-closure-this"
        | "phpstan-param-closure-this"
        | "param-out"
        | "phpstan-param-out"
        | "psalm-param-out"
        | "var"
        | "phpstan-var"
        | "psalm-var"
        | "phan-var"
        | "property"
        | "property-read"
        | "property-write"
        | "phpstan-property"
        | "phpstan-property-read"
        | "phpstan-property-write"
        | "psalm-property"
        | "psalm-property-read"
        | "psalm-property-write"
        | "phan-property"
        | "phan-property-read"
        | "phan-property-write"
        | "global" => TagValueKind::Named,
        "return"
        | "phpstan-return"
        | "psalm-return"
        | "phan-return"
        | "phan-real-return"
        | "phpstan-throws"
        | "phan-mixin"
        | "psalm-require-extends"
        | "phpstan-require-extends"
        | "psalm-require-implements"
        | "phpstan-require-implements"
        | "psalm-inheritors"
        | "phpstan-sealed"
        | "extends"
        | "phpstan-extends"
        | "phan-extends"
        | "phan-inherits"
        | "template-extends"
        | "implements"
        | "phpstan-implements"
        | "template-implements"
        | "use"
        | "phpstan-use"
        | "template-use"
        | "phpstan-this-out"
        | "phpstan-self-out"
        | "psalm-this-out"
        | "psalm-self-out" => TagValueKind::Type,
        "template"
        | "phpstan-template"
        | "psalm-template"
        | "phan-template"
        | "template-covariant"
        | "phpstan-template-covariant"
        | "psalm-template-covariant"
        | "template-contravariant"
        | "phpstan-template-contravariant"
        | "psalm-template-contravariant" => TagValueKind::Template,
        "method" | "phpstan-method" | "psalm-method" | "phan-method" => TagValueKind::Method,
        "param-immediately-invoked-callable"
        | "phpstan-param-immediately-invoked-callable"
        | "param-later-invoked-callable"
        | "phpstan-param-later-invoked-callable"
        | "pure-unless-callable-is-impure"
        | "phpstan-pure-unless-callable-is-impure" => TagValueKind::Variable,
        "phpstan-type" | "psalm-type" | "phan-type" => TagValueKind::Alias,
        "phpstan-import-type" | "psalm-import-type" => TagValueKind::Import,
        "phpstan-assert"
        | "phpstan-assert-if-true"
        | "phpstan-assert-if-false"
        | "psalm-assert"
        | "psalm-assert-if-true"
        | "psalm-assert-if-false"
        | "phan-assert"
        | "phan-assert-if-true"
        | "phan-assert-if-false" => TagValueKind::Assert,
        _ => return None,
    };
    Some(kind)
}

const OPEN: &[u8] = b"<({[";
const CLOSE: &[u8] = b">)}]";

/// This matches `<`, a name and `>`, the start of an HTML element (`isHtml` of `TypeParser.php`).
static HTML: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A<([A-Za-z_][\w-]*)>"));

/// This matches a variable that a `&` marks as a reference, which ends a type that no intersection continues.
static REFERENCE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A&\s*(?:\.\.\.)?\s*\$"));

/// This matches the variable after a type (`&`, `...` and `$name`).
static VARIABLE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A&?\s*(?:\.\.\.)?\s*\$\w+"));

/// This matches a variable that `parseRequiredVariableName` reads.
static REQUIRED: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A\$\w+"));

/// This matches the parameter of an assertion.
/// That parameter is a variable, or `$this`, with an optional property or method.
static ASSERTED: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A\$\w+(?:\s*->\s*\w+(?:\s*\(\s*\))?)?"));

/// This matches the keyword before the bound of a template.
static BOUND: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A(?:of|as|super)\s+"));

/// This matches a name of PHP.
static NAME: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A[A-Za-z_\x{80}-\x{10FFFF}][\w\x{80}-\x{10FFFF}]*"));

/// Reports whether `after` starts with an HTML comment, or with an HTML element that closes later.
/// `isHtml` reads such an element as not a generic, and it does not recognize a comment.
/// No generic starts with `<!--`.
/// A directive of Tersely after a type is such an HTML comment.
fn is_html(after: &str) -> bool {
    after.starts_with("<!--")
        || HTML.captures(after).is_some_and(|captures| {
            captures
                .get(0)
                .zip(captures.get(1))
                .is_some_and(|(all, name)| after[all.end()..].contains(&format!("</{}>", name.as_str())))
        })
}

/// Reports whether `byte` is a blank (a space, a tab or a line feed) between the tokens of a type.
fn is_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n')
}

fn skip_blanks(body: &str, at: usize) -> usize {
    at + body.as_bytes()[at.min(body.len())..].iter().take_while(|&&byte| is_blank(byte)).count()
}

/// Returns the end of the type that starts at `start`.
/// That end is the first blank outside brackets and quotation marks that no operator continues.
/// A `|`, a `&` or a `:` before the blank continues the type.
/// So do a `|` after it, a `&` after it that marks no reference, and a `<` after it that starts no HTML.
fn type_end(body: &str, start: usize) -> usize {
    let bytes = body.as_bytes();
    let mut depth = 0i64;
    let mut quote: Option<u8> = None;
    let mut at = start;
    while at < bytes.len() {
        let byte = bytes[at];
        if let Some(open) = quote {
            if byte == b'\\' {
                at += 2;
                continue;
            }
            if byte == open {
                quote = None;
            }
        } else if depth > 0 && body[at..].starts_with("//") {
            // `skipNewLineTokensAndConsumeComments` skips a comment to the end of its line inside brackets.
            at += body[at..].find('\n').unwrap_or(body.len() - at);
            continue;
        } else if byte == b'\'' || byte == b'"' {
            quote = Some(byte);
        } else if OPEN.contains(&byte) {
            depth += 1;
        } else if CLOSE.contains(&byte) {
            depth -= 1;
        } else if is_blank(byte) && depth == 0 && at > start {
            let before = body[start..at].trim_end();
            let after = body[at..].trim_start();
            let continues = before.ends_with(['|', '&', ':'])
                || after.starts_with('|')
                || (after.starts_with('&') && !REFERENCE.is_match(after))
                || (after.starts_with('<') && !is_html(after));
            if !continues {
                return at;
            }
        }
        at += 1;
    }
    bytes.len()
}

/// Returns the end of the bracket group that opens at `at`, with quotation marks.
fn group_end(body: &str, at: usize) -> usize {
    let bytes = body.as_bytes();
    let mut depth = 0i64;
    let mut quote: Option<u8> = None;
    let mut at = at;
    while at < bytes.len() {
        let byte = bytes[at];
        if let Some(open) = quote {
            if byte == b'\\' {
                at += 2;
                continue;
            }
            if byte == open {
                quote = None;
            }
        } else if depth > 0 && body[at..].starts_with("//") {
            // `skipNewLineTokensAndConsumeComments` skips a comment to the end of its line inside brackets.
            at += body[at..].find('\n').unwrap_or(body.len() - at);
            continue;
        } else if byte == b'\'' || byte == b'"' {
            quote = Some(byte);
        } else if OPEN.contains(&byte) {
            depth += 1;
        } else if CLOSE.contains(&byte) {
            depth -= 1;
            if depth == 0 {
                return at + 1;
            }
        }
        at += 1;
    }
    bytes.len()
}

/// Returns the start of the description of a method (`parseMethodTagValue`).
/// The method is the first name outside brackets whose parameters no `:` of a callable follows.
/// A body with no such name is all description.
fn method_description(body: &str) -> usize {
    let bytes = body.as_bytes();
    let mut depth = 0i64;
    let mut at = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        if OPEN.contains(&byte) {
            depth += 1;
        } else if CLOSE.contains(&byte) {
            depth -= 1;
        } else if depth == 0 && body.is_char_boundary(at) {
            // Rejecting matches after an identifier character or `\` prevents namespaced return types from matching.
            let is_joined = at > 0
                && body[..at].chars().next_back().is_some_and(|ch| ch.is_alphanumeric() || ch == '_' || ch == '\\');
            if let Some(name) = (!is_joined).then(|| NAME.find(&body[at..])).flatten() {
                let mut next = skip_blanks(body, at + name.end());
                if body[next..].starts_with('<') {
                    next = skip_blanks(body, group_end(body, next));
                }
                if body[next..].starts_with('(') {
                    let end = group_end(body, next);
                    if !body[skip_blanks(body, end)..].starts_with(':') {
                        return skip_blanks(body, end);
                    }
                }
                at += name.end();
                continue;
            }
        }
        at += 1;
    }
    0
}

/// Returns the byte of `body` where the description of a tag with `kind` starts.
/// When the tag has no description, this function returns the length of `body`.
pub(super) fn description_start(kind: TagValueKind, body: &str) -> usize {
    let start = match kind {
        TagValueKind::Named => {
            let mut at = 0;
            // `$this` is a type (`TOKEN_THIS_VARIABLE`), and any other variable first has no type before it.
            let is_this_type = body
                .strip_prefix("$this")
                .is_some_and(|rest| !rest.starts_with(|ch: char| ch.is_alphanumeric() || ch == '_'));
            if is_this_type || !["$", "&$", "...$", "&...$"].iter().any(|start| body.starts_with(start)) {
                at = skip_blanks(body, type_end(body, 0));
            }
            if let Some(variable_match) = VARIABLE.find(&body[at..]) {
                at += variable_match.end();
            }
            at
        }
        TagValueKind::Type => type_end(body, 0),
        TagValueKind::Template => {
            let mut at = skip_blanks(body, body.find(|ch: char| ch.is_whitespace()).unwrap_or(body.len()));
            if let Some(bound_match) = BOUND.find(&body[at..]) {
                at = skip_blanks(body, type_end(body, at + bound_match.end()));
            }
            if body[at..].starts_with('=') {
                at = skip_blanks(body, type_end(body, skip_blanks(body, at + 1)));
            }
            at
        }
        TagValueKind::Method => method_description(body),
        TagValueKind::Variable => REQUIRED.find(body).map_or(0, |variable_match| variable_match.end()),
        // `TypeAliasTagValueNode` and `TypeAliasImportTagValueNode` contain no description.
        TagValueKind::Alias | TagValueKind::Import => body.len(),
        TagValueKind::Assert => {
            let mut at = 0;
            for mark in ['!', '='] {
                if body[at..].starts_with(mark) {
                    at = skip_blanks(body, at + 1);
                }
            }
            at = skip_blanks(body, type_end(body, at));
            at + ASSERTED.find(&body[at..]).map_or(0, |target_match| target_match.end())
        }
    };
    let start = start.min(body.len());
    start + (body.len() - start - body[start..].trim_start().len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn description_of<'a>(name: &str, body: &'a str) -> &'a str {
        value_kind_of(name).map_or(body, |kind| &body[description_start(kind, body)..])
    }

    #[test]
    fn a_type_ends_at_a_blank_that_no_operator_continues() {
        assert_eq!(description_of("param", "string $name The name."), "The name.");
        assert_eq!(description_of("param", "array<string, mixed>  $args The arguments."), "The arguments.");
        assert_eq!(description_of("param", "Closure(Request): Response  $next The next."), "The next.");
        assert_eq!(description_of("param", "int | string $x Either."), "Either.");
        assert_eq!(description_of("param", "array{a: int, 'b c': string} $x A shape."), "A shape.");
        assert_eq!(description_of("param", "array &$array The array."), "The array.");
        assert_eq!(description_of("param", "string ...$parts The parts."), "The parts.");
        assert_eq!(description_of("param", "$untyped No type."), "No type.");
        assert_eq!(description_of("param", "int The default number."), "The default number.");
        assert_eq!(description_of("param", "string, boolean"), "boolean");
        assert_eq!(description_of("var", "array <int, string>"), "");
        assert_eq!(description_of("var", "list<string> the $select of every request"), "the $select of every request");
        assert_eq!(description_of("return", "Foo <b>bold</b> text"), "<b>bold</b> text");
        assert_eq!(description_of("return", "int\n<!-- A note. -->"), "<!-- A note. -->");
        assert_eq!(description_of("return", "array<string,\n  int> The map."), "The map.");
        assert_eq!(description_of("return", "static"), "");
    }

    #[test]
    fn the_tags_of_phpstan_psalm_and_phan_consume_the_values_that_phpdoc_parser_reads() {
        assert_eq!(description_of("phpstan-param", "list<int> $ids The ids."), "The ids.");
        assert_eq!(description_of("psalm-return", "non-empty-string The name."), "The name.");
        assert_eq!(description_of("phpstan-sealed", "MutablePath"), "");
        assert_eq!(description_of("use", "HasFactory<UserFactory> The factory."), "The factory.");
        assert_eq!(description_of("param-immediately-invoked-callable", "$callback Runs now."), "Runs now.");
        assert_eq!(description_of("phpstan-type", "Row array{id: int, name: string}"), "");
        assert_eq!(description_of("psalm-type", "Row = array{id: int}"), "");
        assert_eq!(description_of("phpstan-import-type", "Row from Table as TableRow"), "");
        assert_eq!(description_of("phpstan-assert", "!null $this->value"), "");
        assert_eq!(description_of("phpstan-assert-if-true", "=int $x The x."), "The x.");
        assert_eq!(description_of("phpstan-assert", "string $this->name() The name."), "The name.");
        assert_eq!(description_of("template-contravariant", "T of object"), "");
        assert_eq!(description_of("template-covariant", "TId of IdInterface = IdInterface The id."), "The id.");
        assert_eq!(
            description_of("phpstan-throws", "RuntimeException|LogicException When it fails."),
            "When it fails."
        );
        assert_eq!(description_of("param-closure-this", "$this  $callback The callback."), "The callback.");
        assert_eq!(description_of("phpstan-type", "Config = array{\n  a?: int, // Defaults to \"x\".\n}"), "");
        assert_eq!(description_of("param", "array{\n  a: int, // The a's value.\n} $x The x."), "The x.");
    }

    #[test]
    fn the_values_of_a_template_and_of_a_method_follow_their_own_order() {
        assert_eq!(description_of("template", "T of array<string, mixed> The type."), "The type.");
        assert_eq!(description_of("template", "T = int Defaults."), "Defaults.");
        assert_eq!(description_of("template", "TKey"), "");
        assert_eq!(
            description_of("method", "static Builder where(string $col, mixed $value) Adds a clause."),
            "Adds a clause."
        );
        assert_eq!(description_of("method", "Closure(int): void make(int $x) Makes one."), "Makes one.");
        assert_eq!(description_of("method", "foo() Plain."), "Plain.");
        assert_eq!(description_of("method", "string name<T>(T $x) Generic."), "Generic.");
    }
}
