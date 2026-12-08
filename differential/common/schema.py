"""The rows of a roles file, which an oracle and `tersely debug roles` both give.

A roles file is JSON Lines.
An oracle row has `path`, `line` (1-based), `role` (`prose`, `markup` or `code`), and optionally `start`.
`start` is the 1-based character column where the prose of the row starts.
A row of `tersely debug roles` has more fields: `format`, `block`, `source`, `text`, `markdown`.
Its `role` can be `null`.
`compare.py` reads `format`, `source`, `text` and `start` of them.
"""

import json
from dataclasses import dataclass
from pathlib import Path

ROLES = ("prose", "markup", "code")


@dataclass(frozen=True)
class OracleRow:
    path: str
    line: int
    role: str
    start: int | None = None


def read_oracle(path: Path) -> list[OracleRow]:
    """Reads an oracle roles file and checks each row."""
    rows = []
    with path.open(encoding="utf-8") as lines:
        for number, text in enumerate(lines, 1):
            if not text.strip():
                continue
            data = json.loads(text)
            role = data["role"]
            if role not in ROLES:
                raise ValueError(f"{path}:{number}: role {role!r} is none of {ROLES}")
            rows.append(OracleRow(data["path"], int(data["line"]), role, data.get("start")))
    return rows


def write_oracle(path: Path, rows: list[OracleRow]) -> None:
    with path.open("w", encoding="utf-8") as out:
        for row in rows:
            data = {"path": row.path, "line": row.line, "role": row.role}
            if row.start is not None:
                data["start"] = row.start
            out.write(json.dumps(data, ensure_ascii=False) + "\n")


def read_tersely(path: Path) -> list[dict]:
    """Reads the output of `tersely debug roles`."""
    with path.open(encoding="utf-8") as lines:
        return [json.loads(text) for text in lines if text.strip()]


def effective_role(row: dict) -> str:
    """Returns the role of a row of Tersely in the terms of an oracle.

    A reader leaves the role of a prose row open (`null`), and a row without text is `blank`.
    """
    if row["role"] is not None:
        return row["role"]
    return "prose" if row["text"].strip() else "blank"
