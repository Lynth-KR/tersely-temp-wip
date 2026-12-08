"""Generates C++ files with doc comments of random lines, for the fuzz run.

Each file holds a few functions, and each function has a doc comment of `///` lines or of a `/** */` block.
The lines come from the shapes that Doxygen tells apart.
These are text, blank lines, commands with words, value commands, verbatim blocks, sections, indented and fenced code,
lists, HTML tags and inline commands.
"""

import random

SHAPES = [
    ("text", 10),
    ("blank", 5),
    ("brief", 2),
    ("param", 2),
    ("retval", 1),
    ("note", 1),
    ("value", 1),
    ("code block", 1),
    ("verbatim", 1),
    ("section", 1),
    ("indented", 2),
    ("fence", 1),
    ("list", 2),
    ("html", 1),
    ("inline", 2),
    ("par", 1),
    ("unknown", 1),
    ("unicode", 1),
]
WORDS = ["parse", "the", "value", "of", "a", "file", "returns", "error", "when", "empty", "reader", "name"]


def words(rng: random.Random, low: int = 1, high: int = 6) -> str:
    return " ".join(rng.choices(WORDS, k=rng.randint(low, high)))


def shape_lines(rng: random.Random, shape: str) -> list[str]:
    text = words(rng)
    label = f"l{rng.getrandbits(40):x}"
    match shape:
        case "text":
            return [text.capitalize() + rng.choice(["", ".", ","])]
        case "blank":
            return [""]
        case "brief":
            return [rng.choice(["@brief ", "\\brief ", "@details ", "\\return "]) + text]
        case "param":
            return [rng.choice(["@param x ", "\\param[in] x ", "@param[out] y ", "@tparam T "]) + text]
        case "retval":
            return [rng.choice(["@retval 0 ", "@throws Error ", "\\exception Oops "]) + text]
        case "note":
            return [rng.choice(["@note ", "@warning ", "\\todo "]) + text, "  " + words(rng)]
        case "value":
            return [rng.choice(["@since 1.5", "\\version 2", "@author Someone", "@see other_name", "@sa Thing"])]
        case "code block":
            return [rng.choice(["@code", "\\code{.cpp}"]), "int x = " + str(rng.randint(0, 9)) + ";", "@endcode"]
        case "verbatim":
            return ["\\verbatim", "raw " + text, "\\endverbatim"]
        case "section":
            return [
                rng.choice([f"@section {label} Title A", f"\\subsection {label} Title B", f"@page {label} Page Title"])
            ]
        case "indented":
            return ["", rng.choice(["    ", "      ", "  "]) + "x = f(" + text.split()[0] + ")", ""]
        case "fence":
            return ["```", "int y;", "```"]
        case "list":
            return [rng.choice(["- ", "* ", "1. "]) + text]
        case "html":
            return [rng.choice(["<ul>", "</ul>", "<li>" + text + "</li>", "<br>", "<b>" + text + "</b>"])]
        case "inline":
            return [f'See \\c {text.split()[0]} and \\ref Name "a link" or \\p arg.']
        case "par":
            return ["@par Heading", text]
        case "unknown":
            return [rng.choice(["@whatever ", "\\nosuch "]) + text]
        case "unicode":
            return ["Café 世界 " + text]
    raise ValueError(shape)


def comment(rng: random.Random) -> str:
    shapes = [shape for shape, weight in SHAPES for _ in range(weight)]
    rows: list[str] = []
    for _ in range(rng.randint(1, 8)):
        rows += shape_lines(rng, rng.choice(shapes))
    if rng.random() < 0.5:
        marker = rng.choice(["///", "//!"])
        return "\n".join(f"{marker} {row}".rstrip() for row in rows)
    return "/**\n" + "\n".join(f" * {row}".rstrip() for row in rows) + "\n */"


def source(rng: random.Random) -> str:
    out = []
    for index in range(rng.randint(1, 4)):
        out.append(f"{comment(rng)}\nint f{index}(int x);\n")
    return "\n".join(out)


def files(count: int, seed: int) -> dict[str, str]:
    """Returns `count` files of one seed, by name."""
    rng = random.Random(seed)
    return {f"f{index:05d}.cpp": source(rng) for index in range(count)}
