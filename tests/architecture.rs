// SPDX-License-Identifier: MIT
//! Enforces the nine-layer dependency DAG and per-rule module layout.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

const LAYERS: &[(&str, usize)] = &[
    ("diagnostic", 0),
    ("error", 1),
    ("assets", 2),
    ("diff", 2),
    ("git", 2),
    ("paths", 2),
    ("util", 2),
    ("prose", 3),
    ("rules", 4),
    ("baseline", 5),
    ("config", 5),
    ("suppress", 5),
    ("changes", 6),
    ("commit_msg", 6),
    ("deletions", 6),
    ("discovery", 6),
    ("engine", 6),
    ("structure", 6),
    ("fix", 7),
    ("cli", 8),
    ("lsp", 8),
];

const ALLOWED_EDGES: &[(&str, &str)] = &[];

const IGNORED_CRATE_ITEMS: &[&str] = &["compile_regex", "compile_fancy_regex", "self"];

const EXPECTED_RULES_FILES: &[&str] = &[
    "aligned.rs",
    "ascii.rs",
    "banner.rs",
    "british.rs",
    "commented_out_code.rs",
    "cpp_line_comment.rs",
    "exception_reason.rs",
    "fragment.rs",
    "helpers.rs",
    "line_break.rs",
    "line_length.rs",
    "modals.rs",
    "one_sentence_per_line.rs",
    "semicolon.rs",
    "sentence.rs",
    "sentence_length.rs",
    "suppression.rs",
    "unused_suppression.rs",
];

const LEGACY_MONOLITHS: &[&str] = &[
    "checks",
    "docs.rs",
    "rules.rs",
    "comments/suppress.rs",
    "comments/changes.rs",
    "comments/extract.rs",
    "vale.rs",
    "engine.rs",
    "fix.rs",
    "check.rs",
    "commands.rs",
    "output.rs",
];

fn src_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn proseloot_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("crates/proseloot/src")
}

/// Returns each Rust file of both crates: its path relative to `src/` or to the workspace, and its full path.
fn source_files() -> Result<Vec<(PathBuf, PathBuf)>, Box<dyn Error>> {
    let mut files = Vec::new();
    collect_rs_files(&src_root(), &mut files)?;
    let mut found: Vec<(PathBuf, PathBuf)> = files
        .into_iter()
        .map(|path| Ok((path.strip_prefix(src_root())?.to_path_buf(), path)))
        .collect::<Result<_, Box<dyn Error>>>()?;
    let mut inner = Vec::new();
    collect_rs_files(&proseloot_root(), &mut inner)?;
    for path in inner {
        found.push((Path::new("crates/proseloot/src").join(path.strip_prefix(proseloot_root())?), path));
    }
    found.sort();
    Ok(found)
}

fn layer_map() -> BTreeMap<&'static str, usize> {
    LAYERS.iter().copied().collect()
}

fn is_ident_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_'
}

fn is_ident_continue(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn char_len_at(source: &str, index: usize) -> usize {
    source[index..].chars().next().map_or(1, char::len_utf8)
}

fn push_space_or_newline(out: &mut String, byte: u8) {
    out.push(if byte == b'\n' { '\n' } else { ' ' });
}

fn skip_line_comment(source: &str, out: &mut String, start: usize) -> usize {
    let bytes = source.as_bytes();
    let mut i = start;
    while i < bytes.len() && bytes[i] != b'\n' {
        let len = char_len_at(source, i);
        out.push(' ');
        i += len;
    }
    i
}

fn skip_block_comment(source: &str, out: &mut String, start: usize) -> usize {
    let bytes = source.as_bytes();
    let mut depth = 1usize;
    let mut i = start + 2;
    out.push_str("  ");
    while i < bytes.len() && depth > 0 {
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            depth += 1;
            out.push_str("  ");
            i += 2;
        } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
            depth -= 1;
            out.push_str("  ");
            i += 2;
        } else {
            let len = char_len_at(source, i);
            push_space_or_newline(out, bytes[i]);
            i += len;
        }
    }
    i
}

