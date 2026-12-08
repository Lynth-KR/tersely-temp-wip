"""Generates JavaScript and TypeScript files with doc comments of random lines, for the fuzz runs.

Each file holds a few exports, and each export has a `/** */` comment, so that both tools document every comment.
A comment is a list of rows.
The rows come from the shapes that the tools tell apart.
They are text, tags with a type and a name, tags with several rows, examples, HTML, fences and indented code.
The others are lists, tables, link definitions and inline tags.
"""

import random

WORDS = ["parse", "the", "value", "of", "a", "File", "returns", "error", "when", "empty", "Reader", "name", "count"]
TYPES = ["string", "number", "Object", "Array<string>", "?string", "boolean|number", "function(string): number"]
NAMES = ["a", "b", "options", "options.depth", "[name]", "[count=3]", "items"]

# The shapes of a JavaScript comment and a TypeScript comment, with their weights.
COMMON = [
    ("text", 10),
    ("blank", 5),
    ("inline tag", 2),
    ("html pre", 2),
    ("html code block", 1),
    ("html inline", 2),
    ("html block", 1),
    ("fence", 2),
    ("indented code", 2),
    ("list", 2),
    ("numbered list", 1),
    ("heading", 1),
    ("table", 1),
    ("link definition", 1),
    ("quote", 1),
    ("break", 1),
    ("example", 2),
    ("see", 1),
    ("since", 1),
    ("deprecated", 1),
    ("bare tag", 2),
    ("unknown tag", 1),
    ("multi-line tag", 2),
    ("license", 1),
    ("author", 1),
]
JS_ONLY = [
    ("param typed", 6),
    ("param untyped", 2),
    ("param head only", 1),
    ("returns typed", 3),
    ("throws", 1),
    ("todo", 1),
    ("summary", 1),
    ("type tag", 1),
    ("class tag", 1),
    ("default", 1),
]
TS_ONLY = [
    ("ts param", 6),
    ("ts returns", 3),
    ("type param", 2),
    ("remarks", 2),
    ("default value", 1),
    ("modifier with text", 2),
    ("modifier alone", 1),
    ("category", 1),
    ("ts throws", 1),
]


def words(rng: random.Random, low: int = 1, high: int = 6) -> str:
    return " ".join(rng.choices(WORDS, k=rng.randint(low, high)))


def sentence(rng: random.Random) -> str:
    return words(rng, 2).capitalize() + rng.choice(["", ".", ","])


def code(rng: random.Random) -> str:
    return rng.choice(["add(1, 2);", "const x = f(a);", "// => 3", "if (a) { b(); }", "return a + b;"])


