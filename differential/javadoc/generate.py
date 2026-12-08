"""Generates Java files with doc comments of random parts, for the fuzz run.

Each file holds a few methods, and each method has a doc comment.
A comment is a main description of parts, and then block tags.
The parts are the ones that the two tools read.
They are text, inline tags, HTML and character references.
They are also escape sequences, code in `<pre>`, tables, headings and the margins of a comment.
The generator writes most comments well formed.
An unclosed tag turns everything after it into text.
A run of such rows hides the difference of one construct.
About one comment in ten holds one broken part: an unclosed tag, a stray brace or a stray `<`.
"""

import random

WORDS = ["parse", "the", "value", "of", "a", "File", "returns", "error", "when", "empty", "Reader", "name", "set"]
REFERENCES = ["Map", "String#chars()", "#size()", "java.util.List", "Map#get(Object)", "Foo#bar(int, String)", "#x"]
# The share of the comments that hold one broken part.
BROKEN_RATE = 0.1
BROKEN = [
    "{@code unclosed",
    "{@link Foo",
    "<pre>",
    "<!-- open",
    '<a href="x',
    "a < b",
    "x } y",
    "{ z",
    "5 * 3",
    "<3",
    "a && b",
    "@",
    "foo @bar baz",
    "}",
    "{@",
    "@@@",
    "* /",
]


def words(rng: random.Random, low: int = 1, high: int = 6) -> str:
    return " ".join(rng.choices(WORDS, k=rng.randint(low, high)))


def inline(rng: random.Random) -> str:
    ref = rng.choice(REFERENCES)
    text = words(rng, 1, 3)
    return rng.choice(
        [
            f"{{@code {text}}}",
            f"{{@literal <{text}>}}",
            f"{{@link {ref}}}",
            f"{{@linkplain {ref} {text}}}",
            f"{{@link {ref} <i>{text}</i>}}",
            "{@inheritDoc}",
            "{@docRoot}/x.html",
            f"{{@summary {text}}}",
            f"{{@index term {text}}}",
            "{@systemProperty a.b}",
            "{@value #X}",
            f"{{@Code {text}}}",
            f"<b>{text}</b>",
            f"<i>{text}</i>",
            f"<code>{text}</code>",
            f'<a href="x">{text}</a>',
            f'<a href="{{@docRoot}}/x">{text}</a>',
            f"<!-- {text} -->",
            "&lt;&amp;&gt;&quot;&apos;",
            "&#92; &#x41;",
            "&nbsp; &foo;",
            "&#0; &#xD800; &amp",
            "café 世界 {@code αβ}",
            "a @@ b",
            "x *@/ y",
        ]
    )


def sentence(rng: random.Random) -> str:
    parts = [words(rng, 1, 4)]
    for _ in range(rng.randint(0, 2)):
        parts.append(inline(rng))
        parts.append(words(rng, 0, 3))
    text = " ".join(part for part in parts if part)
    return text[0].upper() + text[1:] + rng.choice(["", ".", ","])


def part(rng: random.Random) -> list[str]:
    """Returns the rows of one part of a description."""
    match rng.choice(
        [
            "text",
            "text",
            "text",
            "blank",
            "paragraph",
            "list",
            "pre",
            "code block",
            "snippet",
            "tag",
            "table",
            "heading",
            "lead",
            "escape",
            "margin",
            "multi-line tag",
        ]
    ):
        case "text":
            return [sentence(rng) for _ in range(rng.randint(1, 3))]
        case "blank":
            return [""]
        case "paragraph":
            return [
                rng.choice(["<p>", "<p>" + words(rng), '<p class="x">' + words(rng), "<br>", "<hr>"]),
                sentence(rng),
            ]
        case "list":
            return ["<ul>", "<li>" + sentence(rng), "<li>" + sentence(rng), "  " + words(rng), "</ul>"]
        case "pre":
            return ["<pre>", f"  x = {words(rng, 1, 2)}; @Override", "  {@code y}", "</pre>"]
        case "code block":
            return ["<pre>{@code", f"  {words(rng, 1, 2)} {{ x }}", "@Override", "}</pre>"]
        case "snippet":
            return ["{@snippet lang=java :", f"  x = {words(rng, 1, 2)};", "}"]
        case "tag":
            return ["{@code", f"  {words(rng)}", "}"]
        case "table":
            return ["<table>", "<tr><td>" + words(rng) + "</td></tr>", "<td>" + words(rng), "</table>"]
        case "heading":
            level = rng.randint(1, 6)
            return [
                rng.choice(
                    [f"<h{level}>{words(rng).capitalize()}</h{level}>", f"<h{level}>", f"{words(rng)}</h{level}>"]
                )
            ]
        case "lead":
            return [
                rng.choice(["<b>" + words(rng) + "</b> " + words(rng), "<i>" + words(rng), "{@code x} " + words(rng)])
            ]
        case "escape":
            return [rng.choice(["@@ " + words(rng), "@* " + words(rng)]) + " " + words(rng)]
        case "margin":
            return [rng.choice(["* " + words(rng), "** " + words(rng), "*", "  " + words(rng)])]
        case _:
            return ['<a href="x" class=', f'  "y">{words(rng)}</a>']


