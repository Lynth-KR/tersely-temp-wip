"""Builds the pool of the evaluation set: each row of a plain comment that reaches the judgment, in the corpus.

Usage: `python3 tools/judge/pool.py --projects PROJECTS --out DIR [--tersely BIN] [--config CONFIG] [--strata]`.

`PROJECTS` names the projects of the corpus, one for each line: folder, source and SPDX license, tab-separated.
The pool includes only the files whose comments the repository can contain (`common.allowed_files`).
It writes `DIR/pool.tsv`: path, source, license, comment, line, start, doc, stratum, shape and text of each row.
It writes `DIR/strata.tsv`: the number of distinct trimmed texts of each stratum.
So a header that many files copy counts once.
With `--strata`, it also writes that file to `tests/judge/strata.tsv`, which the test `judge::fit` reads.
"""

import argparse
import collections
import concurrent.futures
from pathlib import Path

import common


def main() -> None:
    """Runs the command line."""
    parser = argparse.ArgumentParser()
    parser.add_argument("--projects", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--tersely", type=Path, default=common.REPO / "target" / "release" / "tersely")
    parser.add_argument("--config", type=Path)
    parser.add_argument("--jobs", type=int, default=8)
    parser.add_argument("--strata", action="store_true")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    work = []
    for project in common.projects(args.projects):
        for file in common.allowed_files(project):
            work.append((project, file))
    chunks = [work[at : at + 200] for at in range(0, len(work), 200)]
    distinct = collections.defaultdict(set)
    rows = 0

    def run(chunk: list) -> list[tuple]:
        # The command prints each path relative to the folder that it runs in.
        by_path = {file.resolve(): project for project, file in chunk}
        found = common.judge(args.tersely, args.config, [file for _, file in chunk], args.out)
        paired = []
        for row in found:
            row["path"] = str((args.out / row["path"]).resolve())
            paired.append((by_path.get(Path(row["path"])), row))
        return paired

    with (args.out / "pool.tsv").open("w") as out, concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
        for result in pool.map(run, chunks):
            for project, row in result:
                if project is None or not row["reached"]:
                    continue
                path = Path(row["path"])
                source = f"{project.source}:{path.relative_to(project.root.resolve())}"
                fields = [
                    row["path"],
                    source,
                    project.license,
                    row["comment"],
                    row["line"],
                    row["start"],
                    int(row["doc"]),
                    row["stratum"],
                    row["shape"] or "",
                    row["text"].replace("\t", "    "),
                ]
                out.write("\t".join(str(field) for field in fields) + "\n")
                distinct[row["stratum"]].add(row["text"].strip())
                rows += 1
    lines = ["# stratum\tdistinct texts of the corpus"]
    lines += [f"{stratum}\t{len(texts)}" for stratum, texts in sorted(distinct.items())]
    text = "\n".join(lines) + "\n"
    (args.out / "strata.tsv").write_text(text)
    if args.strata:
        (common.SET / "strata.tsv").write_text(text)
    print(f"{len(work)} files, {rows} rows, {sum(len(t) for t in distinct.values())} distinct texts")


if __name__ == "__main__":
    main()
