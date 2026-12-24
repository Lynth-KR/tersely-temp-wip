// SPDX-License-Identifier: MIT
//! This module ports the configured file-association matching of Visual Studio Code 1.151.0.
//!
//! The implementation mirrors `src/vs/base/common/glob.ts`, `src/vs/platform/configuration/common/configuration.ts`,
//! `src/vs/platform/configuration/common/configurationModels.ts`,
//! `src/vs/editor/common/services/languagesAssociations.ts`, and
//! `src/vs/workbench/services/language/common/languageService.ts`.

use std::borrow::Cow;
use std::fs;
use std::path::Path;

use jsonc_parser::{JsonObject, JsonValue, Map, ParseOptions, parse_to_value};

use glob::ParsedPattern;

/// Because Visual Studio Code parses `settings.json` as JSONC, `JSONC_OPTIONS` enables comments and trailing commas.
/// It disables JSON5 extensions so unsupported syntax triggers a warning instead of silent acceptance.
const JSONC_OPTIONS: ParseOptions = ParseOptions {
    allow_comments: true,
    allow_trailing_commas: true,
    allow_loose_object_property_names: false,
    allow_missing_commas: false,
    allow_single_quoted_strings: false,
    allow_hexadecimal_numbers: false,
    allow_unary_plus_numbers: false,
    allow_bare_decimal_point_numbers: false,
    allow_non_finite_numbers: false,
    allow_extended_string_escapes: false,
};

/// This struct contains one `files.associations` entry from `.vscode/settings.json`.
struct Association {
    id: String,
    pattern: String,
    /// `pattern_len` stores the UTF-16 length of `pattern` to match JavaScript `String.length`.
    pattern_len: usize,
    parsed: ParsedPattern,
    on_path: bool,
}

/// This struct contains the parsed `files.associations` rules from `.vscode/settings.json`.
#[derive(Default)]
pub(super) struct VsCodeAssociations {
    associations: Vec<Association>,
}

pub(super) struct LoadedAssociations {
    pub(super) table: VsCodeAssociations,
    pub(super) warnings: Vec<String>,
}

/// This struct names the language identifier and pattern of a matching association.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct AssociationMatch<'a> {
    pub(super) id: &'a str,
    pub(super) pattern: &'a str,
}

/// Loads `files.associations` from `path` when the file exists.
/// `.vscode/settings.json` is optional, so if the file is missing, `load` returns an empty table without warnings.
/// If another failure stops the read, `load` records a warning and omits only this source.
pub(super) fn load(path: &Path) -> LoadedAssociations {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return LoadedAssociations { table: VsCodeAssociations::default(), warnings: Vec::new() };
        }
        Err(err) => {
            return LoadedAssociations {
                table: VsCodeAssociations::default(),
                warnings: vec![format!("cannot read {}: {err}", path.display())],
            };
        }
    };
    VsCodeAssociations::parse(&raw, path)
}

/// This enum is a node of the tree that the keys of the root expand into.
enum TreeValue<'a> {
    Object(Map<Cow<'a, str>, TreeValue<'a>>),
    Raw(JsonValue<'a>),
}

/// Ports `toValuesTree` in `src/vs/platform/configuration/common/configuration.ts` of Visual Studio Code 1.151.0.
/// `to_values_tree` adds keys in JSON property order so both dotted and nested `"files.associations"` shapes work.
fn to_values_tree<'a>(properties: JsonObject<'a>, warnings: &mut Vec<String>) -> Map<Cow<'a, str>, TreeValue<'a>> {
    let mut root = Map::new();
    for (key, value) in properties {
        add_to_value_tree(&mut root, &key, TreeValue::Raw(value), warnings);
    }
    root
}

