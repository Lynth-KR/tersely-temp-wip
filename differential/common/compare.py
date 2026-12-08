"""Joins the rows of an oracle and the rows of Tersely by path and line, and reports how they differ.

A row is the same when the roles are equal, and, when both rows give a `start`, the starts are equal.
Tersely reads a role `null` as `prose` when the row has text, and as `blank` when it has none (`schema.effective_role`).
A row of the oracle without a row of Tersely is missing, and an excuse can accept it as well.
A row of Tersely without a row of the oracle is extra, and the report gives only the count by format.
The oracle reads the doc comments that its tool reads, and Tersely also reads the other comments.
A format other than `comment` among the extra rows means that Tersely reads a comment as a doc comment.
The tool does not read it as one.
"""

from collections import Counter
from collections.abc import Callable, Iterable, Mapping
from dataclasses import dataclass, field

from .schema import OracleRow, effective_role

Rows = Mapping[tuple[str, int], dict]


@dataclass(frozen=True)
class Excuse:
    """A known difference that a format accepts, with the reason.

    `matches(oracle, row, rows)` gets the row of the oracle and the row of Tersely.
    The row of Tersely is `None` when Tersely has no row for the line.
    It also gets all rows of Tersely by `(path, line)`, so an excuse can look at the rows around the difference.
    """

    reason: str
    matches: Callable[[OracleRow, dict | None, Rows], bool]


@dataclass(frozen=True)
class Difference:
    oracle: OracleRow
    tersely: dict | None
    excuse: str | None = None

    def describe(self) -> str:
        shown = self.tersely
        oracle = self.oracle
        note = f"  [excused: {self.excuse}]" if self.excuse else ""
        if shown is None:
            return f"{oracle.path}:{oracle.line}: oracle={oracle.role}, and Tersely has no row{note}"
        mine = effective_role(shown)
        start = ""
        if oracle.start is not None and shown["start"] is not None and oracle.start != shown["start"]:
            start = f" start oracle={oracle.start} tersely={shown['start']}"
        return (
            f"{oracle.path}:{oracle.line}: oracle={oracle.role} tersely={mine}{start}"
            f" format={shown['format']}{note}\n    {shown['source']}"
        )


@dataclass
class Report:
    same: int = 0
    different: list[Difference] = field(default_factory=list)
    excused: list[Difference] = field(default_factory=list)
    missing: list[Difference] = field(default_factory=list)
    extra: Counter = field(default_factory=Counter)

    @property
    def clean(self) -> bool:
        return not self.different and not self.missing

    def summary(self) -> str:
        extra = ", ".join(f"{name} {count}" for name, count in sorted(self.extra.items())) or "none"
        return (
            f"same {self.same}, different {len(self.different)}, excused {len(self.excused)},"
            f" missing {len(self.missing)}, extra {sum(self.extra.values())} ({extra})"
        )

    def lines(self, limit: int | None = None) -> list[str]:
        """Returns the summary, the count of each excuse, and the differences and missing rows.

        It gives at most `limit` rows of each kind.
        """
        out = [self.summary()]
        reasons = Counter(item.excuse for item in self.excused)
        out += [f"excused {count}: {reason}" for reason, count in reasons.most_common()]
        for title, items in (
            ("different", self.different),
            ("excused", self.excused),
            ("missing", self.missing),
        ):
            for item in items[:limit]:
                out.append(f"{title}: {item.describe()}")
            if limit is not None and len(items) > limit:
                out.append(f"{title}: {len(items) - limit} more")
        return out


def _key(path: str, line: int) -> tuple[str, int]:
    return (path, line)


def compare(oracle: Iterable[OracleRow], tersely: Iterable[dict], excuses: Iterable[Excuse] = ()) -> Report:
    """Compares the rows, and sorts a difference to `excused` when an excuse of `excuses` matches it."""
    mine = {_key(row["path"], row["line"]): row for row in tersely}
    excuses = list(excuses)
    report = Report()
    seen = set()
    for row in oracle:
        key = _key(row.path, row.line)
        if key in seen:
            raise ValueError(f"the oracle has two rows for {row.path}:{row.line}")
        seen.add(key)
        other = mine.get(key)
        if other is None:
            why = next((excuse.reason for excuse in excuses if excuse.matches(row, None, mine)), None)
            (report.excused if why else report.missing).append(Difference(row, None, why))
            continue
        starts_differ = row.start is not None and other["start"] is not None and row.start != other["start"]
        if row.role == effective_role(other) and not starts_differ:
            report.same += 1
            continue
        why = next((excuse.reason for excuse in excuses if excuse.matches(row, other, mine)), None)
        (report.excused if why else report.different).append(Difference(row, other, why))
    for key, other in mine.items():
        if key not in seen and other["text"].strip():
            report.extra[other["format"]] += 1
    return report
