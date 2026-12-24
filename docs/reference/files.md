# Files that Tersely reads

Tersely reads the comments of code files, and the whole text of Markdown files (`*.md`, `*.markdown`) and of reStructuredText files (`*.rst`).
The rules of prose apply to a `*.rst` file as they apply to a Markdown file.
A `*.md` file in a folder whose name ends in `.docc` is an article of a DocC catalog, and Tersely reads it as DocC does.
No setting changes that (see [Doc comment formats](../formats/index.md)).
`--fix` and `--same-structure` do not change a `*.rst` file.
In a code file, it reads only the comments, docstrings and doc comments, never the code or its strings.
A line ends at `\n` or `\r\n`, and a lone `\r` is no line end.

<!-- tersely-off[table]: each row contains one value in each column for reference. -->
| Kind | ID | Files |
|---|---|---|
| Markdown | `markdown` | `*.md`, `*.markdown` |
| reStructuredText | `restructuredtext` | `*.rst` |
| C | `c` | `*.c`, `*.h` |
| C++ | `cpp` | `*.hpp`, `*.cpp`, `*.cc`, `*.cxx`, `*.hh`, `*.hxx`, `*.C`, `*.H`, `*.c++`, `*.ipp`, `*.moc`, `*.tcc`, `*.inl`, `*.ixx`, `*.mpp`, `*.cppm`, `*.ccm`, `*.cxxm`, `*.c++m`, `*.tlh`, `*.tpp` |
| Objective-C | `objective-c` | `*.m` |
| Objective-C++ | `objective-cpp` | `*.mm` |
| Rust, Go, Zig | `rust`, `go`, `zig` | `*.rs`, `*.go`, `*.zig` |
| Python | `python` | `*.py`, with docstrings where `[doc-formats]` names a format of Python |
| JavaScript and TypeScript | `javascript`, `javascriptreact`, `typescript`, `typescriptreact`, `svelte` | `*.js`, `*.mjs`, `*.cjs`, `*.jsx`, `*.ts`, `*.mts`, `*.cts`, `*.tsx`, `*.svelte` |
| JVM and .NET | `java`, `kotlin`, `scala`, `csharp` | `*.java`, `*.kt`, `*.kts`, `*.scala`, `*.cs` |
| Shell and PowerShell | `shellscript`, `powershell` | `*.sh`, `*.bash`, `*.zsh`, `*.ps1`, `*.psm1`, `*.psd1` |
| Other languages | `swift`, `dart`, `ruby`, `lua`, `php`, `julia`, `sql` | `*.swift`, `*.dart`, `*.rb`, `*.lua`, `*.php`, `*.jl`, `*.sql` |
| Styles | `css`, `scss` | `*.css`, `*.scss` |
| Configuration | `toml`, `yaml`, `jsonc`, `cmake`, `dockerfile` | `*.toml`, `*.yml`, `*.yaml`, `*.jsonc`, `.vscode/*.json`, `.devcontainer/devcontainer.json`, `CMakeLists.txt`, `*.cmake`, `*Dockerfile`, `*Containerfile`, `.clang-format`, `.clang-tidy`, `.clangd` |
| Ignore lists and plain text | `ignore`, `plaintext` | `.gitignore`, `.dockerignore`, `.prettierignore`, `.vscodeignore`, `_headers` |

<!-- tersely-on -->

A name in this table matches in any folder, so `sub/.gitignore` and `app/.vscode/settings.json` count.
In a Julia file, Tersely reads the comments only, and not the docstrings, which are strings before a definition.
In a Svelte component, the comments of each `<script>` and of each expression in braces are JavaScript.
They are TypeScript when the first `<script>` with a `lang` attribute has `lang="ts"`, as the compiler of Svelte 5.61.1 decides.
So are the comments between the attributes of a tag.
The comments of each `<style>` are CSS, or SCSS with `lang="scss"`.
In the markup, Tersely reads the HTML comments.

