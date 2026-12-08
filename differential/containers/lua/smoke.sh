#!/bin/sh
set -eu
d=$(mktemp -d); cd "$d"
mkdir ld && cd ld
cat > m.lua <<'EOC'
--- Module summary line.
-- Second sentence with *emphasis* and `code`.
--
-- @module m

--- Adds two numbers.
--
-- Second paragraph.
--
--     indented code
--
-- @tparam number a first
-- @tparam number b second
-- @treturn number sum
function add(a, b) return a + b end

return {}
EOC
for fmt in plain markdown lunamark; do
  echo "== ldoc format=$fmt"
  cat > config.ld <<EOC
project = 'smoke'
file = 'm.lua'
format = '$fmt'
dir = 'out_$fmt'
EOC
  ldoc . 2>&1 | tail -3
  ls out_$fmt
  grep -o -E '(<em>emphasis</em>|<code>code</code>|\*emphasis\*|Second paragraph|indented code)' out_$fmt/index.html | sort -u
done
grep -q '<em>emphasis</em>' out_markdown/index.html && grep -q 'Second paragraph' out_plain/index.html && echo "SMOKE OK ldoc"
echo "== ldoc --filter pl.pretty.dump (items with lineno)"
ldoc --filter pl.pretty.dump . 2>&1 | head -40
cd ..
mkdir ls && cd ls
cat > a.lua <<'EOC'
---Adds two numbers.
---
---Second paragraph.
---@param a number first
---@param b number second
---@return number sum
function add(a, b) return a + b end

---@class Point
---@field x number x coordinate
---@field y number y coordinate
local Point = {}

return { add = add, Point = Point }
EOC

mkdir out
echo "== LuaLS --doc"
lua-language-server --doc="$PWD" --doc_out_path="$PWD/out" --logpath="$PWD/log" --metapath="$PWD/meta" 2>&1 | tail -3
ls out
head -n 120 out/doc.json
grep -q 'Adds two numbers' out/doc.json && grep -q 'x coordinate' out/doc.json && echo "SMOKE OK luals"
