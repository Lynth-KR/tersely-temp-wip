// SPDX-License-Identifier: MIT
//! This module defines supported programming languages and lexical comment delimiters.
//! It also defines Tree-sitter grammar caches and fallback lexer specs.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::sync::OnceLock;

use tree_sitter::{Language as TreeSitterLanguage, Query};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LineCommentKind {
    SlashSlash,
    Hash,
    DashDash,
    /// This is the opener `<!--` of an HTML-like comment of JavaScript, which extends to the end of its line.
    /// Annex B of ECMAScript defines the HTML-like comments.
    /// `scan_html_comment` of tree-sitter-javascript 0.25.0 reads them.
    HtmlOpen,
    /// This is the opener `-->` of an HTML-like comment of JavaScript, which extends to the end of its line.
    HtmlClose,
}

impl LineCommentKind {
    #[must_use]
    pub(crate) const fn opener(self) -> &'static str {
        match self {
            Self::SlashSlash => "//",
            Self::Hash => "#",
            Self::DashDash => "--",
            Self::HtmlOpen => "<!--",
            Self::HtmlClose => "-->",
        }
    }

    /// Reports whether a custom doc marker can extend the opener of this line comment kind.
    /// ECMAScript accepts the HTML-like comments only in a script and not in a module.
    /// So no custom marker extends them.
    pub(super) const fn is_extensible(self) -> bool {
        match self {
            Self::SlashSlash | Self::Hash | Self::DashDash => true,
            Self::HtmlOpen | Self::HtmlClose => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlockCommentKind {
    /// This variant is a C-style `/* ... */` block comment, where Tersely strips a leading `*` margin from later lines.
    C,
    /// This variant is an HTML-style `<!-- ... -->` block comment.
    Html,
    /// This variant is a Julia `#= ... =#` block comment.
    Julia,
    /// This variant is a PowerShell `<# ... #>` block comment.
    PowerShell,
    /// This variant is a Ruby `=begin ... =end` embedded document comment.
    RubyEmbdoc,
    /// This variant is a Lua `--[=*[ ... ]=*]` long bracket comment with `equal_sign_count` `=` characters.
    LuaLong { equal_sign_count: usize },
    /// This variant is a CMake `#[=*[ ... ]=*]` bracket comment with `equal_sign_count` `=` characters.
    CMakeBracket { equal_sign_count: usize },
}

impl BlockCommentKind {
    const fn block_syntax(self) -> BlockSyntax {
        match self {
            Self::C => BlockSyntax::C,
            Self::Html => BlockSyntax::Html,
            Self::Julia => BlockSyntax::Julia,
            Self::PowerShell => BlockSyntax::PowerShell,
            Self::RubyEmbdoc => BlockSyntax::RubyEmbdoc,
            Self::LuaLong { .. } => BlockSyntax::LuaLong,
            Self::CMakeBracket { .. } => BlockSyntax::CMakeBracket,
        }
    }

    #[must_use]
    pub(crate) fn opener(self) -> Cow<'static, str> {
        match self {
            Self::LuaLong { equal_sign_count } if equal_sign_count > 0 => {
                Cow::Owned(format!("--[{}[", "=".repeat(equal_sign_count)))
            }
            Self::CMakeBracket { equal_sign_count } if equal_sign_count > 0 => {
                Cow::Owned(format!("#[{}[", "=".repeat(equal_sign_count)))
            }
            Self::C
            | Self::Html
            | Self::Julia
            | Self::PowerShell
            | Self::RubyEmbdoc
            | Self::LuaLong { .. }
            | Self::CMakeBracket { .. } => Cow::Borrowed(self.block_syntax().shortest_opener()),
        }
    }

    #[must_use]
    pub(crate) fn closer(self) -> Cow<'static, str> {
        match self {
            Self::LuaLong { equal_sign_count } | Self::CMakeBracket { equal_sign_count } if equal_sign_count > 0 => {
                Cow::Owned(format!("]{}]", "=".repeat(equal_sign_count)))
            }
            Self::C
            | Self::Html
            | Self::Julia
            | Self::PowerShell
            | Self::RubyEmbdoc
            | Self::LuaLong { .. }
            | Self::CMakeBracket { .. } => Cow::Borrowed(self.block_syntax().shortest_closer()),
        }
    }
}

