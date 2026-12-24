// SPDX-License-Identifier: MIT

use super::*;

fn loaded_from(entries: &[(&str, &str)]) -> VsCodeAssociations {
    let pairs: Vec<String> = entries
        .iter()
        .map(|(pattern, id)| format!("{}: {}", serde_json::json!(pattern), serde_json::json!(id)))
        .collect();
    let text = format!("{{\"files.associations\": {{{}}}}}", pairs.join(", "));
    VsCodeAssociations::parse(&text, Path::new(".vscode/settings.json")).table
}

#[test]
fn glob_simple_and_hidden_and_wildcards_match_vscode_1_151_0() {
    let m = |pattern: &str, input: &str, ignore_case: bool| glob::parse(pattern, ignore_case).matches(input);

    // These cases test simple literals (`glob.test.ts`).
    assert!(m("node_modules", "node_modules", false));
    assert!(!m("node_modules", "node_module", false));
    assert!(!m("node_modules", "/node_modules", false));
    assert!(!m("node_modules", "test/node_modules", false));
    assert!(m("test(.txt", "test(.txt", false));
    assert!(!m("test(.txt", "test?txt", false));
    assert!(m("/DNXConsoleApp/**/*.cs", "/DNXConsoleApp/Program.cs", false));
    assert!(m("/DNXConsoleApp/**/*.cs", "/DNXConsoleApp/foo/Program.cs", false));
    assert!(m("C:/DNXConsoleApp/**/*.cs", "C:\\DNXConsoleApp\\foo\\Program.cs", false));

    assert!(m(".*", ".git", false));
    assert!(m(".*", ".hidden.txt", false));
    assert!(!m(".*", "path/.git", false));
    assert!(m("**/.*", ".git", false));
    assert!(m("**/.*", "path/.hidden.txt", false));

    assert!(m("*.js", "foo.js", false));
    assert!(!m("*.js", "folder/foo.js", false));
    assert!(!m("*.js", "foo.jss", false));
    assert!(!m("*.js", "some.js/test", false));
    assert!(m("node*modules", "node_super_modules", false));
    assert!(m("node?modules", "node_modules", false));
    assert!(!m("node?modules", "node_super_modules", false));

    // These cases test globstar and the issues 41724 and 144458.
    assert!(m("**/*.js", "foo.js", false));
    assert!(m("**/*.js", "/node_modules/foo.js", false));
    assert!(!m("**/*.js", "some.js/test", false));
    assert!(m("**/project.json", "some/folder/project.json", false));
    assert!(!m("**/project.json", "some/folder/file_project.json", false));
    assert!(m("test/**", "test", false));
    assert!(m("test/**", "test/other/foo.js", false));
    assert!(m("some/**/*.js", "some/folder/foo.js", false));
    assert!(!m("some/**/*.js", "something/folder/foo.js", false));
    assert!(!m("**/p*", "foo/barp", false));
    assert!(m("**/p*", "foo/pbar", false));
    assert!(m("**/p*", "/p", false));

    assert!(m("*.{html,js}", "foo.html", false));
    assert!(m("**/{foo,bar}", "other/more/foo", false));
    assert!(m("{**/*.d.ts,**/*.js}", "testing/foo.d.ts", false));
    assert!(m("prefix/{**/*.d.ts,**/*.js,foo.[0-9]}", "prefix/foo.5", false));
    assert!(!m("prefix/{**/*.d.ts,**/*.js,foo.[0-9]}", "prefix/foo.f", false));
    assert!(m("foo.[^0-9]", "foo.f", false));
    assert!(!m("foo.[^0-9]", "foo.5", false));
    assert!(m("foo.[!0-9]", "foo.f", false));
    assert!(m("foo.[0!^*?]", "foo.^", false));
    assert!(!m("foo[/]bar", "foo/bar", false));
    assert!(m("foo.[[]", "foo.[", false));
    assert!(m("foo.[]]", "foo.]", false));
    assert!(m("foo.[][!]", "foo.!", false));
    assert!(m("foo.[]-]", "foo.-", false));

    let many_stars = format!("a{}z", "*".repeat(25));
    assert!(m(&many_stars, "a_middle_z", false));
    assert!(!m(&many_stars, "a/z", false));
    assert!(!m("**/*(.js", "foo.js", false));
    let long_wildcard = format!("{}*.go", "a/".repeat(5000));
    assert!(!m(&long_wildcard, &format!("{}main.go", "a/".repeat(5000)), false));
}

