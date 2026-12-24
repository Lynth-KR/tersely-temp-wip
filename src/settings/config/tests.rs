// SPDX-License-Identifier: MIT

use std::fs;

use crate::parse::ProjectTags;

use super::*;

#[test]
fn required_version_checks_pep440() -> std::result::Result<(), Box<dyn std::error::Error>> {
    assert!(version::meets("0.0.4", ">=0.0.4,<0.1")?);
    assert!(!version::meets("0.0.4", ">=0.0.5")?);
    assert!(version::meets("0.0.4", "==0.0.4.0")?);
    assert!(version::meets("0.0.4", "<0.0.4.0.1")?);
    assert!(version::meets("0.0.4", ">0.0.3.9.9")?);

    // PEP 440 orders bare `.dev` releases before pre-releases, each pre-release `.dev` before its pre-release, and all
    // pre-releases before the final release.
    let ordered = [
        "0.0.4.dev0",
        "0.0.4.dev1",
        "0.0.4.dev1073741824",
        "0.0.4a0.dev0",
        "0.0.4a0",
        "0.0.4a1.dev0",
        "0.0.4a1",
        "0.0.4b0.dev0",
        "0.0.4b0",
        "0.0.4rc0.dev0",
        "0.0.4rc0",
        "0.0.4",
    ];
    for pair in ordered.windows(2) {
        let [earlier, later] = [pair[0], pair[1]];
        assert!(version::meets(earlier, &format!("<{later}"))?, "expected {earlier} < {later}");
        assert!(!version::meets(later, &format!("<{earlier}"))?, "expected {later} >= {earlier}");
    }
    Ok(())
}

type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

fn load_text(text: &str) -> std::result::Result<Config, Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join(".tersely.toml");
    fs::write(&path, text)?;
    Ok(load_config_file(&path, Some(dir.path()), 0)?)
}

fn assert_rejected(text: &str) -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join(".tersely.toml");
    fs::write(&path, text)?;
    assert!(load_config_file(&path, Some(dir.path()), 0).is_err(), "{text}");
    Ok(())
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_string()).collect()
}

#[test]
fn the_terms_in_the_configuration() -> TestResult {
    let config = load_text("[terms]\nrow = [\"record\", \"entry\"]\n")?;
    assert_eq!(config.terms, BTreeMap::from([("row".to_string(), strings(&["record", "entry"]))]));
    for text in [
        "terms = [\"row\"]\n",
        "[terms]\nrow = \"record\"\n",
        "[terms]\nrow = [\"record\"]\ncell = [\"Record\"]\n",
        "[terms]\nrow = [\"record\"]\nrecord = [\"entry\"]\n",
        "[terms]\nrow = [\" \"]\n",
    ] {
        assert_rejected(text)?;
    }
    Ok(())
}

#[test]
fn the_aliases_of_doxygen_in_the_configuration() -> TestResult {
    let config = load_text("[doc-comments.doxygen]\nprose-tags = [\"@errors\"]\ncode-tags = [\"true\"]\n")?;
    let expected = ProjectTags::new(strings(&["errors"]), strings(&["true"]), Vec::new());
    assert_eq!(*config.doc_tags.project_tags_of("doxygen"), expected);
    assert_rejected("[doc-comments.doxygen]\ncode-tags = [\"two words\"]\n")?;
    assert_rejected("[doc-comments.unknown]\nprose-tags = [\"x\"]\n")?;
    assert_rejected("[doc-comments.doxygen]\nline-tags = [\"x\"]\n")?;
    Ok(())
}

#[test]
fn a_command_of_doxygen_in_the_configuration_loses_one_marker() -> TestResult {
    let config = load_text("[doc-comments.doxygen]\nprose-tags = [\"\\\\contract\"]\n")?;
    assert_eq!(
        *config.doc_tags.project_tags_of("doxygen"),
        ProjectTags::new(strings(&["contract"]), Vec::new(), Vec::new())
    );
    // `@@` and `\@` are escapes of `@` for `lexCommentText` of Clang.
    // So a comment never writes a command in this form.
    assert_rejected("[doc-comments.doxygen]\ncode-tags = [\"@@true\"]\n")?;
    assert_rejected("[doc-comments.doxygen]\ncode-tags = [\"\\\\@true\"]\n")?;
    Ok(())
}

#[test]
fn the_tags_of_javadoc_in_the_configuration() -> TestResult {
    let config = load_text(
        "[doc-comments.javadoc]\nprose-tags = [\"@apiNote\"]\ncode-tags = [\"jls\"]\nignore-tags = [\"my.tag-x\"]\n",
    )?;
    let expected = ProjectTags::new(strings(&["apiNote"]), strings(&["jls"]), strings(&["my.tag-x"]));
    assert_eq!(*config.doc_tags.project_tags_of("javadoc"), expected);
    assert_eq!(*config.doc_tags.project_tags_of("doxygen"), ProjectTags::default());
    assert_rejected("[doc-comments.javadoc]\ncode-tags = [\"{@jls}\"]\n")?;
    assert_rejected("[doc-comments.javadoc]\ncode-tags = [\"two words\"]\n")?;
    assert_rejected("[doc-comments.javadoc]\ncode-tags = [\"1x\"]\n")?;
    // The scanner ends a name of a tag before `$`, so `@a$b` is the tag `a`, and the name `a$b` matches nothing.
    assert_rejected("[doc-comments.javadoc]\ncode-tags = [\"a$b\"]\n")?;
    assert_rejected("[doc-comments.javadoc]\nline-tags = [\"x\"]\n")?;
    Ok(())
}

