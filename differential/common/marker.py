"""The unique word that a harness appends to each line when a tool gives no positions.

The word of the line `n` is `tsly<n>z`.
The harness appends it to each non-blank line of the input and feeds the input to the tool.
Then it reads the line numbers of the words in the output.
A word of the output tells which line of the input the surrounding text came from.
"""

import re

_WORD = re.compile(r"\btsly(\d+)z\b")


def word(line: int) -> str:
    return f"tsly{line}z"


def append(lines: list[str]) -> list[str]:
    """Appends the word of its 1-based number to each line that has text."""
    return [f"{text} {word(number)}" if text.strip() else text for number, text in enumerate(lines, 1)]


def lines_in(text: str) -> list[int]:
    """Returns the line numbers of the words in `text`, in order."""
    return [int(number) for number in _WORD.findall(text)]