#[test]
fn glob_case_insensitivity_and_literals_match_vscode_1_151_0() {
    let m = |pattern: &str, input: &str, ignore_case: bool| glob::parse(pattern, ignore_case).matches(input);

    assert!(!m("PATH/FOO.js", "path/foo.js", false));
    assert!(m("PATH/FOO.js", "path/foo.js", true));
    assert!(m("**/*.JS", "bar/foo.js", true));
    assert!(m("**/package", "bar/Package", true));
    assert!(m("{**/*.JS,**/*.TS}", "bar/foo.ts", true));
    assert!(m("**/FOO/Bar", "bar/foo/bar", true));
    assert!(m("FOO/Bar", "foo/bar", true));
    assert!(m("some/*/Random/*/Path.FILE", "some/very/random/unusual/path.file", true));

    // These cases test literal Unicode rules (`glob.test.ts`).
    assert!(m("/Users/UserX/File (1).GO", "/users/userx/file (1).go", true));
    assert!(m("/Users/CAFÉ/File.go", "\\users\\café\\file.go", true));
    assert!(m("/Σ/file.go", "/ς/file.go", true));
    assert!(!m("/\u{212A}/file.go", "/k/file.go", true));
    assert!(!m("/\u{017F}/file.go", "/s/file.go", true));
    assert!(m("{Σ/file.go,\u{212A}/file.go}", "ς\\file.go", true));
    assert!(!m("{Σ/file.go,\u{212A}/file.go}", "k/file.go", true));
    assert!(m("{a,}", "a", true));
    assert!(!m("{a,}", "", true));
    assert!(m("{,a}", "", true));
}

#[test]
fn split_glob_aware_matches_vscode_1_151_0() {
    assert_eq!(glob::split_glob_aware("foo,bar", ','), ["foo", "bar"]);
    assert_eq!(glob::split_glob_aware("{foo,bar}", ','), ["{foo,bar}"]);
    assert_eq!(glob::split_glob_aware("foo,bar,[foo,bar]", ','), ["foo", "bar", "[foo,bar]"]);
}

#[test]
fn language_association_precedence_matches_vscode_1_151_0() {
    // The longest pattern wins (`languagesAssociations.test.ts`).
    let table = loaded_from(&[("*ot.other.xml", "other"), ("**/dot.monaco.xml", "monaco")]);
    assert_eq!(
        table.match_path("/some/path/dot.monaco.xml"),
        Some(AssociationMatch { id: "monaco", pattern: "**/dot.monaco.xml" })
    );

    // A longer pattern wins even when it is registered earlier.
    let longer_first_table = loaded_from(&[("**/dot.monaco.xml", "monaco"), ("*.xml", "xml")]);
    assert_eq!(
        longer_first_table.match_path("/some/path/dot.monaco.xml"),
        Some(AssociationMatch { id: "monaco", pattern: "**/dot.monaco.xml" })
    );

    // A pattern that does not match the path never wins.
    let mismatch_last_table = loaded_from(&[("**/dot.monaco.xml", "monaco"), ("**/dot.other.xml", "other")]);
    assert_eq!(
        mismatch_last_table.match_path("/some/path/dot.monaco.xml"),
        Some(AssociationMatch { id: "monaco", pattern: "**/dot.monaco.xml" })
    );
    let wildcard_last_table = loaded_from(&[("**/dot.monaco.xml", "monaco"), ("**/dot.*.xml", "other")]);
    // `**/dot.monaco.xml` has length 17, and `**/dot.*.xml` has length 12.
    assert_eq!(
        wildcard_last_table.match_path("/some/path/dot.monaco.xml"),
        Some(AssociationMatch { id: "monaco", pattern: "**/dot.monaco.xml" })
    );
    // If the patterns have the same length, the last registered one wins.
    let equal_length_table = loaded_from(&[("**/dot.monaco.xml", "monaco"), ("**/dot.monaco.xm?", "other")]);
    assert_eq!(
        equal_length_table.match_path("/some/path/dot.monaco.xml"),
        Some(AssociationMatch { id: "other", pattern: "**/dot.monaco.xm?" })
    );

    // A pattern without `/` matches the basename only.
    let basename_table = loaded_from(&[("*.h", "cpp"), ("special.h", "c")]);
    assert_eq!(
        basename_table.match_path("/workspace/include/special.h"),
        Some(AssociationMatch { id: "c", pattern: "special.h" })
    );
    // A pattern with `/` matches against the full path (`filepatternOnPath`).
    let full_path_table = loaded_from(&[("include/*.h", "c"), ("**/include/*.h", "cpp")]);
    assert_eq!(
        full_path_table.match_path("/workspace/include/a.h"),
        Some(AssociationMatch { id: "cpp", pattern: "**/include/*.h" })
    );
}

