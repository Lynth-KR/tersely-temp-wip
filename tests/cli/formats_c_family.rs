// SPDX-License-Identifier: MIT
//! This file tests that doc comments of the C family of formats produce findings for their prose and none for markup.

use crate::harness::{DOC_FORMATS, TestResult, git_init, parse_findings, run_check, run_cli, write_file};

/// The tests of this file compare the findings of these structural rules and of `terms`.
const STRUCTURAL_RULES: &[&str] = &[
    "aligned",
    "ambiguous-sentence-boundary",
    "ascii",
    "banner",
    "british",
    "code-like-comment",
    "cpp-line-comment",
    "exception-reason",
    "fragment",
    "line-length",
    "modals",
    "one-sentence-per-line",
    "semicolon",
    "sentence",
    "sentence-length",
    "suppression",
    "terms",
    "unused-suppression",
];

/// Runs `check` with `--min-severity suggestion` on one file.
/// It returns `(line_number, rule)` for each structural finding.
fn check_line_numbers_and_rules(name: &str, text: &str) -> TestResult<Vec<(usize, String)>> {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_file(temp_dir.path(), name, text)?;
    write_file(temp_dir.path(), ".tersely.toml", &DOC_FORMATS)?;
    let run = run_check(temp_dir.path(), &["--min-severity", "suggestion", name])?;
    assert!(run.code == 0 || run.code == 1, "{}", run.stderr);
    Ok(parse_findings(&run.stdout)?
        .into_iter()
        .map(|finding| (finding.line_number, finding.rule))
        .filter(|(_, rule)| STRUCTURAL_RULES.contains(&rule.as_str()))
        .collect())
}

fn fragment_line_numbers(name: &str, text: &str) -> TestResult<Vec<usize>> {
    Ok(check_line_numbers_and_rules(name, text)?
        .into_iter()
        .filter(|(_, rule)| rule == "fragment")
        .map(|(line_number, _)| line_number)
        .collect())
}

#[test]
fn links_and_code_follow_commonmark() -> TestResult {
    let text = concat!(
        "/// Returns the [`Name`] of the [Client], see [text](crate::Other).\n///\n/// # Examples\n///\n",
        "/// ```\n/// let x = f(1);\n/// ```\n///\n///     let y = 2;\n///\n",
        "/// [Client]: crate::Client\nfn f() {}\n"
    );
    assert_eq!(check_line_numbers_and_rules("a.rs", text)?, []);
    Ok(())
}

#[test]
fn directives_are_markup_and_code_is_code() -> TestResult {
    let text = concat!(
        "/// Fetches a page by [url].\n///\n/// {@template fetch}\n/// The page is cached.\n",
        "/// {@endtemplate}\n///\n/// ```dart\n/// var x = 1;\n/// ```\n///\n/// {@macro fetch}\nvoid fetch() {}\n"
    );
    assert_eq!(check_line_numbers_and_rules("a.dart", text)?, []);
    Ok(())
}

#[test]
fn code_and_a_block_comment() -> TestResult {
    let text = "/**\n Does a thing.\n\n - Parameter x: The value.\n\n ```swift\n f(1)\n ```\n*/\nfunc f(x: Int) {}\n";
    assert_eq!(check_line_numbers_and_rules("a.swift", text)?, []);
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
    assert_eq!(check_line_numbers_and_rules("a.cs", text)?, []);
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
    assert_eq!(check_line_numbers_and_rules("a.cs", text)?, []);
    Ok(())
}

#[test]
fn a_head_with_no_description_is_no_code() -> TestResult {
    let text = concat!(
        "/**\n * Does a thing.\n * @returns {Object<string, any>}\n",
        " * @type {Map<string, {a: number}>}\n */\nlet f;\n"
    );
    assert_eq!(check_line_numbers_and_rules("a.js", text)?, []);
    Ok(())
}

#[test]
fn the_four_forms_produce_no_finding() -> TestResult {
    let text = concat!(
        "/**\n * Sends a request.\n *\n * @param url - The URL of the new request.\n",
        " * @param {string} [mode=\"fast\"] - The mode of the request.\n",
        " * @param {{id: number, name: string}} user - The user of the request.\n",
        " * @returns {Promise<Response>} The response of the server.\n */\nfunction send() {}\n"
    );
    assert_eq!(check_line_numbers_and_rules("a.ts", text)?, []);
    Ok(())
}

