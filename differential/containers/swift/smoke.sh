#!/bin/sh
set -eu
d=$(mktemp -d); cd "$d"
echo "== toolchain"; swift --version 2>&1 | head -2
echo "== docc: $(cat /opt/docc-source.txt)"; command -v docc; /usr/local/bin/docc --version 2>&1 | head -3 || true
echo "== mdparse"
cat > c.md <<'EOC'
Adds two numbers.

- Parameter a: first
- Returns: the sum

> Note: careful.

```swift
add(1, 2)
```
EOC
mdparse < c.md | tee mdparse.out
grep -q 'Paragraph' mdparse.out && grep -q 'CodeBlock' mdparse.out && echo "SMOKE OK mdparse"
echo "== docc convert"
mkdir Tiny.docc
cat > Tiny.docc/Tiny.md <<'EOC'
# Tiny

Overview paragraph with ``Symbol`` text.

## Topics

```swift
let x = 1
```
EOC
docc convert Tiny.docc --fallback-display-name Tiny --fallback-bundle-identifier org.example.Tiny --output-path out 2>&1 | tail -5
ls out/data/documentation 2>/dev/null
python3 -c 'import json;print(json.dumps(json.load(open("out/data/documentation/tiny.json")),indent=1))' | head -60
grep -q 'Overview paragraph' out/data/documentation/tiny.json && echo "SMOKE OK docc"
echo "== docroles"
printf '%s\n' '{"id":1,"lines":["Adds two numbers.","","- Returns: the sum"]}' | docroles | tee docroles.out
grep -q '"why":"head"' docroles.out && echo "SMOKE OK docroles"
