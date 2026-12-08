"""The known differences between LDoc and the reader of Tersely, with the reasons."""

import re
from collections import defaultdict

from ..common.compare import Excuse
from ..common.schema import OracleRow, effective_role

# `ldoc/html/ldoc_ltp.lua` shows the value of these tags through `M(...)` in the list of the module information.
# ADR 22 makes the value of such a tag markup in every format, because a version, a date or a name is no sentence.
VALUE_TAGS = {"author", "copyright", "release", "license"}
# The tags that give the list of parameters or fields, and `ldoc.lua` names the aliases.
NAMED_TAGS = {"param", "field", "string", "number", "int", "bool", "func", "tab", "thread"}
TYPED_TAGS = {"tparam", "tfield"}
FIELD_TAGS = {"field", "tfield"}
# The tags that LDoc shows for a function.
FUNCTION_TAGS = NAMED_TAGS | TYPED_TAGS | {"return", "treturn", "raise", "error"} - FIELD_TAGS
FUNCTION = re.compile(r"\s*(local\s+)?function\b|.*=\s*function\b")

TAG = re.compile(r"\s*-+\s*@(\w+)(?:\[[^\]]*\])?(?:\s+(.*))?")
COMMENT = re.compile(r"\s*--")
NAME_RUN = re.compile(r"[A-Za-z0-9_.:]+")
SENTENCE = re.compile(r"[.?]\s")
PRE = re.compile(r"</?pre\b", re.IGNORECASE)
BLOCK_OPENER = re.compile(r"\s*--\[(=*)\[-")
BANNER = re.compile(r"\s*(-{4,}\s*$|-{5,})")


def tag_line(lines: list[str], line: int) -> tuple[int, str] | None:
    """Returns the line and the name of the tag whose value holds the line, by walking up through the comment lines."""
    for index in range(line - 1, -1, -1):
        if not COMMENT.match(lines[index]):
            return None
        found = TAG.match(lines[index])
        if found:
            return index + 1, found.group(1)
    return None


def item_name(lines: list[str], number: int, tag: str) -> str | None:
    """Returns the name that the tag line `number` gives to a parameter or a field.

    This follows `Item:split_param` in `ldoc/doc.lua`.
    The name is the first run of letters, digits and `_`, `.` or `:` in the value after the type.
    The value can span the lines after the tag line.
    """
    first = TAG.match(lines[number - 1])
    value = first.group(2) or ""
    for text in lines[number:]:
        if not COMMENT.match(text) or TAG.match(text):
            break
        value += "\n" + body_of(text)
    if tag in TYPED_TAGS:
        value = re.sub(r"^\s*\S+", "", value, count=1)
    found = NAME_RUN.search(value)
    return found.group(0) if found else None


def later_with_name(lines: list[str], number: int, tag: str) -> bool:
    """Reports whether a later tag of the comment names the same parameter or field as the tag line `number`."""
    name = item_name(lines, number, tag)
    if name is None:
        return False
    for index in range(number, len(lines)):
        if not COMMENT.match(lines[index]):
            return False
        found = TAG.match(lines[index])
        if found and found.group(1) in NAMED_TAGS | TYPED_TAGS and item_name(lines, index + 1, found.group(1)) == name:
            return True
    return False


def declaration(lines: list[str], line: int) -> str:
    """Returns the first line of code after the comment that holds the line."""
    for index in range(line - 1, len(lines)):
        if not COMMENT.match(lines[index]) and lines[index].strip():
            return lines[index]
    return ""


def in_block(lines: list[str], line: int) -> bool:
    """Reports whether the line sits in a `--[[--` block that LDoc takes as a doc comment.

    LDoc takes the block to the first later line that holds its closing brackets, and not before the line after the
    opener.
    """
    for index in range(line - 1, -1, -1):
        opener = BLOCK_OPENER.match(lines[index])
        if opener:
            closer = f"]{opener.group(1)}]"
            return not any(closer in text for text in lines[index + 1 : line - 1])
    return False


def starts_with_banner(lines: list[str], line: int) -> bool:
    """Reports whether the run of comment lines that holds the line starts with a banner of dashes."""
    start = line - 1
    while start > 0 and COMMENT.match(lines[start - 1]):
        start -= 1
    return BANNER.match(lines[start]) is not None


def body_of(text: str) -> str:
    """Returns a line of a comment without its dashes."""
    return re.sub(r"^\s*-+", "", text)


def indent_of(text: str) -> int:
    """Returns the width of the indent of the line after the dashes, with a tab as four columns."""
    body = body_of(text).replace("\t", "    ")
    return len(body) - len(body.lstrip())


