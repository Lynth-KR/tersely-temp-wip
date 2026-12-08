#!/bin/sh
set -eu
d=$(mktemp -d); cd "$d"
cat > a.go <<'EOC'
// Package a adds numbers.
//
// # Usage
//
//	a.Add(1, 2)
//
// [x]: https://example.org
package a

// Add adds two numbers.
func Add(a, b int) int { return a + b }
EOC
go version
cat > doc.go <<'EOC'
package main

import (
	"fmt"
	"go/doc/comment"
)

func main() {
	d := (&comment.Parser{}).Parse("Adds numbers.\n\n\tcode\n")
	fmt.Printf("%d blocks\n", len(d.Content))
}
EOC
go run doc.go | grep -q '2 blocks' && echo "SMOKE OK go/doc/comment"