fn raw_string_header(bytes: &[u8], start: usize) -> Option<(usize, usize)> {
    if start > 0 && is_ident_continue(bytes[start - 1]) {
        return None;
    }
    let after_prefix = match bytes[start] {
        b'r' => start + 1,
        b'b' | b'c' if bytes.get(start + 1) == Some(&b'r') => start + 2,
        _ => return None,
    };
    let mut cursor = after_prefix;
    while bytes.get(cursor) == Some(&b'#') {
        cursor += 1;
    }
    if bytes.get(cursor) == Some(&b'"') { Some((cursor - after_prefix, cursor + 1)) } else { None }
}

fn skip_raw_string(source: &str, out: &mut String, start: usize, hashes: usize, body_start: usize) -> usize {
    let bytes = source.as_bytes();
    for &byte in &bytes[start..body_start] {
        push_space_or_newline(out, byte);
    }
    let mut i = body_start;
    while i < bytes.len() {
        if bytes[i] == b'"' && (0..hashes).all(|offset| bytes.get(i + 1 + offset) == Some(&b'#')) {
            out.push(' ');
            for _ in 0..hashes {
                out.push(' ');
            }
            return i + 1 + hashes;
        }
        let len = char_len_at(source, i);
        push_space_or_newline(out, bytes[i]);
        i += len;
    }
    i
}

fn string_body_start(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes[start] == b'"' {
        return Some(start + 1);
    }
    let is_prefixed = (bytes[start] == b'b' || bytes[start] == b'c') && bytes.get(start + 1) == Some(&b'"');
    let standalone = start == 0 || !is_ident_continue(bytes[start - 1]);
    if is_prefixed && standalone { Some(start + 2) } else { None }
}

fn skip_quoted_string(source: &str, out: &mut String, start: usize, body_start: usize) -> usize {
    let bytes = source.as_bytes();
    for _ in start..body_start {
        out.push(' ');
    }
    let mut i = body_start;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            out.push(' ');
            i += 1;
            if i < bytes.len() {
                let len = char_len_at(source, i);
                push_space_or_newline(out, bytes[i]);
                i += len;
            }
            continue;
        }
        if bytes[i] == b'"' {
            out.push(' ');
            return i + 1;
        }
        let len = char_len_at(source, i);
        push_space_or_newline(out, bytes[i]);
        i += len;
    }
    i
}

fn skip_char_literal(source: &str, out: &mut String, quote_idx: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let next = bytes.get(quote_idx + 1).copied()?;
    if next == b'\\' {
        out.push(' ');
        let mut i = quote_idx + 1;
        out.push(' ');
        i += 1;
        if i < bytes.len() {
            let len = char_len_at(source, i);
            out.push(' ');
            i += len;
        }
        while i < bytes.len() && bytes[i] != b'\'' && bytes[i] != b'\n' {
            let len = char_len_at(source, i);
            out.push(' ');
            i += len;
        }
        if bytes.get(i) == Some(&b'\'') {
            out.push(' ');
            i += 1;
        }
        return Some(i);
    }
    if next != b'\'' && next != b'\n' {
        let len = char_len_at(source, quote_idx + 1);
        if bytes.get(quote_idx + 1 + len) == Some(&b'\'') {
            out.push_str("   ");
            return Some(quote_idx + 1 + len + 1);
        }
    }
    None
}

fn strip_rust_comments_and_literals(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
            i = skip_line_comment(source, &mut out, i);
        } else if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i = skip_block_comment(source, &mut out, i);
        } else if let Some((hashes, body)) = raw_string_header(bytes, i) {
            i = skip_raw_string(source, &mut out, i, hashes, body);
        } else if let Some(body) = string_body_start(bytes, i) {
            i = skip_quoted_string(source, &mut out, i, body);
        } else if bytes[i] == b'b'
            && bytes.get(i + 1) == Some(&b'\'')
            && (i == 0 || !is_ident_continue(bytes[i - 1]))
            && let Some(next_idx) = skip_char_literal(source, &mut out, i + 1)
        {
            out.push(' ');
            i = next_idx;
        } else if bytes[i] == b'\''
            && let Some(next_idx) = skip_char_literal(source, &mut out, i)
        {
            i = next_idx;
        } else {
            let len = char_len_at(source, i);
            out.push_str(&source[i..i + len]);
            i += len;
        }
    }
    out
}

