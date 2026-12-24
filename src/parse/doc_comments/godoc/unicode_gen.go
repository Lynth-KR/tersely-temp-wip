// SPDX-License-Identifier: MIT
//go:build ignore

// This program writes `unicode.rs`, which contains the tables of the Unicode classes that the reader of Go doc comments
// uses.
// Run `go run unicode_gen.go > unicode.rs` in this directory with the Go version that `unicode.rs` names.
package main

import (
	"fmt"
	"runtime"
	"unicode"
)

// ranges returns the runs of consecutive code points that `is` accepts.
func ranges(is func(rune) bool) [][2]rune {
	var found [][2]rune
	for c := rune(0); c <= unicode.MaxRune; c++ {
		if !is(c) {
			continue
		}
		if n := len(found); n > 0 && found[n-1][1] == c-1 {
			found[n-1][1] = c
		} else {
			found = append(found, [2]rune{c, c})
		}
	}
	return found
}

func table(name, doc string, is func(rune) bool) {
	fmt.Printf("/// The ranges of the code points that `%s` accepts.\n", doc)
	fmt.Printf("const %s: &[(u32, u32)] = &[\n", name)
	for _, r := range ranges(is) {
		fmt.Printf("    (0x%x, 0x%x),\n", r[0], r[1])
	}
	fmt.Print("];\n\n")
}

func function(name, table, doc string) {
	fmt.Printf("/// Reports whether `%s` accepts `c`.\n", doc)
	fmt.Printf("pub(super) fn %s(c: char) -> bool {\n    is_in_ranges(%s, c)\n}\n\n", name, table)
}

func main() {
	fmt.Print("// SPDX-License-Identifier: MIT AND BSD-3-Clause AND Unicode-3.0\n")
	fmt.Print("//! These tables contain the Unicode classes that the parser of Go doc comments tests.\n")
	fmt.Print("//! They are `unicode.IsLetter`, `unicode.IsUpper`, `unicode.IsDigit` and `unicode.IsPunct`.\n")
	fmt.Print("//!\n")
	fmt.Print("//! `unicode_gen.go` beside this file writes them from the standard library of Go.\n")
	fmt.Print("//! So they follow its Unicode version and not that of `regex`.\n\n")
	fmt.Printf("// The tables below are generated from the package `unicode` of %s, Unicode %s.\n", runtime.Version(), unicode.Version)
	table("LETTER", "unicode.IsLetter", unicode.IsLetter)
	table("UPPER", "unicode.IsUpper", unicode.IsUpper)
	table("DIGIT", "unicode.IsDigit", unicode.IsDigit)
	table("PUNCT", "unicode.IsPunct", unicode.IsPunct)
	fmt.Print(`fn is_in_ranges(ranges: &[(u32, u32)], c: char) -> bool {
    let code = u32::from(c);
    ranges
        .binary_search_by(|&(low, high)| {
            if code < low {
                std::cmp::Ordering::Greater
            } else if code > high {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

`)
	function("is_letter", "LETTER", "unicode.IsLetter")
	function("is_upper", "UPPER", "unicode.IsUpper")
	function("is_digit", "DIGIT", "unicode.IsDigit")
	function("is_punct", "PUNCT", "unicode.IsPunct")
}
