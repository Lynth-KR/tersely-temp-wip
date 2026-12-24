"""Draws new lines for the labelers from the pool, and writes the batches that they read.

Usage: `python3 tools/judge/draw.py --pool DIR --per N --seed S --batches B --out DIR`.

Each stratum provides at most `N` new lines.
The draw skips a line whose trimmed text is already in the set or among the drawn lines.
A file provides at most 3 lines.
A project provides at most a quarter of the lines of a stratum, so no project fills it.
`DIR/items.tsv` contains the drawn lines: id, path, source, license, line, doc, stratum and text.
Each `DIR/batch-K.md` shows each line with 4 source lines before and after it.
A comment after code on its line receives a line `Comment text:` with its text.
The labeler labels that text instead of the code.
"""

import argparse
import collections
import random
from pathlib import Path

import common


def main() -> None:
    """Runs the command line."""
    parser = argparse.ArgumentParser()
    parser.add_argument("--pool", type=Path, required=True)
    parser.add_argument("--per", type=int, required=True)
    parser.add_argument("--seed", type=int, required=True)
    parser.add_argument("--batches", type=int, default=2)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    known = {item.text for item in common.labeled()}
    next_id = max((item.id for item in common.labeled()), default=0) + 1
    by_stratum = collections.defaultdict(list)
    for line in (args.pool / "pool.tsv").open(errors="replace"):
        fields = line.rstrip("\n").split("\t", 9)
        by_stratum[fields[7]].append(fields)
    rng = random.Random(args.seed)
    drawn, per_file = [], collections.Counter()
    for stratum in sorted(by_stratum):
        rows = by_stratum[stratum]
        rng.shuffle(rows)
        taken, per_project = 0, collections.Counter()
        for fields in rows:
            if taken >= args.per:
                break
            path, source, text = fields[0], fields[1], fields[9].strip()
            project = source.split(":", 1)[0]
            if text in known or per_file[path] >= 3 or per_project[project] >= max(1, args.per // 4):
                continue
            known.add(text)
            per_file[path] += 1
            per_project[project] += 1
            taken += 1
            drawn.append(fields)
    rng.shuffle(drawn)
    args.out.mkdir(parents=True, exist_ok=True)
    with (args.out / "items.tsv").open("w") as out:
        for offset, fields in enumerate(drawn):
            path, source, spdx, _, number, _, doc, stratum, _, text = fields
            out.write("\t".join([str(next_id + offset), path, source, spdx, number, doc, stratum, text]) + "\n")
    size = -(-len(drawn) // args.batches)
    for batch in range(args.batches):
        parts = []
        for offset in range(batch * size, min(len(drawn), (batch + 1) * size)):
            path, _, _, _, number, start, _, _, _, text = drawn[offset]
            parts.append(show(next_id + offset, Path(path), int(number), int(start), text))
        (args.out / f"batch-{batch + 1}.md").write_text("".join(parts))
    print(f"{len(drawn)} lines from {len(by_stratum)} strata, ids {next_id} to {next_id + len(drawn) - 1}")


def show(number: int, path: Path, line: int, start: int, text: str) -> str:
    """Returns the part of a batch for the line `line` of `path`, whose comment text starts at byte `start`."""
    source = path.read_text(errors="replace").split("\n")
    out = [f"### {number}", "```"]
    for at in range(max(1, line - 4), min(len(source), line + 4) + 1):
        out.append((">> " if at == line else "   ") + source[at - 1][:160].replace("\t", "    "))
    out.append("```")
    # Code before the comment on its line distracts the labeler, so the batch shows the text of the comment separately.
    before = source[line - 1].encode()[:start].decode(errors="replace")
    if before.strip().strip("/*#-;%!") and text.strip():
        out.append(f"Comment text: `{text.strip()}`")
    return "\n".join(out) + "\n\n"


if __name__ == "__main__":
    main()