fn skip_ws(bytes: &[u8], mut cursor: usize) -> usize {
    while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
        cursor += 1;
    }
    cursor
}

fn read_ident(source: &str, start: usize) -> Option<(&str, usize)> {
    let bytes = source.as_bytes();
    if start >= bytes.len() || !is_ident_start(bytes[start]) {
        return None;
    }
    let mut end = start + 1;
    while end < bytes.len() && is_ident_continue(bytes[end]) {
        end += 1;
    }
    Some((&source[start..end], end))
}

fn collect_group_targets(stripped: &str, line: usize, start: usize, out: &mut Vec<(usize, String)>) -> usize {
    let bytes = stripped.as_bytes();
    let mut cursor = start;
    let mut depth = 1usize;
    let mut expect_item = true;
    while cursor < bytes.len() && depth > 0 {
        if bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        } else if bytes[cursor] == b'{' {
            depth += 1;
            expect_item = false;
            cursor += 1;
        } else if bytes[cursor] == b'}' {
            depth -= 1;
            expect_item = false;
            cursor += 1;
        } else if bytes[cursor] == b',' && depth == 1 {
            expect_item = true;
            cursor += 1;
        } else if expect_item
            && depth == 1
            && let Some((ident, next)) = read_ident(stripped, cursor)
        {
            if !IGNORED_CRATE_ITEMS.contains(&ident) {
                out.push((line, ident.to_string()));
            }
            expect_item = false;
            cursor = next;
        } else {
            expect_item = false;
            cursor += char_len_at(stripped, cursor);
        }
    }
    cursor
}

fn extract_crate_targets(stripped: &str) -> Vec<(usize, String)> {
    let bytes = stripped.as_bytes();
    let mut results = Vec::new();
    let mut line = 1usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            line += 1;
            i += 1;
            continue;
        }
        let starts_crate = bytes[i..].starts_with(b"crate")
            && (i == 0 || (!is_ident_continue(bytes[i - 1]) && bytes[i - 1] != b'#'))
            && bytes.get(i + 5).is_none_or(|b| !is_ident_continue(*b));
        if starts_crate {
            let after_ws = skip_ws(bytes, i + 5);
            if bytes.get(after_ws..after_ws + 2) == Some(b"::") {
                let target_pos = skip_ws(bytes, after_ws + 2);
                if bytes.get(target_pos) == Some(&b'{') {
                    let next = collect_group_targets(stripped, line, target_pos + 1, &mut results);
                    line += stripped[i..next].bytes().filter(|b| *b == b'\n').count();
                    i = next;
                    continue;
                }
                if let Some((ident, next)) = read_ident(stripped, target_pos) {
                    if !IGNORED_CRATE_ITEMS.contains(&ident) {
                        results.push((line, ident.to_string()));
                    }
                    line += stripped[i..next].bytes().filter(|b| *b == b'\n').count();
                    i = next;
                    continue;
                }
            }
        }
        i += char_len_at(stripped, i);
    }
    results
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), Box<dyn Error>> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            collect_rs_files(&path, out)?;
        } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
            out.push(path);
        }
    }
    Ok(())
}

#[test]
fn all_top_level_modules_are_layered() -> Result<(), Box<dyn Error>> {
    let root = src_root();
    let expected: BTreeSet<String> = layer_map().keys().map(|name| (*name).to_string()).collect();
    let mut actual = BTreeSet::new();
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type()?.is_dir() {
            actual.insert(name);
        } else if let Some(stem) = name.strip_suffix(".rs")
            && stem != "lib"
            && stem != "main"
        {
            actual.insert(stem.to_string());
        }
    }
    assert_eq!(actual, expected, "top-level modules under src/ diverge from DAG layer table");
    Ok(())
}