#[test]
fn the_elements_of_xmldoc_in_the_configuration() -> TestResult {
    let config = load_text(
        "[doc-comments.xmldoc]\nprose-tags = [\"threadsafety\"]\ncode-tags = [\"jls\"]\nignore-tags = [\"my.tag-x\"]\n",
    )?;
    let expected = ProjectTags::new(strings(&["threadsafety"]), strings(&["jls"]), strings(&["my.tag-x"]));
    assert_eq!(*config.doc_tags.project_tags_of("xmldoc"), expected);
    assert_eq!(*config.doc_tags.project_tags_of("doxygen"), ProjectTags::default());
    assert_rejected("[doc-comments.xmldoc]\ncode-tags = [\"<jls>\"]\n")?;
    assert_rejected("[doc-comments.xmldoc]\ncode-tags = [\"x:y\"]\n")?;
    assert_rejected("[doc-comments.xmldoc]\nprose-tags = [\"two words\"]\n")?;
    assert_rejected("[doc-comments.xmldoc]\nline-tags = [\"x\"]\n")?;
    Ok(())
}

#[test]
fn the_callouts_of_docc_in_the_configuration() -> TestResult {
    let config = load_text(
        "[doc-comments.docc]\nprose-tags = [\"Safety\"]\ncode-tags = [\"Example\"]\nignore-tags = [\"Custom Tag\"]\n",
    )?;
    let expected = ProjectTags::new(strings(&["Safety"]), strings(&["Example"]), strings(&["Custom Tag"]));
    assert_eq!(*config.doc_tags.project_tags_of("docc"), expected);
    assert_eq!(*config.doc_tags.project_tags_of("doxygen"), ProjectTags::default());
    assert_rejected("[doc-comments.docc]\ncode-tags = [\"Safety:\"]\n")?;
    assert_rejected("[doc-comments.docc]\nprose-tags = [\" Safety\"]\n")?;
    assert_rejected("[doc-comments.docc]\nprose-tags = [\"\"]\n")?;
    assert_rejected("[doc-comments.docc]\nline-tags = [\"x\"]\n")?;
    Ok(())
}

#[test]
fn the_tags_of_jsdoc_in_the_configuration() -> TestResult {
    let config = load_text(
        "[doc-comments.jsdoc]\nprose-tags = [\"@remarks\"]\ncode-tags = [\"code\"]\nignore-tags = [\"jest-environment\"]\n",
    )?;
    let expected = ProjectTags::new(strings(&["remarks"]), strings(&["code"]), strings(&["jest-environment"]));
    assert_eq!(*config.doc_tags.project_tags_of("jsdoc"), expected);
    assert_eq!(*config.doc_tags.project_tags_of("doxygen"), ProjectTags::default());
    // JSDoc reads these names itself, and it compares them without case.
    assert_rejected("[doc-comments.jsdoc]\nignore-tags = [\"deprecated\"]\n")?;
    assert_rejected("[doc-comments.jsdoc]\nignore-tags = [\"Deprecated\"]\n")?;
    assert_rejected("[doc-comments.jsdoc]\nprose-tags = [\"memberOf\"]\n")?;
    assert_rejected("[doc-comments.jsdoc]\ncode-tags = [\"LinkCode\"]\n")?;
    assert_rejected("[doc-comments.jsdoc]\ncode-tags = [\"{@code}\"]\n")?;
    assert_rejected("[doc-comments.jsdoc]\ncode-tags = [\"two words\"]\n")?;
    assert_rejected("[doc-comments.jsdoc]\nline-tags = [\"x\"]\n")?;
    Ok(())
}

#[test]
fn the_tags_of_typedoc_in_the_configuration() -> TestResult {
    let config = load_text(
        "[doc-comments.typedoc]\nprose-tags = [\"@apiNote\"]\ncode-tags = [\"true\"]\nignore-tags = [\"my-tag2\"]\n",
    )?;
    let expected = ProjectTags::new(strings(&["apiNote"]), strings(&["true"]), strings(&["my-tag2"]));
    assert_eq!(*config.doc_tags.project_tags_of("typedoc"), expected);
    assert_eq!(*config.doc_tags.project_tags_of("doxygen"), ProjectTags::default());
    assert_rejected("[doc-comments.typedoc]\ncode-tags = [\"{@true}\"]\n")?;
    assert_rejected("[doc-comments.typedoc]\ncode-tags = [\"two words\"]\n")?;
    assert_rejected("[doc-comments.typedoc]\ncode-tags = [\"1x\"]\n")?;
    assert_rejected("[doc-comments.typedoc]\ncode-tags = [\"a_b\"]\n")?;
    assert_rejected("[doc-comments.typedoc]\nline-tags = [\"x\"]\n")?;
    Ok(())
}