/// Ports `addToValueTree` in `src/vs/platform/configuration/common/configuration.ts` of Visual Studio Code 1.151.0.
/// When an ancestor segment is `null` or not an object, this records a warning and omits only `key`.
fn add_to_value_tree<'a>(
    root: &mut Map<Cow<'a, str>, TreeValue<'a>>,
    key: &str,
    value: TreeValue<'a>,
    warnings: &mut Vec<String>,
) {
    let mut segments: Vec<&str> = key.split('.').collect();
    let Some(last) = segments.pop() else {
        return;
    };
    let mut curr = root;
    for i in 0..segments.len() {
        let s = segments[i];
        let next = curr.entry(Cow::Owned(s.to_string())).or_insert_with(|| TreeValue::Object(Map::new()));
        if matches!(next, TreeValue::Raw(JsonValue::Object(_))) {
            // This branch converts nested raw objects lazily.
            // As a result, later dotted keys can overwrite individual child properties.
            let placeholder = TreeValue::Object(Map::new());
            if let TreeValue::Raw(JsonValue::Object(obj)) = std::mem::replace(next, placeholder) {
                let converted: Map<Cow<'a, str>, TreeValue<'a>> =
                    obj.into_iter().map(|(k, v)| (k, TreeValue::Raw(v))).collect();
                *next = TreeValue::Object(converted);
            }
        }
        curr = match next {
            TreeValue::Object(map) => map,
            TreeValue::Raw(JsonValue::Null) => {
                warnings.push(format!("Ignoring {key} as {} is null", segments[..=i].join(".")));
                return;
            }
            TreeValue::Raw(other) => {
                warnings.push(format!(
                    "Ignoring {key} as {} is {}",
                    segments[..=i].join("."),
                    stringify_json_value(other)
                ));
                return;
            }
        };
    }
    curr.insert(Cow::Owned(last.to_string()), value);
}

/// Formats `value` as compact JSON to match `JSON.stringify` in `addToValueTree`.
fn stringify_json_value(value: &JsonValue<'_>) -> String {
    match value {
        JsonValue::Null => "null".to_string(),
        JsonValue::Boolean(flag) => flag.to_string(),
        JsonValue::Number(num) => (*num).to_string(),
        JsonValue::String(text) => serde_json::to_string(text.as_ref()).unwrap_or_else(|_| format!("\"{text}\"")),
        JsonValue::Array(items) => {
            let formatted: Vec<String> = items.iter().map(stringify_json_value).collect();
            format!("[{}]", formatted.join(","))
        }
        JsonValue::Object(obj) => {
            let pairs: Vec<String> = obj
                .clone()
                .into_iter()
                .map(|(k, v)| {
                    let key = serde_json::to_string(k.as_ref()).unwrap_or_else(|_| format!("\"{k}\""));
                    format!("{key}:{}", stringify_json_value(&v))
                })
                .collect();
            format!("{{{}}}", pairs.join(","))
        }
    }
}

impl VsCodeAssociations {
    /// Parses `files.associations` from JSONC text `raw`, recording warnings for broken input.
    /// In `src/vs/platform/configuration/common/configurationModels.ts`, `ConfigurationModelParser.doParseContent`
    /// defaults empty files to `{}`, so `Ok(None)` returns an empty table without warnings.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the enum belongs to the pinned jsonc-parser, so a new variant arrives only with a deliberate update"
    )]
    pub(super) fn parse(raw: &str, shown_path: &Path) -> LoadedAssociations {
        let shown = shown_path.display();
        let value = match parse_to_value(raw, &JSONC_OPTIONS) {
            Ok(Some(value)) => value,
            Ok(None) => return LoadedAssociations { table: Self::default(), warnings: Vec::new() },
            Err(err) => {
                return LoadedAssociations {
                    table: Self::default(),
                    warnings: vec![format!("ignoring {shown}: invalid JSONC ({err})")],
                };
            }
        };
        let JsonValue::Object(root) = value else {
            return LoadedAssociations {
                table: Self::default(),
                warnings: vec![format!("ignoring {shown}: top-level value is not an object")],
            };
        };
        // `jsonc-parser` with `preserve_order` retains first-seen key slots, matching JavaScript `JSON.parse` order.
        let mut warnings = Vec::new();
        let mut tree = to_values_tree(root, &mut warnings);
        let Some(files) = tree.remove("files") else {
            return LoadedAssociations { table: Self::default(), warnings };
        };
        let assoc_value = match files {
            TreeValue::Object(mut files_map) => files_map.remove("associations"),
            TreeValue::Raw(JsonValue::Object(mut files_obj)) => files_obj.take("associations").map(TreeValue::Raw),
            TreeValue::Raw(_) => return LoadedAssociations { table: Self::default(), warnings },
        };
        let Some(assoc_value) = assoc_value else {
            return LoadedAssociations { table: Self::default(), warnings };
        };
        let entries: Vec<(Cow<'_, str>, Option<Cow<'_, str>>)> = match assoc_value {
            TreeValue::Object(map) => map
                .into_iter()
                .map(|(pattern, val)| {
                    let id = match val {
                        TreeValue::Raw(JsonValue::String(s)) => Some(s),
                        TreeValue::Object(_) | TreeValue::Raw(_) => None,
                    };
                    (pattern, id)
                })
                .collect(),
            TreeValue::Raw(JsonValue::Object(obj)) => obj
                .into_iter()
                .map(|(pattern, val)| {
                    let id = match val {
                        JsonValue::String(s) => Some(s),
                        _ => None,
                    };
                    (pattern, id)
                })
                .collect(),
            TreeValue::Raw(_) => {
                warnings.push(format!("ignoring {shown}: `files.associations` is not an object"));
                return LoadedAssociations { table: Self::default(), warnings };
            }
        };

        let mut associations = Vec::with_capacity(entries.len());
        for (pattern, maybe_id) in entries {
            let Some(id) = maybe_id else {
                // This check ports `WorkbenchLanguageService.updateMime` in
                // `src/vs/workbench/services/language/common/languageService.ts`.
                warnings.push(format!(
                    "ignoring `files.associations` entry \"{pattern}\" in {shown}: value is not a string"
                ));
                continue;
            };
            associations.push(Association {
                id: id.into_owned(),
                pattern_len: pattern.encode_utf16().count(),
                // `toLanguageAssociationItem` in `src/vs/editor/common/services/languagesAssociations.ts` enables
                // `ignoreCase`.
                parsed: glob::parse(&pattern, true),
                // `toLanguageAssociationItem` in `languagesAssociations.ts` checks `posix.sep` (`'/'`) alone.
                on_path: pattern.contains('/'),
                pattern: pattern.into_owned(),
            });
        }
        LoadedAssociations { table: Self { associations }, warnings }
    }

    /// Returns the winning language identifier and pattern for `abs_path`.
    /// When no pattern matches, this method returns `None`.
    /// This method mirrors `getAssociations` in `src/vs/editor/common/services/languagesAssociations.ts`.
    /// `Project` supplies resolved paths without Windows verbatim prefixes.
    /// These paths match `resource.fsPath` of Visual Studio Code.
    /// Matching `getAssociations`, this method lowercases `abs_path` before scanning patterns.
    pub(super) fn match_path(&self, abs_path: &str) -> Option<AssociationMatch<'_>> {
        if self.associations.is_empty() {
            return None;
        }
        let lower = abs_path.to_lowercase();
        let filename = basename(&lower);
        get_association_by_path(&lower, filename, &self.associations)
            .map(|found| AssociationMatch { id: &found.id, pattern: &found.pattern })
    }
}