#[test]
fn crate_dependencies_form_strict_unidirectional_dag() -> Result<(), Box<dyn Error>> {
    let root = src_root();
    let layers = layer_map();
    let mut files = Vec::new();
    collect_rs_files(&root, &mut files)?;
    files.sort();

    let mut violations = Vec::new();
    for path in files {
        let rel = path.strip_prefix(&root)?;
        if rel == Path::new("lib.rs") || rel == Path::new("main.rs") {
            continue;
        }
        let first = rel.components().next().ok_or("empty relative path")?;
        let src_mod = first.as_os_str().to_string_lossy();
        let src_mod = src_mod.strip_suffix(".rs").unwrap_or(&src_mod);
        let Some(&src_layer) = layers.get(src_mod) else {
            violations.push(format!("{}: unlayered top-level module {src_mod}", rel.display()));
            continue;
        };
        let source = fs::read_to_string(&path)?;
        let stripped = strip_rust_comments_and_literals(&source);
        for (line, target) in extract_crate_targets(&stripped) {
            if target == src_mod || ALLOWED_EDGES.contains(&(src_mod, target.as_str())) {
                continue;
            }
            match layers.get(target.as_str()) {
                Some(&target_layer) if target_layer < src_layer => {}
                Some(&target_layer) => violations.push(format!(
                    "{}:{line}: forbidden dependency {src_mod}(L{src_layer}) -> {target}(L{target_layer})",
                    rel.display()
                )),
                None => violations.push(format!(
                    "{}:{line}: {src_mod}(L{src_layer}) references unknown crate module {target}",
                    rel.display()
                )),
            }
        }
    }
    assert!(violations.is_empty(), "DAG layer violations found:\n{}", violations.join("\n"));
    Ok(())
}

#[test]
fn rules_directory_has_one_file_per_rule_and_no_legacy_monoliths() -> Result<(), Box<dyn Error>> {
    let root = src_root();
    for legacy in LEGACY_MONOLITHS {
        let path = root.join(legacy);
        // A file `name.rs` beside a folder `name/` is the root of that module, not a monolith.
        let module_root = path.extension().is_some_and(|ext| ext == "rs") && path.with_extension("").is_dir();
        assert!(!path.exists() || module_root, "legacy file or folder still exists: {}", path.display());
    }
    let expected: BTreeSet<String> = EXPECTED_RULES_FILES.iter().map(|name| (*name).to_string()).collect();
    let mut actual = BTreeSet::new();
    for entry in fs::read_dir(root.join("rules"))? {
        let entry = entry?;
        assert!(entry.file_type()?.is_file(), "unexpected subdirectory under src/rules/");
        actual.insert(entry.file_name().to_string_lossy().into_owned());
    }
    assert_eq!(actual, expected, "src/rules/ does not match expected one-file-per-rule layout");
    Ok(())
}

fn has_standalone_token(text: &str, token: &str) -> bool {
    let bytes = text.as_bytes();
    let needle = token.as_bytes();
    let mut offset = 0usize;
    while let Some(rel) = text[offset..].find(token) {
        let pos = offset + rel;
        let before_ok = pos == 0 || !is_ident_continue(bytes[pos - 1]);
        let after = pos + needle.len();
        let after_ok = after >= bytes.len() || !is_ident_continue(bytes[after]);
        if before_ok && after_ok {
            return true;
        }
        offset = after;
    }
    false
}

#[test]
fn no_file_holds_unsafe_code() -> Result<(), Box<dyn Error>> {
    let mut offenders = Vec::new();
    for (rel, path) in source_files()? {
        let rel = rel.as_path();
        let source = fs::read_to_string(&path)?;
        let stripped = strip_rust_comments_and_literals(&source);
        if has_standalone_token(&stripped, "unsafe") || has_standalone_token(&stripped, "unsafe_code") {
            offenders.push(rel.display().to_string());
        }
    }
    assert!(offenders.is_empty(), "unexpected unsafe code: {}", offenders.join(", "));
    Ok(())
}

#[test]
fn git_subprocess_is_isolated_to_git_module() -> Result<(), Box<dyn Error>> {
    let allowed = Path::new("git.rs");
    let mut offenders = Vec::new();
    for (rel, path) in source_files()? {
        let rel = rel.as_path();
        if rel == allowed {
            continue;
        }
        let source = fs::read_to_string(&path)?;
        let stripped = strip_rust_comments_and_literals(&source);
        if stripped.contains("Command::new") {
            offenders.push(rel.display().to_string());
        }
    }
    assert!(offenders.is_empty(), "unexpected Command::new outside git.rs: {}", offenders.join(", "));
    Ok(())
}

