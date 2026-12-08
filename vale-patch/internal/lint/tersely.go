// SPDX-License-Identifier: MIT

package lint

import (
	"fmt"
	"sort"
	"strings"
	"sync"
	"unicode"
	"unicode/utf8"

	"github.com/yuin/goldmark/ast"
	"github.com/yuin/goldmark/parser"
	"github.com/yuin/goldmark/text"

	"github.com/vale-cli/vale/v3/internal/core"
	"github.com/vale-cli/vale/v3/internal/nlp"
)

// A TerselyDoc is what Vale reads in a Markdown document.
// It holds the blocks that the rules of Vale get, the sentences of each block, the lists and the alerts.
//
// Tersely judges its rules of structure on these blocks.
// So Tersely reads the same text with the same structure as the rules of Vale.
// Every position is a byte offset: into the block text, or into the document.
type TerselyDoc struct {
	Name   string         `json:"name"`
	Alerts []core.Alert   `json:"alerts"`
	Blocks []TerselyBlock `json:"blocks"`
	Lists  []TerselyList  `json:"lists"`
	// HTML holds the start and the end of each HTML block of the document.
	HTML [][2]int `json:"html"`
	// InlineHTML holds the start and the end of each piece of inline HTML, such as a comment after the text of a line.
	InlineHTML [][2]int `json:"inline_html"`
}

// A TerselyBlock is a block of prose that Vale gives its rules.
type TerselyBlock struct {
	Scope string `json:"scope"`
	Text  string `json:"text"`
	// Map holds runs of the text, as the start in the text, the start in the document and the length.
	// A byte of the text outside every run, such as the mask of inline code, has no place in the document.
	Map [][3]int `json:"map"`
	// Sentences holds the start and the end of each sentence in the text, as the segmenter of Vale splits the text.
	Sentences [][2]int `json:"sentences"`
}

// A TerselyList is a list of the document, with the blocks around it.
type TerselyList struct {
	Ordered bool `json:"ordered"`
	Tight   bool `json:"tight"`
	// Depth counts the lists that hold the list.
	Depth int `json:"depth"`
	// Lead is the last block of the paragraph right before the list, or -1.
	Lead int `json:"lead"`
	// Items holds the first block of the first paragraph of each item, or -1 for an item that does not open with a
	// paragraph.
	Items []int `json:"items"`
}

// terselyLang is the language of the sentences: Tersely reads English only.
const terselyLang = "en"

// TerselyWorker shares the initialized rules and keeps a separate block hook and scope cache.
func (l *Linter) TerselyWorker() *Linter {
	return &Linter{
		Manager:   l.Manager,
		nonGlobal: l.nonGlobal,
		inScope:   &sync.Map{},
	}
}

// TerselyRead lints a document, and returns its blocks, its sentences, its lists and its alerts.
// The extension of name tells how Vale reads it.
//
// The linter must not be in use elsewhere while this runs, because the blocks come through its `BlockHook`.
func (l *Linter) TerselyRead(name, content string) (TerselyDoc, error) {
	doc := TerselyDoc{Name: name, Alerts: []core.Alert{}, Blocks: []TerselyBlock{}, Lists: []TerselyList{}, HTML: [][2]int{}, InlineHTML: [][2]int{}}

	var mu sync.Mutex
	var blocks []nlp.Block
	previous := l.BlockHook
	l.BlockHook = func(b nlp.Block) {
		if b.Scope == "text" || strings.HasPrefix(b.Scope, "text.") {
			mu.Lock()
			blocks = append(blocks, b)
			mu.Unlock()
		}
	}
	defer func() { l.BlockHook = previous }()

	files, err := l.LintStringAs(content, name)
	if err != nil {
		return doc, err
	}
	for _, f := range files {
		doc.Alerts = append(doc.Alerts, f.SortedAlerts()...)
	}
	for i := range blocks {
		doc.Blocks = append(doc.Blocks, terselyBlock(&blocks[i]))
	}

	f, err := core.NewFileFromContent(content, name, l.Manager.Config)
	if err != nil {
		return doc, err
	}
	if f.NormedExt != ".md" {
		return doc, nil
	}
	if err = l.terselyStructure(f, &doc); err != nil {
		return doc, err
	}
	return doc, nil
}

