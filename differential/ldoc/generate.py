"""Generates Lua files with LDoc comments of random lines, for the fuzz run.

Each file starts with a module comment, so that the first comment of the file is no module of its own.
Then the file holds a few items.
Each item has a doc comment and a declaration that LDoc reads.
The comment is a run of `---` and `--` lines, or a `--[[--` block, and some comments open with a banner of dashes.
The lines come from the shapes that LDoc tells apart.
These are a summary, a description, indented lines, tags with their continuation lines, tags that LDoc does not know,
and the constructs of Markdown.
"""

import random

TAG_SHAPES = [
    ("param", 5),
    ("tparam", 3),
    ("return", 3),
    ("treturn", 2),
    ("usage", 3),
    ("see", 1),
    ("author", 1),
    ("copyright", 1),
    ("raise", 1),
    ("unknown", 2),
    ("flag", 1),
    ("field", 1),
    ("bare", 2),
]
TEXT_SHAPES = [
    ("text", 10),
    ("blank", 5),
    ("indented", 3),
    ("deep", 2),
    ("list", 3),
    ("numbered", 1),
    ("heading", 1),
    ("fence", 1),
    ("quote", 1),
    ("table", 1),
    ("rule", 1),
    ("inline", 2),
    ("reference", 1),
    ("html", 1),
    ("tag", 6),
]
WORDS = ["parse", "the", "value", "of", "a", "file", "returns", "error", "when", "empty", "reader", "name", "count"]
PARAMS = ["a", "b", "count", "opts", "name", "...", "x.y"]
TYPES = ["string", "number", "table", "string|nil", "func", "{string}", "bool"]
CODE = ["local x = f(a)", "return x + 1", "for i = 1, n do print(i) end", "x = {1, 2}"]
# A statement after a comment must keep the file valid Lua, and a `return` must be the last statement of the file.
STATEMENTS = ["local y = 1", "print(1)", "for i = 1, 2 do end", "t = {1, 2}"]


def sentence(rng: random.Random) -> str:
    words = " ".join(rng.choices(WORDS, k=rng.randint(1, 7)))
    return words.capitalize() + rng.choice(["", ".", ".", "?", ",", ":"])


def weighted(rng: random.Random, shapes: list[tuple[str, int]]) -> str:
    return rng.choice([shape for shape, weight in shapes for _ in range(weight)])


def tag_rows(rng: random.Random) -> list[str]:
    """Returns the rows of one tag with its continuation rows."""
    shape = weighted(rng, TAG_SHAPES)
    text = sentence(rng)
    param = rng.choice(PARAMS)
    modifier = rng.choice(["", "", "[opt]", "[type=string]"])
    rows = []
    match shape:
        case "param":
            rows = [f"@param{modifier} {param} {text}"]
        case "tparam":
            rows = [f"@tparam{modifier} {rng.choice(TYPES)} {param} {text}"]
        case "return":
            rows = [f"@return{modifier} {text}"]
        case "treturn":
            rows = [f"@treturn{modifier} {rng.choice(TYPES)} {text}"]
        case "usage":
            return ["@usage"] + [f"  {rng.choice(CODE)}" for _ in range(rng.randint(1, 3))]
        case "see":
            rows = [f"@see {rng.choice(['f', 'other', 'm.f'])}"]
        case "author":
            rows = [f"@author {rng.choice(['Ann', 'Bo Lee'])}"]
        case "copyright":
            rows = [f"@copyright {rng.randint(2000, 2026)}"]
        case "raise":
            rows = [f"@raise {text}"]
        case "unknown":
            rows = [f"@{rng.choice(['foo', 'note', 'since'])} {text}"]
        case "flag":
            rows = [f"@{rng.choice(['local', 'static', 'export'])}"]
        case "field":
            rows = [f"@field {param} {text}"]
        case "bare":
            rows = [f"@{rng.choice(['param', 'return', 'tparam', 'usage', 'treturn'])}"]
    for _ in range(rng.choice([0, 0, 1, 2])):
        rows.append(rng.choice(["", "  "]) + sentence(rng))
    return rows


