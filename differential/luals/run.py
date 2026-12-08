"""Compares the LuaCATS reader of Tersely with `lua-language-server`.

Run it from the root of the repository:

```sh
python3 -m differential.luals.run --out ~/differential-out --corpus
python3 -m differential.luals.run --out ~/differential-out --fuzz 2000 --seed 1
```

The oracle is `oracle.py`, which runs `LuaLS` and markdown-it in two images.
They are `localhost/tersely-docdiff-lua:ldoc-e1dff24-luals-a58fc7b` and
`localhost/tersely-docdiff-node:22.23.5-jsdoc4.0.5-typedoc0.28.20`.
"""

import re
import shutil
import sys
from collections import Counter
from pathlib import Path

from ..common import cli, corpus, tersely
from ..common.compare import Excuse, compare
from ..common.fuzz import Fuzz
from ..common.schema import effective_role, read_tersely
from . import generate, oracle

HERE = Path(__file__).resolve().parent
BATCH = 100

# The tags whose value is a version, a date, a name or a reference are markup in every format (ADR 22).
VALUE_TAG = re.compile(r"\s*---\s*@(since|version|date|author|copyright|see|sa|license|api)\b")


# The tags that the documentation generator of Neovim reads, and LuaLS does not.
PROJECT_TAG = re.compile(r"\s*---\s?@(nodoc|inlinedoc|brief|since|eval)\b")
# A cast in a block comment: `--[[@as T]]`.
BLOCK_CAST = re.compile(r"--\[=*\[@")


def is_plain_comment(row: dict | None) -> bool:
    """Reports whether Tersely reads the row as a plain comment that starts with no `---` and is no cast."""
    return (
        row is not None
        and row["format"] == "comment"
        and not row["source"].lstrip().startswith("---")
        and BLOCK_CAST.search(row["source"]) is None
    )


def around(row: dict, rows) -> list[dict]:
    """Returns the rows of the run of comment lines that holds `row`."""
    found = [row]
    for step in (-1, 1):
        line = row["line"] + step
        while (other := rows.get((row["path"], line))) is not None and other["source"].lstrip().startswith("--"):
            found.append(other)
            line += step
    return found


def classify(oracle_row, row: dict | None, rows) -> str:
    """Names the cause of a difference that no excuse covers.

    `README.md` lists the classes.
    """
    if row is None:
        return "no row"
    source = row["source"]
    mine = effective_role(row)
    if row["format"] == "comment" and BLOCK_CAST.search(source):
        return "a cast in a block comment is no LuaCATS"
    if any(re.match(r"\s*-{4,}", other["source"]) for other in around(row, rows)):
        return "a line of four dashes or more"
    if row["format"] == "comment" and source.lstrip().startswith("---"):
        return "a block with no known tag is no LuaCATS"
    if re.match(r"\s*--@", source):
        return "a `--@` row in the block"
    if oracle_row.role == mine == "prose":
        if row["start"] is not None and source[row["start"] - 1 : row["start"]] in ('"', "'"):
            return "the start of a quoted tail"
        if re.search(r"@class\s+[\w.]+<", source):
            return "the start of a tail after the generics of a class"
        return "the start of a tail, other"
    if oracle_row.role == "markup" and mine == "prose" and re.match(r"\s*---\s*\|", source):
        return "the comment of a value of `---|`"
    if oracle_row.role == "code" and mine == "prose":
        return "an indented row after a tail or a tag, which LuaLS starts a code block with"
    return "other"


