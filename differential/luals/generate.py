"""Generates Lua files with doc comments of random lines, for the fuzz run.

A doc block mixes the lines that `LuaLS` tells apart.
They are description text of several indents and Markdown.
The Markdown has fences, indented code, lists, headings, tables, link definitions and HTML.
The annotations are `@param`, `@return`, `@field`, `@class`, `@type`, `@see` and `@deprecated`.
The annotation `@alias` takes `---|` lines.
A type can span several lines.
The text after a type (a tail) has each of the forms that `LuaLS` trims: plain, `#`, `@`, `--` and a quoted string.
A statement follows most blocks, and the comment binds to it.
"""

import random

WORDS = ["parse", "the", "value", "of", "a", "File", "returns", "error", "when", "empty", "Reader", "name", "key"]
TYPES = [
    "string",
    "number",
    "integer?",
    "boolean",
    "table<string, number>",
    "string[]",
    "fun(a: number): string",
    "'a'|'b'",
    "Point",
    "string|nil",
    "{ x: number, y: number }",
    "`T`",
    "vim.Pos",
]
UNICODE = ["Café", "世界", "naïve", "emoji 🙂"]
SHAPES = [
    ("text", 10),
    ("blank", 4),
    ("indented text", 2),
    ("fence", 2),
    ("indented code", 2),
    ("list", 2),
    ("heading", 1),
    ("quote", 1),
    ("table", 1),
    ("link definition", 1),
    ("html", 1),
    ("param", 6),
    ("return", 4),
    ("field", 4),
    ("class", 2),
    ("alias", 2),
    ("type", 3),
    ("see", 2),
    ("deprecated", 1),
    ("tag", 3),
    ("project tag", 2),
    ("multiline type", 2),
    ("overload", 1),
    ("unknown", 1),
    ("unicode", 1),
]
TAGS = ["async", "nodoc", "meta", "version >5.1", "source a.lua", "cast x string", "diagnostic disable-next-line: x"]
PROJECT_TAGS = ["@nodoc", "@inlinedoc", "@since 13", "@private", "@see vim.fn"]


def words(rng: random.Random, count: int | None = None) -> str:
    return " ".join(rng.choices(WORDS, k=count or rng.randint(1, 6)))


def tail(rng: random.Random) -> str:
    """Returns the text after a type, in a form that LuaLS trims or keeps."""
    text = words(rng)
    if rng.random() < 0.1:
        text = rng.choice(UNICODE) + " " + text
    match rng.choice(["none", "none", "plain", "plain", "hash", "at", "dashes", "quoted", "capital"]):
        case "none":
            return ""
        case "plain":
            return " " + text
        case "hash":
            return " # " + text
        case "at":
            return " @" + text
        case "dashes":
            return " -- " + text
        case "quoted":
            return f' "{text.capitalize()}."'
        case _:
            return " " + text.capitalize() + "."


def name(rng: random.Random) -> str:
    return rng.choice(["a", "b", "opts", "value", "x", "...", "é", "self"])


