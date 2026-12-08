// SPDX-License-Identifier: MIT

package lint

import (
	"reflect"
	"strings"
	"testing"

	"github.com/vale-cli/vale/v3/internal/core"
)

func terselyLinter(t *testing.T) *Linter {
	t.Helper()
	cfg, err := core.NewConfig(&core.CLIFlags{IgnoreGlobal: true})
	if err != nil {
		t.Fatal(err)
	}
	cfg.AddStylesPath("../../testdata/styles")
	cfg.GBaseStyles = []string{"Vale"}
	cfg.MinAlertLevel = 0
	l, err := NewLinter(cfg)
	if err != nil {
		t.Fatal(err)
	}
	return l
}

const terselySample = `Lead sentence:
- item one
- item two

Lead after a blank line:

- item a
- item b

Text before. Second sentence on the same line.
A sentence that wraps
across two lines. Next one.

1. **Bold step.** Then the rest of the step.
2. Plain step
   continues here:
   - nested item
   - nested two
3. Third step.

A paragraph between lists.

- loose item, first paragraph.

  loose item, second paragraph.
- loose two.

Use ` + "`code.`" + ` here and *emphasis.* Next.

<!-- tersely: ignore Modals -->
`

func TestTerselyWorkersShareRulesAndKeepTheirOwnBlocks(t *testing.T) {
	base := terselyLinter(t)
	reference := terselyLinter(t)
	for name, content := range map[string]string{
		"sample.md": terselySample,
		"other.md":  "Another paragraph here.\n\n<!-- keep this comment -->\n",
	} {
		want, err := reference.TerselyRead(name, content)
		if err != nil {
			t.Fatal(err)
		}
		worker := base.TerselyWorker()
		if worker.Manager != base.Manager {
			t.Fatal("the worker does not share the batch's rules")
		}
		t.Run(name, func(t *testing.T) {
			t.Parallel()
			got, err := worker.TerselyRead(name, content)
			if err != nil {
				t.Fatal(err)
			}
			if !reflect.DeepEqual(got, want) {
				t.Fatalf("worker read a different document: got %+v, want %+v", got, want)
			}
		})
	}
}

// sourceOf returns the text of the document that a part of a block text comes from, through the map of the block.
func sourceOf(t *testing.T, content string, b TerselyBlock, start, end int) string {
	t.Helper()
	at := func(i int) int {
		for _, run := range b.Map {
			if run[0] <= i && i < run[0]+run[2] {
				return run[1] + i - run[0]
			}
		}
		t.Fatalf("byte %d of %q has no place", i, b.Text)
		return -1
	}
	return content[at(start) : at(end-1)+1]
}

