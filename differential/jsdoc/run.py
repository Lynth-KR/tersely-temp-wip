"""Compares the JavaScript doc comment reader of Tersely with JSDoc 4.0.5, in both styles of `js-doc-style`.

Run it from the root of the repository:

```sh
python3 -m differential.jsdoc.run --out ~/differential-out --corpus lodash jsdoc-lib
python3 -m differential.jsdoc.run --out ~/differential-out --fuzz 2000 --seed 1
python3 -m differential.jsdoc.run --out ~/differential-out --fuzz 500 --style jsdoc-markdown
```

The oracle is `helper/jsdocroles.js`, which runs `jsdoc -X` in the image
`localhost/tersely-docdiff-node:22.23.5-jsdoc4.0.5-typedoc0.28.20`.
The style `jsdoc` runs JSDoc as it is, and the style `jsdoc-markdown` runs it with the plugin `plugins/markdown`.
"""

import shutil
import sys
from pathlib import Path

from ..common import cli, corpus
from ..common.compare import Excuse, compare
from ..common.fuzz import Fuzz
from ..common.schema import read_oracle, read_tersely
from . import generate, shared

HERE = Path(__file__).resolve().parent
STYLES = ("jsdoc", "jsdoc-markdown")
BATCH = 100
SUFFIXES = (".js", ".mjs", ".cjs", ".jsx")


def excuses(notes: dict[tuple[str, int], str], style: str) -> list[Excuse]:
    """Returns the known differences."""
    found = [shared.value_tag_excuse(notes), shared.table_excuse(notes), shared.JOINED]
    if style == "jsdoc-markdown":
        found.append(shared.html_block_excuse())
    return found


def compare_tree(source: Path, files: list[str], out: Path, args, name: str, style: str) -> str:
    """Compares the two tools on `files` of `source` for one style, and writes the report under `out`.

    It returns `clean`, `differs`, `failed` or `hung`.
    """
    out.mkdir(parents=True, exist_ok=True)
    label = f"{name} [{style}]"
    oracle = out / "oracle.jsonl"
    made = shared.helper_rows(HERE / "helper" / "jsdocroles.js", [style, *files], source, oracle, args.timeout)
    if made.timed_out or made.returncode != 0:
        print(f"{label}: the oracle failed or hung: see {oracle.with_suffix('.err')}")
        return "hung" if made.timed_out else "failed"
    config = out / "tersely.toml"
    config.write_text(f'js-doc-style = "{style}"\n', encoding="utf-8")
    mine = out / "tersely.jsonl"
    done = shared.run_tersely(files, source, mine, args.timeout, args.tersely, config)
    if done.timed_out or done.returncode != 0:
        print(f"{label}: tersely failed or hung: see {mine.with_suffix('.err')}")
        return "hung" if done.timed_out else "failed"
    notes = shared.read_notes(oracle)
    rows = read_tersely(mine)
    report = compare(read_oracle(oracle), rows, excuses(notes, style))
    stats = shared.read_stats(oracle.with_suffix(".err"))
    by_line = {(row["path"], row["line"]): row for row in rows}
    lines = [f"stats of the helper: {stats}", *shared.shapes(report, by_line), *report.lines()]
    (out / "report.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"{label}: {report.summary()}")
    print(f"{label}: helper {stats}")
    shown = [text for text in report.lines(limit=20)[1:] if not text.startswith("excused: ")]
    if shown:
        print("\n".join(shown))
    return "clean" if report.clean else "differs"


def main() -> int:
    parser = cli.parser(__doc__.splitlines()[0])
    parser.add_argument("--style", choices=(*STYLES, "both"), default="both", help="the style of js-doc-style to run")
    args = parser.parse_args()
    styles = STYLES if args.style == "both" else (args.style,)
    out = cli.output_folder(args, "jsdoc")
    ok = True
    if args.corpus is not None:
        for item in corpus.load(HERE / "corpora.toml"):
            if args.corpus and item.name not in args.corpus:
                continue
            source = corpus.fetch(item, out / "corpora")
            files = shared.source_files(source, item.root, SUFFIXES)
            for style in styles:
                ok &= compare_tree(source, files, out / item.name / style, args, item.name, style) == "clean"
    if args.fuzz:
        fuzz = Fuzz(out / "fuzz", args.timeout)
        made = generate.files(args.fuzz, args.seed, ts=False)
        names = sorted(made)
        for style in styles:
            clean = 0
            batches = range(0, len(names), BATCH)
            for start in batches:
                batch = {name: made[name] for name in names[start : start + BATCH]}
                case = fuzz.case(f"seed{args.seed}-{style}-{start:06d}", batch)
                status = compare_tree(case, sorted(batch), out / "fuzz" / case.name, args, case.name, style)
                if status == "hung":
                    print(f"kept the hung batch: {fuzz.keep_hung(case, 'a process hit the time limit')}")
                elif status != "clean":
                    print(f"kept the batch: {case}")
                else:
                    fuzz.discard(case)
                    shutil.rmtree(out / "fuzz" / case.name, ignore_errors=True)
                ok &= status == "clean"
                clean += status == "clean"
            print(f"fuzz [{style}]: {clean} of {len(batches)} batches clean, seed {args.seed}")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