def text_row(rng: random.Random) -> list[str]:
    shape = weighted(rng, TEXT_SHAPES)
    text = sentence(rng)
    word = rng.choice(WORDS)
    match shape:
        case "text":
            return [text]
        case "blank":
            return [""]
        case "indented":
            return [rng.choice(["  ", "    ", "\t"]) + text]
        case "deep":
            return [rng.choice(["        ", "      "]) + rng.choice(CODE)]
        case "list":
            return [rng.choice(["- ", "* ", "+ ", "  - ", "    - "]) + text]
        case "numbered":
            return [f"{rng.randint(1, 9)}. {text}"]
        case "heading":
            return ["#" * rng.randint(1, 3) + " " + text]
        case "fence":
            return ["```lua", rng.choice(CODE), "```"]
        case "quote":
            return ["> " + text]
        case "table":
            return ["| a | b |", "|---|---|", f"| {word} | 1 |"]
        case "rule":
            return [rng.choice(["***", "- - -", "___"])]
        case "inline":
            return [f"Use `{word}` or *{word}* or **{word}**. See [{word}](https://example.org/{word})."]
        case "reference":
            return [rng.choice([f"See @{{{word}}} and more.", "See @{m.f|the label} too.", "An @{\\escaped} one."])]
        case "html":
            return rng.choice([["<pre>", rng.choice(CODE), "</pre>"], ["<b>" + word + "</b> text"], ["<div>", text]])
        case "tag":
            return tag_rows(rng)
    raise ValueError(shape)


def body(rng: random.Random) -> list[str]:
    """Returns the rows of one comment, without the dashes."""
    rows = []
    if rng.random() < 0.9:
        rows.append(sentence(rng) if rng.random() < 0.9 else sentence(rng).rstrip(".?,:"))
    for _ in range(rng.randint(0, 9)):
        rows += text_row(rng)
    return [row for part in rows for row in part.split("\n")]


def comment(rng: random.Random) -> str:
    rows = body(rng)
    kind = rng.choices(["line", "block", "banner", "banner doc", "dash run", "plain"], [10, 2, 1, 1, 1, 1])[0]
    if kind == "block":
        opener = rng.choice(["--[[--", "--[[-- Block", "--[[---------"])
        return "\n".join([opener, *rows, rng.choice(["]]", "--]]"])])
    marker = rng.choice(["--", "--", "---"])
    lines = [f"{marker} {row}" if row else marker for row in rows]
    match kind:
        case "plain":
            return "\n".join(f"-- {row}" if row else "--" for row in rows)
        case "banner":
            head = "-" * rng.randint(4, 20)
        case "banner doc":
            head = "-" * rng.randint(4, 20) + " " + sentence(rng)
        case "dash run":
            head = "---- " + sentence(rng)
        case _:
            head = f"--- {rows[0]}" if rows and rows[0] else "---"
            lines = lines[1:]
    return "\n".join([head, *lines])


def declaration(rng: random.Random, name: str) -> str:
    match rng.choices(["function", "local function", "field", "table", "statement", "method"], [16, 2, 1, 1, 1, 2])[0]:
        case "function":
            return f"function {name}(a, b, ...) end"
        case "local function":
            return f"local function {name}(a, b) end"
        case "field":
            return f"{name} = 1"
        case "table":
            return f"{name} = {{ x = 1 }}"
        case "method":
            return f"function M:{name}(a) end"
        case _:
            return rng.choice(STATEMENTS)


def source(rng: random.Random, index: int) -> str:
    out = [f"--- Module summary.\n-- A module.\n-- @module f{index:05d}\n\nlocal M = {{}}\n"]
    for item in range(rng.randint(1, 5)):
        out.append(f"{comment(rng)}\n{declaration(rng, f'g{item}')}\n")
    out.append("return M\n")
    return "\n".join(out)


def files(count: int, seed: int) -> dict[str, str]:
    """Returns `count` files of one seed, by name."""
    rng = random.Random(seed)
    return {f"f{index:05d}.lua": source(rng, index) for index in range(count)}
