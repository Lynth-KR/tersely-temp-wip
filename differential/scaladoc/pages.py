"""Reads where the words of a stand-in land in the HTML that a Scaladoc writes for it.

A member has a doc section: `memberDocumentation` and `documentableBrief` in Scala 3, `fullcomment` and `shortcomment`
in Scala 2.
The words in the text nodes of a doc section give the role of their lines:

- a word inside `<pre>` is code
- a word elsewhere in the doc section is prose
- a line without a word in the section is markup, because the tool dropped its text or showed it elsewhere
"""

import re
from html.parser import HTMLParser

from ..common import marker

SECTIONS = {"memberDocumentation", "documentableBrief", "fullcomment", "shortcomment"}
VOID = {"area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"}
SKIPPED = {"script", "style", "head"}

# The roles of a line, in the order that wins when the words of one line land in more than one place.
CODE, PROSE, TABLE = "code", "prose", "table"


class _Page(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.stack: list[tuple[str, frozenset[str]]] = []
        # The line numbers of the words, by where they landed.
        self.landed: dict[int, set[str]] = {}

    def handle_starttag(self, tag, attrs):
        if tag in VOID:
            return
        classes = frozenset(dict(attrs).get("class", "").split())
        self.stack.append((tag, classes))

    def handle_endtag(self, tag):
        for at in range(len(self.stack) - 1, -1, -1):
            if self.stack[at][0] == tag:
                del self.stack[at:]
                return

    def handle_data(self, data):
        names = [tag for tag, _ in self.stack]
        if SKIPPED.intersection(names):
            return
        if not any(classes & SECTIONS for _, classes in self.stack):
            return
        for line in marker.lines_in(data):
            where = CODE if "pre" in names else TABLE if {"td", "th"}.intersection(names) else PROSE
            self.landed.setdefault(line, set()).add(where)


def landings(html: str) -> dict[int, set[str]]:
    """Returns where the word of each line landed in the doc sections of the page `html`: `code`, `table` or `prose`."""
    page = _Page()
    page.feed(html)
    page.close()
    return page.landed


def role_of(places: set[str] | None) -> tuple[str, str | None]:
    """Returns the role of a line from where its word landed, and `table` when it sits in a table cell."""
    if not places:
        return "markup", None
    if CODE in places:
        return "code", None
    if TABLE in places:
        return "prose", TABLE
    return "prose", None


OBJECT_PAGE = re.compile(r"(?:^|/)O(\d+)\$\.html$")
