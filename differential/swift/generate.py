"""Generates Swift files with doc comments of random blocks, for the fuzz run.

Each file holds a few declarations, and each declaration has a doc comment of `///` lines or of a `/** */` block.
The names of the declarations are unique, because the files of a run form one module.
The blocks are the shapes that swift-markdown and `DocC` tell apart.
They are paragraphs, lists, indented and fenced code, callouts, asides, block quotes, HTML, headings, tables, link
definitions, block directives and Doxygen commands.
"""

import random

WORDS = ["parse", "the", "value", "of", "a", "file", "returns", "error", "when", "empty", "reader", "name", "index"]
TAGS = [
    "Returns",
    "Parameter x",
    "Parameters",
    "Throws",
    "Note",
    "Important",
    "Warning",
    "Tip",
    "Complexity",
    "Precondition",
    "Since",
    "Author",
    "SeeAlso",
    "Keyword",
    "Tag",
    "Experiment",
    "Remarks",
    "DictionaryKey k",
    "PossibleValues",
    "HTTPResponse 200",
    "Return",
    "Throws an error",
    "See Also",
    "Note ",
]
DOXYGEN = [
    "\\param x",
    "@param y",
    "\\returns",
    "@return",
    "\\brief",
    "\\note",
    "@discussion",
    "\\result",
    "\\abstract",
]
DIRECTIVES = ["@Metadata {", "@Foo(x: 1) {", "@DeprecationSummary {", "@Bar", "@Baz(a,", "}"]
INDENTS = ["", "", "", " ", "  ", "    ", "\t"]


def words(rng: random.Random, low: int = 1, high: int = 6) -> str:
    return " ".join(rng.choices(WORDS, k=rng.randint(low, high)))


def paragraph(rng: random.Random) -> list[str]:
    text = [words(rng).capitalize() + rng.choice(["", ".", ":", " `code`", " *em*", " my_name", " Café 世界"])]
    if rng.random() < 0.4:
        text.append(rng.choice(["", "  "]) + words(rng))
    return text


def callout(rng: random.Random) -> list[str]:
    tag = rng.choice(TAGS)
    marker = rng.choice(["- ", "- ", "* ", "+ "])
    head = f"{marker}{tag}:{rng.choice([' ', ' ', '  ', '', '\t'])}{words(rng) if rng.random() < 0.8 else ''}".rstrip()
    out = [head]
    if tag in ("Parameters", "PossibleValues"):
        for _ in range(rng.randint(0, 3)):
            out.append(f"  - {rng.choice(['a', 'b', 'c d', 'e'])}:{rng.choice([' ', ''])}{words(rng)}")
            if rng.random() < 0.2:
                out += ["", f"    {words(rng)}"]
        if rng.random() < 0.2:
            out.append(f"  {words(rng)}")
    elif rng.random() < 0.3:
        out += ["", f"  {words(rng)}"]
    elif rng.random() < 0.2:
        out.append(f"  {words(rng)}")
    return out


def bullets(rng: random.Random) -> list[str]:
    out = []
    for index in range(rng.randint(1, 4)):
        marker = rng.choice(["- ", "* ", "+ ", f"{index + 1}. ", f"{index + 1}) "])
        out.append(marker + words(rng))
        if rng.random() < 0.3:
            out.append("  - " + words(rng))
        if rng.random() < 0.15:
            out += ["", "  " + words(rng)]
    return out


def code(rng: random.Random) -> list[str]:
    if rng.random() < 0.5:
        fence = rng.choice(["```", "```swift", "~~~", "````"])
        body = [
            rng.choice(["let x = 1", "", "    nested", "- not a list", "@Foo {", "> quote"])
            for _ in range(rng.randint(0, 3))
        ]
        return [fence, *body, "```" if fence.startswith("`") else "~~~"] if rng.random() < 0.9 else [fence, *body]
    return [rng.choice(["    ", "\t", "      "]) + rng.choice(["let x = 1", "call(a)", "- item", "> text"])]


