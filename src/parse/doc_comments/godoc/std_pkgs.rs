// SPDX-License-Identifier: MIT AND BSD-3-Clause
//! This module defines single-element package names of the Go standard library for Go doc links.
//!
//! It ports `stdPkgs` in `go/doc/comment/std.go` (Go 1.27.4).

/// This slice contains single-element import paths of the Go 1.27.4 standard library.
/// This slice lists these paths in sorted order for binary search.
/// It ports `stdPkgs` in `go/doc/comment/std.go`.
pub(super) const STD_PKGS: &[&str] = &[
    "bufio", "bytes", "cmp", "context", "crypto", "embed", "encoding", "errors", "expvar", "flag", "fmt", "hash",
    "html", "image", "io", "iter", "log", "maps", "math", "mime", "net", "os", "path", "plugin", "reflect", "regexp",
    "runtime", "slices", "sort", "strconv", "strings", "structs", "sync", "syscall", "testing", "time", "unicode",
    "unique", "unsafe", "uuid", "weak",
];