def run_start(lines: list[str], line: int) -> int:
    """Returns the index of the first line of the run of comment lines that holds the line."""
    start = line - 1
    while start > 0 and COMMENT.match(lines[start - 1]):
        start -= 1
    return start


def after_fence(lines: list[str], line: int) -> bool:
    """Reports whether a fence of three backticks lies at the line or before it in its comment."""
    return any(body_of(text).strip().startswith("```") for text in lines[run_start(lines, line) : line])


def joined_start(lines: list[str], line: int) -> bool:
    """Reports whether LDoc loses the indent of the line, because it strips the text or joins it to the line before.

    LDoc strips the summary and the value of a tag.
    It joins the description to the summary with a space.
    Without a sentence end in the text, `extract_tags` in `ldoc/parse.lua` ends the summary at the first blank line.
    The description then starts on the line of the summary.
    """
    start = run_start(lines, line)
    row = line - 1
    if row > start:
        before = TAG.match(lines[row - 1])
        if before and not (before.group(2) or "").strip():
            return True
    end = start
    while end < len(lines) and COMMENT.match(lines[end]) and not TAG.match(lines[end]):
        end += 1
    body = [body_of(text) for text in lines[start:end]]
    texts = [number for number, text in enumerate(body) if text.strip()]
    if not texts or row >= end:
        return False
    if row == start + texts[0]:
        return True
    if SENTENCE.search("\n".join(body[texts[0] :])):
        return False
    blanks = [number for number in range(texts[0], len(body)) if not body[number].strip()]
    return bool(blanks) and row == start + next((n for n in range(blanks[0], len(body)) if body[n].strip()), -1)


def in_pre(lines: list[str], line: int) -> bool:
    """Reports whether a `<pre>` element of the comment is open at the end of the line."""
    start = line - 1
    while start > 0 and COMMENT.match(lines[start - 1]):
        start -= 1
    inside = False
    for text in lines[start:line]:
        for tag in PRE.findall(text):
            inside = not tag.startswith("</")
    return inside