/// This enum declares one lexical block-comment syntax in a language's comment delimiter table.
/// A syntax of Lua or CMake covers the comments of every count of `=` in their brackets.
/// Each such count is a distinct `BlockCommentKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BlockSyntax {
    C,
    Html,
    Julia,
    PowerShell,
    RubyEmbdoc,
    LuaLong,
    CMakeBracket,
}

/// Returns the number of `=` characters in a bracket opener starting with `prefix` followed by `=*` and `[`.
fn bracket_opener_equal_sign_count(text: &str, prefix: &str) -> Option<usize> {
    let rest = text.strip_prefix(prefix)?;
    let equal_sign_count = rest.bytes().take_while(|&byte| byte == b'=').count();
    rest.as_bytes().get(equal_sign_count).is_some_and(|&byte| byte == b'[').then_some(equal_sign_count)
}

/// Returns the number of `=` characters in a Lua `--[=*[` opener at the start of `text`.
pub(super) fn lua_long_bracket_equal_sign_count(text: &str) -> Option<usize> {
    bracket_opener_equal_sign_count(text, "--[")
}

/// Returns the number of `=` characters in a CMake `#[=*[` opener at the start of `text`.
/// The page "Bracket Comment" of cmake-language documents this opener.
fn cmake_bracket_equal_sign_count(text: &str) -> Option<usize> {
    bracket_opener_equal_sign_count(text, "#[")
}

impl BlockSyntax {
    /// Returns the block comment kind of this syntax whose delimiters are the shortest, without a `=` in a bracket.
    pub(super) const fn shortest_kind(self) -> BlockCommentKind {
        match self {
            Self::C => BlockCommentKind::C,
            Self::Html => BlockCommentKind::Html,
            Self::Julia => BlockCommentKind::Julia,
            Self::PowerShell => BlockCommentKind::PowerShell,
            Self::RubyEmbdoc => BlockCommentKind::RubyEmbdoc,
            Self::LuaLong => BlockCommentKind::LuaLong { equal_sign_count: 0 },
            Self::CMakeBracket => BlockCommentKind::CMakeBracket { equal_sign_count: 0 },
        }
    }

    pub(super) const fn shortest_opener(self) -> &'static str {
        match self {
            Self::C => "/*",
            Self::Html => "<!--",
            Self::Julia => "#=",
            Self::PowerShell => "<#",
            Self::RubyEmbdoc => "=begin",
            Self::LuaLong => "--[[",
            Self::CMakeBracket => "#[[",
        }
    }

    pub(super) const fn shortest_closer(self) -> &'static str {
        match self {
            Self::C => "*/",
            Self::Html => "-->",
            Self::Julia => "=#",
            Self::PowerShell => "#>",
            Self::RubyEmbdoc => "=end",
            Self::LuaLong | Self::CMakeBracket => "]]",
        }
    }

    /// Returns the block comment kind of `comment_text` when it starts with the opener of a comment of this syntax.
    pub(super) fn block_kind_of(self, comment_text: &str) -> Option<BlockCommentKind> {
        match self {
            Self::LuaLong => lua_long_bracket_equal_sign_count(comment_text)
                .map(|equal_sign_count| BlockCommentKind::LuaLong { equal_sign_count }),
            Self::CMakeBracket => cmake_bracket_equal_sign_count(comment_text)
                .map(|equal_sign_count| BlockCommentKind::CMakeBracket { equal_sign_count }),
            Self::C | Self::Html | Self::Julia | Self::PowerShell | Self::RubyEmbdoc => {
                comment_text.starts_with(self.shortest_opener()).then_some(self.shortest_kind())
            }
        }
    }

    /// Reports whether the fallback scanner reads the comments of this syntax.
    /// The scanner matches one opener and one closer anywhere on a line.
    /// Ruby reads `=begin` as a comment opener only at the start of a line.
    /// Lua and CMake count the `=` of their brackets.
    pub(super) const fn is_scannable(self) -> bool {
        match self {
            Self::C | Self::Html | Self::Julia | Self::PowerShell => true,
            Self::RubyEmbdoc | Self::LuaLong | Self::CMakeBracket => false,
        }
    }

    /// Reports whether a custom doc marker can extend the opener of `shortest_kind`.
    /// `unsupported_marker_reason` states why a marker extends no other opener.
    pub(super) const fn is_extensible(self) -> bool {
        match self {
            Self::C | Self::Html | Self::Julia | Self::PowerShell | Self::LuaLong | Self::CMakeBracket => true,
            Self::RubyEmbdoc => false,
        }
    }

    /// Returns an error message when `marker` targets an unsupported variant of this block syntax.
    pub(super) fn unsupported_marker_reason(self, marker: &str) -> Option<&'static str> {
        match self {
            Self::RubyEmbdoc if marker.starts_with("=begin") => {
                Some("Ruby `=begin` requires a line break or blank after `=begin`, so a marker cannot extend it")
            }
            Self::LuaLong
                if lua_long_bracket_equal_sign_count(marker).is_some_and(|equal_sign_count| equal_sign_count > 0) =>
            {
                Some(
                    "Lua long bracket comments with `=` signs (such as `--[=[`) are not supported as custom doc markers",
                )
            }
            Self::CMakeBracket
                if cmake_bracket_equal_sign_count(marker).is_some_and(|equal_sign_count| equal_sign_count > 0) =>
            {
                Some("CMake bracket comments with `=` signs (such as `#[=[`) are not supported as custom doc markers")
            }
            Self::C
            | Self::Html
            | Self::Julia
            | Self::PowerShell
            | Self::RubyEmbdoc
            | Self::LuaLong
            | Self::CMakeBracket => None,
        }
    }
}

