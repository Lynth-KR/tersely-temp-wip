// SPDX-License-Identifier: MIT
//! These tests show which comments of a PowerShell file are help, as the extraction marks them.
//! The expected values follow the behavior of `HelpCommentsParser.cs` in PowerShell v7.7.1.
//! A help block or the comment of a parameter is `Doc`, and every other comment is `Plain`.

use crate::parse::comments_of;
use crate::parse::extract::CommentKind;

/// Returns the kind of each comment of `text`, with its first line number.
fn kinds(path: &str, text: &str) -> Vec<(usize, CommentKind)> {
    comments_of(path, text)
        .unwrap_or_default()
        .iter()
        .map(|comment| (comment.lines[0].number.get(), comment.kind))
        .collect()
}

fn doc(line: usize) -> (usize, CommentKind) {
    (line, CommentKind::Doc)
}

fn plain(line: usize) -> (usize, CommentKind) {
    (line, CommentKind::Plain)
}

#[test]
fn a_chunk_with_no_keyword_line_is_plain() {
    assert_eq!(kinds("a.ps1", "<#\n\n#>\nfunction F {}\n"), [plain(1)]);
}

#[test]
fn an_unknown_keyword_makes_the_chunk_plain() {
    assert_eq!(kinds("a.ps1", "<#\n.SYNOPSIS\nA.\n.NET\n#>\nfunction F {}\n"), [plain(1)]);
    assert_eq!(kinds("a.ps1", "<#\n.SYNOPSIS\nA.\n.NET is a framework.\n#>\nfunction F {}\n"), [plain(1)]);
    assert_eq!(kinds("a.ps1", "<#\n.5 stars\n#>\nfunction F {}\n"), [plain(1)]);
}

#[test]
fn text_on_the_line_of_a_keyword_that_takes_none_makes_the_chunk_plain() {
    assert_eq!(kinds("a.ps1", "<#\n.SYNOPSIS A short one.\n#>\nfunction F {}\n"), [plain(1)]);
    assert_eq!(kinds("a.ps1", "<#\n.EXAMPLE F -a\n#>\nfunction F {}\n"), [plain(1)]);
}

#[test]
fn no_text_on_the_line_of_a_keyword_that_takes_a_value_makes_the_chunk_plain() {
    assert_eq!(kinds("a.ps1", "<#\n.PARAMETER\nA.\n#>\nfunction F {}\n"), [plain(1)]);
    assert_eq!(kinds("a.ps1", "<#\n.EXTERNALHELP\n#>\nfunction F {}\n"), [plain(1)]);
}

#[test]
fn a_line_after_a_keyword_that_has_no_section_makes_the_chunk_plain() {
    // The value of `.EXTERNALHELP` is on the line of the keyword.
    // `GetSection` does not read the lines after that line.
    assert_eq!(kinds("a.ps1", "<#\n.EXTERNALHELP x.xml\nstray\n#>\nfunction F {}\n"), [plain(1)]);
    assert_eq!(kinds("a.ps1", "<#\n.EXTERNALHELP x.xml\n\n.SYNOPSIS\nA.\n#>\nfunction F {}\n"), [doc(1)]);
}

#[test]
fn a_requires_line_that_touches_the_help_makes_the_chunk_plain() {
    // The tokenizer of PowerShell 7.4.2 produces `#requires` as a comment token, so the token joins the chunk.
    let text = "#requires -Version 5\n<#\n.SYNOPSIS\nA.\n#>\nfunction F {}\n";
    assert_eq!(kinds("a.ps1", text), [plain(1), plain(2)]);
    let apart = "#requires -Version 5\n\n<#\n.SYNOPSIS\nA.\n#>\nfunction F {}\n";
    assert_eq!(kinds("a.ps1", apart), [plain(1), doc(3)]);
}

#[test]
fn help_before_a_function_has_at_most_one_blank_line_before_the_keyword() {
    let near = "$x = 1\n<#\n.SYNOPSIS\nA.\n#>\n\nfunction F {}\n";
    assert_eq!(kinds("a.ps1", near), [doc(2)]);
    let far = "$x = 1\n<#\n.SYNOPSIS\nA.\n#>\n\n\nfunction F {}\n";
    assert_eq!(kinds("a.ps1", far), [plain(2)]);
}

#[test]
fn help_at_the_beginning_or_the_end_of_a_function_body_is_help() {
    let begin = "$x = 1\nfunction F {\n  <#\n  .SYNOPSIS\n  A.\n  #>\n  $y = 2\n}\n";
    assert_eq!(kinds("a.ps1", begin), [doc(3)]);
    let end = "$x = 1\nfunction F {\n  $y = 2\n\n  <#\n  .SYNOPSIS\n  A.\n  #>\n}\n";
    assert_eq!(kinds("a.ps1", end), [doc(5)]);
    // A plain comment before the help does not move the help from the beginning.
    let after_plain = "$x = 1\nfunction F {\n  # Plain.\n\n  # .SYNOPSIS\n  # A.\n  $y = 2\n}\n";
    assert_eq!(kinds("a.ps1", after_plain), [plain(3), doc(5)]);
}

