#!/bin/sh
set -eu
d=$(mktemp -d); cd "$d"
cat > a.js <<'EOC'
/**
 * Adds numbers. *emphasis* and `code`.
 *
 *     indented code
 *
 * @param {number} a - first
 * @returns {number} sum
 */
function add(a, b) { return a + b; }
EOC
cat > a.ts <<'EOC'
/**
 * Adds numbers.
 *
 * ```ts
 * add(1, 2)
 * ```
 * @param a - first
 * @returns sum
 */
export function add(a: number, b: number): number { return a + b; }
EOC
echo '{"compilerOptions":{"strict":true,"target":"es2022","module":"nodenext"},"include":["a.ts"]}' > tsconfig.json
echo '{"plugins":["plugins/markdown"]}' > md.json
echo "== jsdoc -X (default)"; jsdoc -X a.js | head -40
echo "== jsdoc -X (plugins/markdown)"; jsdoc -X -c md.json a.js | grep -n -E 'description|<em>|<code>|<pre>' | head
jsdoc -X a.js | grep -q '"description"' && jsdoc -X -c md.json a.js | grep -q '<em>emphasis</em>' && echo "SMOKE OK jsdoc"
echo "== typedoc --json"; typedoc --name smoke --tsconfig tsconfig.json --entryPoints a.ts --json out.json --skipErrorChecking >/dev/null
node -e 'const j=require("./out.json");const f=j.children[0];console.log(JSON.stringify(f.signatures[0].comment,null,1))' | head -40
grep -q 'add(1, 2)' out.json && echo "SMOKE OK typedoc"
