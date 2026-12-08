// SPDX-License-Identifier: MIT

package lint

import (
	"reflect"
	"testing"
)

func shapeKeys(content string) []string {
	var keys []string
	for _, m := range TerselyShape(content) {
		keys = append(keys, m.Key)
	}
	return keys
}

// A rewrite of the prose keeps the structure.
// It can change the words, the emphasis and the soft line breaks, and move inline parts within their block.
func TestTerselyShapeIgnoresProse(t *testing.T) {
	before := "# Title\n\nA **bold** claim with `some\ncode` and a [link](http://a.example).\nIt wraps here.\n\n- one\n- two\n"
	after := "# Title\n\nSee [the page](http://a.example) for `some code`, a plain claim that wraps nowhere.\n\n- one item\n- two\n"
	if got, want := shapeKeys(after), shapeKeys(before); !reflect.DeepEqual(got, want) {
		t.Errorf("structure changed:\n got %q\nwant %q", got, want)
	}
}

// Each change of the structure changes the shape.
func TestTerselyShapeSeesStructure(t *testing.T) {
	base := "# Title\n\nText with `code` and [a link](http://a.example).  \nA hard break before.\n\n- one\n- two\n\n```go\nx := 1\n```\n\n| a | b |\n|---|--:|\n| 1 | 2 |\n"
	cases := map[string]string{
		"heading level": "## Title\n\nText with `code` and [a link](http://a.example).  \nA hard break before.\n\n- one\n- two\n\n```go\nx := 1\n```\n\n| a | b |\n|---|--:|\n| 1 | 2 |\n",
		"inline code":   "# Title\n\nText with `kode` and [a link](http://a.example).  \nA hard break before.\n\n- one\n- two\n\n```go\nx := 1\n```\n\n| a | b |\n|---|--:|\n| 1 | 2 |\n",
		"link target":   "# Title\n\nText with `code` and [a link](http://b.example).  \nA hard break before.\n\n- one\n- two\n\n```go\nx := 1\n```\n\n| a | b |\n|---|--:|\n| 1 | 2 |\n",
		"hard break":    "# Title\n\nText with `code` and [a link](http://a.example).\nA hard break before.\n\n- one\n- two\n\n```go\nx := 1\n```\n\n| a | b |\n|---|--:|\n| 1 | 2 |\n",
		"list":          "# Title\n\nText with `code` and [a link](http://a.example).  \nA hard break before.\n\n1. one\n2. two\n\n```go\nx := 1\n```\n\n| a | b |\n|---|--:|\n| 1 | 2 |\n",
		"code block":    "# Title\n\nText with `code` and [a link](http://a.example).  \nA hard break before.\n\n- one\n- two\n\n```go\nx := 2\n```\n\n| a | b |\n|---|--:|\n| 1 | 2 |\n",
		"alignment":     "# Title\n\nText with `code` and [a link](http://a.example).  \nA hard break before.\n\n- one\n- two\n\n```go\nx := 1\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n",
		"lost item":     "# Title\n\nText with `code` and [a link](http://a.example).  \nA hard break before.\n\n- one two\n\n```go\nx := 1\n```\n\n| a | b |\n|---|--:|\n| 1 | 2 |\n",
	}
	want := shapeKeys(base)
	for name, changed := range cases {
		if got := shapeKeys(changed); reflect.DeepEqual(got, want) {
			t.Errorf("%s: the shape did not change: %q", name, got)
		}
	}
}

// Each mark starts at the line of its block, and the key of a block ends with its inline parts.
func TestTerselyShapeLines(t *testing.T) {
	got := TerselyShape("Para one.\n\n> Quote with `x` and <b>.\n")
	want := []TerselyMark{
		{1, "0 Paragraph"},
		{3, "0 Blockquote"},
		{3, `1 Paragraph | CodeSpan "x" | RawHTML "<b>"`},
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("got %v, want %v", got, want)
	}
}