/// proseloot serves any tool, so no file of the crate names Tersely, its configuration or its decisions.
#[test]
fn proseloot_names_nothing_of_tersely() -> Result<(), Box<dyn Error>> {
    let crate_root = proseloot_root().parent().ok_or("proseloot has no crate folder")?.to_path_buf();
    let mut pending = vec![crate_root.clone()];
    let mut offenders = Vec::new();
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            let text = fs::read_to_string(&path)?;
            for (index, line) in text.lines().enumerate() {
                let lower = line.to_lowercase();
                if lower.contains("tersely") || line.contains("ADR ") {
                    offenders.push(format!("{}:{}", path.strip_prefix(&crate_root)?.display(), index + 1));
                }
            }
        }
    }
    assert!(offenders.is_empty(), "proseloot names Tersely or its decisions: {}", offenders.join(", "));
    Ok(())
}

#[test]
fn document_has_no_serde_dependency() -> Result<(), Box<dyn Error>> {
    let source = fs::read_to_string(proseloot_root().join("document.rs"))?;
    let stripped = strip_rust_comments_and_literals(&source);
    assert!(!has_standalone_token(&stripped, "serde"), "proseloot/src/document.rs should not depend on `serde`");
    Ok(())
}

#[test]
fn doc_formats_uses_trait_registry_and_no_legacy_reader_enum() -> Result<(), Box<dyn Error>> {
    let source = fs::read_to_string(proseloot_root().join("comments/doc_formats.rs"))?;
    let stripped = strip_rust_comments_and_literals(&source);
    assert!(stripped.contains("trait DocFormat"), "doc_formats.rs must define `trait DocFormat`");
    assert!(stripped.contains("DOC_FORMATS"), "doc_formats.rs must expose `DOC_FORMATS` registry");
    assert!(!has_standalone_token(&stripped, "ReaderKind"), "legacy `ReaderKind` enum must not exist");
    Ok(())
}

#[test]
fn non_cli_modules_do_not_print_to_stdout_or_stderr() -> Result<(), Box<dyn Error>> {
    let mut offenders = Vec::new();
    for (rel, path) in source_files()? {
        let rel = rel.as_path();
        let command = [Path::new("main.rs"), Path::new("crates/proseloot/src/main.rs")].contains(&rel);
        if command || rel.starts_with("cli") {
            continue;
        }
        let source = fs::read_to_string(&path)?;
        let stripped = strip_rust_comments_and_literals(&source);
        if ["println!", "print!", "eprintln!", "eprint!"].iter().any(|mac| stripped.contains(mac)) {
            offenders.push(rel.display().to_string());
        }
    }
    assert!(offenders.is_empty(), "non-CLI module prints to stdout/stderr: {}", offenders.join(", "));
    Ok(())
}

#[test]
fn cli_layer_delegates_check_msg_to_domain_layer() -> Result<(), Box<dyn Error>> {
    let source = fs::read_to_string(src_root().join("cli/check_msg.rs"))?;
    let stripped = strip_rust_comments_and_literals(&source);
    assert!(stripped.contains("crate::commit_msg"), "cli/check_msg.rs must delegate to crate::commit_msg");
    assert!(!stripped.contains("crate::rules"), "cli/check_msg.rs must not evaluate rules directly");
    Ok(())
}

fn has_string_result_error(stripped: &str) -> bool {
    let mut offset = 0usize;
    let bytes = stripped.as_bytes();
    while let Some(rel) = stripped[offset..].find("Result<") {
        let pos = offset + rel;
        let before_ok = pos == 0 || !is_ident_continue(bytes[pos - 1]);
        let args_start = pos + 7;
        if !before_ok {
            offset = args_start;
            continue;
        }
        let mut angle = 1usize;
        let mut paren = 0usize;
        let mut bracket = 0usize;
        let mut cursor = args_start;
        let mut top_comma: Option<usize> = None;
        while cursor < bytes.len() && angle > 0 {
            match bytes[cursor] {
                b'<' => angle += 1,
                b'>' if bytes.get(cursor.saturating_sub(1)) != Some(&b'-') => angle -= 1,
                b'(' => paren += 1,
                b')' => paren = paren.saturating_sub(1),
                b'[' => bracket += 1,
                b']' => bracket = bracket.saturating_sub(1),
                b',' if angle == 1 && paren == 0 && bracket == 0 && top_comma.is_none() => {
                    top_comma = Some(cursor);
                }
                _ => {}
            }
            if angle > 0 {
                cursor += 1;
            }
        }
        if angle == 0
            && let Some(comma) = top_comma
            && stripped[comma + 1..cursor].trim() == "String"
        {
            return true;
        }
        offset = args_start;
    }
    false
}

