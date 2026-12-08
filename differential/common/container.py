"""Runs a command in a tool container with podman, under a time limit that also stops the container."""

import subprocess
import uuid
from pathlib import Path

from .process import Outcome, run_limited


def image(tool: str, tag: str) -> str:
    return f"localhost/tersely-docdiff-{tool}:{tag}"


def run_in(
    image_name: str,
    argv: list[str],
    *,
    timeout: float,
    mounts: dict[Path, str] | None = None,
    workdir: str = "/work",
    stdout: Path | None = None,
    stderr: Path | None = None,
) -> Outcome:
    """Runs `argv` in a new container of `image_name`.

    The function mounts each host path of `mounts` read-only at its container path.
    `podman run --timeout` and `timeout -k` inside the container stop the work.
    A kill of the podman client alone leaves the container running, so the function removes the container at the end.
    """
    name = f"tersely-diff-{uuid.uuid4().hex[:12]}"
    command = [
        "podman",
        "run",
        "--rm",
        "--name",
        name,
        "--timeout",
        str(int(timeout)),
        "-w",
        workdir,
    ]
    for host, inside in (mounts or {}).items():
        command += ["-v", f"{host}:{inside}:ro,Z"]
    command += [image_name, "timeout", "-k", "5", str(int(timeout)), *argv]
    try:
        return run_limited(command, timeout=timeout + 30, stdout=stdout, stderr=stderr)
    finally:
        subprocess.run(["podman", "rm", "-f", name], capture_output=True, check=False)
