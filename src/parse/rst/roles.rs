// SPDX-License-Identifier: MIT AND BSD-2-Clause
//! This module names the roles of interpreted text and says what kind of bytes the text of each role is.
//!
//! `Inliner.interpreted` in `states.py` calls the function that the registry of roles stores for a role.
//! `docutils/parsers/rst/roles.py` and Sphinx define those functions.
//! The reader omits the function of a role and retains its name and the way it reads its text (`prose.md`).
//! The names derive from `roles.py` and `languages/en.py` of docutils 0.23.1 and `sphinx/roles.py` of Sphinx 9.2.0.
//! They also derive from the `roles` of each domain of Sphinx, which a `Sphinx` application lists.

use std::sync::LazyLock;

use fancy_regex::Regex;

/// This enum specifies how the reader reads the text of a role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RoleKind {
    /// The text is words of a sentence, as for `emphasis`.
    Prose,
    /// The text is an abbreviation and an explanation in parentheses (`abbr` of Sphinx).
    Abbreviation,
    /// The role accepts `title <target>`: the title is Prose, and without a title the text becomes Masked.
    Reference,
    /// The role accepts `title <target>` too, and the text with no title is a term, which is words: `term`.
    Term,
    /// This variant covers every other role, and the text with no role where the default role is code.
    /// The text is code.
    Code,
}

/// This list contains the names of the roles whose text is words of a sentence.
/// `roles.py` registers `emphasis`, `strong`, `subscript`, `superscript`, `title-reference`, `abbreviation` and
/// `acronym`, and `languages/en.py` maps the short names `sub`, `sup`, `title`, `t`, `ab` and `ac` to them.
/// `sphinx/roles.py` defines `dfn` of `generic_docroles` as an emphasis.
const PROSE_ROLES: &[&str] = &[
    "emphasis",
    "strong",
    "subscript",
    "sub",
    "superscript",
    "sup",
    "title-reference",
    "title",
    "t",
    "abbreviation",
    "ab",
    "acronym",
    "ac",
    "dfn",
];

/// This list contains the names of the roles of the domains of Sphinx and of `sphinx/roles.py` that are `XRefRole`.
/// An `XRefRole` splits its text into a title and a target with `explicit_title_re` of `sphinx/util/nodes.py`.
/// The list contains each name that a domain defines, without the name of the domain.
const REFERENCE_ROLES: &[&str] = &[
    // These roles belong to the domains `c` and `cpp`.
    "data",
    "enum",
    "enumerator",
    "func",
    "macro",
    "member",
    "struct",
    "type",
    "union",
    "var",
    "any",
    "class",
    "concept",
    // These roles belong to the domains `js`, `py`, `rst` and `math`.
    "attr",
    "meth",
    "mod",
    "const",
    "deco",
    "exc",
    "obj",
    "dir",
    "role",
    "numref",
    "eq",
    // These names are the roles of the domain `std` and the global role `download`.
    // The global role `any` has the name of the role `any` of the domain `cpp` above.
    "confval",
    "doc",
    "envvar",
    "keyword",
    "option",
    "ref",
    "token",
    "download",
    // The role `autolink` of `sphinx.ext.autosummary` runs the role `obj` of the domain `py`.
    "autolink",
];

/// This table lists the `XRefRole` names of each domain of Sphinx, for a name that carries its domain.
/// `domain.role(name)` of `sphinx_domains.role` (`sphinx/util/docutils.py`, line 362) looks in the roles of one domain.
/// The domains `c` and `cpp` also have the roles `expr` and `texpr`, and those produce code.
const DOMAIN_ROLES: &[(&str, &[&str])] = &[
    ("c", &["data", "enum", "enumerator", "func", "macro", "member", "struct", "type", "union", "var"]),
    ("cpp", &["any", "class", "concept", "enum", "enumerator", "func", "member", "struct", "type", "union", "var"]),
    ("js", &["attr", "class", "data", "func", "meth", "mod"]),
    ("math", &["numref"]),
    ("py", &["attr", "class", "const", "data", "deco", "exc", "func", "meth", "mod", "obj", "type"]),
    ("rst", &["dir", "role"]),
    ("std", STD_ROLES),
];