def block_tag(rng: random.Random) -> list[str]:
    text = words(rng)
    more = [words(rng)] if rng.random() < 0.3 else []
    ref = rng.choice(REFERENCES)
    match rng.choice(
        [
            "param",
            "type",
            "return",
            "throws",
            "see",
            "see",
            "since",
            "author",
            "version",
            "hidden",
            "serial",
            "serial text",
            "serialField",
            "provides",
            "unknown",
            "apiNote",
            "empty throws",
            "braced",
        ]
    ):
        case "param":
            return [f"@param x {text}", *more]
        case "type":
            return [f"@param <T> {text}", *more]
        case "return":
            return [f"@return {sentence(rng)}", *more]
        case "throws":
            return [f"@{rng.choice(['throws', 'exception'])} IOException {text}", *more]
        case "see":
            return [
                rng.choice([f"@see {ref}", f"@see {ref} {text}", '@see "The Book"', '@see <a href="x">y</a>']),
                *more,
            ]
        case "since":
            return ["@since 1.5", *more]
        case "author":
            return ["@author Ann", *more]
        case "version":
            return ["@version 2", *more]
        case "hidden":
            return ["@hidden"]
        case "serial":
            return [rng.choice(["@serial include", "@serial exclude"])]
        case "serial text":
            return [f"@serial {text}", *more]
        case "serialField":
            return [f"@serialField x int {text}", *more]
        case "provides":
            return [f"@{rng.choice(['provides', 'uses'])} Service {text}", *more]
        case "unknown":
            return [f"@{rng.choice(['custom', 'Mixed', 'a.b'])} {text}", *more, "  " + words(rng)]
        case "apiNote":
            return [f"@{rng.choice(['apiNote', 'implSpec', 'implNote'])} {text}", *more]
        case "empty throws":
            return [rng.choice(["@throws", "@throws {@code Foo} " + text, "@param", "@return"])]
        case _:
            return [f"@throws {{@code Foo}} {text}", *more]


def comment(rng: random.Random) -> str:
    rows: list[str] = []
    for _ in range(rng.randint(0, 5)):
        rows += part(rng)
    for _ in range(rng.randint(0, 3)):
        rows += block_tag(rng)
    if not rows:
        rows = [sentence(rng)]
    if rng.random() < BROKEN_RATE:
        rows.insert(rng.randint(0, len(rows)), rng.choice(BROKEN))
    style = rng.random()
    if style < 0.15 and len(rows) == 1:
        return "    /** " + rows[0] + " */"
    if style < 0.25:
        return "    /**" + "".join(f"\n     {row}".rstrip() for row in rows) + "\n     */"
    body = "\n".join(f"     * {row}".rstrip() for row in rows)
    return f"    /**\n{body}\n     */"


def source(rng: random.Random) -> str:
    out = ["package p;\n", "public class C {\n"]
    for index in range(rng.randint(1, 5)):
        out.append(f"{comment(rng)}\n    void m{index}() {{}}\n")
    out.append("}\n")
    return "\n".join(out)


def files(count: int, seed: int) -> dict[str, str]:
    """Returns `count` files of one seed, by name."""
    rng = random.Random(seed)
    return {f"C{index:05d}.java": source(rng) for index in range(count)}