/// This struct names a non-comment prefix that resembles a comment opener and must be rejected as a custom marker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ForbiddenMarkerPrefix {
    pub(super) prefix: &'static str,
    pub(super) reason: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CommentDelimiters {
    pub(super) line_kinds: &'static [LineCommentKind],
    pub(super) block_syntaxes: &'static [BlockSyntax],
    pub(super) forbidden_marker_prefixes: &'static [ForbiddenMarkerPrefix],
}

const C_STYLE_DELIMITERS: CommentDelimiters = CommentDelimiters {
    line_kinds: &[LineCommentKind::SlashSlash],
    block_syntaxes: &[BlockSyntax::C],
    forbidden_marker_prefixes: &[],
};
/// The JavaScript and TypeScript grammars emit each HTML-like comment of JavaScript as the extra node `html_comment`.
const JAVASCRIPT_DELIMITERS: CommentDelimiters = CommentDelimiters {
    line_kinds: &[LineCommentKind::SlashSlash, LineCommentKind::HtmlOpen, LineCommentKind::HtmlClose],
    block_syntaxes: &[BlockSyntax::C],
    forbidden_marker_prefixes: &[],
};
const SLASH_LINE_DELIMITERS: CommentDelimiters = CommentDelimiters {
    line_kinds: &[LineCommentKind::SlashSlash],
    block_syntaxes: &[],
    forbidden_marker_prefixes: &[],
};
const C_BLOCK_DELIMITERS: CommentDelimiters =
    CommentDelimiters { line_kinds: &[], block_syntaxes: &[BlockSyntax::C], forbidden_marker_prefixes: &[] };
const HASH_LINE_DELIMITERS: CommentDelimiters =
    CommentDelimiters { line_kinds: &[LineCommentKind::Hash], block_syntaxes: &[], forbidden_marker_prefixes: &[] };
