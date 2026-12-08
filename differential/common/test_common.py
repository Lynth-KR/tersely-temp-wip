"""Checks of the shared code.
Run `python3 -m unittest differential.common.test_common` from the repository root."""

import tempfile
import unittest
from pathlib import Path

from . import marker
from .compare import Excuse, compare
from .fuzz import Fuzz
from .process import run_limited
from .schema import OracleRow, effective_role


def row(line: int, role: str | None, text: str = "text", start: int | None = None, source: str = "// x") -> dict:
    return {
        "path": "a.go",
        "line": line,
        "role": role,
        "text": text,
        "start": start,
        "format": "GoDoc",
        "source": source,
    }


class MarkerTest(unittest.TestCase):
    def test_a_word_names_its_line(self):
        marked = marker.append(["one", "", "three"])
        self.assertEqual(marked, ["one tsly1z", "", "three tsly3z"])
        self.assertEqual(marker.lines_in("a tsly3z b tsly10z tsly3zz"), [3, 10])


class CompareTest(unittest.TestCase):
    def test_roles_and_starts(self):
        oracle = [OracleRow("a.go", 1, "prose"), OracleRow("a.go", 2, "code"), OracleRow("a.go", 3, "prose", 5)]
        mine = [row(1, None), row(2, "prose"), row(3, "prose", start=7), row(4, None, text="")]
        report = compare(oracle, mine)
        self.assertEqual(report.same, 1)
        self.assertEqual([d.oracle.line for d in report.different], [2, 3])
        self.assertEqual(report.extra, {})

    def test_a_null_role_without_text_is_blank(self):
        self.assertEqual(effective_role(row(1, None, text=" ")), "blank")
        self.assertEqual(effective_role(row(1, None)), "prose")

    def test_missing_extra_and_excuses(self):
        oracle = [OracleRow("a.go", 1, "markup"), OracleRow("a.go", 9, "prose")]
        mine = [row(1, None, text=""), row(2, None)]
        excuse = Excuse("a directive is blank", lambda o, r, rows: r is not None and not r["text"])
        report = compare(oracle, mine, [excuse])
        self.assertEqual(len(report.excused), 1)
        self.assertEqual([d.oracle.line for d in report.missing], [9])
        self.assertEqual(report.extra, {"GoDoc": 1})
        self.assertFalse(report.clean)

    def test_two_rows_of_the_oracle_for_a_line_fail(self):
        with self.assertRaises(ValueError):
            compare([OracleRow("a.go", 1, "prose")] * 2, [])


class ProcessTest(unittest.TestCase):
    def test_the_time_limit_stops_a_child_of_the_process(self):
        outcome = run_limited(["sh", "-c", "sleep 60 & sleep 60"], timeout=0.5, grace=0.5)
        self.assertTrue(outcome.timed_out)
        self.assertLess(outcome.seconds, 10)

    def test_a_hung_case_moves_to_hung(self):
        with tempfile.TemporaryDirectory() as tmp:
            fuzz = Fuzz(Path(tmp), timeout=1)
            case = fuzz.case("c1", {"a.txt": "input"})
            kept = fuzz.keep_hung(case, "note")
            self.assertEqual((kept / "a.txt").read_text(), "input")
            self.assertFalse(case.exists())


if __name__ == "__main__":
    unittest.main()