def quote(rng: random.Random) -> list[str]:
    head = rng.choice(["Note: ", "Important:", "Tip:  ", "Earlier Versions: ", "", "Two words: ", "note: ", "Note:\t"])
    out = [f"> {head}{words(rng)}".rstrip()]
    for _ in range(rng.randint(0, 2)):
        out.append(rng.choice(["> ", ">", "", ">> ", "  "]) + words(rng))
    return out


def html(rng: random.Random) -> list[str]:
    return rng.choice(
        [["<b>bold</b>"], ["<!-- note -->"], ["<div>", words(rng), "</div>"], ["text <i>inline</i> more"]]
    )


def table(rng: random.Random) -> list[str]:
    return ["| a | b |", "|---|---|", f"| {words(rng, 1, 2)} | {words(rng, 1, 2)} |"]


def directive(rng: random.Random) -> list[str]:
    if rng.random() < 0.6:
        inner = [rng.choice(INDENTS[:5]) + words(rng) for _ in range(rng.randint(0, 2))]
        return ["@Metadata {", *inner, "}"] if rng.random() < 0.8 else [rng.choice(DIRECTIVES), *inner]
    return [rng.choice(DIRECTIVES)]


def doxygen(rng: random.Random) -> list[str]:
    head = f"{rng.choice(DOXYGEN)} {words(rng)}"
    return [head, *([words(rng)] if rng.random() < 0.3 else [])]


SHAPES = [
    (paragraph, 8),
    (lambda rng: [""], 6),
    (bullets, 3),
    (callout, 5),
    (code, 3),
    (quote, 3),
    (html, 1),
    (lambda rng: ["# " + words(rng).capitalize(), "## " + words(rng).capitalize()][: rng.randint(1, 2)], 1),
    (lambda rng: ["---"], 1),
    (table, 1),
    (lambda rng: [f"[{rng.choice(['a', 'b'])}]: https://example.org/{rng.randint(0, 9)}"], 1),
    (directive, 2),
    (doxygen, 2),
    (lambda rng: [words(rng) + "  \t"], 1),
]


def comment(rng: random.Random, indent: str) -> list[str]:
    shapes = [shape for shape, weight in SHAPES for _ in range(weight)]
    lines: list[str] = []
    for _ in range(rng.randint(1, 7)):
        lines += rng.choice(shapes)(rng)
    shift = rng.choice(["", "", "", "  ", "   "])
    lines = [shift + line if line.strip() else line for line in lines]
    if rng.random() < 0.8:
        return [
            f"{indent}///" + (f" {line}" if line else "") if rng.random() < 0.95 else f"{indent}///{line}"
            for line in lines
        ]
    style = rng.choice(["plain", "art", "inline"])
    if style == "art":
        return [f"{indent}/**", *[f"{indent} * {line}".rstrip() for line in lines], f"{indent} */"]
    if style == "inline":
        return [
            f"{indent}/** {lines[0]}",
            *[f"{indent}    {line}" if line else "" for line in lines[1:]],
            f"{indent}*/",
        ]
    return [f"{indent}/**", *[f"{indent}{line}" if line else "" for line in lines], f"{indent}*/"]


def source(rng: random.Random, number: int) -> str:
    out: list[str] = []
    for index in range(rng.randint(1, 4)):
        nested = rng.random() < 0.4
        indent = rng.choice(["  ", "    "]) if nested else ""
        out += comment(rng, indent)
        if nested:
            out += [f"public struct S{number}x{index} {{", *comment(rng, indent), f"{indent}public func f() {{}}", "}"]
        else:
            out.append(f"public func g{number}x{index}() {{}}")
        out.append("")
    return "\n".join(out) + "\n"


def files(count: int, seed: int) -> dict[str, str]:
    """Returns `count` files of one seed, by name."""
    rng = random.Random(seed)
    return {f"f{index:05d}.swift": source(rng, index) for index in range(count)}