const PHP_DELIMITERS: CommentDelimiters = CommentDelimiters {
    line_kinds: &[LineCommentKind::SlashSlash, LineCommentKind::Hash],
    block_syntaxes: &[BlockSyntax::C],
    forbidden_marker_prefixes: &[ForbiddenMarkerPrefix {
        prefix: "#[",
        reason: "PHP reads `#[` as an attribute, not a comment",
    }],
};
const RUBY_DELIMITERS: CommentDelimiters = CommentDelimiters {
    line_kinds: &[LineCommentKind::Hash],
    block_syntaxes: &[BlockSyntax::RubyEmbdoc],
    forbidden_marker_prefixes: &[],
};
const JULIA_DELIMITERS: CommentDelimiters = CommentDelimiters {
    line_kinds: &[LineCommentKind::Hash],
    block_syntaxes: &[BlockSyntax::Julia],
    forbidden_marker_prefixes: &[],
};
const CMAKE_DELIMITERS: CommentDelimiters = CommentDelimiters {
    line_kinds: &[LineCommentKind::Hash],
    block_syntaxes: &[BlockSyntax::CMakeBracket],
    forbidden_marker_prefixes: &[],
};
const LUA_DELIMITERS: CommentDelimiters = CommentDelimiters {
    line_kinds: &[LineCommentKind::DashDash],
    block_syntaxes: &[BlockSyntax::LuaLong],
    forbidden_marker_prefixes: &[],
};
const SQL_DELIMITERS: CommentDelimiters = CommentDelimiters {
    line_kinds: &[LineCommentKind::DashDash],
    block_syntaxes: &[BlockSyntax::C],
    forbidden_marker_prefixes: &[],
};
const POWERSHELL_DELIMITERS: CommentDelimiters = CommentDelimiters {
    line_kinds: &[LineCommentKind::Hash],
    block_syntaxes: &[BlockSyntax::PowerShell],
    forbidden_marker_prefixes: &[],
};
const SVELTE_DELIMITERS: CommentDelimiters =
    CommentDelimiters { line_kinds: &[], block_syntaxes: &[BlockSyntax::Html], forbidden_marker_prefixes: &[] };

/// This enum specifies whether the comment nodes of a Tree-sitter grammar are extras or non-extra nodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CommentNodePlacement {
    ExtraOnly,
    /// A comment node of these kinds can be a non-extra node, and each other comment node is an extra.
    ExtraOrInTreeKinds(&'static [&'static str]),
    InTree,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CommentNodeRules {
    /// These additional node kinds count as comments beyond kinds containing `"comment"`.
    pub(super) additional_node_kinds: &'static [&'static str],
    /// These node kinds contain `"comment"`, but the language does not read them as comments.
    pub(super) rejected_node_kinds: &'static [&'static str],
    pub(super) placement: CommentNodePlacement,
}

impl CommentNodeRules {
    pub(super) fn is_comment_kind(self, kind: &str) -> bool {
        (kind.contains("comment") && !self.rejected_node_kinds.contains(&kind))
            || self.additional_node_kinds.contains(&kind)
    }

    /// Reports whether a non-extra tree node of `kind`, which `is_comment_kind` accepts, is a comment in this grammar.
    pub(super) fn allows_in_tree(self, kind: &str) -> bool {
        match self.placement {
            CommentNodePlacement::ExtraOnly => false,
            CommentNodePlacement::ExtraOrInTreeKinds(node_kinds) => node_kinds.contains(&kind),
            CommentNodePlacement::InTree => true,
        }
    }
}

const STANDARD_NODE_RULES: CommentNodeRules = CommentNodeRules {
    additional_node_kinds: &[],
    rejected_node_kinds: &[],
    placement: CommentNodePlacement::ExtraOnly,
};
const IN_TREE_NODE_RULES: CommentNodeRules =
    CommentNodeRules { additional_node_kinds: &[], rejected_node_kinds: &[], placement: CommentNodePlacement::InTree };
