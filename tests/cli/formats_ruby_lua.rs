// SPDX-License-Identifier: MIT
//! Tests that well-formed YARD, LDoc, and LuaCATS comments give no finding.

use crate::common::{PHRASAL, TestResult, git_init, parse_findings, run_check, write_file};

/// Checks `text` as `name` under `config` and expects no finding.
fn assert_no_finding(name: &str, text: &str, config: Option<&str>) -> TestResult {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_file(tmp.path(), name, text)?;
    if let Some(toml) = config {
        write_file(tmp.path(), ".tersely.toml", toml)?;
    }
    let run = run_check(tmp.path(), &[name])?;
    assert_eq!(run.stdout, "", "{name}");
    assert_eq!(run.code, 0, "{}", run.stderr);
    Ok(())
}

fn yard_doc(body: &str) -> String {
    let mut out = String::from("# Does a thing.\n#\n");
    for line in body.split('\n') {
        out.push_str(&format!("# {line}\n").replace("# \n", "#\n"));
    }
    out.push_str("def f; end\n");
    out
}

fn ldoc_doc(body: &str) -> String {
    let mut out = String::from("--- Does a thing.\n--\n");
    for line in body.split('\n') {
        out.push_str(&["-- ", line, "\n"].concat());
    }
    out.push_str("function f() end\n");
    out
}

fn luacats_doc(body: &str) -> String {
    let mut out = String::from("--- Does a thing.\n");
    for line in body.split('\n') {
        out.push_str(&["---", line, "\n"].concat());
    }
    out.push_str("local function f() end\n");
    out
}

const LDOC: Option<&str> = Some("lua-doc-style = \"ldoc\"\n");

#[test]
fn a_tag_without_text_is_no_prose() -> TestResult {
    let text =
        yard_doc("@return [Boolean]\n@raise [ArgumentError]\n@private\n@api private\n@since 1.0\n@author A. Name");
    assert_no_finding("a.rb", &text, None)
}

#[test]
fn the_body_of_an_example_is_code() -> TestResult {
    let text = yard_doc("@example\n  client.get(url)\n@note A note.");
    assert_no_finding("a.rb", &text, None)
}

#[test]
fn a_link_and_code_are_marked_for_markdown() -> TestResult {
    let text = yard_doc("See {Client#get} and {Server the server} or +foo_bar+ or `baz_qux`, 2+3+4.");
    assert_no_finding("a.rb", &text, None)
}

#[test]
fn a_well_formed_doc_comment_gives_no_finding_in_yard() -> TestResult {
    let text = "# Sends a request to the {Server}.\n#\n# @param url [String] The URL of the new request.\n\
                # @param [Integer] timeout The time to wait, in seconds.\n\
                # @option opts [Boolean] :ssl (true) Whether the request uses SSL.\n\
                # @return [Array<String>, nil] The lines of the response.\n\
                # @raise [ArgumentError] If the URL has no host.\n\
                # @example Sending a request\n#   client.send('https://example.com', 5, ssl: false)\n\
                # @see Server#respond The reply of the server.\ndef send(url, timeout, opts = {}); end\n";
    assert_no_finding("a.rb", text, None)
}

#[test]
fn the_text_of_a_tag_that_names_things_is_no_prose() -> TestResult {
    let text =
        ldoc_doc("@see other.thing\n@module pl.thing\n@function fetch\n@local\n@classmod Thing\n@within Reading");
    assert_no_finding("a.lua", &text, LDOC)
}

#[test]
fn the_body_of_usage_is_code() -> TestResult {
    let text = ldoc_doc("@usage copy(list(ls)) is equal to ls\n@usage copy(list {1,2,3}) == List{1,2,3}");
    assert_no_finding("a.lua", &text, LDOC)
}

#[test]
fn a_well_formed_doc_comment_gives_no_finding_in_ldoc() -> TestResult {
    let text = "--- Sends a request to @{Server}.\n--\n-- @tparam string url The URL of the new request.\n\
                -- @param[opt] timeout The time to wait, in seconds.\n\
                -- @treturn {string,...} The lines of the response.\n\
                -- @raise If the URL has no host.\n-- @see Server.respond\n\
                -- @usage\n-- local lines = send('https://example.com', 5)\nfunction send(url, timeout) end\n";
    assert_no_finding("a.lua", text, LDOC)
}

#[test]
fn a_line_of_three_dashes_alone_is_an_empty_line_of_the_doc_comment() -> TestResult {
    let text = "--- Does a thing.\n---\n--- It does more.\n---\n---@param url string The URL.\nfunction f(url) end\n";
    assert_no_finding("a.lua", text, None)
}

#[test]
fn the_values_of_an_alias_are_markup_and_their_comments_are_prose() -> TestResult {
    let text = luacats_doc("@alias Mode\n| 'r' # The reading mode.\n| 'w'\n| 'a' # The appending mode.");
    assert_no_finding("a.lua", &text, None)
}

#[test]
fn a_well_formed_doc_comment_gives_no_finding_in_luacats() -> TestResult {
    let text = "--- Sends a request to the server.\n---\n---@param url string The URL of the new request.\n\
                ---@param timeout? number The time to wait, in seconds.\n\
                ---@param opts { ssl: boolean, retries: integer } The options of the request.\n\
                ---@return string[] # The lines of the response.\n\
                ---@overload fun(url: string): string[]\n---@see vim.net.request\n\
                local function send(url, timeout, opts) end\n";
    assert_no_finding("a.lua", text, None)
}

#[test]
fn the_default_style_is_luacats_and_the_setting_takes_two_values() -> TestResult {
    let text = "--- Does a thing.\n-- @usage Do not leave out a step.\nfunction f() end\n";
    let flagged = |config: Option<&str>| -> TestResult<Vec<(usize, usize, String)>> {
        let tmp = tempfile::tempdir()?;
        git_init(tmp.path())?;
        write_file(tmp.path(), "a.lua", text)?;
        if let Some(toml) = config {
            write_file(tmp.path(), ".tersely.toml", toml)?;
        }
        let run = run_check(tmp.path(), &["a.lua"])?;
        Ok(parse_findings(&run.stdout)?.into_iter().map(|f| (f.line, f.column, f.message)).collect())
    };
    let phrasal = vec![(2, 18, PHRASAL.to_string())];
    assert_eq!(flagged(None)?, phrasal);
    assert_eq!(flagged(Some("lua-doc-style = \"luacats\"\n"))?, phrasal);
    assert_eq!(flagged(LDOC)?, Vec::new());

    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_file(tmp.path(), "a.lua", text)?;
    write_file(tmp.path(), ".tersely.toml", "lua-doc-style = \"emmylua\"\n")?;
    let run = run_check(tmp.path(), &["a.lua"])?;
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert!(
        run.stderr.contains(".tersely.toml")
            && run.stderr.contains("lua-doc-style = \"emmylua\"")
            && run.stderr.contains("expected one of `luacats`, `ldoc`, `ldoc-markdown`"),
        "{}",
        run.stderr
    );
    Ok(())
}
