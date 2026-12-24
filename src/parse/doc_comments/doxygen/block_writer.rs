// SPDX-License-Identifier: MIT
//! This module writes the blocks of a Doxygen comment.
//!
//! It reads the commands in each block of the Markdown grammar.
//! A command can end or open a place of prose, mark words inside one, or break a line.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use crate::parse::ir::blocks::{Block, BlockLead, Break, Kind, push};
use crate::parse::ir::map::{Place, Scope};
use crate::parse::markdown::Source;
use crate::text::position::LineNumber;

use super::commands::{ArgKind, info};
use super::lines::{Lead, Text};
use super::parser::{Cell, Lexer, Resume, Retokenizer, Token};
use super::{CommandRole, ProjectTags, VerbatimLineKind, cells_of, mask_code_spans, resolve_role};

pub(super) struct BlockWriter<'a> {
    aliases: &'a ProjectTags,
    /// This is the text of the comment.
    source: &'a Source,
    offset_by_place: &'a BTreeMap<Place, usize>,
    leads: &'a BTreeMap<LineNumber, Lead>,
    pub(super) blocks: Vec<Block>,
    /// This is what leads the lines of the block of the Markdown grammar that the writer reads.
    block_lead: Arc<BlockLead>,
    /// This contains the end of each of the `inline_code_ranges` of the stretches, by its start.
    pub(super) inline_code_end_by_start: BTreeMap<usize, usize>,
    /// This is the block that receives the text now, which is none outside each place of prose.
    current_block: Option<usize>,
    /// This is the text of the paragraphs with a value, such as that of `\author`, in a block of the Markdown grammar.
    pub(super) value_text: Source,
}

impl<'a> BlockWriter<'a> {
    pub(super) fn new(aliases: &'a ProjectTags, text: &'a Text, offset_by_place: &'a BTreeMap<Place, usize>) -> Self {
        Self {
            aliases,
            source: &text.source,
            offset_by_place,
            leads: &text.leads,
            block_lead: Arc::default(),
            inline_code_end_by_start: BTreeMap::new(),
            blocks: Vec::new(),
            current_block: None,
            value_text: Source::default(),
        }
    }

    fn begin_block(&mut self, scope: Option<Scope>) {
        self.current_block = scope.map(|scope| {
            self.blocks.push(Block { lead: Arc::clone(&self.block_lead), ..Block::commonmark(scope) });
            self.blocks.len() - 1
        });
    }

