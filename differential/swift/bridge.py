"""Joins the symbol graphs of the Swift compiler with the roles of the helper `docroles`.

It runs inside the image of the Swift tools, with the Python of the image.
`extract` reads the doc comments of the symbol graphs and writes them as the input of `docroles`.
`merge` maps the rows of `docroles` back to the lines of the source files and writes the roles file of the oracle.

```sh
bridge.py extract GRAPHS BASE > comments.jsonl
docroles < comments.jsonl > rows.jsonl
bridge.py merge comments.jsonl rows.jsonl BASE > oracle.jsonl
```

`GRAPHS` is the folder of the `*.symbols.json` files.
`BASE` is the folder that the paths of the rows are relative to.
"""

import json
import sys
import urllib.parse
from pathlib import Path


def extract(graphs: Path, base: Path, out) -> None:
    """Writes one line `{id, path, lines, at}` for each doc comment of the graphs.

    `lines` are the texts of the comment lines as the compiler gives them, and `at` holds their `[line, character]`.
    The function writes a comment that several graphs hold once.
    """
    seen = set()
    number = 0
    for file in sorted(graphs.glob("*.symbols.json")):
        for symbol in json.loads(file.read_text(encoding="utf-8"))["symbols"]:
            comment = symbol.get("docComment")
            if not comment or not comment["lines"] or "uri" not in comment:
                continue
            path = Path(urllib.parse.unquote(urllib.parse.urlparse(comment["uri"]).path))
            try:
                relative = path.relative_to(base)
            except ValueError:
                continue
            if ".build" in relative.parts:
                continue
            first = comment["lines"][0]["range"]["start"]
            key = (relative.as_posix(), first["line"], first["character"])
            if key in seen:
                continue
            seen.add(key)
            number += 1
            lines = comment["lines"]
            record = {
                "id": number,
                "path": relative.as_posix(),
                "lines": [line["text"] for line in lines],
                "at": [[line["range"]["start"]["line"], line["range"]["start"]["character"]] for line in lines],
            }
            out.write(json.dumps(record, ensure_ascii=False) + "\n")


def merge(comments: Path, rows: Path, base: Path, out) -> None:
    """Writes the roles file: the rows of `docroles` at the lines and the columns of the source files.

    The graph gives the column of a line in bytes, and the file gets the column in characters.
    A line whose text differs from the source at that place goes to the error output and no row follows.
    """
    known = {}
    with comments.open(encoding="utf-8") as lines:
        for text in lines:
            if text.strip():
                record = json.loads(text)
                known[record["id"]] = record
    sources: dict[str, list[bytes]] = {}
    bad = 0
    with rows.open(encoding="utf-8") as lines:
        for text in lines:
            if not text.strip():
                continue
            result = json.loads(text)
            record = known[result["id"]]
            path = record["path"]
            if path not in sources:
                sources[path] = (base / path).read_bytes().split(b"\n")
            for row in result["rows"]:
                line, character = record["at"][row["i"] - 1]
                source = sources[path][line]
                expected = record["lines"][row["i"] - 1].encode("utf-8")
                if source[character : character + len(expected)] != expected:
                    bad += 1
                    continue
                before = len(source[:character].decode("utf-8", errors="replace"))
                role = {"path": path, "line": line + 1, "role": row["role"], "why": row["why"]}
                if row.get("start") is not None:
                    role["start"] = before + row["start"]
                out.write(json.dumps(role, ensure_ascii=False) + "\n")
    if bad:
        print(f"{bad} lines differ from their place in the source", file=sys.stderr)


def main() -> int:
    mode, *rest = sys.argv[1:]
    if mode == "extract":
        extract(Path(rest[0]), Path(rest[1]), sys.stdout)
    elif mode == "merge":
        merge(Path(rest[0]), Path(rest[1]), Path(rest[2]), sys.stdout)
    else:
        raise SystemExit(f"unknown mode {mode}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
