"""Compares the LDoc reader of Tersely with LDoc.

Run it from the root of the repository:

```sh
python3 -m differential.ldoc.run --out ~/differential-out --corpus
python3 -m differential.ldoc.run --out ~/differential-out --fuzz 1000 --seed 1
```

The oracle is `helper/ldocroles.lua`, which runs LDoc in the image `localhost/tersely-docdiff-lua:...`.
Each style of Tersely meets the `format` of `config.ld` that it names: `ldoc` meets `plain`, and `ldoc-markdown` meets
`markdown`.
"""

import shutil
import sys
from collections import Counter
from pathlib import Path

from ..common import cli, container, corpus, tersely
from ..common.compare import compare
from ..common.fuzz import Fuzz
from ..common.schema import read_oracle, read_tersely
from . import generate, oracle
from .excuses import excuses

HERE = Path(__file__).resolve().parent
IMAGE = container.image("lua", "ldoc-e1dff24-luals-a58fc7b")
# Each style of Tersely meets this `format` of LDoc.
STYLES = {"ldoc": "plain", "ldoc-markdown": "markdown"}
# LDoc runs for at most 10 seconds on one file, so a batch of 50 files stays under the limit of 600 seconds.
BATCH = 50


def lua_files(source: Path, root: str) -> list[str]:
    return sorted(str(path.relative_to(source)) for path in (source / root).rglob("*.lua") if path.is_file())


def oracle_frames(source: Path, files: list[str], format_name: str, out: Path, timeout: float) -> list[oracle.Frame]:
    """Runs the helper in the container over `files` of `source`, in batches, and returns the frames."""
    frames = []
    mounts = {HERE / "helper": "/helper", source: "/work"}
    for start in range(0, len(files), BATCH):
        part = out / f"helper-{start:06d}"
        done = container.run_in(
            IMAGE,
            ["lua", "/helper/ldocroles.lua", format_name, *files[start : start + BATCH]],
            timeout=timeout,
            mounts=mounts,
            stdout=part.with_suffix(".out"),
            stderr=part.with_suffix(".err"),
        )
        if done.timed_out or done.returncode != 0:
            raise RuntimeError(f"the helper failed or hung: see {part.with_suffix('.err')}")
        frames += oracle.parse_frames(part.with_suffix(".out").read_bytes())
    return frames


def run_style(source: Path, files: list[str], style: str, out: Path, args, name: str, format_name: str | None = None):
    """Compares the style `style` on `files` of `source` and writes the report under `out`.

    It returns `(status, report)`, and `status` is `clean`, `differs`, `failed` or `hung`.
    """
    out.mkdir(parents=True, exist_ok=True)
    label = f"{name} {style}"
    try:
        frames = oracle_frames(source, files, format_name or STYLES[style], out, args.timeout)
    except RuntimeError as error:
        print(f"{label}: {error}")
        return "failed", None
    failed, notes, keys = oracle.write_rows(out / "oracle.jsonl", frames)
    (out / "failed.txt").write_text(
        "".join(f"{frame.path}: {frame.status}: {oracle.error_summary(frame)}\n" for frame in failed), encoding="utf-8"
    )
    (out / "notes.txt").write_text(
        "".join(f"{path}:{line}: {note}\n" for (path, line), note in sorted(notes.items())), encoding="utf-8"
    )
    config = out / "tersely.toml"
    config.write_text(f'lua-doc-style = "{style}"\n', encoding="utf-8")
    done = tersely.run_roles(
        [frame.path for frame in frames if frame.pages],
        cwd=source,
        out=out / "tersely.jsonl",
        timeout=args.timeout,
        tersely=args.tersely,
        config=config,
        isolated=False,
    )
    if done.timed_out or done.returncode != 0:
        print(f"{label}: tersely failed or hung: see {out / 'tersely.err'}")
        return "hung" if done.timed_out else "failed", None
    sources = {frame.path: (source / frame.path).read_text(encoding="utf-8", errors="replace") for frame in frames}
    report = compare(
        read_oracle(out / "oracle.jsonl"),
        read_tersely(out / "tersely.jsonl"),
        excuses(style, sources, notes, keys, args.name_defects),
    )
    (out / "report.txt").write_text("\n".join(report.lines()) + "\n", encoding="utf-8")
    conflicts = sum(note.startswith("conflict") for note in notes.values())
    print(f"{label}: {report.summary()}; oracle failed on {len(failed)} of {len(frames)} files, conflicts {conflicts}")
    shown = [text for text in report.lines(limit=20)[1:] if not text.startswith("excused: ")]
    if shown:
        print("\n".join(shown))
    return ("clean" if report.clean else "differs"), report


