// SPDX-License-Identifier: MIT
//! This file tests that well-formed YARD and LuaCATS comments produce no finding, and which formats Lua accepts.

use crate::harness::{PHRASAL, TestResult, add_formats, git_init, parse_findings, run_check, write_file};

fn assert_no_finding(name: &str, text: &str, config: Option<&str>) -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_file(temp_dir.path(), name, text)?;
    write_file(temp_dir.path(), ".tersely.toml", &add_formats(config.unwrap_or_default()))?;
    let run = run_check(temp_dir.path(), &[name])?;
    assert_eq!(run.stdout, "", "{name}");
    assert_eq!(run.code, 0, "{}", run.stderr);
    Ok(())
}

fn yard_doc(body: &str) -> String {
    let mut source = String::from("# Does a thing.\n#\n");
    for line in body.split('\n') {
        source.push_str(&format!("# {line}\n").replace("# \n", "#\n"));
    }
    source.push_str("def f; end\n");
    source
}

fn luacats_doc(body: &str) -> String {
    let mut source = String::from("--- Does a thing.\n");
    for line in body.split('\n') {
        source.push_str(&["---", line, "\n"].concat());
    }
    source.push_str("local function f() end\n");
    source
}

const LUACATS: Option<&str> = Some("[doc-formats]\nlua = \"luacats\"\n");

#[test]
fn a_tag_without_text_is_no_prose() -> TestResult {
    let text = yard_doc("@return [Boolean]\n@raise [ArgumentError]\n@private\n@since 1.0\n@author A. Name");
    assert_no_finding("a.rb", &text, None)
}

#[test]
fn the_body_of_an_example_is_code() -> TestResult {
    let text = yard_doc("@example\n  client.get(url)\n@note A note.");
    assert_no_finding("a.rb", &text, None)
}

#[test]
fn a_link_and_code_are_marked_for_markdown() -> TestResult {
    let text = yard_doc("See {Client#get} and {Server the server} or `baz_qux`, 2+3+4.");
    assert_no_finding("a.rb", &text, None)
}

#[test]
fn a_well_formed_doc_comment_produces_no_finding_in_yard() -> TestResult {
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
fn a_line_of_three_dashes_alone_is_an_empty_line_of_the_doc_comment() -> TestResult {
    let text = "--- Does a thing.\n---\n--- It does more.\n---\n---@param url string The URL.\nfunction f(url) end\n";
    assert_no_finding("a.lua", text, LUACATS)
}

#[test]
fn the_values_of_an_alias_are_markup_and_their_comments_are_prose() -> TestResult {
    let text = luacats_doc("@alias Mode\n| 'r' # The reading mode.\n| 'w'\n| 'a' # The appending mode.");
    assert_no_finding("a.lua", &text, LUACATS)
}

#[test]
fn a_well_formed_doc_comment_produces_no_finding_in_luacats() -> TestResult {
    let text = "--- Sends a request to the server.\n---\n---@param url string The URL of the new request.\n\
                ---@param timeout? number The time to wait, in seconds.\n\
                ---@param opts { ssl: boolean, retries: integer } The options of the request.\n\
                ---@return string[] # The lines of the response.\n\
                ---@overload fun(url: string): string[]\n---@see vim.net.request\n\
                local function send(url, timeout, opts) end\n";
    assert_no_finding("a.lua", text, LUACATS)
}

const LUA_PLAIN_COMMENT_AFTER_DOC: &str = "--- Does a thing.\n-- @usage Do not leave out a step.\nfunction f() end\n";

#[test]
fn the_format_luacats_of_lua_reads_the_prose_of_a_plain_comment_after_a_doc_comment() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_file(temp_dir.path(), "a.lua", LUA_PLAIN_COMMENT_AFTER_DOC)?;
    write_file(temp_dir.path(), ".tersely.toml", LUACATS.unwrap_or_default())?;
    let run = run_check(temp_dir.path(), &["a.lua"])?;
    let findings: Vec<_> = parse_findings(&run.stdout)?
        .into_iter()
        .map(|finding| (finding.line_number, finding.column, finding.message))
        .collect();
    assert_eq!(findings, [(2, 18, PHRASAL.to_string())]);
    Ok(())
}

#[test]
fn the_configuration_rejects_an_unknown_format_of_lua() -> TestResult {
    let temp_dir = tempfile::tempdir()?;
    git_init(temp_dir.path())?;
    write_file(temp_dir.path(), "a.lua", LUA_PLAIN_COMMENT_AFTER_DOC)?;
    write_file(temp_dir.path(), ".tersely.toml", "[doc-formats]\nlua = \"emmylua\"\n")?;
    let run = run_check(temp_dir.path(), &["a.lua"])?;
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert!(
        run.stderr.contains(".tersely.toml")
            && run.stderr.contains("lua = \"emmylua\"")
            && run.stderr.contains("expected one of `luacats`, `none`"),
        "{}",
        run.stderr
    );
    Ok(())
}
