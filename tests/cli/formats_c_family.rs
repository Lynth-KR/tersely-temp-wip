// SPDX-License-Identifier: MIT
//! Tests that doc comments of the C family of formats give the findings of their prose and none for their markup.

use crate::common::{TestResult, git_init, parse_findings, run_check, write_file};

/// The rules of the structural checks, which run without the prose rules of Vale.
const STRUCTURAL_RULES: &[&str] = &[
    "Aligned",
    "Ascii",
    "Banner",
    "British",
    "CommentedOutCode",
    "CppLineComment",
    "ExceptionReason",
    "Fragment",
    "LineBreak",
    "LineLength",
    "Modals",
    "OneSentencePerLine",
    "Semicolon",
    "Sentence",
    "SentenceLength",
    "Suppression",
    "Terms",
    "UnusedSuppression",
];

/// Runs `check` on one file and returns the line and rule of each structural finding, with suggestions.
fn rules_of(name: &str, text: &str) -> TestResult<Vec<(usize, String)>> {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_file(tmp.path(), name, text)?;
    let run = run_check(tmp.path(), &["--min-severity", "suggestion", name])?;
    assert!(run.code == 0 || run.code == 1, "{}", run.stderr);
    Ok(parse_findings(&run.stdout)?
        .into_iter()
        .map(|found| (found.line, found.rule))
        .filter(|(_, rule)| STRUCTURAL_RULES.contains(&rule.as_str()))
        .collect())
}

fn fragments(name: &str, text: &str) -> TestResult<Vec<usize>> {
    Ok(rules_of(name, text)?.into_iter().filter(|(_, rule)| rule == "Fragment").map(|(line, _)| line).collect())
}

#[test]
fn links_and_code_follow_commonmark() -> TestResult {
    let text = concat!(
        "/// Returns the [`Name`] of the [Client], see [text](crate::Other).\n///\n/// # Examples\n///\n",
        "/// ```\n/// let x = f(1);\n/// ```\n///\n///     let y = 2;\n///\n",
        "/// [Client]: crate::Client\nfn f() {}\n"
    );
    assert_eq!(rules_of("a.rs", text)?, []);
    Ok(())
}

#[test]
fn directives_are_markup_and_code_is_code() -> TestResult {
    let text = concat!(
        "/// Fetches a page by [url].\n///\n/// {@template fetch}\n/// The page is cached.\n",
        "/// {@endtemplate}\n///\n/// ```dart\n/// var x = 1;\n/// ```\n///\n/// {@macro fetch}\nvoid fetch() {}\n"
    );
    assert_eq!(rules_of("a.dart", text)?, []);
    Ok(())
}

#[test]
fn code_and_a_block_comment() -> TestResult {
    let text = "/**\n Does a thing.\n\n - Parameter x: The value.\n\n ```swift\n f(1)\n ```\n*/\nfunc f(x: Int) {}\n";
    assert_eq!(rules_of("a.swift", text)?, []);
    Ok(())
}

#[test]
fn tags_are_markup_descriptions_are_prose_and_code_is_code() -> TestResult {
    let text = concat!(
        "/// <summary>\n/// Fetches a page, see <see cref=\"Page\"/> and <c>Get()</c>.\n/// </summary>\n",
        "/// <param name=\"url\">The URL of the page.</param>\n/// <returns>The page body.</returns>\n",
        "/// <exception cref=\"IOException\">Thrown if <paramref name=\"url\"/> fails.</exception>\n",
        "/// <remarks>\n/// <para>The first paragraph.</para>\n/// <para>\n/// The second paragraph.\n/// </para>\n",
        "/// </remarks>\n/// <example>\n/// Use it like this:\n/// <code>\n/// var page = Fetch(url);\n",
        "/// Console.WriteLine(page);\n",
        "/// </code>\n/// </example>\n/// <seealso cref=\"Other\"/>\nvoid Fetch(string url) {}\n"
    );
    assert_eq!(rules_of("a.cs", text)?, []);
    Ok(())
}

