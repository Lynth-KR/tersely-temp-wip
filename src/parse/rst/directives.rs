// SPDX-License-Identifier: MIT AND BSD-2-Clause
//! This module defines the directive signatures and ports the directive block split of `parsers/rst/states.py`.
//!
//! docutils calls the class of a directive with its arguments, options and content, and the class produces nodes.
//! `parse_directive_block` splits the block by what the class declares.
//! That is `required_arguments`, `optional_arguments`, `final_argument_whitespace`, `has_content` and whether
//! `option_spec` contains an option.
//! The reader retains these, and it records for each directive what the parts become (`prose.md`).
//! The signatures are those of docutils 0.23.1 and of the classes that Sphinx 9.2.0 registers in their place.

use super::inliner::{self, Text};
use super::statemachine::StringList;
use super::statemachine::{Machine, Node};
use super::states::{FieldMode, ListExtra, nested_scope};
use crate::parse::ir::blocks::{Block, Skip};
use crate::parse::ir::map::Scope;
use crate::parse::pytext::{Line, char_len, is_blank, is_space, strip};

/// This enum says what the argument of a directive becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Argument {
    /// The argument is a name, a path or an expression, so it produces no block.
    Markup,
    /// The argument is text, with the scope.
    Prose(Scope),
    /// For `versionadded` and its kin, the first word is the version, and the rest is text.
    Version,
    /// For `rubric`, the text is a heading whose level the option `heading-level` can specify.
    Rubric,
}

/// This enum says what the content of a directive becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Content {
    /// The content is a body, which the machine reads in the scope of the place.
    Body,
    /// The content is a body that the machine reads in the scope of the place, and Sphinx parses it with titles.
    /// That applies to an object description of a domain.
    /// The place is `ObjectDescription.run` (`sphinx/directives/__init__.py`, line 288).
    /// It applies to `py:module` (`PyModule.run`, `sphinx/domains/python/__init__.py`, line 505) and to `only`
    /// (`Only.run`, `sphinx/directives/other.py`, line 320).
    /// It applies to `ifconfig` too (`IfConfig.run`, `sphinx/ext/ifconfig.py`, line 51).
    Titled,
    /// The content is a block quote with its attribution (`epigraph`, `highlights` and `pull-quote`).
    BlockQuote,
    /// The content is the lines of a line block (`line-block`).
    LineBlock,
    /// The content is code, so it produces no block and has no line to measure.
    Code,
    /// The content is a table (`table`, `list-table` and `csv-table`), which produces no prose.
    Table,
    /// The content is a list of names or empty, so it is not prose.
    Nothing,
    /// The content is a body with the info fields of a domain.
    /// The object descriptions of the domain `py` and the functions of the domains `c` and `js` have such a body.
    /// The directives of autodoc have one too.
    Fields(FieldMode),
    /// The content is a caption and a legend (`figure`).
    Figure,
    /// The content is the text of a substitution (`replace`), which is a body inside a substitution definition and
    /// markup elsewhere.
    Replace,
}

/// This enum specifies how docutils and Sphinx read the value of an option that contains text.
#[derive(Clone, Copy, Debug)]
pub(super) enum OptionSyntax {
    /// `parse_inline` reads the markup of the value.
    InlineMarkup,
    /// The value becomes an attribute or a `Text` node as written.
    Literal,
}

/// This struct is an option of a directive whose value contains text for readers.
#[derive(Clone, Copy, Debug)]
pub(super) struct TextOption {
    pub(super) name: &'static str,
    pub(super) scope: Scope,
    pub(super) syntax: OptionSyntax,
}