/// Returns the final path segment of `path`.
/// Splitting on both `'/'` and `'\\'` handles Windows root paths joined with POSIX keys.
fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Ports `getAssociationByPath` in `src/vs/editor/common/services/languagesAssociations.ts`.
/// The longest pattern wins, and reverse scanning selects the last registered entry on equal lengths.
/// Visual Studio Code tracks `github.com/microsoft/vscode/issues/20074` for this rule.
/// In `src/vs/workbench/services/language/common/languageService.ts`, `WorkbenchLanguageService.updateMime` registers
/// only `filepattern` entries, so `get_association_by_path` omits exact `filename` and `extension` checks.
fn get_association_by_path<'a>(path: &str, filename: &str, associations: &'a [Association]) -> Option<&'a Association> {
    let mut pattern_match: Option<&'a Association> = None;
    for association in associations.iter().rev() {
        // The original `if (association.filepattern)` skips an empty pattern.
        if association.pattern.is_empty() {
            continue;
        }
        if pattern_match.is_none_or(|best| association.pattern_len > best.pattern_len) {
            let target = if association.on_path { path } else { filename };
            if association.parsed.matches(target) {
                pattern_match = Some(association);
            }
        }
    }
    pattern_match
}

mod glob {
    use std::collections::{HashMap, HashSet};
    use std::sync::LazyLock;

    use regex::{Regex, RegexBuilder};

    const GLOBSTAR: &str = "**";
    const GLOB_SPLIT: char = '/';
    const PATH_REGEX: &str = r"[/\\]";
    const NO_PATH_REGEX: &str = r"[^/\\]";
    const MAX_REGEX_LENGTH: usize = 8192;

    /// These are the fast paths `T1` through `T5` of `src/vs/base/common/glob.ts`.
    /// Because JavaScript regexes without `/u` match only ASCII word characters in `\w`, these use `[A-Za-z0-9_.-]`.
    static T1: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A\*\*/\*\.[A-Za-z0-9_.-]+\z"));
    static T2: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A\*\*/([A-Za-z0-9_.-]+)/?\z"));
    static T3: LazyLock<Regex> =
        LazyLock::new(|| crate::compile_regex(r"\A\{\*\*/\*?[A-Za-z0-9_.-]+/?(,\*\*/\*?[A-Za-z0-9_.-]+/?)*\}\z"));
    static T4: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A\*\*((/[A-Za-z0-9_.-]+)+)/?\z"));
    static T5: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A([A-Za-z0-9_.-]+(/[A-Za-z0-9_.-]+)*)/?\z"));

