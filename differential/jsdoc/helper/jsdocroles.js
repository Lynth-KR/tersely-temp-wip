// Command jsdocroles prints the role of each line of the doc comments of JavaScript files, as JSDoc 4 renders them.
//
// Run it as `node jsdocroles.js STYLE FILE...`, with STYLE `jsdoc` or `jsdoc-markdown`.
// It prints one JSON object for each source line that it can judge.
// The keys are `path`, `line` and `role`, and `start` and `note` when the helper has them.
// The statistics go to the standard error as one line that starts with `STATS `.
//
// The helper marks the lines of each doc comment with a word (`marks.js`).
// It copies the files to a folder of its own and runs `jsdoc -X` on the copies.
// Then it reads where the words land in the doclets.
// With STYLE `jsdoc-markdown` it runs the plugin `markdown` as well.
'use strict';

const fs = require('fs');
const path = require('path');
const { spawnSync } = require('child_process');
const babel = require('/usr/local/lib/node_modules/jsdoc/node_modules/@babel/parser');
const marks = require('./marks.js');

// `lib/jsdoc/src/astbuilder.js` of JSDoc 4.0.5.
const PARSER_OPTIONS = {
    allowAwaitOutsideFunction: true,
    allowImportExportEverywhere: true,
    allowReturnOutsideFunction: true,
    allowSuperOutsideMethod: true,
    allowUndeclaredExports: true,
    plugins: [
        'asyncDoExpressions',
        'decoratorAutoAccessors',
        ['decorators', { version: '2022-03' }],
        'decimal',
        'destructuringPrivate',
        'doExpressions',
        'estree',
        'explicitResourceManagement',
        'exportDefaultFrom',
        'functionBind',
        'functionSent',
        'importAssertions',
        'importMeta',
        'importReflection',
        'jsx',
        'moduleBlocks',
        'partialApplication',
        ['pipelineOperator', { proposal: 'hack', topicToken: '^^' }],
        'recordAndTuple',
        'regexpUnicodeSets',
        'throwExpressions',
    ],
    ranges: true,
    sourceType: 'module',
};

// The doclet fields that JSDoc renders as text.
const PROSE = new Set(['description', 'classdesc', 'summary', 'deprecated', 'todo']);
// The fields of a tag whose value Tersely reads as markup on purpose (ADR 22), and that the template renders as text.
const VALUE = new Set(['see', 'author', 'copyright', 'license', 'since', 'version']);
const CODE = new Set(['examples']);
const SKIPPED = new Set(['comment', 'meta']);

/** Returns the `[start, end)` of each comment that JSDoc takes as a doc comment (`isValidJsdoc` in `visitor.js`). */
function docComments(text) {
    const ast = babel.parse(text, PARSER_OPTIONS);
    return ast.comments
        .filter((comment) => comment.type === 'CommentBlock')
        .map((comment) => [comment.start, comment.end])
        .filter(([start, end]) => {
            const source = text.slice(start, end);
            return source.length > 4 && source.startsWith('/**') && !source.startsWith('/***');
        });
}