/// This struct stores what the reader retains of the class of a directive.
#[expect(clippy::struct_excessive_bools, reason = "the fields are the flags that the class of a directive declares")]
#[derive(Clone, Copy, Debug)]
pub(super) struct Directive {
    pub(super) required_arguments: usize,
    pub(super) optional_arguments: usize,
    pub(super) final_argument_whitespace: bool,
    #[expect(
        dead_code,
        reason = "the table states each flag of a directive class of docutils, and `content` decides the reading"
    )]
    pub(super) has_content: bool,
    /// This flag is true when `option_spec` has an option, so the lines before the first blank line contain options.
    pub(super) has_options: bool,
    pub(super) argument: Argument,
    pub(super) content: Content,
    pub(super) text_options: &'static [TextOption],
    /// This flag is true when the class of the directive returns a `pending` node.
    pub(super) is_pending: bool,
    /// This flag is true when docutils allows every node of the class before the bibliographic fields
    /// (`PreBibliographic` in `docutils/nodes.py`).
    /// It is also true when the class produces no node.
    /// A field list after such a directive is still the first field list of the file.
    pub(super) is_prebibliographic: bool,
}

#[expect(clippy::too_many_arguments, reason = "the table of directives states each field of a signature")]
const fn signature(
    required_arguments: usize,
    optional_arguments: usize,
    final_argument_whitespace: bool,
    has_content: bool,
    has_options: bool,
    argument: Argument,
    content: Content,
    text_options: &'static [TextOption],
) -> Directive {
    Directive {
        required_arguments,
        optional_arguments,
        final_argument_whitespace,
        has_content,
        has_options,
        argument,
        content,
        text_options,
        is_pending: false,
        is_prebibliographic: false,
    }
}

/// Returns `directive` for a class that produces no node, or only nodes of `PreBibliographic`.
/// Those are `raw`, `meta`, the invisible `index`, `replace` and the directives that only set a value of the document.
const fn mark_prebibliographic(directive: Directive) -> Directive {
    Directive { is_prebibliographic: true, ..directive }
}

/// Returns `directive` for a class that returns a `pending` node.
/// A `pending` node is `Invisible`, which is `PreBibliographic` too.
const fn mark_pending(directive: Directive) -> Directive {
    Directive { is_pending: true, is_prebibliographic: true, ..directive }
}

const H1: Scope = Scope::Heading(1);
// A caption is a visible text, and `alt` describes the image for readers that cannot see it.
// Both are `AltText`, the scope of a caption.
const ALT_TEXT: TextOption = TextOption { name: "alt", scope: Scope::AltText, syntax: OptionSyntax::Literal };
const PARSED_CAPTION: TextOption =
    TextOption { name: "caption", scope: Scope::AltText, syntax: OptionSyntax::InlineMarkup };
const SUBTITLE: &[TextOption] =
    &[TextOption { name: "subtitle", scope: Scope::Heading(2), syntax: OptionSyntax::InlineMarkup }];
const ALT: &[TextOption] = &[ALT_TEXT];
const CAPTION: &[TextOption] = &[PARSED_CAPTION];
const ALT_CAPTION: &[TextOption] = &[ALT_TEXT, PARSED_CAPTION];
/// This is the `caption` of a `toctree`, which `resolve_toctree` of Sphinx 9.2.0 writes as `nodes.Text(caption)`.
/// `autosummary` passes its caption to a `toctree`.
const TOCTREE_CAPTION: &[TextOption] =
    &[TextOption { name: "caption", scope: Scope::AltText, syntax: OptionSyntax::Literal }];

