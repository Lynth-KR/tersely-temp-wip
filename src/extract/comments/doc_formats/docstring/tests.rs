// SPDX-License-Identifier: MIT
//! These tests check the roles of the rows of docstrings in the three styles.

use std::collections::BTreeSet;

use super::*;
use crate::extract::comments::classify::classify;
use crate::extract::comments::doc_formats::testing::applied;
use crate::extract::comments::extract::comments_of;
use crate::extract::document::places_of;

fn rows_from(lines: &[&str]) -> Vec<Row> {
    lines
        .iter()
        .enumerate()
        .map(|(idx, line)| {
            let cols = places_of(line, 0);
            Row::new(idx + 1, (*line).to_string(), cols, "\"\"\"")
        })
        .collect()
}

#[test]
fn google_style_marks_sections_fields_and_rest_constructs() {
    let mut rows = rows_from(&[
        "Send a request.",
        "",
        "    Args:",
        "        url (str): The URL of the request.",
        "        retries:",
        "            How often the request retries.",
        "",
        "    Returns:",
        "        Response: The server response.",
        "",
        "    Usage::",
        "",
        "        answer = run(url)",
    ]);
    read_docstring(&mut rows, DocstringStyle::Google, |_| false);
    assert_eq!(rows[0].role, Some(Role::Prose));
    assert_eq!(rows[2].role, Some(Role::Markup));
    assert_eq!(rows[3].role, Some(Role::Prose));
    assert_eq!(&rows[3].text[rows[3].start..], "The URL of the request.");
    assert_eq!(rows[4].role, Some(Role::Markup));
    assert_eq!(rows[5].role, Some(Role::Prose));
    assert!(rows[5].begin);
    assert_eq!(rows[7].role, Some(Role::Markup));
    assert_eq!(rows[8].role, Some(Role::Prose));
    assert_eq!(&rows[8].text[rows[8].start..], "The server response.");
    assert_eq!(rows[10].text.trim(), "Usage:");
    assert_eq!(rows[12].role, Some(Role::Code));
}

#[test]
fn numpy_style_marks_sections_fields_and_see_also() {
    let mut rows = rows_from(&[
        "Send a request.",
        "",
        "    Parameters",
        "    ----------",
        "    url : str",
        "        The URL of the request.",
        "",
        "    See Also",
        "    --------",
        "    fetch : Get the data.",
        "    post, put",
    ]);
    read_docstring(&mut rows, DocstringStyle::Numpy, |_| false);
    assert_eq!(rows[2].role, Some(Role::Markup));
    assert_eq!(rows[3].role, Some(Role::Markup));
    assert_eq!(rows[4].role, Some(Role::Markup));
    assert_eq!(rows[5].role, Some(Role::Prose));
    assert!(rows[5].begin);
    assert_eq!(rows[7].role, Some(Role::Markup));
    assert_eq!(rows[8].role, Some(Role::Markup));
    assert_eq!(rows[9].role, Some(Role::Prose));
    assert_eq!(&rows[9].text[rows[9].start..], "Get the data.");
    assert_eq!(rows[10].role, Some(Role::Markup));
}

#[test]
fn sphinx_style_marks_fields_directives_doctests_and_roles() {
    let mut rows = rows_from(&[
        "Send a request.",
        "",
        "    :param url: The :class:`Url` here.",
        "    :type url: str",
        "    .. versionadded:: 2.1",
        "        The request retries.",
        "    .. code-block:: python",
        "       :linenos:",
        "",
        "       x = 1",
        "",
        "    >>> x",
        "    1",
    ]);
    read_docstring(&mut rows, DocstringStyle::Sphinx, |_| false);
    assert_eq!(rows[2].role, Some(Role::Prose));
    assert_eq!(&rows[2].text[rows[2].start..], "The :class:`Url` here.");
    assert_eq!(rows[3].role, Some(Role::Markup));
    assert_eq!(rows[4].role, Some(Role::Markup));
    assert_eq!(rows[5].role, Some(Role::Prose));
    assert_eq!(rows[6].role, Some(Role::Markup));
    assert_eq!(rows[7].role, Some(Role::Markup));
    assert_eq!(rows[9].role, Some(Role::Code));
    assert_eq!(rows[11].role, Some(Role::Code));
    assert_eq!(rows[12].role, Some(Role::Code));

    let (sliced, sliced_cols) = rows[2].apply_start();
    let (clean_text, clean_cols) = applied(drop_roles, sliced, sliced_cols);
    assert_eq!(clean_text, "The `Url` here.");
    assert_eq!(clean_cols.len(), clean_text.len());
}

#[test]
fn drop_roles_and_dedent_handle_unicode_columns() {
    let line = "\u{03b1} :py:class:`Foo` \u{03b2}";
    let cols = places_of(line, 0);
    let (clean_text, clean_cols) = applied(drop_roles, line, &cols);
    assert_eq!(clean_text, "\u{03b1} `Foo` \u{03b2}");
    assert_eq!(clean_cols.len(), clean_text.len());

    let mut rows = rows_from(&["  \u{03b1}", "    \u{03b2}", "      \u{03b3}"]);
    prepare(&mut rows);
    assert_eq!(rows[0].text, "\u{03b1}");
    assert_eq!(rows[1].text, "\u{03b2}");
    assert_eq!(rows[2].text, "  \u{03b3}");
    assert_eq!(rows[2].columns, places_of("  \u{03b3}", 4));
}