#[test]
fn the_directives_of_dartdoc_in_the_configuration() -> TestResult {
    let config = load_text(
        "[doc-comments.dartdoc]\nprose-tags = [\"note\"]\ncode-tags = [\"sig-of\"]\nignore-tags = [\"Takes:\"]\n",
    )?;
    let expected = ProjectTags::new(strings(&["note"]), strings(&["sig-of"]), strings(&["Takes:"]));
    assert_eq!(*config.doc_tags.project_tags_of("dartdoc"), expected);
    // Dartdoc reads these names itself.
    assert_rejected("[doc-comments.dartdoc]\nprose-tags = [\"macro\"]\n")?;
    assert_rejected("[doc-comments.dartdoc]\nignore-tags = [\"nodoc\"]\n")?;
    assert_rejected("[doc-comments.dartdoc]\ncode-tags = [\"@note\"]\n")?;
    assert_rejected("[doc-comments.dartdoc]\ncode-tags = [\"{@note}\"]\n")?;
    assert_rejected("[doc-comments.dartdoc]\ncode-tags = [\"two words\"]\n")?;
    Ok(())
}

#[test]
fn the_tags_of_phpdoc_in_the_configuration() -> TestResult {
    let config = load_text(
        "[doc-comments.phpdoc]\nprose-tags = [\"note\"]\ncode-tags = [\"ORM\\\\Column\"]\nignore-tags = [\"Takes:\"]\n",
    )?;
    let expected = ProjectTags::new(strings(&["note"]), strings(&["ORM\\Column"]), strings(&["Takes:"]));
    assert_eq!(*config.doc_tags.project_tags_of("phpdoc"), expected);
    // The format reads these names itself.
    assert_rejected("[doc-comments.phpdoc]\nprose-tags = [\"param\"]\n")?;
    assert_rejected("[doc-comments.phpdoc]\nignore-tags = [\"template\"]\n")?;
    assert_rejected("[doc-comments.phpdoc]\ncode-tags = [\"@note\"]\n")?;
    assert_rejected("[doc-comments.phpdoc]\ncode-tags = [\"{note}\"]\n")?;
    Ok(())
}

#[test]
fn the_tags_of_luacats_in_the_configuration() -> TestResult {
    let config = load_text(
        "[doc-comments.luacats]\nprose-tags = [\"note\"]\ncode-tags = [\"sig.of\"]\nignore-tags = [\"Takes:\"]\n",
    )?;
    let expected = ProjectTags::new(strings(&["note"]), strings(&["sig.of"]), strings(&["Takes:"]));
    assert_eq!(*config.doc_tags.project_tags_of("luacats"), expected);
    // `LuaLS` reads these names itself.
    assert_rejected("[doc-comments.luacats]\nprose-tags = [\"param\"]\n")?;
    assert_rejected("[doc-comments.luacats]\nignore-tags = [\"public\"]\n")?;
    assert_rejected("[doc-comments.luacats]\ncode-tags = [\"@note\"]\n")?;
    assert_rejected("[doc-comments.luacats]\ncode-tags = [\"two words\"]\n")?;
    Ok(())
}

#[test]
fn the_tags_of_kdoc_in_the_configuration() -> TestResult {
    let config = load_text(
        "[doc-comments.kdoc]\nprose-tags = [\"@apiNote\"]\ncode-tags = [\"$sig\"]\nignore-tags = [\"Écrit\"]\n",
    )?;
    let expected = ProjectTags::new(strings(&["apiNote"]), strings(&["$sig"]), strings(&["Écrit"]));
    assert_eq!(*config.doc_tags.project_tags_of("kdoc"), expected);
    // KDoc reads `@PARAM` as `@param`, so the name is a tag of KDoc.
    assert_rejected("[doc-comments.kdoc]\nprose-tags = [\"PARAM\"]\n")?;
    assert_rejected("[doc-comments.kdoc]\ncode-tags = [\"1x\"]\n")?;
    assert_rejected("[doc-comments.kdoc]\ncode-tags = [\"a-b\"]\n")?;
    assert_rejected("[doc-comments.kdoc]\ncode-tags = [\"a.b\"]\n")?;
    Ok(())
}

#[test]
fn the_tags_of_yard_in_the_configuration() -> TestResult {
    let config = load_text(
        "[doc-comments.yard]\nprose-tags = [\"@custom\"]\ncode-tags = [\"@!sig\"]\nignore-tags = [\"yard.note\"]\n",
    )?;
    let expected = ProjectTags::new(strings(&["custom"]), strings(&["sig"]), strings(&["yard.note"]));
    assert_eq!(*config.doc_tags.project_tags_of("yard"), expected);
    assert_eq!(*config.doc_tags.project_tags_of("doxygen"), ProjectTags::default());
    assert_rejected("[doc-comments.yard]\ncode-tags = [\"two words\"]\n")?;
    assert_rejected("[doc-comments.yard]\ncode-tags = [\"bad-tag\"]\n")?;
    assert_rejected("[doc-comments.yard]\ncode-tags = [\"@\"]\n")?;
    assert_rejected("[doc-comments.yard]\nline-tags = [\"x\"]\n")?;
    Ok(())
}