#[expect(clippy::match_same_arms, reason = "the table lists the directives in the order of the rows of `prose.md`")]
#[expect(clippy::too_many_lines, reason = "the table lists the directives in the order of the rows of `prose.md`")]
/// Returns the signature of the directive `name`, or `None` for a directive that the table does not name.
/// `directives.directive` of `docutils/parsers/rst/directives/__init__.py` lower-cases the name before it finds the
/// directive.
/// The names are those of `languages/en.py` and the registry of docutils, and of the directives that Sphinx adds.
pub(super) fn lookup(name: &str) -> Option<Directive> {
    use Argument as A;
    use Content as C;
    let lower_name = name.to_lowercase();
    Some(match lower_name.as_str() {
        // `docutils/parsers/rst/directives/admonitions.py` defines the admonitions of docutils.
        // Sphinx defines `seealso` and `todo`.
        "attention" | "caution" | "danger" | "error" | "hint" | "important" | "note" | "tip" | "warning"
        | "seealso" | "todo" => signature(0, 0, true, true, true, A::Markup, C::Body, &[]),
        "admonition" | "topic" => signature(1, 0, true, true, true, A::Prose(H1), C::Body, &[]),
        "sidebar" => signature(0, 1, true, true, true, A::Prose(H1), C::Body, SUBTITLE),
        "contents" => mark_pending(signature(0, 1, true, false, true, A::Prose(H1), C::Nothing, &[])),
        "rubric" => signature(1, 0, true, false, true, A::Rubric, C::Nothing, &[]),
        "epigraph" | "highlights" | "pull-quote" => signature(0, 0, false, true, false, A::Markup, C::BlockQuote, &[]),
        "compound" => signature(0, 0, false, true, true, A::Markup, C::Body, &[]),
        "header" | "footer" => signature(0, 0, false, true, false, A::Markup, C::Body, &[]),
        "container" => signature(0, 1, true, true, true, A::Markup, C::Body, &[]),
        "rst-class" | "cssclass" => mark_pending(signature(1, 0, true, true, false, A::Markup, C::Body, &[])),
        "figure" => signature(1, 0, true, true, true, A::Markup, C::Figure, ALT),
        "image" => signature(1, 0, true, false, true, A::Markup, C::Nothing, ALT),
        "line-block" => signature(0, 0, false, true, true, A::Markup, C::LineBlock, &[]),
        "table" | "list-table" | "csv-table" => {
            signature(0, 1, true, true, true, A::Prose(Scope::AltText), C::Table, &[])
        }
        "code" => signature(0, 1, false, true, true, A::Markup, C::Code, &[]),
        "math" => signature(0, 1, true, true, true, A::Markup, C::Code, &[]),
        "raw" => mark_prebibliographic(signature(1, 0, true, true, true, A::Markup, C::Code, &[])),
        "parsed-literal" => signature(0, 0, false, true, true, A::Markup, C::Code, &[]),
        "code-block" | "sourcecode" => signature(0, 1, false, true, true, A::Markup, C::Code, CAPTION),
        "literalinclude" => signature(1, 0, true, false, true, A::Markup, C::Nothing, CAPTION),
        "testcode" | "doctest" | "testoutput" | "testsetup" | "testcleanup" => {
            signature(0, 1, true, true, true, A::Markup, C::Code, &[])
        }
        "productionlist" => signature(1, 0, true, false, false, A::Markup, C::Nothing, &[]),
        // `Graphviz` and `GraphvizSimple` in `sphinx/ext/graphviz.py` (Sphinx 9.2.0) accept `alt` and `caption`.
        "graphviz" => signature(0, 1, false, true, true, A::Markup, C::Code, ALT_CAPTION),
        "graph" | "digraph" => signature(1, 0, false, true, true, A::Markup, C::Code, ALT_CAPTION),
        // `InheritanceDiagram` in `sphinx/ext/inheritance_diagram.py` accepts the class names as its argument.
        "inheritance-diagram" => signature(1, 0, true, false, true, A::Markup, C::Nothing, CAPTION),
        "toctree" => signature(0, 0, false, true, true, A::Markup, C::Nothing, TOCTREE_CAPTION),
        "versionadded" | "versionchanged" | "deprecated" | "versionremoved" | "version-added" | "version-changed"
        | "version-deprecated" | "version-removed" => signature(1, 1, true, true, false, A::Version, C::Body, &[]),
        "centered" => signature(1, 0, true, false, false, A::Prose(Scope::Paragraph), C::Nothing, &[]),
        "hlist" => signature(0, 0, false, true, true, A::Markup, C::Body, &[]),
        "acks" => signature(0, 0, false, true, false, A::Markup, C::Body, &[]),
        "glossary" | "std:glossary" => signature(0, 0, false, true, true, A::Markup, C::Body, &[]),
        "only" | "ifconfig" => signature(1, 0, true, true, false, A::Markup, C::Titled, &[]),
        // `py:module` is not an object description, and its content has no info fields.
        "module" | "py:module" => signature(1, 0, false, true, true, A::Markup, C::Titled, &[]),
        "replace" => mark_prebibliographic(signature(0, 0, false, true, false, A::Markup, C::Replace, &[])),
        // `AutodocDirective` in `sphinx/ext/autodoc/_directive.py` (Sphinx 9.2.0) accepts any option.
        // It accepts one argument that can contain whitespace.
        // It also accepts a content that autodoc adds to the docstring of the object.
        // The names are those of the documenters that `sphinx/ext/autodoc/__init__.py` registers.
        // A docstring is a content with titles and the info fields of the Python domain.
        "automodule" | "autoclass" | "autoexception" | "autofunction" | "autodecorator" | "autodata" | "automethod"
        | "autoattribute" | "autoproperty" => {
            signature(1, 0, true, true, true, A::Markup, C::Fields(FieldMode::Info), &[])
        }
        // This arm matches the object descriptions of the Python domain, with or without the name of the domain.
        // A name with no domain is a name of the Python domain, because the default domain of Sphinx is `py`.
        "function" | "class" | "method" | "attribute" | "data" | "exception" | "decorator" | "property" | "type"
        | "py:function" | "py:class" | "py:method" | "py:attribute" | "py:data" | "py:exception" | "py:decorator"
        | "py:property" | "py:type" | "py:classmethod" | "py:staticmethod" | "py:decoratormethod" | "classmethod"
        | "staticmethod" | "decoratormethod" => {
            signature(1, 0, true, true, true, A::Markup, C::Fields(FieldMode::Info), &[])
        }
        // These directives use `doc_field_types` of `CFunctionObject` and `CMacroObject`.
        // Those classes are in `sphinx/domains/c/__init__.py` (Sphinx 9.2.0).
        "c:function" | "c:macro" => signature(1, 0, true, true, true, A::Markup, C::Fields(FieldMode::InfoC), &[]),
        // `js:function`, `js:method` and `js:class` use `doc_field_types` of `JSCallable`
        // (`sphinx/domains/javascript.py`).
        "js:function" | "js:method" | "js:class" => {
            signature(1, 0, true, true, true, A::Markup, C::Fields(FieldMode::InfoJs), &[])
        }
        // The object descriptions of the other domains share the signature of the Python ones, and they have no info
        // fields.
        "describe"
        | "object"
        | "option"
        | "cmdoption"
        | "envvar"
        | "confval"
        | "std:cmdoption"
        | "std:confval"
        | "std:envvar"
        | "std:option"
        | "rst:directive"
        | "rst:directive:option"
        | "rst:role"
        | "c:alias"
        | "c:enum"
        | "c:enumerator"
        | "c:member"
        | "c:struct"
        | "c:type"
        | "c:union"
        | "c:var"
        | "cpp:alias"
        | "cpp:class"
        | "cpp:concept"
        | "cpp:enum"
        | "cpp:enum-class"
        | "cpp:enum-struct"
        | "cpp:enumerator"
        | "cpp:function"
        | "cpp:member"
        | "cpp:struct"
        | "cpp:type"
        | "cpp:union"
        | "cpp:var"
        | "js:attribute"
        | "js:data" => signature(1, 0, true, true, true, A::Markup, C::Titled, &[]),
        // The `caption` of `autosummary` is the caption of its hidden `toctree`.
        "autosummary" => signature(0, 0, false, true, true, A::Markup, C::Nothing, TOCTREE_CAPTION),
        // For the directives of the last row of the table in `prose.md`, no part is prose.
        "index" => mark_prebibliographic(signature(1, 0, true, false, true, A::Markup, C::Nothing, &[])),
        "include" | "unicode" => signature(1, 0, true, false, true, A::Markup, C::Nothing, &[]),
        "todolist" => signature(0, 0, false, false, false, A::Markup, C::Nothing, &[]),
        "meta" | "role" => mark_prebibliographic(signature(0, 0, false, true, false, A::Markup, C::Nothing, &[])),
        "date" => signature(0, 0, false, true, false, A::Markup, C::Nothing, &[]),
        "default-role" => mark_prebibliographic(signature(0, 1, false, false, false, A::Markup, C::Nothing, &[])),
        "sectnum" | "section-numbering" | "target-notes" => {
            mark_pending(signature(0, 0, false, false, true, A::Markup, C::Nothing, &[]))
        }
        "title" | "sectionauthor" | "codeauthor" | "moduleauthor" => {
            mark_prebibliographic(signature(1, 0, true, false, false, A::Markup, C::Nothing, &[]))
        }
        "tabularcolumns" => signature(1, 0, true, false, false, A::Markup, C::Nothing, &[]),
        "highlight" => signature(1, 0, false, false, true, A::Markup, C::Nothing, &[]),
        "default-domain" => mark_prebibliographic(signature(1, 0, false, false, false, A::Markup, C::Nothing, &[])),
        _ => return None,
    })
}

