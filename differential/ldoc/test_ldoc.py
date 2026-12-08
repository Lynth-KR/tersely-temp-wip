"""Checks of the LDoc harness code, which need no container.
Run `python3 -m unittest differential.ldoc.test_ldoc` from the repository root."""

import unittest

from . import excuses, generate, oracle

PAGE = """<html><head><title>word tsly1z</title></head><body>
<div id="navigation"><h1>tsly2z</h1></div>
<div id="content">
<h1>Module <code>m</code></h1>
<p>Summary tsly3z</p>
<table class="function_list"><tr>
<td class="name"><a href="#f">f</a></td><td class="summary">Summary tsly4z</td></tr></table>
<h2 class="section-header "><a name="S"></a>Section tsly5z</h2>
<dl class="function"><dt><strong>f (a)</strong></dt><dd>
<p>Text with <code>inline tsly6z</code></p>
<pre><code>code tsly7z
</code></pre>
<ul><li><span class="parameter">a tsly8z</span>
<span class="types"><span class="type">string</span></span>
 the text tsly9z
</li></ul>
<ul><pre class="example">usage tsly10z</pre></ul>
</dd></dl></div></body></html>
"""


class OracleTest(unittest.TestCase):
    def test_a_word_lands_in_its_role(self):
        roles, titles = oracle.classify(PAGE)
        self.assertEqual(
            {number: sorted(found) for number, found in roles.items()},
            {
                3: ["prose"],
                5: ["markup"],
                6: ["prose"],
                7: ["code"],
                8: ["markup"],
                9: ["prose"],
                10: ["code"],
            },
        )
        self.assertEqual(titles, {5})

    def test_the_frames_of_the_helper_are_read(self):
        data = (
            b"FILE a.lua\nSTATUS ok\nMARKED 1,3\nHEADS 2\nERR 4\nwarn\nPAGE out/index.html 5\n<p>\xc3\xa9\n\nEND\n"
            b"FILE b.lua\nSTATUS failed\nMARKED \nHEADS \nERR 0\n\nEND\n"
        )
        first, second = oracle.parse_frames(data)
        self.assertEqual((first.path, first.status, first.marked, first.heads), ("a.lua", "ok", [1, 3], [2]))
        self.assertEqual(first.errors, "warn")
        self.assertEqual(first.pages, {"out/index.html": "<p>é"})
        self.assertEqual((second.status, second.marked, second.pages), ("failed", [], {}))

    def test_a_word_that_no_page_holds_is_dropped(self):
        frame = oracle.Frame("a.lua", "ok", [3, 5, 9], [2], "", {"out/index.html": PAGE})
        rows, notes = oracle.frame_rows(frame)
        self.assertEqual(
            [(row.line, row.role) for row in rows], [(2, "markup"), (3, "prose"), (5, "markup"), (9, "prose")]
        )
        self.assertEqual(notes, {2: "head", 5: "title"})
        rows, notes = oracle.frame_rows(oracle.Frame("a.lua", "ok", [11], [], "", {"out/index.html": PAGE}))
        self.assertEqual((rows[0].role, notes), ("markup", {11: "dropped"}))


class ExcuseTest(unittest.TestCase):
    def test_a_tag_holds_its_continuation_lines(self):
        lines = ["--- Text.", "-- @param[opt] x The x", "--   more", "function f(x) end"]
        self.assertEqual(excuses.tag_line(lines, 3), (2, "param"))
        self.assertIsNone(excuses.tag_line(lines, 1))
        self.assertEqual(excuses.declaration(lines, 2), "function f(x) end")

    def test_the_last_tag_of_a_name_wins(self):
        lines = ["-- @param x one", "-- @tparam string x two", "-- @param y three"]
        self.assertTrue(excuses.later_with_name(lines, 1, "param"))
        self.assertFalse(excuses.later_with_name(lines, 2, "tparam"))

    def test_a_block_runs_to_the_line_after_its_opener(self):
        lines = ["--[[-- one ]]", "text", "]]", "x = 1", "-- note"]
        self.assertTrue(excuses.in_block(lines, 2))
        self.assertTrue(excuses.in_block(lines, 3))
        self.assertFalse(excuses.in_block(lines, 5))

    def test_a_pre_element_spans_lines(self):
        lines = ["-- <pre>", "-- x", "-- </pre> y", "-- z"]
        self.assertEqual([excuses.in_pre(lines, number) for number in (1, 2, 3, 4)], [True, True, False, False])

    def test_a_banner_starts_a_run(self):
        self.assertTrue(excuses.starts_with_banner(["------", "--- Text"], 2))
        self.assertFalse(excuses.starts_with_banner(["--- Text", "-- more"], 2))

    def test_the_indent_counts_a_tab_as_four_columns(self):
        self.assertEqual([excuses.indent_of(text) for text in ("--  a", "--\ta", "-- a")], [2, 4, 1])

    def test_a_fence_after_which_a_comment_differs(self):
        lines = ["--- First", "-- ```", "-- x"]
        self.assertTrue(excuses.after_fence(lines, 3))
        self.assertFalse(excuses.after_fence(lines, 1))

    def test_the_indent_is_lost_at_the_start_of_a_text(self):
        # LDoc strips the summary and the value of a bare tag.
        self.assertTrue(excuses.joined_start(["---   First", "-- more"], 1))
        self.assertTrue(excuses.joined_start(["--- Text.", "-- @return", "--   code"], 3))
        # Without a sentence end, the description starts on the line of the summary.
        self.assertTrue(excuses.joined_start(["--- A", "-- B", "--", "--     C"], 4))
        self.assertFalse(excuses.joined_start(["--- A.", "--", "--     C"], 3))
        self.assertFalse(excuses.joined_start(["--- A", "-- B", "--     C"], 3))


class GenerateTest(unittest.TestCase):
    def test_the_files_depend_on_the_seed_only(self):
        self.assertEqual(generate.files(5, 3), generate.files(5, 3))
        self.assertNotEqual(generate.files(5, 3), generate.files(5, 4))

    def test_each_file_starts_with_a_module_comment(self):
        for text in generate.files(20, 1).values():
            self.assertTrue(text.startswith("--- Module summary.\n-- A module.\n-- @module f"))


if __name__ == "__main__":
    unittest.main()
