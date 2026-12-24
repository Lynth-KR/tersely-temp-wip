# SPDX-License-Identifier: MIT
"""Write `table.rs`, the names of the Unicode characters that Python 3.15 accepts in the escape `\\N{name}`.

Run it in this directory with the Python and the Unicode version that `table.rs` names::

    curl -sfLO https://www.unicode.org/Public/17.0.0/ucd/NameAliases.txt
    uv run --no-project --python 3.15 python -I table_gen.py NameAliases.txt > table.rs

`unicodedata` provides the name of each character.
Python computes the name of some characters from their code point: the Hangul syllables, and the ideographs of the
`derived_name_prefixes` of `Modules/unicodename_db.h` in CPython 3.15.2.
The table omits their names, and `DERIVED` contains their ranges.
`NameAliases.txt` provides the aliases.
The table contains an alias only when `unicodedata.lookup` returns the same character for it.
A named sequence is not an alias, because `\\N{name}` accepts none.
"""

import sys
import unicodedata

PYTHON = "3.15.2"
UNICODE = "17.0.0"
PREFIXES = [
    "HANGUL SYLLABLE ",
    "CJK UNIFIED IDEOGRAPH-",
    "TANGUT IDEOGRAPH-",
    "CJK COMPATIBILITY IDEOGRAPH-",
    "EGYPTIAN HIEROGLYPH-",
    "KHITAN SMALL SCRIPT CHARACTER-",
    "NUSHU CHARACTER-",
]
HANGUL_FIRST, HANGUL_LAST = 0xAC00, 0xD7A3


def derived_prefix(code, name):
    """Return the index of the prefix that forms `name` from `code`, or None for a name in the table of Python."""
    for index, prefix in enumerate(PREFIXES):
        if index == 0:
            if name.startswith(prefix) and HANGUL_FIRST <= code <= HANGUL_LAST:
                return index
        elif name == f"{prefix}{code:04X}":
            return index
    return None


def main():
    assert sys.version.startswith(PYTHON) and unicodedata.unidata_version == UNICODE, "run it with Python 3.15.2"
    with open(sys.argv[1], encoding="utf-8") as file:
        aliases = file.read()
    assert f"NameAliases-{UNICODE}.txt" in aliases.splitlines()[0], "the aliases are not of Unicode " + UNICODE

    names = {}
    derived = []
    for code in range(0x110000):
        name = unicodedata.name(chr(code), None)
        if name is None:
            continue
        index = derived_prefix(code, name)
        if index is None:
            names[name] = code
        elif derived and derived[-1][2] == index and derived[-1][1] + 1 == code:
            derived[-1][1] = code
        else:
            derived.append([code, code, index])

    skipped = []
    for line in aliases.splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        code, alias, _kind = line.split(";")
        code = int(code, 16)
        if unicodedata.lookup(alias) != chr(code):
            skipped.append(alias)
            continue
        assert alias not in names or names[alias] == code, alias
        names[alias] = code
    assert not skipped, skipped
    assert all(";" not in name and "\n" not in name for name in names)

    out = sys.stdout
    out.write("// SPDX-License-Identifier: MIT AND Unicode-3.0\n")
    out.write("//! This table contains the names that Python 3.15 accepts in the escape `\\N{name}`.\n")
    out.write("//!\n")
    out.write("//! `table_gen.py` beside this file writes it from `unicodedata` and `NameAliases.txt`.\n\n")
    out.write(f"// The tables below are generated from `unicodedata` of Python {PYTHON}, Unicode {UNICODE}.\n")
    out.write("/// The prefixes of the names that Python computes from a code point, in the order of `derived_name_prefixes`.\n")
    out.write("pub(super) const PREFIXES: &[&str] = &[\n")
    for prefix in PREFIXES:
        out.write(f'    "{prefix}",\n')
    out.write("];\n\n")
    out.write("/// The ranges of the code points whose name is its prefix and its code point in hex.\n")
    out.write("/// The third number is the index of the prefix, and the Hangul syllables are the prefix 0.\n")
    out.write("pub(super) const DERIVED: &[(u32, u32, usize)] = &[\n")
    for first, last, index in derived:
        out.write(f"    (0x{first:x}, 0x{last:x}, {index}),\n")
    out.write("];\n\n")
    out.write("/// The other names and the aliases, a name and the code point in hex on each line, in the order of the bytes.\n")
    out.write("pub(super) const NAMES: &str = \"\\\n")
    for name in sorted(names):
        out.write(f"{name};{names[name]:X}\n")
    out.write('";\n')


main()