#[test]
fn marks_titles_transitions_definitions_and_empty_return_type() {
    let mut rows = rows_from(&[
        "requests.utils",
        "~~~~~~~~~~~~~~",
        "",
        "Unix (POSIX):",
        "    The home folder.",
        "",
        "----",
        "",
        "Returns:",
        "    Response:",
        "        The server response.",
    ]);
    read_docstring(&mut rows, DocstringStyle::Google, |_| false);
    // `Text.underline` makes a section title of the first two rows, and the title is a heading.
    assert_eq!((rows[0].role, rows[0].text.as_str(), rows[0].start), (Some(Role::Prose), "# requests.utils", 0));
    assert_eq!(rows[1].role, Some(Role::Markup));
    assert_eq!(rows[3].role, Some(Role::Markup));
    assert_eq!(rows[4].role, Some(Role::Prose));
    assert!(rows[4].begin);
    assert_eq!(rows[6].role, Some(Role::Markup));
    assert_eq!(rows[8].role, Some(Role::Markup));
    assert_eq!(rows[9].role, Some(Role::Markup));
    assert_eq!(rows[10].role, Some(Role::Prose));
    assert!(rows[10].begin);
    assert!(rows[10].tagged);
}

const SPHINX: DocstringStyle = DocstringStyle::Sphinx;
const GOOGLE: DocstringStyle = DocstringStyle::Google;
const NUMPY: DocstringStyle = DocstringStyle::Numpy;

/// Returns the role of each of `rows` in a docstring that starts with a summary row.
/// The summary row gives the other rows the margin that a real docstring has.
/// A blank row gives `""`, markup `M` and code `C`.
/// Prose gives `P`, or `P>` and the text of the row from the place where its prose starts.
/// A heading, which the reader rewrites as `# Title`, gives `H`.
fn roles(style: DocstringStyle, rows: &[&str]) -> Vec<String> {
    let mut all = vec!["Summary.", ""];
    all.extend_from_slice(rows);
    let mut docstring = rows_from(&all);
    read_docstring(&mut docstring, style, |_| false);
    docstring
        .iter()
        .skip(2)
        .map(|row| match row.role {
            _ if row.blank() => String::new(),
            Some(Role::Markup) => "M".to_string(),
            Some(Role::Code) => "C".to_string(),
            Some(Role::Prose) if row.start == 0 && row.text.starts_with("# ") => "H".to_string(),
            _ => {
                let rest = &row.text[row.start..];
                if rest.trim_start() == row.text.trim_start() { "P".to_string() } else { format!("P>{rest}") }
            }
        })
        .collect()
}

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Returns the text that the reader gets for the comments of a Python file, as the pipeline reads it in `style`.
fn prose(text: &str, style: DocstringStyle) -> Result<String, Box<dyn std::error::Error>> {
    let lines: Vec<String> = text.lines().map(ToString::to_string).collect();
    let comments = comments_of("a.py", text).ok_or("missing python comments")?;
    let style = DocStyle { docstring: style, ..DocStyle::default() };
    let classified = classify(&lines, &comments, &BTreeSet::new(), &Tags::default(), Some(Language::Python), style);
    Ok(classified.segments.iter().map(crate::extract::document::Segment::text).collect::<Vec<_>>().join("\n\n"))
}

const SPHINX_DOCSTRING: &str = concat!(
    "\"\"\"Send a request.\n\n",
    ":param url: The URL of the request.\n",
    ":type url: str\n",
    ":param timeout: How long the request waits,\n",
    "    counted in seconds.\n\n",
    "    A second paragraph of the description.\n",
    ":vartype retries: int\n",
    ":raises ValueError: The URL is wrong.\n",
    ":returns:\n",
    "    The response of the server.\n",
    ":rtype: requests.Response\n",
    ":meta private:\n\n",
    ".. versionchanged:: 8.0 The timeout can be a tuple.\n",
    ".. versionadded:: 2.1\n",
    "    The request can retry.\n\n",
    ".. code-block:: python\n",
    "   :linenos:\n\n",
    "   result = compute(url)\n\n",
    ".. note::\n",
    "    Take care with the timeout.\n\n",
    "Run it like this::\n\n",
    "    answer = run(url)\n\n",
    ">>> run(url)\n",
    "['first', 'second']\n",
    "\"\"\"\n"
);

const GOOGLE_DOCSTRING: &str = concat!(
    "\"\"\"Send a request.\n\n",
    "Args:\n",
    "    url (str): The URL of the request.\n",
    "    timeout (float): How long the request waits,\n",
    "        counted in seconds.\n\n",
    "        A second paragraph of the description.\n",
    "    retries:\n",
    "        How often the request retries.\n\n",
    "Returns:\n",
    "    Response: The response of the server.\n\n",
    "Raises:\n",
    "    ValueError: The URL is wrong.\n\n",
    "Example:\n",
    "    >>> run(url)\n",
    "    ['first', 'second']\n\n",
    "    Run it twice.\n\n",
    ".. versionadded:: 2.1\n",
    "    The request can retry.\n\n",
    "Usage::\n\n",
    "    answer = run(url)\n",
    "\"\"\"\n"
);