Tersely settles the language of each file from the first source that answers in this order:

1. `associations` and `extend-associations` in the Tersely configuration (see [Settings of the files](../configuration/files.md)).
2. `files.associations` in `.vscode/settings.json` at the root of the project.
3. The rules of Vim v9.2.1531 for `*.h`, `*.m`, `*.mm` and `*.inc`.
4. The shebang on the first line for a file whose name has no extension.
5. The name and the extension of the file in the table above.

Tersely reads no other file to settle a language, such as `compile_commands.json`, `compile_flags.txt` or `.clangd`.
A build produces `compile_commands.json`, so one commit can have a different language on each machine.

For `*.h`, `*.m`, `*.mm` and `*.inc`, Vim v9.2.1531 uses `FTheader`, `CheckObjCOrCpp`, `FTm`, `FTmm`, `FTinc` and `IsObjectScriptRoutine` in `runtime/autoload/dist/ft.vim`.
Tersely skips files that Vim assigns to a language outside the table above, such as MATLAB or POV-Ray.
Tersely omits branches that depend on global variables of Vim, and it treats `*.C` and `*.H` as C++.

The first line of a file whose name has no extension, such as `bin/run`, can determine its kind.
A shebang of `sh`, `bash`, `dash`, `ksh`, `ash` or `mksh` identifies it as a shell script.
A shebang of `zsh` identifies it as a zsh script.
A shebang of `python`, `ruby`, `node` or `lua` identifies it as a file of that language, also with a version such as `python3.13`.
A shebang of `pwsh` or `powershell` identifies it as a PowerShell script.
Only the name of the program counts, not its folder.
The shebang can name the program through `env`, as in `#!/usr/bin/env bash`.

For `shellscript`, Tersely selects Zsh if the file name ends in `.zsh` or the first line has a `zsh` shebang.
Otherwise, `shellscript` selects Bash.
For any other identifier with multiple readers, such as `ignore`, Tersely selects the reader whose file pattern matches the path.
When none matches, it selects the first entry for that identifier.

## The files that a check finds

A folder in the git repository of the current folder yields the files that git tracks or lists as new.
Any other folder yields the files under it, except those in a folder whose name starts with a dot.
Tersely does not enter a symbolic link to a folder.
From a folder, the check skips the files that [`exclude`](../configuration/files.md#exclude) names and the files that Tersely does not read.

`tersely check` reads a file that you name, even if git ignores it or it is outside the repository.
If `exclude` names it, or Tersely does not read its kind, the check skips it and prints a note.

If Tersely cannot parse the syntax of a Python file, the check reads no comment of it and prints a note.
The syntax can be valid: Tersely does not support type parameter defaults yet, such as `def f[T = int](x: T)`.
The note does not change the exit status, and `--no-warn-ignored` does not hide it.

## `.vscode/settings.json`

Tersely reads `files.associations` from `.vscode/settings.json` at the root of the project once when needed.
It ignores `.vscode/settings.json` files in subfolders and user settings outside the project.
The parser accepts JSONC with comments and trailing commas.
Pattern matching and precedence follow Visual Studio Code 1.151.0 (`parse` in `src/vs/base/common/glob.ts`, `getAssociationByPath` in `src/vs/editor/common/services/languagesAssociations.ts`, and `WorkbenchLanguageService.updateMime` in `src/vs/workbench/services/language/common/languageService.ts`).

- If `files.associations` assigns a file to an identifier that Tersely does not read, Tersely skips that file.
- If `.vscode/settings.json` has invalid JSONC or `files.associations` is not an object, Tersely prints a warning and ignores the file.
- If one entry of `files.associations` has a value that is not a string, Tersely prints a warning and skips that entry.
- `--isolated` ignores `.vscode/settings.json`, while `--config PATH` replaces only the Tersely configuration and still reads `.vscode/settings.json`.