#[test]
fn the_tags_in_the_configuration() -> TestResult {
    let config = load_text("line-tags = [\"@exposed\"]\nparagraph-tags = [\"contract\"]\n")?;
    assert_eq!((config.line_tags, config.paragraph_tags), (strings(&["exposed"]), strings(&["contract"])));
    assert_rejected("line-tags = \"exposed\"\n")?;
    let config = load_text("line-tags = [\"Guide:\"]\nparagraph-tags = [\"cause:\"]\n")?;
    assert_eq!((config.line_tags, config.paragraph_tags), (strings(&["Guide:"]), strings(&["cause:"])));
    for wrong in ["Two words:", "Guide::", ":"] {
        assert_rejected(&format!("line-tags = [\"{wrong}\"]\n"))?;
    }
    Ok(())
}

#[test]
fn the_patterns_are_in_the_configuration() -> TestResult {
    let config = load_text("block-ignores = ['(?s)a.*b']\ntoken-ignores = ['x+']\n")?;
    assert_eq!((config.block_ignores, config.token_ignores), (strings(&["(?s)a.*b"]), strings(&["x+"])));
    for text in
        ["block-ignores = \"a\"\n", "token-ignores = [1]\n", "block-ignores = ['(a']\n", "token-ignores = ['[']\n"]
    {
        assert_rejected(text)?;
    }
    Ok(())
}

#[test]
fn the_diff_algorithm_of_the_configuration_accepts_the_four_names_of_git_and_defaults_to_myers() -> TestResult {
    assert_eq!(load_text("")?.diff_algorithm, DiffAlgorithm::Myers);
    for (name, algorithm) in [
        ("myers", DiffAlgorithm::Myers),
        ("minimal", DiffAlgorithm::Minimal),
        ("patience", DiffAlgorithm::Patience),
        ("histogram", DiffAlgorithm::Histogram),
    ] {
        assert_eq!(load_text(&format!("diff-algorithm = \"{name}\"\n"))?.diff_algorithm, algorithm);
    }
    Ok(())
}

#[test]
fn an_unknown_diff_algorithm_in_the_configuration_fails_with_the_four_names() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join(".tersely.toml");
    fs::write(&path, "diff-algorithm = \"bogus\"\n")?;
    let message = load_config_file(&path, Some(dir.path()), 0).err().map(|err| err.to_string()).unwrap_or_default();
    for name in ["myers", "minimal", "patience", "histogram"] {
        assert!(message.contains(&format!("`{name}`")), "{message}");
    }
    Ok(())
}

#[test]
fn the_flag_of_the_diff_algorithm_wins_over_the_key() -> TestResult {
    let mut config = load_text("diff-algorithm = \"patience\"\n")?;
    CliOverrides::default().apply(&mut config);
    assert_eq!(config.diff_algorithm, DiffAlgorithm::Patience);
    CliOverrides { diff_algorithm: Some(DiffAlgorithm::Histogram), ..CliOverrides::default() }.apply(&mut config);
    assert_eq!(config.diff_algorithm, DiffAlgorithm::Histogram);
    Ok(())
}

fn load_error(text: &str) -> std::result::Result<String, Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join(".tersely.toml");
    fs::write(&path, text)?;
    Ok(load_config_file(&path, Some(dir.path()), 0).err().map(|err| err.to_string()).unwrap_or_default())
}

#[test]
fn a_key_that_turns_rules_off_is_an_error_that_names_its_replacement() -> TestResult {
    for (text, key, replacement) in [
        ("select = [\"modals\"]\n", "select", "`--select RULES`"),
        ("ignore = [\"modals\"]\n", "ignore", "`severity`"),
        ("[per-file-ignores]\n\"*.py\" = [\"modals\"]\n", "per-file-ignores", "`per-file-severity`"),
    ] {
        let message = load_error(text)?;
        assert!(message.contains(&format!("{key} in ")) && message.contains("is removed"), "{message}");
        assert!(message.contains(replacement), "{message}");
    }
    Ok(())
}

