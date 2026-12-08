// SPDX-License-Identifier: MIT

package lint

import (
	"fmt"
	"reflect"
	"strings"
	"testing"

	"github.com/yuin/goldmark/ast"

	"github.com/vale-cli/vale/v3/internal/nlp"
)

func TestTerselyMapJoinsTheRunsOfABlock(t *testing.T) {
	cases := []struct {
		name  string
		block nlp.Block
		want  [][3]int
	}{
		{"one offset", nlp.Block{Text: "abcdef", Offset: 10}, [][3]int{{0, 10, 6}}},
		{"empty text", nlp.Block{Offset: 3}, [][3]int{}},
		{"runs with a gap", nlp.Block{Text: "ab cd", Offset: -1, Runs: []nlp.Run{{At: 0, Src: 5, N: 2}, {At: 3, Src: 20, N: 2}}}, [][3]int{{0, 5, 2}, {3, 20, 2}}},
		{"runs that continue", nlp.Block{Text: "abcd", Offset: -1, Runs: []nlp.Run{{At: 0, Src: 5, N: 2}, {At: 2, Src: 7, N: 2}}}, [][3]int{{0, 5, 4}}},
		{"run past the text", nlp.Block{Text: "abc", Offset: -1, Runs: []nlp.Run{{At: 1, Src: 9, N: 8}}}, [][3]int{{1, 9, 2}}},
	}
	for _, c := range cases {
		if got := terselyMap(&c.block); !reflect.DeepEqual(got, c.want) {
			t.Errorf("%s: got %v, want %v", c.name, got, c.want)
		}
	}
}

// mapByByte is the definition of the map: `SourceOffset` for each byte of the text.
func mapByByte(b *nlp.Block) [][3]int {
	out := [][3]int{}
	for i := 0; i < len(b.Text); i++ {
		src := b.SourceOffset(i)
		if src < 0 {
			continue
		}
		if n := len(out); n > 0 && out[n-1][0]+out[n-1][2] == i && out[n-1][1]+out[n-1][2] == src {
			out[n-1][2]++
			continue
		}
		out = append(out, [3]int{i, src, 1})
	}
	return out
}

// The walker of Vale builds the runs of a block.
// If they lie out of order or overlap, the pass over the runs differs from `SourceOffset`, and this test fails.
func TestTerselyMapAgreesWithSourceOffsetOnTheBlocksOfVale(t *testing.T) {
	docs := map[string]string{
		"a.md":  terselySample + "\n> quoted **bold** line\n> wraps here, and `code` too.\n\n- item with <b>html</b> inside\n  wrapped line of the item\n\nSome *emphasis* and a [link](http://example.com) in text.\nAnother line of the same paragraph.\n",
		"a.rst": "Title\n=====\n\nA paragraph with :ref:`a title <label>` inside\nand a second line.\n\n* item one\n  continues here\n",
		"a.cpp": "/*\n * The first line of a block comment.\n * The second line, which goes on.\n */\nint x;\n",
	}
	l := terselyLinter(t)
	for name, content := range docs {
		var blocks []nlp.Block
		l.BlockHook = func(b nlp.Block) { blocks = append(blocks, b) }
		if _, err := l.LintStringAs(content, name); err != nil {
			t.Fatal(err)
		}
		l.BlockHook = nil
		runs := 0
		for i := range blocks {
			b := &blocks[i]
			runs += len(b.Runs)
			if got, want := terselyMap(b), mapByByte(b); !reflect.DeepEqual(got, want) {
				t.Errorf("%s: block %q: got %v, want %v", name, b.Text, got, want)
			}
		}
		if runs == 0 && name != "a.cpp" {
			t.Errorf("%s: no block has runs", name)
		}
	}
}

func TestTerselyMapOfABlockWithManyRuns(t *testing.T) {
	const lines = 5000
	var text strings.Builder
	var runs []nlp.Run
	for i := 0; i < lines; i++ {
		runs = append(runs, nlp.Run{At: text.Len(), Src: i*20 + 3, N: 9})
		text.WriteString("line text\n")
	}
	b := nlp.Block{Text: text.String(), Offset: -1, Runs: runs}
	got := terselyMap(&b)
	if len(got) != lines || got[0] != [3]int{0, 3, 9} || got[lines-1] != [3]int{(lines - 1) * 10, (lines-1)*20 + 3, 9} {
		t.Fatalf("got %d runs, first %v", len(got), got[0])
	}
	if want := mapByByte(&b); !reflect.DeepEqual(got, want) {
		t.Fatal("the pass over the runs differs from the byte by byte map")
	}
}

func TestTerselyParagraphIndexFindsTheParagraphOfAPlace(t *testing.T) {
	nodes := []ast.Node{ast.NewParagraph(), ast.NewParagraph(), ast.NewParagraph(), ast.NewParagraph()}
	spans := [][2]int{{0, 5}, {5, 5}, {6, 10}, {12, 20}}
	x, err := newParagraphIndex(nodes, func(n ast.Node) (int, int) {
		for i, m := range nodes {
			if m == n {
				return spans[i][0], spans[i][1]
			}
		}
		return 0, 0
	})
	if err != nil {
		t.Fatal(err)
	}
	for at, i := range map[int]int{0: 0, 4: 0, 6: 2, 9: 2, 12: 3, 19: 3} {
		if x.find(at) != nodes[i] {
			t.Errorf("place %d is not paragraph %d", at, i)
		}
	}
	for _, at := range []int{-1, 5, 10, 11, 20, 30} {
		if x.find(at) != nil {
			t.Errorf("place %d holds a paragraph", at)
		}
	}
}

func TestTerselyParagraphIndexFailsOnParagraphsOutOfOrder(t *testing.T) {
	nodes := []ast.Node{ast.NewParagraph(), ast.NewParagraph()}
	spans := [][2]int{{0, 10}, {5, 8}}
	_, err := newParagraphIndex(nodes, func(n ast.Node) (int, int) {
		if n == nodes[0] {
			return spans[0][0], spans[0][1]
		}
		return spans[1][0], spans[1][1]
	})
	if err == nil {
		t.Fatal("overlapping paragraphs gave no error")
	}
}

// The parse of goldmark gives the paragraphs in order, for lists, quotes, front matter and HTML.
func TestTerselyReadsTheParagraphsOfMarkdownInOrder(t *testing.T) {
	content := "---\ntitle: x\n---\n\n" + terselySample + "\n> a quote\n>\n> - an item in it\n\n<div>\n\nraw html\n\n</div>\n\n1. one\n\n   two\n"
	if _, err := terselyLinter(t).TerselyRead("a.md", content); err != nil {
		t.Fatal(err)
	}
}

func TestTerselyListWithManyItems(t *testing.T) {
	const n = 3000
	var md strings.Builder
	for i := 0; i < n; i++ {
		fmt.Fprintf(&md, "- Item number %d is here.\n", i)
	}
	doc, err := terselyLinter(t).TerselyRead("a.md", md.String())
	if err != nil {
		t.Fatal(err)
	}
	if len(doc.Lists) != 1 || len(doc.Blocks) != n {
		t.Fatalf("%d lists, %d blocks", len(doc.Lists), len(doc.Blocks))
	}
	for i, item := range doc.Lists[0].Items {
		if item != i {
			t.Fatalf("item %d holds block %d", i, item)
		}
	}
	if len(doc.Lists[0].Items) != n || doc.Lists[0].Lead != -1 {
		t.Fatalf("%d items, lead %d", len(doc.Lists[0].Items), doc.Lists[0].Lead)
	}
}
