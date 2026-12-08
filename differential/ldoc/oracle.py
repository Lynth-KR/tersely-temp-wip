"""Turns the pages that LDoc renders into the role of each marked comment line.

`helper/ldocroles.lua` runs LDoc on files with the word `tsly<line>z` at the end of each comment line.
It prints frames.
This module reads the frames and the HTML pages, and finds where each word lands:

- A word inside a `<pre>` is code.
  The block of `@usage`, and the code of a Markdown format, are `<pre>`.
- A word in a name or a type of the template is markup.
  The template shows them in `<span class="parameter">`, `<span class="types">` and `<dt>`.
- A word in the other text of a page is prose.
  This is the summary, the description, the text of a `@param`, a `@return` and the value of a tag that the template
  shows through `M(...)`.
- A word that no page holds comes from a dropped line, and the row says `markup`.
  LDoc keeps no value of the tag, or no item for the comment.
  The notes of the rows tell a dropped line from a line that sits in a name.

The summary table at the top of a page repeats each summary, and the navigation lists the modules.
The oracle skips both, because the detail of the item holds the same text.
"""

import json
import re
from dataclasses import dataclass, field
from html.parser import HTMLParser
from pathlib import Path

from ..common import marker
from ..common.schema import OracleRow

VOID = {"br", "hr", "img", "meta", "link", "input"}


@dataclass
class Frame:
    path: str
    status: str
    marked: list[int]
    heads: list[int]
    errors: str
    pages: dict[str, str] = field(default_factory=dict)


def parse_frames(data: bytes) -> list[Frame]:
    """Reads the output of the helper."""
    frames = []
    position = 0
    frame: Frame | None = None

    def line() -> str:
        nonlocal position
        end = data.index(b"\n", position)
        text = data[position:end].decode("utf-8", errors="replace")
        position = end + 1
        return text

    def block(size: int) -> str:
        nonlocal position
        text = data[position : position + size].decode("utf-8", errors="replace")
        position += size + 1
        return text

    while position < len(data):
        head, _, rest = line().partition(" ")
        match head:
            case "FILE":
                frame = Frame(rest, "", [], [], "")
                frames.append(frame)
            case "STATUS":
                frame.status = rest
            case "MARKED":
                frame.marked = [int(number) for number in rest.split(",") if number]
            case "HEADS":
                frame.heads = [int(number) for number in rest.split(",") if number]
            case "ERR":
                frame.errors = block(int(rest))
            case "PAGE":
                name, _, size = rest.rpartition(" ")
                frame.pages[name] = block(int(size))
            case "END":
                frame = None
            case "":
                continue
            case _:
                raise ValueError(f"the helper gave an unknown line {head!r}")
    return frames


class _Pages(HTMLParser):
    """Collects the roles of the words in a page."""

    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.stack: list[tuple[str, dict]] = []
        self.roles: dict[int, set[str]] = {}
        self.titles: set[int] = set()

    def handle_starttag(self, tag, attrs):
        if tag not in VOID:
            self.stack.append((tag, dict(attrs)))

    def handle_startendtag(self, tag, attrs):
        pass

    def handle_endtag(self, tag):
        for index in range(len(self.stack) - 1, -1, -1):
            if self.stack[index][0] == tag:
                del self.stack[index:]
                return

    def role(self) -> str | None:
        """Returns the role of the text at the current place, or `None` when the page repeats it elsewhere."""
        names = [tag for tag, _ in self.stack]
        classes = [attrs.get("class", "").split() for _, attrs in self.stack]
        if "head" in names or "title" in names:
            return None
        if any(attrs.get("id") == "navigation" for _, attrs in self.stack):
            return None
        if any(tag == "td" and ("summary" in kind or "name" in kind) for tag, kind in zip(names, classes)):
            return None
        if "pre" in names:
            return "code"
        if any(
            (tag == "h2" and "section-header" in kind)
            or (tag == "a" and "h2" in names and ("name" in attrs or attrs.get("href", "").startswith("#")))
            for (tag, attrs), kind in zip(self.stack, classes)
        ):
            return "title"
        if "dt" in names or any(
            tag == "span" and ("parameter" in kind or "types" in kind) for tag, kind in zip(names, classes)
        ):
            return "markup"
        return "prose"

    def handle_data(self, data):
        numbers = marker.lines_in(data)
        if not numbers:
            return
        role = self.role()
        if role == "title":
            self.titles.update(numbers)
            role = "markup"
        if role is not None:
            for number in numbers:
                self.roles.setdefault(number, set()).add(role)


def classify(page: str) -> tuple[dict[int, set[str]], set[int]]:
    """Returns the roles of each marked line that the page holds, and the lines that sit in a title.

    A title is the heading of a section.
    It holds the name of the section, and the summary of a `@section` comment.
    """
    parser = _Pages()
    parser.feed(page)
    parser.close()
    return parser.roles, parser.titles


# A word can land in two kinds of place, and the oracle takes the kind that the first of these names.
PRIORITY = ("code", "markup", "prose")


def frame_rows(frame: Frame) -> tuple[list[OracleRow], dict[int, str]]:
    """Returns the oracle rows of a frame, and the notes about the rows.

    A note has the key of a line and says `head`, `dropped`, `title` or `conflict`.
    `head` is a line with the head of a tag only, and `dropped` is a line that no page holds.
    """
    found: dict[int, set[str]] = {}
    titles: set[int] = set()
    for page in frame.pages.values():
        roles_of, in_titles = classify(page)
        titles |= in_titles
        for number, roles in roles_of.items():
            found.setdefault(number, set()).update(roles)
    rows = []
    notes = {}
    for number in frame.heads:
        rows.append(OracleRow(frame.path, number, "markup"))
        notes[number] = "head"
    for number in frame.marked:
        roles = found.get(number)
        if not roles:
            rows.append(OracleRow(frame.path, number, "markup"))
            notes[number] = "dropped"
            continue
        if len(roles) > 1:
            notes[number] = "conflict " + "+".join(sorted(roles))
        elif number in titles:
            notes[number] = "title"
        rows.append(OracleRow(frame.path, number, next(role for role in PRIORITY if role in roles)))
    rows.sort(key=lambda row: row.line)
    return rows, notes


def write_rows(path: Path, frames: list[Frame]) -> tuple[list[Frame], dict[tuple[str, int], str], set[tuple[str, int]]]:
    """Writes the oracle rows of the frames that LDoc ran well to `path` as JSON Lines.

    It returns the frames that failed, the notes by `(path, line)`, and the keys of all rows.
    """
    failed = []
    notes: dict[tuple[str, int], str] = {}
    keys: set[tuple[str, int]] = set()
    with path.open("w", encoding="utf-8") as out:
        for frame in frames:
            if frame.status != "ok" or not frame.pages:
                failed.append(frame)
                continue
            rows, frame_notes = frame_rows(frame)
            for row in rows:
                data = {"path": row.path, "line": row.line, "role": row.role}
                note = frame_notes.get(row.line)
                if note:
                    data["note"] = note
                    notes[(row.path, row.line)] = note
                keys.add((row.path, row.line))
                out.write(json.dumps(data, ensure_ascii=False) + "\n")
    return failed, notes, keys


def error_summary(frame: Frame) -> str:
    """Returns the last line of the log of LDoc that tells why it failed."""
    lines = [text for text in frame.errors.splitlines() if text.strip() and not re.match(r"^(reading|output)", text)]
    return lines[-1] if lines else frame.status
