// SPDX-License-Identifier: MIT

use super::*;
use crate::parse::comments_of;
use crate::parse::extract::CommentKind;
use crate::parse::parse_named;

/// Returns the blocks of each doc comment of the Lua source `text`, with the tags `tags`.
fn read_with(text: &str, tags: &ProjectTags) -> Vec<ReaderOutput> {
    comments_of("a.lua", text)
        .unwrap_or_default()
        .iter()
        .filter(|comment| comment.kind == CommentKind::Doc)
        .map(|comment| read(comment, tags))
        .collect()
}

/// Returns the scope and the text of each block.
/// Masked text is in backticks, dropped text is absent, and a break is `|`.
fn scoped_texts(outputs: &[ReaderOutput]) -> Vec<(Scope, String)> {
    let mut blocks = Vec::new();
    for output in outputs {
        for block in &output.blocks {
            let mut text = String::new();
            for run in &block.runs {
                match run.kind {
                    Kind::Prose => text.push_str(&run.text),
                    Kind::Masked => {
                        text.push('`');
                        text.push_str(&run.text);
                        text.push('`');
                    }
                    Kind::Dropped => {}
                    Kind::Break(_) => text.push('|'),
                }
            }
            blocks.push((block.scope, text.trim_matches([' ', '|']).to_string()));
        }
    }
    blocks
}

fn texts(text: &str) -> Vec<String> {
    scoped_texts(&read_with(text, &ProjectTags::default())).into_iter().map(|(_, text)| text).collect()
}

#[test]
fn the_description_is_markdown_after_the_three_dashes() {
    let text = "--- Opens the file.\n---\n---    indented code\n---\n---- A list item.\n---\n---Uses `x` and ~~y~~.\nlocal f\n";
    assert_eq!(
        scoped_texts(&read_with(text, &ProjectTags::default())),
        [
            (Scope::Paragraph, "Opens the file.".to_string()),
            (Scope::ListItem, "A list item.".to_string()),
            (Scope::Paragraph, "Uses `x` and y.".to_string()),
        ]
    );
    // A fence contains code, and a table produces no block.
    assert_eq!(
        texts("---```lua\n---local x = 1\n---```\n--- | a | b |\n--- |---|---|\n--- | 1 | 2 |\nlocal f\n"),
        [""; 0]
    );
}

#[test]
fn an_annotation_drops_its_head_and_values_and_retains_its_tail() {
    assert_eq!(texts("---@param path string The path to open.\nlocal f\n"), ["The path to open."]);
    assert_eq!(texts("---@param path? string|nil # The path.\nlocal f\n"), ["The path."]);
    assert_eq!(texts("---@param path string @ The path.\nlocal f\n"), ["The path."]);
    assert_eq!(texts("---@param path string -- The path.\nlocal f\n"), ["The path."]);
    assert_eq!(texts("---@param path string #The path.\nlocal f\n"), ["The path."]);
    assert_eq!(texts("---@param cb fun(a: integer): boolean The callback.\nlocal f\n"), ["The callback."]);
    assert_eq!(texts("---@param path string\nlocal f\n"), [""; 0]);
    // The name of a return value directly follows its type, so `The` is a name.
    assert_eq!(texts("---@return string The text.\nlocal f\n"), ["text."]);
    assert_eq!(texts("---@return string # The text.\nlocal f\n"), ["The text."]);
    assert_eq!(texts("---@class (exact) Foo<T>: Bar A class.\nlocal f\n"), ["A class."]);
    assert_eq!(texts("---@deprecated Use g.\n---@nodiscard\n---@async\nlocal f\n"), ["Use g."]);
}

#[test]
fn a_tail_is_one_paragraph_and_a_description_line_after_it_is_another_text() {
    let text = "---@param opts table The options:\n---  - `a`: the first.\nlocal f\n";
    assert_eq!(
        scoped_texts(&read_with(text, &ProjectTags::default())),
        [(Scope::Paragraph, "The options:".to_string()), (Scope::ListItem, "`a`: the first.".to_string()),]
    );
    assert_eq!(
        scoped_texts(&read_with("---@param x string - Not a list.\nlocal f\n", &ProjectTags::default())),
        [(Scope::Paragraph, "Not a list.".to_string())]
    );
}

#[test]
fn a_line_that_no_case_reads_is_a_description() {
    assert_eq!(texts("---@param\nlocal f\n"), ["@param"]);
    assert_eq!(texts("---@todo Finish it.\nlocal f\n"), ["@todo Finish it."]);
    assert_eq!(texts("---@param.x y Text.\nlocal f\n"), ["@param.x y Text."]);
    assert_eq!(texts("---@overload integer\nlocal f\n"), ["@overload integer"]);
}

