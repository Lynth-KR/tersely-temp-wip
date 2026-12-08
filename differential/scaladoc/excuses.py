"""The known differences between the Scaladoc reader of Tersely and the Scaladocs."""

import re

from ..common.compare import Difference, Excuse
from ..common.schema import effective_role

# ADR 22 makes the value of these tags markup in every format.
# The value is a version, a date, a name, a reference or a label, also where Scaladoc renders its text.
VALUE_TAGS = {"since", "version", "date", "author", "copyright", "see", "sa", "license"}


def excuses(notes: dict[tuple[str, int], dict]) -> list[Excuse]:
    """Returns the known differences.
    `notes` holds the rows of the oracle by `(path, line)`, with the tag and the place of each line."""

    def note(oracle, key: str):
        return notes[(oracle.path, oracle.line)][key]

    return [
        Excuse(
            "ADR 22: the value of @since, @version, @author, @see and similar tags is markup in every format",
            lambda oracle, row, rows: (
                oracle.role == "prose"
                and row is not None
                and row["role"] == "markup"
                and note(oracle, "tag") in VALUE_TAGS
            ),
        ),
        Excuse(
            "ADR 22: a table is markup, because its cells are no sentences",
            lambda oracle, row, rows: (
                oracle.role == "prose"
                and row is not None
                and row["role"] == "markup"
                and note(oracle, "where") == "table"
            ),
        ),
        Excuse(
            "shared layer: the extraction reads a comment that starts with `/***` as a banner, and Scaladoc reads it as"
            " a doc comment",
            lambda oracle, row, rows: row is not None and row["format"] == "comment" and note(oracle, "banner"),
        ),
    ]


# The tags whose text Scaladoc renders for a member.
# It drops the text of any other tag.
RENDERED = {"param", "tparam", "throws", "return", "note", "todo", "example", "deprecated", "see", "since", "version"}
_HEAD = re.compile(r"^\s*(?:/\*\*)?\s*\*?\s*@\w")


def family(difference: Difference, notes: dict[tuple[str, int], dict], style: str) -> str:
    """Names the defect that a difference shows, from what the oracle knows of its line.

    The names are the headings of the list of defects in `README.md`.
    A difference that none of them covers is `unclassified`.
    """
    oracle, row = difference.oracle, difference.tersely
    if row is None:
        return "no row"
    note = notes[(oracle.path, oracle.line)]
    features = set(note["features"])
    if style == "wiki":
        # Only Scala 3 has front matter, `sc-hidden` and the `cleanHtml` that eats text.
        features -= {"front-matter", "hidden", "angle"}
    tag = note["tag"]
    mine = effective_role(row)
    head = bool(_HEAD.match(row["source"]))
    if note["cut"] and oracle.role == "markup":
        return "text after @define or @usecase"
    if "front-matter" in features and oracle.role == "markup":
        return "YAML front matter"
    if "hidden" in features and oracle.role == "markup" and mine == "code":
        return "sc-hidden snippet"
    if "angle" in features and oracle.role == "markup":
        return "text that cleanHtml takes for a tag"
    if row["source"].strip().lstrip("*").strip() in ("//{", "//}") and oracle.role == "markup":
        return "snippet lines //{ and //}"
    if "empty-element" in features:
        return "fence after a <p/> line"
    if "fence-in-line" in features:
        return "fence after text in a line"
    if tag is not None and not head:
        if oracle.role == "markup" and mine in ("prose", "code") and tag not in RENDERED:
            return "text after the head of a markup tag"
        if oracle.role == "prose" and mine == "code":
            return "indented text of a tag"
        if oracle.role == "code":
            return "indented fence in the text of a tag"
    return "unclassified"
