"""Runs `tersely debug roles` for a harness."""

import os
from pathlib import Path

from .process import Outcome, run_limited

REPO = Path(__file__).resolve().parents[2]


def binary() -> Path:
    """Returns the binary named by `TERSELY_BIN`, or the release build of this repository."""
    return Path(os.environ.get("TERSELY_BIN", REPO / "target" / "release" / "tersely"))


def run_roles(
    paths: list[str],
    *,
    cwd: Path,
    out: Path,
    timeout: float,
    tersely: Path | None = None,
    config: Path | None = None,
    isolated: bool = True,
) -> Outcome:
    """Writes the rows of `paths`, relative to `cwd`, to the file `out`.

    The rows hold the paths as given.
    `--isolated` is the default, so that no configuration file of the corpus applies.
    A style such as `docstring-style` needs `config` and `isolated=False`.
    """
    command = [str(tersely or binary()), "debug", "roles", *paths]
    if config is not None:
        command += ["--config", str(config)]
    elif isolated:
        command.append("--isolated")
    return run_limited(command, timeout=timeout, cwd=cwd, stdout=out, stderr=out.with_suffix(".err"))
