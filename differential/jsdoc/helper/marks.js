// The code that both helpers share: the unique word of a line, the marking of comments, and the roles of the rows.
//
// Neither JSDoc nor `TypeDoc` gives a position inside a comment.
// So a helper appends the word `tsly<file>x<line>z` to each line of a doc comment that has text.
// `common/marker.py` names the word `tsly<line>z`, and a helper feeds many files to the tool in one run.
// So the word also holds the number of the file.
// The helper then reads where the words land in the output of the tool.
'use strict';

const fs = require('fs');

const WORD = /tsly(\d+)x(\d+)z/g;

function word(file, line) {
    return `tsly${file}x${line}z`;
}

/** Returns the words in `text` in order, with the offsets where each starts and ends. */
function wordsIn(text) {
    const found = [];
    for (const match of text.matchAll(WORD)) {
        found.push({
            text: match[0],
            file: Number(match[1]),
            line: Number(match[2]),
            start: match.index,
            end: match.index + match[0].length,
        });
    }
    return found;
}

// Two kinds of line get no word.
// One kind is a line that turns into another Markdown construct with the word.
// The other kind is a line that has no text beyond a tag.
const FENCE = /^\s*(`{3,}[^`]*|~{3,}.*)$/;
const LINK_DEFINITION = /^\s{0,3}\[[^\]]*\]:\s*\S/;
const PLAIN_DEFINITION = /^\s{0,3}\[[^\]]+\]:\s*\S+\s*$/;
const TABLE_DELIMITER = /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)+\|?\s*$|^\s*\|\s*:?-+:?\s*\|?\s*$/;
const THEMATIC_BREAK = /^\s*([-*_])(\s*\1){2,}\s*$|^\s*(=+|-+)\s*$/;
// `@class Name` with one word names the class, and a word of ours makes the text a description.
const BARE_TAG = /^\s*@(\S+\s*|(class|constructor)\s+\S+\s*)$/i;

/** Returns the kind of the line if a word at its end changes its Markdown construct, and `null` for any other line. */
function structureKind(content) {
    if (FENCE.test(content)) return 'fence';
    if (LINK_DEFINITION.test(content)) return 'link definition';
    if (TABLE_DELIMITER.test(content)) return 'table delimiter';
    if (THEMATIC_BREAK.test(content)) return 'break';
    return null;
}

/**
 * Appends the word of each line that has text to the lines of the comments `ranges` of `text`.
 *
 * `ranges` holds the `[start, end)` offsets of the doc comments.
 * A line that holds only a tag gets no word, because the word becomes the value of the tag.
 * `@class Name` is such a line too, because the word makes the text a description.
 * With `structure`, a line that gets another Markdown construct from the word gets none either.
 * With `fences`, the function also finds the lines that a fence of the lexer of `TypeDoc` holds.
 * The result is the marked text and, for each comment, the kind of each line.
 * The kind is `marked`, `bare` (only a tag) or the kind of the structure line.
 */
