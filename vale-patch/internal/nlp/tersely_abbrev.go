// SPDX-License-Identifier: MIT

package nlp

import (
	"bytes"
	"compress/gzip"

	"gopkg.in/neurosnap/sentences.v1/data"
)

// terselyAbbreviations are the abbreviations that end no sentence in English.
// The first four are the ones that prose adds to its English model (`segment.supervisedAbbrevs`).
// The model of prose does not know the others, so it ends a sentence at `et al.` and at `ch. 19`.
// A model takes an abbreviation in lowercase and without its period.
var terselyAbbreviations = []string{"sgt", "gov", "no", "mt", "al", "ch", "cf", "vs"}

// Registers the English model of prose with `terselyAbbreviations`, so the rules of Vale and of Tersely read the same
// sentences.
// A configuration of Vale registers no English model, so nothing replaces this one.
func init() {
	model, err := data.Asset("data/english.json")
	if err != nil {
		panic("nlp: the English model of prose: " + err.Error())
	}
	var gz bytes.Buffer
	w := gzip.NewWriter(&gz)
	if _, err := w.Write(model); err != nil {
		panic(err)
	}
	if err := w.Close(); err != nil {
		panic(err)
	}
	RegisterLanguage("en", LanguageModel{Segmenter: gz.Bytes(), Abbreviations: terselyAbbreviations})
}