def lines(rng: random.Random, shape: str) -> list[str]:
    """Returns the comment lines of one shape, each without the leading `---`."""
    match shape:
        case "text":
            return [words(rng).capitalize() + rng.choice(["", ".", ",", ":"])]
        case "blank":
            return [""]
        case "indented text":
            return [" " * rng.randint(1, 5) + words(rng)]
        case "fence":
            fence = rng.choice(["```", "```lua", "~~~", "````"])
            inner = [rng.choice(["local x = 1", "", "@param y", "  indented"]) for _ in range(rng.randint(0, 2))]
            closing = [] if rng.random() < 0.1 else [fence.rstrip("lua")]
            return [fence, *inner, *closing]
        case "indented code":
            return [" " * rng.choice([4, 5, 8]) + "x = f(" + words(rng, 1) + ")"]
        case "list":
            return [rng.choice(["- ", "* ", "1. ", "  - "]) + words(rng)]
        case "heading":
            return [rng.choice(["# ", "## "]) + words(rng).capitalize()]
        case "quote":
            return ["> " + words(rng)]
        case "table":
            return rng.choice([["| a | b |", "|---|---|", "| 1 | 2 |"], ["| a | b |"]])
        case "link definition":
            return [f"[{words(rng, 1)}]: https://example.org/{rng.randint(0, 99)}"]
        case "html":
            return [rng.choice(["<b>bold</b> " + words(rng), "<div>", "</div>", "<!-- note -->"])]
        case "param":
            return [f"@param {name(rng)}{rng.choice(['', '?'])} {rng.choice(TYPES)}{tail(rng)}"]
        case "return":
            return [f"@return {rng.choice(TYPES)}{rng.choice(['', ' ' + name(rng)])}{tail(rng)}"]
        case "field":
            visibility = rng.choice(["", "", "private ", "protected ", "public "])
            return [f"@field {visibility}{rng.choice(['x', 'y', '[string]', 'z?'])} {rng.choice(TYPES)}{tail(rng)}"]
        case "class":
            parent = rng.choice(["", "", ": Base", ": A, B"])
            return [f"@class {rng.choice(['Point', 'vim.Opts', 'Foo<T>'])}{parent}{tail(rng)}"]
        case "alias":
            if rng.random() < 0.6:
                out = ["@alias Mode" + rng.choice(["", " string", " 'a'|'b'"])]
                for value in rng.sample(["'a'", "'b'", "'c'", "1", "true"], k=rng.randint(1, 3)):
                    if rng.random() < 0.3:
                        out.append(words(rng))
                    out.append(f"| {value}" + rng.choice(["", " # " + words(rng), " " + words(rng)]))
                return out
            return [f"@alias Name {rng.choice(TYPES)}{tail(rng)}"]
        case "type":
            return [f"@type {rng.choice(TYPES)}{tail(rng)}"]
        case "see":
            return [f"@see {rng.choice(['vim.fn', 'foo', 'https://x.org', '#anchor'])}{tail(rng)}"]
        case "deprecated":
            return ["@deprecated" + tail(rng)]
        case "tag":
            return ["@" + rng.choice(TAGS)]
        case "project tag":
            return [rng.choice(["", " "]) + rng.choice(PROJECT_TAGS)]
        case "multiline type":
            return [
                f"@param {name(rng)} {{",
                "  a: number, -- " + words(rng, 2),
                "  b: string,",
                "}" + tail(rng),
            ]
        case "overload":
            return ["@overload fun(a: number): string"]
        case "unknown":
            return [rng.choice(["@foo bar", "@param", "@param.x y", "@return", "@class", "@field"])]
        case "unicode":
            return [rng.choice(UNICODE) + " " + words(rng)]
    raise ValueError(shape)


def statement(rng: random.Random, index: int, function: bool) -> str:
    """Returns a statement for a doc block to bind to.

    The hover of a function lists its `@param` and `@return` entries.
    The hover of any other symbol does not.
    A block with such a tag therefore binds to a function.
    """
    functions = [
        f"local function f{index}(a, b) end",
        f"function M.f{index}(a, b) end",
        f"function C:m{index}() end",
    ]
    others = [f"local v{index} = {{}}", f"g{index} = 1", f"local t{index} = {{ k = 1 }}"]
    return rng.choice(functions if function else functions + others)


def block(rng: random.Random, index: int) -> str:
    shapes = [shape for shape, weight in SHAPES for _ in range(weight)]
    rows: list[str] = []
    for _ in range(rng.randint(1, 8)):
        rows += lines(rng, rng.choice(shapes))
    marker = rng.choice(["---"] * 24 + ["--- ", "----", "--"])
    comment = "\n".join((marker + text).rstrip() if text else marker.rstrip() for text in rows)
    function = any(text.startswith(("@param", "@return", "@overload", "@generic")) for text in rows)
    match rng.choice(["bound"] * 8 + ["gap", "end", "after code"]):
        case "bound":
            return comment + "\n" + statement(rng, index, function)
        case "gap":
            return comment + "\n\n" + statement(rng, index, function)
        case "after code":
            return f"local c{index} = 1 ---@type {rng.choice(TYPES)}{tail(rng)}\n" + comment
        case _:
            return comment


def source(rng: random.Random) -> str:
    out = ["local M = {}\nlocal C = {}\n"]
    for index in range(rng.randint(1, 5)):
        out.append(block(rng, index) + "\n")
    out.append("return M\n")
    return "\n".join(out)


def files(count: int, seed: int) -> dict[str, str]:
    """Returns `count` files of one seed, by name."""
    rng = random.Random(seed)
    return {f"f{index:05d}.lua": source(rng) for index in range(count)}
