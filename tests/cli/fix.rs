// SPDX-License-Identifier: MIT
//! Tests comment, docstring, and Markdown autofixes via `--fix`, `--unsafe-fixes`, and `--fix-dry-run`.

use std::collections::BTreeMap;
use std::fs;

use crate::common::{CliRun, TestResult, git_init, parse_findings, run_check, run_check_stdin, write_files};

fn run_fixed(
    files: &[(&str, &str)],
    args: &[&str],
    stdin: Option<&str>,
) -> TestResult<(CliRun, BTreeMap<String, String>)> {
    let tmp = tempfile::tempdir()?;
    git_init(tmp.path())?;
    write_files(tmp.path(), files)?;
    let proc = match stdin {
        Some(input) => run_check_stdin(tmp.path(), args, input)?,
        None => run_check(tmp.path(), args)?,
    };
    let mut after = BTreeMap::new();
    for (name, _) in files {
        after.insert((*name).to_string(), fs::read_to_string(tmp.path().join(name))?);
    }
    Ok((proc, after))
}

#[test]
fn fix_edits_the_bytes_of_the_finding_after_a_lone_carriage_return() -> TestResult {
    let before = "int a;\rint b;\n// The cache holds one entry. It works.\n// Next one.\n";
    let expected = "int a;\rint b;\n// The cache holds one entry.\n// It works.\n// Next one.\n";
    let (_, after) = run_fixed(&[("a.cpp", before)], &["--fix"], None)?;
    assert_eq!(after["a.cpp"], expected);
    Ok(())
}

#[test]
fn fix_edits_the_bytes_of_the_finding_in_markdown_after_a_lone_carriage_return() -> TestResult {
    let before = "First line\rsecond part.\n\nThis holds one entry. It works.\n";
    let expected = "First line\rsecond part.\n\nThis holds one entry.\nIt works.\n";
    let (_, after) = run_fixed(&[("a.md", before)], &["--fix"], None)?;
    assert_eq!(after["a.md"], expected);
    Ok(())
}

#[test]
fn fix_reflows_comments_and_docstrings_and_reports_remaining() -> TestResult {
    let before = concat!(
        "def f():\n",
        "    \"\"\"The cache holds\n",
        "    one entry. It is small.\"\"\"\n",
        "    return 1\n",
        "\n",
        "\n",
        "# - An item\n",
        "# that continues. This may be.\n",
    );
    let expected = concat!(
        "def f():\n",
        "    \"\"\"The cache holds one entry.\n",
        "    It is small.\"\"\"\n",
        "    return 1\n",
        "\n",
        "\n",
        "# - An item that continues.\n",
        "#   This may be.\n",
    );
    let (proc, after) = run_fixed(&[("a.py", before)], &["--fix"], None)?;
    assert_eq!(after["a.py"], expected);
    assert_eq!(parse_findings(&proc.stdout)?.into_iter().map(|f| f.rule).collect::<Vec<_>>(), ["Modals"]);
    assert_eq!(proc.code, 1);
    assert!(proc.stderr.contains("--fix changed 1 file"), "{}", proc.stderr);

    let (again, _) = run_fixed(&[("a.py", expected)], &["--fix"], None)?;
    assert!(again.stderr.contains("--fix changed 0 files"), "{}", again.stderr);
    Ok(())
}

#[test]
fn fix_skips_paragraph_without_stop_and_joins_once_stop_added() -> TestResult {
    let commands = "Usage:\n  python3 run.py --reps 2\n  python3 run.py --reps 1\n";
    let a_py = format!("\"\"\"Runs one family.\n\n{commands}\"\"\"\n");
    let b_py = "# Runs one family.\n#\n# python3 run.py --reps 2\n# python3 run.py --reps 1\nx = 1\n";
    let files = [("a.py", a_py.as_str()), ("b.py", b_py)];
    let (proc, after) = run_fixed(&files, &["--fix"], None)?;
    assert_eq!(after["a.py"], a_py);
    assert_eq!(after["b.py"], b_py);
    let found: Vec<_> = parse_findings(&proc.stdout)?.into_iter().map(|f| (f.path, f.line, f.rule)).collect();
    assert_eq!(
        found,
        [("a.py".to_string(), 5, "Sentence".to_string()), ("b.py".to_string(), 4, "Sentence".to_string())]
    );
    assert!(proc.stdout.contains("`::` in a docstring"), "{}", proc.stdout);

    let ended = a_py.replace("--reps 1\n", "--reps 1.\n");
    let (_, fixed_ended) = run_fixed(&[("a.py", &ended)], &["--fix"], None)?;
    assert!(
        fixed_ended["a.py"].contains("python3 run.py --reps 2 python3 run.py --reps 1."),
        "{}",
        fixed_ended["a.py"]
    );
    Ok(())
}