#[test]
fn block_tags_are_markup_descriptions_are_prose_and_code_is_code() -> TestResult {
    let text = concat!(
        "/**\n * <summary>\n * Fetches a page, see <see cref=\"Page\"/> and <c>Get()</c>.\n * </summary>\n",
        " * <param name=\"url\">The URL of the page.</param>\n * <returns>The page body.</returns>\n",
        " * <exception cref=\"IOException\">Thrown if <paramref name=\"url\"/> fails.</exception>\n",
        " * <remarks>\n * <para>The first paragraph.</para>\n * </remarks>\n * <example>\n",
        " * Use it like this:\n * <code>\n * var page = Fetch(url);\n * </code>\n * </example>\n",
        " * <seealso cref=\"Other\"/>\n */\nvoid Fetch(string url) {}\n"
    );
    assert_eq!(rules_of("a.cs", text)?, []);
    Ok(())
}

#[test]
fn a_head_with_no_description_is_no_code() -> TestResult {
    let text = concat!(
        "/**\n * Does a thing.\n * @returns {Object<string, any>}\n",
        " * @type {Map<string, {a: number}>}\n */\nlet f;\n"
    );
    assert_eq!(rules_of("a.js", text)?, []);
    Ok(())
}

#[test]
fn the_four_forms_give_no_finding() -> TestResult {
    let text = concat!(
        "/**\n * Sends a request.\n *\n * @param url - The URL of the new request.\n",
        " * @param {string} [mode=\"fast\"] - The mode of the request.\n",
        " * @param {{id: number, name: string}} user - The user of the request.\n",
        " * @returns {Promise<Response>} The response of the server.\n */\nfunction send() {}\n"
    );
    assert_eq!(rules_of("a.ts", text)?, []);
    Ok(())
}

#[test]
fn a_code_line_and_a_banner_in_an_example_are_not_reported() -> TestResult {
    let text = concat!(
        "/**\n * Does a thing.\n * @example\n * foo(a);\n * ==========\n * if (x) {\n",
        " * @returns The thing.\n */\n"
    );
    let found = rules_of("a.js", text)?;
    let reported: Vec<_> = found.iter().filter(|(_, rule)| rule == "CommentedOutCode" || rule == "Banner").collect();
    assert!(reported.is_empty(), "{found:?}");
    Ok(())
}

#[test]
fn a_fragment_after_markup_is_found_on_its_line() -> TestResult {
    let summary = concat!(
        "/// <summary>\n/// Gets a page: the body.\n/// </summary>\n",
        "/// <returns>Gets: the body.</returns>\nvoid F() {}\n"
    );
    assert_eq!(fragments("a.cs", summary)?, [2, 4]);
    let dart = "/// {@macro cached}\n/// Gets a page: the body.\n///\n/// Gets a page: the body.\nvoid f() {}\n";
    assert_eq!(fragments("a.dart", dart)?, [2, 4]);
    let param = "/// <param name=\"x\">\n/// Gets: the body.\n/// </param>\nvoid F() {}\n";
    assert_eq!(fragments("a.cs", param)?, [2]);
    Ok(())
}

#[test]
fn the_js_doc_style_takes_two_values_and_the_default_is_jsdoc() -> TestResult {
    let text = "/**\n * Does a thing.\n *\n * <pre>\n * foo(1)\n * </pre>\n */\nfunction f() {}\n";
    let codes = |config: Option<&str>| -> TestResult<Vec<i32>> {
        let tmp = tempfile::tempdir()?;
        git_init(tmp.path())?;
        write_file(tmp.path(), "a.js", text)?;
        if let Some(toml) = config {
            write_file(tmp.path(), ".tersely.toml", toml)?;
        }
        Ok(vec![run_check(tmp.path(), &["a.js"])?.code])
    };
    assert_eq!(codes(None)?, [0]);
    assert_eq!(codes(Some("js-doc-style = \"jsdoc\"\n"))?, [0]);
    assert_eq!(codes(Some("js-doc-style = \"jsdoc-markdown\"\n"))?, [0]);

    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_file(tmp.path(), "a.js", text)?;
    write_file(tmp.path(), ".tersely.toml", "js-doc-style = \"typedoc\"\n")?;
    let run = run_check(tmp.path(), &["a.js"])?;
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert!(
        run.stderr.contains("js-doc-style = \"typedoc\"")
            && run.stderr.contains("expected `jsdoc` or `jsdoc-markdown`"),
        "{}",
        run.stderr
    );
    Ok(())
}
