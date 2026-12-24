"""Merges the labels of two labelers into the set of `tests/judge`.

Usage: `python3 tools/judge/merge.py --draw DIR --labels A B [--decided FILE] [--tersely BIN] [--config CONFIG]`.

`DIR` is the folder of `draw.py`, and `A` and `B` are the outputs of two labelers: id, label and note, tab-separated.
The command prints how often the two agree.
A line where they differ, or that either calls `unsure`, needs a label in `FILE` (id and label, tab-separated).
Without such a label for each, the command writes `DIR/disagreements.md` with the source around each line and stops.
That file shows no output of the judgment, so the one who decides cannot tune the labels to it.
Otherwise it adds each line with its run to `tests/judge/lines/<license>.tsv`, and rewrites the part of `REUSE.toml`
that names the projects of those files.
The run is the rows of the comment around the line that reach the judgment without a blank row between them.
"""

import argparse
import collections
from pathlib import Path

import common
from draw import show

BEGIN = "# The tool `tools/judge/merge.py` writes the annotations from here to its line of end."
END = "# The tool `tools/judge/merge.py` writes the annotations up to here."


def labels(path: Path) -> dict[int, str]:
    """Returns the label of each id of the output of a labeler."""
    out = {}
    for line in path.read_text().splitlines():
        fields = line.split("\t")
        if len(fields) >= 2 and fields[0].strip().isdigit():
            out[int(fields[0])] = fields[1].strip()
    return out


def main() -> None:
    """Runs the command line."""
    parser = argparse.ArgumentParser()
    parser.add_argument("--draw", type=Path, required=True)
    parser.add_argument("--labels", type=Path, nargs=2, required=True)
    parser.add_argument("--decided", type=Path)
    parser.add_argument("--tersely", type=Path, default=common.REPO / "target" / "release" / "tersely")
    parser.add_argument("--config", type=Path)
    args = parser.parse_args()
    items = [line.rstrip("\n").split("\t", 7) for line in (args.draw / "items.tsv").open()]
    first, second = (labels(path) for path in args.labels)
    missing = [int(item[0]) for item in items if int(item[0]) not in first or int(item[0]) not in second]
    if missing:
        raise SystemExit(f"a labeler gave no label to {missing[:10]}")
    agree = sum(first[int(item[0])] == second[int(item[0])] for item in items)
    print(f"the labelers agree on {agree} of {len(items)} lines")
    decided = labels(args.decided) if args.decided else {}
    final, open_lines = {}, []
    for item in items:
        number = int(item[0])
        label = decided.get(number) or (first[number] if first[number] == second[number] else None)
        if label in common.LABELS:
            final[number] = label
        else:
            open_lines.append(item)
    if open_lines:
        parts = [f"{len(open_lines)} lines need a label in a file for `--decided`: id and label, tab-separated.\n\n"]
        for item in open_lines:
            number, path, _, _, line, _, _, text = item
            parts.append(show(int(number), Path(path), int(line), start_of(Path(path), int(line), text), text))
        (args.draw / "disagreements.md").write_text("".join(parts))
        raise SystemExit(f"{len(open_lines)} lines need a decision: see {args.draw / 'disagreements.md'}")
    add(items, final, args.tersely, args.config, args.draw)
    write_reuse()


def start_of(path: Path, line: int, text: str) -> int:
    """Returns the byte offset of `text` in the line `line` of `path`."""
    source = path.read_text(errors="replace").split("\n")[line - 1]
    at = source.find(text.strip())
    return len(source[: max(at, 0)].encode())


def add(items: list[list[str]], final: dict[int, str], tersely: Path, config: Path | None, cwd: Path) -> None:
    """Adds each item with its label and its run to the files of `tests/judge/lines`."""
    blocks = collections.defaultdict(list)
    for item in items:
        number, path, source, spdx, line, doc, _, _ = item
        rows = common.judge(tersely, config, [Path(path)], cwd)
        target = next(row for row in rows if row["line"] == int(line))
        comment = [row for row in rows if row["comment"] == target["comment"]]
        at = comment.index(target)
        start, end = at, at
        while start > 0 and comment[start - 1]["reached"]:
            start -= 1
        while end + 1 < len(comment) and comment[end + 1]["reached"]:
            end += 1
        head = "\t".join([number, final[int(number)], "doc" if doc == "1" else "plain", source, line])
        run = [(">" if index == at else ".") + "\t" + comment[index]["text"] for index in range(start, end + 1)]
        blocks[spdx].append("# " + head + "\n" + "\n".join(run) + "\n")
    for spdx, added in blocks.items():
        path = common.SET / "lines" / common.license_file(spdx)
        old = path.read_text() if path.exists() else ""
        path.write_text(old + ("\n" if old else "") + "\n".join(added))
    print(f"added {sum(len(b) for b in blocks.values())} lines")


def write_reuse() -> None:
    """Rewrites the part of `REUSE.toml` that names the projects of each file of `tests/judge/lines`."""
    projects = collections.defaultdict(set)
    spdx_of = {}
    for path in sorted((common.SET / "lines").glob("*.tsv")):
        for line in path.read_text().splitlines():
            if line.startswith("# "):
                source = line[2:].split("\t")[3]
                # A repository names its commit after `@`, and a Maven artifact names its group and name first.
                project = source.split("@")[0] if "@" in source else ":".join(source.split(":")[:2])
                projects[path.name].add(project)
        spdx_of[path.name] = path.stem.replace("-OR-", " OR ")
    parts = [
        BEGIN,
        (
            "# The lines of `tests/judge/lines/` are comments of other projects, each under the license that names its "
            "file."
        ),
        "# The header of each line names its project, its commit or version, its path and its line.",
    ]
    for name in sorted(projects):
        holders = ", ".join(f'"The authors of {project}"' for project in sorted(projects[name]))
        parts += [
            "",
            "[[annotations]]",
            f'path = "tests/judge/lines/{name}"',
            'precedence = "override"',
            f"SPDX-FileCopyrightText = [{holders}]",
            f'SPDX-License-Identifier = "{spdx_of[name]}"',
        ]
    parts.append(END)
    reuse = common.REPO / "REUSE.toml"
    text = reuse.read_text()
    block = "\n".join(parts)
    if BEGIN in text:
        text = text[: text.index(BEGIN)] + block + text[text.index(END) + len(END) :]
    else:
        text = text.rstrip("\n") + "\n\n" + block + "\n"
    reuse.write_text(text)


if __name__ == "__main__":
    main()
