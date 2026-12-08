"""Checks of the stand-in and of the reading of the pages.
Run `python3 -m unittest differential.scaladoc.test_scaladoc` from the repository root."""

import unittest

from ..common import marker
from . import pages, standin


class DocCommentsTest(unittest.TestCase):
    def test_a_doc_comment_is_found_with_its_line(self):
        found = standin.doc_comments("package a\n\n/** Doc. */\ndef f = 1\n")
        self.assertEqual([(c.line, "/** Doc. */") for c in found], [(3, "/** Doc. */")])

    def test_other_comments_strings_and_characters_hold_none(self):
        source = 'val a = "/** s */"\nval b = \'"\' // /** c */\n/* /** n */ */\n/**/\nval c = """/** t */"""\n'
        self.assertEqual(standin.doc_comments(source), [])

    def test_an_interpolated_string_holds_code_with_strings(self):
        source = 's"${f("}")} /** s */"\n/** Doc. */\n'
        self.assertEqual([c.line for c in standin.doc_comments(source)], [2])

    def test_a_nested_comment_ends_with_its_outer_comment(self):
        source = "/** a /* b */ c */\n/** d */\n"
        self.assertEqual([c.line for c in standin.doc_comments(source)], [1, 2])


class MarkTest(unittest.TestCase):
    def mark(self, comment: str) -> str:
        return standin.mark_comment(comment, 10, marker.word).text

    def test_each_line_with_text_gets_its_word(self):
        self.assertEqual(
            self.mark("/** One.\n *\n *  Two.\n */"),
            "/** One. tsly10z\n *\n *  Two. tsly12z\n */",
        )

    def test_the_word_goes_before_the_end_of_the_comment(self):
        self.assertEqual(self.mark("/** One. */"), "/** One. tsly10z */")

    def test_a_structure_gets_no_word(self):
        comment = "/**\n * ```scala\n * x\n * ```\n * {{{\n * y\n * }}}\n * ----\n * @param a\n * <ul>\n */"
        self.assertEqual(self.mark(comment), comment.replace(" * x", " * x tsly12z").replace(" * y", " * y tsly15z"))

    def test_the_word_stays_inside_a_title_a_table_row_and_a_code_block(self):
        self.assertEqual(
            self.mark("/**\n * = T =\n * | a |\n * {{{ x }}}\n */"),
            ("/**\n * = T tsly11z =\n * | a tsly12z |\n * {{{ x tsly13z }}}\n */"),
        )

    def test_a_snippet_flag_goes(self):
        self.assertIn("```scala\n", self.mark("/**\n * ```scala sc:compile\n * x\n * ```\n */"))

    def test_the_tag_of_a_line_is_the_last_tag_outside_a_code_block(self):
        marked = standin.mark_comment("/**\n * @see a\n * ```\n * @x y\n * ```\n * b\n */", 1, marker.word)
        self.assertEqual(marked.tags, {2: "see", 4: "see", 6: "see"})

    def test_a_define_cuts_the_comment_from_its_line_on(self):
        marked = standin.mark_comment("/**\n * a\n * @define x y\n * @param n b\n */", 1, marker.word)
        self.assertEqual(marked.cut, {3, 4})


class StandinTest(unittest.TestCase):
    def test_the_lines_stay_where_they_were(self):
        built = standin.standin("package a\nval x = 1\n/** Doc.\n */\ndef f(n: Int) = 1\n", "O1", marker.word)
        lines = built.text.split("\n")
        self.assertEqual(lines[2], "/** Doc. tsly3z")
        self.assertTrue(lines[3].startswith(" */ def d1"))

    def test_the_parameters_of_the_tags_are_declared(self):
        self.assertEqual(
            standin.signature("/**\n * @tparam T t\n * @param n x\n * @param type y\n */", 1),
            "def d1[`T`](`n`: Int, `type`: Int): Int = 0",
        )

    def test_a_deprecated_tag_marks_the_member(self):
        self.assertTrue(standin.signature("/** @deprecated x */", 2).startswith("@deprecated("))


class PagesTest(unittest.TestCase):
    def test_a_word_in_a_pre_is_code_and_in_a_paragraph_prose(self):
        html = (
            '<div class="memberDocumentation"><p>a tsly1z</p><pre><code>b tsly2z</code></pre>'
            "<table><tr><td>c tsly3z</td></tr></table></div><p>outside tsly4z</p>"
        )
        landed = pages.landings(html)
        self.assertEqual(pages.role_of(landed.get(1)), ("prose", None))
        self.assertEqual(pages.role_of(landed.get(2)), ("code", None))
        self.assertEqual(pages.role_of(landed.get(3)), ("prose", "table"))
        self.assertEqual(pages.role_of(landed.get(4)), ("markup", None))


if __name__ == "__main__":
    unittest.main()