    /// Starts a block with `scope` whose text follows a command.
    /// The command and its arguments end before the cell `text_cell` of `cells`.
    /// If the text starts on the line of the command, the command is a head on that line.
    fn begin_block_after_command(&mut self, scope: Option<Scope>, cells: &[Cell], text_cell: usize) {
        self.begin_block(scope);
        let command_end = cells[..text_cell]
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, cell)| !cell.ch.is_whitespace())
            .find_map(|(cell_index, cell)| cell.source_offset.map(|offset| (cell_index, offset + cell.ch.len_utf8())))
            .map(|(index, char_end)| {
                // A decoded character reference is longer than its character, so a blank after it shows its end.
                let next_cell = cells.get(index + 1).filter(|next_cell| next_cell.ch.is_whitespace());
                next_cell.and_then(|blank| blank.source_offset).unwrap_or(char_end)
            });
        if let Some(index) = self.current_block
            && let Some(command_end) = command_end
            && let Some(blank_count) = self.source.text[command_end..].find(|ch| !matches!(ch, ' ' | '\t'))
            && let Some(Some(text_start)) = self.source.places.get(command_end + blank_count)
            && !self.source.text[command_end + blank_count..].starts_with(['\r', '\n'])
        {
            self.blocks[index].lead = Arc::new(self.block_lead.skip_head(*text_start));
        }
    }

    fn emit(&mut self, kind: Kind, cell: &Cell) {
        let Some(index) = self.current_block else {
            self.value_text.text.push(cell.ch);
            self.value_text.places.extend(std::iter::repeat_n(cell.place, cell.ch.len_utf8()));
            return;
        };
        let runs = &mut self.blocks[index].runs;
        if cell.kind.is_break() {
            // A block starts with no break.
            if !runs.is_empty() {
                push(runs, cell.kind, '\n', None);
            }
        } else {
            push(runs, kind, cell.ch, cell.place);
        }
    }

    /// Returns `cells` with the text of each link and formula in a sentence, as code, in place of its masks.
    fn cells_with_inline_code(&self, cells: Vec<Cell>) -> Vec<Cell> {
        let mut res = Vec::with_capacity(cells.len());
        for cell in cells {
            let code_start = cell.source_offset.filter(|_| cell.ch == char::REPLACEMENT_CHARACTER);
            let code_range =
                code_start.and_then(|start| self.inline_code_end_by_start.get(&start).map(|&end| start..end));
            let Some(code_range) = code_range else {
                res.push(cell);
                continue;
            };
            res.extend(self.source.text[code_range.clone()].char_indices().map(|(offset, ch)| {
                let source_offset = code_range.start + offset;
                let place = self.source.place(source_offset);
                Cell { ch, kind: Kind::Masked, place, source_offset: Some(source_offset) }
            }));
        }
        res
    }

    /// Reads the block `block` of the Markdown grammar, which starts a place of prose with its own scope.
    pub(super) fn read_block(&mut self, block: &Block) {
        let mut cells = self.cells_with_inline_code(cells_of(block, self.offset_by_place));
        mask_code_spans(block, &mut cells);
        let aliases = self.aliases;
        let tokens =
            Lexer { cells: &mut cells, text: &self.source.text }.tokens(|name| resolve_role(aliases, name).is_some());
        let cells = cells;
        let block_scope = block.scope;
        self.block_lead = Arc::clone(&block.lead);
        self.begin_block(Some(block_scope));
        // `next_line_scope` is the scope of the block opening at the next line end, after the text of a verbatim line
        // command.
        let mut next_line_scope: Option<Scope> = None;
        let mut token_index = 0;
        let mut resume_cell: Option<usize> = None;
        while let Some(token) = tokens.get(token_index) {
            let resume = match token {
                Token::Text { range } => {
                    for cell in &cells[resume_cell.take().unwrap_or(range.start).max(range.start)..range.end] {
                        self.emit(cell.kind, cell);
                    }
                    Resume::Token(token_index + 1)
                }
                Token::Unknown { range } => {
                    for cell in &cells[range.clone()] {
                        self.emit(cell.kind, cell);
                    }
                    Resume::Token(token_index + 1)
                }
                Token::Html { .. } => Resume::Token(token_index + 1),
                Token::Break { cell_index } => {
                    match next_line_scope.take() {
                        Some(scope) => self.begin_block(Some(scope)),
                        None => self.emit(Kind::Break(Break::Soft), &cells[*cell_index]),
                    }
                    Resume::Token(token_index + 1)
                }
                Token::Command { range, name } => {
                    let role = resolve_role(self.aliases, name).unwrap_or(CommandRole::Flag);
                    let ctx = CommandContext { cells: &cells, tokens: &tokens, token_index, name_range: range.clone() };
                    self.read_command(role, name, &ctx, block_scope, &mut next_line_scope)
                }
            };
            match resume {
                Resume::Token(next_token) => token_index = next_token,
                Resume::Cell(cell_index) => {
                    token_index = tokens
                        .iter()
                        .position(|token| match token {
                            Token::Text { range } => range.contains(&cell_index),
                            Token::Break { cell_index: break_cell } => *break_cell == cell_index,
                            Token::Command { .. } | Token::Unknown { .. } | Token::Html { .. } => false,
                        })
                        .unwrap_or(tokens.len());
                    resume_cell = Some(cell_index);
                }
            }
        }
    }

    /// Reads the command `name` of the role `role` in `ctx`, and returns where the text continues.
    /// `block_scope` is the scope of the block of the Markdown grammar.
    /// The text after a verbatim line command receives this scope.
    fn read_command(
        &mut self,
        role: CommandRole,
        name: &str,
        ctx: &CommandContext<'_>,
        block_scope: Scope,
        next_line_scope: &mut Option<Scope>,
    ) -> Resume {
        match role {
            CommandRole::Flag => {
                self.emit_all(Kind::Dropped, &ctx.cells[ctx.name_range.clone()]);
                Resume::Token(ctx.token_index + 1)
            }
            CommandRole::LineBreak => {
                self.emit_all(Kind::Dropped, &ctx.cells[ctx.name_range.clone()]);
                // A block starts with no break.
                if let Some(index) = self.current_block
                    && self.blocks[index].runs.iter().any(|run| run.kind != Kind::Dropped)
                {
                    self.blocks[index].end_line(Break::Hard);
                }
                Resume::Token(ctx.token_index + 1)
            }
            CommandRole::Code => {
                let end = braced_options_end(ctx.cells, ctx.name_range.end);
                self.emit_all(Kind::Masked, &ctx.cells[ctx.name_range.start..end]);
                ctx.resume_at(end)
            }
            CommandRole::Block(scope) => self.read_block_command(name, scope, ctx),
            CommandRole::Inline(kind) => self.read_inline_command(name, kind, ctx),
            CommandRole::VerbatimLine(line_kind) => {
                let resume = self.read_verbatim_line_command(line_kind, ctx, block_scope);
                *next_line_scope = Some(block_scope);
                resume
            }
        }
    }

    fn emit_all(&mut self, kind: Kind, cells: &[Cell]) {
        for cell in cells {
            self.emit(kind, cell);
        }
    }

    /// Reads a block command: it ends the place, consumes its arguments, and opens its paragraph with `scope`.
    fn read_block_command(&mut self, name: &str, scope: Option<Scope>, ctx: &CommandContext<'_>) -> Resume {
        self.current_block = None;
        let Some(command) = info(name) else {
            // A command of the project can have options in braces right after its name.
            let command_end = braced_options_end(ctx.cells, ctx.name_range.end);
            self.begin_block_after_command(scope, ctx.cells, command_end);
            return ctx.resume_at(command_end);
        };
        // `parseBlockCommand` of Clang retokenizes the text after a command only if the command has arguments.
        if command.num_args == 0 && matches!(command.arg_kind, ArgKind::Words) {
            self.begin_block_after_command(scope, ctx.cells, ctx.name_range.end);
            return Resume::Token(ctx.token_index + 1);
        }
        let mut retokenizer =
            Retokenizer::new(ctx.cells, &self.source.text, ctx.tokens, ctx.token_index + 1, self.leads);
        match command.arg_kind {
            ArgKind::Param => {
                retokenizer.delimited('[', ']');
                retokenizer.word();
            }
            ArgKind::TParam => {
                retokenizer.word();
            }
            ArgKind::Throws => {
                for _ in 0..command.num_args {
                    if retokenizer.type_word().is_none() {
                        break;
                    }
                }
            }
            ArgKind::Par => {
                if let Some(heading) = retokenizer.heading(self.leads) {
                    self.begin_block(Some(Scope::Heading(4)));
                    for cell_index in heading {
                        self.emit(ctx.cells[cell_index].kind, &ctx.cells[cell_index]);
                    }
                }
            }
            ArgKind::Words => {
                for _ in 0..command.num_args {
                    if retokenizer.word().is_none() {
                        break;
                    }
                }
            }
        }
        let resume = retokenizer.resume();
        let text_cell = match resume {
            Resume::Cell(cell_index) => cell_index,
            Resume::Token(next_token) => ctx.tokens.get(next_token).map_or(ctx.cells.len(), Token::first_cell),
        };
        self.begin_block_after_command(scope, ctx.cells, text_cell);
        resume
    }

    /// Reads an inline command: its words receive `kind`, and the place continues.
    fn read_inline_command(&mut self, name: &str, kind: Kind, ctx: &CommandContext<'_>) -> Resume {
        self.emit_all(Kind::Dropped, &ctx.cells[ctx.name_range.clone()]);
        let arg_count = info(name).map_or(0, |command| command.num_args);
        let mut retokenizer =
            Retokenizer::new(ctx.cells, &self.source.text, ctx.tokens, ctx.token_index + 1, self.leads);
        let mut word_cells = Vec::new();
        for _ in 0..arg_count {
            match retokenizer.word() {
                Some(word) => word_cells.extend(word),
                None => break,
            }
        }
        let mut consumed_cells = retokenizer.consumed_cells();
        consumed_cells.extend(retokenizer.line_end_cells());
        consumed_cells.sort_unstable();
        // The blanks before a word belong to the command.
        for cell_index in consumed_cells {
            let cell = &ctx.cells[cell_index];
            let cell_kind = match (word_cells.contains(&cell_index), kind) {
                (false, _) => Kind::Dropped,
                (true, Kind::Prose) => cell.kind,
                // The Markdown grammar can read a cell as markup, such as the `\` of an escape.
                // Such a cell stays markup in a word of code, as `parser.rs` states for each mark of the grammar.
                (true, Kind::Masked) if cell.kind != Kind::Prose => cell.kind,
                (true, kind) => kind,
            };
            self.emit(cell_kind, cell);
        }
        retokenizer.resume()
    }

    /// Reads a verbatim line command: it ends the place, and the rest of its line is its text.
    fn read_verbatim_line_command(
        &mut self,
        line_kind: VerbatimLineKind,
        ctx: &CommandContext<'_>,
        block_scope: Scope,
    ) -> Resume {
        let cells = ctx.cells;
        self.current_block = None;
        let line_end = (ctx.name_range.end..cells.len())
            .find(|&cell_index| cells[cell_index].kind.is_break())
            .unwrap_or(cells.len());
        let rest_range = ctx.name_range.end..line_end;
        match line_kind {
            VerbatimLineKind::Title { words, level } => {
                let title_start = end_of_words(cells, rest_range, words);
                self.begin_block(Some(Scope::Heading(level)));
                for cell in &cells[title_start..line_end] {
                    self.emit(cell.kind, cell);
                }
            }
            VerbatimLineKind::Subpage => {
                let text_start = end_of_words(cells, rest_range, 1);
                self.begin_block_after_command(Some(block_scope), cells, text_start);
                for cell in &cells[text_start..line_end] {
                    self.emit(cell.kind, cell);
                }
            }
            VerbatimLineKind::Caption => {
                let find_quote = |start: usize| {
                    (start..line_end)
                        .find(|&cell_index| cells[cell_index].ch == '"' && cells[cell_index].kind == Kind::Prose)
                };
                if let Some(open_quote) = find_quote(rest_range.start)
                    && let Some(close_quote) = find_quote(open_quote + 1)
                {
                    self.begin_block(Some(Scope::AltText));
                    for cell in &cells[open_quote + 1..close_quote] {
                        self.emit(cell.kind, cell);
                    }
                }
            }
            VerbatimLineKind::Plain => {}
        }
        self.current_block = None;
        if line_end < cells.len() { Resume::Cell(line_end) } else { Resume::Token(ctx.tokens.len()) }
    }
}

