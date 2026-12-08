"""Gives the role of each line of the doc comments of C and C++ files, as Doxygen reads them.

It runs inside `localhost/tersely-docdiff-doxygen:1.18.0` as `python3 roles.py ROOT...`.
The sources are under the current folder, and the helper writes one JSON object for each line to the standard output.

The XML of Doxygen has no line numbers of comments.
So the helper copies the sources and appends the word `tsly<k>z` to each comment line that has text.
`k` counts these lines over the whole run (`common/marker.py` names the word).
Doxygen reads the copies, and the helper reads in which element of the XML each word lands.
A word in a `programlisting`, a `verbatim` or a formula makes the line code.
A word in other text makes it prose, and a word that no element holds makes it markup.
A fence of Markdown gets no word, because a word after the closing fence keeps the block open.
Its row has the role of the nearest line of its comment that has a word, when that line is code, and markup otherwise.
The helper gives no row for a comment of which no word appears.
Doxygen did not attach that comment to anything, or the comment holds markup only.
It writes the number of these comments to the standard error.
"""

import json
import re
import shutil
import subprocess
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

SOURCE = re.compile(r"\.(?:c|cc|cpp|cxx|h|hh|hpp|hxx)$")
WORD = re.compile(r"\btsly(\d+)z\b")
FENCE = re.compile(r"^[\s/*!<]*(?:```|~~~)")
CODE_TAGS = {
    "programlisting",
    "verbatim",
    "preformatted",
    "formula",
    "dot",
    "msc",
    "plantuml",
    "mermaid",
    "htmlonly",
    "xmlonly",
    "latexonly",
    "rtfonly",
    "manonly",
    "docbookonly",
}
DOXYFILE = """\
INPUT = {input}
OUTPUT_DIRECTORY = {output}
RECURSIVE = YES
FILE_PATTERNS = *.c *.cc *.cpp *.cxx *.h *.hh *.hpp *.hxx
GENERATE_HTML = NO
GENERATE_LATEX = NO
GENERATE_XML = YES
XML_PROGRAMLISTING = NO
EXTRACT_ALL = YES
EXTRACT_PRIVATE = YES
EXTRACT_STATIC = YES
EXTRACT_ANON_NSPACES = YES
ENABLE_PREPROCESSING = NO
QUIET = YES
WARNINGS = NO
"""


def marked(lines: list[str], first: int) -> tuple[list[str], list[tuple[int, int]], int]:
    """Appends the words to the lines of the doc comments of one file.

    It returns the new lines, the doc comments as (first line, last line) with 1-based lines, and the next number.
    A doc comment is a block comment of `/**` or `/*!`, or a run of lines with `///` or `//!`.
    """
    out = list(lines)
    comments: list[tuple[int, int]] = []
    number = first
    # `inside` is None outside a block comment, and "doc" or "plain" inside one.
    inside = None
    start = 0
    run_end = 0
    for index, text in enumerate(lines):
        line = index + 1
        if inside is None:
            match = re.search(r"/\*[*!](?!/)|/\*", text)
            slashes = re.search(r"//[/!]", text)
            if match and not (slashes and slashes.start() < match.start()):
                inside = "doc" if match.group(0) != "/*" else "plain"
                start = line
                at = match.end()
            elif slashes and not text[slashes.end() :].startswith("/"):
                content = text[slashes.end() :].lstrip("<").strip()
                if content and not content.startswith(("```", "~~~")):
                    out[index] = text.rstrip() + f" tsly{number}z"
                    number += 1
                if run_end == line - 1 and comments and comments[-1][1] == line - 1:
                    comments[-1] = (comments[-1][0], line)
                else:
                    comments.append((line, line))
                run_end = line
                continue
            else:
                continue
        else:
            at = 0
        end = text.find("*/", at)
        body = text[at : end if end >= 0 else len(text)]
        content = re.sub(r"^[\s<]*\*?", "", body).strip()
        if inside == "doc" and content and not content.startswith(("```", "~~~")):
            out[index] = text[: at + len(body)].rstrip() + f" tsly{number}z" + (text[end:] if end >= 0 else "")
            number += 1
        if end >= 0:
            if inside == "doc":
                comments.append((start, line))
            inside = None
    return out, comments, number


def contexts(root: Path) -> dict[int, set[str]]:
    """Reads the XML files and returns the contexts of each word number: `code` or `prose`."""
    found: dict[int, set[str]] = {}

    def note(text: str | None, code: bool) -> None:
        for number in WORD.findall(text or ""):
            found.setdefault(int(number), set()).add("code" if code else "prose")

    def walk(element: ET.Element, code: bool) -> None:
        inside = code or element.tag in CODE_TAGS
        note(element.text, inside)
        for child in element:
            walk(child, inside)
            note(child.tail, inside)

    for path in sorted(root.glob("*.xml")):
        if path.name != "index.xml":
            walk(ET.parse(path).getroot(), False)
    return found


def main() -> int:
    work = Path("/work")
    marked_root = Path("/tmp/marked")
    shutil.rmtree(marked_root, ignore_errors=True)
    where: dict[int, tuple[str, int]] = {}
    files: list[tuple[str, list[tuple[int, int]], list[str]]] = []
    number = 1
    for root in sys.argv[1:]:
        base = work / root
        paths = [base] if base.is_file() else sorted(path for path in base.rglob("*") if path.is_file())
        for path in paths:
            if not SOURCE.search(path.name):
                continue
            relative = path.relative_to(work).as_posix()
            lines = path.read_text(encoding="utf-8", errors="replace").split("\n")
            out, comments, after = marked(lines, number)
            for index, (old, new) in enumerate(zip(lines, out, strict=True)):
                if old != new:
                    where[int(WORD.findall(new)[-1])] = (relative, index + 1)
            number = after
            target = marked_root / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text("\n".join(out), encoding="utf-8")
            files.append((relative, comments, out))
    Path("/tmp/Doxyfile").write_text(DOXYFILE.format(input=marked_root, output="/tmp/out"), encoding="utf-8")
    run = subprocess.run(["doxygen", "/tmp/Doxyfile"], capture_output=True, text=True, check=False)
    sys.stderr.write(run.stderr[-2000:])
    if run.returncode != 0:
        return run.returncode
    found = contexts(Path("/tmp/out/xml"))
    dropped = 0
    for relative, comments, lines in files:
        for first, last in comments:
            words = [int(n) for text in lines[first - 1 : last] for n in WORD.findall(text)]
            if words and not any(word in found for word in words):
                dropped += 1
                continue
            if not words:
                continue
            roles: dict[int, str | None] = {}
            for line in range(first, last + 1):
                numbers = WORD.findall(lines[line - 1])
                if numbers:
                    kinds = found.get(int(numbers[-1]), set())
                    roles[line] = "code" if "code" in kinds else "prose" if kinds else "markup"
                elif FENCE.match(lines[line - 1]):
                    roles[line] = None
            for line, role in roles.items():
                if role is None:
                    near = [roles[other] for other in (line - 1, line + 1) if roles.get(other)]
                    role = "code" if "code" in near else "markup"
                sys.stdout.write(json.dumps({"path": relative, "line": line, "role": role}) + "\n")
    sys.stderr.write(f"dropped comments: {dropped}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