    /// This enum represents a compiled string pattern returned by `parsePattern` in `src/vs/base/common/glob.ts`.
    pub(super) enum ParsedPattern {
        False,
        EndsWith { base: String, ignore_case: bool },
        Basename { base: String, ignore_case: bool },
        BasenameGroup { basenames: Vec<String>, extra: Vec<Self>, ignore_case: bool },
        PathMatch { target: String, match_path_ends: bool, ignore_case: bool },
        Literal { target: String, ignore_case: bool },
        LiteralBraces(LiteralBraces),
        Regex(Regex),
    }

    /// This struct is the compiled state of a brace group of literals.
    /// `toLiteralBraces` in `src/vs/base/common/glob.ts` builds it.
    pub(super) struct LiteralBraces {
        min_len: usize,
        max_len: usize,
        ignore_case: bool,
        kind: LiteralBracesKind,
    }

    /// These are the four lookups of `toLiteralBraces` in `src/vs/base/common/glob.ts`.
    /// They differ in the handling of backslashes and of case.
    enum LiteralBracesKind {
        /// This branch searches an exact `Set` when the paths contain no backslash and `ignoreCase` is false.
        ExactSet(HashSet<String>),
        /// This branch searches an exact and an uppercase `Set`.
        /// It applies when the patterns are ASCII without a backslash and `ignoreCase` is true.
        AsciiUpper { exact: HashSet<String>, upper: HashSet<String> },
        /// This branch searches a normalized `Set`.
        /// It applies to patterns outside ASCII without a backslash when `ignoreCase` is true.
        NormalizedSet(HashSet<String>),
        /// This branch searches a map of buckets for patterns with backslashes.
        /// So `matches_literal` checks only the candidates of one bucket.
        Bucketed(HashMap<String, Vec<String>>),
    }

    impl ParsedPattern {
        /// Evaluates `path` against the compiled matcher produced by `parsePattern` in `src/vs/base/common/glob.ts`.
        pub(super) fn matches(&self, path: &str) -> bool {
            match self {
                Self::False => false,
                Self::EndsWith { base, ignore_case } => ends_with(path, base, *ignore_case),
                Self::Basename { base, ignore_case } => matches_basename(path, base, *ignore_case),
                Self::BasenameGroup { basenames, extra, ignore_case } => {
                    if extra.iter().any(|item| item.matches(path)) {
                        return true;
                    }
                    let base = super::basename(path);
                    basenames.iter().any(|candidate| equals(candidate, base, *ignore_case))
                }
                Self::PathMatch { target, match_path_ends, ignore_case } => {
                    matches_trivia4_and_5(path, target, *match_path_ends, *ignore_case)
                }
                Self::Literal { target, ignore_case } => matches_literal(target, path, *ignore_case),
                Self::LiteralBraces(braces) => braces.matches(path),
                Self::Regex(re) => re.is_match(path),
            }
        }
    }

    /// Ports `parse` and `parsePattern` in `src/vs/base/common/glob.ts`.
    /// Branches follow upstream fast-path order (`T1` through `T5`, `toLiteral`, `toLiteralBraces`, `toRegExp`).
    pub(super) fn parse(pattern: &str, ignore_case: bool) -> ParsedPattern {
        let pattern = pattern.trim();
        if pattern.is_empty() {
            return ParsedPattern::False;
        }
        if T1.is_match(pattern) {
            return ParsedPattern::EndsWith { base: pattern[4..].to_string(), ignore_case };
        }
        if let Some(caps) = T2.captures(pattern) {
            return ParsedPattern::Basename { base: caps[1].to_string(), ignore_case };
        }
        if T3.is_match(pattern) {
            return parse_trivia3(pattern, ignore_case);
        }
        if let Some(caps) = T4.captures(pattern) {
            return ParsedPattern::PathMatch { target: caps[1][1..].to_string(), match_path_ends: true, ignore_case };
        }
        if let Some(caps) = T5.captures(pattern) {
            return ParsedPattern::PathMatch { target: caps[1].to_string(), match_path_ends: false, ignore_case };
        }
        if !has_glob_metacharacters(pattern) {
            let target = pattern.strip_suffix(GLOB_SPLIT).unwrap_or(pattern).to_string();
            return ParsedPattern::Literal { target, ignore_case };
        }
        if is_literal_brace_group(pattern) {
            return ParsedPattern::LiteralBraces(LiteralBraces::new(pattern, ignore_case));
        }
        to_regex(pattern, ignore_case)
    }