#[test]
fn the_value_lines_of_an_alias_retain_their_comments() {
    let text = "---@alias Mode\n---| 'r' # Read only.\n--- Between the values.\n---|>'w' Write.\n---| # A comment alone.\nlocal f\n";
    assert_eq!(texts(text), ["Read only.", "Between the values.", "Write.", "A comment alone."]);
}

#[test]
fn a_type_in_brackets_spans_the_lines_up_to_its_end() {
    let text = "---@param t {\n---  a: integer,\n--- } The table.\n--- More.\nlocal f\n";
    assert_eq!(texts(text), ["The table.", "More."]);
}

#[test]
fn the_path_of_source_and_a_long_comment_with_an_annotation_are_no_prose() {
    assert_eq!(texts("---@source a.lua:3 The rest.\nlocal f\n"), [""; 0]);
    assert_eq!(texts("local x = f() --[[@as string]]\n"), [""; 0]);
    assert_eq!(texts("local x = f() --[==[@as string[] ]==]\n"), [""; 0]);
    assert_eq!(texts("local x = f() --[[@as string The cast.]]\n"), ["The cast."]);
    assert_eq!(texts("local x = f() --[[@cast Text]]\n"), [""; 0]);
    assert_eq!(texts("local x = f() --[[@note A note.]]\n"), ["@note A note."]);
    // The path of `@source` extends to the closing bracket.
    assert_eq!(texts("local x = f() --[[@source a.lua\nb.lua]]\n"), [""; 0]);
}

#[test]
fn a_tag_of_the_project_reads_the_rest_of_its_line() {
    let tags = ProjectTags::new(vec!["note".to_string()], vec!["sig".to_string()], vec!["internal".to_string()]);
    let text = "---@note A note.\n---@sig fun(): x\n---@internal Hidden.\nlocal f\n";
    assert_eq!(
        scoped_texts(&read_with(text, &tags)),
        [(Scope::Paragraph, "A note.".to_string()), (Scope::Paragraph, "`fun(): x`".to_string()),]
    );
}

#[test]
fn only_the_markdown_of_a_comment_counts_its_levels() {
    let tags = ProjectTags::new(vec!["note".to_string()], vec!["sig".to_string()], Vec::new());
    let marks = ">".repeat(101);
    let code = format!("---@sig {marks} x\nlocal f\n");
    assert_eq!(scoped_texts(&read_with(&code, &tags)), [(Scope::Paragraph, format!("`{marks} x`"))]);
    let prose = read_with(&format!("---@note {marks} x\nlocal f\n"), &tags);
    assert_eq!(scoped_texts(&prose), []);
    assert_eq!(prose[0].findings.iter().map(|finding| finding.rule_id).collect::<Vec<_>>(), ["nesting-depth"]);
}

#[test]
fn a_tag_of_the_project_in_a_long_comment_excludes_the_closing_bracket() {
    let tags = ProjectTags::new(vec!["note".to_string()], vec!["sig".to_string()], vec!["internal".to_string()]);
    let text = "local x = f() --[[@note A note.]]\nlocal y = f() --[==[@sig fun(): x]==]\nlocal z = f() --[[@internal Hidden.]]\n";
    assert_eq!(
        scoped_texts(&read_with(text, &tags)),
        [(Scope::Paragraph, "A note.".to_string()), (Scope::Paragraph, "`fun(): x`".to_string())]
    );
    let multiline = "local w = f() --[[@note First line.\nSecond line.]]\n";
    assert_eq!(
        scoped_texts(&read_with(multiline, &tags)),
        [(Scope::Paragraph, "First line.|Second line.".to_string())]
    );
}

#[test]
fn the_places_are_those_of_the_source() {
    let outputs = read_with("local f\n---@param x string The x.\nlocal g\n", &ProjectTags::default());
    let run = outputs[0].blocks[0].runs.iter().find(|run| run.kind == Kind::Prose);
    let place = run.and_then(|run| run.places[0]);
    assert_eq!(place.map(|place| (place.line.get(), place.offset.get())), Some((2, 19)));
}

#[test]
fn a_plain_comment_between_two_runs_is_a_split() {
    let parsed = parse_named("a.lua", "--- A.\n-- plain\n--- B.\nlocal f\n", &crate::parse::Settings::defaults())
        .unwrap_or_default();
    let findings: Vec<_> = parsed.findings.iter().map(|finding| (finding.line.get(), finding.rule_id)).collect();
    assert_eq!(findings, [(2, "split-doc-comment")]);
}
