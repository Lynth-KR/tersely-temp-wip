"""Tests of the pure parts of the oracle: no container runs."""

import unittest

from . import generate, oracle


class SplitLines(unittest.TestCase):
    def test_splits_at_the_line_ends_of_the_server_only(self):
        self.assertEqual(oracle.split_lines("a\r\nb\nc\rd\x0ce"), ["a\r\n", "b\n", "c\r", "d\x0ce"])


class TailStart(unittest.TestCase):
    def test_counts_characters_and_not_bytes(self):
        line = "---@param é number 世界 tail"
        text = {"col": 20, "end_col": 31, "text": "世界 tail"}
        self.assertEqual(oracle.tail_start(line, text), 20)

    def test_skips_the_mark_of_the_tail(self):
        line = "---@param y number # tail one"
        text = {"col": 19, "end_col": 29, "text": "tail one"}
        self.assertEqual(oracle.tail_start(line, text), 22)


class EnumLines(unittest.TestCase):
    LINES = ("---@alias A", "---plain", "---| 'a' # own", "---| 'b' # second")

    def test_the_comment_of_the_value_line(self):
        self.assertEqual(oracle.enum_lines(list(self.LINES), {"from": 4, "text": "second"}), [4])

    def test_plain_lines_before_the_value_line(self):
        self.assertEqual(oracle.enum_lines(list(self.LINES), {"from": 3, "text": "plain"}), [2])

    def test_lines_that_do_not_fit_give_none(self):
        self.assertEqual(oracle.enum_lines(list(self.LINES), {"from": 3, "text": "other"}), [])


class TextLines(unittest.TestCase):
    def test_skips_blank_lines_and_empty_tails(self):
        lines = ["---", "---@return number #", "--- text"]
        scan = {
            "texts": [
                {"from": 1, "to": 1, "kind": "comment", "text": "-"},
                {"from": 2, "to": 2, "kind": "tail", "text": ""},
                {"from": 3, "to": 3, "kind": "comment", "text": "- text"},
            ]
        }
        self.assertEqual(list(oracle.text_lines(lines, scan)), [3])


class Generator(unittest.TestCase):
    def test_the_same_seed_gives_the_same_files(self):
        self.assertEqual(generate.files(5, 7), generate.files(5, 7))

    def test_a_marker_word_never_occurs_in_the_source(self):
        for text in generate.files(20, 1).values():
            self.assertNotRegex(text, oracle.MARK)


if __name__ == "__main__":
    unittest.main()
