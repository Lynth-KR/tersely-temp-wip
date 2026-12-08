// Command typedocroles prints the role of each line of the doc comments of TypeScript files, as `TypeDoc` reads them.
//
// Run it as `node typedocroles.js FILE...`.
// It prints one JSON object for each source line that it can judge.
// The keys are `path`, `line` and `role`, and `start` and `note` when the helper has them.
// The statistics go to the standard error as one line that starts with `STATS `.
//
// The helper marks the lines of each doc comment with a word (`marks.js` of `differential/jsdoc/helper/`).
// It copies the files to a folder of its own and runs `typedoc --json` on the copies.
// `TypeDoc` gives the comment as parts: `text`, `code` and `inline-tag`.
// A row in a `code` part that starts with a fence is code.
// The helper renders the text parts with the Markdown renderer of `TypeDoc`, and a row in a `<pre>` element is code.
'use strict';

const fs = require('fs');
const path = require('path');
const { execFileSync } = require('child_process');
const ts = require('/usr/local/lib/node_modules/typescript');
const MarkdownIt = require('/usr/local/lib/node_modules/typedoc/node_modules/markdown-it');
const marks = require('/shared/marks.js');

// The tags that Tersely reads as markup on purpose (ADR 22), and that `TypeDoc` keeps as text.
// The value of these tags is a version, a date, a name, a reference or a label.
// The list holds `VALUE_TAGS` of the reader and the tags of `TypeDoc` whose content is a name or a type.
const VALUE_TAGS = new Set(
    [
        'since', 'version', 'date', 'author', 'copyright', 'see', 'sa', 'license', 'jsx', 'category', 'group', 'document',
        'module', 'mergeModuleWith', 'extends', 'augments', 'import', 'satisfies', 'sortStrategy', 'this', 'type',
        'inheritDoc',
    ].map((name) => `@${name}`),
);
const FENCED = /^(`{3,}|~{3,})/;

// `MarkedPlugin.tsx` of `TypeDoc` 0.28.20 creates the renderer with these options.
const markdown = new MarkdownIt({ html: true, linkify: true });

/** Returns the `[start, end)` of each comment that TypeScript takes as a doc comment (`isJSDocLikeText`). */
function docComments(name, text) {
    const file = ts.createSourceFile(name, text, ts.ScriptTarget.Latest, true);
    const found = new Map();
    const take = (ranges) => {
        for (const range of ranges || []) {
            if (range.kind !== ts.SyntaxKind.MultiLineCommentTrivia) continue;
            if (text.startsWith('/**', range.pos) && text[range.pos + 3] !== '/') found.set(range.pos, range.end);
        }
    };
    const walk = (node) => {
        take(ts.getLeadingCommentRanges(text, node.pos));
        take(ts.getTrailingCommentRanges(text, node.end));
        for (const child of node.getChildren(file)) walk(child);
    };
    walk(file);
    return [...found.entries()].sort((a, b) => a[0] - b[0]);
}

function main() {
    const files = process.argv.slice(2);
    const work = fs.mkdtempSync('/tmp/typedocroles-');
    const stats = { files: files.length, comments: 0, documented: 0, dropped: 0, droppedLines: 0, conflicts: 0 };
    const sources = new Map();
    const comments = new Map();
    const copies = [];
    files.forEach((file, index) => {
        const text = fs.readFileSync(file, 'utf8');
        const result = marks.markComments(text, docComments(file, text), index, true, true);
        const copy = path.join(work, `f${index}${path.extname(file)}`);
        fs.writeFileSync(copy, result.text);
        copies.push(copy);
        sources.set(index, result.text.split('\n'));
        comments.set(index, result.comments);
        stats.comments += result.comments.length;
    });
    const config = path.join(work, 'tsconfig.json');
    fs.writeFileSync(
        config,
        JSON.stringify({
            compilerOptions: {
                target: 'es2022',
                module: 'esnext',
                moduleResolution: 'bundler',
                jsx: 'preserve',
                skipLibCheck: true,
                noEmit: true,
                types: [],
            },
            include: [`${work}/*`],
        }),
    );
    const output = path.join(work, 'out.json');
    if (copies.length) {
        execFileSync(
            'typedoc',
            [
                '--tsconfig', config,
                '--entryPoints', ...copies,
                '--json', output,
                '--skipErrorChecking',
                '--logLevel', 'Error',
                '--name', 'differential',
                '--disableSources',
                '--disableGit',
                '--readme', 'none',
                '--excludePrivate', 'false',
                '--excludeProtected', 'false',
                '--excludeInternal', 'false',
                '--excludeNotDocumented', 'false',
            ],
            { maxBuffer: 1 << 30, stdio: ['ignore', 'ignore', 'ignore'] },
        );
    }
    const raw = copies.length ? fs.readFileSync(output, 'utf8') : '{}';
    const roles = new marks.Roles();
    const tags = new Set();
    const definitions = new Set();
    for (const [file, list] of comments) {
        marks.tagWords(list, file).forEach((name) => tags.add(name));
        marks.definitionWords(list, file).forEach((name) => definitions.add(name));
    }
    const set = (found, role, extra) => {
        const before = roles.get(found.file, found.line);
        if (before && before.role !== role) stats.conflicts++;
        roles.set(found.file, found.line, role, extra);
    };

    // The rows of one list of parts: the summary of a comment, or the content of a block tag.
    const content = (parts, tag) => {
        let flat = '';
        const spans = [];
        const rendered = [];
        for (const part of parts) {
            const text = typeof part.text === 'string' ? part.text : '';
            const fenced = part.kind === 'code' && FENCED.test(text);
            spans.push({ fenced, start: flat.length, end: flat.length + text.length });
            flat += text;
            rendered.push(fenced ? '\n\n<div></div>\n\n' : text);
        }
        const kinds = marks.rowKinds(markdown.render(rendered.join('')));
        let before = 0;
        for (const found of marks.wordsIn(flat)) {
            const row = Math.max(before, flat.lastIndexOf('\n', found.start - 1) + 1);
            const info = kinds.get(found.text);
            const extra = {};
            let role = 'prose';
            if (spans.some((span) => span.fenced && span.start < found.end && span.end > row) || (info && info.code)) {
                role = 'code';
            } else if (!info && definitions.has(found.text)) {
                // The renderer took the line as a link definition, and the word is its title.
                role = 'markup';
                extra.note = 'link definition';
            } else if (tags.has(found.text) && !flat.slice(row, found.start).trim()) {
                // A tag line that has only a head gets the word as its text, and the tool has none.
                role = 'markup';
                extra.note = 'head only';
            } else if (info && info.table) {
                extra.note = 'table';
            } else {
                const start = marks.startColumn(flat, before, found.start, sources.get(found.file)[found.line - 1], found.text);
                if (start) extra.start = start;
            }
            if (tag && VALUE_TAGS.has(tag) && extra.note !== 'head only' && extra.note !== 'link definition') {
                extra.note = `value of ${tag}`;
                delete extra.start;
            }
            set(found, role, extra);
            before = found.end;
        }
    };
    const comment = (value) => {
        content(value.summary, null);
        for (const tag of value.blockTags || []) {
            content(tag.content || [], tag.tag);
            // The name of a tag, such as the caption of `@example`, is markup.
            for (const found of marks.wordsIn(typeof tag.name === 'string' ? tag.name : '')) {
                if (!roles.get(found.file, found.line)) set(found, 'markup', {});
            }
        }
    };
    // The comment of a member of a union is a list of parts of its own (`elementSummaries`).
    const isPart = (item) => item && typeof item === 'object' && ['text', 'code', 'inline-tag'].includes(item.kind);
    const visit = (value) => {
        if (Array.isArray(value) && value.length && value.every(isPart)) {
            content(value, null);
        } else if (Array.isArray(value)) {
            value.forEach(visit);
        } else if (value && typeof value === 'object') {
            if (Array.isArray(value.summary)) comment(value);
            else Object.values(value).forEach(visit);
        } else if (typeof value === 'string') {
            for (const found of marks.wordsIn(value)) if (!roles.get(found.file, found.line)) set(found, 'markup', {});
        }
    };
    visit(JSON.parse(raw));
    // The tool drops a comment with no word in the output.
    // In a comment that has one, a line whose word the tool drops is no row.
    // `inferLines` judges the link definitions.
    const held = new Set(marks.wordsIn(raw).map((found) => found.text));
    for (const [file, list] of comments) {
        for (const item of list) {
            const lines = [...item.lines].filter(([, info]) => info.kind === 'marked');
            if (!lines.some(([line]) => held.has(marks.word(file, line)))) {
                stats.dropped++;
                continue;
            }
            stats.documented++;
            for (const [line] of lines) {
                if (!roles.get(file, line)) stats.droppedLines++;
            }
        }
    }
    for (const [file, list] of comments) marks.inferLines(list, file, roles);
    marks.writeRows(roles, files, '/dev/stdout');
    process.stderr.write(`STATS ${JSON.stringify(stats)}\n`);
    fs.rmSync(work, { recursive: true, force: true });
}

main();
