package marshal_test

import (
	"context"
	"encoding/json"
	"fmt"

	"github.com/klka/marshal"
	"github.com/klka/marshal/rules"
)

// memory is a transport without a browser: it has one profile with fixed tabs and counts the steps.
type memory struct{ tabs []marshal.Tab }

func (memory) Addresses(context.Context) ([]string, error) { return []string{"only"}, nil }

func (m memory) Call(_ context.Context, _ string, request marshal.Request) (marshal.Response, error) {
	var result any
	switch request.Op {
	case marshal.OpHello:
		// Both versions must be the one of this package, or Connect returns a VersionError.
		result = marshal.Hello{Protocol: marshal.Version, HostProtocol: marshal.Version, Instance: "memory", Browser: "none"}
	case marshal.OpState:
		result = marshal.State{Tabs: m.tabs, LastWindowID: 1}
	case marshal.OpApply:
		var args marshal.ApplyArgs
		if err := json.Unmarshal(request.Args, &args); err != nil {
			return marshal.Response{}, err
		}
		result = marshal.Result{Done: len(args.Steps)}
	default:
		return marshal.Response{ID: request.ID, Code: marshal.CodeUnknownOp, Error: "unknown op"}, nil
	}
	encoded, err := json.Marshal(result)
	return marshal.Response{ID: request.ID, OK: true, Result: encoded}, err
}

// A program can bring its own way to the browser.
func ExampleTransport() {
	ctx := context.Background()
	transport := memory{tabs: []marshal.Tab{
		{ID: 1, WindowID: 1, Index: 0, GroupID: marshal.NoGroup, URL: "https://news.example.com/today"},
		{ID: 2, WindowID: 1, Index: 1, GroupID: marshal.NoGroup, URL: "https://news.example.com/today"},
	}}
	browser, err := marshal.Connect(ctx, transport, "")
	if err != nil {
		fmt.Println(err)
		return
	}
	state, err := browser.State(ctx)
	if err != nil {
		fmt.Println(err)
		return
	}
	plan := rules.Build(state, rules.Config{})
	result, err := rules.Guard(browser, rules.Config{}).Apply(ctx, plan.Steps)
	fmt.Println(plan.Summary, result.Done, err)
	// Output: closed 1, grouped 0, moved 0 1 <nil>
}