function markComments(text, ranges, file, structure, fences) {
    const lines = text.split('\n');
    const offsets = [];
    let at = 0;
    for (const line of lines) {
        offsets.push(at);
        at += line.length + 1;
    }
    const lineOf = (offset) => {
        let low = 0;
        let high = offsets.length - 1;
        while (low < high) {
            const middle = (low + high + 1) >> 1;
            if (offsets[middle] <= offset) low = middle;
            else high = middle - 1;
        }
        return low;
    };
    const comments = [];
    for (const [start, end] of ranges) {
        const first = lineOf(start);
        const last = lineOf(end - 1);
        const comment = { first: first + 1, last: last + 1, lines: new Map() };
        // The lexer of `TypeDoc` opens a fence with three backticks or more at the start of a line.
        // It ends at the next run of as many backticks, which can be on the same line as the end of the text.
        let fence = 0;
        const closes = (content) => new RegExp('(?<!`)`{' + fence + '}(?!`)').test(content);
        for (let index = first; index <= last; index++) {
            const line = lines[index];
            const from = index === first ? start - offsets[index] + 3 : 0;
            const to = index === last ? end - offsets[index] - 2 : line.length;
            const inner = line.slice(from, to);
            const content = index === first ? inner : inner.replace(/^\s*\*?/, '');
            if (!content.trim()) continue;
            const place = from + inner.trimEnd().length;
            const tag = /^\s*@\S/.test(content);
            const inside = fences && fence > 0;
            if (fences) {
                if (fence === 0) {
                    const opening = /^\s*(`{3,})/.exec(content);
                    if (opening) {
                        fence = opening[1].length;
                        if (closes(content.slice(opening[0].length))) fence = 0;
                    }
                } else if (closes(content)) {
                    fence = 0;
                }
            }
            if (BARE_TAG.test(content)) {
                comment.lines.set(index + 1, { kind: 'bare', content, tag, inside });
                continue;
            }
            // The word of a caption goes into the caption, which ends its line.
            if (/^\s*@example\s+<caption>.*<\/caption>\s*$/i.test(content)) {
                const close = line.toLowerCase().lastIndexOf('</caption>');
                lines[index] = `${line.slice(0, close)} ${word(file, index + 1)}${line.slice(close)}`;
                comment.lines.set(index + 1, { kind: 'marked', content, tag });
                continue;
            }
            // A definition with no title keeps its meaning when the word is its title.
            // The word then shows in the output only when the line is no definition.
            if (structure && PLAIN_DEFINITION.test(content)) {
                lines[index] = `${line.slice(0, place)} "${word(file, index + 1)}"${line.slice(place)}`;
                comment.lines.set(index + 1, { kind: 'marked', content, definition: true, tag });
                continue;
            }
            const kind = structure ? structureKind(content) : null;
            if (kind) {
                comment.lines.set(index + 1, { kind, content, tag });
                continue;
            }
            // The word of a row of a table goes into its last cell, so that the row keeps its cells.
            let at = place;
            if (structure && content.includes('|', content.indexOf('|') + 1) && content.trimEnd().endsWith('|')) {
                at = place - 1;
                while (at > from && line[at - 1] === ' ') at--;
            }
            lines[index] = `${line.slice(0, at)} ${word(file, index + 1)}${line.slice(at)}`;
            comment.lines.set(index + 1, { kind: 'marked', content, tag });
        }
        comments.push(comment);
    }
    return { text: lines.join('\n'), comments };
}

/**
 * Returns the ranges `[start, end)` of the elements named `name` in `html`.
 * An element that never closes ends at the end.
 */
function elementRanges(html, name) {
    const ranges = [];
    const open = new RegExp(`<${name}(?=[\\s>/])[^>]*>`, 'gi');
    const close = new RegExp(`</${name}\\s*>`, 'gi');
    let match;
    let at = 0;
    while ((match = open.exec(html)) !== null) {
        if (match.index < at) continue;
        close.lastIndex = match.index + match[0].length;
        const ending = close.exec(html);
        const stop = ending ? ending.index + ending[0].length : html.length;
        ranges.push([match.index, stop]);
        at = stop;
        open.lastIndex = stop;
    }
    return ranges;
}

/**
 * Returns the words of `html` with the kind of block that each row is in.
 *
 * A row is the text of its line before its word, from the end of the word before at the earliest.
 * It is `code` when it touches a `<pre>` element, or, with `blockCode`, a `<code>` element that holds a line break.
 * Markdown makes a `<code>` element inline, and only a description that is HTML shows it as a block.
 * It is in a `table` when it touches a `<table>` element.
 */
function rowKinds(html, blockCode) {
    const pre = elementRanges(html, 'pre');
    const code = blockCode ? elementRanges(html, 'code').filter(([from, to]) => html.slice(from, to).includes('\n')) : [];
    const table = elementRanges(html, 'table');
    const touches = (ranges, from, to) => ranges.some(([a, b]) => a < to && b > from);
    const result = new Map();
    let before = 0;
    for (const found of wordsIn(html)) {
        const row = Math.max(before, html.lastIndexOf('\n', found.start - 1) + 1);
        result.set(found.text, {
            code: touches(pre, row, found.end) || touches(code, row, found.end),
            table: touches(table, row, found.end),
            before,
            rowStart: row,
            found,
        });
        before = found.end;
    }
    return result;
}

/**
 * Returns the 1-based column where the prose of a row starts, `null` when the source does not show it.
 *
 * `text` is the text of a field of the tool, and `at` is the offset of the word of the row in it.
 * `before` is the offset where the row starts after the word of the row before.
 * The text of the row must equal the source of the line before the word.
 */
function startColumn(text, before, at, source, marker) {
    const newline = text.lastIndexOf('\n', at - 1);
    const rowText = text.slice(Math.max(before, newline + 1), at);
    const place = source.indexOf(marker);
    if (place < 0 || !rowText.trim()) return null;
    const index = place - rowText.length;
    if (index < 0 || source.slice(index, place) !== rowText) return null;
    // A row that starts a line has no head, and the tools trim only the start of a field.
    if (/^\s*(\/\*\*)?\s*\*?\s*$/.test(source.slice(0, index))) return null;
    return index + (rowText.length - rowText.trimStart().length) + 1;
}

/** Returns the set of the words of the lines that are a link definition with the word as its title. */
function definitionWords(comments, file) {
    const found = new Set();
    for (const comment of comments) {
        for (const [line, info] of comment.lines) {
            if (info.kind === 'marked' && info.definition) found.add(word(file, line));
        }
    }
    return found;
}

/** Returns the set of the words of the lines that open with a tag. */
function tagWords(comments, file) {
    const found = new Set();
    for (const comment of comments) {
        for (const [line, info] of comment.lines) {
            if (info.kind === 'marked' && info.tag) found.add(word(file, line));
        }
    }
    return found;
}

/** Collects the roles of the rows of one file: one entry for each line. */
class Roles {
    constructor() {
        this.rows = new Map();
    }

    /** Sets the role of the line `line` of the file `file`, and keeps the first role that a line gets. */
    set(file, line, role, extra = {}) {
        const key = `${file}:${line}`;
        if (!this.rows.has(key)) this.rows.set(key, { file, line, role, ...extra });
    }

    get(file, line) {
        return this.rows.get(`${file}:${line}`);
    }
}

/**
 * Gives the lines of the comments that have no word a role from the roles of the lines around them.
 *
 * A bare tag is markup.
 * A link definition is markup, and so is a definition that the tool drops when the lines around it are in the output.
 * A fence is code when the line before or after it that has a role is code.
 * A row of the delimiter of a table follows a table row.
 * A break, and a fence between two lines that are no code, get no row.
 */
function inferLines(comments, file, roles) {
    for (const comment of comments) {
        const owned = [...comment.lines].some(([line, info]) => info.kind === 'marked' && roles.get(file, line));
        if (!owned) continue;
        // The text of a tag ends at the next tag line, so the lines around a line are those of its own tag.
        const around = (line, step) => {
            for (let at = line + step; at >= comment.first && at <= comment.last; at += step) {
                const info = comment.lines.get(at);
                if (!info) continue;
                if (step > 0 && info.tag) return undefined;
                if (info.kind === 'marked') return roles.get(file, at);
                if (info.tag) return undefined;
            }
            return undefined;
        };
        for (const [line, info] of comment.lines) {
            // A definition whose word the tool dropped is a link definition, when the text around it is in the output.
            if (info.kind === 'marked' && info.definition && !roles.get(file, line)) {
                if (around(line, -1) || around(line, 1)) roles.set(file, line, 'markup', { note: 'link definition' });
            }
            if (info.kind === 'marked') continue;
            if (info.kind === 'bare') {
                if (info.inside) roles.set(file, line, 'code', { note: 'fence' });
                else roles.set(file, line, 'markup', { note: 'bare tag' });
            } else if (info.kind === 'link definition') {
                if (around(line, -1) || around(line, 1)) roles.set(file, line, 'markup', { note: 'link definition' });
            } else if (info.kind === 'fence') {
                const before = around(line, -1);
                const after = around(line, 1);
                const near = [before, after].find((other) => other && other.role === 'code');
                if (near) roles.set(file, line, 'code', { note: near.note && near.note.startsWith('value of') ? near.note : 'fence' });
            } else if (info.kind === 'table delimiter') {
                const before = around(line, -1);
                if (before && before.note === 'table') roles.set(file, line, 'prose', { note: 'table' });
            }
        }
    }
}

/** Writes the rows of `roles` as JSON Lines to `out`, with the paths from `paths`. */
function writeRows(roles, paths, out) {
    const rows = [...roles.rows.values()].sort((a, b) => a.file - b.file || a.line - b.line);
    const lines = rows.map((row) => {
        const data = { path: paths[row.file], line: row.line, role: row.role };
        if (row.start) data.start = row.start;
        if (row.note) data.note = row.note;
        return JSON.stringify(data);
    });
    fs.writeFileSync(out, lines.length ? `${lines.join('\n')}\n` : '');
}

module.exports = { definitionWords, tagWords, word, wordsIn, markComments, rowKinds, startColumn, Roles, inferLines, writeRows, elementRanges };
