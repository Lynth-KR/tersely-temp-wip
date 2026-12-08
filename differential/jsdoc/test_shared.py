"""Checks of the code that the JSDoc and `TypeDoc` harnesses share.
Run `python3 -m unittest differential.jsdoc.test_shared` from the repository root."""

import tempfile
import unittest
from pathlib import Path

from ..common.compare import compare
from ..common.schema import OracleRow
from . import generate, shared


def row(line: int, text: str, role: str | None = None, block: int = 0) -> dict:
    return {
        "path": "a.js",
        "line": line,
        "role": role,
        "text": text,
        "start": None,
        "format": "JsDoc",
        "source": f" * {text}",
        "block": block,
    }


def table(*rows: dict) -> dict:
    return {(r["path"], r["line"]): r for r in rows}


class SharedTest(unittest.TestCase):
    def test_a_row_in_a_pre_element_of_its_block(self):
        rows = table(row(1, "<pre>"), row(2, "code"), row(3, "</pre>"), row(4, "text"))
        self.assertTrue(shared.in_html_pre(rows[("a.js", 2)], rows))
        self.assertTrue(shared.in_html_pre(rows[("a.js", 3)], rows))
        self.assertFalse(shared.in_html_pre(rows[("a.js", 4)], rows))

    def test_two_comments_in_one_block(self):
        one = table(row(1, "/**"), row(2, "x"))
        self.assertFalse(shared.joined_comments(one[("a.js", 2)], one))
        two = table(row(1, "x"), row(2, "y"))
        two[("a.js", 2)]["source"] = "/** y */"
        two[("a.js", 1)]["source"] = "/** x */"
        self.assertTrue(shared.joined_comments(two[("a.js", 2)], two))

    def test_the_tag_of_a_row_and_the_shapes(self):
        rows = table(row(1, "@param a x"), row(2, "more"), row(3, "@returns y", "markup"))
        self.assertEqual(shared.tag_of(rows[("a.js", 2)], rows), "param")
        report = compare([OracleRow("a.js", 2, "code")], rows.values())
        self.assertEqual(len(shared.shapes(report, rows)), 1)

    def test_the_notes_and_the_files_of_a_corpus(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            (base / "src").mkdir()
            (base / "src" / "a.js").write_text("")
            (base / "src" / "b.ts").write_text("")
            (base / "node_modules").mkdir()
            (base / "node_modules" / "c.js").write_text("")
            self.assertEqual(shared.source_files(base, "src", (".js",)), ["src/a.js"])
            oracle = base / "o.jsonl"
            oracle.write_text(
                '{"path":"a.js","line":3,"role":"prose","note":"table"}\n{"path":"a.js","line":4,"role":"code"}\n'
            )
            self.assertEqual(shared.read_notes(oracle), {("a.js", 3): "table"})


class GenerateTest(unittest.TestCase):
    def test_the_same_seed_gives_the_same_files(self):
        self.assertEqual(generate.files(5, 1, ts=False), generate.files(5, 1, ts=False))
        self.assertNotEqual(generate.files(5, 1, ts=False), generate.files(5, 2, ts=False))

    def test_each_file_has_comments_and_exports(self):
        for name, text in generate.files(20, 7, ts=True).items():
            self.assertTrue(name.endswith(".ts"))
            self.assertIn("/**", text)
            self.assertIn("export ", text)


if __name__ == "__main__":
    unittest.main()