def excuses(notes: dict[tuple[str, int], str]) -> list[Excuse]:
    """Returns the known differences.

    `notes` holds the texts that the oracle cannot place.
    """
    return [
        Excuse(
            "LuaLS reads a plain `--` comment as a description too, and Tersely reads it as a plain comment, which no doc"
            " format decides",
            lambda oracle_row, row, rows: is_plain_comment(row),
        ),
        Excuse(
            "a tag of the documentation generator of Neovim, which LuaLS does not know and Tersely does not take as LuaCATS",
            lambda oracle_row, row, rows: (
                row is not None and row["format"] == "comment" and PROJECT_TAG.match(row["source"]) is not None
            ),
        ),
        Excuse(
            "ADR 22: a tag whose value is a version, a date, a name or a reference is markup, also where LuaLS shows its text",
            lambda oracle_row, row, rows: (
                oracle_row.role in ("prose", "code")
                and row is not None
                and effective_role(row) == "markup"
                and VALUE_TAG.match(row["source"]) is not None
            ),
        ),
        Excuse(
            "ADR 22: a table is markup, because its cells are no sentences",
            lambda oracle_row, row, rows: (
                oracle_row.role == "prose"
                and row is not None
                and effective_role(row) == "markup"
                and "|" in row["source"]
            ),
        ),
        *[
            Excuse(
                reason,
                lambda oracle_row, row, rows, reason=reason: notes.get((oracle_row.path, oracle_row.line)) == reason,
            )
            for reason in sorted(set(notes.values()))
        ],
    ]


def compare_tree(source: Path, out: Path, args, name: str) -> str:
    """Compares the two tools on the Lua files of `source` and writes the report under `out`.

    It returns `clean`, `differs`, `failed` or `hung`.
    """
    out.mkdir(parents=True, exist_ok=True)
    made = oracle.build(source, out, args.timeout)
    if made.failure:
        print(f"{name}: {made.failure}")
        return "failed"
    done = tersely.run_roles(["."], cwd=source, out=out / "tersely.jsonl", timeout=args.timeout, tersely=args.tersely)
    if done.timed_out or done.returncode != 0:
        print(f"{name}: tersely failed or hung: see {out / 'tersely.err'}")
        return "hung" if done.timed_out else "failed"
    tersely_rows = read_tersely(out / "tersely.jsonl")
    report = compare(made.rows, tersely_rows, excuses(made.notes))
    stats = ", ".join(f"{key} {value}" for key, value in made.stats.items())
    by_path = {(row["path"], row["line"]): row for row in tersely_rows}
    labels = [classify(item.oracle, item.tersely, by_path) for item in report.different]
    class_lines = [f"class {count}: {label}" for label, count in Counter(labels).most_common()]
    text = report.lines()
    labelled = iter(labels)
    for index, line in enumerate(text):
        if line.startswith("different: ") and not re.match(r"different: \d+ more", line):
            text[index] = f"different [{next(labelled)}]: {line[len('different: ') :]}"
    (out / "report.txt").write_text("\n".join([stats, text[0], *class_lines, *text[1:]]) + "\n", encoding="utf-8")
    print(f"{name}: {report.summary()} ({stats})")
    shown = [text for text in report.lines(limit=20)[1:] if not text.startswith("excused: ")]
    shown = [*class_lines, *shown]
    if shown:
        print("\n".join(shown))
    return "clean" if report.clean else "differs"


def main() -> int:
    args = cli.parser(__doc__.splitlines()[0]).parse_args()
    out = cli.output_folder(args, "luals")
    ok = True
    if args.corpus is not None:
        wanted = args.corpus
        for item in corpus.load(HERE / "corpora.toml"):
            if wanted and item.name not in wanted:
                continue
            source = corpus.fetch(item, out / "corpora") / item.root
            ok &= compare_tree(source, out / item.name, args, item.name) == "clean"
    if args.fuzz:
        fuzz = Fuzz(out / "fuzz", args.timeout)
        made = generate.files(args.fuzz, args.seed)
        names = sorted(made)
        clean = 0
        for start in range(0, len(names), BATCH):
            batch = {name: made[name] for name in names[start : start + BATCH]}
            case = fuzz.case(f"seed{args.seed}-{start:06d}", batch)
            status = compare_tree(case, out / "fuzz" / case.name, args, case.name)
            if status == "hung":
                print(f"kept the hung batch: {fuzz.keep_hung(case, 'a process hit the time limit')}")
            elif status != "clean":
                print(f"kept the batch: {case}")
            else:
                fuzz.discard(case)
                shutil.rmtree(out / "fuzz" / case.name, ignore_errors=True)
            ok &= status == "clean"
            clean += status == "clean"
        print(f"fuzz: {clean} of {len(range(0, len(names), BATCH))} batches clean, seed {args.seed}")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
