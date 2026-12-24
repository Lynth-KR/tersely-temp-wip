// SPDX-License-Identifier: MIT
//! The expected values are derived from the behavior of `HelpCommentsParser.cs` in PowerShell v7.7.1.
//! The functions of `help_comments_parser` port it.
//! A test shows the `CommentKind` that each comment receives.
//! A help block or the comment of a parameter is `Doc`, and every other comment is `Plain`.
//! The tests of prose read the file as `tersely debug blocks` prints it.

use crate::parse::comments_of;
use crate::parse::extract::CommentKind;
use crate::parse::{Settings, debug_blocks_named};

fn blocks(path: &str, text: &str) -> Vec<String> {
    debug_blocks_named(path, text, &Settings::defaults())
}

/// Returns the kind of each comment of `text`, with its first line number.
fn kinds(path: &str, text: &str) -> Vec<(usize, CommentKind)> {
    comments_of(path, text)
        .unwrap_or_default()
        .iter()
        .map(|comment| (comment.lines[0].number.get(), comment.kind))
        .collect()
}

fn doc(line_number: usize) -> (usize, CommentKind) {
    (line_number, CommentKind::Doc)
}

fn plain(line_number: usize) -> (usize, CommentKind) {
    (line_number, CommentKind::Plain)
}

#[test]
fn a_chunk_is_help_only_when_each_line_is_a_keyword_line_or_blank() {
    let help = "<#\n.SYNOPSIS\nA.\n#>\nfunction F {}\n";
    assert_eq!(kinds("a.ps1", help), [doc(1)]);
    // A line after a section is part of the section, so a comment that touches the help block is part of it.
    let touching = "<#\n.SYNOPSIS\nA.\n#>\n# Touching.\nfunction F {}\n";
    assert_eq!(kinds("a.ps1", touching), [doc(1), doc(5)]);
    assert_eq!(blocks("a.ps1", touching), ["3: Paragraph: A.", "5: Paragraph: Touching."]);
    // A line before the first keyword causes `AnalyzeCommentBlock` to reject the whole chunk.
    let text_first = "<#\nText first.\n.SYNOPSIS\nA.\n#>\nfunction F {}\n";
    assert_eq!(kinds("a.ps1", text_first), [plain(1)]);
}

#[test]
fn keywords_are_not_case_sensitive_and_a_line_comment_chunk_is_a_chunk() {
    assert_eq!(kinds("a.ps1", "<#\n.synopsis\nA.\n#>\nfunction F {}\n"), [doc(1)]);
    assert_eq!(kinds("a.ps1", "# .SYNOPSIS\n# A.\nfunction F {}\n"), [doc(1)]);
    // Every leading `#` is removed, so `##.SYNOPSIS` is a keyword line.
    assert_eq!(blocks("a.ps1", "##.SYNOPSIS\n## A.\nfunction F {}\n"), ["2: Paragraph: A."]);
}

#[test]
fn a_blank_line_ends_a_chunk_and_each_chunk_is_read_alone() {
    let text = "# .SYNOPSIS\n# One.\n\n# .DESCRIPTION\n# Two.\nfunction F {}\n";
    assert_eq!(kinds("a.ps1", text), [doc(1), doc(4)]);
    assert_eq!(blocks("a.ps1", text), ["2: Paragraph: One.", "5: Paragraph: Two."]);
}

#[test]
fn a_block_and_a_line_comment_on_consecutive_lines_are_one_chunk() {
    let text = "<#\n.SYNOPSIS\nA.\n#>\n# .NOTES\n# B.\nfunction F {}\n";
    assert_eq!(kinds("a.ps1", text), [doc(1), doc(5)]);
    assert_eq!(blocks("a.ps1", text), ["3: Paragraph: A.", "6: Paragraph: B."]);
}