const NUMPY_DOCSTRING: &str = concat!(
    "\"\"\"Send a request.\n\n",
    "Extended description of the request.\n\n",
    "Parameters\n",
    "----------\n",
    "url : str\n",
    "    The URL of the request.\n",
    "timeout, delay : float, optional\n",
    "    How long the request waits,\n",
    "    counted in seconds.\n\n",
    "    A second paragraph of the description.\n\n",
    "Returns\n",
    "-------\n",
    "requests.Response\n",
    "    The response of the server.\n\n",
    "See Also\n",
    "--------\n",
    "fetch : Get the data without a request.\n",
    "post, put\n\n",
    "Examples\n",
    "--------\n",
    ">>> run(url)\n",
    "['first', 'second']\n\n",
    "Run it twice.\n\n",
    "Heading\n",
    "=======\n\n",
    "Usage::\n\n",
    "    answer = run(url)\n",
    "\"\"\"\n"
);

const SPHINX_MARKUP: &[&str] = &[
    ":param url:",
    ":type url:",
    ":param timeout:",
    ":vartype",
    "int",
    ":raises ValueError:",
    ":returns:",
    ":rtype:",
    "requests.Response",
    ":meta",
    "private",
    ".. versionchanged::",
    "8.0",
    ".. versionadded::",
    "2.1",
    "code-block",
    "linenos",
    "result = compute(url)",
    ".. note::",
    "answer = run(url)",
    "::",
    ">>>",
    "['first', 'second']",
];

const SPHINX_DESCRIPTIONS: &[&str] = &[
    "Send a request.",
    "The URL of the request.",
    "How long the request waits,\ncounted in seconds.",
    "A second paragraph of the description.",
    "The URL is wrong.",
    "The response of the server.",
    "The timeout can be a tuple.",
    "The request can retry.",
    "Take care with the timeout.",
    "Run it like this:",
];

const GOOGLE_MARKUP: &[&str] = &[
    "Args:",
    "url (str):",
    "timeout (float):",
    "retries:",
    "Returns:",
    "Response:",
    "Raises:",
    "ValueError:",
    "Example:",
    ">>>",
    "['first', 'second']",
    ".. versionadded::",
    "2.1",
    "answer = run(url)",
];

const GOOGLE_DESCRIPTIONS: &[&str] = &[
    "Send a request.",
    "The URL of the request.",
    "How long the request waits,\ncounted in seconds.",
    "A second paragraph of the description.",
    "How often the request retries.",
    "The response of the server.",
    "The URL is wrong.",
    "Run it twice.",
    "The request can retry.",
];

const NUMPY_MARKUP: &[&str] = &[
    "Parameters",
    "----------",
    "url : str",
    "timeout, delay : float, optional",
    "Returns",
    "requests.Response",
    "See Also",
    "fetch :",
    "post, put",
    ">>>",
    "['first', 'second']",
    "=======",
    "answer = run(url)",
];

const NUMPY_DESCRIPTIONS: &[&str] = &[
    "Send a request.",
    "Extended description of the request.",
    "The URL of the request.",
    "How long the request waits,\ncounted in seconds.",
    "A second paragraph of the description.",
    "The response of the server.",
    "Get the data without a request.",
    "# Examples",
    "Run it twice.",
    "# Heading",
];

