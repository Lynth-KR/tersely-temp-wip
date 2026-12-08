"""Compares the Go doc comment reader of Tersely with `go/doc/comment`.

Run it from the root of the repository:

```sh
python3 -m differential.go.run --out ~/differential-out --corpus go-stdlib
python3 -m differential.go.run --out ~/differential-out --fuzz 2000 --seed 1
```

The oracle is the helper in `helper/`, which runs in the image `localhost/tersely-docdiff-go:1.27.4`.
"""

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
IMAGE = container.image("go", "1.27.4")
BATCH = 100


def is_directive(row: dict | None) -> bool:
    """Reports whether `row` is a directive such as `//go:noinline`, which Tersely turns into a blank row."""
    return row is not None and not row["text"].strip() and row["source"].strip() not in ("", "//")


def in_run_with_directive(oracle, row: dict, rows) -> bool:
    """Reports whether a directive lies in the run of rows with text that holds the row."""
    for step in (-1, 1):
        line = oracle.line + step
        while (other := rows.get((oracle.path, line))) is not None:
            if is_directive(other):
                return True
            if not other["text"].strip():
                break
            line += step
    return False


# Go reads the `/* */` comment and the `//` lines after it as one comment, and Tersely reads two blocks.
# A `*/` that ends a text, such as the one in `{{/* a comment */}}` of `text/template`, is the cause too.
TWO_BLOCKS = {"go/src/cmd/compile/doc.go", "go/src/text/template/doc.go"}


def excuses(source: Path) -> list[Excuse]:
    """Returns the known differences.
    `source` is the folder that holds the paths of the rows."""
    cgo: dict[str, bool] = {}

    def has_cgo(path: str) -> bool:
        if path not in cgo:
            cgo[path] = 'import "C"' in (source / path).read_text(encoding="utf-8", errors="replace")
        return cgo[path]

    return [
        Excuse(
            "Go drops a directive such as //go:noinline from the text, and a row cannot be dropped, so Tersely reads"
            " it as blank",
            lambda oracle, row, rows: oracle.role == "markup" and is_directive(row),
        ),
        Excuse(
            "Go joins the rows around a directive, and Tersely reads the blank row of the directive as the end of a"
            " paragraph",
            in_run_with_directive,
        ),
        Excuse(
            'Tersely extracts the preamble of `import "C"` as C code and not as a comment, so it has no rows',
            lambda oracle, row, rows: row is None and has_cgo(oracle.path),
        ),
        Excuse(
            "Tersely reads the `/* */` comment and the `//` lines after it as two blocks",
            lambda oracle, row, rows: oracle.path in TWO_BLOCKS and row is not None and row["format"] == "comment",
        ),
    ]


def oracle_rows(source: Path, roots: list[str], out: Path, timeout: float) -> Outcome:
    """Runs the helper in the container over `roots` of `source`, and writes the rows to `out`."""
    script = 'cd /helper && go build -o /tmp/godocroles . && cd /work && exec /tmp/godocroles "$@"'
    mounts = {HERE / "helper": "/helper", source: "/work"}
    return container.run_in(
        IMAGE,
        ["sh", "-c", script, "godocroles", *roots],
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
    report = compare(read_oracle(out / "oracle.jsonl"), read_tersely(out / "tersely.jsonl"), excuses(source))
    (out / "report.txt").write_text("\n".join(report.lines()) + "\n", encoding="utf-8")
    print(f"{name}: {report.summary()}")
    # The excused rows are in the report file only.
    shown = [text for text in report.lines(limit=20)[1:] if not text.startswith("excused: ")]
    if shown:
        print("\n".join(shown))
    return "clean" if report.clean else "differs"


def main() -> int:
    args = cli.parser(__doc__.splitlines()[0]).parse_args()
    out = cli.output_folder(args, "go")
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
            # The helper and Tersely run on the folder, so a hang keeps the whole batch.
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
