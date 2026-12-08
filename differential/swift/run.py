"""Compares the Swift doc comment reader of Tersely with the compiler, swift-markdown and `DocC`.

Run it from the root of the repository:

```sh
python3 -m differential.swift.run --out ~/differential-out --corpus swift-argument-parser
python3 -m differential.swift.run --out ~/differential-out --fuzz 1000 --seed 1
```

The oracle is the helper `docroles` and the symbol graph of the compiler, in the image
`localhost/tersely-docdiff-swift:2026-12-01-a`.
"""

import json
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
IMAGE = container.image("swift", "2026-12-01-a")
BATCH = 100

# `swift package dump-symbol-graph` builds the package and writes the symbol graphs of all its modules.
# The minimum access level `private` keeps the comments of every declaration.
PACKAGE = """set -e
cp -rL --no-preserve=mode /src /tmp/w
cd "/tmp/w/$1"
swift package dump-symbol-graph --minimum-access-level private --skip-synthesized-members >&2
python3 /helper/bridge.py extract .build/out/symbolgraph /tmp/w > /tmp/comments.jsonl
docroles < /tmp/comments.jsonl > /tmp/rows.jsonl
python3 /helper/bridge.py merge /tmp/comments.jsonl /tmp/rows.jsonl /tmp/w
"""

# The generated files form one module, because a symbol graph needs a module.
# The paths are absolute, because the graph gives the path of a relative file as a host name.
FILES = """set -e
cp -rL --no-preserve=mode /src /tmp/w
cd /tmp/w
mkdir /tmp/graphs
swiftc -parse-as-library -module-name Fuzz -emit-module -emit-module-path /tmp/Fuzz.swiftmodule \
  -emit-symbol-graph -emit-symbol-graph-dir /tmp/graphs -symbol-graph-minimum-access-level private \
  $(find /tmp/w -name '*.swift' | sort) >&2
python3 /helper/bridge.py extract /tmp/graphs /tmp/w > /tmp/comments.jsonl
docroles < /tmp/comments.jsonl > /tmp/rows.jsonl
python3 /helper/bridge.py merge /tmp/comments.jsonl /tmp/rows.jsonl /tmp/w
"""


def excuses(whys: dict[tuple[str, int], str]) -> list[Excuse]:
    """Returns the known differences.
    `whys` tells which rule of the helper gave each row of the oracle."""

    def why(oracle) -> str | None:
        return whys.get((oracle.path, oracle.line))

    return [
        Excuse(
            "known shared defect: `body_roles` gives an HTML block no role",
            lambda oracle, row, rows: why(oracle) == "html" and row is not None,
        ),
        Excuse(
            "DocC extracts the text of the row and never renders it, and Tersely has no role for dropped text",
            lambda oracle, row, rows: why(oracle) == "dropped" and row is not None,
        ),
    ]


def oracle_rows(source: Path, root: str | None, out: Path, timeout: float) -> Outcome:
    """Runs the oracle in the container over `root` of `source` (the files of `source` when `root` is `None`).
    It writes the rows to `out`."""
    script, args = (FILES, []) if root is None else (PACKAGE, [root])
    return container.run_in(
        IMAGE,
        ["sh", "-c", script, "swiftroles", *args],
        timeout=timeout,
        mounts={HERE: "/helper", source: "/src"},
        workdir="/tmp",
        stdout=out,
        stderr=out.with_suffix(".err"),
    )


def read_whys(path: Path) -> dict[tuple[str, int], str]:
    with path.open(encoding="utf-8") as lines:
        return {(row["path"], row["line"]): row["why"] for row in map(json.loads, lines) if "why" in row}


def compare_tree(source: Path, root: str | None, out: Path, args, name: str) -> str:
    """Compares the two tools on `root` of `source` and writes the report under `out`.

    It returns `clean`, `differs`, `failed` or `hung`.
    """
    out.mkdir(parents=True, exist_ok=True)
    made = oracle_rows(source, root, out / "oracle.jsonl", args.timeout)
    if made.timed_out or made.returncode != 0:
        print(f"{name}: the oracle failed or hung: see {out / 'oracle.err'}")
        return "hung" if made.timed_out else "failed"
    done = tersely.run_roles(
        [root or "."], cwd=source, out=out / "tersely.jsonl", timeout=args.timeout, tersely=args.tersely
    )
    if done.timed_out or done.returncode != 0:
        print(f"{name}: tersely failed or hung: see {out / 'tersely.err'}")
        return "hung" if done.timed_out else "failed"
    report = compare(
        read_oracle(out / "oracle.jsonl"),
        read_tersely(out / "tersely.jsonl"),
        excuses(read_whys(out / "oracle.jsonl")),
    )
    (out / "report.txt").write_text("\n".join(report.lines()) + "\n", encoding="utf-8")
    print(f"{name}: {report.summary()}")
    # The excused rows are in the report file only.
    shown = [text for text in report.lines(limit=20)[1:] if not text.startswith("excused: ")]
    if shown:
        print("\n".join(shown))
    return "clean" if report.clean else "differs"


def main() -> int:
    args = cli.parser(__doc__.splitlines()[0]).parse_args()
    out = cli.output_folder(args, "swift")
    ok = True
    if args.corpus is not None:
        for item in corpus.load(HERE / "corpora.toml"):
            if args.corpus and item.name not in args.corpus:
                continue
            source = corpus.fetch(item, out / "corpora")
            ok &= compare_tree(source, item.root, out / item.name, args, item.name) == "clean"
    if args.fuzz:
        fuzz = Fuzz(out / "fuzz", args.timeout)
        made = generate.files(args.fuzz, args.seed)
        names = sorted(made)
        clean = 0
        for start in range(0, len(names), BATCH):
            batch = {name: made[name] for name in names[start : start + BATCH]}
            case = fuzz.case(f"seed{args.seed}-{start:06d}", batch)
            # The compiler and Tersely run on the folder, so a hang keeps the whole batch.
            status = compare_tree(case, None, out / "fuzz" / case.name, args, case.name)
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