/// This struct is what `parse_directive_block` finds in the block of a directive.
pub(super) struct DirectiveBlock {
    pub(super) arguments: StringList,
    /// This vector stores the values of the options, in order.
    pub(super) options: Vec<(String, String)>,
    pub(super) content: StringList,
    pub(super) content_offset: i64,
    /// This vector stores the blocks of the options that contain words.
    /// The reader adds them after the arguments, so the blocks stay in the order of the source.
    pub(super) option_blocks: Vec<Block>,
}

/// This struct is what `parse_directive_options` separates from the leading argument block.
struct OptionSplit {
    options: Vec<(String, String)>,
    arguments: StringList,
    option_blocks: Vec<Block>,
}

impl Machine<'_> {
    /// Ports `Body.parse_directive_block` (`parsers/rst/states.py`, line 2303).
    /// It splits the lines of a directive into the lines of its arguments, its options and its content.
    /// If the arguments, the options or the content do not fit the signature, docutils raises `MarkupError` and then
    /// does not run the directive.
    /// The reader retains the split and continues, because an invalid directive retains the kinds of a valid one.
    pub(super) fn parse_directive_block(
        &mut self,
        mut indented: StringList,
        mut line_offset: i64,
        directive: &Directive,
    ) -> DirectiveBlock {
        if indented.data.first().is_some_and(|line| is_blank(&line.text)) {
            indented.trim_start(1);
            line_offset += 1;
        }
        while indented.data.last().is_some_and(|line| is_blank(&line.text)) {
            indented.trim_end(1);
        }
        let accepts_arguments = directive.required_arguments > 0 || directive.optional_arguments > 0;
        let mut split = 0;
        let (mut arg_block, mut content, mut content_offset);
        if !indented.is_empty() && (accepts_arguments || directive.has_options) {
            // The arguments and the options fill the lines before the first blank line.
            split = indented.data.iter().position(|line| is_blank(&line.text)).unwrap_or(indented.len());
            arg_block = indented.slice(0, split);
            content = indented.slice_from(split + 1);
            content_offset = line_offset + i64::try_from(split + 1).unwrap_or(0);
        } else {
            content = indented.clone();
            content_offset = line_offset;
            arg_block = StringList::default();
        }
        let mut options = Vec::new();
        let mut option_blocks = Vec::new();
        if directive.has_options {
            OptionSplit { options, arguments: arg_block, option_blocks } =
                self.parse_directive_options(directive, arg_block);
        }
        if !arg_block.is_empty() && !accepts_arguments {
            // If a directive accepts no arguments, it treats the text before the first blank line as content.
            // That text does not include the options.
            let mut combined_lines = arg_block.data.clone();
            combined_lines.extend(indented.slice_from(split).data);
            content = StringList::new(combined_lines);
            content_offset = line_offset;
            arg_block = StringList::default();
        }
        while content.data.first().is_some_and(|line| is_blank(&line.text)) {
            content.trim_start(1);
            content_offset += 1;
        }
        DirectiveBlock { arguments: arg_block, options, content, content_offset, option_blocks }
    }

    /// Ports `Body.parse_directive_options` (`parsers/rst/states.py`, line 2349) and `Body.parse_extension_options`.
    /// The lines from the first field marker on are the options, which a machine in the state `ExtensionOptions` reads.
    /// docutils checks the options against `option_spec` and raises `MarkupError` for an unknown one.
    /// The reader does not emulate that check.
    fn parse_directive_options(&mut self, directive: &Directive, arg_block: StringList) -> OptionSplit {
        let Some(option_start) = arg_block
            .data
            .iter()
            .position(|line| super::states::PATTERNS.field_marker.is_match(&line.text).unwrap_or(false))
        else {
            return OptionSplit { options: Vec::new(), arguments: arg_block, option_blocks: Vec::new() };
        };
        let opt_block = arg_block.slice_from(option_start);
        let first_block_index = self.memo.output.blocks.len();
        let list_parse = self.nested_list_parse(
            opt_block,
            0,
            Node::Other,
            super::states::State::ExtensionOptions,
            true,
            ListExtra { options: directive.text_options, field_mode: Some(FieldMode::Plain), ..ListExtra::default() },
        );
        let option_blocks = self.memo.output.blocks.split_off(first_block_index);
        OptionSplit { options: list_parse.values, arguments: arg_block.slice(0, option_start), option_blocks }
    }

    /// Emulates what `directive` produces from `block`, in the way that `prose.md` specifies for each part.
    /// It replaces the `run` method of the class of the directive, which produces nodes.
    pub(super) fn run_directive_parts(&mut self, directive: &Directive, block: DirectiveBlock) {
        self.emit_directive_arguments(directive, &block);
        self.memo.output.blocks.extend(block.option_blocks);
        let DirectiveBlock { content, content_offset, .. } = block;
        match directive.content {
            Content::Body => {
                self.nested_parse(content, content_offset, self.scope, Node::Other);
            }
            Content::Replace => {
                if self.current_state == super::states::State::SubstitutionDef {
                    // The text is a part of a substitution definition, which is `Invisible`.
                    let allows_metadata = self.memo.allows_metadata;
                    self.nested_parse(content, content_offset, self.scope, Node::Other);
                    self.memo.allows_metadata = allows_metadata;
                }
            }
            Content::Titled => {
                self.nested_parse_titled(content, content_offset, FieldMode::Plain);
            }
            Content::Fields(field_mode) => {
                // The object descriptions of a domain parse with titles too, and read their info fields.
                self.nested_parse_titled(content, content_offset, field_mode);
            }
            Content::BlockQuote => {
                self.block_quote(content, content_offset);
            }
            Content::Figure => {
                let nested = self.nested_parse(content, content_offset, self.scope, Node::Other);
                // The first paragraph of the content is the caption of the figure, and the rest is its legend.
                // `Figure.run` skips the targets and the pending nodes before that paragraph.
                // `directives/images.py` contains that skip at line 166.
                if let Some(caption_index) = nested.caption {
                    self.memo.output.blocks[caption_index].scope = nested_scope(self.scope, Scope::AltText);
                }
            }
            Content::LineBlock => {
                let default_role = self.memo.default_role.clone();
                // `LineBlock.run` in `directives/body.py` produces one line from each content line, blank or not.
                let lines = content
                    .data
                    .iter()
                    .map(|line| inliner::parse(&Text::join(std::slice::from_ref(&line.strip())), &default_role))
                    .collect();
                self.emit_line_block(lines);
            }
            Content::Code => self.skip_code(&content),
            Content::Table => self.skip_lines(&content, Skip::Table),
            Content::Nothing => {}
        }
        // `Figure.run` skips the nodes that a transform of docutils resolves, such as the node of `class`.
        if directive.is_pending {
            self.note_invisible();
        } else {
            self.note_node(None, !directive.is_prebibliographic);
        }
    }

    /// Emits the arguments of `directive` as `directive.argument` specifies, in the way of `parse_directive_arguments`.
    /// docutils splits the text of the arguments at whitespace.
    /// When the directive permits whitespace in the last argument, that argument accepts the rest of the text.
    fn emit_directive_arguments(&mut self, directive: &Directive, block: &DirectiveBlock) {
        if block.arguments.is_empty() || (directive.required_arguments == 0 && directive.optional_arguments == 0) {
            return;
        }
        let text = Text::join(&block.arguments.data);
        let max_arguments = directive.required_arguments + directive.optional_arguments;
        let words = split_ranges(
            &text.s,
            if directive.final_argument_whitespace { Some(max_arguments.saturating_sub(1)) } else { None },
        );
        match directive.argument {
            Argument::Markup => {}
            Argument::Prose(scope) => {
                if let Some(range) = words.first() {
                    self.emit_text(scope, &text.slice(range.start, text.s.len()));
                }
            }
            Argument::Version => {
                if let Some(range) = words.get(1) {
                    let scope = self.scope;
                    self.emit_text(scope, &text.slice(range.start, text.s.len()));
                }
            }
            Argument::Rubric => {
                let level = block
                    .options
                    .iter()
                    .find(|(name, _)| name == "heading-level")
                    .and_then(|(_, value)| strip(value).parse::<u8>().ok())
                    .filter(|level| (1..=6).contains(level))
                    .unwrap_or(1);
                if let Some(range) = words.first() {
                    self.emit_text(Scope::Heading(level), &text.slice(range.start, text.s.len()));
                }
            }
        }
    }

    /// Adds the block of the text `text`, which the inliner reads.
    /// A list item or a block quote around the directive passes its scope to the block, as it does to a paragraph.
    fn emit_text(&mut self, scope: Scope, text: &Text) {
        let runs = inliner::parse(&text.rstrip(), &self.memo.default_role);
        self.emit_block(nested_scope(self.scope, scope), runs);
    }

    /// Ports `Body.unknown_directive` (`parsers/rst/states.py`, line 2417).
    /// The marker and the name of a directive that no table names are markup.
    /// The rest of its block is a body of the scope of the place, because the documentation describes nothing there.
    pub(super) fn unknown_directive(&mut self, end: usize, line: &Line) -> bool {
        let (indented, _indent, line_offset, blank_finish) =
            self.get_first_known_indented(char_len(&line.text[..end]), false, true, true);
        self.note_node(None, true);
        self.nested_parse(indented, line_offset, self.scope, Node::Other);
        blank_finish
    }
}

