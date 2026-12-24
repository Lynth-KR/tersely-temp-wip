// SPDX-License-Identifier: MIT

use super::*;
use crate::parse::comments_of;
use crate::parse::extract::CommentKind;
use crate::parse::ir::map::Place;

/// Returns the blocks of each doc comment of the PHP source `text`, with the tags `tags`.
fn read_with(text: &str, tags: &ProjectTags) -> Vec<ReaderOutput> {
    comments_of("a.php", text)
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

/// Returns the texts of the doc comment `doc` of a PHP file.
fn texts(doc: &str) -> Vec<String> {
    let text = format!("<?php\n{doc}\nfunction f() {{}}\n");
    scoped_texts(&read_with(&text, &ProjectTags::default())).into_iter().map(|(_, text)| text).collect()
}

#[test]
fn a_docblock_splits_into_its_summary_its_description_and_its_tags() {
    let doc = "/**\n * Opens the file.\n *\n * The file stays open\n * until `close` runs.\n *\n * @param string $path The path.\n * @return bool\n */";
    assert_eq!(texts(doc), ["Opens the file.", "The file stays open|until `close` runs.", "The path."]);
    assert_eq!(texts("/** One line. */"), ["One line."]);
    // A summary that is only `{@inheritDoc}`, in any letter case, is not prose.
    assert_eq!(texts("/** {@InheritDoc} */"), [""; 0]);
    // A tag after a line feed and a space belongs to the tag before it.
    assert_eq!(texts("/**\n * @param int $a The a.\n *  @param int $b\n */"), ["The a.|@param int $b"]);
}

#[test]
fn the_values_of_a_tag_are_no_prose() {
    assert_eq!(texts("/** @param array<string, mixed> $args The arguments. */"), ["The arguments."]);
    assert_eq!(texts("/** @return Closure(int): void The callback. */"), ["The callback."]);
    assert_eq!(texts("/** @template T of array<string, mixed> The type. */"), ["The type."]);
    assert_eq!(texts("/** @method static Builder where(string $c) Adds a clause. */"), ["Adds a clause."]);
    assert_eq!(texts("/** @throws \\RuntimeException When it fails. */"), ["When it fails."]);
    assert_eq!(texts("/** @since 1.2.0 The first. */"), ["The first."]);
    assert_eq!(texts("/** @deprecated Use g. */"), ["Use g."]);
    assert_eq!(texts("/** @see Foo::bar() The other. */"), ["The other."]);
    assert_eq!(texts("/** @link https://example.com The site. */"), ["The site."]);
    assert_eq!(texts("/** @source 12 3 The lines. */"), ["The lines."]);
    assert_eq!(texts("/** @example \"a b.php\" 1 2 The example. */"), ["The example."]);
    assert_eq!(texts("/** @author A <a@b.c>\n * @license MIT\n * @package Foo\\Bar */"), [""; 0]);
    assert_eq!(texts("/** @todo Finish it. */"), ["Finish it."]);
    // `phpdoc-parser` reads the tags of PHPStan, Psalm and Phan.
    assert_eq!(texts("/** @phpstan-param int $x The x. */"), ["The x."]);
    assert_eq!(texts("/** @phpstan-sealed MutablePath */"), [""; 0]);
    // A tag that no library reads is a description.
    assert_eq!(texts("/** @phpstan-impure The call writes a file. */"), ["The call writes a file."]);
}

#[test]
fn a_line_after_the_address_of_an_author_is_a_description() {
    assert_eq!(texts("/** @author A <a@b.c>\n *\n * It reads the file. */"), ["It reads the file."]);
    assert_eq!(texts("/** @author A\n *         B */"), [""; 0]);
}

#[test]
fn an_html_directive_in_a_body_that_the_ported_code_rejects_splits_the_prose() {
    let text = "/** @since TBD\n * It is new.\n * <!-- tersely-on -->\n * It is old.\n * <!-- a note --> */";
    assert_eq!(texts(text), ["TBD|It is new.", "It is old.|<!-- a note -->"]);
}

#[test]
fn a_body_that_the_ported_code_rejects_is_prose_as_written() {
    assert_eq!(texts("/** @since v0.1.0 */"), ["v0.1.0"]);
    // Such content is not Markdown, so its marks of emphasis stay.
    assert_eq!(texts("/** @since v1.0 the *new* one */"), ["v1.0 the *new* one"]);
    assert_eq!(texts("/** @see 'hook_name' The hook. */"), ["'hook_name' The hook."]);
    assert_eq!(texts("/** @throws Foo<Bar The broken. */"), ["Foo<Bar The broken."]);
    assert_eq!(texts("/** @param[] x */"), ["@param[] x"]);
}

#[test]
fn an_inline_tag_retains_its_label_and_masks_a_bare_target() {
    let doc = "/**\n * Summary.\n *\n * See {@link https://example.com the site} and {@see Foo::bar()}.\n * Uses {@see 'bad'} and {@inheritDoc}, with {@} and {} as text.\n */";
    assert_eq!(
        texts(doc),
        ["Summary.", "See the site and `Foo::bar()`.|Uses {@see 'bad'} and , with @ and } as text."]
    );
    // An inline tag between backticks is an inline tag.
    assert_eq!(texts("/**\n * S.\n *\n * Call `{@link f()}` now.\n */"), ["S.", "Call `f()` now."]);
}

#[test]
fn the_label_of_an_inline_tag_in_code_is_code() {
    let text_after_summary = |line: &str| texts(&format!("/**\n * Summary.\n *\n * {line}\n */")).remove(1);
    assert_eq!(text_after_summary("Write `{@see Foo a label}` there."), "Write `a label` there.");
    assert_eq!(text_after_summary("Write <code>{@see Foo a label}</code> there."), "Write `a label` there.");
    // The ported code rejects this tag, so the tag is prose as written outside code.
    assert_eq!(text_after_summary("Write `{@see 'bad'}` there."), "Write `{@see 'bad'}` there.");
}

#[test]
fn the_lines_after_the_first_lose_the_indent_that_they_share() {
    // If the item retains its indent of four spaces, it is a line of the paragraph.
    let doc = "/**\n * S.\n *\n * A paragraph.\n *     - An item.\n */";
    assert_eq!(
        scoped_texts(&read_with(&format!("<?php\n{doc}\n"), &ProjectTags::default())),
        [
            (Scope::Paragraph, "S.".to_string()),
            (Scope::Paragraph, "A paragraph.".to_string()),
            (Scope::ListItem, "An item.".to_string()),
        ]
    );
}

#[test]
fn a_description_is_markdown_with_tables() {
    let doc = "/**\n * S.\n *\n * - First item.\n * - Second ~~item~~.\n *\n * ```php\n * $x = 1;\n * ```\n *\n * | a | b |\n * |---|---|\n * | 1 | 2 |\n */";
    assert_eq!(
        scoped_texts(&read_with(&format!("<?php\n{doc}\n"), &ProjectTags::default())),
        [
            (Scope::Paragraph, "S.".to_string()),
            (Scope::ListItem, "First item.".to_string()),
            (Scope::ListItem, "Second ~~item~~.".to_string()),
        ]
    );
}

#[test]
fn a_tag_of_the_project_reads_its_body() {
    let tags =
        ProjectTags::new(vec!["note".to_string()], vec!["phpstan-impure".to_string()], vec!["ORM\\Column".to_string()]);
    let doc = "<?php\n/**\n * @note A note.\n * @phpstan-impure list<int> $x\n * @ORM\\Column(name=\"id\")\n */\n";
    assert_eq!(
        scoped_texts(&read_with(doc, &tags)),
        [(Scope::Paragraph, "A note.".to_string()), (Scope::Paragraph, "`list<int> $x`".to_string()),]
    );
}

#[test]
fn the_places_are_those_of_the_source() {
    let outputs = read_with("<?php\n/**\n * @param int $x The x.\n */\n", &ProjectTags::default());
    let run = outputs[0].blocks[0].runs.iter().find(|run| run.kind == Kind::Prose);
    let place = run.and_then(|run| run.places[0]);
    assert_eq!(place, Some(Place::on(3, 17)));
}
