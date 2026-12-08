"""Turns a Scala file into the stand-in that the doc tools read, with a unique word on each line of each doc comment.

Both Scaladocs read a program.
Scala 3 reads TASTy, so the code must compile, and a real file such as one of Cats needs its dependencies.
The stand-in keeps only the doc comments of the file, at their own lines.
It puts a trivial `def` after each comment and wraps them all in one object.
The line numbers of the stand-in are the line numbers of the file.
So the rows that the oracle gives hold the paths and lines of the original, which Tersely reads.
"""

import re
from dataclasses import dataclass


@dataclass(frozen=True)
class DocComment:
    """A `/** */` comment of a file, with the offsets of its first and last character."""

    start: int
    end: int
    line: int


class _Scanner:
    """Reads Scala code and finds its doc comments."""

    def __init__(self, source: str):
        self.source = source
        self.found: list[DocComment] = []
        self.line = 1
        self.seen = 0

    def line_at(self, offset: int) -> int:
        self.line += self.source.count("\n", self.seen, offset)
        self.seen = offset
        return self.line

    def code(self, index: int, in_block: bool) -> int:
        """Scans code from `index`, and returns the offset where it stops.

        In a `${ }` block of a string it stops after the closing brace, and else at the end of the source.
        """
        source = self.source
        size = len(source)
        depth = 0
        while index < size:
            char = source[index]
            pair = source[index : index + 2]
            if pair == "//":
                end = source.find("\n", index)
                index = size if end < 0 else end
            elif pair == "/*":
                end = _block_end(source, index)
                if source.startswith("/**", index) and not source.startswith("/**/", index):
                    self.found.append(DocComment(index, end, self.line_at(index)))
                index = end
            elif char == '"':
                index = self.string(index)
            elif char == "'":
                match = _CHARACTER.match(source, index)
                index = match.end() if match else index + 1
            elif char == "`":
                end = source.find("`", index + 1)
                index = size if end < 0 else end + 1
            elif char == "{":
                depth += 1
                index += 1
            elif char == "}":
                index += 1
                if in_block and depth == 0:
                    return index
                depth -= 1
            else:
                index += 1
        return size

    def string(self, index: int) -> int:
        """Skips the string literal whose opening quote is at `index`, and returns the offset after it."""
        source = self.source
        size = len(source)
        triple = source.startswith('"""', index)
        interpolated = index > 0 and (source[index - 1].isalnum() or source[index - 1] == "_")
        index += 3 if triple else 1
        while index < size:
            char = source[index]
            if triple and source.startswith('"""', index):
                index += 3
                while index < size and source[index] == '"':
                    index += 1
                return index
            if not triple and char == "\\":
                index += 2
            elif not triple and char == '"':
                return index + 1
            elif not triple and char == "\n":
                return index
            elif interpolated and char == "$" and source.startswith(("$$", '$"'), index):
                index += 2
            elif interpolated and char == "$" and source.startswith("${", index):
                index = self.code(index + 2, True)
            else:
                index += 1
        return size


_CHARACTER = re.compile(r"'(?:\\[^'\n]*|[^\\'\n])'")


def doc_comments(source: str) -> list[DocComment]:
    """Finds the doc comments of Scala `source`, outside strings, characters and other comments.

    Scala nests block comments, allows triple-quoted strings, and holds `${ }` blocks in an interpolated string.
    """
    scanner = _Scanner(source)
    scanner.code(0, False)
    return scanner.found


def _block_end(source: str, index: int) -> int:
    """Returns the offset after the `*/` that closes the block comment at `index`, counting nested comments."""
    depth = 0
    size = len(source)
    while index < size:
        pair = source[index : index + 2]
        if pair == "/*":
            depth += 1
            index += 2
        elif pair == "*/":
            depth -= 1
            index += 2
            if depth == 0:
                return index
        else:
            index += 1
    return size


# What the cleaner of a tool keeps of a line is the text after the star.
_STAR = re.compile(r"[ \t]*\*(?!/)")
_FENCE = re.compile(r"^(```|~~~)")
_RULE = re.compile(r"^[-=_*|:+ \t]{3,}$")
_LINK_DEFINITION = re.compile(r"""^\[[^\]]+\]:\s*\S+(?:\s+(?:"[^"]*"|'[^']*'|\([^)]*\)))?$""")
_TAG = re.compile(r"^@(\w+)(.*)$")
# A line of tags only, such as `<ul>`, has no text, and a word becomes its text.
_HTML_ONLY = re.compile(r"^(?:</?[A-Za-z][^<>]*>\s*)+$")
_TITLE = re.compile(r"^(=+)([^=].*?)(=+)(?:\s|$)")
_CUT = re.compile(r"@(?:define|usecase)(?!\w)")
# Scala 3 Scaladoc compiles a snippet with a flag such as `sc:compile`, and a word in the code fails it.
_SNIPPET_FLAG = re.compile(r"\s+sc(?:-[\w-]+)?:\S+")
# Tags whose first word is a name, so that a line with the name alone has no text yet.
_NAMED = {"param", "tparam", "throws", "groupdesc", "define", "group", "groupname", "usecase", "groupprio"}
# Tags that the word breaks: the signature of a use case, and the number of a priority.
_NO_WORD = {"usecase", "groupprio"}
_TRAILING = re.compile(r"(\s*(?:\}\}\}|\||=+|(?<=\s)#+))$")


