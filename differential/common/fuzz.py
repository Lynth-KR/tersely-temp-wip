"""Helpers for the fuzz runs of a harness: the inputs go to files, and a hung run keeps its inputs.

A past fuzzer killed only `cargo`, left a test binary spinning for an hour, and lost the input.
Here the harness writes each input before the run, and `process.run_limited` runs the process.
The folder of a run that hits the time limit moves to `hung/` with a note.
"""

import shutil
from pathlib import Path


class Fuzz:
    def __init__(self, out: Path, timeout: float):
        self.cases = out / "cases"
        self.hung = out / "hung"
        self.timeout = timeout
        self.cases.mkdir(parents=True, exist_ok=True)

    def case(self, name: str, files: dict[str, str | bytes]) -> Path:
        """Writes the input files of a case under `cases/<name>/` and returns the folder."""
        folder = self.cases / name
        for relative, data in files.items():
            target = folder / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(data.encode("utf-8") if isinstance(data, str) else data)
        return folder

    def keep_hung(self, case: Path, note: str) -> Path:
        """Moves the folder `case` to `hung/`, with `note.txt` that says which command hit the time limit."""
        self.hung.mkdir(parents=True, exist_ok=True)
        kept = self.hung / case.name
        shutil.rmtree(kept, ignore_errors=True)
        shutil.move(case, kept)
        (kept / "note.txt").write_text(note + "\n", encoding="utf-8")
        return kept

    def discard(self, case: Path) -> None:
        """Removes the folder of a case that ran without a hang or a difference."""
        shutil.rmtree(case, ignore_errors=True)