#[test]
fn fix_reflows_blocks_with_any_marker_run_length() -> TestResult {
    let cases = [
        ("a.py", "##", "x = 1\n"),
        ("b.sh", "###", "x=1\n"),
        ("a.c", "////", "int x;\n"),
        ("a.lua", "----", "local x = 1\n"),
        ("a.tex", "%%", "x\n"),
    ];
    let inputs: Vec<(String, String, String)> = cases
        .iter()
        .map(|(name, marker, tail)| {
            let content = format!(
                "{marker} The parser reads each line of the file\n{marker} and it keeps the order of the rows.\n{tail}"
            );
            let expected =
                format!("{marker} The parser reads each line of the file and it keeps the order of the rows.\n{tail}");
            ((*name).to_string(), content, expected)
        })
        .collect();
    let refs: Vec<(&str, &str)> = inputs.iter().map(|(n, c, _)| (n.as_str(), c.as_str())).collect();
    let (proc, after) = run_fixed(&refs, &["--fix"], None)?;
    for (name, _, expected) in &inputs {
        assert_eq!(&after[name], expected, "{name}");
    }
    assert!(!proc.stdout.contains("LineBreak"), "{}", proc.stdout);
    Ok(())
}

#[test]
fn fix_reflows_docstring_styles_and_preserves_markup() -> TestResult {
    let one = "The request of the user, which the client reads once.";
    let cut = |pad: &str| format!("The request of the user, which the client\n{pad}reads once.");
    let styles = [
        (
            "sphinx",
            format!(
                ":param url: {}\n:param mode:\n    {}\n\n.. versionchanged:: 8.0\n    {}\n\nWindows (roaming):\n    {}\n",
                cut("    "),
                cut("    "),
                cut("    "),
                cut("    ")
            ),
            vec![":param url:", ":param mode:", ".. versionchanged:: 8.0", "Windows (roaming):"],
        ),
        (
            "google",
            format!(
                "Args:\n    url (str): {}\n    mode:\n        {}\n\n.. versionchanged:: 8.0\n    {}\n\nUsage:\n    {}\n",
                cut("        "),
                cut("        "),
                cut("    "),
                cut("    ")
            ),
            vec!["Args:", "url (str):", "mode:", ".. versionchanged:: 8.0", "Usage:"],
        ),
        (
            "numpy",
            format!(
                "Parameters\n----------\nurl : str\n    {}\n\n.. versionchanged:: 8.0\n    {}\n\nWindows (roaming):\n    {}\n",
                cut("    "),
                cut("    "),
                cut("    ")
            ),
            vec!["Parameters", "----------", "url : str", ".. versionchanged:: 8.0", "Windows (roaming):"],
        ),
    ];
    for (style, body, markup) in styles {
        let lines: Vec<String> =
            body.lines().map(|l| if l.is_empty() { String::new() } else { format!("    {l}") }).collect();
        let source = format!("def f(url):\n    \"\"\"Send it.\n\n{}\n    \"\"\"\n", lines.join("\n"));
        let cfg = format!("[tool.tersely]\ndocstring-style = \"{style}\"\n");
        let files = [("a.py", source.as_str()), ("pyproject.toml", cfg.as_str())];
        let (before, _) = run_fixed(&files, &["--select", "LineBreak"], None)?;
        assert!(before.stdout.matches("[LineBreak]").count() >= 3, "{style}: {}", before.stdout);
        let (proc, after) = run_fixed(&files, &["--fix", "--select", "LineBreak"], None)?;
        assert!(!proc.stdout.contains("[LineBreak]"), "{style}: {}", proc.stdout);
        let fixed_py = &after["a.py"];
        assert_eq!(fixed_py.matches(one).count(), source.matches("reads once.").count(), "{style}");
        let kept_after: Vec<_> = fixed_py.lines().map(str::trim).filter(|l| markup.contains(l)).collect();
        let kept_before: Vec<_> = source.lines().map(str::trim).filter(|l| markup.contains(l)).collect();
        assert_eq!(kept_after, kept_before, "{style}");
    }
    Ok(())
}

