// SPDX-License-Identifier: MIT

package lint

import (
	"encoding/json"
	"os"
	"path/filepath"
	"reflect"
	"testing"
)

func TestTerselyBatchReadsDocsAndStructure(t *testing.T) {
	dir := t.TempDir()
	ini := filepath.Join(dir, ".vale.ini")
	styles, err := filepath.Abs("../../testdata/styles")
	if err != nil {
		t.Fatal(err)
	}
	content := "StylesPath = " + styles + "\nMinAlertLevel = suggestion\n\n[*.md]\nBasedOnStyles = Vale\n"
	if err := os.WriteFile(ini, []byte(content), 0o600); err != nil {
		t.Fatal(err)
	}
	input, err := json.Marshal([]TerselyInput{
		{Name: "a.md", Text: "First sentence.\n"},
		{Name: "b.md", Text: "Second sentence.\n"},
	})
	if err != nil {
		t.Fatal(err)
	}

	session, err := NewTerselySession(ini)
	if err != nil {
		t.Fatal(err)
	}
	out, err := session.ReadBatch(input)
	if err != nil {
		t.Fatal(err)
	}
	var docs []TerselyDoc
	if err := json.Unmarshal(out, &docs); err != nil {
		t.Fatal(err)
	}
	if len(docs) != 2 || docs[0].Blocks[0].Text != "First sentence." || docs[1].Blocks[0].Text != "Second sentence." {
		t.Fatalf("unexpected docs: %+v", docs)
	}

	shapeOut, err := TerselyShapeBatch(input)
	if err != nil {
		t.Fatal(err)
	}
	var shapes [][]TerselyMark
	if err := json.Unmarshal(shapeOut, &shapes); err != nil {
		t.Fatal(err)
	}
	want := [][]TerselyMark{TerselyShape("First sentence.\n"), TerselyShape("Second sentence.\n")}
	if !reflect.DeepEqual(shapes, want) {
		t.Fatalf("shapes: %+v, want %+v", shapes, want)
	}
}

func TestTerselySessionMatchesOneBatchOfAllDocs(t *testing.T) {
	dir := t.TempDir()
	ini := filepath.Join(dir, ".vale.ini")
	styles, err := filepath.Abs("../../testdata/styles")
	if err != nil {
		t.Fatal(err)
	}
	content := "StylesPath = " + styles + "\nMinAlertLevel = suggestion\n\n[*.md]\nBasedOnStyles = Vale\n"
	if err := os.WriteFile(ini, []byte(content), 0o600); err != nil {
		t.Fatal(err)
	}
	items := []TerselyInput{
		{Name: "a.md", Text: "First sentence.\n"},
		{Name: "b.md", Text: "Second sentence.\n"},
	}
	fullJSON, err := json.Marshal(items)
	if err != nil {
		t.Fatal(err)
	}
	whole, err := NewTerselySession(ini)
	if err != nil {
		t.Fatal(err)
	}
	wantBytes, err := whole.ReadBatch(fullJSON)
	if err != nil {
		t.Fatal(err)
	}
	var wantDocs []TerselyDoc
	if err := json.Unmarshal(wantBytes, &wantDocs); err != nil {
		t.Fatal(err)
	}

	session, err := NewTerselySession(ini)
	if err != nil {
		t.Fatal(err)
	}
	firstJSON, err := json.Marshal(items[:1])
	if err != nil {
		t.Fatal(err)
	}
	secondJSON, err := json.Marshal(items[1:])
	if err != nil {
		t.Fatal(err)
	}
	firstOut, err := session.ReadBatch(firstJSON)
	if err != nil {
		t.Fatal(err)
	}
	secondOut, err := session.ReadBatch(secondJSON)
	if err != nil {
		t.Fatal(err)
	}
	var gotFirst, gotSecond []TerselyDoc
	if err := json.Unmarshal(firstOut, &gotFirst); err != nil {
		t.Fatal(err)
	}
	if err := json.Unmarshal(secondOut, &gotSecond); err != nil {
		t.Fatal(err)
	}
	gotDocs := append(gotFirst, gotSecond...)
	if !reflect.DeepEqual(gotDocs, wantDocs) {
		t.Fatalf("docs of two batches %+v differ from one batch %+v", gotDocs, wantDocs)
	}
}