def content_of(line: str, first: bool, last: bool) -> tuple[int, int]:
    """Returns the offsets `(lo, hi)` of the text of a comment line, without `/**`, the star, and `*/`.

    `lo` is where the text starts, and `hi` is where the line ends without the `*/` and the white space.
    """
    lo = 3 if first else 0
    hi = len(line) - 2 if last else len(line)
    hi = max(lo, hi)
    hi = lo + len(line[lo:hi].rstrip())
    if not first:
        star = _STAR.match(line, lo, hi)
        if star:
            lo = star.end()
    return lo, hi


def mark_position(text: str) -> int | None:
    """Returns where in the text of a comment line the word goes, or `None` for a line that must stay as it is.

    The word goes at the end of the text.
    A line that holds only a structure has no word.
    Such lines are a code fence, `{{{` or `}}}`, a rule, a table delimiter and a link definition.
    So are a line of HTML tags only, and a tag whose name or value has no text yet.
    A line that opens a code block, as in `@example {{{`, has none either, because the word lands in the block.
    A word after the closing `}}}`, `|`, `=` or `#` of a code, a table row or a title lands outside it.
    """
    stripped = text.strip()
    if not stripped:
        return None
    if _FENCE.match(stripped) or stripped.count("```") % 2 == 1 or _RULE.match(stripped):
        return None
    if stripped in ("{{{", "}}}") or stripped.endswith("{{{"):
        return None
    if _LINK_DEFINITION.match(stripped) or _HTML_ONLY.match(stripped):
        return None
    tag = _TAG.match(stripped)
    if tag:
        name = tag.group(1)
        words = len(tag.group(2).split())
        if name in _NO_WORD or words <= (1 if name in _NAMED else 0):
            return None
    end = len(text.rstrip())
    title = _TITLE.match(text.lstrip())
    if title:
        # The tool drops the text after the closing `=` of a title, so the word goes inside it.
        return len(text) - len(text.lstrip()) + title.start(2) + len(title.group(2).rstrip())
    trailing = _TRAILING.search(text, 0, end)
    if trailing and trailing.start() > len(text) - len(text.lstrip()):
        end = trailing.start()
    return end


@dataclass(frozen=True)
class Marked:
    """A doc comment with its words, and what the oracle knows of each marked line."""

    text: str
    # The 1-based lines that carry a word, with the name of the tag that the line belongs to (`None` before a tag).
    tags: dict[int, str | None]
    # Whether the comment starts with `/***`, which the extraction of Tersely takes for a banner.
    banner: bool
    # The marked lines from the first line of `@define` or `@usecase` on, where the compiler ends the comment.
    cut: set[int]
    # What the comment holds that a reader can read wrong: see `features`.
    features: frozenset[str]


def features(comment: str) -> frozenset[str]:
    """Names what a comment holds that separates Tersely from Scaladoc.

    - `front-matter` means that the first line with text is `---`, which Scala 3 takes for YAML front matter.
    - `fence-in-line` means text and then a fence in one line, which the pre-parser splits into three lines.
    - `hidden` means a fence with the flag `sc-hidden`, which Scala 3 does not render.
    - `empty-element` means a line that starts with a tag such as `<p/>`.
    - `angle` means a `<` that `cleanHtml` of Scala 3 takes for the start of a tag, up to the next `>`.
    """
    lines = comment.split("\n")
    found = set()
    texts = []
    for offset, line in enumerate(lines):
        lo, hi = content_of(line, offset == 0, offset == len(lines) - 1)
        texts.append(line[lo:hi].strip())
    first = next((text for text in texts if text), "")
    if first == "---":
        found.add("front-matter")
    for text in texts:
        at = text.find("```")
        if at > 0 and text[:at].strip():
            found.add("fence-in-line")
        if text.startswith("```") and "sc-hidden" in text:
            found.add("hidden")
    if any(re.match(r"<\w+\s*/>", text) for text in texts):
        found.add("empty-element")
    joined = "\n".join(texts)
    for match in re.finditer("<", joined):
        space = joined.find(" ", match.start())
        if space not in (-1, match.start() + 1) and joined.find(">", match.start()) != -1:
            found.add("angle")
            break
    return frozenset(found)


