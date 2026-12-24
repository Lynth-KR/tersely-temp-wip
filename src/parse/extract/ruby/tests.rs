// SPDX-License-Identifier: MIT

use crate::parse::comments_of;
use crate::parse::extract::CommentKind;

/// Writes `doc` or `plain`, the path and the number of each line of each comment of many files.
/// `TERSELY_DUMP_FILES` names a file with one path on each line.
/// `TERSELY_DUMP_OUT` names the file to write.
#[test]
#[ignore = "a harness that lists the doc comments of many files"]
fn dump_comment_kinds() -> Result<(), Box<dyn std::error::Error>> {
    use std::fmt::Write as _;
    let list = std::fs::read_to_string(std::env::var("TERSELY_DUMP_FILES")?)?;
    let mut out = String::new();
    for path in list.lines().filter(|line| !line.is_empty()) {
        let text = String::from_utf8_lossy(&std::fs::read(path)?).into_owned();
        for comment in comments_of(path, &text).unwrap_or_default() {
            let kind = if comment.kind == CommentKind::Doc { "doc" } else { "plain" };
            for line in &comment.lines {
                writeln!(out, "{kind}\t{path}\t{}", line.number)?;
            }
        }
    }
    std::fs::write(std::env::var("TERSELY_DUMP_OUT")?, out)?;
    Ok(())
}

fn shapes(text: &str) -> Vec<(CommentKind, String, Vec<String>)> {
    comments_of("a.rb", text)
        .unwrap_or_default()
        .into_iter()
        .map(|c| (c.kind, c.syntax_opener().into_owned(), c.lines.into_iter().map(|l| l.text_with_syntax).collect()))
        .collect()
}

fn doc(opener: &str, lines: &[&str]) -> (CommentKind, String, Vec<String>) {
    (CommentKind::Doc, opener.to_string(), lines.iter().map(ToString::to_string).collect())
}

fn plain(opener: &str, lines: &[&str]) -> (CommentKind, String, Vec<String>) {
    (CommentKind::Plain, opener.to_string(), lines.iter().map(ToString::to_string).collect())
}

#[test]
fn groups_same_column_hashes_splits_different_columns_and_keeps_embdoc_alone() {
    let text = concat!(
        "  # Old column.\n",
        "    ## Attr.\n",
        "    # Mixed.\n",
        "\n",
        "  attr_reader :value\n",
        "\n",
        "=begin rdoc\n",
        "   Embedded.\n",
        "=end\n",
        "class Embedded; end\n",
    );
    assert_eq!(
        shapes(text),
        [
            plain("#", &["# Old column."]),
            doc("#", &["## Attr.", "# Mixed."]),
            doc("=begin", &["=begin rdoc", "   Embedded.", "=end"]),
        ]
    );
}

#[test]
fn attaches_across_at_most_one_blank_line_and_skips_disconnecting_blocks() {
    let text = concat!(
        "# Disconnected.\n",
        "#-\n",
        "def a; end\n",
        "\n",
        "# Spaced minus.\n",
        "# -\n",
        "def b; end\n",
        "\n",
        "# One blank.\n",
        "\n",
        "def c; end\n",
        "\n",
        "# Two blanks.\n",
        "\n\n",
        "def d; end\n",
    );
    assert_eq!(
        shapes(text),
        [
            plain("#", &["# Disconnected.", "#-"]),
            doc("#", &["# Spaced minus.", "# -"]),
            doc("#", &["# One blank."]),
            plain("#", &["# Two blanks."]),
        ]
    );
}

#[test]
fn recognizes_yard_targets_and_non_targets() {
    let text = concat!(
        "# Class.\nclass C\n",
        "  # Sclass self.\n  class << self\n    # Singleton def.\n    def m; end\n  end\n",
        "  # Sclass const.\n  class << Other\n  end\n",
        "  # Module.\n  module M; end\n",
        "  # Const.\n  A = 1\n",
        "  # Or assign.\n  B ||= 1\n",
        "  # Cvar.\n  @@v = 1\n",
        "  # Alias.\n  alias x y\n",
        "  # Global alias.\n  alias $a $b\n",
        "  # Alias method.\n  alias_method :p, :q\n",
        "  # Private def.\n  private def f; end\n",
        "  # Private attr.\n  private attr_reader :r\n",
        "end\n",
    );
    assert_eq!(
        shapes(text),
        [
            doc("#", &["# Class."]),
            plain("#", &["# Sclass self."]),
            doc("#", &["# Singleton def."]),
            doc("#", &["# Sclass const."]),
            doc("#", &["# Module."]),
            doc("#", &["# Const."]),
            plain("#", &["# Or assign."]),
            doc("#", &["# Cvar."]),
            doc("#", &["# Alias."]),
            plain("#", &["# Global alias."]),
            doc("#", &["# Alias method."]),
            doc("#", &["# Private def."]),
            plain("#", &["# Private attr."]),
        ]
    );
}