/// This list contains the roles of the domain `std`, which `sphinx_domains.role` searches after the domain of the name.
const STD_ROLES: &[&str] = &["confval", "doc", "envvar", "keyword", "numref", "option", "ref", "term", "token"];

/// This enum specifies what text in one pair of backquotes with no role is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum DefaultRole {
    /// The text is words, as in the default role `title-reference` of docutils.
    #[default]
    Words,
    /// The text is a name, which is code, as in the style `numpy` of a docstring.
    Name,
    /// The text uses the role that the project declares in its configuration.
    /// That role can be a role that the reader does not know.
    Declared(String),
}

/// Returns how the reader reads the text of the role `name`.
/// The argument `name` is the name as the text of the role provides it, or `None` for text with no role.
/// `roles.role` of docutils lower-cases the name before it finds the role, and so does the reader.
/// `default_role` says what text with no role is.
pub(super) fn kind(name: Option<&str>, default_role: &DefaultRole) -> RoleKind {
    // Text with no role is text of the default role.
    // The docs of docutils name `title-reference`, whose text is words, as the default role, so the text is prose.
    // The reader reads no `conf.py`, where a project can set `default_role`.
    // The `numpy` style is the exception.
    // Its style guide instructs the author to enclose a name in single backquotes.
    // The names are those of a parameter, a module, a class, a function, a method and an attribute.
    // The sections `Parameters`, `Links` and `Common reST concepts` say it.
    // So the text is a name there, which is code.
    // The style guide of Google says nothing about backquotes.
    // napoleon converts a docstring of that style into reStructuredText, so the rule of docutils applies to it.
    // A project can declare the role in its configuration, in place of what the style says.
    // It does so for a build that sets `default_role` in `conf.py`, which the reader does not read.
    let Some(name) = name else {
        return match default_role {
            DefaultRole::Words => RoleKind::Prose,
            DefaultRole::Name => RoleKind::Code,
            DefaultRole::Declared(declared) => kind(Some(declared), &DefaultRole::Words),
        };
    };
    let lower_name = name.to_lowercase();
    // A name with a domain is `domain:name`, which `sphinx_domains.role` splits at the first colon.
    // It looks for the name in that domain and then in `std`.
    // The roles of docutils and the global roles of Sphinx, such as `emphasis` and `abbr`, are in neither.
    // If neither that domain nor `std` contains the name, `roles.role` of docutils receives the whole name.
    // `roles.role` does not know that whole name.
    // An unknown domain only causes a warning, and the search continues in `std`.
    let role_name = if let Some((domain, rest)) = lower_name.split_once(':') {
        let is_in_domain = DOMAIN_ROLES.iter().any(|(candidate, names)| *candidate == domain && names.contains(&rest));
        if !is_in_domain && !STD_ROLES.contains(&rest) {
            return RoleKind::Code;
        }
        rest
    } else {
        lower_name.as_str()
    };
    if PROSE_ROLES.contains(&role_name) {
        RoleKind::Prose
    } else if role_name == "term" {
        // The role `term` of the domain `std` is an `XRefRole`, so it accepts `title <target>` as `ref` does.
        // A glossary term consists of words, so a text with no title is prose.
        RoleKind::Term
    } else if role_name == "abbr" {
        RoleKind::Abbreviation
    } else if REFERENCE_ROLES.contains(&role_name) {
        RoleKind::Reference
    } else {
        // Every other role produces code, such as `code`, `literal` and `kbd`.
        // A role that the reader does not know produces code too.
        RoleKind::Code
    }
}

/// This matches the end of the text of `abbr`, a parenthesized explanation, as `Abbreviation.abbr_re` does.
/// It is `abbr_re` of the class `Abbreviation` in `sphinx/roles.py`, searched in the text of the role.
#[expect(clippy::expect_used, reason = "compiled once from a static literal pattern")]
static ABBR_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)\((.*)\)\z").expect("valid static fancy-regex"));

/// This matches a text with a title before a target in angle brackets, as `explicit_title_re` does.
/// `\x00` before `<` means that a backslash escaped it.
/// It is `explicit_title_re` of `sphinx/util/nodes.py`, and `split_explicit_title` there matches it from the start.
#[expect(clippy::expect_used, reason = "compiled once from a static literal pattern")]
static EXPLICIT_TITLE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)\A(.+?)[\s\x1c-\x1f]*(?<!\x00)<([^<]*?)>\z").expect("valid static fancy-regex"));

