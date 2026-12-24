# Coding style

The code states what it does and how, and a comment states only why.
Names and types carry that knowledge so a reader understands each value and function without a comment.

## Core principles

- A reader meets a name at its use site, rarely at its declaration.
  A name must state what its type and surrounding code do not already state.
- The length of a name follows its scope.
  A value that lives for one or two lines can use a short name, such as `it` in a closure.
  Longer-lived values, fields, functions and types must state what they are.
- Name every symbol from its definition in the code and its upstream source, not from an old name or one caller.
- Two different concepts never share a name in the same code.
  A plural type name (such as `Findings`) belongs only to a collection of its singular (`Finding`), not to an unrelated struct.
- A module name must state the concept or responsibility it contains.
  Avoid catch-all module names such as `util`, `helpers`, `common` or `misc`.

## Values, functions and types

- A value has a noun as its name, not a past participle or adjective (use `matched_line` instead of `found`, and `nesting_depth` instead of `deep`).
- A function whose action is primary uses a verb phrase (`resolve_path`, `parse_code`).
  A function whose computed or retrieved value is primary uses a noun phrase (`first_line_of`, `changed_line_numbers`).
  A predicate uses `is_`, `has_` or a third-person verb (`matches_glob`, `has_head`).
- A name starts with a preposition only in a constructor, a builder or a conversion of a type (`Block::of_runs`, `with_hint`, `as_str`).
  Another function names its result or its action (`text_after_colon` instead of `after_colon`, and `remove_labels` instead of `without_labels`).
- A type name lists no constituent parts (avoid `...And...` or `...With...`).
- A generic word (`opener`, `marker`, `part`, `text`) adds its subject (`comment_opener`, `list_marker`), unless a struct field already supplies it (`RawLine.text`).
- Use verbs from `src/prose/germanic-verbs.txt` only in their literal sense.
  Replace figurative uses with precise verbs: use `produce` or `report` for `give`, `retain` for `keep`, `read` for `get` and `build` for `make`.

## Short names and abbreviations

- A name enters this list only if it means the same thing everywhere and appears often.
  External Rust code must use it with the same meaning so a new reader already recognizes it.
- A local name with a scope longer than two lines can use an abbreviation only if it appears in this list:
  - `i` and `j` for loop indices
  - `ch` for one `char`
  - `err` for the error of an `Err`
  - `ctx` for the single context parameter of a function
  - `pos` for a scanning position whose type states its unit
  - `res` for the value that a function builds and returns
- Established domain abbreviations (`id`, `ir`, `ast`, `cli`, `lsp`, `utf8`, `rev`, `dir`, `os`) can appear in names.
  Avoid arbitrary truncations (`cfg`, `idx`, `buf`, `val`, `elem`).

## Booleans

- A boolean is a predicate, so its name contains a verb (`is_doc_comment`, `has_closer`, `warn`, `ignore_case`).
  Avoid bare nouns, adjectives or prepositional phrases (`doc`, `first`, `after_code`).
- A word that is both a noun and a verb uses an unambiguous verb form (`splits` instead of `split`).
- A method with an argument can start with a third-person verb (`contains`, `starts_with`).
- Avoid negation prefixes such as `not_` or `no_`, because `!` before them creates a double negation.
- A field mapped from a noun flag or key adds a verb (`shows_statistics` for `--statistics`) and preserves the external name in its attribute.

## Collections

- A collection has a plural name, and its element has the singular name.
- A map has the name of its values.
  When the key is not obvious, the name adds `_by_<key>`.
  - Without the key, the name is plural, as for any collection (`content_starts`).
  - With the key, the name states what one key returns.
    It is singular for one value (`list_marker_by_line`) and plural for a collection of values (`directive_indices_by_line`).

## Tuples, structs and enums

- A tuple that leaves its function must be obvious from its types or function name, such as `(LineNumber, &str)` or `split_at`.
  Otherwise replace it with a struct with named fields.
- A tuple inside one function, such as a `let` binding, can remain a tuple.
- Represent a start and end of one range with `Range`.
- Replace a boolean that gates other fields with an enum that has one variant for each case.
- Replace a boolean parameter with an enum when calls such as `bounds(text, true, false, true)` obscure the meaning of each argument.

## Types for units and positions

- Rust checks types at compile time and never checks names, so a value carries its unit in its type.
- Distinct units (a byte in a file, a byte in a line, a character column, a line number) use distinct types.
- Wrap raw values at the boundary where they originate, including values from another crate.
  Unwrap them only at an operation that requires the raw number, such as slicing a string or calling another crate.
- A position names its target (`closer_start`), and its type states its unit.
- `line` names the text of a line, and `number` names a line number.

## Tests

- Test functions, helpers and local variables follow the same rules as production code.
- A test function name describes its behavior as a sentence without figurative Germanic verbs (`produces` or `reports` instead of `gives`, and `retains` instead of `keeps`).
- Avoid vague local names such as `got` in tests.

## Exceptions

- A port of another tool retains the names of its upstream source so a reader can compare the two.
- Never rename keys that users see, such as configuration keys or JSON output fields.