func TestTerselyReadsBlocksSentencesAndLists(t *testing.T) {
	doc, err := terselyLinter(t).TerselyRead("sample.md", terselySample)
	if err != nil {
		t.Fatal(err)
	}

	texts := []string{}
	for _, b := range doc.Blocks {
		texts = append(texts, b.Scope+"|"+b.Text)
	}
	want := []string{
		"text.md|Lead sentence:",
		"text.list.md|item one",
		"text.list.md|item two",
		"text.md|Lead after a blank line:",
		"text.list.md|item a",
		"text.list.md|item b",
		"text.md|Text before. Second sentence on the same line.\nA sentence that wraps\nacross two lines. Next one.",
		"text.list.md|Bold step. Then the rest of the step.",
		"text.list.md|Plain step\ncontinues here:",
		"text.list.md|nested item",
		"text.list.md|nested two",
		"text.list.md|Third step.",
		"text.md|A paragraph between lists.",
		"text.list.md|loose item, first paragraph.",
		"text.md|loose item, second paragraph.",
		"text.list.md|loose two.",
		"text.md|Use ***** here and emphasis. Next.",
	}
	if strings.Join(texts, "\n") != strings.Join(want, "\n") {
		t.Fatalf("blocks:\n%s\nwant:\n%s", strings.Join(texts, "\n"), strings.Join(want, "\n"))
	}

	// Each sentence maps back to its own text in the document.
	sentences := []string{}
	for _, i := range []int{6, 7} {
		b := doc.Blocks[i]
		for _, s := range b.Sentences {
			sentences = append(sentences, sourceOf(t, terselySample, b, s[0], s[1]))
		}
	}
	wantSentences := []string{
		"Text before.",
		"Second sentence on the same line.",
		"A sentence that wraps\nacross two lines.",
		"Next one.",
		"Bold step.",
		"Then the rest of the step.",
	}
	if strings.Join(sentences, "|") != strings.Join(wantSentences, "|") {
		t.Errorf("sentences: %q, want %q", sentences, wantSentences)
	}

	wantLists := []TerselyList{
		{Ordered: false, Tight: true, Depth: 0, Lead: 0, Items: []int{1, 2}},
		{Ordered: false, Tight: true, Depth: 0, Lead: 3, Items: []int{4, 5}},
		{Ordered: true, Tight: true, Depth: 0, Lead: 6, Items: []int{7, 8, 11}},
		{Ordered: false, Tight: true, Depth: 1, Lead: 8, Items: []int{9, 10}},
		{Ordered: false, Tight: false, Depth: 0, Lead: 12, Items: []int{13, 15}},
	}
	if len(doc.Lists) != len(wantLists) {
		t.Fatalf("lists: %+v", doc.Lists)
	}
	for i, l := range doc.Lists {
		if !reflect.DeepEqual(l, wantLists[i]) {
			t.Errorf("list %d: %+v, want %+v", i, l, wantLists[i])
		}
	}

	if len(doc.HTML) != 1 || !strings.HasPrefix(terselySample[doc.HTML[0][0]:doc.HTML[0][1]], "<!-- tersely: ignore Modals -->") {
		t.Errorf("html: %v", doc.HTML)
	}
}

// A comment after the text of a line is inline HTML, and the comment in inline code is not.
func TestTerselyFindsTheInlineHTML(t *testing.T) {
	content := "- First line. <!-- tersely: ignore[Modals] the line quotes a guide -->\n  Second line with `<!-- code -->` in it.\n"
	doc, err := terselyLinter(t).TerselyRead("inline.md", content)
	if err != nil {
		t.Fatal(err)
	}
	if len(doc.InlineHTML) != 1 || len(doc.HTML) != 0 {
		t.Fatalf("inline: %v, blocks: %v", doc.InlineHTML, doc.HTML)
	}
	got := content[doc.InlineHTML[0][0]:doc.InlineHTML[0][1]]
	if got != "<!-- tersely: ignore[Modals] the line quotes a guide -->" {
		t.Errorf("inline: %q", got)
	}
}

func TestTerselyPlacesTheListsAfterFrontMatter(t *testing.T) {
	content := "---\ntitle: A\n---\n\nLead:\n\n- one\n- two\n"
	doc, err := terselyLinter(t).TerselyRead("front.md", content)
	if err != nil {
		t.Fatal(err)
	}
	if len(doc.Lists) != 1 || doc.Lists[0].Lead < 0 {
		t.Fatalf("lists: %+v, blocks: %+v", doc.Lists, doc.Blocks)
	}
	lead := doc.Blocks[doc.Lists[0].Lead]
	if lead.Text != "Lead:" {
		t.Errorf("lead: %q", lead.Text)
	}
	for i, item := range doc.Lists[0].Items {
		if item < 0 || doc.Blocks[item].Text != []string{"one", "two"}[i] {
			t.Errorf("item %d: %d", i, item)
		}
	}
}

func TestTerselyKeepsAnOpeningQuoteWithTheCodeAfterIt(t *testing.T) {
	content := "First paragraph ends here.\n\"`at` returns a value\" belongs to the first section.\n"
	doc, err := terselyLinter(t).TerselyRead("quote.md", content)
	if err != nil {
		t.Fatal(err)
	}
	if len(doc.Blocks) != 1 {
		t.Fatalf("blocks: %+v", doc.Blocks)
	}
	block := doc.Blocks[0]
	var sentences []string
	for _, s := range block.Sentences {
		sentences = append(sentences, block.Text[s[0]:s[1]])
	}
	want := []string{"First paragraph ends here.", "\"** returns a value\" belongs to the first section."}
	if !reflect.DeepEqual(sentences, want) {
		t.Errorf("sentences: %q, want %q", sentences, want)
	}
}