type StyleTable = (DocstringStyle, &'static str, &'static [&'static str], &'static [&'static str]);

const DOCSTRINGS: [StyleTable; 3] = [
    (DocstringStyle::Sphinx, SPHINX_DOCSTRING, SPHINX_MARKUP, SPHINX_DESCRIPTIONS),
    (DocstringStyle::Google, GOOGLE_DOCSTRING, GOOGLE_MARKUP, GOOGLE_DESCRIPTIONS),
    (DocstringStyle::Numpy, NUMPY_DOCSTRING, NUMPY_MARKUP, NUMPY_DESCRIPTIONS),
];

const STYLE_NAMES: [DocstringStyle; 3] = [DocstringStyle::Sphinx, DocstringStyle::Google, DocstringStyle::Numpy];

#[test]
fn a_prompt_marks_no_code_in_a_docstring_and_a_block_after_two_colons_does() -> TestResult {
    // The `reStructuredText` of a docstring has no prompt of a shell, so the doc tools read the line as text.
    let prompt = "\"\"\"Writes the file.\n\nRun it as follows:\n$ uv run x.py\n\"\"\"\n";
    assert!(prose(prompt, DocstringStyle::Google)?.contains("uv run x.py"));
    let block = "\"\"\"Writes the file.\n\nRun it as follows::\n\n    $ uv run x.py\n\"\"\"\n";
    assert!(!prose(block, DocstringStyle::Google)?.contains("uv run x.py"));
    Ok(())
}

#[test]
fn the_markup_of_each_style_is_not_prose_and_each_description_is() -> TestResult {
    for (style, text, markup, descriptions) in DOCSTRINGS {
        let source = format!("def f(url):\n    {}\n    pass\n", text.replace('\n', "\n    "));
        let got = prose(&source, style)?;
        for item in markup {
            assert!(!got.contains(item), "{style:?}: markup {item:?} is prose in {got:?}");
        }
        for item in descriptions {
            assert!(got.contains(item), "{style:?}: description {item:?} is missing in {got:?}");
        }
    }
    Ok(())
}

#[test]
fn the_field_lists_are_read_in_each_style_and_the_sections_in_their_style() -> TestResult {
    // Docutils reads a field list in every docstring, and napoleon leaves it as it is.
    let fields = "\"\"\"Send it.\n\n:param url: The URL of the request.\n:rtype: requests.Response\n\"\"\"\n";
    let sections = "\"\"\"Send it.\n\nArgs:\n    url: The URL of the request.\n\"\"\"\n";
    for style in STYLE_NAMES {
        let got = prose(fields, style)?;
        assert!(got.contains("The URL of the request."), "{style:?}: {got:?}");
        assert!(!got.contains(":param url:") && !got.contains("requests.Response"), "{style:?}: {got:?}");
    }
    assert!(prose(sections, DocstringStyle::Sphinx)?.contains("url: The URL of the request."));
    assert!(!prose(sections, DocstringStyle::Google)?.contains("url:"));
    Ok(())
}

#[test]
fn a_block_that_the_four_space_rule_called_code_is_prose_in_a_style_that_reads_it_so() -> TestResult {
    let text = "\"\"\"Send it.\n\nArgs:\n    url: The URL.\n        It holds the host and the path.\n\"\"\"\n";
    assert!(prose(text, DocstringStyle::Google)?.contains("The URL.\nIt holds the host and the path."));
    let text = "\"\"\"Send it.\n\n.. note::\n    Take care with the host.\n\"\"\"\n";
    assert!(prose(text, DocstringStyle::Sphinx)?.contains("Take care with the host."));
    Ok(())
}

#[test]
fn a_line_of_a_style_that_a_docstring_does_not_use_is_plain_prose() -> TestResult {
    let text = "\"\"\"Send it.\n\nThe notes follow.\n\n    An aside in plain prose.\n\n    >>> run()\n    1\n\"\"\"\n";
    for style in STYLE_NAMES {
        let got = prose(text, style)?;
        assert!(got.contains("The notes follow."), "{style:?}: {got:?}");
        assert!(got.contains("An aside in plain prose."), "{style:?}: {got:?}");
        assert!(!got.contains(">>>"), "{style:?}: {got:?}");
    }
    Ok(())
}

#[test]
fn a_title_a_doctest_and_a_literal_block_are_not_prose_in_any_style() -> TestResult {
    let text = concat!(
        "\"\"\"requests.utils\n~~~~~~~~~~~~~~\n\nThe helpers.\n\n>>> f()\n['a', 'b']\n\n",
        "Use it::\n\n    code()\n\nDone here.\n\n----\n\nEnd.\n\"\"\"\n"
    );
    for style in STYLE_NAMES {
        let got = prose(text, style)?;
        for markup in ["~~~~", "[", "code()", "----", "::"] {
            assert!(!got.contains(markup), "{style:?}: markup {markup:?} is prose in {got:?}");
        }
        for description in ["# requests.utils", "The helpers.", "Use it:", "Done here.", "End."] {
            assert!(got.contains(description), "{style:?}: description {description:?} is missing in {got:?}");
        }
    }
    Ok(())
}

#[test]
fn the_term_of_a_definition_list_is_not_prose_and_its_text_is() -> TestResult {
    let text = "\"\"\"Send it.\n\nUnix (POSIX):\n    The home folder of the user.\n\"\"\"\n";
    for style in STYLE_NAMES {
        let got = prose(text, style)?;
        assert!(!got.contains("Unix"), "{style:?}: {got:?}");
        assert!(got.contains("The home folder of the user."), "{style:?}: {got:?}");
    }
    Ok(())
}

#[test]
fn a_construct_starts_only_at_the_first_line_of_a_block() {
    // `Text.text` in `states.py` of docutils reads a paragraph up to the blank line, so a field, a title and a term
    // inside it are text.
    assert_eq!(
        roles(SPHINX, &["Intro é.", ":param x: mid é.", "Under é", "-----", "Term é", "  def é"]),
        ["P", "P", "P", "P", "P", "P"]
    );
    // The body of a directive is a nested parse, where a paragraph reads the same way (`RSTState.nested_parse`).
    assert_eq!(
        roles(
            SPHINX,
            &[
                ".. note::",
                "",
                "   Para é.",
                "   :param x: mid é.",
                "   Under é",
                "   -----",
                "   Term é",
                "     def é"
            ]
        ),
        ["M", "", "P", "P", "P", "P", "P", "P"]
    );
    // The first line of a nested body starts a block, so a field marker there is a field (`Body.field_marker`).
    assert_eq!(
        roles(SPHINX, &[".. note::", "", "   :param x: first é.", "   second é.", "", "Next é."]),
        ["M", "", "P>first é.", "P", "", "P"]
    );
}

#[test]
fn the_python_domain_hides_the_type_fields_of_the_docstring_only() {
    // `DocFieldTransformer` in `sphinx/util/docfields.py` turns the type fields into references, and
    // `filter_meta_fields` in `sphinx/domains/python/__init__.py` removes `meta`.
    assert_eq!(
        roles(
            SPHINX,
            &[
                ":rtype: int é",
                ":type x: str é",
                ":meta private: é",
                ":returns: ok é.",
                ":vartype v: int é",
                ":kwtype k: int é"
            ]
        ),
        ["M", "M", "M", "P>ok é.", "M", "P>int é"]
    );
    // A field list in the body of a directive is no child of the content, so the domain leaves it as text.
    assert_eq!(roles(SPHINX, &[".. note::", "", "   :rtype: int é"]), ["M", "", "P>int é"]);
}

#[test]
fn a_tab_counts_as_eight_columns() {
    // `prepare_docstring` in `sphinx/util/docstrings.py` expands the tabs to 8 columns before it reads the margin.
    assert_eq!(
        roles(SPHINX, &["Intro é.", "", "\t:param a: foo é.", "        :param b: bar é."]),
        ["P", "", "P>foo é.", "P>bar é."]
    );
}

#[test]
fn option_lists_line_blocks_and_tables_follow_docutils() {
    // `Body.option_marker` reads the option group as markup and its description as text, and `-x` without a description
    // is text.
    assert_eq!(
        roles(SPHINX, &["-a, --all  option é.", "--long=ARG  second é.", "-x", "", "Text é."]),
        ["P>option é.", "P>second é.", "P", "", "P"]
    );
    // `Body.line_block` reads the text after the bar as text, and a bar alone is an empty line.
    assert_eq!(
        roles(SPHINX, &["| line é.", "| second é.", "|   indented é", "|", "Text é."]),
        ["P>line é.", "P>second é.", "P>indented é", "M", "P"]
    );
    // `Body.grid_table_top` reads the rows of a table as one block of markup, because a row of Tersely cannot hold the
    // range of a cell.
    assert_eq!(
        roles(SPHINX, &["+-----+-----+", "| a é | b é |", "+-----+-----+", "", "Text é."]),
        ["M", "M", "M", "", "P"]
    );
    // `Body.simple_table_top` reads a simple table up to its bottom border as markup.
    assert_eq!(
        roles(SPHINX, &["=====  =====", "A é    B é", "=====  =====", "a      b", "=====  =====", "", "Text é."]),
        ["M", "M", "M", "M", "M", "", "P"]
    );
}

#[test]
fn a_literal_block_follows_the_paragraph_that_ends_with_two_colons() {
    // `Text.literal_block` reads the indented block after `::` as code.
    assert_eq!(roles(SPHINX, &["Run it::", "", "    code()", "", "Done é."]), ["P", "", "C", "", "P"]);
    // `Body.paragraph` removes ` ::` with the space before it, and the block is code in the same way.
    assert_eq!(roles(SPHINX, &["Run é ::", "", "    code()", "", "Done é."]), ["P", "", "C", "", "P"]);
    // A paragraph that is `::` alone is no text, and the indented block after it is code.
    assert_eq!(roles(SPHINX, &["Run é.", "", "::", "", "    code()"]), ["P", "", "M", "", "C"]);
    // `Text.quoted_literal_block` reads lines that start with the same punctuation as code.
    assert_eq!(
        roles(SPHINX, &["Quoted é::", "", "> quoted é", "> more é", "", "After é."]),
        ["P", "", "C", "C", "", "P"]
    );
    // `Body.paragraph` ignores `::` after an odd number of backslashes, so no literal block follows and the indented
    // text is a quote.
    assert_eq!(roles(SPHINX, &["Escaped é\\::", "", "    quoted é"]), ["P", "", "P"]);
}

#[test]
fn a_doctest_starts_a_block_and_needs_a_space_after_the_prompt() {
    // `Body.patterns['doctest']` is `>>>( +|$)`, and `Body.doctest` reads the lines to the blank line as code.
    assert_eq!(
        roles(SPHINX, &[">>> f()", "1", "", "Text é.", ">>> mid é", ">>>nospace é"]),
        ["C", "C", "", "P", "P", "P"]
    );
}

#[test]
fn titles_and_transitions_follow_docutils() {
    // `Text.underline` accepts an underline as long as the title, and a text line with `---` below is text.
    // `Line.blank` needs 4 characters for a transition.
    assert_eq!(
        roles(SPHINX, &["Aé", "--", "", "xyz é", "---", "", "---", "", "----"]),
        ["H", "M", "", "P", "P", "", "P", "", "M"]
    );
    // A bullet comes before the title rule in `Body.initial_transitions`, so its line is a list item.
    assert_eq!(roles(SPHINX, &["- Item é", "------", "", "Next é."]), ["P", "M", "", "P"]);
    // `Text.underline` makes an error of a title where `match_titles` is false, as in a directive body, and the lines
    // are no text.
    assert_eq!(
        roles(SPHINX, &[".. note::", "", "   Title é", "   -----", "", "   Body é."]),
        ["M", "", "M", "M", "", "P"]
    );
    // `Line.text` reads an overlined title, and an underline that differs from the overline is an error.
    assert_eq!(
        roles(SPHINX, &["=====", "Title é", "=====", "", "=====", "Bad é", "-----", "", "Next é."]),
        ["M", "H", "M", "", "M", "M", "M", "", "P"]
    );
}

#[test]
fn explicit_markup_follows_docutils() {
    // `Body.footnote` and `Body.citation` read the text after the label, a label alone gives its body as text, and `[a
    // b]` is a comment.
    assert_eq!(
        roles(SPHINX, &[".. [1] note é.", ".. [#]", "   body é.", ".. [a b] label é", ".. [cit] citation é."]),
        ["P>note é.", "M", "P", "M", "P>citation é."]
    );
    // `Body.hyperlink_target` ends at the blank line, and a target without its colon is a comment that takes the
    // indented lines.
    assert_eq!(
        roles(SPHINX, &[".. _target: http://x.org", "", "   quoted é.", "", ".. _bad é", "", "   in comment é."]),
        ["M", "", "P", "", "M", "", "M"]
    );
    // `Body.substitution_def` reads the text of `replace` as text and other directives as markup.
    assert_eq!(
        roles(SPHINX, &[".. |sub| replace:: replaced é", ".. |img| image:: a.png", "", "Text é."]),
        ["P>replaced é", "M", "", "P"]
    );
    // `Body.comment` reads the block as markup, and `..` before a blank line is an empty comment.
    assert_eq!(
        roles(SPHINX, &["..", "   hidden é", "", ".. comment é", "   more é", "", "..", "", "   quoted é"]),
        ["M", "M", "", "M", "M", "", "M", "", "P"]
    );
    // `Body.anonymous` reads `__ url` as markup.
    assert_eq!(roles(SPHINX, &["__ http://x.org", "Text é."]), ["M", "P"]);
}

#[test]
fn a_directive_is_read_by_the_signature_of_its_class() {
    // `rubric`, `admonition` and `centered` take a text as their argument, and `VersionChange` in
    // `sphinx/domains/changeset.py` takes text after the version, also for the aliases.
    assert_eq!(
        roles(
            SPHINX,
            &[
                ".. rubric:: Title é",
                "",
                ".. admonition:: Title é",
                "",
                "   body é.",
                "",
                ".. versionremoved:: 2.0 text é.",
                ".. version-added:: 1.0 text é.",
                ".. versionadded:: 1.0",
                "",
                ".. centered:: Centered é"
            ]
        ),
        ["H", "", "P>Title é", "", "P", "", "P>text é.", "P>text é.", "M", "", "P>Centered é"]
    );
    // `Body.parse_directive_block` takes the rows up to the blank row as the argument.
    assert_eq!(roles(SPHINX, &[".. py:function:: foo(a,", "      b é)", "", "   Body é."]), ["M", "M", "", "P"]);
    // The options are markup, and the content of `code-block` is code.
    assert_eq!(
        roles(SPHINX, &[".. code-block:: python", "   :linenos:", "", "   x = 1", "", "After é."]),
        ["M", "M", "", "C", "", "P"]
    );
    // The content of `toctree` is a list of documents, not text.
    assert_eq!(
        roles(SPHINX, &[".. toctree::", "   :maxdepth: 1", "", "   intro", "   usage"]),
        ["M", "M", "", "M", "M"]
    );
    // A directive that calls `assert_has_content` makes an error when it has no content.
    assert_eq!(roles(SPHINX, &[".. note::", "", "Next é."]), ["M", "", "P"]);
    // `parse_extension_options` makes an error of an option that the directive does not know.
    assert_eq!(roles(SPHINX, &[".. note:: text é", "   :bogus: x", "", "Next é."]), ["M", "M", "", "P"]);
}

#[test]
fn lists_definitions_and_quotes_follow_docutils() {
    // `Text.indent` reads a term and its indented definition, and Tersely reads the term as markup.
    assert_eq!(roles(SPHINX, &["Term é", "    Definition é.", "", "Next é."]), ["M", "P", "", "P"]);
    // `Body.bullet` and `Body.enumerator` read the items, and the marker stays in the row for the rules of lists.
    assert_eq!(
        roles(SPHINX, &["- item é.", "  continued é.", "", "1. one é.", "2. two é.", "", "(a) alpha é."]),
        ["P", "P", "", "P", "P", "", "P"]
    );
    // `Body.split_attribution` reads `-- Author` after a quote as its attribution.
    assert_eq!(
        roles(SPHINX, &["Intro é.", "", "    Quote é.", "", "    -- Author é"]),
        ["P", "", "P", "", "P>Author é"]
    );
    // `Body.field` reads the body of a field with an empty first line from the next row.
    assert_eq!(roles(SPHINX, &[":returns:", "    The value é.", "", "Next é."]), ["M", "P", "", "P"]);
}

#[test]
fn napoleon_reads_the_sections_of_the_google_style() {
    // `GoogleDocstring._is_section_header` does not strip the line, so an indented `Returns:` is no header.
    assert_eq!(roles(GOOGLE, &["Summary é.", "", "Text é.", "    Returns:", "        x é."]), ["P", "", "M", "M", "P"]);
    // `_consume_field` takes the text after the first colon as the description, and `_format_docutils_params` makes a
    // field list of it.
    assert_eq!(
        roles(
            GOOGLE,
            &[
                "Summary é.",
                "",
                "Args:",
                "    x (int): The x é.",
                "        More é.",
                "",
                "        Second é.",
                "    *args: Rest é.",
                "    y:",
                "        Body é.",
                "",
                "Returns:",
                "    int: The result é.",
                "",
                "Raises:",
                "    ValueError: Bad é."
            ]
        ),
        [
            "P",
            "",
            "M",
            "P>The x é.",
            "P",
            "",
            "P",
            "P>Rest é.",
            "M",
            "P",
            "",
            "M",
            "P>The result é.",
            "",
            "M",
            "P>Bad é."
        ]
    );
    // `_parse_generic_section` and `_format_admonition` keep the lines of a section as text, and a doctest in them is
    // code.
    assert_eq!(
        roles(
            GOOGLE,
            &[
                "Summary é.",
                "",
                "Example:",
                "    >>> f()",
                "    1",
                "",
                "    Prose é.",
                "",
                "Note:",
                "    Careful é.",
                "    More é.",
                "",
                "See Also:",
                "    foo: bar é.",
                "",
                "Unknown:",
                "    text é."
            ]
        ),
        ["P", "", "H", "C", "C", "", "P", "", "M", "P", "P", "", "M", "P", "", "M", "P"]
    );
    // `_parse_attributes_section` and `_parse_methods_section` make a directive of each entry.
    assert_eq!(
        roles(
            GOOGLE,
            &["Summary é.", "", "Attributes:", "    x (int): The x é.", "", "Methods:", "    run(): Runs é."]
        ),
        ["P", "", "M", "P>The x é.", "", "M", "P>Runs é."]
    );
    // Napoleon leaves a field list of docutils as it is, so the style does not decide its roles.
    assert_eq!(roles(GOOGLE, &["Summary é.", "", ":param x: The x é.", ":rtype: int"]), ["P", "", "P>The x é.", "M"]);
}

#[test]
fn napoleon_reads_the_sections_of_the_numpy_style() {
    // `NumpyDocstring._is_section_break` ends a section at two blank rows.
    assert_eq!(
        roles(NUMPY, &["Summary é.", "", "Returns", "-------", "int", "    desc é.", "", "", "Paragraph é."]),
        ["P", "", "M", "M", "M", "P", "", "", "P"]
    );
    // `NumpyDocstring._consume_field` takes the line of a parameter as its name and type, and
    // `_parse_numpydoc_see_also_section` takes the text after the colon.
    assert_eq!(
        roles(
            NUMPY,
            &[
                "Summary é.",
                "",
                "Parameters",
                "----------",
                "x : int",
                "    The x é.",
                "y, z : float, optional",
                "    More é.",
                "",
                "    Second é.",
                "",
                "Returns",
                "-------",
                "int",
                "    The result é.",
                "",
                "See Also",
                "--------",
                "func : Described é.",
                "other, third",
                "",
                "Examples",
                "--------",
                ">>> f()",
                "1",
                "",
                "Done é."
            ]
        ),
        [
            "P",
            "",
            "M",
            "M",
            "M",
            "P",
            "M",
            "P",
            "",
            "P",
            "",
            "M",
            "M",
            "M",
            "P",
            "",
            "M",
            "M",
            "P>Described é.",
            "M",
            "",
            "H",
            "M",
            "C",
            "C",
            "",
            "P"
        ]
    );
    // `NumpyDocstring._is_section_header` does not strip the line, so an indented header is no header.
    assert_eq!(
        roles(NUMPY, &["Summary é.", "", "Text é.", "    Returns", "    -------", "    x é."]),
        ["P", "", "M", "M", "M", "P"]
    );
    // `NumpyDocstring._directive_sections` reads `.. index::` as a directive, not as a section.
    assert_eq!(roles(NUMPY, &["Summary é.", "", ".. index:: foo", "", "Text é."]), ["P", "", "M", "", "P"]);
}

/// Returns the lines that napoleon builds from `rows`, in the style of `numpy` or in the Google style.
fn napoleon_lines(rows: &[&str], numpy: bool) -> Vec<String> {
    let lines = rows.iter().enumerate().map(|(index, row)| Line::source(index, row)).collect();
    napoleon::convert(lines, numpy).into_iter().map(|line| line.text).collect()
}

#[test]
fn the_google_conversion_gives_the_lines_that_napoleon_gives() {
    // These lines come from `GoogleDocstring(...).lines()` in `sphinx/ext/napoleon/docstring.py` of Sphinx 9.2.0.
    // The `Raises` entry is one element of napoleon, so its second line keeps the indent that napoleon gives it.
    let rows = [
        "Summary é.",
        "",
        "Args:",
        "    x (int): The x.",
        "        More.",
        "    *args: Rest.",
        "    y:",
        "        Body.",
        "",
        "Returns:",
        "    int: The result.",
        "",
        "Raises:",
        "    ValueError: Bad.",
        "        Really bad.",
        "",
        "Attributes:",
        "    a (str): A.",
    ];
    let expected = [
        "Summary é.",
        "",
        ":param x: The x.",
        "          More.",
        ":type x: int",
        ":param \\*args: Rest.",
        ":param y: Body.",
        "",
        ":returns: The result.",
        ":rtype: int",
        "",
        ":raises ValueError: Bad.",
        "    Really bad.",
        "",
        ".. attribute:: a",
        "",
        "   ",
        "   ",
        "   A.",
        "",
        "   :type: str",
        "",
    ];
    assert_eq!(napoleon_lines(&rows, false), expected);
}

#[test]
fn the_numpy_conversion_gives_the_lines_that_napoleon_gives() {
    // These lines come from `NumpyDocstring(...).lines()` in `sphinx/ext/napoleon/docstring.py` of Sphinx 9.2.0.
    let rows = [
        "Summary.",
        "",
        "Parameters",
        "----------",
        "x : int",
        "    The x.",
        "y, z : float, optional",
        "    More.",
        "",
        "Returns",
        "-------",
        "int",
        "    The result.",
        "",
        "See Also",
        "--------",
        "func : Described.",
        "other, third",
    ];
    let expected = [
        "Summary.",
        "",
        ":param x: The x.",
        ":type x: int",
        ":param y: More.",
        ":type y: float, optional",
        ":param z: More.",
        ":type z: float, optional",
        "",
        ":returns: The result.",
        ":rtype: int",
        "",
        ".. seealso::",
        "",
        "   :py:obj:`func`",
        "       Described.",
        "   ",
        "   :py:obj:`other`, :py:obj:`third`",
        "",
    ];
    assert_eq!(napoleon_lines(&rows, true), expected);
}

#[test]
fn the_text_after_a_name_keeps_its_place_in_the_row() {
    // The line `:param x: The x.` of napoleon has its text from the row after the colon, so the prose starts there.
    let mut rows = rows_from(&["Summary.", "", "Args:", "    x (int): The x."]);
    read_docstring(&mut rows, DocstringStyle::Google, |_| false);
    assert_eq!(&rows[3].text[rows[3].start..], "The x.");
    assert!(rows[3].begin && rows[3].tagged);
}

#[test]
fn a_paragraph_loses_its_two_colons_as_docutils_reads_it() {
    // `Body.paragraph` in `states.py` turns `Run it::` into `Run it:`, and `Run it ::` into `Run it`.
    let mut rows = rows_from(&["Summary.", "", "Run it::", "", "    a()", "", "Run it ::", "", "    b()"]);
    read_docstring(&mut rows, DocstringStyle::Sphinx, |_| false);
    assert_eq!((rows[2].text.as_str(), rows[6].text.as_str()), ("Run it:", "Run it"));
}

#[test]
fn a_term_that_holds_a_tag_of_the_project_stays_prose() {
    let mut rows = rows_from(&["Summary.", "", "Returns:", "    Text é."]);
    read_docstring(&mut rows, DocstringStyle::Sphinx, |text| text == "Returns:");
    assert_eq!((rows[2].role, rows[3].role), (Some(Role::Prose), Some(Role::Prose)));
}

#[test]
fn a_role_before_or_after_a_span_in_backquotes_is_removed_where_docutils_reads_it() {
    // `Inliner.patterns.initial` needs the role at the start of the text or after a space or an opener.
    // `interpreted_or_phrase_ref` reads a role after the closing backquote too, and the name is a `simplename`.
    let clean = |text: &str| applied(drop_roles, text, &places_of(text, 0)).0;
    assert_eq!(clean("See :py:class:`Foo` and (:class:`Bar`)."), "See `Foo` and (`Bar`).");
    assert_eq!(clean("See `Foo`:class: here."), "See `Foo` here.");
    assert_eq!(clean("See :\u{e9}:`Foo` here."), "See `Foo` here.");
    assert_eq!(clean("No x:class:`Foo` role."), "No x:class:`Foo` role.");
}

#[test]
fn a_docstring_that_nests_its_blocks_very_deep_is_read_to_its_end() {
    // Each row has one more space than the row above, so docutils reads a quote in a quote in a quote.
    // Each field of the Google style has one more space too, and napoleon reads its description as a docstring.
    let quotes: Vec<String> = (0..300).map(|depth| format!("{}text", " ".repeat(depth))).collect();
    let fields: Vec<String> = (0..300).map(|depth| format!("{}x: text", " ".repeat(depth + 4))).collect();
    for style in STYLE_NAMES {
        let mut rows = rows_from(&quotes.iter().map(String::as_str).collect::<Vec<_>>());
        read_docstring(&mut rows, style, |_| false);
        assert!(rows.iter().all(|row| row.role.is_some()), "{style:?}");
        let mut all = vec!["Summary.".to_string(), String::new(), "Args:".to_string()];
        all.extend(fields.iter().cloned());
        let mut rows = rows_from(&all.iter().map(String::as_str).collect::<Vec<_>>());
        read_docstring(&mut rows, style, |_| false);
        assert!(rows.iter().all(|row| row.blank() || row.role.is_some()), "{style:?}");
    }
}

/// Returns the text of each row of `rows` from the place where its prose starts, in a docstring with a summary row.
fn heading_texts(style: DocstringStyle, rows: &[&str]) -> Vec<String> {
    let mut all = vec!["Summary.", ""];
    all.extend_from_slice(rows);
    let mut docstring = rows_from(&all);
    read_docstring(&mut docstring, style, |_| false);
    docstring.iter().skip(2).map(|row| row.text[row.start..].to_string()).collect()
}

#[test]
fn a_title_that_the_tool_renders_is_a_heading_that_keeps_its_columns() {
    // `Text.underline` and `Line.text` in `states.py` make a section title, which docutils renders as text.
    // `Rubric.run` in `directives/body.py` renders its argument as a title.
    // The row becomes `# Title`, and the bytes of the title keep their places in the source.
    let rows = ["Title é", "-------", "", "=====", "  Over é", "=====", "", ".. rubric:: Rub é"];
    assert_eq!(heading_texts(SPHINX, &rows), ["# Title é", "-------", "", "=====", "# Over é", "=====", "", "# Rub é"]);
    let mut docstring = rows_from(&["Summary.", "", "Title é", "-------"]);
    read_docstring(&mut docstring, SPHINX, |_| false);
    let (text, columns) = docstring[2].apply_start();
    assert_eq!(text, "# Title é");
    assert_eq!(columns[2], places_of("Title é", 0)[0]);
    assert_eq!(columns[0], None);
}

#[test]
fn a_rubric_that_napoleon_makes_of_a_section_header_is_a_heading() {
    // `_parse_generic_section` in `sphinx/ext/napoleon/docstring.py` makes `.. rubric:: Example` of the header.
    // A header that napoleon turns into fields, such as `Args:`, is no title, so it stays markup.
    let rows = ["Example:", "    >>> f()", "", "Args:", "    x: The x é."];
    assert_eq!(heading_texts(GOOGLE, &rows), ["# Example", "    >>> f()", "", "Args:", "The x é."]);
    assert_eq!(roles(GOOGLE, &rows), ["H", "C", "", "M", "P>The x é."]);
    let rows = ["Notes", "-----", "Careful é.", "", "Returns", "-------", "int", "    The result."];
    assert_eq!(roles(NUMPY, &rows), ["H", "M", "P", "", "M", "M", "M", "P"]);
}