def mark_comment(comment: str, first_line: int, word) -> Marked:
    """Appends `word(line)` to each line of the comment text `comment` that can take one.

    `first_line` is the line of the file where the comment starts.
    The tag of a line is the last tag that starts a line outside a code block.
    """
    lines = comment.split("\n")
    out = []
    tags: dict[int, str | None] = {}
    cut: set[int] = set()
    tag: str | None = None
    fenced = False
    braced = False
    cutting = False
    for offset, line in enumerate(lines):
        number = first_line + offset
        if "```" in line:
            line = _SNIPPET_FLAG.sub("", line)
        lo, hi = content_of(line, offset == 0, offset == len(lines) - 1)
        text = line[lo:hi]
        stripped = text.strip()
        if stripped.count("```") % 2 == 1 or stripped.startswith("~~~"):
            fenced = not fenced
        elif not fenced and "{{{" in stripped and "}}}" not in stripped.split("{{{", 1)[1]:
            braced = True
        elif braced and "}}}" in stripped:
            braced = False
        elif not fenced and not braced and (match := _TAG.match(stripped)):
            tag = match.group(1)
        # `removeSections` of the compiler starts at the first line of `@define` or `@usecase`, except the first line.
        cutting = cutting or (offset > 0 and _CUT.match(stripped) is not None)
        at = mark_position(text)
        if at is None:
            out.append(line)
            continue
        tags[number] = tag
        if cutting:
            cut.add(number)
        at += lo
        out.append(f"{line[:at]} {word(number)}{line[at:]}")
    return Marked("\n".join(out), tags, comment.startswith("/***"), cut, features(comment))


_PARAMETER = re.compile(r"^[ \t]*(?:/\*\*|\*)?[ \t]*@(param|tparam)[ \t]+([A-Za-z_]\w*)", re.MULTILINE)


def signature(comment: str, number: int, annotate: bool = True) -> str:
    """Returns a `def` that has each parameter that the comment names with `@param` and `@tparam`.

    Scala 2 Scaladoc shows the text of `@param` only for a parameter that the member has.
    """
    values: list[str] = []
    types: list[str] = []
    for kind, name in _PARAMETER.findall(comment):
        shown = f"`{name}`"
        if kind == "param" and shown not in values:
            values.append(shown)
        elif kind == "tparam" and shown not in types:
            types.append(shown)
    # Scala 3 Scaladoc shows the text of `@deprecated` only for a member that the annotation marks.
    # Scala 2 Scaladoc shows the text of the tag and not the annotation, so it gets none.
    deprecated = (
        '@deprecated("m", "1") '
        if annotate and re.search(r"^[ \t]*(?:/\*\*|\*)?[ \t]*@deprecated\b", comment, re.MULTILINE)
        else ""
    )
    generic = f"[{', '.join(types)}]" if types else ""
    plain = f"({', '.join(f'{name}: Int' for name in values)})" if values else ""
    return f"{deprecated}def d{number}{generic}{plain}: Int = 0"


@dataclass(frozen=True)
class Standin:
    """The stand-in of one file: its text, and what the oracle knows of each marked line."""

    text: str
    tags: dict[int, str | None]
    banners: set[int]
    cut: set[int]
    features: dict[int, frozenset[str]]
    comments: int


def standin(source: str, name: str, word, annotate: bool = True) -> Standin:
    """Builds the stand-in of `source` with the object `name`.

    `annotate` marks a member whose comment has `@deprecated`, as Scala 3 needs."""
    comments = doc_comments(source)
    pieces = ["package p; object " + name + " { "]
    tags: dict[int, str | None] = {}
    banners: set[int] = set()
    cut: set[int] = set()
    kinds: dict[int, frozenset[str]] = {}
    seen = 0
    for number, found in enumerate(comments, 1):
        pieces.append("\n" * source.count("\n", seen, found.start))
        marked = mark_comment(source[found.start : found.end], found.line, word)
        tags.update(marked.tags)
        cut.update(marked.cut)
        kinds.update({line: marked.features for line in marked.tags})
        if marked.banner:
            banners.update(marked.tags)
        pieces.append(marked.text + " " + signature(marked.text, number, annotate) + " ")
        seen = found.end
    pieces.append("\n}\n")
    return Standin("".join(pieces), tags, banners, cut, kinds, len(comments))
