"""Compares the TypeScript doc comment reader of Tersely with `TypeDoc` 0.28.20.

Run it from the root of the repository:

```sh
python3 -m differential.typedoc.run --out ~/differential-out --corpus zod
python3 -m differential.typedoc.run --out ~/differential-out --fuzz 1000 --seed 1
```

The oracle is `helper/typedocroles.js`, which runs `typedoc --json` in the image
`localhost/tersely-docdiff-node:22.23.5-jsdoc4.0.5-typedoc0.28.20`.
It shares `marks.js` and the excuses with `differential/jsdoc/`.
"""

import shutil
import sys
from pathlib import Path

from ..common import cli, corpus
from ..common.compare import Excuse, compare
from ..common.fuzz import Fuzz
from ..common.schema import read_oracle, read_tersely
from ..jsdoc import generate, shared

HERE = Path(__file__).resolve().parent
BATCH = 100
SUFFIXES = (".ts", ".tsx", ".mts", ".cts")


def excuses(notes: dict[tuple[str, int], str]) -> list[Excuse]:
    """Returns the known differences."""
    return [shared.value_tag_excuse(notes), shared.table_excuse(notes), shared.JOINED, shared.html_block_excuse()]


def compare_tree(source: Path, files: list[str], out: Path, args, name: str) -> str:
    """Compares the two tools on `files` of `source`, and writes the report under `out`.

    It returns `clean`, `differs`, `failed` or `hung`.
    """
    out.mkdir(parents=True, exist_ok=True)
    oracle = out / "oracle.jsonl"
    made = shared.helper_rows(HERE / "helper" / "typedocroles.js", files, source, oracle, args.timeout)
    if made.timed_out or made.returncode != 0:
        print(f"{name}: the oracle failed or hung: see {oracle.with_suffix('.err')}")
        return "hung" if made.timed_out else "failed"
    mine = out / "tersely.jsonl"
    done = shared.run_tersely(files, source, mine, args.timeout, args.tersely, None)
    if done.timed_out or done.returncode != 0:
        print(f"{name}: tersely failed or hung: see {mine.with_suffix('.err')}")
        return "hung" if done.timed_out else "failed"
    notes = shared.read_notes(oracle)
    rows = read_tersely(mine)
    report = compare(read_oracle(oracle), rows, excuses(notes))
    stats = shared.read_stats(oracle.with_suffix(".err"))
    by_line = {(row["path"], row["line"]): row for row in rows}
    lines = [f"stats of the helper: {stats}", *shared.shapes(report, by_line), *report.lines()]
    (out / "report.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"{name}: {report.summary()}")
    print(f"{name}: helper {stats}")
    shown = [text for text in report.lines(limit=20)[1:] if not text.startswith("excused: ")]
    if shown:
        print("\n".join(shown))
    return "clean" if report.clean else "differs"


def main() -> int:
    args = cli.parser(__doc__.splitlines()[0]).parse_args()
    out = cli.output_folder(args, "typedoc")
    ok = True
    if args.corpus is not None:
        for item in corpus.load(HERE / "corpora.toml"):
            if args.corpus and item.name not in args.corpus:
                continue
            source = corpus.fetch(item, out / "corpora")
            files = shared.source_files(source, item.root, SUFFIXES)
            ok &= compare_tree(source, files, out / item.name, args, item.name) == "clean"
    if args.fuzz:
        fuzz = Fuzz(out / "fuzz", args.timeout)
        made = generate.files(args.fuzz, args.seed, ts=True)
        names = sorted(made)
        clean = 0
        batches = range(0, len(names), BATCH)
        for start in batches:
            batch = {name: made[name] for name in names[start : start + BATCH]}
            case = fuzz.case(f"seed{args.seed}-{start:06d}", batch)
            status = compare_tree(case, sorted(batch), out / "fuzz" / case.name, args, case.name)
            if status == "hung":
                print(f"kept the hung batch: {fuzz.keep_hung(case, 'a process hit the time limit')}")
            elif status != "clean":
                print(f"kept the batch: {case}")
            else:
                fuzz.discard(case)
                shutil.rmtree(out / "fuzz" / case.name, ignore_errors=True)
            ok &= status == "clean"
            clean += status == "clean"
        print(f"fuzz: {clean} of {len(batches)} batches clean, seed {args.seed}")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