#[test]
fn a_macro_attached_to_a_method_of_class_self_documents_later_calls() {
    let text = concat!(
        "class Library\n",
        "  class << self\n",
        "    # @!macro [attach] yard.tag\n",
        "    #   @!method $2_tag\n",
        "    def define_tag(label, tag); end\n",
        "  end\n",
        "\n",
        "  # Marks a thing.\n",
        "  define_tag \"Abstract\", :abstract\n",
        "\n",
        "  # Its first argument is no method name.\n",
        "  define_tag \"Attribute Getter\", :attr_reader\n",
        "end\n",
    );
    assert_eq!(
        shapes(text),
        [
            doc("#", &["# @!macro [attach] yard.tag", "#   @!method $2_tag"]),
            doc("#", &["# Marks a thing."]),
            doc("#", &["# Its first argument is no method name."]),
        ]
    );
}

#[test]
fn recognizes_dsl_calls_detached_directives_magic_comments_and_trailing_comments() {
    let text = concat!(
        "#!/usr/bin/env ruby\n",
        "# coding: utf-8\n",
        "# frozen_string_literal: true\n",
        "# Module.\n",
        "module Box\n",
        "  # Plain DSL.\n",
        "  prop :a\n",
        "  ## Double hash DSL.\n",
        "  prop :b\n",
        "  # Implicit tag.\n",
        "  # @return [String]\n",
        "  prop :c\n",
        "  # @!macro [attach] item\n",
        "  #   @return [String]\n",
        "  def self.item(n); end\n",
        "  # Macro attached.\n",
        "  item :d\n",
        "  # @!method syn\n",
        "  #   Synthetic.\n",
        "\n",
        "  # Plain detached.\n",
        "\n\n",
        "  def trailing; end # Trailing.\n",
        "  # frozen_string_literal: true\n",
        "  def after_magic; end\n",
        "end\n",
    );
    assert_eq!(
        shapes(text),
        [
            doc("#", &["# Module."]),
            plain("#", &["# Plain DSL."]),
            doc("#", &["## Double hash DSL."]),
            doc("#", &["# Implicit tag.", "# @return [String]"]),
            doc("#", &["# @!macro [attach] item", "#   @return [String]"]),
            doc("#", &["# Macro attached."]),
            doc("#", &["# @!method syn", "#   Synthetic."]),
            plain("#", &["# Plain detached."]),
            doc("#", &["# Trailing."]),
            doc("#", &["# frozen_string_literal: true"]),
        ]
    );
}

#[test]
fn a_comment_after_code_is_a_doc_comment_where_yard_attaches_it() {
    // YARD 0.9.47 attaches `# After a.` to `a` and `# After c.` to `c`, the objects of their lines.
    // It joins `# After X, one.` with the line under it at its column, and attaches both lines to `m`.
    // A directive after code declares its object.
    let text = concat!(
        "class Box\n",
        "  attr_reader :a # After a.\n",
        "  def c; end # After c.\n",
        "  X = 1 # After X, one.\n",
        "        # After X, two.\n",
        "  def m; end\n",
        "  def o; end # @!method synth\n",
        "end\n",
    );
    assert_eq!(
        shapes(text),
        [
            doc("#", &["# After a."]),
            doc("#", &["# After c."]),
            doc("#", &["# After X, one.", "# After X, two."]),
            doc("#", &["# @!method synth"]),
        ]
    );
}

#[test]
fn the_regex_classes_of_yard_match_ascii_characters_only() {
    // YARD 0.9.47 uses Ruby ASCII `\b`, `\S`, and `\w` in `ruby_parser.rb` and `dsl_handler_methods.rb`.
    let text = concat!(
        "#!\u{00A0}ruby\n",
        "module M\n",
        "  # @return\u{00E9}\n",
        "  prop :a\n",
        "  # Regular.\n",
        "  prop :b\n",
        "end\n",
    );
    assert_eq!(shapes(text), [doc("#", &["# @return\u{00E9}"]), plain("#", &["# Regular."])]);
}