#[test]
fn a_data_file_has_plain_comments_only() {
    let text = "<#\n.SYNOPSIS\nA.\n#>\n@{ Key = 'v' }\n";
    assert_eq!(kinds("a.psd1", text), [plain(1)]);
    assert_eq!(
        blocks("a.psd1", "@{\n  # The version of the module.\n  V = '1'\n}\n"),
        ["2: Paragraph: The version of the module."]
    );
}

#[test]
fn the_content_of_inputs_and_outputs_produces_no_block() {
    let text =
        "<#\n.INPUTS\nSystem.String. A name.\n.OUTPUTS\nSystem.Int32. A count.\n.SYNOPSIS\nReal.\n#>\nfunction F {}\n";
    assert_eq!(blocks("a.ps1", text), ["7: Paragraph: Real."]);
}

#[test]
fn a_lone_carriage_return_is_no_line_end() {
    // `CollectCommentText` splits a block comment at a lone `\r`, and the reader does not.
    let text = "<#\n.SYNOPSIS\nOne\rtwo.\n#>\nfunction F {}\n";
    assert_eq!(blocks("a.ps1", text), ["3: Paragraph: One\rtwo."]);
}

#[test]
fn a_crlf_file_reads_as_an_lf_file() {
    let text = "<#\r\n.SYNOPSIS\r\nOne.\r\n#>\r\nfunction F {}\r\n";
    assert_eq!(blocks("a.ps1", text), ["3: Paragraph: One."]);
}

#[test]
fn a_script_parameter_comment_is_read_when_the_script_has_help() {
    let text = "<#\n.SYNOPSIS\nA.\n#>\nparam(\n  # For A.\n  $A\n)\n";
    assert_eq!(kinds("a.ps1", text), [doc(1), doc(6)]);
    assert_eq!(blocks("a.ps1", text), ["3: Paragraph: A.", "6: Paragraph: For A."]);
}

#[test]
fn a_comment_before_a_parameter_ends_at_its_first_keyword_line() {
    let text = "<#\n.SYNOPSIS\nA.\n#>\nfunction F {\n  param(\n    # For A.\n    # More.\n    $A\n  )\n}\n";
    assert_eq!(blocks("a.ps1", text), ["3: Paragraph: A.", "7: Paragraph: For A. | More."]);
}

#[test]
fn a_backtick_before_the_end_of_a_block_comment_does_not_escape_it() {
    // The tokenizer of PowerShell 7.4.2 ends ``<# a `#>`` at the first `#>`, as the page of comments says.
    let text = "<#\n.SYNOPSIS\nA `#>\nfunction F {}\n";
    assert_eq!(kinds("a.ps1", text), [doc(1)]);
    assert_eq!(blocks("a.ps1", text), ["3: Paragraph: A `"]);
}

#[test]
fn a_hash_before_the_end_of_a_block_comment_stays_in_its_text() {
    // The comment ends at the first `#>`, so the first `#` of `##>` is the last text of the comment.
    let text = "<#\n.SYNOPSIS\nA.\n##>\nfunction F {}\n";
    assert_eq!(kinds("a.ps1", text), [doc(1)]);
    assert_eq!(blocks("a.ps1", text), ["3: Paragraph: A. | #"]);
}

#[test]
fn the_content_of_synopsis_description_and_notes_is_prose_with_a_block_for_each_paragraph() {
    let text = "<#\n.SYNOPSIS\n  Short one.\n.DESCRIPTION\n  Long one.\n  More.\n\n  Second paragraph.\n.NOTES\n  A note.\n#>\nfunction F {}\n";
    assert_eq!(
        blocks("a.ps1", text),
        [
            "3: Paragraph: Short one.",
            "5: Paragraph: Long one. | More.",
            "8: Paragraph: Second paragraph.",
            "10: Paragraph: A note."
        ]
    );
}

#[test]
fn the_name_of_a_parameter_is_stripped_and_its_content_is_prose() {
    let text = "<#\n.PARAMETER Name\nThe name.\n#>\nfunction F {}\n";
    assert_eq!(blocks("a.ps1", text), ["3: Paragraph: The name."]);
}

