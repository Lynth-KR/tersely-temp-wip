// SPDX-License-Identifier: MIT AND BSD-2-Clause
//! The signatures of the directives that docutils and Sphinx register are here.
//! `parse_directive_block` of `docutils/parsers/rst/states.py` reads a directive by these values.
//! Each entry comes from the directive class that the registry names.
//! The docutils directives come from `_directive_registry` in `docutils/parsers/rst/directives/__init__.py`.
//! The Sphinx directives come from `sphinx/directives/`, `sphinx/domains/changeset.py` and the extensions of Sphinx.

use Argument::{Markup, Prose, Version};
use Body::{Code, Markup as BodyMarkup};

/// The options that a directive takes (`option_spec`).
#[derive(Clone, Copy)]
pub(super) enum Options {
    /// The directive has no `option_spec`, so proseloot reads no field list of options.
    None,
    /// The directive has an `option_spec` of options that proseloot does not check.
    Any,
    /// The directive has an `option_spec` with these names.
    Names(&'static [&'static str]),
}

/// What the text of the argument of a directive is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Argument {
    /// The argument is a name, a path or a signature, which no reader reads as text.
    Markup,
    /// The argument is a title or another text that the tool renders.
    Prose,
    /// The first word of the argument is a version, and the rest is text (`VersionChange` in `domains/changeset.py`).
    Version,
}

/// What the content of a directive is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Body {
    /// Docutils parses the content as `reStructuredText`.
    Prose,
    /// The directive renders the content verbatim, as code or as data.
    Code,
    /// The content is not text, such as the names of a `toctree`.
    Markup,
}

/// Whether a directive takes content (`has_content`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Content {
    /// The directive takes no content, and content makes an error.
    No,
    /// The directive takes content, and runs without it.
    Allowed,
    /// The directive calls `assert_has_content`, so empty content makes an error.
    Required,
}

/// The signature of a directive.
#[derive(Clone, Copy)]
pub(super) struct Spec {
    pub(super) required: usize,
    pub(super) optional: usize,
    pub(super) final_whitespace: bool,
    pub(super) content: Content,
    pub(super) options: Options,
    pub(super) argument: Argument,
    pub(super) body: Body,
    /// The directive describes a Python object, so the field lists of its content are those of a docstring.
    pub(super) python_object: bool,
}

const CLASS_NAME: Options = Options::Names(&["class", "name"]);

const GRAPHVIZ: Options = Options::Names(&["alt", "align", "caption", "layout", "graphviz_dot", "name", "class"]);

const fn spec(
    (required, optional, final_whitespace): (usize, usize, bool),
    content: Content,
    options: Options,
    argument: Argument,
    body: Body,
) -> Spec {
    Spec { required, optional, final_whitespace, content, options, argument, body, python_object: false }
}

/// A directive that the Sphinx extensions can add and that this table does not know.
/// It takes any argument and any option, because its class decides, and its content is text.
const UNKNOWN: Spec = spec((0, usize::MAX / 2, true), Content::Allowed, Options::Any, Markup, Body::Prose);

/// The directives of the Python domain (`sphinx/domains/python/__init__.py`) are `ObjectDescription` directives.
/// The default domain of Sphinx is the Python domain, so `class` is `py:class`, not the directive of docutils.
const PYTHON_OBJECTS: &[&str] = &[
    "function",
    "method",
    "class",
    "attribute",
    "data",
    "exception",
    "classmethod",
    "staticmethod",
    "decorator",
    "decoratormethod",
    "property",
    "type",
];

/// Returns the signature of the directive `name`, in lowercase, as docutils registers it.
pub(super) fn spec_of(name: &str) -> Spec {
    let bare = name.strip_prefix("py:").unwrap_or(name);
    if PYTHON_OBJECTS.contains(&bare) {
        return Spec { python_object: true, ..UNKNOWN };
    }
    DIRECTIVES.iter().find(|(names, _)| names.contains(&name)).map_or(UNKNOWN, |&(_, spec)| spec)
}