// terselyMap returns the runs of the text of b that have a place, as `SourceOffset` gives them.
func terselyMap(b *nlp.Block) [][3]int {
	out := [][3]int{}
	add := func(at, src, n int) {
		if k := len(out); k > 0 && out[k-1][0]+out[k-1][2] == at && out[k-1][1]+out[k-1][2] == src {
			out[k-1][2] += n
			return
		}
		out = append(out, [3]int{at, src, n})
	}
	size := len(b.Text)
	if b.Offset >= 0 {
		if size > 0 {
			add(0, b.Offset, size)
		}
		return out
	}
	// The walker of Vale records runs in order and apart, so no run takes a byte from an earlier one.
	for _, r := range b.Runs {
		lo, hi := max(r.At, 0), min(r.At+r.N, size)
		if lo < hi {
			add(lo, r.Src+(lo-r.At), hi-lo)
		}
	}
	return out
}

func terselyBlock(b *nlp.Block) TerselyBlock {
	out := TerselyBlock{Scope: b.Scope, Text: b.Text, Map: [][3]int{}, Sentences: [][2]int{}}
	out.Map = terselyMap(b)
	// The same steps as the sentences of `nlp.Info.doNLP`: each piece of the segmenter without its spaces, found in order
	// in the text.
	cursor := 0
	for _, s := range nlp.Segment(terselyLang, b.Text) {
		s = strings.TrimSpace(s)
		if s == "" {
			continue
		}
		i := strings.Index(b.Text[cursor:], s)
		if i < 0 {
			continue
		}
		start := cursor + i
		cursor = start + len(s)
		out.Sentences = append(out.Sentences, [2]int{start, cursor})
	}
	return out
}

// firstPlace returns the place in the document of the first byte of the block that is not a space and has a place, or
// -1.
func firstPlace(b TerselyBlock) int {
	for _, run := range b.Map {
		for k := 0; k < run[2]; k++ {
			r, _ := utf8.DecodeRuneInString(b.Text[run[0]+k:])
			if !unicode.IsSpace(r) {
				return run[1] + k
			}
		}
	}
	return -1
}

// terselyStructure adds the lists and the HTML blocks of a Markdown document, from the parse that Vale renders and
// walks.
func (l *Linter) terselyStructure(f *core.File, doc *TerselyDoc) error {
	s, err := l.Transform(f)
	if err != nil {
		return err
	}
	place, err := transformPlaces(f.Content, s)
	if err != nil {
		return fmt.Errorf("%s: %w", f.Path, err)
	}

	src := []byte(s)
	root := goldMd.Parser().Parse(text.NewReader(src), parser.WithContext(l.mystContext()))

	// The blocks of each paragraph, by the place of the paragraph.
	type span struct{ start, end int }
	paragraphs := map[ast.Node]span{}
	var order []ast.Node
	_ = ast.Walk(root, func(n ast.Node, entering bool) (ast.WalkStatus, error) {
		if !entering {
			return ast.WalkContinue, nil
		}
		switch n.Kind() {
		case ast.KindParagraph, ast.KindTextBlock:
			if lines := n.Lines(); lines.Len() > 0 {
				paragraphs[n] = span{place(lines.At(0).Start), place(lines.At(lines.Len() - 1).Stop)}
				order = append(order, n)
			}
		case ast.KindHTMLBlock:
			lines := n.Lines()
			if lines.Len() > 0 {
				end := lines.At(lines.Len() - 1).Stop
				if h, ok := n.(*ast.HTMLBlock); ok && h.HasClosure() {
					end = h.ClosureLine.Stop
				}
				doc.HTML = append(doc.HTML, [2]int{place(lines.At(0).Start), place(end)})
			}
		case ast.KindRawHTML:
			if segments := n.(*ast.RawHTML).Segments; segments.Len() > 0 {
				start, end := segments.At(0).Start, segments.At(segments.Len()-1).Stop
				doc.InlineHTML = append(doc.InlineHTML, [2]int{place(start), place(end)})
			}
		}
		return ast.WalkContinue, nil
	})

	index, err := newParagraphIndex(order, func(n ast.Node) (int, int) { p := paragraphs[n]; return p.start, p.end })
	if err != nil {
		return fmt.Errorf("%s: %w", f.Path, err)
	}
	owned := map[ast.Node][]int{}
	for i, b := range doc.Blocks {
		at := firstPlace(b)
		if at < 0 {
			continue
		}
		if n := index.find(at); n != nil {
			owned[n] = append(owned[n], i)
		}
	}
	paragraph := func(n ast.Node) bool {
		if n == nil {
			return false
		}
		_, ok := paragraphs[n]
		return ok
	}

	_ = ast.Walk(root, func(n ast.Node, entering bool) (ast.WalkStatus, error) {
		list, ok := n.(*ast.List)
		if !entering || !ok {
			return ast.WalkContinue, nil
		}
		out := TerselyList{Ordered: list.IsOrdered(), Tight: list.IsTight, Lead: -1, Items: []int{}}
		for p := n.Parent(); p != nil; p = p.Parent() {
			if p.Kind() == ast.KindList {
				out.Depth++
			}
		}
		if prev := n.PreviousSibling(); paragraph(prev) && len(owned[prev]) > 0 {
			out.Lead = owned[prev][len(owned[prev])-1]
		}
		for item := n.FirstChild(); item != nil; item = item.NextSibling() {
			first := item.FirstChild()
			if paragraph(first) && len(owned[first]) > 0 {
				out.Items = append(out.Items, owned[first][0])
			} else {
				out.Items = append(out.Items, -1)
			}
		}
		doc.Lists = append(doc.Lists, out)
		return ast.WalkContinue, nil
	})
	return nil
}