#[test]
fn fix_reflows_tag_paragraphs_and_keeps_heads_across_languages() -> TestResult {
    let java_in = concat!(
        "class A {\n",
        "    /**\n",
        "     * Sends a request.\n",
        "     *\n",
        "     * @param mode The mode of the request, which the client\n",
        "     *   reads once. It stays short.\n",
        "     */\n",
        "    void send(int mode) {}\n",
        "}\n",
    );
    let ts_in = concat!(
        "/**\n",
        " * @param {string} [mode=\"fast\"] - The mode of the request, which the client\n",
        " *   reads once.\n",
        " * @param {{id: number,\n",
        " *   name: string}} user - The user of the request, which the client\n",
        " *   reads once.\n",
        " */\n",
    );
    let py_in = concat!(
        "def f(mode):\n",
        "    \"\"\"Sends it.\n",
        "\n",
        "    @param mode The mode of the request, which the client\n",
        "      reads once.\n",
        "    \"\"\"\n",
    );
    let c_in = "/* A block comment of one sentence\n   that goes over two lines. */\nint x;\n";
    let files = [
        ("H.java", java_in),
        ("a.ts", ts_in),
        ("b.py", py_in),
        ("c.c", c_in),
        ("pyproject.toml", "[tool.tersely]\nparagraph-tags = [\"param\"]\n"),
    ];
    let (proc, after) = run_fixed(&files, &["--fix"], None)?;
    assert_eq!(
        after["H.java"],
        concat!(
            "class A {\n",
            "    /**\n",
            "     * Sends a request.\n",
            "     *\n",
            "     * @param mode The mode of the request, which the client reads once.\n",
            "     *   It stays short.\n",
            "     */\n",
            "    void send(int mode) {}\n",
            "}\n",
        )
    );
    assert_eq!(
        after["a.ts"],
        concat!(
            "/**\n",
            " * @param {string} [mode=\"fast\"] - The mode of the request, which the client reads once.\n",
            " * @param {{id: number,\n",
            " *   name: string}} user - The user of the request, which the client reads once.\n",
            " */\n",
        )
    );
    assert_eq!(
        after["b.py"],
        concat!(
            "def f(mode):\n",
            "    \"\"\"Sends it.\n",
            "\n",
            "    @param mode The mode of the request, which the client reads once.\n",
            "    \"\"\"\n",
        )
    );
    assert_eq!(after["c.c"], "/* A block comment of one sentence that goes over two lines. */\nint x;\n");
    assert!(!proc.stdout.contains("LineBreak"), "{}", proc.stdout);
    Ok(())
}

#[test]
fn fix_keeps_ignored_text_directives_and_supports_dry_run_and_unsafe_terms() -> TestResult {
    let skip_cfg = "token-ignores = ['\\bMathOpt\\b', '\\bHiGHS\\b', '\\bQt\\b']\nblock-ignores = ['solves it']\n";
    let skip_cpp = concat!(
        "// The example builds the model on the MathOpt backend and solves it with HiGHS and Qt, then it\n",
        "// prints the plan.\n",
        "int x;\n",
        "// The plan names\n",
        "// MathOpt once.\n",
        "int y;\n",
    );
    let (_, skip_after) = run_fixed(&[(".tersely.toml", skip_cfg), ("a.cpp", skip_cpp)], &["--fix"], None)?;
    assert_eq!(
        skip_after["a.cpp"],
        concat!(
            "// The example builds the model on the MathOpt backend and solves it with HiGHS and Qt, then it prints the plan.\n",
            "int x;\n",
            "// The plan names MathOpt once.\n",
            "int y;\n",
        )
    );

    let directive_py = "x = 1  # noqa: E501 the line\ny = 2\n# NOLINTNEXTLINE(rule): the macro\n# is needed.\n";
    let (_, dir_after) = run_fixed(&[("b.py", directive_py)], &["--fix"], None)?;
    assert_eq!(dir_after["b.py"], directive_py);

    let dry_py = "x = 1\n# The cache holds\n# one entry.\n";
    let (dry, dry_after) = run_fixed(&[("a.py", dry_py)], &["--fix-dry-run"], None)?;
    assert_eq!(dry_after["a.py"], dry_py);
    assert_eq!(dry.code, 1);
    assert!(
        dry.stdout.contains("-# The cache holds\n-# one entry.\n+# The cache holds one entry.\n"),
        "{}",
        dry.stdout
    );
    let (dry_clean, _) = run_fixed(&[("a.py", "x = 1\n# The cache holds one entry.\n")], &["--fix-dry-run"], None)?;
    assert_eq!(dry_clean.code, 0);

    let term_files = [
        (".tersely.toml", "[terms]\nrow = [\"record\"]\n"),
        ("a.py", "x = 1\n# Each record holds one value.\n"),
        ("a.md", "Record each value in a record.\n"),
    ];
    let (_, safe) = run_fixed(&term_files, &["--fix"], None)?;
    assert_eq!(safe["a.py"], term_files[1].1);
    assert_eq!(safe["a.md"], term_files[2].1);
    let (unsafe_proc, unsafe_after) = run_fixed(&term_files, &["--fix", "--unsafe-fixes"], None)?;
    assert_eq!(unsafe_after["a.py"], "x = 1\n# Each row holds one value.\n");
    assert_eq!(unsafe_after["a.md"], "Row each value in a row.\n");
    assert_eq!(parse_findings(&unsafe_proc.stdout)?, Vec::new());
    Ok(())
}