/// Reports whether `text` calls a function `name`, also through a module path.
/// An associated function, such as `Error::git`, is not such a call.
fn has_standalone_call(text: &str, name: &str) -> bool {
    let bytes = text.as_bytes();
    let needle = name.as_bytes();
    let mut offset = 0usize;
    while let Some(rel) = text[offset..].find(name) {
        let pos = offset + rel;
        let before_ok = (pos == 0 || !is_ident_continue(bytes[pos - 1])) && !follows_type_path(text, pos);
        let after = pos + needle.len();
        if before_ok && bytes[after..].iter().copied().find(|b| !b.is_ascii_whitespace()) == Some(b'(') {
            return true;
        }
        offset = after;
    }
    false
}

/// Reports whether the text before `pos` ends with a path segment that names a type, such as `Error::`.
fn follows_type_path(text: &str, pos: usize) -> bool {
    let Some(head) = text[..pos].strip_suffix("::") else {
        return false;
    };
    let segment = head.rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '_').next().unwrap_or("");
    segment.starts_with(|c: char| c.is_ascii_uppercase())
}

#[test]
fn a_standalone_call_counts_module_paths_and_skips_associated_functions() {
    assert!(has_standalone_call("let x = git(args);", "git"));
    assert!(has_standalone_call("crate::git::git (args)", "git"));
    assert!(has_standalone_call("prose::read_prose(x)", "read_prose"));
    assert!(!has_standalone_call("Err(Error::git(message))", "git"));
    assert!(!has_standalone_call("let digit(x)", "git"));
}

#[test]
fn the_raw_git_path_does_not_match_another_function_of_the_git_module() {
    assert!(has_standalone_token("use crate::git::git;", "git::git"));
    assert!(!has_standalone_token("use crate::git::git_root;", "git::git"));
}

#[test]
fn cli_layer_delegates_fix_diff_and_rule_docs_to_domain_layers() -> Result<(), Box<dyn Error>> {
    let root = src_root();
    let mut files = Vec::new();
    collect_rs_files(&root.join("cli"), &mut files)?;
    files.sort();
    for path in files {
        let rel = path.strip_prefix(&root)?;
        let source = fs::read_to_string(&path)?;
        let stripped = strip_rust_comments_and_literals(&source);
        assert!(
            !has_standalone_token(&stripped, "git::git") && !has_standalone_call(&stripped, "git"),
            "{} must not call raw git::git directly",
            rel.display()
        );
    }

    let check_src = strip_rust_comments_and_literals(&fs::read_to_string(root.join("cli/check.rs"))?);
    assert!(!has_standalone_token(&check_src, "FIX_ROUNDS"), "cli/check.rs must not own fix convergence loops");

    let rules_src = strip_rust_comments_and_literals(&fs::read_to_string(root.join("cli/rules.rs"))?);
    let rules_targets = extract_crate_targets(&rules_src);
    assert!(
        !rules_targets.iter().any(|(_, target)| matches!(target.as_str(), "assets" | "document")),
        "cli/rules.rs must delegate rule catalog and docs to crate::rules"
    );
    Ok(())
}

#[test]
fn crate_apis_do_not_use_string_errors() -> Result<(), Box<dyn Error>> {
    let mut offenders = Vec::new();
    for (rel, path) in source_files()? {
        let rel = rel.as_path();
        let source = fs::read_to_string(&path)?;
        let stripped = strip_rust_comments_and_literals(&source);
        if has_string_result_error(&stripped) {
            offenders.push(rel.display().to_string());
        }
    }
    assert!(offenders.is_empty(), "crate APIs still return Result<..., String>: {}", offenders.join(", "));
    Ok(())
}