#[test]
fn help_in_the_middle_of_a_function_body_is_plain() {
    let text = "$x = 1\nfunction F {\n  $a = 1\n  <#\n  .SYNOPSIS\n  A.\n  #>\n  $y = 2\n}\n";
    assert_eq!(kinds("a.ps1", text), [plain(4)]);
}

#[test]
fn a_filter_has_the_places_of_a_function() {
    assert_eq!(kinds("a.ps1", "$x = 1\n<#\n.SYNOPSIS\nA.\n#>\nfilter F { $_ }\n"), [doc(2)]);
}

#[test]
fn help_at_the_beginning_of_a_script_before_code_is_help() {
    let text = "<#\n.SYNOPSIS\nA.\n#>\n$x = 1\n";
    assert_eq!(kinds("a.ps1", text), [doc(1)]);
    // Code before the comment ends the beginning of the script.
    let code_first = "$x = 1\n<#\n.SYNOPSIS\nA.\n#>\n$y = 2\n";
    assert_eq!(kinds("a.ps1", code_first), [plain(2)]);
}

#[test]
fn a_comment_before_the_first_function_of_a_script_is_help_with_one_blank_line_or_with_two() {
    // With one blank line, the comment is the help of the function.
    // With two blank lines or more, it is the help of the script.
    let one = "<#\n.SYNOPSIS\nA.\n#>\n\nfunction F {}\n";
    assert_eq!(kinds("a.ps1", one), [doc(1)]);
    let two = "<#\n.SYNOPSIS\nA.\n#>\n\n\nfunction F {}\n";
    assert_eq!(kinds("a.ps1", two), [doc(1)]);
}

#[test]
fn help_at_the_end_of_a_script_is_help_whatever_the_distance_to_the_code() {
    let text = "$x = 1\n\n\n\n<#\n.SYNOPSIS\nA.\n#>\n";
    assert_eq!(kinds("a.ps1", text), [doc(5)]);
}

#[test]
fn help_in_the_middle_of_a_script_is_plain() {
    assert_eq!(kinds("a.ps1", "$x = 1\n\n<#\n.SYNOPSIS\nA.\n#>\n\n$y = 2\n"), [plain(3)]);
}

#[test]
fn a_module_file_has_the_places_of_a_function_only() {
    let script = "<#\n.SYNOPSIS\nA.\n#>\n\n\nfunction F {}\n";
    assert_eq!(kinds("a.ps1", script), [doc(1)]);
    assert_eq!(kinds("a.psm1", script), [plain(1)]);
    let end = "$x = 1\n\n<#\n.SYNOPSIS\nA.\n#>\n";
    assert_eq!(kinds("a.ps1", end), [doc(3)]);
    assert_eq!(kinds("a.psm1", end), [plain(3)]);
    let function = "<#\n.SYNOPSIS\nA.\n#>\nfunction F {}\n";
    assert_eq!(kinds("a.psm1", function), [doc(1)]);
}

#[test]
fn a_comment_before_a_configuration_keyword_is_plain() {
    // The grammar has no `configuration`, so the comment before that keyword receives no place of its own.
    let text = "$x = 1\n<#\n.SYNOPSIS\nA.\n#>\nconfiguration C { }\n$y = 2\n";
    assert_eq!(kinds("a.ps1", text), [plain(2)]);
}

#[test]
fn only_the_comment_directly_before_a_parameter_is_the_comment_of_the_parameter() {
    // The documentation of PowerShell places the comment immediately before the parameter.
    // `GetParameterComments` also reads the comments inside and after the parameter, and one blank line before it.
    let text = "<#\n.SYNOPSIS\nA.\n#>\nfunction F {\n  param(\n    # For A.\n    $A,\n\n    # For B, after a blank line.\n\n    $B,\n    $C, # After C.\n    $D # After D.\n  )\n}\n";
    assert_eq!(kinds("a.ps1", text), [doc(1), doc(7), plain(10), plain(13), plain(14)]);
}

#[test]
fn a_comment_before_a_parameter_is_read_as_help_only_when_the_function_has_help() {
    let with = "<#\n.SYNOPSIS\nA.\n#>\nfunction F {\n  param(\n    # For A.\n    $A\n  )\n}\n";
    assert_eq!(kinds("a.ps1", with), [doc(1), doc(7)]);
    let without = "function F {\n  param(\n    # For A.\n    $A\n  )\n}\n";
    assert_eq!(kinds("a.ps1", without), [plain(3)]);
}

#[test]
fn a_function_parameter_list_has_the_comment_of_its_parameters() {
    let text = "<#\n.SYNOPSIS\nA.\n#>\nfunction F(\n  # For A.\n  $A\n) {}\n";
    assert_eq!(kinds("a.ps1", text), [doc(1), doc(6)]);
}

#[test]
fn a_function_with_help_in_two_places_has_each_read_as_help() {
    let text = "<#\n.SYNOPSIS\nBefore.\n#>\nfunction F {\n  <#\n  .SYNOPSIS\n  Inside.\n  #>\n  $x = 1\n}\n";
    assert_eq!(kinds("a.ps1", text), [doc(1), doc(6)]);
}