/// This table lists the directives by name.
/// `BaseAdmonition` takes its text as content, and Sphinx registers `seealso` and `todo` the same way.
/// `Content::Required` marks the classes that call `assert_has_content`.
/// They are in `docutils/parsers/rst/directives/` and in `sphinx/directives/patches.py`.
static DIRECTIVES: &[(&[&str], Spec)] = &[
    (
        &["attention", "caution", "danger", "error", "hint", "important", "note", "tip", "warning", "seealso", "todo"],
        spec((0, 0, true), Content::Required, CLASS_NAME, Markup, Body::Prose),
    ),
    (&["admonition"], spec((1, 0, true), Content::Required, CLASS_NAME, Prose, Body::Prose)),
    (&["rst-class", "cssclass"], spec((1, 0, true), Content::Allowed, Options::None, Markup, Body::Prose)),
    (
        &["code"],
        spec(
            (0, 1, false),
            Content::Required,
            Options::Names(&["class", "force", "name", "number-lines"]),
            Markup,
            Code,
        ),
    ),
    (
        &["code-block", "sourcecode"],
        spec(
            (0, 1, false),
            Content::Allowed,
            Options::Names(&[
                "force",
                "linenos",
                "dedent",
                "lineno-start",
                "emphasize-lines",
                "caption",
                "class",
                "name",
            ]),
            Markup,
            Code,
        ),
    ),
    (&["compound"], spec((0, 0, false), Content::Required, CLASS_NAME, Markup, Body::Prose)),
    (&["container"], spec((0, 1, true), Content::Required, Options::Names(&["name"]), Markup, Body::Prose)),
    (
        &["contents"],
        spec((0, 1, true), Content::No, Options::Names(&["backlinks", "class", "depth", "local"]), Prose, Body::Prose),
    ),
    (
        &["csv-table"],
        spec(
            (0, 1, true),
            Content::Required,
            Options::Names(&[
                "align",
                "class",
                "delim",
                "encoding",
                "escape",
                "file",
                "header",
                "header-rows",
                "keepspace",
                "name",
                "quote",
                "stub-columns",
                "url",
                "width",
                "widths",
            ]),
            Prose,
            Code,
        ),
    ),
    (&["meta"], spec((0, 0, false), Content::Required, Options::None, Markup, BodyMarkup)),
    (&["date", "role"], spec((0, 0, false), Content::Allowed, Options::None, Markup, BodyMarkup)),
    (&["default-role"], spec((0, 1, false), Content::No, Options::None, Markup, Body::Prose)),
    (
        &["epigraph", "highlights", "pull-quote", "header", "footer"],
        spec((0, 0, false), Content::Required, Options::None, Markup, Body::Prose),
    ),
    (&["acks"], spec((0, 0, false), Content::Allowed, Options::None, Markup, Body::Prose)),
    (&["hlist"], spec((0, 0, false), Content::Allowed, Options::Names(&["columns"]), Markup, Body::Prose)),
    (
        &["figure"],
        spec(
            (1, 0, true),
            Content::Allowed,
            Options::Names(&[
                "align", "alt", "class", "figclass", "figname", "figwidth", "height", "loading", "name", "scale",
                "target", "width",
            ]),
            Markup,
            Body::Prose,
        ),
    ),
    (
        &["image"],
        spec(
            (1, 0, true),
            Content::No,
            Options::Names(&["align", "alt", "class", "height", "loading", "name", "scale", "target", "width"]),
            Markup,
            Body::Prose,
        ),
    ),
    (
        &["include"],
        spec(
            (1, 0, true),
            Content::No,
            Options::Names(&[
                "class",
                "code",
                "encoding",
                "end-before",
                "end-line",
                "literal",
                "name",
                "number-lines",
                "parser",
                "start-after",
                "start-line",
                "tab-width",
            ]),
            Markup,
            Body::Prose,
        ),
    ),
    (
        &["literalinclude"],
        spec(
            (1, 0, true),
            Content::No,
            Options::Names(&[
                "dedent",
                "linenos",
                "lineno-start",
                "lineno-match",
                "tab-width",
                "language",
                "force",
                "encoding",
                "pyobject",
                "lines",
                "start-after",
                "end-before",
                "start-at",
                "end-at",
                "prepend",
                "append",
                "emphasize-lines",
                "caption",
                "class",
                "name",
                "diff",
            ]),
            Markup,
            Body::Prose,
        ),
    ),
    (
        &["inheritance-diagram"],
        spec(
            (1, 0, true),
            Content::No,
            Options::Names(&["parts", "private-bases", "caption", "top-classes", "include-subclasses"]),
            Markup,
            Body::Prose,
        ),
    ),
    (&["index"], spec((1, 0, true), Content::No, Options::Names(&["name"]), Markup, Body::Prose)),
    (&["line-block"], spec((0, 0, false), Content::Required, CLASS_NAME, Markup, Body::Prose)),
    (
        &["list-table"],
        spec(
            (0, 1, true),
            Content::Required,
            Options::Names(&["align", "class", "header-rows", "name", "stub-columns", "width", "widths"]),
            Prose,
            Body::Prose,
        ),
    ),
    (
        &["table"],
        spec(
            (0, 1, true),
            Content::Required,
            Options::Names(&["align", "class", "name", "width", "widths"]),
            Prose,
            Body::Prose,
        ),
    ),
    (
        &["math"],
        spec(
            (0, 1, true),
            Content::Required,
            Options::Names(&["label", "name", "class", "no-wrap", "nowrap"]),
            Markup,
            Code,
        ),
    ),
    (&["parsed-literal"], spec((0, 0, false), Content::Required, CLASS_NAME, Markup, Code)),
    (
        &["raw"],
        spec((1, 0, true), Content::Required, Options::Names(&["class", "encoding", "file", "url"]), Markup, Code),
    ),
    (&["replace"], spec((0, 0, false), Content::Required, Options::None, Markup, BodyMarkup)),
    (
        &["rubric"],
        spec((1, 0, true), Content::No, Options::Names(&["class", "name", "heading-level"]), Prose, Body::Prose),
    ),
    (&["centered"], spec((1, 0, true), Content::No, Options::None, Prose, Body::Prose)),
    (
        &["sectnum"],
        spec((0, 0, false), Content::No, Options::Names(&["depth", "prefix", "start", "suffix"]), Markup, Body::Prose),
    ),
    (
        &["sidebar"],
        spec((0, 1, true), Content::Required, Options::Names(&["class", "name", "subtitle"]), Prose, Body::Prose),
    ),
    (&["target-notes"], spec((0, 0, false), Content::No, Options::Names(&["class"]), Markup, Body::Prose)),
    (&["title"], spec((1, 0, true), Content::No, Options::None, Markup, Body::Prose)),
    (&["unicode"], spec((1, 0, true), Content::No, Options::Names(&["ltrim", "rtrim", "trim"]), Markup, Body::Prose)),
    (&["topic"], spec((1, 0, true), Content::Required, CLASS_NAME, Prose, Body::Prose)),
    (
        &["highlight"],
        spec((1, 0, false), Content::No, Options::Names(&["force", "linenothreshold"]), Markup, Body::Prose),
    ),
    (&["default-domain"], spec((1, 0, false), Content::No, Options::None, Markup, Body::Prose)),
    (
        &["tabularcolumns", "sectionauthor", "codeauthor", "moduleauthor"],
        spec((1, 0, true), Content::No, Options::None, Markup, Body::Prose),
    ),
    (&["only", "ifconfig"], spec((1, 0, true), Content::Allowed, Options::None, Markup, Body::Prose)),
    (
        &["toctree"],
        spec(
            (0, 0, false),
            Content::Allowed,
            Options::Names(&[
                "maxdepth",
                "name",
                "class",
                "caption",
                "glob",
                "hidden",
                "includehidden",
                "numbered",
                "titlesonly",
                "reversed",
            ]),
            Markup,
            BodyMarkup,
        ),
    ),
    (
        &["autosummary"],
        spec(
            (0, 0, false),
            Content::Allowed,
            Options::Names(&["caption", "class", "toctree", "nosignatures", "recursive", "signatures", "template"]),
            Markup,
            BodyMarkup,
        ),
    ),
    (&["todolist"], spec((0, 0, false), Content::No, Options::None, Markup, Body::Prose)),
    (&["graphviz"], spec((0, 1, false), Content::Allowed, GRAPHVIZ, Markup, Code)),
    (&["graph", "digraph"], spec((1, 0, false), Content::Allowed, GRAPHVIZ, Markup, Code)),
    (
        &["doctest", "testoutput"],
        spec(
            (0, 1, true),
            Content::Allowed,
            Options::Names(&["hide", "no-trim-doctest-flags", "options", "pyversion", "skipif", "trim-doctest-flags"]),
            Markup,
            Code,
        ),
    ),
    (
        &["testcode"],
        spec(
            (0, 1, true),
            Content::Allowed,
            Options::Names(&["hide", "no-trim-doctest-flags", "pyversion", "skipif", "trim-doctest-flags"]),
            Markup,
            Code,
        ),
    ),
    (&["testsetup", "testcleanup"], spec((0, 1, true), Content::Allowed, Options::Names(&["skipif"]), Markup, Code)),
    (&["productionlist"], spec((0, 1, true), Content::Allowed, Options::Any, Markup, Code)),
    (
        &[
            "versionadded",
            "versionchanged",
            "deprecated",
            "versionremoved",
            "version-added",
            "version-changed",
            "version-deprecated",
            "version-removed",
        ],
        spec((1, 1, true), Content::Allowed, Options::None, Version, Body::Prose),
    ),
];
