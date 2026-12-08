// SPDX-License-Identifier: MIT
//! Computes sequence differences and unified diff patches.

use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::hash::Hash;

/// Edit operation tag between two sequences.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tag {
    Equal,
    Replace,
    Delete,
    Insert,
}

/// Range mapping between slices `a[i1..i2]` and `b[j1..j2]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Opcode {
    pub(crate) tag: Tag,
    pub(crate) i1: usize,
    pub(crate) i2: usize,
    pub(crate) j1: usize,
    pub(crate) j2: usize,
}

fn find_longest_match<T: Eq + Hash>(
    seq_a: &[T],
    b2j: &HashMap<&T, Vec<usize>>,
    a_lo: usize,
    a_hi: usize,
    b_lo: usize,
    b_hi: usize,
) -> (usize, usize, usize) {
    let (mut best_i, mut best_j, mut best_size) = (a_lo, b_lo, 0usize);
    let mut j2len: HashMap<usize, usize> = HashMap::new();

    for (offset, item) in seq_a[a_lo..a_hi].iter().enumerate() {
        let a_idx = a_lo + offset;
        let mut new_j2len: HashMap<usize, usize> = HashMap::new();
        if let Some(indices) = b2j.get(item) {
            for &b_idx in indices {
                if b_idx < b_lo {
                    continue;
                }
                if b_idx >= b_hi {
                    break;
                }
                let prev = if b_idx > 0 { j2len.get(&(b_idx - 1)).copied().unwrap_or(0) } else { 0 };
                let match_len = prev + 1;
                new_j2len.insert(b_idx, match_len);
                if match_len > best_size {
                    best_i = a_idx + 1 - match_len;
                    best_j = b_idx + 1 - match_len;
                    best_size = match_len;
                }
            }
        }
        j2len = new_j2len;
    }

    (best_i, best_j, best_size)
}

/// Returns matching `(i, j, size)` triples terminated by `(seq_a.len(), seq_b.len(), 0)`.
pub(crate) fn matching_blocks<T: Eq + Hash>(seq_a: &[T], seq_b: &[T]) -> Vec<(usize, usize, usize)> {
    let mut b2j: HashMap<&T, Vec<usize>> = HashMap::new();
    for (b_idx, item) in seq_b.iter().enumerate() {
        b2j.entry(item).or_default().push(b_idx);
    }

    let mut queue = VecDeque::from([(0usize, seq_a.len(), 0usize, seq_b.len())]);
    let mut raw_blocks = Vec::new();
    while let Some((a_lo, a_hi, b_lo, b_hi)) = queue.pop_front() {
        let (match_i, match_j, match_len) = find_longest_match(seq_a, &b2j, a_lo, a_hi, b_lo, b_hi);
        if match_len > 0 {
            raw_blocks.push((match_i, match_j, match_len));
            if a_lo < match_i && b_lo < match_j {
                queue.push_back((a_lo, match_i, b_lo, match_j));
            }
            if match_i + match_len < a_hi && match_j + match_len < b_hi {
                queue.push_back((match_i + match_len, a_hi, match_j + match_len, b_hi));
            }
        }
    }
    raw_blocks.sort_unstable();

    let mut collapsed = Vec::with_capacity(raw_blocks.len() + 1);
    let (mut i1, mut j1, mut k1) = (0usize, 0usize, 0usize);
    for (i2, j2, k2) in raw_blocks {
        if i1 + k1 == i2 && j1 + k1 == j2 {
            k1 += k2;
        } else {
            if k1 > 0 {
                collapsed.push((i1, j1, k1));
            }
            (i1, j1, k1) = (i2, j2, k2);
        }
    }
    if k1 > 0 {
        collapsed.push((i1, j1, k1));
    }
    collapsed.push((seq_a.len(), seq_b.len(), 0));
    collapsed
}

/// Returns opcodes converting `a` into `b`, matching `SequenceMatcher(autojunk=False).get_opcodes()`.
pub(crate) fn opcodes<T: Eq + Hash>(a: &[T], b: &[T]) -> Vec<Opcode> {
    let blocks = matching_blocks(a, b);
    let mut out = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    for (ai, bj, size) in blocks {
        let tag = match (i < ai, j < bj) {
            (true, true) => Some(Tag::Replace),
            (true, false) => Some(Tag::Delete),
            (false, true) => Some(Tag::Insert),
            (false, false) => None,
        };
        if let Some(tag) = tag {
            out.push(Opcode { tag, i1: i, i2: ai, j1: j, j2: bj });
        }
        i = ai + size;
        j = bj + size;
        if size > 0 {
            out.push(Opcode { tag: Tag::Equal, i1: ai, i2: i, j1: bj, j2: j });
        }
    }
    out
}

