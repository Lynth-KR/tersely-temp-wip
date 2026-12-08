// Gives the kind of each line of some Markdown texts, as markdown-it reads them with the CommonMark preset.
// Run it as `node mdcode.js texts.json`, with a JSON array of strings.
// It prints a JSON array with one string for each text, and one character for each line of the text:
// - `c` is a line of a fenced or indented code block.
// - `p` is a line of a paragraph or a heading.
// - `h` is a line of an HTML block.
// - `r` is a thematic break.
// - `-` is a line that no block holds: a blank line or a link reference definition.
const fs = require('fs');
const MarkdownIt = require('/usr/local/lib/node_modules/typedoc/node_modules/markdown-it');

const kinds = {
  fence: 'c',
  code_block: 'c',
  paragraph_open: 'p',
  heading_open: 'p',
  html_block: 'h',
  hr: 'r',
};

const md = new MarkdownIt('commonmark');
const texts = JSON.parse(fs.readFileSync(process.argv[2], 'utf8'));
const out = texts.map((text) => {
  const lines = text.split('\n').map(() => '-');
  for (const token of md.parse(text, {})) {
    const kind = kinds[token.type];
    if (kind && token.map) {
      for (let line = token.map[0]; line < token.map[1] && line < lines.length; line++) {
        lines[line] = kind;
      }
    }
  }
  return lines.join('');
});
console.log(JSON.stringify(out));