#[test]
fn windows_paths_match_vscode_1_151_0() {
    let table = loaded_from(&[
        ("**/src/*.h", "cpp"),
        ("**/server/share/*.h", "c"),
        ("c:/proj/src/a.h", "objective-cpp"),
        ("*.h", "c"),
    ]);
    assert_eq!(
        table.match_path(r"C:\proj\src/a.h"),
        Some(AssociationMatch { id: "objective-cpp", pattern: "c:/proj/src/a.h" })
    );
    assert_eq!(table.match_path(r"C:\proj\src/b.h"), Some(AssociationMatch { id: "cpp", pattern: "**/src/*.h" }));
    assert_eq!(
        table.match_path(r"\\server\share\x.h"),
        Some(AssociationMatch { id: "c", pattern: "**/server/share/*.h" })
    );
    let base_only = loaded_from(&[("x.h", "cpp")]);
    assert_eq!(base_only.match_path(r"\\server\share\x.h"), Some(AssociationMatch { id: "cpp", pattern: "x.h" }));
}

#[test]
fn jsonc_parsing_allows_comments_and_trailing_commas_and_warns_on_faults() {
    let valid = r#"{
            // Line comment.
            /* Block comment. */
            "files.associations": {
                "*.h": "cpp",
                "*.inc": "c",
            },
        }"#;
    let loaded = VsCodeAssociations::parse(valid, Path::new(".vscode/settings.json"));
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    assert_eq!(loaded.table.match_path("/repo/foo.h"), Some(AssociationMatch { id: "cpp", pattern: "*.h" }));

    // Empty or comment-only files yield no associations and no warnings.
    let comments_only = VsCodeAssociations::parse("// Just a note.\n", Path::new(".vscode/settings.json"));
    assert_eq!(comments_only.warnings, Vec::<String>::new());
    assert_eq!(comments_only.table.match_path("/repo/foo.h"), None);

    // For an unquoted key, single quotation marks or a missing comma, `parse` warns and skips the file.
    // It does the same for a root value or a `files.associations` value of a wrong type.
    for bad in [
        "{ files.associations: { \"*.h\": \"cpp\" } }",
        "{ \"files.associations\": { '*.h': 'cpp' } }",
        "{ \"files.associations\": { \"*.h\": \"cpp\" \"*.c\": \"c\" } }",
        "[]",
        "{ \"files.associations\": [\"*.h\"] }",
    ] {
        let parsed = VsCodeAssociations::parse(bad, Path::new(".vscode/settings.json"));
        assert_eq!(parsed.warnings.len(), 1, "{bad}: {:?}", parsed.warnings);
        assert_eq!(parsed.table.match_path("/repo/foo.h"), None);
    }

    let mixed = r#"{
            "files.associations": {
                "*.h": 123,
                "*.inc": "cpp"
            }
        }"#;
    let parsed = VsCodeAssociations::parse(mixed, Path::new(".vscode/settings.json"));
    assert_eq!(parsed.warnings.len(), 1, "{:?}", parsed.warnings);
    assert!(parsed.warnings[0].contains("*.h"), "{:?}", parsed.warnings);
    assert_eq!(parsed.table.match_path("/repo/a.h"), None);
    assert_eq!(parsed.table.match_path("/repo/a.inc"), Some(AssociationMatch { id: "cpp", pattern: "*.inc" }));
}