#[test]
fn a_doc_comment_of_a_svelte_script_follows_its_format_and_the_markup_contains_no_comment() -> TestResult {
    let text = concat!(
        "<script lang=\"ts\">\n  /**\n   * Sends a request.\n   *\n   * @param url - The URL of the new request.\n",
        "   * @returns {Promise<Response>} The response of the server.\n   */\n  function send(url: string) {}\n",
        "</script>\n<p>See https://example.com // a note without a stop</p>\n"
    );
    assert_eq!(check_line_numbers_and_rules("App.svelte", text)?, []);
    // TypeDoc reads the comment, so the blocks contain the descriptions without their tags.
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_file(temp_dir.path(), "App.svelte", text)?;
    write_file(temp_dir.path(), ".tersely.toml", &DOC_FORMATS)?;
    let run = run_cli(temp_dir.path(), &["debug", "blocks", "App.svelte"])?;
    let expected = concat!(
        "App.svelte:3: Paragraph: Sends a request.\n",
        "App.svelte:5: Paragraph: The URL of the new request.\n",
        "App.svelte:6: Paragraph: The response of the server.\n"
    );
    assert_eq!(run.stdout, expected, "{}", run.stderr);
    Ok(())
}

#[test]
fn a_code_line_and_a_banner_in_an_example_are_not_reported() -> TestResult {
    let text = concat!(
        "/**\n * Does a thing.\n * @example\n * foo(a);\n * ==========\n * if (x) {\n",
        " * @returns The thing.\n */\n"
    );
    let findings = check_line_numbers_and_rules("a.js", text)?;
    let code_or_banner_findings: Vec<_> =
        findings.iter().filter(|(_, rule)| rule == "code-like-comment" || rule == "banner").collect();
    assert!(code_or_banner_findings.is_empty(), "{findings:?}");
    Ok(())
}

#[test]
fn a_fragment_after_markup_is_reported_on_its_line() -> TestResult {
    let summary = concat!(
        "/// <summary>\n/// Gets a page: the body.\n/// </summary>\n",
        "/// <returns>Gets: the body.</returns>\nvoid F() {}\n"
    );
    assert_eq!(fragment_line_numbers("a.cs", summary)?, [2, 4]);
    // The macro of dartdoc is not prose.
    // The `fragment` rule reports each fragment below the macro on the line of that fragment.
    let dart = "/// {@macro cached}\n///\n/// Gets a page: the body.\n///\n/// Gets a page: the body.\nvoid f() {}\n";
    assert_eq!(fragment_line_numbers("a.dart", dart)?, [3, 5]);
    let param = "/// <param name=\"x\">\n/// Gets: the body.\n/// </param>\nvoid F() {}\n";
    assert_eq!(fragment_line_numbers("a.cs", param)?, [2]);
    Ok(())
}

#[test]
fn the_format_of_javascript_accepts_one_value() -> TestResult {
    let text = "/**\n * Does a thing.\n *\n * ```\n * foo(1)\n * ```\n */\nfunction f() {}\n";
    let exit_codes_for = |config: &str| -> TestResult<Vec<i32>> {
        let temp_dir = tempfile::tempdir()?;
        git_init(temp_dir.path())?;
        write_file(temp_dir.path(), "a.js", text)?;
        write_file(temp_dir.path(), ".tersely.toml", config)?;
        Ok(vec![run_check(temp_dir.path(), &["a.js"])?.code])
    };
    assert_eq!(exit_codes_for("[doc-formats]\njavascript = \"jsdoc\"\n")?, [0]);

    for invalid_format in ["typedoc", "jsdoc-markdown"] {
        let temp_dir = tempfile::tempdir()?;
        git_init(temp_dir.path())?;
        write_file(temp_dir.path(), "a.js", text)?;
        write_file(temp_dir.path(), ".tersely.toml", &format!("[doc-formats]\njavascript = \"{invalid_format}\"\n"))?;
        let run = run_check(temp_dir.path(), &["a.js"])?;
        assert_eq!(run.code, 2, "{}", run.stderr);
        assert!(
            run.stderr.contains(&format!("javascript = \"{invalid_format}\""))
                && run.stderr.contains("expected one of `jsdoc`, `none`"),
            "{}",
            run.stderr
        );
    }
    Ok(())
}