#[test]
fn a_severity_is_error_warning_or_suggestion() -> TestResult {
    let config = load_text(
        "[severity]\nmodals = \"suggestion\"\n[per-file-severity]\n\"*.md\" = { ambiguous-sentence-boundary = \"error\" }\n",
    )?;
    assert_eq!(config.severity.get("modals"), Some(&Severity::Suggestion));
    assert_eq!(config.severities("a.md").get("ambiguous-sentence-boundary"), Some(&Severity::Error));
    for severity in ["off", "none", "ignore", "Error", ""] {
        assert_rejected(&format!("[severity]\nmodals = \"{severity}\"\n"))?;
        assert_rejected(&format!("[per-file-severity]\n\"*.md\" = {{ modals = \"{severity}\" }}\n"))?;
    }
    assert_rejected("[per-file-severity]\n\"*.md\" = { NoSuchRule = \"warning\" }\n")?;
    assert_rejected("[per-file-severity]\n\"*.md\" = { suppression = \"suggestion\" }\n")?;
    assert_rejected("[severity]\nsuppression = \"suggestion\"\n")?;
    assert_rejected("[per-file-severity]\n\"*.md\" = [\"modals\"]\n")?;
    Ok(())
}

#[test]
fn per_file_severity_overrides_severity_only_for_the_files_that_its_glob_matches() -> TestResult {
    let config = load_text(
        "[severity]\nmodals = \"error\"\nsemicolon = \"suggestion\"\n[per-file-severity]\n\"*.md\" = { modals = \"suggestion\" }\n",
    )?;
    let in_md = config.severities("docs/a.md");
    assert_eq!(
        (in_md.get("modals"), in_md.get("semicolon")),
        (Some(&Severity::Suggestion), Some(&Severity::Suggestion))
    );
    let in_py = config.severities("a.py");
    assert_eq!((in_py.get("modals"), in_py.get("semicolon")), (Some(&Severity::Error), Some(&Severity::Suggestion)));
    assert!(matches!(in_py, Cow::Borrowed(_)));
    Ok(())
}

#[test]
fn of_two_globs_that_set_one_rule_the_glob_that_the_file_writes_later_wins() -> TestResult {
    let config = load_text(
        "[per-file-severity]\n\"*.md\" = { modals = \"suggestion\" }\n\"docs/*\" = { modals = \"error\", semicolon = \"suggestion\" }\n",
    )?;
    let severities = config.severities("docs/a.md");
    assert_eq!(severities.get("modals"), Some(&Severity::Error));
    assert_eq!(severities.get("semicolon"), Some(&Severity::Suggestion));
    assert_eq!(config.severities("a.md").get("modals"), Some(&Severity::Suggestion));
    let written_backwards = load_text(
        "[per-file-severity]\n\"docs/*\" = { modals = \"error\" }\n\"*.md\" = { modals = \"suggestion\" }\n",
    )?;
    assert_eq!(written_backwards.severities("docs/a.md").get("modals"), Some(&Severity::Suggestion));
    Ok(())
}

#[test]
fn the_globs_of_per_file_severity_match_from_the_folder_of_the_configuration() -> TestResult {
    let dir = tempfile::tempdir()?;
    fs::create_dir(dir.path().join("sub"))?;
    let path = dir.path().join("sub").join(".tersely.toml");
    fs::write(&path, "[per-file-severity]\n\"tests/*\" = { modals = \"suggestion\" }\n")?;
    let config = load_config_file(&path, Some(dir.path()), 0)?;
    assert_eq!(config.severities("sub/tests/a.py").get("modals"), Some(&Severity::Suggestion));
    assert_eq!(config.severities("tests/a.py").get("modals"), None);
    Ok(())
}

#[test]
fn select_is_a_flag_and_no_key_sets_it() -> TestResult {
    let mut config = load_text("")?;
    assert!(config.runs("modals") && config.runs("suppression"));
    CliOverrides { select: strings(&["modals"]), ..CliOverrides::default() }.apply(&mut config);
    assert!(config.runs("modals") && !config.runs("semicolon"));
    assert!(!serde_json::to_string(&config)?.contains("select"));
    Ok(())
}

#[test]
fn a_tag_of_a_format_that_the_format_reads_itself_is_an_error() -> TestResult {
    for text in [
        "[doc-comments.doxygen]\nprose-tags = [\"overload\"]\n",
        "[doc-comments.javadoc]\nignore-tags = [\"param\"]\n",
        "[doc-comments.xmldoc]\ncode-tags = [\"summary\"]\n",
        "[doc-comments.docc]\nprose-tags = [\"Returns\"]\n",
        "[doc-comments.jsdoc]\nprose-tags = [\"@param\"]\n",
        "[doc-comments.typedoc]\nignore-tags = [\"remarks\"]\n",
        "[doc-comments.yard]\nprose-tags = [\"@!method\"]\n",
        "[doc-formats]\npython = \"google\"\n[doc-comments.docstring]\nprose-tags = [\"Returns:\"]\n",
        "[doc-formats]\npython = \"mkdocstrings-google\"\n[doc-comments.docstring]\nprose-tags = [\"Type params:\"]\n",
        "[doc-comments.rustdoc]\nprose-tags = [\"two words\"]\n",
    ] {
        assert_rejected(text)?;
    }
    // The configuration retains a label and a name that the format leaves as text.
    // The style decides what napoleon reads.
    let config = load_text(concat!(
        "[doc-formats]\npython = \"numpy\"\n",
        "[doc-comments.docstring]\nprose-tags = [\"Returns:\", \"@contract\"]\n",
        "[doc-comments.doxygen]\nprose-tags = [\"Takes:\", \"errors\"]\n",
    ))?;
    assert_eq!(config.layer_tags["docstring"].prose, strings(&["Returns:", "contract"]));
    assert_eq!(
        *config.doc_tags.project_tags_of("doxygen"),
        ProjectTags::new(strings(&["Takes:", "errors"]), Vec::new(), Vec::new())
    );
    Ok(())
}