#[test]
fn to_values_tree_matches_vscode_1_151_0_key_order_and_conflicts() {
    // Dotted `"files.associations"` after nested `"files"` overwrites only `associations`.
    let nested_first = r#"{
            "files": { "associations": { "*.h": "c" }, "exclude": {} },
            "files.associations": { "*.h": "cpp" }
        }"#;
    let parsed = VsCodeAssociations::parse(nested_first, Path::new(".vscode/settings.json"));
    assert_eq!(parsed.warnings, Vec::<String>::new());
    assert_eq!(parsed.table.match_path("/repo/a.h"), Some(AssociationMatch { id: "cpp", pattern: "*.h" }));

    // Nested `"files"` after dotted `"files.associations"` replaces the entire `files` object.
    let dotted_first = r#"{
            "files.associations": { "*.h": "cpp" },
            "files": { "associations": { "*.c": "c" } }
        }"#;
    let parsed = VsCodeAssociations::parse(dotted_first, Path::new(".vscode/settings.json"));
    assert_eq!(parsed.warnings, Vec::<String>::new());
    assert_eq!(parsed.table.match_path("/repo/a.h"), None);
    assert_eq!(parsed.table.match_path("/repo/a.c"), Some(AssociationMatch { id: "c", pattern: "*.c" }));

    // When `"files"` is a string before `"files.associations"`, `addToValueTree` reports a conflict.
    // In that case, `addToValueTree` also ignores `"files.associations"`.
    let string_conflict = r#"{
            "files": "text",
            "files.associations": { "*.h": "cpp" }
        }"#;
    let parsed = VsCodeAssociations::parse(string_conflict, Path::new(".vscode/settings.json"));
    assert_eq!(parsed.warnings, vec![r#"Ignoring files.associations as files is "text""#]);
    assert_eq!(parsed.table.match_path("/repo/a.h"), None);

    // When `"files"` is `null` before `"files.associations"`, `addToValueTree` reports a null conflict.
    let null_conflict = r#"{
            "files": null,
            "files.associations": { "*.h": "cpp" }
        }"#;
    let parsed = VsCodeAssociations::parse(null_conflict, Path::new(".vscode/settings.json"));
    assert_eq!(parsed.warnings, vec!["Ignoring files.associations as files is null"]);
    assert_eq!(parsed.table.match_path("/repo/a.h"), None);

    // Duplicate keys retain the first property slot in JavaScript `JSON.parse` order and use the last value.
    let duplicate_with_nested = r#"{
            "files.associations": { "*.h": "c" },
            "files": { "associations": { "*.h": "rust" } },
            "files.associations": { "*.h": "cpp" }
        }"#;
    let parsed = VsCodeAssociations::parse(duplicate_with_nested, Path::new(".vscode/settings.json"));
    assert_eq!(parsed.warnings, Vec::<String>::new());
    assert_eq!(parsed.table.match_path("/repo/a.h"), Some(AssociationMatch { id: "rust", pattern: "*.h" }));

    let duplicate_dotted = r#"{
            "files.associations": { "*.h": "c" },
            "files.associations": { "*.h": "cpp" }
        }"#;
    let parsed = VsCodeAssociations::parse(duplicate_dotted, Path::new(".vscode/settings.json"));
    assert_eq!(parsed.warnings, Vec::<String>::new());
    assert_eq!(parsed.table.match_path("/repo/a.h"), Some(AssociationMatch { id: "cpp", pattern: "*.h" }));
}