def compare_processors(source: Path, files: list[str], out: Path, args, name: str) -> None:
    """Runs the oracle with the formats `markdown` and `lunamark`, and counts the rows whose role differs."""
    out.mkdir(parents=True, exist_ok=True)
    roles = {}
    for processor in ("markdown", "lunamark"):
        frames = oracle_frames(source, files, processor, out, args.timeout)
        oracle.write_rows(out / f"{processor}.jsonl", frames)
        roles[processor] = {(row.path, row.line): row.role for row in read_oracle(out / f"{processor}.jsonl")}
    shared = roles["markdown"].keys() & roles["lunamark"].keys()
    changed = Counter(
        (roles["markdown"][key], roles["lunamark"][key])
        for key in shared
        if roles["markdown"][key] != roles["lunamark"][key]
    )
    lines = [f"{name}: {len(shared)} rows in both, {sum(changed.values())} with another role under lunamark"]
    lines += [f"markdown {before}, lunamark {after}: {count}" for (before, after), count in sorted(changed.items())]
    lines += [
        f"{path}:{line}"
        for (path, line) in sorted(shared)
        if roles["markdown"][path, line] != roles["lunamark"][path, line]
    ]
    (out / "processors.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print("\n".join(lines[: 1 + len(changed)]))


def main() -> int:
    parser = cli.parser(__doc__.splitlines()[0])
    parser.add_argument("--style", choices=sorted(STYLES), nargs="*", help="run these styles (default: both)")
    parser.add_argument(
        "--name-defects", action="store_true", help="sort the differences of the open defects into excused rows"
    )
    parser.add_argument(
        "--processors",
        action="store_true",
        help="with --corpus, also compare the roles that the Markdown processors markdown and lunamark give",
    )
    parser.add_argument("--oracle-format", help="the `format` of the oracle, such as lunamark (default: by the style)")
    args = parser.parse_args()
    out = cli.output_folder(args, "ldoc")
    styles = args.style or sorted(STYLES)
    ok = True
    if args.corpus is not None:
        for item in corpus.load(HERE / "corpora.toml"):
            if args.corpus and item.name not in args.corpus:
                continue
            source = corpus.fetch(item, out / "corpora")
            files = [f for f in lua_files(source, item.root)]
            for style in styles:
                status, _ = run_style(
                    source, files, style, out / item.name / style, args, item.name, args.oracle_format
                )
                ok &= status == "clean"
            if args.processors:
                compare_processors(source, files, out / item.name / "processors", args, item.name)
    if args.fuzz:
        fuzz = Fuzz(out / "fuzz", args.timeout)
        made = generate.files(args.fuzz, args.seed)
        names = sorted(made)
        for style in styles:
            clean = 0
            batches = 0
            for start in range(0, len(names), 200):
                batch = {name: made[name] for name in names[start : start + 200]}
                case = fuzz.case(f"{style}-seed{args.seed}-{start:06d}", batch)
                status, _ = run_style(
                    case, sorted(batch), style, out / "fuzz" / case.name, args, case.name, args.oracle_format
                )
                batches += 1
                if status == "hung":
                    print(f"kept the hung batch: {fuzz.keep_hung(case, 'a process hit the time limit')}")
                elif status != "clean":
                    print(f"kept the batch: {case}")
                else:
                    fuzz.discard(case)
                    shutil.rmtree(out / "fuzz" / case.name, ignore_errors=True)
                clean += status == "clean"
                ok &= status == "clean"
            print(f"fuzz {style}: {clean} of {batches} batches clean, seed {args.seed}")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
