"""Lists the mentions of old names in backticks in the comments of Rust files and in Markdown files.

The command is ``python3 tools/rename/find_mentions.py REPOSITORY LOG``, where LOG is the log of ``ra_rename.py``.

rust-analyzer renames the code and an intra-doc link, but not a name in the prose of a comment or of a document.
The script lists each span in backticks whose text contains OLD as a whole word, such as ``RawLine.start``.
It searches the comments of the files that the rename changed, and every Markdown file.
Other files can mention another thing of the same name, such as a local ``start``, so the script omits them.
A generic old name can still match another thing in those files, so a reader judges each line.
The script prints ``PATH:LINE: OLD -> NEW: SPAN`` for each mention, in the order of the log.
"""

import pathlib
import re
import sys

COMMENT_RE = re.compile(r"^\s*//")
SPAN_RE = re.compile(r"`([^`\n]+)`")
MARKDOWN_ROOTS = ["src", "docs", "ai", "tests"]
MARKDOWN_FILES = ["README.md", "AGENTS.md", "CONTRIBUTING.md", "CLAUDE.md"]


def documents(root: pathlib.Path):
    """Yields each Rust and Markdown file that the repository tracks, outside ``.claude/`` and ``.agents/``."""
    for folder in MARKDOWN_ROOTS:
        for path in sorted((root / folder).rglob("*")):
            if path.suffix in (".rs", ".md") and path.is_file():
                yield path
    for name in MARKDOWN_FILES:
        if (root / name).is_file():
            yield root / name


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    root = pathlib.Path(sys.argv[1]).resolve()
    renames = []
    for line in pathlib.Path(sys.argv[2]).read_text().splitlines():
        match = re.fullmatch(r"\S+ (\S+) -> (\S+): \d+ edits in (.+)", line.strip())
        if match:
            old_name, new_name, files = match.groups()
            renames.append((old_name, new_name, {root / name for name in files.split(", ")}))
    lines_by_path = {path: path.read_text().split("\n") for path in documents(root)}
    for old_name, new_name, changed_paths in renames:
        word_re = re.compile(rf"(?<![A-Za-z0-9_-]){re.escape(old_name)}(?![A-Za-z0-9_-])")
        for path, lines in lines_by_path.items():
            is_rust = path.suffix == ".rs"
            if is_rust and path not in changed_paths:
                continue
            for number, text in enumerate(lines, start=1):
                if is_rust and not COMMENT_RE.match(text):
                    continue
                for span in SPAN_RE.findall(text):
                    if word_re.search(span):
                        relative = path.relative_to(root).as_posix()
                        print(f"{relative}:{number}: {old_name} -> {new_name}: `{span}`")


if __name__ == "__main__":
    main()
