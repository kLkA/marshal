// Package browsertest has a fake browser for the tests: a model of the tab strips behind the operations of
// the extension.
package browsertest

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"slices"
	"sync"

	"github.com/klka/marshal"
	"github.com/klka/marshal/internal/strip"
)

// RefusedURL makes an open step fail.
const RefusedURL = "https://refused.example.com/"

// Browser is a browser profile with an extension that answers with Hello.
type Browser struct {
	Hello marshal.Hello

	mu      sync.Mutex
	model   *strip.Strip
	ops     []string
	applied [][]marshal.Step
}

// New makes a profile with the current protocol version.
func New(id string, state marshal.State) *Browser {
	model := strip.New(state)
	model.NextTab, model.NextGroup = 1000, 2000
	return &Browser{model: model, Hello: marshal.Hello{
		Protocol: marshal.Version, HostProtocol: marshal.Version, Instance: id, Browser: "Google Chrome",
	}}
}

// State returns the tabs of the fake.
func (b *Browser) State() marshal.State {
	b.mu.Lock()
	defer b.mu.Unlock()
	return b.model.State()
}

// Ops lists the operations that arrived.
func (b *Browser) Ops() []string {
	b.mu.Lock()
	defer b.mu.Unlock()
	return slices.Clone(b.ops)
}

// Applied lists the steps of each apply request.
func (b *Browser) Applied() [][]marshal.Step {
	b.mu.Lock()
	defer b.mu.Unlock()
	return slices.Clone(b.applied)
}

// Answer does what the extension does with a request.
func (b *Browser) Answer(request marshal.Request) marshal.Response {
	b.mu.Lock()
	defer b.mu.Unlock()
	b.ops = append(b.ops, request.Op)
	var result any
	switch request.Op {
	case marshal.OpHello:
		result = b.Hello
	case marshal.OpState:
		result = b.model.State()
	case marshal.OpApply:
		var args marshal.ApplyArgs
		if err := json.Unmarshal(request.Args, &args); err != nil {
			return marshal.Response{ID: request.ID, Code: marshal.CodeBadRequest, Error: err.Error()}
		}
		done, err := b.apply(args.Steps)
		if err != nil {
			partial, _ := json.Marshal(done)
			return marshal.Response{ID: request.ID, Code: marshal.CodeStepFailed, Error: err.Error(), Result: partial}
		}
		result = done
	default:
		return marshal.Response{ID: request.ID, Code: marshal.CodeUnknownOp, Error: "unknown op: " + request.Op}
	}
	encoded, _ := json.Marshal(result)
	return marshal.Response{ID: request.ID, OK: true, Result: encoded}
}

func (b *Browser) apply(steps []marshal.Step) (marshal.Result, error) {
	b.applied = append(b.applied, steps)
	b.model.NewRequest()
	var result marshal.Result
	for position, step := range steps {
		for _, id := range step.TabIDs {
			if _, found := b.model.Tab(id); !found {
				return result, fmt.Errorf("No tab with id: %d.", id)
			}
		}
		if step.GroupID != marshal.NoGroup && !b.model.HasGroup(step.GroupID) {
			return result, fmt.Errorf("no group with id: %d", step.GroupID)
		}
		if step.URL == RefusedURL {
			return result, errors.New("the browser refused the address")
		}
		if step.Kind == marshal.StepOpen {
			result.Opened = append(result.Opened, marshal.OpenedTab{Step: position, TabID: b.model.NextTab})
		}
		b.model.Apply(step)
		result.Done++
	}
	return result, nil
}

// Transport reaches fake browsers without a socket. The key is the address.
type Transport map[string]*Browser

// Addresses returns the keys.
func (t Transport) Addresses(context.Context) ([]string, error) {
	var addresses []string
	for address := range t {
		addresses = append(addresses, address)
	}
	return addresses, nil
}

// Call answers for the browser at the address. A nil browser is one that has ended.
func (t Transport) Call(_ context.Context, address string, request marshal.Request) (marshal.Response, error) {
	if t[address] == nil {
		return marshal.Response{}, marshal.ErrNotConnected
	}
	return t[address].Answer(request), nil
}