    /// Ports `trivia3` and `aggregateBasenameMatches` in `src/vs/base/common/glob.ts`.
    /// Aggregating `T2` alternatives allows basename matches to scan once instead of re-checking each alternative.
    fn parse_trivia3(pattern: &str, ignore_case: bool) -> ParsedPattern {
        let mut basenames = Vec::new();
        let mut extra = Vec::new();
        for part in pattern[1..pattern.len() - 1].split(',') {
            match parse(part, ignore_case) {
                ParsedPattern::False => {}
                ParsedPattern::Basename { base, .. } => basenames.push(base),
                other @ (ParsedPattern::EndsWith { .. }
                | ParsedPattern::BasenameGroup { .. }
                | ParsedPattern::PathMatch { .. }
                | ParsedPattern::Literal { .. }
                | ParsedPattern::LiteralBraces(_)
                | ParsedPattern::Regex(_)) => extra.push(other),
            }
        }
        if basenames.is_empty() && extra.is_empty() {
            return ParsedPattern::False;
        }
        if basenames.is_empty() && extra.len() == 1 {
            return extra.pop().unwrap_or(ParsedPattern::False);
        }
        if extra.is_empty() && basenames.len() == 1 {
            return ParsedPattern::Basename { base: basenames.pop().unwrap_or_default(), ignore_case };
        }
        ParsedPattern::BasenameGroup { basenames, extra, ignore_case }
    }

    /// Ports `GLOB_METACHARACTERS` in `src/vs/base/common/glob.ts` to identify patterns without glob syntax.
    fn has_glob_metacharacters(pattern: &str) -> bool {
        pattern.contains(['*', '?', '{', '}', '[', ']'])
    }

    /// Ports `isLiteralBraceGroup` in `src/vs/base/common/glob.ts` to detect brace lists containing only literals.
    fn is_literal_brace_group(pattern: &str) -> bool {
        pattern.starts_with('{') && pattern.ends_with('}') && !has_glob_metacharacters(&pattern[1..pattern.len() - 1])
    }

    /// Ports `splitGlobAware` in `src/vs/base/common/glob.ts` so separators inside braces or brackets stay intact.
    pub(super) fn split_glob_aware(pattern: &str, split_char: char) -> Vec<String> {
        if pattern.is_empty() {
            return Vec::new();
        }
        let mut segments = Vec::new();
        let mut in_braces = false;
        let mut in_brackets = false;
        let mut cur = String::new();
        for ch in pattern.chars() {
            match ch {
                c if c == split_char => {
                    if !in_braces && !in_brackets {
                        segments.push(std::mem::take(&mut cur));
                        continue;
                    }
                }
                '{' => in_braces = true,
                '}' => in_braces = false,
                '[' => in_brackets = true,
                ']' => in_brackets = false,
                _ => {}
            }
            cur.push(ch);
        }
        if !cur.is_empty() {
            segments.push(cur);
        }
        segments
    }

