"""Generates Go files with doc comments of random lines, for the fuzz run.

Each file holds a few functions, and each function has a doc comment of `//` lines or of a `/* */` block.
The lines come from the shapes that `go/doc/comment` tells apart: text, blank lines, indented code, lists, headings,
link definitions, directives and braces.
"""

import random

SHAPES = [
    ("text", 8),
    ("blank", 5),
    ("code", 4),
    ("list", 2),
    ("numbered", 1),
    ("heading", 1),
    ("old heading", 1),
    ("link definition", 1),
    ("directive", 1),
    ("brace", 1),
    ("unicode", 1),
    ("doc link", 1),
    ("trailing space", 1),
]
DIRECTIVES = ("go:", "line ", "extern ")
WORDS = ["parse", "the", "value", "of", "a", "File", "returns", "error", "when", "empty", "Reader", "name"]


def line(rng: random.Random, shape: str) -> str:
    words = " ".join(rng.choices(WORDS, k=rng.randint(1, 6)))
    match shape:
        case "text":
            return words.capitalize() + rng.choice(["", ".", ","])
        case "blank":
            return ""
        case "code":
            return rng.choice(["\t", "  ", "    "]) + "x := f(" + words.split()[0] + ")"
        case "list":
            return rng.choice(["  - ", "  * ", "   • "]) + words
        case "numbered":
            return f"  {rng.randint(1, 9)}. {words}"
        case "heading":
            return "# " + words.capitalize()
        case "old heading":
            return words.capitalize()
        case "link definition":
            return f"[{words.split()[0]}]: https://example.org/{rng.randint(0, 99)}"
        case "directive":
            return rng.choice(["go:generate stringer", "go:noinline", "line a.go:1", "extern f"])
        case "brace":
            return "}"
        case "unicode":
            return "Café 世界 " + words
        case "doc link":
            return f"See [{rng.choice(['File', 'io.Reader', '*Reader'])}] and {words}."
        case "trailing space":
            return words + "  \t"
    raise ValueError(shape)


def comment(rng: random.Random) -> str:
    shapes = [shape for shape, weight in SHAPES for _ in range(weight)]
    rows = [line(rng, rng.choice(shapes)) for _ in range(rng.randint(1, 12))]
    if rng.random() < 0.8:
        # A directive has no space after the marker.
        return "\n".join("//" + text if text.startswith(DIRECTIVES) else f"// {text}".rstrip() for text in rows)
    return "/*\n" + "\n".join(rows) + "\n*/"


def source(rng: random.Random) -> str:
    out = ["package p\n"]
    for index in range(rng.randint(1, 5)):
        out.append(f"{comment(rng)}\nfunc F{index}() {{}}\n")
    return "\n".join(out)


def files(count: int, seed: int) -> dict[str, str]:
    """Returns `count` files of one seed, by name."""
    rng = random.Random(seed)
    return {f"f{index:05d}.go": source(rng) for index in range(count)}
