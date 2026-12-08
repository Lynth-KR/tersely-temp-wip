"""The oracle of the `LuaCATS` differential test: the role of each row of the doc comments, as `LuaLS` shows it.

`lua-language-server --doc` exports the globals only.
So the build script `helper/docscript.lua` walks the doc comments of every file instead.
It prints what `core.hover.description` gives for each, which is the text that the hover shows.
Three runs make the rows:

1. `scan` lists the lines that doc comments cover.
   It lists the text of each tail comment and description line, with its place.
2. A copy of the tree gets the unique word `tsly<file>x<line>z` at the end of each of those text lines.
   `describe` prints the hover descriptions of the copy.
   The word of a line lands in a description when the hover shows the line, and a head without text gets no word.
3. `helper/mdcode.js` reads each description as CommonMark (markdown-it) and says which lines are code.
   The reader takes the words away first, so a word cannot change a code fence.

The role of a row is `prose` when its word lands in a paragraph of a description.
It is `code` when the word lands in a code block, and `markup` otherwise.
The role is `markup` when `LuaLS` shows the line in no description, or the line is only a head (a tag, a type, a name).
A text that the AST has and no description shows stays `markup` and has a note, which an excuse reads.
"""

import json
import re
import shutil
from dataclasses import dataclass, field
from pathlib import Path

from ..common import container
from ..common.process import Outcome
from ..common.schema import OracleRow, write_oracle

HERE = Path(__file__).resolve().parent
LUA_IMAGE = container.image("lua", "ldoc-e1dff24-luals-a58fc7b")
NODE_IMAGE = container.image("node", "22.23.5-jsdoc4.0.5-typedoc0.28.20")
MARK = re.compile(r"[ \t]*tsly(\d+)x(\d+)z")
BLANK = re.compile(r"^\s*-{2,}\s*$")
RESULT = "TSLY\t"
HTML = "known shared defect: body_roles gives an HTML block no role"


def word(file_index: int, line: int) -> str:
    return f"tsly{file_index}x{line}z"


@dataclass
class Result:
    """What one oracle run gives for a tree."""

    rows: list[OracleRow] = field(default_factory=list)
    # The notes by (path, line): why the oracle has no display for a text that LuaLS keeps.
    notes: dict[tuple[str, int], str] = field(default_factory=dict)
    failure: str | None = None
    # Counts for the README.
    stats: dict[str, int] = field(default_factory=dict)


def split_lines(data: str) -> list[str]:
    """Splits `data` into lines that keep their ends, at `\\n`, `\\r\\n` and `\\r` only, as the server does."""
    return re.findall(r"[^\r\n]*(?:\r\n|\n|\r)|[^\r\n]+", data)


def lua_files(tree: Path) -> list[str]:
    return sorted(str(path.relative_to(tree)) for path in tree.rglob("*.lua") if path.is_file())


def read_lines(output: Path) -> list[dict]:
    """Reads the result lines of a run of the server, which also prints progress text."""
    found = []
    for text in output.read_text(encoding="utf-8", errors="replace").splitlines():
        at = text.find(RESULT)
        if at >= 0:
            found.append(json.loads(text[at + len(RESULT) :]))
    return found


def run_server(tree: Path, mode: str, out: Path, timeout: float) -> Outcome:
    script = (
        f"TSLY_MODE={mode} exec lua-language-server --doc=/work --doc_out_path=/tmp --logpath=/tmp/log"
        " --metapath=/tmp/meta --configpath=/helper/luarc.json"
    )
    return container.run_in(
        LUA_IMAGE,
        ["sh", "-c", script],
        timeout=timeout,
        mounts={tree: "/work", HERE / "helper": "/helper"},
        stdout=out,
        stderr=out.with_suffix(".err"),
    )


def enum_lines(lines: list[str], text: dict) -> list[int]:
    """Returns the lines that the comment of a value of `---|` comes from, or none when the lines do not fit.

    The comment is the text of the value line after its `#`.
    When plain lines come before the value line, the comment is those lines.
    """
    pieces = text["text"].split("\n")
    row = text["from"]

    def ends(number: int, piece: str) -> bool:
        return 1 <= number <= len(lines) and lines[number - 1].rstrip().endswith(piece.rstrip())

    if len(pieces) == 1 and ends(row, pieces[0]):
        return [row]
    first = row - len(pieces)
    if all(ends(first + index, piece) for index, piece in enumerate(pieces)):
        return list(range(first, row))
    return []


def text_lines(lines: list[str], scan: dict) -> dict[int, dict]:
    """Returns the comment text of each line that has one, from the texts of a scan."""
    found: dict[int, dict] = {}
    for text in scan.get("texts", []):
        numbers = enum_lines(lines, text) if text["kind"] == "enum" else range(text["from"], text["to"] + 1)
        for number in numbers:
            if 1 <= number <= len(lines) and not BLANK.match(lines[number - 1]) and text["text"].strip():
                found.setdefault(number, text)
    return found


def mark_tree(tree: Path, marked: Path, scans: dict[str, dict], names: list[str]) -> None:
    """Copies the Lua files of `tree` to `marked`, with a word at the end of each line that has comment text."""
    shutil.rmtree(marked, ignore_errors=True)
    marked.mkdir(parents=True)
    for index, name in enumerate(names):
        data = (tree / name).read_bytes().decode("utf-8", errors="surrogateescape")
        lines = split_lines(data)
        bare = [line.rstrip("\r\n") for line in lines]
        for number in text_lines(bare, scans.get(name, {})):
            lines[number - 1] = (
                bare[number - 1] + " " + word(index, number) + lines[number - 1][len(bare[number - 1]) :]
            )
        target = marked / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes("".join(lines).encode("utf-8", errors="surrogateescape"))