#[test]
fn conditionals_detached_directives_and_dsl_blocks_receive_the_comments_that_yard_attaches() {
    // The kinds of these comments match runs of YARD 0.9.47.
    let text = concat!(
        // An `if` inside a method skips handlers, because `ClassConditionHandler` is `namespace_only`.
        "def m1\n",
        "  if cond\n",
        "    # inside method if\n",
        "    def inner; end\n",
        "  end\n",
        "end\n",
        "class C\n",
        "  if cond\n",
        "    # inside class if\n",
        "    def ok; end\n",
        "  end\n",
        "end\n",
        // A detached directive inside a `begin` or DSL block is plain (`visit_statement`).
        // YARD 0.9.47 flushes a trailing detached directive after `begin`'s last statement at outer scope.
        "begin\n",
        "  # @!method dmx\n",
        "  #   doc {Q}\n",
        "\n\n",
        "  foo(1)\n",
        "end\n",
        "begin\n\n",
        "  # @!method trailing_in_begin\n",
        "  #   doc\n",
        "end\n",
        "[1].each do |k|\n",
        "  # @!method dmy\n",
        "  #   doc {Q}\n",
        "\n\n",
        "  foo(2)\n",
        "end\n",
        // A DSL call with a receiver and no parentheses uses the first block parameter.
        "## d1\n",
        "x.each do |i|\n",
        "end\n",
        "## d2\n",
        "[1].each { |j| }\n",
        "## d3\n",
        "x.each() do |m|\n",
        "end\n",
        "## d4\n",
        "foo do |name|\n",
        "end\n",
    );
    assert_eq!(
        shapes(text),
        [
            plain("#", &["# inside method if"]),
            doc("#", &["# inside class if"]),
            plain("#", &["# @!method dmx", "#   doc {Q}"]),
            doc("#", &["# @!method trailing_in_begin", "#   doc"]),
            plain("#", &["# @!method dmy", "#   doc {Q}"]),
            doc("#", &["## d1"]),
            doc("#", &["## d2"]),
            plain("#", &["## d3"]),
            plain("#", &["## d4"]),
        ]
    );
}

/// Returns the first line of each comment that the attachment rules mark as a doc comment.
fn doc_lines(text: &str) -> Vec<usize> {
    comments_of("a.rb", text)
        .unwrap_or_default()
        .into_iter()
        .filter(|c| c.kind == CommentKind::Doc)
        .filter_map(|c| c.lines.first().map(|l| l.number.get()))
        .collect()
}

/// Returns `levels` copies of the lines `open`, a documented method, and `levels` copies of the lines `close`.
fn nested(open: &str, close: &str, levels: usize) -> String {
    format!("{}## doc\ndef f; end\n{}", open.repeat(levels), close.repeat(levels))
}

#[test]
fn deeply_nested_statements_return_and_attach_as_yard_does() {
    // YARD 0.9.47 registers `f` with its comment at 100 levels of `if`, `unless`, `elsif`, `class`, `module`, `def`,
    // `Struct.new` blocks and `private`.
    // It registers none in the other nests of the list below.
    // The same nest at 10,000 levels must return with the same answer.
    for levels in [100, 10_000] {
        for (name, open, close, documented) in [
            ("if", "if c\n", "end\n", true),
            ("unless", "unless c\n", "end\n", true),
            ("class", "class K\n", "end\n", true),
            ("module", "module M\n", "end\n", true),
            ("def", "def m\n", "end\n", true),
            ("struct", "S = Struct.new(:a) do\n", "end\n", true),
            ("begin", "begin\n", "end\n", false),
            ("do", "x.each do |i|\n", "end\n", false),
            ("brace", "x.each { |i|\n", "}\n", false),
            ("while", "while c\n", "end\n", false),
            ("case", "case c\nwhen 1\n", "end\n", false),
            ("rescue", "begin\nx\nrescue\n", "end\n", false),
        ] {
            let expected = if documented { vec![open.lines().count() * levels + 1] } else { vec![] };
            assert_eq!(doc_lines(&nested(open, close, levels)), expected, "{name} {levels}");
        }
        // In the tree of the parser, a chain of `elsif` nests, and each `elsif` is inside the one before it.
        let chain = format!("if c\n1\n{}else\n## doc\ndef f; end\nend\n", "elsif c\n2\n".repeat(levels));
        assert_eq!(doc_lines(&chain), [2 * levels + 4], "elsif {levels}");
        let decorated = format!("## doc\n{}def f; end\n", "private ".repeat(levels));
        assert_eq!(doc_lines(&decorated), [1], "decorator {levels}");
        let params = format!("## doc\nx.each do |{}a{}|\nend\n", "(".repeat(levels), ")".repeat(levels));
        assert_eq!(doc_lines(&params), [1], "parameters {levels}");
    }
}
