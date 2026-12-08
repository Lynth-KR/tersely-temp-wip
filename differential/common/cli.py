"""The command line that the `run.py` of each format shares."""

import argparse
import os
from pathlib import Path

from .tersely import REPO


def parser(description: str) -> argparse.ArgumentParser:
    """Returns the parser with `--corpus`, `--fuzz`, `--seed`, `--out`, `--timeout` and `--tersely`."""
    result = argparse.ArgumentParser(description=description)
    result.add_argument(
        "--corpus",
        nargs="*",
        metavar="NAME",
        help="run these corpora of corpora.toml, or all with none",
    )
    result.add_argument("--fuzz", type=int, default=0, metavar="N", help="run N generated inputs")
    result.add_argument("--seed", type=int, default=0, help="the seed of the generator")
    result.add_argument(
        "--out",
        type=Path,
        default=os.environ.get("DIFFERENTIAL_OUT"),
        help="the folder for logs, corpora and outputs, outside the repository (default: $DIFFERENTIAL_OUT)",
    )
    result.add_argument("--timeout", type=float, default=600, help="seconds that a process can run")
    result.add_argument(
        "--tersely",
        type=Path,
        help="the binary of Tersely (default: $TERSELY_BIN or target/release)",
    )
    return result


def output_folder(args: argparse.Namespace, format_name: str) -> Path:
    """Returns the output folder of a format, which must be outside the repository."""
    if args.out is None:
        raise SystemExit("give --out or set DIFFERENTIAL_OUT: the folder for the logs, outside the repository")
    out = args.out.resolve()
    if out == REPO or REPO in out.parents:
        raise SystemExit(f"{out} is inside the repository: the logs and the corpora stay outside it")
    folder = out / format_name
    folder.mkdir(parents=True, exist_ok=True)
    return folder