function main() {
    const [style, ...files] = process.argv.slice(2);
    const markdown = style === 'jsdoc-markdown';
    const work = fs.mkdtempSync('/tmp/jsdocroles-');
    const stats = { files: files.length, unparsable: [], comments: 0, documented: 0, dropped: 0, droppedLines: 0, errored: 0, conflicts: 0, jsdocErrors: 0 };
    const sources = new Map();
    const comments = new Map();
    const copies = [];
    files.forEach((file, index) => {
        const text = fs.readFileSync(file, 'utf8');
        let ranges;
        try {
            ranges = docComments(text);
        } catch (error) {
            stats.unparsable.push(file);
            return;
        }
        const result = marks.markComments(text, ranges, index, markdown);
        const copy = path.join(work, `f${index}${path.extname(file) || '.js'}`);
        fs.writeFileSync(copy, result.text);
        copies.push(copy);
        sources.set(index, result.text.split('\n'));
        comments.set(index, result.comments);
        stats.comments += result.comments.length;
    });
    const config = path.join(work, 'conf.json');
    fs.writeFileSync(config, JSON.stringify(markdown ? { plugins: ['plugins/markdown'] } : {}));
    const errored = new Set();
    let raw = '[]';
    if (copies.length) {
        const run = spawnSync('jsdoc', ['-X', '-l', '-c', config, ...copies], { maxBuffer: 1 << 30 });
        // With `-l`, `jsdoc` continues after an error and exits with 1.
        // One such error is a tag whose text is a type that the word makes invalid.
        const messages = run.stderr.toString();
        stats.jsdocErrors = (messages.match(/^ERROR/gm) || []).length;
        // The text of a tag that failed is in the message, and the tool drops the tag.
        marks.wordsIn(messages).forEach((found) => errored.add(found.text));
        if (run.error || !run.stdout.length) {
            process.stderr.write(`jsdoc failed: ${run.error || run.stderr}\n`);
            process.exit(1);
        }
        raw = run.stdout.toString();
    }
    const roles = new marks.Roles();
    // The words of the lines that open with a tag.
    const tags = new Set();
    for (const [file, list] of comments) marks.tagWords(list, file).forEach((name) => tags.add(name));
    // The words of the comments that some doclet holds.
    const held = new Set();
    for (const doclet of JSON.parse(raw)) {
        if (typeof doclet.comment !== 'string') continue;
        const owned = new Set(marks.wordsIn(doclet.comment).map((found) => found.text));
        owned.forEach((name) => held.add(name));
        const field = (text, key) => {
            for (const [name, info] of marks.rowKinds(text, !markdown)) {
                if (!owned.has(name)) continue;
                const { file, line } = info.found;
                let role = 'markup';
                let note;
                if (PROSE.has(key) || VALUE.has(key)) role = 'prose';
                if (CODE.has(key) || (role === 'prose' && info.code)) role = 'code';
                // A tag line that has only a head gets the word as its description, and the tool has none.
                if (role === 'prose' && tags.has(name) && !text.slice(info.rowStart, info.found.start).replace(/<[^>]*>/g, '').trim()) {
                    role = 'markup';
                    note = 'head only';
                }
                if (role === 'prose' && info.table) note = 'table';
                if (VALUE.has(key) && note !== 'head only') note = `value of @${key}`;
                const extra = note ? { note } : {};
                if (role === 'prose' && !markdown && !note) {
                    const start = marks.startColumn(text, info.before, info.found.start, sources.get(file)[line - 1], name);
                    if (start) extra.start = start;
                }
                const before = roles.get(file, line);
                if (before && before.role !== role) stats.conflicts++;
                roles.set(file, line, role, extra);
            }
        };
        const visit = (value, key) => {
            if (Array.isArray(value)) {
                for (const item of value) visit(item, key);
            } else if (value && typeof value === 'object') {
                for (const [name, inner] of Object.entries(value)) {
                    if (!SKIPPED.has(name)) visit(inner, name);
                }
            } else if (typeof value === 'string') {
                field(value, key);
            }
        };
        visit(doclet, '');
    }
    // The tool drops a comment that no doclet holds.
    // In a comment that a doclet holds, a line whose word the tool drops is no row.
    // `inferLines` judges the link definitions.
    for (const [file, list] of comments) {
        for (const comment of list) {
            const lines = [...comment.lines].filter(([, info]) => info.kind === 'marked');
            if (!lines.some(([line]) => held.has(marks.word(file, line)))) {
                stats.dropped++;
                continue;
            }
            stats.documented++;
            for (const [line, info] of lines) {
                if (roles.get(file, line)) continue;
                if (errored.has(marks.word(file, line))) stats.errored++;
                else stats.droppedLines++;
            }
        }
    }
    for (const [file, list] of comments) marks.inferLines(list, file, roles);
    marks.writeRows(roles, files, '/dev/stdout');
    process.stderr.write(`STATS ${JSON.stringify(stats)}\n`);
    fs.rmSync(work, { recursive: true, force: true });
}

main();