/// Splits `opcodes(a, b)` into hunks with up to `n` lines of surrounding context.
pub(crate) fn grouped_opcodes<T: Eq + Hash>(a: &[T], b: &[T], n: usize) -> Vec<Vec<Opcode>> {
    let mut codes = opcodes(a, b);
    if codes.is_empty() {
        codes.push(Opcode { tag: Tag::Equal, i1: 0, i2: 0, j1: 0, j2: 0 });
    }
    if let Some(first) = codes.first_mut()
        && first.tag == Tag::Equal
    {
        first.i1 = first.i1.max(first.i2.saturating_sub(n));
        first.j1 = first.j1.max(first.j2.saturating_sub(n));
    }
    if let Some(last) = codes.last_mut()
        && last.tag == Tag::Equal
    {
        last.i2 = last.i2.min(last.i1 + n);
        last.j2 = last.j2.min(last.j1 + n);
    }

    let nn = n + n;
    let mut groups = Vec::new();
    let mut group = Vec::new();
    for mut code in codes {
        if code.tag == Tag::Equal && code.i2 - code.i1 > nn {
            group.push(Opcode {
                tag: Tag::Equal,
                i1: code.i1,
                i2: code.i1.min(code.i2).saturating_add(n).min(code.i2),
                j1: code.j1,
                j2: code.j1.min(code.j2).saturating_add(n).min(code.j2),
            });
            groups.push(std::mem::take(&mut group));
            code.i1 = code.i2.saturating_sub(n);
            code.j1 = code.j2.saturating_sub(n);
        }
        group.push(code);
    }
    if !group.is_empty() && (group.len() != 1 || group[0].tag != Tag::Equal) {
        groups.push(group);
    }
    groups
}

fn format_range_unified(start: usize, stop: usize) -> String {
    let length = stop - start;
    if length == 1 {
        return format!("{}", start + 1);
    }
    let beginning = if length == 0 { start } else { start + 1 };
    format!("{beginning},{length}")
}

/// Splits `text` into lines while keeping trailing line breaks.
pub(crate) fn splitlines_keepends(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    let bytes = text.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 2;
            } else {
                i += 1;
            }
            lines.push(&text[start..i]);
            start = i;
        } else if bytes[i] == b'\n' {
            i += 1;
            lines.push(&text[start..i]);
            start = i;
        } else {
            i += 1;
        }
    }
    if start < bytes.len() {
        lines.push(&text[start..]);
    }
    lines
}

/// Formats a unified diff between `a` and `b`.
pub(crate) fn unified_diff(a: &[&str], b: &[&str], fromfile: &str, tofile: &str) -> String {
    let groups = grouped_opcodes(a, b, 3);
    if groups.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    let _ = writeln!(&mut out, "--- {fromfile}");
    let _ = writeln!(&mut out, "+++ {tofile}");
    for group in groups {
        let first = group[0];
        let last = group[group.len() - 1];
        let file1_range = format_range_unified(first.i1, last.i2);
        let file2_range = format_range_unified(first.j1, last.j2);
        let _ = writeln!(&mut out, "@@ -{file1_range} +{file2_range} @@");
        for op in group {
            match op.tag {
                Tag::Equal => {
                    for line in &a[op.i1..op.i2] {
                        out.push(' ');
                        out.push_str(line);
                    }
                }
                Tag::Replace | Tag::Delete => {
                    for line in &a[op.i1..op.i2] {
                        out.push('-');
                        out.push_str(line);
                    }
                    if op.tag == Tag::Replace {
                        for line in &b[op.j1..op.j2] {
                            out.push('+');
                            out.push_str(line);
                        }
                    }
                }
                Tag::Insert => {
                    for line in &b[op.j1..op.j2] {
                        out.push('+');
                        out.push_str(line);
                    }
                }
            }
        }
    }
    out
}

/// Returns the 1-based new line number of each non-equal opcode between `old` and `new`.
pub(crate) fn differences<T: Eq + Hash>(old: &[(usize, T)], new: &[(usize, T)]) -> Vec<usize> {
    let old_vals: Vec<&T> = old.iter().map(|(_, token)| token).collect();
    let new_vals: Vec<&T> = new.iter().map(|(_, token)| token).collect();
    opcodes(&old_vals, &new_vals)
        .into_iter()
        .filter(|op| op.tag != Tag::Equal)
        .map(|op| if new.is_empty() { 1 } else { new[op.j1.min(new.len() - 1)].0 })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_sequences_produce_empty_diff() {
        let a = ["one\n", "two\n"];
        assert_eq!(unified_diff(&a, &a, "a/x", "b/x"), "");
        assert_eq!(opcodes(&a, &a), vec![Opcode { tag: Tag::Equal, i1: 0, i2: 2, j1: 0, j2: 2 }]);
    }

    #[test]
    fn unified_diff_formats_grouped_hunks() {
        let old = splitlines_keepends("a\nb\nc\nd\ne\nf\ng\nh\ni\nj\n");
        let new = splitlines_keepends("a\nx\nc\nd\ne\nf\ng\nh\ni\ny\n");
        let diff = unified_diff(&old, &new, "a/f.txt", "b/f.txt");
        let expected = "\
--- a/f.txt
+++ b/f.txt
@@ -1,5 +1,5 @@
 a
-b
+x
 c
 d
 e
@@ -7,4 +7,4 @@
 g
 h
 i
-j
+y
";
        assert_eq!(diff, expected);
    }

    #[test]
    fn unified_diff_handles_empty_to_nonempty_and_no_trailing_newline() {
        let empty: Vec<&str> = Vec::new();
        let added = splitlines_keepends("hello");
        assert_eq!(unified_diff(&empty, &added, "a/f", "b/f"), "--- a/f\n+++ b/f\n@@ -0,0 +1 @@\n+hello");
    }
}