/// Returns the byte range of the title in the text of a role that accepts `title <target>`, when the text has a title.
/// It ports `split_explicit_title` of `sphinx/util/nodes.py`.
pub(super) fn explicit_title(text: &str) -> Option<std::ops::Range<usize>> {
    let captures = EXPLICIT_TITLE_RE.captures(text).ok().flatten()?;
    captures.get(1).map(|title| title.range())
}

/// Returns the byte range of the abbreviation in the text of `abbr`.
/// That abbreviation is the text before the explanation, without its whitespace.
/// This function ports the `run` of `Abbreviation` in `sphinx/roles.py`.
/// `run` extracts `self.text[: matched.start()].strip()`.
/// A text with no explanation is the abbreviation whole.
pub(super) fn abbreviation(text: &str) -> std::ops::Range<usize> {
    let Some(explanation) = ABBR_RE.find(text).ok().flatten() else {
        return 0..text.len();
    };
    let before = &text[..explanation.start()];
    let start = before.len() - crate::parse::pytext::lstrip(before).len();
    start..crate::parse::pytext::rstrip(before).len().max(start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_role_determines_the_kind_of_its_text() {
        // The test checks the row "Interpreted text with a role of the list below" of `prose.md`.
        // It also checks the rows "Interpreted text with a code role" and "Interpreted text with no role".
        assert_eq!(kind(Some("emphasis"), &DefaultRole::Words), RoleKind::Prose);
        assert_eq!(kind(Some("Dfn"), &DefaultRole::Words), RoleKind::Prose);
        assert_eq!(kind(Some("term"), &DefaultRole::Words), RoleKind::Term);
        assert_eq!(kind(Some("abbr"), &DefaultRole::Words), RoleKind::Abbreviation);
        assert_eq!(kind(Some("ref"), &DefaultRole::Words), RoleKind::Reference);
        assert_eq!(kind(Some("py:class"), &DefaultRole::Words), RoleKind::Reference);
        assert_eq!(kind(Some("kbd"), &DefaultRole::Words), RoleKind::Code);
        // An unknown domain only causes a warning, and `std` still has `ref`.
        assert_eq!(kind(Some("zz:ref"), &DefaultRole::Words), RoleKind::Reference);
        assert_eq!(kind(Some("py:term"), &DefaultRole::Words), RoleKind::Term);
        assert_eq!(kind(Some("c:emphasis"), &DefaultRole::Words), RoleKind::Code);
        assert_eq!(kind(Some("py:abbr"), &DefaultRole::Words), RoleKind::Code);
        assert_eq!(kind(Some("py:struct"), &DefaultRole::Words), RoleKind::Code);
        assert_eq!(kind(Some("c:struct"), &DefaultRole::Words), RoleKind::Reference);
        assert_eq!(kind(Some("zz:emphasis"), &DefaultRole::Words), RoleKind::Code);
        assert_eq!(kind(None, &DefaultRole::Words), RoleKind::Prose);
        assert_eq!(kind(None, &DefaultRole::Name), RoleKind::Code);
        assert_eq!(kind(None, &DefaultRole::Declared("code".into())), RoleKind::Code);
        assert_eq!(kind(None, &DefaultRole::Declared("emphasis".into())), RoleKind::Prose);
        assert_eq!(kind(None, &DefaultRole::Declared("autolink".into())), RoleKind::Reference);
        assert_eq!(kind(None, &DefaultRole::Declared("py:obj".into())), RoleKind::Reference);
    }

    #[test]
    fn the_title_of_a_reference_stands_before_its_target() {
        assert_eq!(explicit_title("the docs <intro>"), Some(0..8));
        assert_eq!(explicit_title("intro"), None);
        assert_eq!(explicit_title("a \u{0}<b>"), None);
        assert_eq!(explicit_title("<intro>"), None);
    }

    #[test]
    fn the_explanation_of_an_abbreviation_is_the_text_in_parentheses() {
        assert_eq!(abbreviation("LIFO (last-in, first-out)"), 0..4);
        assert_eq!(abbreviation("LIFO"), 0..4);
    }
}
