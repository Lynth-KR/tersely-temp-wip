"""Runs a process under a time limit that also stops its children.

A limit on a parent such as `cargo` leaves the child that does the work running after the parent dies.
`run_limited` starts the process in its own process group and kills the whole group when the time ends.
"""

import os
import signal
import subprocess
import time
from dataclasses import dataclass
from pathlib import Path


@dataclass(frozen=True)
class Outcome:
    returncode: int | None
    timed_out: bool
    seconds: float


def _kill_group(pid: int, sig: int) -> None:
    try:
        os.killpg(pid, sig)
    except ProcessLookupError:
        pass


def run_limited(
    argv: list[str],
    *,
    timeout: float,
    cwd: Path | None = None,
    stdout: Path | None = None,
    stderr: Path | None = None,
    env: dict[str, str] | None = None,
    grace: float = 5.0,
) -> Outcome:
    """Runs `argv`.

    After `timeout` seconds it sends SIGTERM to the group, and after `grace` more seconds it sends SIGKILL.
    """
    start = time.monotonic()
    out = stdout.open("wb") if stdout else subprocess.DEVNULL
    err = stderr.open("wb") if stderr else subprocess.DEVNULL
    try:
        proc = subprocess.Popen(
            argv,
            cwd=cwd,
            stdin=subprocess.DEVNULL,
            stdout=out,
            stderr=err,
            env=env,
            start_new_session=True,
        )
        timed_out = False
        try:
            proc.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            timed_out = True
            _kill_group(proc.pid, signal.SIGTERM)
            try:
                proc.wait(timeout=grace)
            except subprocess.TimeoutExpired:
                pass
        # A child can outlive its parent in the group, so the kill of the group follows a normal exit too.
        _kill_group(proc.pid, signal.SIGKILL)
        proc.wait()
        return Outcome(None if timed_out else proc.returncode, timed_out, time.monotonic() - start)
    finally:
        for stream in (out, err):
            if hasattr(stream, "close"):
                stream.close()