#[test]
fn the_value_of_a_forwarding_or_help_file_keyword_is_stripped() {
    let text = "<#\n.FORWARDHELPTARGETNAME Get-Help\n.FORWARDHELPCATEGORY Cmdlet\n.REMOTEHELPRUNSPACE $s\n.EXTERNALHELP F-help.xml\n.SYNOPSIS\nA.\n#>\nfunction F {}\n";
    assert_eq!(blocks("a.ps1", text), ["7: Paragraph: A."]);
}

#[test]
fn the_content_of_link_component_role_and_functionality_produces_no_block() {
    let text = "<#\n.LINK\nhttp://example.com/a\n.LINK\nGet-Help\n.COMPONENT\nDns\n.ROLE\nAdmin\n.FUNCTIONALITY\nQuery\n.SYNOPSIS\nA.\n#>\nfunction F {}\n";
    assert_eq!(blocks("a.ps1", text), ["13: Paragraph: A."]);
}

#[test]
fn an_example_produces_no_block_before_its_first_empty_line_and_prose_after_it() {
    let text = "<#\n.EXAMPLE\nPS> F -Name x\nOutput line\n\nDescribes the call.\n\nSecond description.\n.EXAMPLE\nF -Other y\n#>\nfunction F {}\n";
    assert_eq!(blocks("a.ps1", text), ["6: Paragraph: Describes the call.", "8: Paragraph: Second description."]);
}

#[test]
fn a_line_of_blanks_is_an_empty_line_when_it_is_no_longer_than_the_indent_of_the_section() {
    // `GetSection` removes as many blanks as the first line has, so a line of blanks of that length is empty.
    let text = "<#\n.EXAMPLE\n    F -Name x\n    \n    Describes the call.\n#>\nfunction F {}\n";
    assert_eq!(blocks("a.ps1", text), ["5: Paragraph: Describes the call."]);
    // A line with more blanks retains its extra blanks, so no empty line splits the example.
    let deeper_blank = "<#\n.EXAMPLE\n    F -Name x\n      \n    Looks like code.\n#>\nfunction F {}\n";
    assert_eq!(blocks("a.ps1", deeper_blank), Vec::<String>::new());
}

#[test]
fn a_help_chunk_with_external_help_maps_its_other_keywords() {
    let text = "<#\n.EXTERNALHELP F-help.xml\n.SYNOPSIS\nA.\n#>\nfunction F {}\n";
    assert_eq!(blocks("a.ps1", text), ["4: Paragraph: A."]);
}

#[test]
fn a_comment_that_is_not_help_is_read_as_a_plain_comment() {
    let text = "# A plain sentence.\nfunction F {\n  $x = 1 # Trailing words.\n}\n";
    assert_eq!(blocks("a.ps1", text), ["1: Paragraph: A plain sentence.", "3: Paragraph: Trailing words."]);
}

#[test]
fn a_string_or_a_here_string_contains_no_comment() {
    let text = "$a = \"x # not a comment\"\n$b = @\"\n# also none\n\"@\n# A comment.\n";
    assert_eq!(blocks("a.ps1", text), ["5: Paragraph: A comment."]);
}

#[test]
fn the_text_of_an_expandable_string_contains_no_comment() {
    // The grammar reports the text after a variable in a string as a comment, and the reader drops it.
    let text = "$s = ' '\n$e = @\"\n    <#\n    .SYNOPSIS\n    Short$s$s\n    #>\n    # line $s\n\"@\n# A comment.\n";
    assert_eq!(blocks("a.ps1", text), ["9: Paragraph: A comment."]);
}

#[test]
fn a_comment_in_a_subexpression_of_a_string_is_a_comment() {
    let text = "$g = \"a $(1 # A real comment.\n)\"\n";
    assert_eq!(blocks("a.ps1", text), ["1: Paragraph: A real comment."]);
}
