// SPDX-License-Identifier: MIT

package lint

import (
	"bytes"
	"fmt"
	"sort"
	"strings"

	"github.com/yuin/goldmark/ast"
	east "github.com/yuin/goldmark/extension/ast"
	"github.com/yuin/goldmark/text"
)

// A TerselyMark is one part of the structure of a Markdown document, at the line where it starts.
type TerselyMark struct {
	Line int    `json:"line"`
	Key  string `json:"key"`
}

// TerselyShape returns the structure of a Markdown document without its prose, in the order of the document.
//
// The structure holds each block with its depth and its kind, and the text of each block of code, math or HTML.
// It also holds the inline parts that a rewrite of the prose must keep.
// These are inline code, the targets of links and images, inline HTML, inline math and hard line breaks.
// The key of a block ends with its inline parts, sorted, because a rewrite can move them within the block.
// Plain text, emphasis, the text of a link and soft line breaks are prose, so they are not in the structure.
func TerselyShape(content string) []TerselyMark {
	src := []byte(content)
	root := goldMd.Parser().Parse(text.NewReader(src))
	starts := lineStarts(src)
	lineOf := func(offset int) int { return sort.SearchInts(starts, offset+1) }

	var marks []TerselyMark
	var inline []string
	line := 1
	flush := func() {
		if len(inline) > 0 && len(marks) > 0 {
			sort.Strings(inline)
			marks[len(marks)-1].Key += " | " + strings.Join(inline, " | ")
		}
		inline = nil
	}
	depth := 0
	_ = ast.Walk(root, func(n ast.Node, entering bool) (ast.WalkStatus, error) {
		if n.Kind() == ast.KindDocument {
			return ast.WalkContinue, nil
		}
		if n.Type() != ast.TypeBlock {
			if entering {
				if key := inlineKey(n, src); key != "" {
					inline = append(inline, key)
				}
			}
			return ast.WalkContinue, nil
		}
		if !entering {
			depth--
			return ast.WalkContinue, nil
		}
		flush()
		if at := firstOffset(n); at >= 0 {
			line = lineOf(at)
		}
		marks = append(marks, TerselyMark{line, fmt.Sprintf("%d %s", depth, blockKey(n, src))})
		depth++
		return ast.WalkContinue, nil
	})
	flush()
	return marks
}

// lineStarts returns the offset of the start of each line.
func lineStarts(src []byte) []int {
	starts := []int{0}
	for i, b := range src {
		if b == '\n' {
			starts = append(starts, i+1)
		}
	}
	return starts
}

// firstOffset returns the offset of the first line of a block, or of the first block within it, or -1.
func firstOffset(n ast.Node) int {
	if lines := n.Lines(); lines != nil && lines.Len() > 0 {
		return lines.At(0).Start
	}
	for c := n.FirstChild(); c != nil; c = c.NextSibling() {
		if c.Type() == ast.TypeBlock {
			if at := firstOffset(c); at >= 0 {
				return at
			}
		}
	}
	return -1
}

// linesOf returns the text of the lines of a block.
func linesOf(n ast.Node, src []byte) string {
	var buf bytes.Buffer
	lines := n.Lines()
	for i := 0; i < lines.Len(); i++ {
		seg := lines.At(i)
		buf.Write(seg.Value(src))
	}
	return buf.String()
}

// blockKey names a block by its kind and by what a rewrite of the prose must keep in it.
func blockKey(n ast.Node, src []byte) string {
	kind := n.Kind().String()
	switch b := n.(type) {
	case *ast.Heading:
		return fmt.Sprintf("%s %d", kind, b.Level)
	case *ast.List:
		return fmt.Sprintf("%s ordered=%t tight=%t", kind, b.IsOrdered(), b.IsTight)
	case *ast.FencedCodeBlock:
		info := ""
		if b.Info != nil {
			info = string(b.Info.Segment.Value(src))
		}
		return fmt.Sprintf("%s %q %q", kind, info, linesOf(n, src))
	case *ast.CodeBlock, *displayMath:
		return fmt.Sprintf("%s %q", kind, linesOf(n, src))
	case *ast.HTMLBlock:
		raw := linesOf(n, src)
		if b.HasClosure() {
			raw += string(b.ClosureLine.Value(src))
		}
		return fmt.Sprintf("%s %q", kind, raw)
	case *east.Table:
		aligns := make([]string, len(b.Alignments))
		for i, a := range b.Alignments {
			aligns[i] = a.String()
		}
		return fmt.Sprintf("%s %s", kind, strings.Join(aligns, ","))
	case *east.TableRow, *east.TableHeader:
		return fmt.Sprintf("%s cells=%d", kind, n.ChildCount())
	case *east.Footnote:
		return fmt.Sprintf("%s %q", kind, b.Ref)
	}
	return kind
}

// inlineKey names an inline part that a rewrite of the prose must keep, or returns "" for prose.
func inlineKey(n ast.Node, src []byte) string {
	kind := n.Kind().String()
	switch b := n.(type) {
	case *ast.Text:
		if b.HardLineBreak() {
			return "hard break"
		}
	case *ast.CodeSpan, *inlineMath:
		var buf bytes.Buffer
		for c := n.FirstChild(); c != nil; c = c.NextSibling() {
			if t, ok := c.(*ast.Text); ok {
				buf.Write(t.Segment.Value(src))
			}
		}
		// CommonMark renders a line ending in inline code as a space, so a reflow can join the lines of inline code.
		return fmt.Sprintf("%s %q", kind, strings.ReplaceAll(buf.String(), "\n", " "))
	case *ast.Link:
		return fmt.Sprintf("%s %q %q", kind, b.Destination, b.Title)
	case *ast.Image:
		return fmt.Sprintf("%s %q %q", kind, b.Destination, b.Title)
	case *ast.AutoLink:
		return fmt.Sprintf("%s %q", kind, b.URL(src))
	case *ast.RawHTML:
		var buf bytes.Buffer
		for i := 0; i < b.Segments.Len(); i++ {
			seg := b.Segments.At(i)
			buf.Write(seg.Value(src))
		}
		return fmt.Sprintf("%s %q", kind, buf.String())
	case *east.FootnoteLink:
		return fmt.Sprintf("%s %d", kind, b.Index)
	}
	return ""
}
