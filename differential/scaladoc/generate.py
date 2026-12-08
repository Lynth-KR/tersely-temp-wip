"""Generates Scala files with doc comments of random lines, for the fuzz run.

Each file holds an object with a few members, and each member has a doc comment.
The lines come from the shapes that the two Scaladocs tell apart.
The shapes are text, lists, headings of both syntaxes and code fences.
They also include `{{{ }}}` blocks, indented code, tables, HTML, block tags with text, links and variables.
The comment has one of four layouts of a star.
The star has one space after it, no space, four spaces, or it is missing.
"""

import random

SHAPES = [
    ("text", 10),
    ("blank", 6),
    ("list", 2),
    ("numbered", 1),
    ("markdown heading", 1),
    ("wiki heading", 1),
    ("rule", 1),
    ("fence", 1),
    ("wiki code", 1),
    ("indented", 2),
    ("table", 1),
    ("html", 1),
    ("tag", 6),
    ("link", 1),
    ("inline", 1),
    ("variable", 1),
    ("quote", 1),
    ("unicode", 1),
]
TAGS = [
    "@param a ",
    "@param b ",
    "@tparam T ",
    "@return ",
    "@throws Exception ",
    "@see ",
    "@since ",
    "@version ",
    "@author ",
    "@example ",
    "@note ",
    "@todo ",
    "@deprecated ",
    "@define name ",
    "@group g ",
    "@groupname g ",
    "@unknown ",
]
NAMED = ("@param", "@tparam", "@throws", "@define", "@group", "@groupname")
WORDS = ["parse", "the", "value", "of", "a", "File", "returns", "error", "when", "empty", "Reader", "name", "x"]
HTML = [
    "<p>",
    "</p>",
    "<pre>",
    "</pre>",
    "<b>text</b>",
    "<div>",
    "</div>",
    "<ul>",
    "<li>item</li>",
    "<h2>Head</h2>",
    "<br>",
]
STARS = [" * ", " *", " *    ", "   "]


def words(rng: random.Random) -> str:
    return " ".join(rng.choices(WORDS, k=rng.randint(1, 7)))


def line(rng: random.Random, shape: str) -> list[str]:
    """Returns the text of one shape, which can be more than one line."""
    text = words(rng)
    match shape:
        case "text":
            return [text.capitalize() + rng.choice(["", ".", ","])]
        case "blank":
            return [""]
        case "list":
            return [rng.choice(["- ", "* ", "+ ", " - ", "   - "]) + text]
        case "numbered":
            return [f"{rng.randint(1, 9)}. {text}", f"1) {text}"][: rng.randint(1, 2)]
        case "markdown heading":
            return ["#" * rng.randint(1, 3) + " " + text.capitalize()]
        case "wiki heading":
            bars = "=" * rng.randint(1, 3)
            return [f"{bars} {text.capitalize()} {bars}" if rng.random() < 0.8 else f"{bars} {text.capitalize()}"]
        case "rule":
            return [rng.choice(["----", "---", "===", "***"])]
        case "fence":
            body = [f"val x = f({text.split()[0]})"] * rng.randint(0, 2)
            return [rng.choice(["```", "```scala", "~~~"]), *body, rng.choice(["```", "```", "~~~"])]
        case "wiki code":
            if rng.random() < 0.3:
                return [f"{{{{{{ f({text.split()[0]}) }}}}}}"]
            return ["{{{", *[f"val y = {text.split()[0]}"] * rng.randint(0, 2), "}}}"]
        case "indented":
            return [rng.choice(["  ", "    ", "      ", "\t"]) + f"f({text.split()[0]})"]
        case "table":
            return ["| a | b |", "|---|---|", f"| {text.split()[0]} | {text.split()[-1]} |"][: rng.randint(1, 3)]
        case "html":
            return [rng.choice(HTML) + rng.choice(["", " " + text])]
        case "tag":
            return [rng.choice(TAGS) + rng.choice([text, "", text.split()[0]])]
        case "link":
            return [f"See [[{rng.choice(['File', 'a.b.Reader', 'scala.Int'])}]] and [[x.Y {text}]]."]
        case "inline":
            return [rng.choice([f"''{text}'' and '''{text}'''", f"__{text}__ ,,{text},, ^{text}^", f"`{text}` {text}"])]
        case "variable":
            return [rng.choice(["The $name of $this.", "${name} is " + text])]
        case "quote":
            return ["> " + text]
        case "unicode":
            return ["Café 世界 " + text]
    raise ValueError(shape)


def comment(rng: random.Random) -> str:
    shapes = [shape for shape, weight in SHAPES for _ in range(weight)]
    rows: list[str] = []
    for _ in range(rng.randint(1, 10)):
        rows += line(rng, rng.choice(shapes))
    # Scaladoc keeps one text for a tag with a name, such as `@param a`, and for most other tags.
    # A second tag drops the first.
    seen: set[str] = set()
    for index, row in enumerate(rows):
        key = " ".join(row.split()[: 2 if row.startswith(NAMED) else 1]) if row.startswith("@") else ""
        if key and key in seen:
            rows[index] = "Again " + row
        seen.add(key)
    layout = rng.random()
    if layout < 0.1:
        return "/** " + rng.choice(["", rng.choice(TAGS)]) + words(rng) + " */"
    star = rng.choice(STARS)
    first = rng.random() < 0.2
    body = []
    for row in rows:
        # A blank row keeps its star, or none: an empty line is a case too.
        body.append(star.rstrip() + (star[len(star.rstrip()) :] + row if row else "") if star.strip() else "   " + row)
    head = "/**"
    if first and body:
        head += " " + rows[0]
        body = body[1:]
    return "\n".join([head, *body, " */"])


def source(rng: random.Random, number: int) -> str:
    out = ["package p\n", f"object F{number} {{"]
    for index in range(rng.randint(1, 5)):
        out.append(f"{comment(rng)}\ndef f{index}(a: Int, b: Int): Int = a\n")
    out.append("}\n")
    return "\n".join(out)


def files(count: int, seed: int) -> dict[str, str]:
    """Returns `count` files of one seed, by name."""
    rng = random.Random(seed)
    return {f"f{index:05d}.scala": source(rng, index) for index in range(count)}