    /// Ports `starsToRegExp` in `src/vs/base/common/glob.ts`, matching both `/` and `\` separators.
    fn stars_to_reg_exp(star_count: usize, is_last_pattern: bool) -> &'static str {
        match star_count {
            0 => "",
            1 => "[^/\\\\]*?",
            _ if is_last_pattern => "(?:[/\\\\]|[^/\\\\]+[/\\\\]|[/\\\\][^/\\\\]+)*?",
            _ => "(?:[/\\\\]|[^/\\\\]+[/\\\\])*?",
        }
    }

    /// Ports `escapeRegExpCharacters` in `src/vs/base/common/strings.ts`.
    fn escape_reg_exp_char(ch: char, out: &mut String) {
        if matches!(ch, '\\' | '{' | '}' | '*' | '+' | '?' | '|' | '^' | '$' | '.' | '[' | ']' | '(' | ')') {
            out.push('\\');
        }
        out.push(ch);
    }

    /// Returns UTF-16 unit count to match JavaScript `String.length` checks such as `MAX_REGEX_LENGTH`.
    fn utf16_len(s: &str) -> usize {
        s.encode_utf16().count()
    }

    /// Ports `parseRegExp` in `src/vs/base/common/glob.ts`, aborting above `max_length` UTF-16 units.
    fn parse_reg_exp(pattern: &str, max_length: usize) -> Option<String> {
        if pattern.is_empty() {
            return Some(String::new());
        }
        let segments = split_glob_aware(pattern, GLOB_SPLIT);
        if segments.iter().all(|segment| segment == GLOBSTAR) {
            return Some(".*".to_string());
        }

        let mut reg_ex = String::new();
        let mut previous_segment_was_globstar = false;
        for (index, segment) in segments.iter().enumerate() {
            if segment == GLOBSTAR {
                if previous_segment_was_globstar {
                    continue;
                }
                reg_ex.push_str(stars_to_reg_exp(2, index == segments.len() - 1));
            } else {
                append_segment_regex(segment, &mut reg_ex, max_length)?;
                if index + 1 < segments.len() && (segments[index + 1] != GLOBSTAR || index + 2 < segments.len()) {
                    reg_ex.push_str(PATH_REGEX);
                }
            }
            if utf16_len(&reg_ex) > max_length {
                return None;
            }
            previous_segment_was_globstar = segment == GLOBSTAR;
        }
        Some(reg_ex)
    }

    /// Ports the segment translation loop of `parseRegExp` in `src/vs/base/common/glob.ts`.
    fn append_segment_regex(segment: &str, reg_ex: &mut String, max_length: usize) -> Option<()> {
        let mut in_braces = false;
        let mut brace_val = String::new();
        let mut in_brackets = false;
        let mut bracket_val = String::new();
        let mut previous_char_was_star = false;

        for ch in segment.chars() {
            if ch != '}' && in_braces {
                brace_val.push(ch);
                continue;
            }
            if in_brackets && (ch != ']' || bracket_val.is_empty()) {
                if ch == '-' {
                    bracket_val.push('-');
                } else if (ch == '^' || ch == '!') && bracket_val.is_empty() {
                    bracket_val.push('^');
                } else if ch != GLOB_SPLIT {
                    escape_reg_exp_char(ch, &mut bracket_val);
                }
                continue;
            }
            if ch == '*' {
                if !previous_char_was_star {
                    reg_ex.push_str(stars_to_reg_exp(1, false));
                    previous_char_was_star = true;
                    if utf16_len(reg_ex) > max_length {
                        return None;
                    }
                }
                continue;
            }
            previous_char_was_star = false;

            match ch {
                '{' => {
                    in_braces = true;
                    continue;
                }
                '[' => {
                    in_brackets = true;
                    continue;
                }
                '}' => {
                    let choices = split_glob_aware(&brace_val, ',');
                    let used = utf16_len(reg_ex) + 4;
                    if used > max_length {
                        return None;
                    }
                    let mut remaining = max_length - used;
                    let mut brace_parts = Vec::with_capacity(choices.len());
                    for (idx, choice) in choices.iter().enumerate() {
                        if idx > 0 {
                            remaining = remaining.checked_sub(1)?;
                        }
                        let choice_regex = parse_reg_exp(choice, remaining)?;
                        remaining -= utf16_len(&choice_regex);
                        brace_parts.push(choice_regex);
                    }
                    reg_ex.push_str("(?:");
                    reg_ex.push_str(&brace_parts.join("|"));
                    reg_ex.push(')');
                    in_braces = false;
                    brace_val.clear();
                }
                ']' => {
                    reg_ex.push('[');
                    reg_ex.push_str(&bracket_val);
                    reg_ex.push(']');
                    in_brackets = false;
                    bracket_val.clear();
                }
                '?' => reg_ex.push_str(NO_PATH_REGEX),
                other => escape_reg_exp_char(other, reg_ex),
            }
            if utf16_len(reg_ex) > max_length {
                return None;
            }
        }
        Some(())
    }

    /// Ports `toRegExp` in `src/vs/base/common/glob.ts`, returning `ParsedPattern::False` past `MAX_REGEX_LENGTH`.
    fn to_regex(pattern: &str, ignore_case: bool) -> ParsedPattern {
        if utf16_len(pattern) > MAX_REGEX_LENGTH {
            return ParsedPattern::False;
        }
        let Some(source) = parse_reg_exp(pattern, MAX_REGEX_LENGTH) else {
            return ParsedPattern::False;
        };
        let anchored = format!(r"\A{source}\z");
        let Ok(re) = RegexBuilder::new(&anchored).case_insensitive(ignore_case).build() else {
            return ParsedPattern::False;
        };
        ParsedPattern::Regex(re)
    }

    /// Ports `trivia2` in `src/vs/base/common/glob.ts`.
    /// Checking both `/` and `\` prefixes handles mixed POSIX and Windows path separators.
    fn matches_basename(path: &str, base: &str, ignore_case: bool) -> bool {
        if equals(path, base, ignore_case) {
            return true;
        }
        let slash_base = format!("/{base}");
        if ends_with(path, &slash_base, ignore_case) {
            return true;
        }
        let backslash_base = format!("\\{base}");
        ends_with(path, &backslash_base, ignore_case)
    }

    /// Ports `trivia4and5` in `src/vs/base/common/glob.ts`.
    fn matches_trivia4_and_5(path: &str, target_path: &str, match_path_ends: bool, ignore_case: bool) -> bool {
        if !match_path_ends {
            return matches_literal(target_path, path, ignore_case);
        }
        if matches_literal(target_path, path, ignore_case) {
            return true;
        }
        let target_len = utf16_len(target_path);
        let path_len = utf16_len(path);
        let Some(prefix_len) = path_len.checked_sub(target_len + 1) else {
            return false;
        };
        let split_byte = path.char_indices().map(|(i, _)| i).chain(std::iter::once(path.len())).nth(prefix_len);
        // `matches_trivia4_and_5` handles mixed `/` and `\` in joined Windows paths (`C:\proj\src/a.h`).
        let Some(idx) = split_byte else {
            return false;
        };
        let (head, tail) = path.split_at(idx);
        let Some(sep) = tail.chars().next() else {
            return false;
        };
        let _ = head;
        (sep == '/' || sep == '\\') && matches_literal(target_path, &tail[sep.len_utf8()..], ignore_case)
    }

    /// Ports `equalsIgnoreCase` in `src/vs/base/common/strings.ts`, used by `parsePattern` in `glob.ts`.
    fn equals(a: &str, b: &str, ignore_case: bool) -> bool {
        if a == b {
            return true;
        }
        if !ignore_case {
            return false;
        }
        // `compareSubstringIgnoreCase` folds the case of ASCII letters one code unit at a time.
        // At the first code unit past ASCII, it lowercases the rest of both strings and compares them.
        // So two ASCII strings reach only the first branch, and other strings reach the second.
        if a.is_ascii() && b.is_ascii() {
            return a.eq_ignore_ascii_case(b);
        }
        utf16_len(a) == utf16_len(b) && a.to_lowercase() == b.to_lowercase()
    }

    /// Ports `endsWithIgnoreCase` in `src/vs/base/common/strings.ts`, used by `parsePattern` in `glob.ts`.
    fn ends_with(str_val: &str, candidate: &str, ignore_case: bool) -> bool {
        if !ignore_case {
            return str_val.ends_with(candidate);
        }
        // `endsWithIgnoreCase` compares the suffix with `compareSubstringIgnoreCase`, as `equals` does.
        if str_val.is_ascii() && candidate.is_ascii() {
            let Some(start) = str_val.len().checked_sub(candidate.len()) else {
                return false;
            };
            return str_val[start..].eq_ignore_ascii_case(candidate);
        }
        let s_units: Vec<u16> = str_val.encode_utf16().collect();
        let c_units: Vec<u16> = candidate.encode_utf16().collect();
        let Some(start) = s_units.len().checked_sub(c_units.len()) else {
            return false;
        };
        let suffix = String::from_utf16_lossy(&s_units[start..]);
        suffix.to_lowercase() == candidate.to_lowercase()
    }

    /// Ports `canonicalizeIgnoreCaseCode` in `src/vs/base/common/glob.ts`.
    /// Non-ASCII codes whose uppercase folds below 128 stay unchanged to match JavaScript behavior.
    fn canonicalize_ignore_case_code(code: u16) -> u16 {
        if code < 128 {
            return if (u16::from(b'a')..=u16::from(b'z')).contains(&code) { code - 32 } else { code };
        }
        let Some(ch) = char::from_u32(u32::from(code)) else {
            return code;
        };
        let mut upper = ch.to_uppercase();
        let Some(first) = upper.next() else {
            return code;
        };
        if upper.next().is_some() {
            return code;
        }
        let Ok(upper_code) = u16::try_from(u32::from(first)) else {
            return code;
        };
        if upper_code < 128 { code } else { upper_code }
    }

    /// Ports `normalizeLiteralKey` in `src/vs/base/common/glob.ts` across UTF-16 code units.
    fn normalize_literal_key(value: &str, ignore_case: bool) -> String {
        let mut out = Vec::with_capacity(value.len());
        for code in value.encode_utf16() {
            let normalized = if code == u16::from(b'\\') { u16::from(b'/') } else { code };
            let final_code = if ignore_case { canonicalize_ignore_case_code(normalized) } else { normalized };
            out.push(final_code);
        }
        String::from_utf16_lossy(&out)
    }

    /// Ports `matchesLiteral` in `src/vs/base/common/glob.ts`.
    /// A `/` in `target` matches either `/` or `\` in `path`, whereas `\` in `target` stays exact.
    fn matches_literal(target: &str, path: &str, ignore_case: bool) -> bool {
        let mut t_iter = target.encode_utf16();
        let mut p_iter = path.encode_utf16();
        loop {
            match (t_iter.next(), p_iter.next()) {
                (None, None) => return true,
                (Some(t), Some(p)) => {
                    if t == p || (t == u16::from(b'/') && p == u16::from(b'\\')) {
                        continue;
                    }
                    if ignore_case && canonicalize_ignore_case_code(t) == canonicalize_ignore_case_code(p) {
                        continue;
                    }
                    return false;
                }
                _ => return false,
            }
        }
    }

    impl LiteralBraces {
        /// Ports `toLiteralBraces` compilation in `src/vs/base/common/glob.ts`.
        fn new(pattern: &str, ignore_case: bool) -> Self {
            let raw_choices = split_glob_aware(&pattern[1..pattern.len() - 1], ',');
            let choices = if raw_choices.is_empty() { vec![String::new()] } else { raw_choices };
            let mut min_len = usize::MAX;
            let mut max_len = 0;
            let mut has_backslash = false;
            let mut targets = Vec::with_capacity(choices.len());
            for choice in choices {
                let target = choice.strip_suffix(GLOB_SPLIT).unwrap_or(&choice).to_string();
                let len = utf16_len(&target);
                min_len = min_len.min(len);
                max_len = max_len.max(len);
                if !has_backslash && target.contains('\\') {
                    has_backslash = true;
                }
                targets.push(target);
            }
            let has_non_ascii = ignore_case && !pattern.is_ascii();
            let kind = if has_backslash {
                let mut buckets: HashMap<String, Vec<String>> = HashMap::new();
                for target in targets {
                    let key = lookup_key(&target, ignore_case, has_non_ascii);
                    buckets.entry(key).or_default().push(target);
                }
                LiteralBracesKind::Bucketed(buckets)
            } else if !ignore_case {
                LiteralBracesKind::ExactSet(targets.into_iter().collect())
            } else if !has_non_ascii {
                let upper: HashSet<String> = targets.iter().map(|t| t.to_ascii_uppercase()).collect();
                let exact: HashSet<String> = targets.into_iter().collect();
                LiteralBracesKind::AsciiUpper { exact, upper }
            } else {
                LiteralBracesKind::NormalizedSet(targets.into_iter().map(|t| normalize_literal_key(&t, true)).collect())
            };
            Self { min_len, max_len, ignore_case, kind }
        }

        /// Ports the matcher returned by `toLiteralBraces` in `src/vs/base/common/glob.ts`.
        fn matches(&self, path: &str) -> bool {
            let len = utf16_len(path);
            if len < self.min_len || len > self.max_len {
                return false;
            }
            match &self.kind {
                LiteralBracesKind::ExactSet(set) => {
                    if set.contains(path) {
                        return true;
                    }
                    path.contains('\\') && set.contains(&path.replace('\\', "/"))
                }
                LiteralBracesKind::AsciiUpper { exact, upper } => {
                    if exact.contains(path) {
                        return true;
                    }
                    if !path.is_ascii() {
                        return false;
                    }
                    let normalized = if path.contains('\\') {
                        std::borrow::Cow::Owned(path.replace('\\', "/"))
                    } else {
                        std::borrow::Cow::Borrowed(path)
                    };
                    upper.contains(&normalized.to_ascii_uppercase())
                }
                LiteralBracesKind::NormalizedSet(set) => set.contains(&normalize_literal_key(path, true)),
                LiteralBracesKind::Bucketed(buckets) => {
                    let has_non_ascii = self.ignore_case && matches!(buckets.keys().next(), Some(k) if !k.is_ascii());
                    let key = lookup_key(path, self.ignore_case, has_non_ascii || !path.is_ascii());
                    let Some(candidates) = buckets.get(&key) else {
                        return false;
                    };
                    candidates.iter().any(|candidate| matches_literal(candidate, path, self.ignore_case))
                }
            }
        }
    }

    /// Ports `getLookupKey` inside `toLiteralBraces` in `src/vs/base/common/glob.ts`.
    fn lookup_key(value: &str, ignore_case: bool, use_unicode_key: bool) -> String {
        if !ignore_case {
            return value.replace('\\', "/");
        }
        if !use_unicode_key && value.is_ascii() {
            return value.replace('\\', "/").to_ascii_uppercase();
        }
        normalize_literal_key(value, true)
    }
}

#[cfg(test)]
mod tests;
