// Command godocroles prints the role of each line of the doc comments of Go files, as go/doc/comment reads them.
//
// Run it as `godocroles ROOT...`.
// It walks each ROOT for `.go` files outside `testdata` folders.
// It reads the doc comments of the file, of the declarations `import`, `const`, `type` and `var`, and of the functions.
// It prints one JSON object per source line that has text, with the keys `path`, `line` and `role`.
// `go/ast` and `go/doc/comment` give no position inside a comment.
// So the program appends the word `tsly<line>z` to each line that has text.
// Then it reads where the words land in the blocks that the parser gives.
package main

import (
	"encoding/json"
	"fmt"
	"go/ast"
	"go/doc/comment"
	"go/parser"
	"go/token"
	"io/fs"
	"os"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
)

var word = regexp.MustCompile(`\btsly(\d+)z\b`)

type row struct {
	Path string `json:"path"`
	Line int    `json:"line"`
	Role string `json:"role"`
}

func plain(texts []comment.Text) string {
	var b strings.Builder
	for _, t := range texts {
		switch t := t.(type) {
		case comment.Plain:
			b.WriteString(string(t))
		case comment.Italic:
			b.WriteString(string(t))
		case *comment.Link:
			b.WriteString(plain(t.Text))
		case *comment.DocLink:
			b.WriteString(plain(t.Text))
		}
		b.WriteByte(' ')
	}
	return b.String()
}

func lines(s string) []int {
	var found []int
	for _, m := range word.FindAllStringSubmatch(s, -1) {
		n, _ := strconv.Atoi(m[1])
		found = append(found, n)
	}
	return found
}

// withWord appends the word of the line to `text`.
// The parser reads a final `{` or `\` as the start of a code block that lacks its indent.
// So the word goes before such a character.
// A line that holds only that character gets the word after it.
func withWord(text string, line int) string {
	w := fmt.Sprintf("tsly%dz", line)
	trimmed := strings.TrimRight(text, " \t\r")
	if n := len(trimmed); n > 0 && (trimmed[n-1] == '{' || trimmed[n-1] == '\\') && strings.TrimSpace(trimmed[:n-1]) != "" {
		return trimmed[:n-1] + " " + w + " " + trimmed[n-1:]
	}
	return text + " " + w
}

// mark returns the comment with the word of each line that has text appended, as the text of the group sees the line.
// `PositionFor` with false gives the line of the file, which a `//line` directive does not change.
func mark(c *ast.Comment, fset *token.FileSet, marked map[int]bool) *ast.Comment {
	first := fset.PositionFor(c.Pos(), false).Line
	if strings.HasPrefix(c.Text, "//") {
		if strings.TrimSpace(c.Text[2:]) == "" {
			return c
		}
		marked[first] = true
		return &ast.Comment{Slash: c.Slash, Text: withWord(c.Text, first)}
	}
	rows := strings.Split(c.Text, "\n")
	for i, text := range rows {
		body := text
		if i == 0 {
			body = strings.TrimPrefix(body, "/*")
		}
		last := i == len(rows)-1
		if last {
			body = strings.TrimSuffix(body, "*/")
		}
		if strings.TrimSpace(body) == "" {
			continue
		}
		line := first + i
		marked[line] = true
		if last {
			rows[i] = withWord(strings.TrimSuffix(text, "*/"), line) + " */"
		} else {
			rows[i] = withWord(text, line)
		}
	}
	return &ast.Comment{Slash: c.Slash, Text: strings.Join(rows, "\n")}
}

// roles gives the role of each marked line of the group.
func roles(group *ast.CommentGroup, fset *token.FileSet) map[int]string {
	marked := map[int]bool{}
	list := make([]*ast.Comment, len(group.List))
	for i, c := range group.List {
		list[i] = mark(c, fset, marked)
	}
	doc := (&comment.Parser{}).Parse((&ast.CommentGroup{List: list}).Text())
	found := map[int]string{}
	note := func(role, text string) {
		for _, n := range lines(text) {
			found[n] = role
		}
	}
	for _, b := range doc.Content {
		switch b := b.(type) {
		case *comment.Code:
			note("code", b.Text)
		case *comment.Heading:
			note("prose", plain(b.Text))
		case *comment.Paragraph:
			note("prose", plain(b.Text))
		case *comment.List:
			for _, item := range b.Items {
				for _, content := range item.Content {
					if p, ok := content.(*comment.Paragraph); ok {
						note("prose", plain(p.Text))
					}
				}
			}
		}
	}
	for _, link := range doc.Links {
		note("markup", link.URL)
	}
	// A marked line that the parser does not return is a directive, which the text of the group drops.
	for line := range marked {
		if _, ok := found[line]; !ok {
			found[line] = "markup"
		}
	}
	return found
}

func file(path string, out *json.Encoder) {
	fset := token.NewFileSet()
	f, err := parser.ParseFile(fset, path, nil, parser.ParseComments)
	if err != nil {
		return
	}
	emit := func(group *ast.CommentGroup) {
		if group == nil {
			return
		}
		for line, role := range roles(group, fset) {
			out.Encode(row{filepath.ToSlash(path), line, role})
		}
	}
	emit(f.Doc)
	for _, d := range f.Decls {
		switch d := d.(type) {
		case *ast.GenDecl:
			emit(d.Doc)
		case *ast.FuncDecl:
			emit(d.Doc)
		}
	}
}

func main() {
	out := json.NewEncoder(os.Stdout)
	out.SetEscapeHTML(false)
	for _, root := range os.Args[1:] {
		filepath.WalkDir(root, func(path string, entry fs.DirEntry, err error) error {
			if err != nil {
				return nil
			}
			if entry.IsDir() && entry.Name() == "testdata" {
				return filepath.SkipDir
			}
			if !entry.IsDir() && strings.HasSuffix(path, ".go") {
				file(path, out)
			}
			return nil
		})
	}
}