#[test]
fn a_project_without_formats_reads_no_doc_format() {
    assert_eq!(Config::default().doc_formats, DocFormatByLanguage::default());
}

#[test]
fn a_format_of_an_extended_configuration_stays_beside_the_formats_of_the_child() -> TestResult {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("base.toml"), "[doc-formats]\ncpp = \"doxygen\"\npython = \"numpy\"\n")?;
    fs::write(dir.path().join(CONFIG_FILE), "extend = \"base.toml\"\n[doc-formats]\npython = \"sphinx\"\n")?;
    let config = load_config_file(&dir.path().join(CONFIG_FILE), Some(dir.path()), 0)?;
    let expected = DocFormatByLanguage::of(&[("cpp", "doxygen"), ("python", "sphinx")]);
    assert_eq!(config.doc_formats, expected);
    Ok(())
}

#[test]
fn a_project_declares_the_default_role_of_its_reader_of_restructuredtext_with_the_name_of_a_role() -> TestResult {
    assert_eq!(Config::default().rst_default_role, None);
    for role in ["code", "emphasis", "autolink", "py:obj", "kbd", "ref", "issue", "py:nonesuch"] {
        let config = load_text(&format!("[rst]\ndefault-role = \"{role}\"\n"))?;
        assert_eq!(config.rst_default_role.as_deref(), Some(role));
        assert_eq!(config.parse_settings().rst_default_role, Some(role));
    }
    for text in [
        "[rst]\ndefault-role = \"two words\"\n",
        "[rst]\ndefault-role = \":code:\"\n",
        "[rst]\ndefault-role = 1\n",
        "[rst]\ndefault-roles = \"code\"\n",
    ] {
        assert_rejected(text)?;
    }
    Ok(())
}

fn load_extended(base: &str, child: &str) -> std::result::Result<Config, Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("base.toml"), base)?;
    fs::write(dir.path().join(CONFIG_FILE), format!("extend = \"base.toml\"\n{child}"))?;
    Ok(load_config_file(&dir.path().join(CONFIG_FILE), Some(dir.path()), 0)?)
}

#[test]
fn a_child_replaces_only_the_lists_of_doc_comments_that_it_sets() -> TestResult {
    let base = "[doc-comments.doxygen]\nprose-tags = [\"errors\"]\ncode-tags = [\"true\"]\n";
    let child =
        "[doc-comments.doxygen]\nprose-tags = [\"contract\"]\n[doc-comments.docstring]\nprose-tags = [\"Holds:\"]\n";
    let config = load_extended(base, child)?;
    assert_eq!(
        *config.doc_tags.project_tags_of("doxygen"),
        ProjectTags::new(strings(&["contract"]), strings(&["true"]), Vec::new())
    );
    assert_eq!(config.layer_tags["docstring"].prose, strings(&["Holds:"]));
    let config = load_extended(base, "[doc-comments.docstring]\nprose-tags = [\"Holds:\"]\n")?;
    assert_eq!(
        *config.doc_tags.project_tags_of("doxygen"),
        ProjectTags::new(strings(&["errors"]), strings(&["true"]), Vec::new())
    );
    Ok(())
}

#[test]
fn a_child_sets_the_severity_of_each_rule_that_it_names_and_retains_the_others() -> TestResult {
    let config = load_extended("[severity]\nmodals = \"warning\"\n", "[severity]\npassive-voice = \"warning\"\n")?;
    assert_eq!(config.severity.get("modals"), Some(&Severity::Warning));
    assert_eq!(config.severity.get("passive-voice"), Some(&Severity::Warning));
    Ok(())
}

#[test]
fn a_child_replaces_a_table_of_globs_and_adds_to_it_with_extend() -> TestResult {
    let base = "[associations]\n\"*.inc\" = \"cpp\"\n[per-file-severity]\n\"*.md\" = { modals = \"error\" }\n";
    let replaced =
        load_extended(base, "[associations]\n\"*.ko\" = \"markdown\"\n[per-file-severity]\n\"*.rs\" = {}\n")?;
    assert_eq!(replaced.associations.0, [("*.ko".to_string(), "markdown".to_string())]);
    assert_eq!(replaced.per_file_severity.0.len(), 1);
    let child =
        "[extend-associations]\n\"*.inc\" = \"c\"\n[extend-per-file-severity]\n\"*.md\" = { modals = \"warning\" }\n";
    let added = load_extended(base, child)?;
    // The first glob of `associations` that matches decides, so an added glob is first.
    let kinds: Vec<&str> = added.associations.0.iter().map(|(_, kind)| kind.as_str()).collect();
    assert_eq!(kinds, ["c", "cpp"]);
    // The later glob of `per-file-severity` wins, so an added glob is last.
    assert_eq!(added.severities("a.md").get("modals"), Some(&Severity::Warning));
    Ok(())
}

