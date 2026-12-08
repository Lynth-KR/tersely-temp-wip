"""Compares the Doxygen reader of Tersely with Doxygen 1.18.0.

Run it from the root of the repository:

```sh
python3 -m differential.doxygen.run --out ~/differential-out --corpus fmt
python3 -m differential.doxygen.run --out ~/differential-out --fuzz 300 --seed 1
```

The oracle is the helper in `helper/`, which runs Doxygen in the image `localhost/tersely-docdiff-doxygen:1.18.0`.
"""

import re
import shutil
import sys
from pathlib import Path

from ..common import cli, container, corpus, tersely
from ..common.compare import Excuse, compare
from ..common.fuzz import Fuzz
from ..common.process import Outcome
from ..common.schema import read_oracle, read_tersely
from . import generate

HERE = Path(__file__).resolve().parent
IMAGE = container.image("doxygen", "1.18.0")
BATCH = 50

MARKER = re.compile(r"^\s*(?:///<?|//!<?|/\*[*!]<?|\*(?!/))?\s*")
VALUE = re.compile(
    r"[@\\](?:author|authors|copyright|date|headerfile|see|sa|seealso|since|version|satisfies|verifies)\b"
)
COMMAND = re.compile(r"[@\\][A-Za-z]+(?:\[[^\]]*\]|\{[^}]*\})?(?:\s+\S+)?\s*")
TAGS = re.compile(r"(?:</?[A-Za-z][^<>]*>\s*)+")
BEGIN = re.compile(
    r"[@\\](?:code|verbatim|htmlonly|latexonly|xmlonly|manonly|rtfonly|docbookonly|dot|msc|startuml|mermaid)\b"
)
GRAPH = re.compile(r"[@\\](dot|msc|startuml|mermaid|enddot|endmsc|enduml|endmermaid)\b")
TARGET = re.compile(r"\]\([^)]*$|<a\s[^>]*$")


def content(row: dict | None) -> str:
    """Returns the source of a row of Tersely without its comment marker."""
    return MARKER.sub("", row["source"]).strip() if row else ""


def value_paragraph(oracle, row, rows) -> bool:
    """Reports whether the row is a value command, or a row of its paragraph."""
    line = oracle.line
    while (other := rows.get((oracle.path, line))) is not None and content(other):
        if VALUE.match(content(other)):
            return True
        if content(other).startswith(("@", "\\")) and line != oracle.line:
            return False
        line -= 1
    return False


def in_graph(oracle, row, rows) -> bool:
    """Reports whether the row lies in a `\\dot`, `\\msc`, `\\startuml` or `\\mermaid` block."""
    for line in range(oracle.line - 1, 0, -1):
        other = rows.get((oracle.path, line))
        if other is None:
            return False
        found = GRAPH.search(content(other))
        if found:
            return not found.group(1).startswith("end")
    return False


EXCUSES: list[Excuse] = [
    Excuse(
        "ADR 22: the value of @see, @since, @author and the like is markup, and Doxygen renders it as text",
        lambda oracle, row, rows: oracle.role == "prose" and row is not None and value_paragraph(oracle, row, rows),
    ),
    Excuse(
        "the word of the helper is the only text of a row that holds a command with its words, or HTML tags",
        lambda oracle, row, rows: (
            oracle.role == "prose"
            and row is not None
            and (COMMAND.fullmatch(content(row)) is not None or TAGS.fullmatch(content(row)) is not None)
        ),
    ),
    Excuse(
        "the word of the helper is the first line of the verbatim block that a begin command opens",
        lambda oracle, row, rows: oracle.role == "code" and row is not None and BEGIN.match(content(row)) is not None,
    ),
    Excuse(
        "Doxygen keeps the text of \\dot, \\msc, \\startuml and \\mermaid out of the XML",
        lambda oracle, row, rows: oracle.role == "markup" and row is not None and in_graph(oracle, row, rows),
    ),
    Excuse(
        "the word of the helper ends a row inside a link target, where it is no text",
        lambda oracle, row, rows: (
            oracle.role == "markup" and row is not None and TARGET.search(content(row)) is not None
        ),
    ),
]


def oracle_rows(source: Path, roots: list[str], out: Path, timeout: float) -> Outcome:
    """Runs the helper in the container over `roots` of `source`, and writes the rows to `out`."""
    mounts = {HERE / "helper": "/helper", source: "/work"}
    return container.run_in(
        IMAGE,
        ["python3", "/helper/roles.py", *roots],
        timeout=timeout,
        mounts=mounts,
        stdout=out,
        stderr=out.with_suffix(".err"),
    )


def compare_tree(source: Path, roots: list[str], out: Path, args, name: str) -> str:
    """Compares the two tools on `roots` of `source` and writes the report under `out`.

    It returns `clean`, `differs`, `failed` or `hung`.
    """
    out.mkdir(parents=True, exist_ok=True)
    made = oracle_rows(source, roots, out / "oracle.jsonl", args.timeout)
    if made.timed_out or made.returncode != 0:
        print(f"{name}: the oracle failed or hung: see {out / 'oracle.err'}")
        return "hung" if made.timed_out else "failed"
    done = tersely.run_roles(roots, cwd=source, out=out / "tersely.jsonl", timeout=args.timeout, tersely=args.tersely)
    if done.timed_out or done.returncode != 0:
        print(f"{name}: tersely failed or hung: see {out / 'tersely.err'}")
        return "hung" if done.timed_out else "failed"
    report = compare(read_oracle(out / "oracle.jsonl"), read_tersely(out / "tersely.jsonl"), EXCUSES)
    (out / "report.txt").write_text("\n".join(report.lines()) + "\n", encoding="utf-8")
    print(f"{name}: {report.summary()} in {made.seconds:.0f} seconds of Doxygen")
    shown = [text for text in report.lines(limit=20)[1:] if not text.startswith("excused: ")]
    if shown:
        print("\n".join(shown))
    return "clean" if report.clean else "differs"


def main() -> int:
    args = cli.parser(__doc__.splitlines()[0]).parse_args()
    out = cli.output_folder(args, "doxygen")
    ok = True
    if args.corpus is not None:
        wanted = args.corpus
        for item in corpus.load(HERE / "corpora.toml"):
            if wanted and item.name not in wanted:
                continue
            source = corpus.fetch(item, out / "corpora")
            ok &= compare_tree(source, [item.root], out / item.name, args, item.name) == "clean"
    if args.fuzz:
        fuzz = Fuzz(out / "fuzz", args.timeout)
        made = generate.files(args.fuzz, args.seed)
        names = sorted(made)
        clean = 0
        for start in range(0, len(names), BATCH):
            batch = {name: made[name] for name in names[start : start + BATCH]}
            case = fuzz.case(f"seed{args.seed}-{start:06d}", batch)
            status = compare_tree(case, ["."], out / "fuzz" / case.name, args, case.name)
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
