"""Shares the reading of projects, licenses, `tersely debug judge` and the labeled set among the tools of `judge`."""

import json
import os
import re
import subprocess
from dataclasses import dataclass
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
SET = REPO / "tests" / "judge"

# These licenses permit this repository, which is under MIT, to contain the comments of a project.
ALLOWED = {"MIT", "MIT OR Apache-2.0", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib"}

# A project can bundle code from elsewhere under another license in such a folder.
BUNDLED = re.compile(r"/(?:third_party|third-party|thirdparty|vendor|vendored|external|deps|node_modules)/")

# A file that names one of these licenses in its first 40 lines can carry another license than its project.
OTHER = re.compile(
    r"GNU (?:Lesser |Library |Affero )?General Public|Mozilla Public License|Eclipse Public License"
    r"|Creative Commons|Common Development and Distribution"
)

LABELS = ("prose", "code", "table", "data", "art")


@dataclass
class Project:
    """A project of the corpus: the folder of its files on this machine, its source and its license."""

    root: Path
    source: str
    license: str


def projects(path: Path) -> list[Project]:
    """Returns the projects of the file `path`, one for each line: folder, source and SPDX license, tab-separated.

    The source names the project and its commit, such as `github.com/golang/go@<commit>`.
    """
    out = []
    for line in path.read_text().splitlines():
        if line.strip() and not line.startswith("#"):
            root, source, spdx = line.split("\t")
            out.append(Project(Path(root), source, spdx))
    return out


def allowed_files(project: Project) -> list[Path]:
    """Returns the files of `project` whose comments the repository can contain."""
    if project.license not in ALLOWED:
        return []
    # A folder that is the top of a repository lists the files that git tracks, and any other folder lists each file.
    top = subprocess.run(
        ["git", "-C", str(project.root), "rev-parse", "--show-toplevel"], capture_output=True, text=True, check=False
    ).stdout.strip()
    if top and Path(top).resolve() == project.root.resolve():
        listed = subprocess.run(["git", "-C", str(project.root), "ls-files", "-z"], capture_output=True, check=True)
        files = [project.root / name for name in listed.stdout.decode().split("\0") if name]
    else:
        files = [
            Path(folder) / name
            for folder, dirs, names in os.walk(project.root)
            for name in names
            if ".git" not in Path(folder).parts
        ]
    out = []
    for file in files:
        if BUNDLED.search("/" + str(file.relative_to(project.root))) or not file.is_file():
            continue
        with file.open(errors="replace") as handle:
            head = "".join(handle.readline() for _ in range(40))
        if not OTHER.search(head):
            out.append(file)
    return out


def judge(tersely: Path, config: Path | None, files: list[Path], cwd: Path) -> list[dict]:
    """Returns the rows of `tersely debug judge` for `files`, which the command reads from the folder `cwd`."""
    command = [str(tersely), "debug", "judge"]
    if config:
        command += ["--config", str(config)]
    done = subprocess.run(command + [str(f) for f in files], cwd=cwd, capture_output=True, text=True, check=False)
    return [json.loads(line) for line in done.stdout.splitlines() if line.startswith("{")]


@dataclass
class Item:
    """A labeled line of the set: its header and the rows of its run."""

    id: int
    label: str
    doc: bool
    source: str
    line: int
    rows: list[str]
    target: int

    @property
    def text(self) -> str:
        """Returns the trimmed text of the labeled row."""
        return self.rows[self.target].strip()


def labeled() -> list[Item]:
    """Returns the labeled lines of `tests/judge/lines`."""
    out = []
    for path in sorted((SET / "lines").glob("*.tsv")):
        for block in path.read_text().split("\n\n"):
            lines = block.splitlines()
            if not lines:
                continue
            fields = lines[0].removeprefix("# ").split("\t")
            rows, target = [], 0
            for row in lines[1:]:
                mark, text = row.split("\t", 1)
                if mark == ">":
                    target = len(rows)
                rows.append(text)
            out.append(Item(int(fields[0]), fields[1], fields[2] == "doc", fields[3], int(fields[4]), rows, target))
    return out


def license_file(spdx: str) -> str:
    """Returns the name of the file of `tests/judge/lines` that contains the lines under the license `spdx`."""
    return spdx.replace(" ", "-") + ".tsv"
