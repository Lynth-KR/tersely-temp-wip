"""The oracle gives the roles of the lines of the doc comments of a file, from Scala 3 Scaladoc or Scala 2.13 Scaladoc.

`standin.py` builds, for each file, a stand-in with the doc comments at their own lines and a word on each line.
`oracle.sh` runs the tool on a folder of stand-ins in the image of `../containers/jvm/`.
`pages.py` reads where the words land in the HTML of each object.
"""

import io
import json
import re
import shutil
import tarfile
from dataclasses import dataclass, field
from pathlib import Path

from ..common import container, marker
from ..common.process import Outcome
from . import pages, standin

HERE = Path(__file__).resolve().parent
IMAGE = container.image("jvm", "jdk21-scala3.11.0-RC1-20261208-7cb8343-scala2.13.18")
# `markdown` is Scala 3 with its default comment syntax, and `wiki` is Scala 2.13.
STYLES = ("markdown", "wiki")
# An error names its file, in the format of Scala 3 (`-- [E040] Syntax Error: /work/O1.scala:3:5`) and of Scala 2.
# The tags that a template shows outside its members: a `def` stand-in does not show their text, so they have no row.
UNSEEN = {"groupdesc", "groupname", "shortDescription", "constructor"}
FAILED = re.compile(r"Error: /work/O(\d+)\.scala|/work/O(\d+)\.scala:\d+: error")


@dataclass
class Result:
    """The rows of a batch of files, and the files that the tool cannot read."""

    rows: list[dict] = field(default_factory=list)
    # The paths that the compiler rejected, and the paths whose object has no page.
    rejected: list[str] = field(default_factory=list)
    lost: list[str] = field(default_factory=list)
    log: str = ""
    seconds: float = 0.0
    timed_out: bool = False


def _run(style: str, folder: Path, tar: Path, err: Path, timeout: float) -> Outcome:
    mounts = {folder: "/work", HERE / "oracle.sh": "/oracle.sh"}
    return container.run_in(IMAGE, ["sh", "/oracle.sh", style], timeout=timeout, mounts=mounts, stdout=tar, stderr=err)


def run_batch(files: dict[str, str], style: str, work: Path, timeout: float) -> Result:
    """Runs the tool on `files`, which maps a path to its source, and returns the role of each marked line.

    The compiler can reject a stand-in, for example when a doc comment holds a stray `\\u`.
    The function drops those files and runs again.
    """
    if style not in STYLES:
        raise ValueError(style)
    result = Result()
    shutil.rmtree(work, ignore_errors=True)
    folder = work / "standins"
    folder.mkdir(parents=True)
    names: dict[int, str] = {}
    tags: dict[int, dict[int, str | None]] = {}
    banners: dict[int, set[int]] = {}
    cuts: dict[int, set[int]] = {}
    features: dict[int, dict[int, frozenset[str]]] = {}
    for number, (path, source) in enumerate(sorted(files.items()), 1):
        built = standin.standin(source, f"O{number}", marker.word, annotate=style == "markdown")
        if not built.comments:
            continue
        (folder / f"O{number}.scala").write_text(built.text, encoding="utf-8")
        names[number] = path
        tags[number] = built.tags
        banners[number] = built.banners
        cuts[number] = built.cut
        features[number] = built.features
    (work / "names.json").write_text(json.dumps(names, indent=0), encoding="utf-8")
    tar = work / "pages.tar"
    err = work / "oracle.err"
    for _ in range(4):
        if not names:
            return result
        done = _run(style, folder, tar, err, timeout)
        result.seconds += done.seconds
        result.timed_out = done.timed_out
        if done.timed_out:
            return result
        if done.returncode == 0:
            break
        log = err.read_text(encoding="utf-8", errors="replace")
        failed = {int(number) for pair in FAILED.findall(log) for number in pair if number} & names.keys()
        if not failed:
            result.log = log[-2000:]
            return result
        for number in failed:
            result.rejected.append(names.pop(number))
            (folder / f"O{number}.scala").unlink()
    else:
        result.log = "still rejected after four runs"
        return result
    seen = _read_pages(tar)
    for number, path in names.items():
        html = seen.get(number)
        if html is None:
            result.lost.append(path)
            continue
        landed = pages.landings(html)
        for line, tag in sorted(tags[number].items()):
            if tag in UNSEEN:
                continue
            role, where = pages.role_of(landed.get(line))
            result.rows.append(
                {
                    "path": path,
                    "line": line,
                    "role": role,
                    "tag": tag,
                    "where": where,
                    "banner": line in banners[number],
                    "cut": line in cuts[number],
                    "features": sorted(features[number][line]),
                }
            )
    return result


def _read_pages(tar: Path) -> dict[int, str]:
    out: dict[int, str] = {}
    with tarfile.open(tar) as archive:
        for member in archive:
            found = pages.OBJECT_PAGE.search(member.name)
            data = archive.extractfile(member)
            if found and data is not None:
                out[int(found.group(1))] = io.TextIOWrapper(data, encoding="utf-8").read()
    return out