def excuses(
    style: str,
    sources: dict[str, str],
    notes: dict[tuple[str, int], str],
    keys: set[tuple[str, int]],
    name_defects: bool = False,
) -> list[Excuse]:
    """Returns the excuses.

    `sources` holds the text of each file, `notes` the notes of the oracle by `(path, line)`, and `keys` the rows.
    With `name_defects`, the excuses also cover the open defects of the reader and of the shared layer, each with its
    name.
    This sorts the known defects away, so that a new difference shows.
    """
    split = {path: text.split("\n") for path, text in sources.items()}
    blocks: dict[int, dict] = {}

    def block_rows(rows) -> dict:
        """Groups the lines of the oracle rows by the block of Tersely, once for each set of rows."""
        if id(rows) not in blocks:
            grouped = defaultdict(list)
            for (path, line), row in rows.items():
                if (path, line) in keys:
                    grouped[(path, row["block"])].append(line)
            blocks[id(rows)] = grouped
        return blocks[id(rows)]

    def dropped_comment(oracle: OracleRow, row, rows) -> bool:
        if notes.get((oracle.path, oracle.line)) != "dropped" or row is None:
            return False
        lines = block_rows(rows)[(oracle.path, row["block"])]
        return all(notes.get((oracle.path, line)) in ("dropped", "head") for line in lines)

    def value_tag(oracle: OracleRow, row, rows) -> bool:
        if row is None or oracle.role != "prose" or row["role"] != "markup":
            return False
        found = tag_line(split[oracle.path], oracle.line)
        return found is not None and found[1] in VALUE_TAGS

    def title(oracle: OracleRow, row, rows) -> bool:
        return row is not None and notes.get((oracle.path, oracle.line)) == "title" and effective_role(row) == "prose"

    def repeated_name(oracle: OracleRow, row, rows) -> bool:
        if notes.get((oracle.path, oracle.line)) != "dropped":
            return False
        found = tag_line(split[oracle.path], oracle.line)
        return found is not None and found[1] in NAMED_TAGS | TYPED_TAGS and later_with_name(split[oracle.path], *found)

    def tag_kind(tags: set[str], function: bool):
        """Returns the test of a dropped row whose tag belongs to `tags`, and whose item is a function or is none."""

        def test(oracle: OracleRow, row, rows) -> bool:
            if notes.get((oracle.path, oracle.line)) != "dropped":
                return False
            found = tag_line(split[oracle.path], oracle.line)
            is_function = FUNCTION.match(declaration(split[oracle.path], oracle.line)) is not None
            return found is not None and found[1] in tags and is_function == function

        return test

    def dotted_name(oracle: OracleRow, row, rows) -> bool:
        if notes.get((oracle.path, oracle.line)) != "dropped":
            return False
        found = tag_line(split[oracle.path], oracle.line)
        if found is None or found[1] not in NAMED_TAGS | TYPED_TAGS | FIELD_TAGS:
            return False
        name = item_name(split[oracle.path], *found)
        return name is not None and "." in name.strip(".") and not name.startswith("...")

    def html_block(oracle: OracleRow, row, rows) -> bool:
        return (
            row is not None
            and oracle.role == "code"
            and effective_role(row) == "prose"
            and in_pre(split[oracle.path], oracle.line)
        )

    def block_comment(oracle: OracleRow, row, rows) -> bool:
        return row is not None and row["format"] == "comment" and in_block(split[oracle.path], oracle.line)

    def banner_comment(oracle: OracleRow, row, rows) -> bool:
        return row is not None and row["format"] == "comment" and starts_with_banner(split[oracle.path], oracle.line)

    def fenced(oracle: OracleRow, row, rows) -> bool:
        return (
            row is not None
            and oracle.role == "prose"
            and effective_role(row) == "code"
            and after_fence(split[oracle.path], oracle.line)
        )

    def first_line(oracle: OracleRow, row, rows) -> bool:
        return (
            row is not None
            and oracle.role == "prose"
            and effective_role(row) == "code"
            and joined_start(split[oracle.path], oracle.line)
        )

    def indented(oracle: OracleRow, row, rows) -> bool:
        return (
            row is not None
            and oracle.role == "code"
            and effective_role(row) == "prose"
            and indent_of(split[oracle.path][oracle.line - 1]) >= 4
        )

    def reverse_indent(oracle: OracleRow, row, rows) -> bool:
        return (
            row is not None
            and oracle.role == "prose"
            and effective_role(row) == "code"
            and indent_of(split[oracle.path][oracle.line - 1]) >= 4
        )

    found = [
        Excuse(
            "LDoc renders nothing of the comment, because no declaration that it reads follows, or it attaches the"
            " comment to no item, and Tersely cannot know that",
            dropped_comment,
        ),
        Excuse(
            "LDoc shows the value of @author, @copyright, @release and @license, and ADR 22 makes it markup",
            value_tag,
        ),
        Excuse(
            "LDoc shows the summary of a section as its title, and ADR 22 makes a title prose",
            title,
        ),
        Excuse(
            "LDoc keeps the text of the last tag when two @param or @field tags name the same parameter",
            repeated_name,
        ),
        Excuse(
            "LDoc shows @field and @tfield only for an item that is no function, and the code that follows decides the"
            " kind of the item",
            tag_kind(FIELD_TAGS, True),
        ),
        Excuse(
            "LDoc shows the parameters and the returns of a function only, and the code that follows decides the kind"
            " of the item",
            tag_kind(FUNCTION_TAGS, False),
        ),
        Excuse(
            "LDoc shows a parameter with a dot in its name, such as `x.y`, only under the parameter `x`",
            dotted_name,
        ),
    ]
    if style == "ldoc-markdown":
        found.append(Excuse("body_roles gives an HTML block no role, and <pre> is one", html_block))
    if name_defects:
        if style == "ldoc":
            found.append(
                Excuse("open defect 3: the text of the format `plain` is HTML, and a <pre> block is code", html_block)
            )
        if style == "ldoc-markdown":
            found += [
                Excuse(
                    "open defect 4: the processors markdown and lunamark of LDoc read no fence of backticks as code,"
                    " and the lines after it in the comment differ too",
                    fenced,
                ),
                Excuse(
                    "open defect 7: a line with an indent of four columns is code in CommonMark, where the processor"
                    " markdown of LDoc reads a continuation, as after the line `- - -`",
                    reverse_indent,
                ),
                Excuse(
                    "open defect 6: LDoc strips the summary, so an indent on the first line of a comment makes no code",
                    first_line,
                ),
                Excuse(
                    "open defect 5: the processor markdown of LDoc reads a line with an indent of four columns as"
                    " code also right after a line of text",
                    indented,
                ),
            ]
        found += [
            Excuse("open defect 1: Tersely reads no `--[[--` block as an LDoc comment", block_comment),
            Excuse("open defect 2: a comment that opens with a banner of dashes is no LDoc comment", banner_comment),
        ]
    return found