#[test]
fn associations_accepts_known_language_ids_and_rejects_unknown_ids() -> TestResult {
    let config = load_text("[associations]\n\"*.md.ko\" = \"markdown\"\n\"*.inc\" = \"cpp\"\n")?;
    assert_eq!(
        config.associations.0,
        [("*.md.ko".to_string(), "markdown".to_string()), ("*.inc".to_string(), "cpp".to_string())]
    );
    for bad in [
        "[associations]\n\"*.md.ko\" = \"md\"\n",
        "[associations]\n\"*.py.ko\" = \"py\"\n",
        "[associations]\n\"*.inc\" = \"c++\"\n",
        "[extend-associations]\n\"*.foo\" = \"matlab\"\n",
    ] {
        let message = load_error(bad)?;
        assert!(message.contains(CONFIG_FILE), "{message}");
        assert!(message.contains("\"*."), "{message}");
    }
    assert_rejected("[associations]\n\"\" = \"cpp\"\n")?;
    Ok(())
}

#[test]
fn the_default_role_comes_from_a_pyproject_table_and_the_child_of_an_extended_file_wins() -> TestResult {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join(PYPROJECT_FILE), "[tool.tersely.rst]\ndefault-role = \"code\"\n")?;
    let config = load_config_file(&dir.path().join(PYPROJECT_FILE), Some(dir.path()), 0)?;
    assert_eq!(config.rst_default_role.as_deref(), Some("code"));
    fs::write(dir.path().join("base.toml"), "[rst]\ndefault-role = \"autolink\"\n")?;
    fs::write(dir.path().join(CONFIG_FILE), "extend = \"base.toml\"\n")?;
    let config = load_config_file(&dir.path().join(CONFIG_FILE), Some(dir.path()), 0)?;
    assert_eq!(config.rst_default_role.as_deref(), Some("autolink"));
    fs::write(dir.path().join(CONFIG_FILE), "extend = \"base.toml\"\n[rst]\ndefault-role = \"code\"\n")?;
    let config = load_config_file(&dir.path().join(CONFIG_FILE), Some(dir.path()), 0)?;
    assert_eq!(config.rst_default_role.as_deref(), Some("code"));
    Ok(())
}

#[test]
fn an_extend_chain_allows_ten_files_and_rejects_eleven() -> TestResult {
    let load_chain = |count: usize| -> std::result::Result<Config, Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        for index in 0..count {
            let name = format!("c{index}.toml");
            let body = if index + 1 < count { format!("extend = \"c{}.toml\"\n", index + 1) } else { String::new() };
            fs::write(dir.path().join(&name), body)?;
        }
        Ok(load_config_file(&dir.path().join("c0.toml"), Some(dir.path()), 0)?)
    };
    load_chain(10)?;
    let message = load_chain(11).err().map(|err| err.to_string()).unwrap_or_default();
    assert!(message.contains("chains more than 10 files"), "{message}");
    Ok(())
}

#[test]
fn a_config_builds_its_tags_and_patterns_once() {
    let config =
        Config { line_tags: vec!["Guide:".to_string()], block_ignores: vec!["a+".to_string()], ..Config::default() };
    let (first, second) = (config.parse_settings(), config.parse_settings());
    assert!(std::ptr::eq(first.tags, second.tags));
    assert!(std::ptr::eq(first.block_ignores, second.block_ignores));
    assert_eq!(first.block_ignores.len(), 1);
    assert!(first.token_ignores.is_empty());
    assert_eq!(
        config,
        Config { line_tags: vec!["Guide:".to_string()], block_ignores: vec!["a+".to_string()], ..Config::default() }
    );
}