// A paragraphIndex finds the paragraph of a document that holds a place.
type paragraphIndex struct {
	nodes      []ast.Node
	start, end []int
}

// newParagraphIndex indexes the paragraphs of `order`.
// The parse of a document gives them in order and apart, and the index fails when two of them are not.
func newParagraphIndex(order []ast.Node, span func(ast.Node) (int, int)) (*paragraphIndex, error) {
	x := &paragraphIndex{}
	for _, n := range order {
		start, end := span(n)
		if start >= end {
			continue
		}
		if k := len(x.end); k > 0 && start < x.end[k-1] {
			return nil, fmt.Errorf("paragraphs out of order at place %d", start)
		}
		x.nodes = append(x.nodes, n)
		x.start = append(x.start, start)
		x.end = append(x.end, end)
	}
	return x, nil
}

// find returns the paragraph with start <= at < end, or nil.
func (x *paragraphIndex) find(at int) ast.Node {
	k := sort.Search(len(x.start), func(k int) bool { return x.start[k] > at }) - 1
	if k >= 0 && at < x.end[k] {
		return x.nodes[k]
	}
	return nil
}

// transformPlaces returns the function that takes a place in the text that `Transform` made from content to its place
// in content.
//
// With no ignore patterns, the transform only puts front matter in a code block.
// Any other change moves places in a way that this function does not know, so it is an error.
func transformPlaces(content, s string) (func(int) int, error) {
	if s == content {
		return func(i int) int { return i }, nil
	}
	m := reFrontMatter.FindStringSubmatchIndex(content)
	if m == nil {
		return nil, fmt.Errorf("Tersely reads no BlockIgnores, TokenIgnores or CommentDelimiters")
	}
	open, closing := "\n```\n", "\n```\n"
	body := content[m[2]:m[3]]
	if s != content[:m[0]]+open+body+closing+content[m[1]:] {
		return nil, fmt.Errorf("Tersely reads no BlockIgnores, TokenIgnores or CommentDelimiters")
	}
	bodyStart := m[0] + len(open)
	bodyEnd := bodyStart + len(body)
	after := bodyEnd + len(closing)
	return func(i int) int {
		switch {
		case i < bodyStart:
			return m[0]
		case i < bodyEnd:
			return m[2] + (i - bodyStart)
		case i < after:
			return m[3]
		default:
			return m[1] + (i - after)
		}
	}, nil
}