/// `tree-sitter-cmake` 0.7.6 has no extras, so each of its comments is a node of the tree.
/// `bracket_comment_open`, `bracket_comment_content` and `bracket_comment_close` are the parts of a `bracket_comment`.
/// An unclosed bracket comment produces these parts in an `ERROR` node, without a `bracket_comment` around them.
/// So no part is a comment of its own.
const CMAKE_NODE_RULES: CommentNodeRules = CommentNodeRules {
    additional_node_kinds: &[],
    rejected_node_kinds: &["bracket_comment_open", "bracket_comment_content", "bracket_comment_close"],
    placement: CommentNodePlacement::InTree,
};
/// `tree-sitter-rust` emits outer doc comments as non-extra tree nodes.
const RUST_NODE_RULES: CommentNodeRules = CommentNodeRules {
    additional_node_kinds: &[],
    rejected_node_kinds: &[],
    placement: CommentNodePlacement::ExtraOrInTreeKinds(&["line_outer_doc_comment", "block_outer_doc_comment"]),
};
/// `tree-sitter-swift` emits a `/* */` comment right after a member of a type as a non-extra `multiline_comment` node.
const SWIFT_NODE_RULES: CommentNodeRules = CommentNodeRules {
    additional_node_kinds: &[],
    rejected_node_kinds: &[],
    placement: CommentNodePlacement::ExtraOrInTreeKinds(&["multiline_comment"]),
};
/// `tree-sitter-sequel` 0.3.13 emits SQL `/* ... */` block comments as the extra node `marginalia`.
const SQL_NODE_RULES: CommentNodeRules = CommentNodeRules {
    additional_node_kinds: &["marginalia"],
    rejected_node_kinds: &[],
    placement: CommentNodePlacement::ExtraOnly,
};

/// `tree-sitter-css` 0.25.0 emits a `//` line as the extra node `js_comment`.
/// CSS Syntax Module Level 3 defines only the comment `/* */`.
/// So a `//` line of CSS is not a comment.
const CSS_NODE_RULES: CommentNodeRules = CommentNodeRules {
    additional_node_kinds: &[],
    rejected_node_kinds: &["js_comment"],
    placement: CommentNodePlacement::ExtraOnly,
};

/// These are the lexical rules for fallback comment scanning in files without a tree-sitter grammar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ScannerSyntax {
    pub(super) delimiters: CommentDelimiters,
    pub(super) line_placement: LineCommentPlacement,
    pub(super) quotes: &'static str,
}

/// This enum specifies where on its line the marker of a line comment opens one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LineCommentPlacement {
    /// The marker opens a comment anywhere outside a pair of quotation marks.
    Anywhere,
    FirstColumn,
    /// The marker opens a comment as the first character after the blanks at the start of its line.
    AfterIndent,
}

/// git reads a line that starts with `#` as a comment.
/// A blank before `#` causes git to read the line as a pattern (gitignore).
/// The documentation of Docker says the same of `.dockerignore` ("in column 1").
/// Prettier reads `.prettierignore` with the package `ignore`, and its `checkPattern` uses the same rule.
pub(crate) const FIRST_COLUMN_HASH: ScannerSyntax =
    ScannerSyntax { delimiters: HASH_LINE_DELIMITERS, line_placement: LineCommentPlacement::FirstColumn, quotes: "" };
/// vsce trims each line of `.vscodeignore` before it discards the lines that start with `#` (`package.ts`).
/// `headers-parser` of Netlify does the same with `_headers` (`line_parser.ts`).
pub(crate) const INDENTED_HASH: ScannerSyntax =
    ScannerSyntax { delimiters: HASH_LINE_DELIMITERS, line_placement: LineCommentPlacement::AfterIndent, quotes: "" };
pub(crate) const JSONC: ScannerSyntax =
    ScannerSyntax { delimiters: C_STYLE_DELIMITERS, line_placement: LineCommentPlacement::Anywhere, quotes: "\"" };

fn build_comment_query(rules: CommentNodeRules, tree_sitter_language: &TreeSitterLanguage) -> Option<Query> {
    // The grammar of Lua has two ids for the node kind `comment_content`, and the set retains one pattern for both.
    let mut patterns = BTreeSet::new();
    for index in 0..tree_sitter_language.node_kind_count() {
        let Ok(id) = u16::try_from(index) else {
            break;
        };
        // `Query::new` rejects a pattern for a hidden node kind, and then the language receives no query.
        if !tree_sitter_language.node_kind_is_visible(id) {
            continue;
        }
        if let Some(kind) = tree_sitter_language.node_kind_for_id(id)
            && rules.is_comment_kind(kind)
        {
            // `serde_json` encloses an anonymous kind in quotation marks and escapes a `"` or a `\` in it.
            // If even one pattern is invalid, `Query::new` below rejects the whole source.
            let node_pattern = if tree_sitter_language.node_kind_is_named(id) {
                format!("({kind})")
            } else {
                serde_json::to_string(kind).ok()?
            };
            patterns.insert(format!("{node_pattern} @comment"));
        }
    }
    if patterns.is_empty() {
        return None;
    }
    let source = patterns.into_iter().collect::<Vec<_>>().join("\n");
    Query::new(tree_sitter_language, &source).ok()
}