def shape(rng: random.Random, name: str, ts: bool) -> list[str]:
    """Returns the rows of one shape."""
    match name:
        case "text":
            return [sentence(rng)]
        case "blank":
            return [""]
        case "inline tag":
            return [f"See {{@link {rng.choice(['Foo', 'Foo#bar', 'Foo | the foo'])}}} and {{@code {code(rng)}}}."]
        case "html pre":
            body = [code(rng) for _ in range(rng.randint(1, 3))]
            if rng.random() < 0.5:
                return ["<pre>", *body, "</pre>"]
            return ["<pre><code>" + body[0], *body[1:], "</code></pre>"]
        case "html code block":
            return ["<code>", code(rng), "</code>"]
        case "html inline":
            return [f"Use <code>{code(rng)}</code> to {words(rng)}. <b>{words(rng, 1, 2)}</b>"]
        case "html block":
            return rng.choice([["<ul>", f"<li>{words(rng)}</li>", "</ul>"], [f"<p>{words(rng)}</p>"], ["<br>"]])
        case "fence":
            fence = rng.choice(["```", "```", "````", "~~~"])
            body = [code(rng) for _ in range(rng.randint(0, 3))]
            if rng.random() < 0.15:
                return [fence + "js", *body]
            return [fence + rng.choice(["", "js", "ts"]), *body, fence]
        case "indented code":
            return ["", "    " + code(rng), "    " + code(rng)]
        case "list":
            return [rng.choice(["- ", "* ", "+ "]) + words(rng) for _ in range(rng.randint(1, 3))]
        case "numbered list":
            return [f"{n}. {words(rng)}" for n in range(1, rng.randint(2, 4))]
        case "heading":
            return ["#" * rng.randint(1, 3) + " " + words(rng, 1, 3).capitalize()]
        case "table":
            return ["| a | b |", "|---|---|", f"| {words(rng, 1, 2)} | {words(rng, 1, 2)} |"]
        case "link definition":
            return [f"[{rng.choice(WORDS)}]: https://example.org/{rng.randint(0, 99)}"]
        case "quote":
            return ["> " + words(rng)]
        case "break":
            return [rng.choice(["---", "***", "___"])]
        case "example":
            body = [code(rng) for _ in range(rng.randint(1, 3))]
            if ts and rng.random() < 0.5:
                return ["@example", "```ts", *body, "```"]
            return [rng.choice(["@example", "@example", "@example <caption>Name</caption>"]), *body]
        case "see":
            return [rng.choice(["@see Foo", "@see {@link Foo}", f"@see {words(rng, 1, 3)}"])]
        case "since":
            return [rng.choice(["@since 1.2.0", "@version 3", "@copyright 2026 Someone"])]
        case "deprecated":
            return ["@deprecated " + sentence(rng)]
        case "bare tag":
            return [rng.choice(["@private", "@static", "@public", "@readonly", "@async", "@internal", "@override"])]
        case "unknown tag":
            return ["@" + rng.choice(["foo", "customTag", "jest-environment", "ts-ignore"]) + " " + words(rng)]
        case "multi-line tag":
            return [
                f"@{rng.choice(['remarks', 'deprecated', 'todo', 'description'])} {sentence(rng)}",
                sentence(rng),
                "",
                sentence(rng),
            ]
        case "license":
            return ["@license MIT " + words(rng, 1, 3)]
        case "author":
            return ["@author " + rng.choice(["A B", "A B <a@b.c>"])]
        case "param typed":
            return [
                f"@param {{{rng.choice(TYPES)}}} {rng.choice(NAMES)} {rng.choice(['-', ''])} {sentence(rng)}".replace(
                    "  ", " "
                )
            ]
        case "param untyped":
            return [f"@param {rng.choice(NAMES)} - {sentence(rng)}"]
        case "param head only":
            return [f"@param {{{rng.choice(TYPES)}}} {rng.choice(NAMES)}", sentence(rng)]
        case "returns typed":
            return [f"@{rng.choice(['returns', 'return'])} {{{rng.choice(TYPES)}}} {sentence(rng)}"]
        case "throws":
            return [f"@throws {{Error}} {sentence(rng)}"]
        case "todo":
            return ["@todo " + sentence(rng)]
        case "summary":
            return ["@summary " + sentence(rng)]
        case "type tag":
            return ["@type {" + rng.choice(TYPES) + "}"]
        case "class tag":
            return [
                rng.choice(["@class " + words(rng, 2, 3), "@classdesc " + sentence(rng), "@class " + words(rng, 2, 3)])
            ]
        case "default":
            return ["@default " + rng.choice(["5", "'x'", "null"])]
        case "ts param":
            return [f"@param {rng.choice(['a', 'b'])} {rng.choice(['-', '', '- '])} {sentence(rng)}".replace("  ", " ")]
        case "ts returns":
            return ["@returns " + sentence(rng)]
        case "type param":
            return [f"@typeParam T {rng.choice(['-', ''])} {sentence(rng)}".replace("  ", " ")]
        case "remarks":
            return ["@remarks", sentence(rng), sentence(rng)]
        case "default value":
            return [rng.choice(["@defaultValue 5", "@defaultValue `5`", "@default 'x'"])]
        case "modifier with text":
            return ["@" + rng.choice(["internal", "beta", "public", "readonly"]) + " " + sentence(rng)]
        case "modifier alone":
            return ["@" + rng.choice(["internal", "beta"]) + " @" + rng.choice(["readonly", "override"])]
        case "category":
            return ["@" + rng.choice(["category", "group"]) + " " + words(rng, 1, 2).capitalize()]
        case "ts throws":
            return ["@throws " + sentence(rng)]
    raise ValueError(name)


def comment(rng: random.Random, ts: bool) -> list[str]:
    """Returns the lines of a doc comment."""
    table = COMMON + (TS_ONLY if ts else JS_ONLY)
    shapes = [name for name, weight in table for _ in range(weight)]
    rows: list[str] = []
    # The description comes first in most comments.
    if rng.random() < 0.8:
        rows.append(sentence(rng))
    for _ in range(rng.randint(0, 8)):
        rows += shape(rng, rng.choice(shapes), ts)
    if not any(row.strip() for row in rows):
        rows = [sentence(rng)]
    # Every line of the comment has the same margin.
    pad = rng.choice(["", "", "", "  "])
    margin, close = rng.choice([(" * ", " */")] * 8 + [(" *  ", " */"), ("* ", "*/")])
    if len(rows) == 1 and rng.random() < 0.3 and not rows[0].startswith("@"):
        return [f"{pad}/** {rows[0]} */"]
    star = margin.rstrip()
    return [pad + "/**", *[pad + (margin + row).rstrip() if row else pad + star for row in rows], pad + close]


def declaration(rng: random.Random, index: int, ts: bool) -> list[str]:
    """Returns the lines of an export that a comment can document."""
    kind = rng.choice(["function", "function", "const", "class"])
    if kind == "function":
        return [f"export function f{index}(a{': number' if ts else ''}, b{': string' if ts else ''}) {{}}"]
    if kind == "const":
        return [f"export const c{index} = {'1 as number' if ts else '1'};"]
    return [f"export class C{index} {{", "}"]


def source(rng: random.Random, ts: bool) -> str:
    out: list[str] = []
    for index in range(rng.randint(1, 5)):
        out += comment(rng, ts) + declaration(rng, index, ts) + [""]
    return "\n".join(out)


def files(count: int, seed: int, ts: bool) -> dict[str, str]:
    """Returns `count` files of one seed, by name."""
    rng = random.Random(seed)
    suffix = ".ts" if ts else ".js"
    return {f"f{index:05d}{suffix}": source(rng, ts) for index in range(count)}