#[test]
fn custom_doc_formats_validate_inherit_and_serialize() -> TestResult {
    let config = load_text(
        "[doc-formats]\nshellscript = { markers = [\"##\", \"#=:\"], prose-tags = [\"@param\", \"Returns:\"], ignore-tags = [\"Guide:\"] }\ncpp = { markers = [\"//:\", \"/*:\"] }\n",
    )?;
    let expected_formats = DocFormatByLanguage::default()
        .with_custom_format("shellscript", &["##", "#=:"], &["param", "Returns:"], &["Guide:"])
        .with_custom_format("cpp", &["//:", "/*:"], &[], &[]);
    assert_eq!(config.doc_formats, expected_formats);

    let serialized = serde_json::to_value(&config.doc_formats)?;
    assert_eq!(serialized["shellscript"]["markers"], serde_json::json!(["##", "#=:"]));
    assert_eq!(serialized["shellscript"]["prose-tags"], serde_json::json!(["param", "Returns:"]));
    assert_eq!(serialized["shellscript"]["ignore-tags"], serde_json::json!(["Guide:"]));
    assert_eq!(serialized["cpp"]["markers"], serde_json::json!(["//:", "/*:"]));
    assert!(serialized["cpp"].get("prose-tags").is_none());

    // `extend` replaces the entry of each language that the child names, rather than merging the marker lists.
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("base.toml"),
        "[doc-formats]\ncpp = { markers = [\"//:\"] }\nshellscript = { markers = [\"##\"] }\n",
    )?;
    fs::write(dir.path().join(CONFIG_FILE), "extend = \"base.toml\"\n[doc-formats]\ncpp = \"doxygen\"\n")?;
    let child_config = load_config_file(&dir.path().join(CONFIG_FILE), Some(dir.path()), 0)?;
    assert_eq!(
        child_config.doc_formats,
        DocFormatByLanguage::of(&[("cpp", "doxygen")]).with_custom_format("shellscript", &["##"], &[], &[])
    );

    let assert_error_contains = |toml_text: &str, expected_substring: &str| -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(CONFIG_FILE);
        fs::write(&path, toml_text)?;
        let message = load_config_file(&path, Some(dir.path()), 0)
            .err()
            .ok_or_else(|| format!("expected rejection for {toml_text:?}"))?
            .to_string();
        assert!(message.contains(expected_substring), "expected {expected_substring:?} in error message: {message}");
        Ok(())
    };

    assert_error_contains("[doc-formats]\ncpp = { markers = [] }\n", "is empty")?;
    assert_error_contains("[doc-formats]\ncpp = { markers = [\"//:\", \"//:\"] }\n", "duplicate marker")?;
    assert_error_contains("[doc-formats]\ncpp = { markers = [\"// \"] }\n", "whitespace or control character")?;
    assert_error_contains("[doc-formats]\ncpp = { markers = [\"//\\t\"] }\n", "whitespace or control character")?;
    assert_error_contains("[doc-formats]\ncpp = { markers = [\"//\"] }\n", "extend one of")?;
    assert_error_contains("[doc-formats]\ncpp = { markers = [\"#:\"] }\n", "extend one of")?;
    assert_error_contains("[doc-formats]\ncpp = { markers = [\"/**/\"] }\n", "cannot contain its closer")?;
    assert_error_contains("[doc-formats]\ncpp = { format = \"doxygen\", markers = [\"//:\"] }\n", "unknown field")?;
    assert_error_contains(
        "[doc-formats]\ncpp = { markers = [\"//:\"], prose-tags = [\"two words\"] }\n",
        "invalid tag",
    )?;
    assert_error_contains("[doc-formats]\nmarkdown = { markers = [\"<!--:\"] }\n", "unknown field")?;
    assert_error_contains("[doc-formats]\nshellscript = \"doxygen\"\n", "has no built-in doc format")?;
    assert_error_contains("[doc-formats]\nphp = { markers = [\"#[\"] }\n", "attribute")?;
    assert_error_contains("[doc-formats]\nruby = { markers = [\"=begin:\"] }\n", "=begin")?;
    assert_error_contains("[doc-formats]\nlua = { markers = [\"--[=[:\"] }\n", "long bracket")?;
    assert_error_contains("[doc-formats]\ncmake = { markers = [\"#[=[:\"] }\n", "bracket comments")?;
    assert_error_contains("[doc-formats]\njulia = { markers = [\"#=\"] }\n", "extend one of")?;
    assert_error_contains("[doc-formats]\nlua = { markers = [\"--[[\"] }\n", "extend one of")?;
    assert_error_contains("[doc-formats]\ncmake = { markers = [\"#[[\"] }\n", "extend one of")?;
    Ok(())
}

#[test]
fn an_invalid_tag_of_a_custom_doc_format_reports_its_file_its_position_and_its_list() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join(CONFIG_FILE);
    for list_key in ["prose-tags", "ignore-tags"] {
        let entry = format!("cpp = {{ markers = [\"//:\"], {list_key} = [\"a b\"] }}");
        fs::write(&path, format!("[doc-formats]\n{entry}\n"))?;
        let message = load_config_file(&path, Some(dir.path()), 0).err().ok_or("expected a rejection")?.to_string();
        let expected_message = format!(
            "{} is not a valid configuration: TOML parse error at line 2, column 7\n  |\n2 | {entry}\n  |       {}\n\
             invalid tag \"a b\" in doc-formats.cpp.{list_key}: write a name such as \"@contract\", or a label such as \
             \"Takes:\"\n",
            path.display(),
            "^".repeat(entry.len() - "cpp = ".len()),
        );
        assert_eq!(message, expected_message);
    }
    Ok(())
}

#[test]
fn the_tags_of_a_custom_doc_format_lose_their_markers() -> TestResult {
    let config = load_text(
        "[doc-formats]\ncpp = { markers = [\"//:\"], prose-tags = [\"@a\", \"\\\\b\"], ignore-tags = [\"\\\\c\", \"d\"] }\n",
    )?;
    assert_eq!(
        config.doc_formats,
        DocFormatByLanguage::default().with_custom_format("cpp", &["//:"], &["a", "b"], &["c", "d"])
    );
    Ok(())
}
