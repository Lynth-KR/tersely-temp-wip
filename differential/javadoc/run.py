"""Compares the Javadoc reader of Tersely with the compiler of the JDK.

Run it from the root of the repository:

```sh
python3 -m differential.javadoc.run --out ~/differential-out --corpus guava commons-lang3 jdk-java-base
python3 -m differential.javadoc.run --out ~/differential-out --fuzz 3000 --seed 1
```

The oracle is the helper in `helper/`, which runs in the JDK 21 of the image `localhost/tersely-docdiff-jvm:...`.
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
IMAGE = container.image("jvm", "jdk21-scala3.11.0-RC1-20261208-7cb8343-scala2.13.18")
BATCH = 100


def excuses() -> list[Excuse]:
    """Returns the known differences."""
    return [
        Excuse(
            "javac reads a comment that opens with `/***` as a doc comment, and Tersely reads it as a plain comment",
            lambda oracle, row, rows: (
                row is not None and row["format"] == "comment" and row["source"].lstrip().startswith("/***")
            ),
        ),
    ]


def oracle_rows(source: Path, roots: list[str], out: Path, timeout: float) -> Outcome:
    """Runs the helper in the container over `roots` of `source`, and writes the rows to `out`."""
    script = 'mkdir -p /tmp/classes && javac -d /tmp/classes /helper/DocRoles.java && exec java -cp /tmp/classes DocRoles "$@"'
    mounts = {HERE / "helper": "/helper", source: "/work"}
    return container.run_in(
        IMAGE,
        ["sh", "-c", script, "docroles", *roots],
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
    report = compare(read_oracle(out / "oracle.jsonl"), read_tersely(out / "tersely.jsonl"), excuses())
    (out / "report.txt").write_text("\n".join(report.lines()) + "\n", encoding="utf-8")
    print(f"{name}: {report.summary()}")
    # The excused rows are in the report file only.
    shown = [text for text in report.lines(limit=20)[1:] if not text.startswith("excused: ")]
    if shown:
        print("\n".join(shown))
    return "clean" if report.clean else "differs"


def main() -> int:
    args = cli.parser(__doc__.splitlines()[0]).parse_args()
    out = cli.output_folder(args, "javadoc")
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