/// This struct is a command in a block.
/// It contains the cells and tokens of the block, the token of the command, and the cells of its marker and its name.
struct CommandContext<'a> {
    cells: &'a [Cell],
    tokens: &'a [Token],
    token_index: usize,
    name_range: Range<usize>,
}

impl CommandContext<'_> {
    /// Returns where the text continues at `cell_index`, which is the end of the name or a cell after it.
    fn resume_at(&self, cell_index: usize) -> Resume {
        if cell_index == self.name_range.end { Resume::Token(self.token_index + 1) } else { Resume::Cell(cell_index) }
    }
}

/// Returns the cell after the texts in braces that appear right after the cell `start` on its line, such as `{wxcore}`.
fn braced_options_end(cells: &[Cell], start: usize) -> usize {
    let mut end = start;
    while cells.get(end).is_some_and(|cell| cell.ch == '{')
        && let Some(closer_index) =
            (end + 1..cells.len()).find(|&pos| cells[pos].ch == '}' || cells[pos].kind.is_break())
        && cells[closer_index].ch == '}'
    {
        end = closer_index + 1;
    }
    end
}

/// Returns the cell after the first `word_count` words of the cells `range`, which blanks split.
fn end_of_words(cells: &[Cell], range: Range<usize>, word_count: usize) -> usize {
    let mut pos = range.start;
    for _ in 0..word_count {
        while pos < range.end && cells[pos].ch.is_whitespace() {
            pos += 1;
        }
        while pos < range.end && !cells[pos].ch.is_whitespace() {
            pos += 1;
        }
    }
    pos
}
