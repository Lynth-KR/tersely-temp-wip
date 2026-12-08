// SPDX-License-Identifier: MIT

package lint

import (
	"bytes"
	"encoding/json"
	"fmt"
	"runtime"
	"sort"
	"sync"

	"github.com/vale-cli/vale/v3/internal/core"
)

// A TerselyInput is one input document with a name and a text.
type TerselyInput struct {
	Name string `json:"name"`
	Text string `json:"text"`
}

// A TerselySession keeps an initialized Vale configuration and worker pool across batches.
type TerselySession struct {
	linters []*Linter
}

// NewTerselySession initializes a reusable Vale worker pool from the configuration at `iniPath`.
func NewTerselySession(iniPath string) (*TerselySession, error) {
	cfg, err := core.ReadPipeline(&core.CLIFlags{Path: iniPath}, false)
	if err != nil {
		return nil, err
	}
	workers := max(runtime.NumCPU(), 1)
	base, err := NewLinter(cfg)
	if err != nil {
		return nil, err
	}
	// Each worker keeps its own block hook and shares the rules of the session.
	linters := make([]*Linter, workers)
	linters[0] = base
	for i := 1; i < workers; i++ {
		linters[i] = base.TerselyWorker()
	}
	return &TerselySession{linters: linters}, nil
}

// ReadBatch reads a JSON array of `TerselyInput` items with Vale and returns the `TerselyDoc` results as JSON.
func (s *TerselySession) ReadBatch(docsJSON []byte) ([]byte, error) {
	var docs []TerselyInput
	if err := json.Unmarshal(docsJSON, &docs); err != nil {
		return nil, fmt.Errorf("the input is not a JSON array of documents: %w", err)
	}
	docsJSON = nil
	if len(docs) == 0 {
		return []byte("[]\n"), nil
	}

	out := make([]TerselyDoc, len(docs))
	errs := make([]error, len(docs))
	if len(docs) == 1 {
		out[0], errs[0] = s.linters[0].TerselyRead(docs[0].Name, docs[0].Text)
	} else {
		order := make([]int, len(docs))
		for i := range order {
			order[i] = i
		}
		sort.Slice(order, func(a, b int) bool {
			return len(docs[order[a]].Text) > len(docs[order[b]].Text)
		})

		workers := min(len(s.linters), len(docs))
		jobs := make(chan int)
		var wg sync.WaitGroup
		for _, l := range s.linters[:workers] {
			wg.Add(1)
			go func(l *Linter) {
				defer wg.Done()
				for i := range jobs {
					out[i], errs[i] = l.TerselyRead(docs[i].Name, docs[i].Text)
				}
			}(l)
		}
		for _, idx := range order {
			jobs <- idx
		}
		close(jobs)
		wg.Wait()
	}

	for i, e := range errs {
		if e != nil {
			return nil, fmt.Errorf("%s: %w", docs[i].Name, e)
		}
	}
	docs = nil

	var buf bytes.Buffer
	enc := json.NewEncoder(&buf)
	enc.SetEscapeHTML(false)
	if err := enc.Encode(out); err != nil {
		return nil, err
	}
	return buf.Bytes(), nil
}

// TerselyBatch reads a JSON array of `TerselyInput` items with Vale and returns the `TerselyDoc` results as JSON.
func TerselyBatch(iniPath string, docsJSON []byte) ([]byte, error) {
	session, err := NewTerselySession(iniPath)
	if err != nil {
		return nil, err
	}
	return session.ReadBatch(docsJSON)
}

// TerselyShapeBatch returns the Markdown structure of each `TerselyInput` item in a JSON array as JSON.
func TerselyShapeBatch(docsJSON []byte) ([]byte, error) {
	var docs []TerselyInput
	if err := json.Unmarshal(docsJSON, &docs); err != nil {
		return nil, fmt.Errorf("the input is not a JSON array of documents: %w", err)
	}
	shapes := make([][]TerselyMark, len(docs))
	for i, d := range docs {
		shapes[i] = TerselyShape(d.Text)
	}
	var buf bytes.Buffer
	enc := json.NewEncoder(&buf)
	enc.SetEscapeHTML(false)
	if err := enc.Encode(shapes); err != nil {
		return nil, err
	}
	return buf.Bytes(), nil
}