#[test]
fn fix_splits_markdown_sentences_preserving_lists_quotes_and_crlf() -> TestResult {
    let long = format!("Then a sentence that runs past the width of a line of code{}.", " and on".repeat(12));
    let before_lines = [
        format!("Read the file. {long}"),
        String::new(),
        "- Read the file. **Parse** it.".to_string(),
        "10. Read the file. Parse it.".to_string(),
        String::new(),
        "> Read the file. Parse it.".to_string(),
        "> - Read the file. Parse it.".to_string(),
        String::new(),
        "Read the file. - this dash stays.".to_string(),
    ];
    let after_lines = [
        "Read the file.".to_string(),
        long,
        String::new(),
        "- Read the file.".to_string(),
        "  **Parse** it.".to_string(),
        "10. Read the file.".to_string(),
        "    Parse it.".to_string(),
        String::new(),
        "> Read the file.".to_string(),
        "> Parse it.".to_string(),
        "> - Read the file.".to_string(),
        ">   Parse it.".to_string(),
        String::new(),
        "Read the file. - this dash stays.".to_string(),
    ];
    let before = format!("{}\r\n", before_lines.join("\r\n"));
    let expected = format!("{}\r\n", after_lines.join("\r\n"));
    let (proc, after) = run_fixed(&[("a.md", &before)], &["--fix"], None)?;
    assert_eq!(after["a.md"], expected);
    let remaining: Vec<_> = parse_findings(&proc.stdout)?.into_iter().map(|f| (f.line, f.rule)).collect();
    assert_eq!(remaining, [(2, "SentenceLength".to_string()), (after_lines.len(), "OneSentencePerLine".to_string())]);
    Ok(())
}