pub(super) struct CompiledGrammar {
    pub(super) language: TreeSitterLanguage,
    pub(super) query: Option<Query>,
}

/// This struct is one row of `grammars!`.
/// It contains the facts of a grammar, which each file in the language shares.
/// An identifier of VS Code can name two grammars, and two identifiers can share one.
/// So these facts are not in `KINDS`.
pub(crate) struct Grammar {
    tree_sitter_language: fn() -> TreeSitterLanguage,
    pub(super) delimiters: CommentDelimiters,
    pub(super) node_rules: CommentNodeRules,
    /// `compiled_grammar_of` builds the grammar of tree-sitter and its query of comments once, at their first use.
    compilation: OnceLock<CompiledGrammar>,
}

const fn grammar(
    tree_sitter_language: fn() -> TreeSitterLanguage,
    delimiters: CommentDelimiters,
    node_rules: CommentNodeRules,
) -> Grammar {
    Grammar { tree_sitter_language, delimiters, node_rules, compilation: OnceLock::new() }
}

/// This macro defines `pub(crate) enum Language`, with one variant for each row, and `Language::grammar`.
/// So a search for `enum Language` finds this macro, and the rows of the variants follow it in `grammars!`.
/// A new grammar needs one row and nothing else here, and the compiler rejects a variant without a row.
macro_rules! grammars {
    ($($(#[$meta:meta])* $variant:ident => $row:expr,)*) => {
        /// This is a programming language whose comments Tersely reads through a tree-sitter grammar.
        /// The macro `grammars!` defines it, with the facts of each variant in the row of the variant.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum Language {
            $($(#[$meta])* $variant,)*
        }

        impl Language {
            #[must_use]
            pub(crate) fn grammar(self) -> &'static Grammar {
                match self {
                    $(Self::$variant => {
                        static ROW: Grammar = $row;
                        &ROW
                    })*
                }
            }
        }
    };
}

impl Language {
    #[must_use]
    pub(super) fn comment_delimiters(self) -> &'static CommentDelimiters {
        &self.grammar().delimiters
    }

    #[must_use]
    pub(super) fn comment_node_rules(self) -> CommentNodeRules {
        self.grammar().node_rules
    }
}

grammars! {
    Rust => grammar(|| tree_sitter_rust::LANGUAGE.into(), C_STYLE_DELIMITERS, RUST_NODE_RULES),
    C => grammar(|| tree_sitter_c::LANGUAGE.into(), C_STYLE_DELIMITERS, STANDARD_NODE_RULES),
    Cpp => grammar(|| tree_sitter_cpp::LANGUAGE.into(), C_STYLE_DELIMITERS, STANDARD_NODE_RULES),
    ObjectiveC => grammar(|| tree_sitter_objc::LANGUAGE.into(), C_STYLE_DELIMITERS, STANDARD_NODE_RULES),
    Go => grammar(|| tree_sitter_go::LANGUAGE.into(), C_STYLE_DELIMITERS, STANDARD_NODE_RULES),
    JavaScript => grammar(|| tree_sitter_javascript::LANGUAGE.into(), JAVASCRIPT_DELIMITERS, STANDARD_NODE_RULES),
    TypeScript => grammar(|| tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(), JAVASCRIPT_DELIMITERS, STANDARD_NODE_RULES),
    Tsx => grammar(|| tree_sitter_typescript::LANGUAGE_TSX.into(), JAVASCRIPT_DELIMITERS, STANDARD_NODE_RULES),
    Java => grammar(|| tree_sitter_java::LANGUAGE.into(), C_STYLE_DELIMITERS, STANDARD_NODE_RULES),
    Kotlin => grammar(|| tree_sitter_kotlin::LANGUAGE.into(), C_STYLE_DELIMITERS, STANDARD_NODE_RULES),
    CSharp => grammar(|| tree_sitter_c_sharp::LANGUAGE.into(), C_STYLE_DELIMITERS, STANDARD_NODE_RULES),
    Swift => grammar(|| tree_sitter_swift::LANGUAGE.into(), C_STYLE_DELIMITERS, SWIFT_NODE_RULES),
    Scala => grammar(|| tree_sitter_scala::LANGUAGE.into(), C_STYLE_DELIMITERS, STANDARD_NODE_RULES),
    Dart => grammar(|| tree_sitter_dart::LANGUAGE.into(), C_STYLE_DELIMITERS, STANDARD_NODE_RULES),
    Zig => grammar(|| tree_sitter_zig::LANGUAGE.into(), SLASH_LINE_DELIMITERS, STANDARD_NODE_RULES),
    Bash => grammar(|| tree_sitter_bash::LANGUAGE.into(), HASH_LINE_DELIMITERS, STANDARD_NODE_RULES),
    // `tree-sitter-zsh` 0.64.3 produces a comment between statements as a statement, which is not an extra.
    Zsh => grammar(|| tree_sitter_zsh::LANGUAGE.into(), HASH_LINE_DELIMITERS, IN_TREE_NODE_RULES),
    Julia => grammar(|| tree_sitter_julia::LANGUAGE.into(), JULIA_DELIMITERS, STANDARD_NODE_RULES),
    CMake => grammar(|| tree_sitter_cmake::LANGUAGE.into(), CMAKE_DELIMITERS, CMAKE_NODE_RULES),
    Dockerfile => grammar(tree_sitter_dockerfile_updated::language, HASH_LINE_DELIMITERS, STANDARD_NODE_RULES),
    PowerShell => grammar(|| tree_sitter_powershell::LANGUAGE.into(), POWERSHELL_DELIMITERS, STANDARD_NODE_RULES),
    Yaml => grammar(|| tree_sitter_yaml::LANGUAGE.into(), HASH_LINE_DELIMITERS, STANDARD_NODE_RULES),
    Toml => grammar(|| tree_sitter_toml_ng::LANGUAGE.into(), HASH_LINE_DELIMITERS, STANDARD_NODE_RULES),
    Ruby => grammar(|| tree_sitter_ruby::LANGUAGE.into(), RUBY_DELIMITERS, STANDARD_NODE_RULES),
    Lua => grammar(|| tree_sitter_lua::LANGUAGE.into(), LUA_DELIMITERS, STANDARD_NODE_RULES),
    /// This is the grammar of PHP with its text: the bytes outside `<?php` and `?>` are text and not code.
    Php => grammar(|| tree_sitter_php::LANGUAGE_PHP.into(), PHP_DELIMITERS, STANDARD_NODE_RULES),
    Sql => grammar(|| tree_sitter_sequel::LANGUAGE.into(), SQL_DELIMITERS, SQL_NODE_RULES),
    Css => grammar(|| tree_sitter_css::LANGUAGE.into(), C_BLOCK_DELIMITERS, CSS_NODE_RULES),
    Scss => grammar(tree_sitter_scss::language, C_STYLE_DELIMITERS, STANDARD_NODE_RULES),
    Python => grammar(|| tree_sitter_python::LANGUAGE.into(), HASH_LINE_DELIMITERS, STANDARD_NODE_RULES),
    /// A component of Svelte contains JavaScript or TypeScript, CSS and HTML.
    /// Each comment receives the kind of the part that contains it.
    Svelte => grammar(|| tree_sitter_svelte_ng::LANGUAGE.into(), SVELTE_DELIMITERS, STANDARD_NODE_RULES),
}

pub(super) fn compiled_grammar_of(language: Language) -> &'static CompiledGrammar {
    let grammar = language.grammar();
    grammar.compilation.get_or_init(|| {
        let tree_sitter_language = (grammar.tree_sitter_language)();
        let query = build_comment_query(grammar.node_rules, &tree_sitter_language);
        CompiledGrammar { language: tree_sitter_language, query }
    })
}
