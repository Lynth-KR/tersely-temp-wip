"""Downloads the corpora of a format.
The repository holds no corpus.

`corpora.toml` of a format has one `[[corpus]]` table for each corpus:

```toml
[[corpus]]
name = "go-stdlib"
url = "https://go.dev/dl/go1.27.4.src.tar.gz"
version = "go1.27.4"
sha256 = "..."
root = "go/src"
```

`url` names an archive (`.tar.gz`, `.tgz` or `.zip`).
`root` is the folder of the archive that holds the sources, and it can be a folder of the corpus.
The folder `root` is relative to the unpacked archive.
"""

import hashlib
import tarfile
import tomllib
import urllib.request
import zipfile
from dataclasses import dataclass
from pathlib import Path


@dataclass(frozen=True)
class Corpus:
    name: str
    url: str
    version: str
    sha256: str
    root: str


def load(path: Path) -> list[Corpus]:
    with path.open("rb") as file:
        tables = tomllib.load(file)["corpus"]
    return [Corpus(t["name"], t["url"], t["version"], t["sha256"], t.get("root", ".")) for t in tables]


def fetch(corpus: Corpus, cache: Path) -> Path:
    """Downloads and unpacks `corpus` under `cache` once, and returns the folder that holds `corpus.root`."""
    folder = cache / f"{corpus.name}-{corpus.version}"
    if (folder / ".done").exists():
        return folder / "tree"
    folder.mkdir(parents=True, exist_ok=True)
    archive = folder / "archive"
    with urllib.request.urlopen(corpus.url) as response, archive.open("wb") as out:
        digest = hashlib.sha256()
        while chunk := response.read(1 << 20):
            digest.update(chunk)
            out.write(chunk)
    if digest.hexdigest() != corpus.sha256:
        raise ValueError(f"{corpus.url}: sha256 is {digest.hexdigest()}, and the pin is {corpus.sha256}")
    if zipfile.is_zipfile(archive):
        with zipfile.ZipFile(archive) as unpacked:
            unpacked.extractall(folder / "tree")
    else:
        with tarfile.open(archive) as unpacked:
            unpacked.extractall(folder / "tree", filter="data")
    archive.unlink()
    (folder / ".done").touch()
    return folder / "tree"