#[test]
fn fix_markdown_code_autolinks_reflow_directives_crlf_and_stdin() -> TestResult {
    let code_before = [
        ("a.md", "One is here. `Two`\nis there.\n"),
        ("b.md", "One is here. ``a ` b``\nis there.\n"),
        ("c.md", "One is here.\n<https://example.com/a>\nis there.\n"),
    ];
    let (code_proc, code_after) = run_fixed(&code_before, &["--fix", "--select", "OneSentencePerLine"], None)?;
    assert_eq!(code_proc.code, 0, "{}", code_proc.stderr);
    assert_eq!(code_after["a.md"], "One is here.\n`Two`\nis there.\n");
    assert_eq!(code_after["b.md"], "One is here.\n``a ` b``\nis there.\n");
    assert_eq!(code_after["c.md"], code_before[2].1);

    let reflow_before = concat!(
        "One sentence breaks\nhere. Two is here.\n\n- An item that breaks\n  here.\n\n",
        "> A quote that\n> breaks here.\n\nA hard break ends here  \nand goes on.\n\n",
        "A list of commands\nwithout a stop\n\nIt ends here. - this dash stays on the line.\n\n",
        "- [ ] A task that\n      breaks here. A second sentence.\n",
    );
    let reflow_after = concat!(
        "One sentence breaks here.\nTwo is here.\n\n- An item that breaks here.\n\n",
        "> A quote that breaks here.\n\nA hard break ends here  \nand goes on.\n\n",
        "A list of commands\nwithout a stop\n\nIt ends here. - this dash stays on the line.\n\n",
        "- [ ] A task that breaks here.\n      A second sentence.\n",
    );
    let (_, fixed_md) = run_fixed(&[("a.md", reflow_before)], &["--fix"], None)?;
    assert_eq!(fixed_md["a.md"], reflow_after);

    let quote = "> One is here. Two breaks\n> here.\n";
    for (rule, kept) in [
        ("OneSentencePerLine", "> One is here. Two breaks here.\n"),
        ("LineBreak", "> One is here.\n> Two breaks\n> here.\n"),
    ] {
        let wrap = format!("<!-- tersely: off[{rule}] the quote shows the old text -->\n");
        let full = format!("{wrap}{quote}<!-- tersely: on -->\n");
        let expected = format!("{wrap}{kept}<!-- tersely: on -->\n");
        let (_, q_after) = run_fixed(&[("a.md", &full)], &["--fix"], None)?;
        assert_eq!(q_after["a.md"], expected, "{rule}");
    }

    let line = format!("Each word here {}to the end.", "fills the line ".repeat(6));
    let width_files = [("a.md", format!("{line}\n")), (".tersely.toml", "markdown-line-length = 40\n".to_string())];
    let width_refs = [("a.md", width_files[0].1.as_str()), (".tersely.toml", width_files[1].1.as_str())];
    let (w_proc, w_after) = run_fixed(&width_refs, &["--fix"], None)?;
    assert!(w_after["a.md"].lines().all(|row| row.len() <= 40), "{}", w_after["a.md"]);
    assert_eq!(w_after["a.md"].split_whitespace().collect::<Vec<_>>(), line.split_whitespace().collect::<Vec<_>>());
    assert!(!w_proc.stdout.contains("LineLength"), "{}", w_proc.stdout);
    let (w_check, _) = run_fixed(&width_refs, &[], None)?;
    assert!(w_check.stdout.contains("[LineLength]"), "{}", w_check.stdout);
    Ok(())
}

#[test]
fn fix_trailing_directive_ignore_one_sentence_per_line_crlf_stdin_and_flag_errors() -> TestResult {
    let directive = "<!-- tersely: ignore[Modals] the line quotes a style guide -->";
    let text = format!(
        "A sentence that wraps {directive}\nacross two lines.\n\nYou should restart it. Then go. {directive}\n\nYou should restart the server now, and each word here fills the line. {directive}\n"
    );
    let (d_proc, d_after) =
        run_fixed(&[("a.md", &text), (".tersely.toml", "markdown-line-length = 40\n")], &["--fix"], None)?;
    assert_eq!(d_after["a.md"], text);
    let d_items = parse_findings(&d_proc.stdout)?;
    assert_eq!(d_items.iter().filter(|f| f.rule == "LineBreak").map(|f| f.line).collect::<Vec<_>>(), [1]);
    assert_eq!(d_items.iter().filter(|f| f.rule == "LineLength").map(|f| f.line).collect::<Vec<_>>(), [6]);
    assert!(!d_proc.stdout.contains("[Modals]"), "{}", d_proc.stdout);

    for (name, before, after) in [
        ("a.py", "x = 1\n# One is here. Two breaks\n# here.\n", "x = 1\n# One is here. Two breaks here.\n"),
        ("a.md", "One is here. Two breaks\nhere.\n", "One is here. Two breaks here.\n"),
    ] {
        let (_, fixed) = run_fixed(&[(name, before)], &["--fix", "--select", "LineBreak"], None)?;
        assert_eq!(fixed[name], after, "{name}");
    }

    let (_, crlf_after) = run_fixed(&[("a.py", "x = 1\r\n# The cache holds\r\n# one entry.\r\n")], &["--fix"], None)?;
    assert_eq!(crlf_after["a.py"], "x = 1\r\n# The cache holds one entry.\r\n");

    let (stdin_proc, _) = run_fixed(
        &[],
        &["--fix", "--stdin-filename", "a.py", "-"],
        Some("x = 1\n# The cache holds\n# one entry. This may be.\n"),
    )?;
    assert_eq!(stdin_proc.stdout, "x = 1\n# The cache holds one entry.\n# This may be.\n");
    assert!(stdin_proc.stderr.contains("[Modals]"), "{}", stdin_proc.stderr);

    let (unsafe_only, _) = run_fixed(&[("a.py", "x = 1\n")], &["--unsafe-fixes"], None)?;
    assert_eq!(unsafe_only.code, 2);
    Ok(())
}
