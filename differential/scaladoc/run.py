"""Compares the Scaladoc reader of Tersely with Scala 3 Scaladoc and Scala 2.13 Scaladoc.

Run it from the root of the repository:

```sh
python3 -m differential.scaladoc.run --out ~/differential-out --corpus
python3 -m differential.scaladoc.run --out ~/differential-out --fuzz 2000 --seed 1
```

`scaladoc-style = "markdown"` runs against Scala 3 with its default syntax, and `"wiki"` against Scala 2.13.
The oracle is `oracle.py`, which runs the tools in the image `localhost/tersely-docdiff-jvm`.
"""

import json
import shutil
import sys
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from ..common import cli, corpus, tersely
from ..common.compare import compare
from ..common.fuzz import Fuzz
from ..common.schema import read_oracle, read_tersely
from . import excuses, generate, oracle, standin

HERE = Path(__file__).resolve().parent
# The corpus that each style reads: the wiki of Scala 2 on Cats, and the Markdown of Scala 3 on its own library.
STYLES = {"cats": "wiki", "scala3-library": "markdown"}
# A batch holds at most this many files and doc comments, so that a run of a tool stays short.
BATCH_FILES = 150
BATCH_COMMENTS = 2500
JOBS = 2


def batches(files: dict[str, str]) -> list[dict[str, str]]:
    """Splits `files` into batches by the number of files and of doc comments."""
    out: list[dict[str, str]] = []
    batch: dict[str, str] = {}
    comments = 0
    for path in sorted(files):
        count = len(standin.doc_comments(files[path]))
        if batch and (len(batch) >= BATCH_FILES or comments + count > BATCH_COMMENTS):
            out.append(batch)
            batch, comments = {}, 0
        batch[path] = files[path]
        comments += count
    if batch:
        out.append(batch)
    return out


def write_config(out: Path, style: str) -> Path:
    path = out / f"scaladoc-{style}.toml"
    path.write_text(f'scaladoc-style = "{style}"\n', encoding="utf-8")
    return path


def compare_tree(source: Path, roots: list[str], out: Path, args, name: str, style: str) -> str:
    """Compares the two tools on the `.scala` files under `roots` of `source`, and writes the report under `out`.

    It returns `clean`, `differs`, `failed` or `hung`.
    """
    out.mkdir(parents=True, exist_ok=True)
    files = {}
    for root in roots:
        for path in sorted((source / root).rglob("*.scala")):
            files[path.relative_to(source).as_posix()] = path.read_text(encoding="utf-8", errors="replace")
    work = out / "work"
    runs = batches(files)
    print(f"{name}: {len(files)} files in {len(runs)} batches")
    with ThreadPoolExecutor(JOBS) as pool:
        results = list(
            pool.map(
                lambda item: oracle.run_batch(item[1], style, work / f"b{item[0]:03d}", args.timeout), enumerate(runs)
            )
        )
    rows = []
    for number, result in enumerate(results):
        if result.timed_out or result.log:
            print(f"{name}: batch {number} failed or hung: {result.log or 'time limit'}: see {work / f'b{number:03d}'}")
            return "hung" if result.timed_out else "failed"
        rows += result.rows
    rejected = [path for result in results for path in result.rejected]
    lost = [path for result in results for path in result.lost]
    (out / "unread.txt").write_text(
        "".join(f"rejected by the compiler: {p}\n" for p in rejected) + "".join(f"no page: {p}\n" for p in lost),
        encoding="utf-8",
    )
    with (out / "oracle.jsonl").open("w", encoding="utf-8") as lines:
        for row in rows:
            lines.write(json.dumps(row, ensure_ascii=False) + "\n")
    notes = {(row["path"], row["line"]): row for row in rows}
    config = write_config(out, style)
    done = tersely.run_roles(
        roots, cwd=source, out=out / "tersely.jsonl", timeout=args.timeout, tersely=args.tersely, config=config
    )
    if done.timed_out or done.returncode != 0:
        print(f"{name}: tersely failed or hung: see {out / 'tersely.err'}")
        return "hung" if done.timed_out else "failed"
    # The rows of Tersely of other files than `.scala`, which the oracle does not read, are extra rows.
    report = compare(read_oracle(out / "oracle.jsonl"), read_tersely(out / "tersely.jsonl"), excuses.excuses(notes))
    families = Counter(excuses.family(item, notes, style) for item in report.different)
    lines = report.lines()
    lines[1:1] = [f"different {count}: {family}" for family, count in families.most_common()]
    (out / "report.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"{name}: {report.summary()}; rejected {len(rejected)}, no page {len(lost)}")
    print("\n".join(f"different {count}: {family}" for family, count in families.most_common()))
    shown = [text for text in report.lines(limit=20)[1:] if not text.startswith("excused: ")]
    if shown:
        print("\n".join(shown))
    return "clean" if report.clean else "differs"


def main() -> int:
    args = cli.parser(__doc__.splitlines()[0]).parse_args()
    out = cli.output_folder(args, "scaladoc")
    ok = True
    if args.corpus is not None:
        for item in corpus.load(HERE / "corpora.toml"):
            if args.corpus and item.name not in args.corpus:
                continue
            source = corpus.fetch(item, out / "corpora")
            ok &= compare_tree(source, [item.root], out / item.name, args, item.name, STYLES[item.name]) == "clean"
    if args.fuzz:
        fuzz = Fuzz(out / "fuzz", args.timeout)
        made = generate.files(args.fuzz, args.seed)
        names = sorted(made)
        size = BATCH_FILES
        clean = 0
        for style in oracle.STYLES:
            for start in range(0, len(names), size):
                batch = {name: made[name] for name in names[start : start + size]}
                case = fuzz.case(f"{style}-seed{args.seed}-{start:06d}", batch)
                status = compare_tree(case, ["."], out / "fuzz" / case.name, args, case.name, style)
                if status == "hung":
                    print(f"kept the hung batch: {fuzz.keep_hung(case, 'a process hit the time limit')}")
                elif status != "clean":
                    print(f"kept the batch: {case}")
                else:
                    fuzz.discard(case)
                    shutil.rmtree(out / "fuzz" / case.name, ignore_errors=True)
                ok &= status == "clean"
                clean += status == "clean"
        print(f"fuzz: {clean} batches clean, seed {args.seed}")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
