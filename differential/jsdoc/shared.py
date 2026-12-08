"""The code that the harnesses of JSDoc and `TypeDoc` share: the helper run, the notes of the oracle, and the excuses.

Both helpers (`helper/jsdocroles.js` and `../typedoc/helper/typedocroles.js`) run in the image
`localhost/tersely-docdiff-node:22.23.5-jsdoc4.0.5-typedoc0.28.20`, and both use `helper/marks.js`.
"""

import json
import re
from pathlib import Path

from ..common import container, tersely
from ..common.compare import Excuse
from ..common.process import Outcome
from ..common.schema import effective_role

HERE = Path(__file__).resolve().parent
IMAGE = container.image("node", "22.23.5-jsdoc4.0.5-typedoc0.28.20")
SKIPPED_FOLDERS = {"node_modules", ".git"}


def source_files(source: Path, root: str, suffixes: tuple[str, ...]) -> list[str]:
    """Returns the paths, relative to `source`, of the files under `root` with one of `suffixes`, sorted."""
    base = source / root
    found = []
    for path in sorted(base.rglob("*")):
        if not path.is_file() or path.suffix not in suffixes:
            continue
        if SKIPPED_FOLDERS & set(path.relative_to(source).parts):
            continue
        found.append(path.relative_to(source).as_posix())
    return found


def helper_rows(
    script: Path,
    arguments: list[str],
    source: Path,
    out: Path,
    timeout: float,
    extra_mounts: dict[Path, str] | None = None,
) -> Outcome:
    """Runs `node script arguments...` in the image with `source` at `/work`, and writes the rows to `out`.

    The script is at `/helper/<name>` and the statistics are in `out.err` as a line `STATS {...}`.
    """
    mounts = {script.parent: "/helper", source: "/work"}
    if script.parent != HERE / "helper":
        mounts[HERE / "helper"] = "/shared"
    mounts.update(extra_mounts or {})
    return container.run_in(
        IMAGE,
        ["node", f"/helper/{script.name}", *arguments],
        timeout=timeout,
        mounts=mounts,
        stdout=out,
        stderr=out.with_suffix(".err"),
    )


def read_stats(err: Path) -> dict:
    """Returns the statistics line that the helper wrote, `{}` when it wrote none."""
    for line in err.read_text(encoding="utf-8", errors="replace").splitlines():
        if line.startswith("STATS "):
            return json.loads(line[len("STATS ") :])
    return {}


def read_notes(oracle: Path) -> dict[tuple[str, int], str]:
    """Returns the note of each row of the oracle that has one, by path and line."""
    notes = {}
    with oracle.open(encoding="utf-8") as lines:
        for text in lines:
            if text.strip():
                data = json.loads(text)
                if "note" in data:
                    notes[(data["path"], data["line"])] = data["note"]
    return notes


def run_tersely(files: list[str], source: Path, out: Path, timeout: float, binary: Path | None, config: Path | None):
    return tersely.run_roles(
        files, cwd=source, out=out, timeout=timeout, tersely=binary, config=config, isolated=config is None
    )


def value_tag_excuse(notes: dict[tuple[str, int], str]) -> Excuse:
    return Excuse(
        "ADR 22: the value of a tag such as `@since`, `@see` or `@author` is markup, where the tool renders its text",
        lambda oracle, row, rows: (
            row is not None
            and row["role"] == "markup"
            and notes.get((oracle.path, oracle.line), "").startswith("value of ")
        ),
    )


def table_excuse(notes: dict[tuple[str, int], str]) -> Excuse:
    return Excuse(
        "ADR 22: a table is markup, because its cells are no sentences",
        lambda oracle, row, rows: (
            row is not None and row["role"] == "markup" and notes.get((oracle.path, oracle.line)) == "table"
        ),
    )


def starts_with_tag(row: dict | None) -> bool:
    return row is not None and re.match(r"\s*@\S", row["text"]) is not None


def joined_comments(row: dict | None, rows) -> bool:
    """Reports whether the block of `row` holds two comments, which Tersely reads as one."""
    if row is None:
        return False
    path, block = row["path"], row["block"]
    opens = 0
    for step in (-1, 1):
        line = row["line"] if step == -1 else row["line"] + 1
        while (other := rows.get((path, line))) is not None and other["block"] == block:
            opens += other["source"].lstrip().startswith("/**")
            line += step
    return opens > 1


JOINED = Excuse(
    "a `*/` row of one comment and the `/**` row of the next give no break, so Tersely reads two comments as one block",
    lambda oracle, row, rows: joined_comments(row, rows),
)


def in_html_pre(row: dict | None, rows) -> bool:
    """Reports whether `row` is in a `<pre>` element that opens on a row of the same block, in HTML of Markdown."""
    if row is None:
        return False
    line = row["line"]
    while (other := rows.get((row["path"], line))) is not None and other["block"] == row["block"]:
        text = other["text"].lower()
        if line != row["line"] and "</pre" in text:
            return False
        if "<pre" in text:
            return True
        line -= 1
    return False


def html_block_excuse() -> Excuse:
    return Excuse(
        "known shared defect: `body_roles` gives an HTML block no role, so a `<pre>` element in Markdown is prose",
        lambda oracle, row, rows: (
            row is not None
            and oracle.role == "code"
            and row["role"] in (None, "prose")
            and row["text"].strip() != ""
            and in_html_pre(row, rows)
        ),
    )


def tag_of(row: dict, rows) -> str | None:
    """Returns the name of the tag whose text holds `row`, `None` when the row is before the first tag."""
    line = row["line"]
    while (other := rows.get((row["path"], line))) is not None and other["block"] == row["block"]:
        found = re.match(r"\s*@(\S+)", other["text"])
        if found:
            return found.group(1)
        line -= 1
    return None


def shapes(report, rows) -> list[str]:
    """Groups the differences of `report` by the two roles, the kind of the row and the tag, most frequent first.

    A group names the first row, so that a reader can look at an example.
    """
    groups: dict[tuple, list] = {}
    for item in report.different:
        row = item.tersely
        if row is None:
            continue
        kind = "tag line" if starts_with_tag(row) else "text"
        key = (item.oracle.role, effective_role(row), kind, tag_of(row, rows))
        groups.setdefault(key, []).append(item)
    lines = []
    for (oracle, mine, kind, tag), items in sorted(groups.items(), key=lambda pair: -len(pair[1])):
        first = items[0]
        where = f"{first.oracle.path}:{first.oracle.line}"
        lines.append(
            f"shape {len(items)}: oracle={oracle} tersely={mine} {kind} of {tag or 'the description'}, as {where}"
        )
    return lines
