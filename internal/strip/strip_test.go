package strip_test

import (
	"context"
	"errors"
	"path/filepath"
	"testing"

	"github.com/klka/marshal"
	"github.com/klka/marshal/internal/browsertest"
)

// The fake browser is the model behind the messages, so this tests the model.
func TestCases(t *testing.T) {
	for _, c := range browsertest.Cases(t, filepath.Join("..", "..", "test", "strip_cases.json")) {
		t.Run(c.Name, func(t *testing.T) {
			browser := browsertest.New("aaaa", c.Before.State(t))
			client, err := marshal.Connect(context.Background(), browsertest.Transport{"1": browser}, "")
			if err != nil {
				t.Fatal(err)
			}
			_, err = client.Apply(context.Background(), c.Steps)
			var failure *marshal.Result
			if failed, ok := errors.AsType[marshal.StepError](err); ok {
				failure = &failed.Result
			} else if err != nil {
				t.Fatal(err)
			}
			c.Compare(t, browsertest.LayoutOf(browser.State()), failure)
		})
	}
}