/// Returns the byte ranges of the pieces of `text` that `text.split()` or `text.split(None, maxsplit)` produces.
/// Python skips the whitespace before each piece, and the last piece of a limited split retains the rest of the text.
fn split_ranges(text: &str, maxsplit: Option<usize>) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let mut cursor = 0;
    let bytes_end = text.len();
    while cursor < bytes_end {
        let rest = &text[cursor..];
        let leading_whitespace = rest.len() - rest.trim_start_matches(is_space).len();
        let start = cursor + leading_whitespace;
        if start >= bytes_end {
            break;
        }
        if maxsplit.is_some_and(|limit| ranges.len() >= limit) {
            ranges.push(start..bytes_end);
            break;
        }
        let word = &text[start..];
        let word_len = word.find(is_space).unwrap_or(word.len());
        ranges.push(start..start + word_len);
        cursor = start + word_len;
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_split_with_a_limit_retains_the_rest_of_the_text_in_the_last_piece() {
        let pieces = |text: &str, limit| {
            split_ranges(text, limit).into_iter().map(|range| text[range].to_string()).collect::<Vec<_>>()
        };
        assert_eq!(pieces("  a b  c ", None), ["a", "b", "c"]);
        assert_eq!(pieces("1.0 text of  the note", Some(1)), ["1.0", "text of  the note"]);
        assert_eq!(pieces("  one two", Some(0)), ["one two"]);
    }

    #[test]
    fn the_table_names_the_directives_in_lower_case() {
        assert!(lookup("NOTE").is_some());
        assert!(lookup("py:function").is_some());
        assert!(lookup("frobnicate").is_none());
    }

    #[test]
    fn the_empty_line_of_a_line_block_is_a_line() {
        assert_eq!(Line::default().text, "");
    }
}
