// SPDX-License-Identifier: MIT

package nlp

import (
	"reflect"
	"testing"
)

func TestTerselyAbbreviationsEndNoSentence(t *testing.T) {
	cases := map[string][]string{
		"See Jain (1991, ch. 19) for this method.":       {"See Jain (1991, ch. 19) for this method."},
		"Knuth et al. describe the method in this book.": {"Knuth et al. describe the method in this book."},
		"Read the book. Then write the code.":            {"Read the book.", "Then write the code."},
	}
	for text, want := range cases {
		if got := Segment("en", text); !reflect.DeepEqual(got, want) {
			t.Errorf("%q: %q, want %q", text, got, want)
		}
	}
}