def line_kinds(descriptions: list[str], out: Path, timeout: float) -> list[str] | str:
    """Returns a string of line kinds for each description, or the reason why markdown-it did not run."""
    folder = out / "markdown"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "texts.json").write_text(json.dumps(descriptions), encoding="utf-8")
    made = container.run_in(
        NODE_IMAGE,
        ["node", "/helper/mdcode.js", "/in/texts.json"],
        timeout=timeout,
        mounts={HERE / "helper": "/helper", folder: "/in"},
        workdir="/in",
        stdout=out / "markdown.json",
        stderr=out / "markdown.err",
    )
    if made.timed_out or made.returncode != 0:
        return f"markdown-it failed or hung: see {out / 'markdown.err'}"
    return json.loads((out / "markdown.json").read_text(encoding="utf-8"))


def byte_to_char(line: str, offset: int) -> int:
    """Turns a byte offset of the line into a character offset."""
    return len(line.encode("utf-8", errors="surrogateescape")[:offset].decode("utf-8", errors="replace"))


def tail_start(line: str, text: dict) -> int | None:
    """Returns the 1-based character column where the text of a tail comment starts in `line`."""
    raw = line.rstrip("\r\n").encode("utf-8", errors="surrogateescape")
    segment = raw[text["col"] : text["end_col"]]
    at = segment.find(text["text"].encode("utf-8"))
    if at < 0:
        return None
    return byte_to_char(line, text["col"] + at) + 1


def build(tree: Path, out: Path, timeout: float) -> Result:
    """Runs the three steps on `tree` and returns the rows.

    `out` holds the logs and the copy of the tree.
    """
    out.mkdir(parents=True, exist_ok=True)
    result = Result()
    names = lua_files(tree)
    made = run_server(tree, "scan", out / "scan.out", timeout)
    if made.timed_out or made.returncode != 0:
        result.failure = f"the scan of the server failed or hung: see {out / 'scan.err'}"
        return result
    scans = {item["file"]: item for item in read_lines(out / "scan.out") if item["kind"] == "scan"}
    marked = out / "marked"
    mark_tree(tree, marked, scans, names)
    made = run_server(marked, "describe", out / "describe.out", timeout)
    if made.timed_out or made.returncode != 0:
        result.failure = f"the description run of the server failed or hung: see {out / 'describe.err'}"
        return result
    descriptions = sorted({item["desc"] for item in read_lines(out / "describe.out") if item["kind"] == "desc"})
    # markdown-it reads each description without the words.
    kinds = line_kinds([MARK.sub("", text) for text in descriptions], out, timeout) if descriptions else []
    if isinstance(kinds, str):
        result.failure = kinds
        return result
    seen: dict[tuple[int, int], set[str]] = {}
    for text, line_kinds_of in zip(descriptions, kinds, strict=True):
        for number, line in enumerate(text.split("\n")):
            for file_index, source_line in MARK.findall(line):
                seen.setdefault((int(file_index), int(source_line)), set()).add(line_kinds_of[number])
    shown = 0
    for index, name in enumerate(names):
        scan = scans.get(name)
        if scan is None:
            continue
        lines = [
            line.rstrip("\r\n")
            for line in split_lines((tree / name).read_bytes().decode("utf-8", errors="surrogateescape"))
        ]
        texts = text_lines(lines, scan)
        for number in sorted(set(scan["lines"]) | set(texts)):
            if not 1 <= number <= len(lines) or BLANK.match(lines[number - 1]) or not lines[number - 1].strip():
                continue
            role, start = "markup", None
            text = texts.get(number)
            if text is not None:
                kinds_here = seen.get((index, number), set())
                if "p" in kinds_here or (text["kind"] == "enum" and "c" in kinds_here):
                    # The hover lists the comment of a value of `---|` in a code block that it makes itself.
                    role = "prose"
                    if text["kind"] == "tail":
                        start = tail_start(lines[number - 1], text)
                    elif text["kind"] == "enum" and text["from"] == number and "\n" not in text["text"]:
                        start = lines[number - 1].rstrip().rfind(text["text"].rstrip()) + 1
                    shown += 1
                elif "c" in kinds_here:
                    role = "code"
                    shown += 1
                elif kinds_here:
                    shown += 1
                    if "h" in kinds_here:
                        result.notes[(name, number)] = HTML
                elif text["kind"] == "comment" and text["text"].removeprefix("-").startswith("@"):
                    pass
                elif text["kind"] == "comment" and not text["bound"]:
                    result.notes[(name, number)] = "LuaLS binds the comment to no symbol, so no hover shows it"
                elif text["kind"] == "comment":
                    result.notes[(name, number)] = (
                        "LuaLS keeps the description line, and no hover description shows it,"
                        " for example the lines before a `@field` that has a tail"
                    )
                else:
                    result.notes[(name, number)] = (
                        f"LuaLS keeps the tail of a tag ({text['owner']}), and no hover description shows it"
                    )
            result.rows.append(OracleRow(name, number, role, start))
    result.stats = {
        "files": len(names),
        "files with doc comments": len(scans),
        "rows": len(result.rows),
        "rows with a text shown": shown,
        "rows with a text that no description shows": len(result.notes),
        "descriptions": len(descriptions),
    }
    write_oracle(out / "oracle.jsonl", result.rows)
    (out / "notes.json").write_text(
        json.dumps({f"{path}:{line}": note for (path, line), note in sorted(result.notes.items())}, indent=1),
        encoding="utf-8",
    )
    return result
